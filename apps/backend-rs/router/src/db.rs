//! `router.db`: opened with the one schema (`schema.sql`), or not at all.
//!
//! The server and the admin CLI open the same file, so a token revoked or a
//! table imported while the server runs is seen by its next request. One
//! connection per process behind a lock: a request reads a handful of small
//! rows, and the writes are the admin's.

use crate::error::{Error, Result};
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

const SCHEMA: &str = include_str!("schema.sql");

/// Applied to the connection: WAL so the CLI's writes do not stop the
/// server's reads, and a wait for the other process's write.
const PRAGMAS: &str = "PRAGMA foreign_keys = ON;
     PRAGMA busy_timeout = 5000;
     PRAGMA synchronous = NORMAL;";

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    /// `<data_dir>/router.db`, made with the schema when it is not there, held
    /// to it when it is. The directory and the file are the user's alone: the
    /// file holds the keys of the endpoint rows.
    pub fn open(data_dir: &Path) -> Result<Self> {
        make_private_dir(data_dir)?;
        let path = data_dir.join("router.db");
        make_private_file(&path)?;
        let conn = Connection::open(&path)?;
        // The journal mode is the file's, set once.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(PRAGMAS)?;
        Self::with_schema(conn, &path)
    }

    /// A database that lives as long as the process: the tests'.
    #[cfg(test)]
    pub fn open_in_memory() -> Self {
        let conn = Connection::open_in_memory().expect("an in-memory database");
        conn.execute_batch(PRAGMAS).expect("pragmas");
        Self::with_schema(conn, Path::new(":memory:")).expect("the schema")
    }

    fn with_schema(mut conn: Connection, path: &Path) -> Result<Self> {
        ensure_schema(&mut conn, path)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    /// Run `work` on the connection.
    pub fn with<T>(&self, work: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        work(&mut self.conn.lock())
    }

    /// The key short tokens are signed with: made when it is first asked for,
    /// and kept in this file (`secrets`).
    pub fn session_key(&self) -> Result<Vec<u8>> {
        self.secret("session_key")
    }

    /// The key of what the router gives a caller sealed, to be read back only
    /// by the router (the results of the compatible API's `web_search`): made
    /// when it is first asked for, kept in this file (`secrets`), never the key
    /// that signs short tokens. Each use derives its own key from it
    /// (`web_search::sealed`). It lives as long as the database: nothing
    /// rotates it, so a sealed thing is read back for as long as the file is the
    /// same one.
    pub fn content_key(&self) -> Result<Vec<u8>> {
        self.secret("content_key")
    }

    /// The secret `name`, 32 random bytes made when it is first asked for.
    fn secret(&self, name: &str) -> Result<Vec<u8>> {
        use rand::RngCore;
        self.with(|conn| {
            if let Some(key) = conn.query_row("SELECT value FROM secrets WHERE name = ?1", [name], |row| row.get::<_, Vec<u8>>(0)).optional()? {
                return Ok(key);
            }
            let mut key = vec![0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut key);
            // Two processes may make one at the same moment: the first wins.
            conn.execute("INSERT OR IGNORE INTO secrets (name, value) VALUES (?1, ?2)", rusqlite::params![name, key])?;
            Ok(conn.query_row("SELECT value FROM secrets WHERE name = ?1", [name], |row| row.get::<_, Vec<u8>>(0))?)
        })
    }

    /// The key short tokens are signed with, and its generation: a short token carries the generation
    /// it was signed under and is refused once the key has been replaced (`rotate_session_key`).
    pub fn session_signing(&self) -> Result<(u64, Vec<u8>)> {
        let key = self.session_key()?;
        let generation = self.with(|conn| {
            Ok(conn.query_row("SELECT value FROM secrets WHERE name = 'session_key_generation'", [], |row| row.get::<_, Vec<u8>>(0)).optional()?)
        })?;
        let generation = generation.and_then(|bytes| <[u8; 8]>::try_from(bytes.as_slice()).ok()).map(u64::from_be_bytes).unwrap_or(0);
        Ok((generation, key))
    }

    /// A new signing key and the next generation, in one step: every short token made before is refused
    /// from the next request, whatever its end (ai-router-security-review-2026-11-01.md RS-9). Returns the
    /// new generation.
    pub fn rotate_session_key(&self) -> Result<u64> {
        use rand::RngCore;
        self.with(|conn| {
            let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let current: u64 = tx
                .query_row("SELECT value FROM secrets WHERE name = 'session_key_generation'", [], |row| row.get::<_, Vec<u8>>(0))
                .optional()?
                .and_then(|bytes| <[u8; 8]>::try_from(bytes.as_slice()).ok())
                .map(u64::from_be_bytes)
                .unwrap_or(0);
            let next = current + 1;
            let mut key = vec![0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut key);
            tx.execute("INSERT INTO secrets (name, value) VALUES ('session_key', ?1) ON CONFLICT(name) DO UPDATE SET value = excluded.value", [&key])?;
            tx.execute("INSERT INTO secrets (name, value) VALUES ('session_key_generation', ?1) ON CONFLICT(name) DO UPDATE SET value = excluded.value", [&next.to_be_bytes().to_vec()])?;
            tx.commit()?;
            Ok(next)
        })
    }

    /// `work` off the async runtime's threads, for a handler: the stores'
    /// functions take the database and block on it.
    pub async fn run<T: Send + 'static>(&self, work: impl FnOnce(&Db) -> Result<T> + Send + 'static) -> Result<T> {
        let db = self.clone();
        tokio::task::spawn_blocking(move || work(&db))
            .await
            .map_err(|error| Error::Io(std::io::Error::other(error.to_string())))?
    }
}

