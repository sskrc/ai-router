//! What the harness asks of the app that runs it, as the chat server answers:
//! the settings of a turn, the cards waiting for a click (in `chat.db`), the
//! files of a turn, and what answers.
//!
//! The harness takes these as traits (`ai_harness::ports`); the server answers
//! them with its own tables.

use crate::db::Db;
use crate::turns::users::Users;
use crate::util::now_ms;
use ai_harness::{CurrentSettings, FileRow, ListedFile, Maker, PendingStore, PendingTake, Reachability, StagedFile};
use parking_lot::Mutex;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// The settings a turn runs with: what was made of the token's policy and the
/// model when it began. A change of the policy in the middle of a turn is the
/// next turn's.
pub struct RunSettings(pub Arc<ai_harness::TurnSettings>);

impl CurrentSettings for RunSettings {
    fn current(&self) -> Arc<ai_harness::TurnSettings> {
        self.0.clone()
    }
}

/// What answers: the turn's row answered when the turn began (AI-Router said
/// so, `upstream`), and nothing else is asked of the harness's register. The
/// liveness of AI-Router's rows as the server keeps it comes with the
/// capabilities (C6).
pub struct ChatReach {
    /// What the machine says to the harness: the server's file.
    pub deployment: Arc<ai_harness::FixedDeployment>,
}

impl ai_router_core::row_choice::RowLiveness for ChatReach {
    fn answers(&self, _service: &str, _url: &str) -> bool {
        true
    }
}

impl Reachability for ChatReach {
    fn deployment(&self) -> &dyn ai_harness::Deployment {
        self.deployment.as_ref()
    }

    fn music_capabilities(&self, _service: &str, _url: &str) -> Option<ai_router_core::ai_service_client::music::MusicCapabilities> {
        None
    }
}

/// The cards waiting for a click, in `chat.db` (the table `cards`). A card
/// is the token's (and its end user's): nobody else takes it.
pub struct DbPending {
    pub db: Db,
    pub users: Arc<Users>,
    pub ttl: Duration,
}

impl DbPending {
    fn owner(&self, uid: u32) -> Result<String, String> {
        self.users.owner_of(uid).ok_or_else(|| "nobody holds this user".to_string())
    }

    /// The card `operation_id` of `owner`'s, without taking it: the turn it was
    /// made by (`Some(None)` for one tied to none). `None` for no such card, one
    /// that ran out, and one that is another's.
    pub fn peek(&self, owner: &str, operation_id: &str) -> Option<Option<String>> {
        self.db
            .with(|conn| {
                Ok(conn
                    .query_row("SELECT turn_id FROM cards WHERE id = ?1 AND owner = ?2 AND expires_at > ?3", params![operation_id, owner, now_ms()], |row| row.get::<_, Option<String>>(0))
                    .optional()?)
            })
            .ok()
            .flatten()
    }
}

impl PendingStore for DbPending {
    fn put(&self, operation_id: &str, owner_uid: u32, session_id: Option<&str>, operation: &Value, _ttl_secs: i64, max_per_owner: i64) -> Result<(), String> {
        let owner = self.owner(owner_uid)?;
        let now = now_ms();
        let expires = now.saturating_add(self.ttl.as_millis() as i64);
        let body = operation.to_string();
        self.db
            .with(|conn| {
                let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                tx.execute("DELETE FROM cards WHERE expires_at <= ?1", [now])?;
                // Past the limit, the owner's oldest go: it is the owner's own.
                if max_per_owner > 0 {
                    tx.execute(
                        "DELETE FROM cards WHERE id IN (SELECT id FROM cards WHERE owner = ?1 AND id != ?2 ORDER BY created_at DESC, id LIMIT -1 OFFSET ?3)",
                        params![owner, operation_id, max_per_owner - 1],
                    )?;
                }
                tx.execute(
                    "INSERT OR REPLACE INTO cards (id, owner, turn_id, body, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![operation_id, owner, session_id, body, now, expires],
                )?;
                tx.commit()?;
                Ok(())
            })
            .map_err(|error| error.to_string())
    }

    fn take(&self, operation_id: &str, owner_uid: u32, _ttl_secs: i64) -> Result<PendingTake, String> {
        let owner = self.owner(owner_uid)?;
        let now = now_ms();
        self.db
            .with(|conn| {
                let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                let found: Option<(String, Option<String>, String, i64)> = tx
                    .query_row("SELECT owner, turn_id, body, expires_at FROM cards WHERE id = ?1", [operation_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))
                    .optional()?;
                let Some((holder, turn_id, body, expires)) = found else {
                    return Ok(PendingTake::Missing);
                };
                if holder != owner {
                    return Ok(PendingTake::Forbidden);
                }
                tx.execute("DELETE FROM cards WHERE id = ?1", [operation_id])?;
                tx.commit()?;
                if expires <= now {
                    return Ok(PendingTake::Missing);
                }
                match serde_json::from_str(&body) {
                    Ok(operation) => Ok(PendingTake::Found { operation, session_id: turn_id }),
                    Err(_) => Ok(PendingTake::Missing),
                }
            })
            .map_err(|error| error.to_string())
    }
}

