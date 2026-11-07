//! `chat.db`: opened with the one schema (`schema.sql`), or not at all.
//!
//! The server and the admin CLI open the same file, so a token revoked or given
//! another policy while the server runs is seen by its next request. One
//! connection per process behind a lock: a request reads a handful of small
//! rows, and the writes are the admin's and the cards'.

use crate::error::{Error, Result};
use parking_lot::Mutex;
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

const SCHEMA: &str = include_str!("schema.sql");

/// The file's name in the data directory.
pub const FILE: &str = "chat.db";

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
    /// `<data_dir>/chat.db`, made with the schema when it is not there, held
    /// to it when it is. The directory and the file are the user's alone: the
    /// file holds the AI-Router tokens bound to the chat's. A directory or a
    /// file found wider than that (made by hand, or under another umask) is
    /// narrowed, and one of another user's stops the start.
    pub fn open(data_dir: &Path) -> Result<Self> {
        make_private_dir(data_dir)?;
        let path = data_dir.join(FILE);
        make_private_file(&path)?;
        let conn = Connection::open(&path)?;
        // The journal mode is the file's, set once.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(PRAGMAS)?;
        // SQLite makes these with the file's mode; ones left from before are held to it too.
        for journal in ["-wal", "-shm"] {
            let beside = data_dir.join(format!("{FILE}{journal}"));
            if beside.exists() {
                hold_private(&beside, 0o600)?;
            }
        }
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

    /// `work` off the async runtime's threads, for a handler: the stores'
    /// functions take the database and block on it.
    pub async fn run<T: Send + 'static>(&self, work: impl FnOnce(&Db) -> Result<T> + Send + 'static) -> Result<T> {
        let db = self.clone();
        tokio::task::spawn_blocking(move || work(&db))
            .await
            .map_err(|error| Error::Io(std::io::Error::other(error.to_string())))?
    }
}

/// A directory of the server's user's alone (0700): made so, or held to it.
pub fn make_private_dir(dir: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    hold_private(dir, 0o700)
}

/// The file is made with mode 0600 before SQLite opens it, so there is no
/// moment it can be read by others (the `-wal` and `-shm` files follow it).
fn make_private_file(path: &Path) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
    hold_private(path, 0o600)
}

/// The user the server runs as.
fn own_uid() -> u32 {
    // SAFETY: geteuid takes nothing and cannot fail.
    unsafe { libc::geteuid() }
}

/// `path` held to `mode`, as a place of the server's user's alone: set to it when
/// it is found otherwise, refused when another user owns it (what is in it is
/// not the server's to keep private, and changing it is not the server's).
pub fn hold_private(path: &Path, mode: u32) -> Result<()> {
    hold_private_as(path, mode, own_uid())
}

fn hold_private_as(path: &Path, mode: u32, uid: u32) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let found = std::fs::metadata(path)?;
    if found.uid() != uid {
        return Err(Error::Invalid(format!("{} belongs to another user (uid {}): the chat server keeps its data in places of its own user's", path.display(), found.uid())));
    }
    if found.mode() & 0o7777 != mode {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    }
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
/// directory, which the caller removes.
#[cfg(test)]
pub fn test_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ai-chat-test-{}", crate::util::random_hex(8)));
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
        let path = dir.join(FILE);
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
                assert!(differences.iter().any(|line| line == "table cards is missing"), "{differences:?}");
                assert!(differences.iter().any(|line| line == "table stray is not in the schema"), "{differences:?}");
            }
            other => panic!("expected SchemaMismatch, got {other:?}"),
        }
        assert!(error.to_string().contains("delete it"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A new file gets the schema, and opening it again accepts it; the
    /// directory and the file are the server's user's alone.
    #[test]
    fn a_database_it_made_opens_again_and_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir();
        let data = dir.join("data");
        drop(Db::open(&data).unwrap());
        drop(Db::open(&data).unwrap());
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data), 0o700, "a directory it makes");
        assert_eq!(mode(&data.join(FILE)), 0o600);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A data directory and a database found wider than the server's user's
    /// alone (made by hand) are narrowed when it opens them; a place another user
    /// owns is refused and left as it was.
    #[test]
    fn places_found_wider_are_narrowed_and_anothers_are_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir();
        let data = dir.join("data");
        std::fs::create_dir(&data).unwrap();
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(data.join(FILE), b"").unwrap();
        std::fs::set_permissions(data.join(FILE), std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::write(data.join(format!("{FILE}-wal")), b"").unwrap();
        std::fs::set_permissions(data.join(format!("{FILE}-wal")), std::fs::Permissions::from_mode(0o666)).unwrap();
        let db = Db::open(&data).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        // While it is open: SQLite takes the journal away when the last connection closes.
        assert_eq!((mode(&data), mode(&data.join(FILE)), mode(&data.join(format!("{FILE}-wal")))), (0o700, 0o600, 0o600));
        drop(db);

        let open = dir.join("open");
        std::fs::write(&open, b"").unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o644)).unwrap();
        let error = hold_private_as(&open, 0o600, own_uid().wrapping_add(1)).unwrap_err();
        assert!(error.to_string().contains("another user"), "{error}");
        assert_eq!(mode(&open), 0o644, "what is another's is not changed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn comments_and_spacing_are_not_part_of_the_schema() {
        let a = normalize_ddl("CREATE TABLE t (\n  a TEXT, -- one\n  b TEXT\n)");
        let b = normalize_ddl("CREATE TABLE t (a TEXT, b TEXT)");
        assert_eq!(a, b);
    }
}