fn make_private_dir(dir: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    Ok(())
}

/// The file is made with mode 0600 before SQLite opens it, so there is no
/// moment it can be read by others (the `-wal` and `-shm` files follow it).
fn make_private_file(path: &Path) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
    Ok(())
}

/// Give a new file the schema; hold an existing one to it.
fn ensure_schema(conn: &mut Connection, path: &Path) -> Result<()> {
    let objects: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'", [], |row| row.get(0))?;
    if objects == 0 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA)?;
        tx.commit()?;
        return Ok(());
    }
    let expected = Connection::open_in_memory()?;
    expected.execute_batch(SCHEMA)?;
    let differences = schema_differences(&schema_objects(conn)?, &schema_objects(&expected)?);
    if differences.is_empty() {
        Ok(())
    } else {
        Err(Error::SchemaMismatch { path: path.to_path_buf(), differences })
    }
}

/// What a file's schema is made of: each object's kind, name and DDL, the DDL
/// without comments and with its spaces evened out, so rewording a comment in
/// the schema file does not count as a change.
fn schema_objects(conn: &Connection) -> rusqlite::Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare("SELECT type, name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'")?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<String>>(2)?)))?;
    let mut objects = BTreeMap::new();
    for row in rows {
        let (kind, name, sql) = row?;
        objects.insert(format!("{kind} {name}"), sql.as_deref().map(normalize_ddl).unwrap_or_default());
    }
    Ok(objects)
}

fn normalize_ddl(sql: &str) -> String {
    let mut text = String::with_capacity(sql.len());
    for line in sql.lines() {
        text.push_str(line.split("--").next().unwrap_or(""));
        text.push(' ');
    }
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(words.len());
    for (index, ch) in words.char_indices() {
        let next = words[index + ch.len_utf8()..].chars().next();
        let prev = out.chars().last();
        if ch == ' ' && (matches!(prev, Some('(' | ')' | ',')) || matches!(next, Some('(' | ')' | ','))) {
            continue;
        }
        out.push(ch);
    }
    out
}

/// The objects of `found` and `expected` that are not the same, by name.
fn schema_differences(found: &BTreeMap<String, String>, expected: &BTreeMap<String, String>) -> Vec<String> {
    let mut differences = Vec::new();
    for (name, ddl) in expected {
        match found.get(name) {
            None => differences.push(format!("{name} is missing")),
            Some(other) if other != ddl => differences.push(format!("{name} is defined otherwise")),
            Some(_) => {}
        }
    }
    for name in found.keys().filter(|name| !expected.contains_key(*name)) {
        differences.push(format!("{name} is not in the schema"));
    }
    differences
}

/// The data directory a test may use: a new one under the system's temporary
/// directory, which the caller removes (`remove`).
#[cfg(test)]
pub fn test_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ai-router-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file made with another schema is not opened: the operator is told
    /// which objects differ, and the file is left as it was.
    #[test]
    fn a_database_with_another_schema_is_refused() {
        let dir = test_dir();
        let path = dir.join("router.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("CREATE TABLE tokens (id TEXT PRIMARY KEY, secret TEXT); CREATE TABLE stray (x);").unwrap();
        }
        let error = match Db::open(&dir) {
            Err(error) => error,
            Ok(_) => panic!("a database of another shape was opened"),
        };
        match &error {
            Error::SchemaMismatch { differences, .. } => {
                assert!(differences.iter().any(|line| line == "table tokens is defined otherwise"), "{differences:?}");
                assert!(differences.iter().any(|line| line == "table endpoints is missing"), "{differences:?}");
                assert!(differences.iter().any(|line| line == "table stray is not in the schema"), "{differences:?}");
            }
            other => panic!("expected SchemaMismatch, got {other:?}"),
        }
        assert!(error.to_string().contains("delete it"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A new file gets the schema, and opening it again accepts it. Reworded
    /// comments are not a change.
    #[test]
    fn a_database_it_made_opens_again_and_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir();
        let data = dir.join("data");
        drop(Db::open(&data).unwrap());
        drop(Db::open(&data).unwrap());
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data), 0o700, "a directory it makes");
        assert_eq!(mode(&data.join("router.db")), 0o600);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn comments_and_spacing_are_not_part_of_the_schema() {
        let a = normalize_ddl("CREATE TABLE t (\n  a TEXT, -- one\n  b TEXT\n)");
        let b = normalize_ddl("CREATE TABLE t (a TEXT, b TEXT)");
        assert_eq!(a, b);
    }
}