/// The cards that ran out by `now`, taken out of `chat.db` with what they show,
/// whether or not a new card comes (`DbPending::put` takes them too). How many.
pub fn sweep_cards(db: &Db, now: i64) -> crate::error::Result<usize> {
    db.with(|conn| Ok(conn.execute("DELETE FROM cards WHERE expires_at <= ?1", [now])?))
}

/// The longest name of a file a tool made, in characters.
const NAME_MAX_CHARS: usize = 200;

/// A file's name as it is shown: its last part, no control characters, not
/// empty and not `.` or `..`.
fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last.chars().filter(|ch| !ch.is_control()).take(NAME_MAX_CHARS).collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".to_string()
    } else {
        cleaned
    }
}

/// A file a tool made in the turn: its bytes are in a file of the turn's
/// directory, and its row says what it is.
struct Made {
    path: Option<PathBuf>,
    row: FileRow,
}

/// The files of a turn: what its tools made, which the tools of the same turn
/// read by `chat:<id>`. They live in a directory of the turn's own and go with
/// it: keeping them for the token, and the files a caller gives a turn
/// (`input.files`), are the chat's store's (C4). Until it comes, a turn names
/// what its tools made in `not_kept` (`settle`).
///
/// The directories are the server's user's alone (0700) and the files too
/// (0600): what a tool made of a user's turn is that user's.
pub struct TurnFiles {
    /// Where the turn's files are written (made when the first is).
    dir: PathBuf,
    /// The most the turn's files may take at once: the token's room for files
    /// (`files_bytes`; 0 is none).
    room: u64,
    /// What stands for the conversation: the turn.
    pub session: String,
    made: Mutex<HashMap<String, Made>>,
}

impl TurnFiles {
    pub fn new(dir: PathBuf, room: u64, session: String) -> Self {
        Self { dir, room, session, made: Mutex::default() }
    }

    /// The place of the turns' directories (`turns::SCRATCH_DIR`), as the server
    /// starts: what the turns of the last run left is gone, and the place is
    /// the server's user's alone.
    pub fn prepare_place(place: &std::path::Path) -> crate::error::Result<()> {
        match std::fs::remove_dir_all(place) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        crate::db::make_private_dir(place)
    }

    /// What the turn's tools made goes with the turn: the names of the files,
    /// none of which is kept until the chat has its store (C4).
    pub fn settle(&self) -> Vec<String> {
        let made: Vec<Made> = self.made.lock().drain().map(|(_, made)| made).collect();
        let _ = std::fs::remove_dir_all(&self.dir);
        made.into_iter().map(|made| made.row.name).collect()
    }

    fn held(&self) -> u64 {
        self.made.lock().values().map(|made| made.row.size.max(0) as u64).sum()
    }
}

impl Drop for TurnFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[async_trait::async_trait]
impl ai_harness::ChatFiles for TurnFiles {
    fn find(&self, _uid: u32, id: &str) -> Result<Option<(String, FileRow)>, String> {
        let id = id.trim().strip_prefix("file:").unwrap_or(id.trim());
        Ok(self.made.lock().get(id).map(|made| (self.session.clone(), made.row.clone())))
    }

    fn list(&self, _uid: u32, session_id: &str) -> Result<Vec<ListedFile>, String> {
        if session_id != self.session {
            return Ok(Vec::new());
        }
        Ok(self.made.lock().values().map(|made| ListedFile { row: made.row.clone(), made_by: Maker::Assistant }).collect())
    }

    fn path_of(&self, session_id: &str, id: &str) -> Option<PathBuf> {
        if session_id != self.session {
            return None;
        }
        self.made.lock().get(id).and_then(|made| made.path.clone())
    }

    fn staged(&self, _uid: u32, _id: &str) -> Option<StagedFile> {
        None
    }

    async fn write_bytes(&self, _session_id: &str, id: &str, bytes: &[u8]) -> bool {
        let replaced = self.made.lock().get(id).map_or(0, |made| made.row.size.max(0) as u64);
        if self.held().saturating_sub(replaced).saturating_add(bytes.len() as u64) > self.room {
            return false;
        }
        if tokio::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir).await.is_err() {
            return false;
        }
        let path = self.dir.join(format!("{}.bin", crate::util::random_hex(12)));
        let written = async {
            use tokio::io::AsyncWriteExt;
            let mut file = tokio::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).await?;
            file.write_all(bytes).await?;
            file.flush().await
        };
        if written.await.is_err() {
            let _ = tokio::fs::remove_file(&path).await;
            return false;
        }
        let mut made = self.made.lock();
        let entry = made.entry(id.to_string()).or_insert_with(|| Made { path: None, row: FileRow { id: id.to_string(), name: id.to_string(), mime: "application/octet-stream".to_string(), kind: "document".to_string(), size: 0 } });
        entry.row.size = bytes.len() as i64;
        if let Some(old) = entry.path.replace(path) {
            let _ = std::fs::remove_file(old);
        }
        true
    }

    fn append(&self, _message_id: &str, id: Option<&str>, kind: &str, name: &str, mime: &str, size: i64) -> Result<String, String> {
        let id = id.map(str::to_string).unwrap_or_else(|| format!("file_{}", crate::util::random_hex(12)));
        let mut made = self.made.lock();
        let entry = made.entry(id.clone()).or_insert_with(|| Made { path: None, row: FileRow { id: id.clone(), name: String::new(), mime: String::new(), kind: String::new(), size: 0 } });
        entry.row = FileRow { id: id.clone(), name: clean_name(name), mime: mime.to_string(), kind: kind.to_string(), size: if size > 0 { size } else { entry.row.size } };
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_harness::ChatFiles;

    /// What a tool makes is read back in the turn by its id, within the token's
    /// room; it goes with the turn, its name told as not kept.
    #[tokio::test]
    async fn a_turns_files_are_its_own_and_go_with_it() {
        let root = crate::db::test_dir();
        let files = TurnFiles::new(root.join("turn_a"), 10, "turn_a".into());
        assert!(files.write_bytes("turn_a", "f1", b"12345678").await);
        files.append("m", Some("f1"), "image", "../plot.png", "image/png", 0).unwrap();
        let path = files.path_of("turn_a", "f1").expect("its bytes are on disk");
        assert_eq!(std::fs::read(&path).unwrap(), b"12345678");
        assert_eq!(files.find(0, "f1").unwrap().unwrap().1.name, "plot.png", "the name's last part only");
        assert_eq!(files.list(0, "turn_a").unwrap().len(), 1);
        assert!(files.list(0, "turn_b").unwrap().is_empty() && files.path_of("turn_b", "f1").is_none(), "another turn's are not found");
        assert!(!files.write_bytes("turn_a", "f2", b"abc").await, "past the token's room");
        assert!(files.write_bytes("turn_a", "f1", b"0123456789").await, "a file written again counts once");
        assert_eq!(files.settle(), ["plot.png"]);
        assert!(!root.join("turn_a").exists() && files.list(0, "turn_a").unwrap().is_empty());
        let none = TurnFiles::new(root.join("turn_c"), 0, "turn_c".into());
        assert!(!none.write_bytes("turn_c", "f", b"x").await, "a token with no room keeps nothing");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The turns' place and their files are the server's user's alone; the place
    /// is emptied and narrowed as the server starts.
    #[tokio::test]
    async fn the_turns_files_are_the_servers_users_alone() {
        use std::os::unix::fs::PermissionsExt;
        let root = crate::db::test_dir();
        let place = root.join("turn-files");
        let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        let files = TurnFiles::new(place.join("turn_a"), 100, "turn_a".into());
        assert!(files.write_bytes("turn_a", "f1", b"x").await);
        assert_eq!((mode(&place), mode(&place.join("turn_a")), mode(&files.path_of("turn_a", "f1").unwrap())), (0o700, 0o700, 0o600));
        drop(files);

        std::fs::create_dir_all(place.join("left")).unwrap();
        std::fs::write(place.join("left/file"), b"x").unwrap();
        std::fs::set_permissions(&place, std::fs::Permissions::from_mode(0o755)).unwrap();
        TurnFiles::prepare_place(&place).unwrap();
        assert_eq!(mode(&place), 0o700);
        assert_eq!(std::fs::read_dir(&place).unwrap().count(), 0, "what the last run left is gone");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A card that ran out is taken out of `chat.db` by the sweep, though no new
    /// card came; one still waiting stays.
    #[test]
    fn cards_that_ran_out_are_swept() {
        let db = Db::open_in_memory();
        db.with(|conn| {
            conn.execute("INSERT INTO cards (id, owner, turn_id, body, created_at, expires_at) VALUES ('old', 't', NULL, '{\"preview\": \"secret\"}', 1, 1000)", [])?;
            conn.execute("INSERT INTO cards (id, owner, turn_id, body, created_at, expires_at) VALUES ('new', 't', NULL, '{}', 1, 3000)", [])?;
            Ok(())
        })
        .unwrap();
        assert_eq!(sweep_cards(&db, 2000).unwrap(), 1);
        let left: Vec<String> = db.with(|conn| Ok(conn.prepare("SELECT id FROM cards")?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?)).unwrap();
        assert_eq!(left, ["new"]);
        assert_eq!(sweep_cards(&db, 2000).unwrap(), 0);
    }
}
