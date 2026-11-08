//! What the harness asks of the app that runs it, as the chat server answers:
//! the settings of a turn, the cards waiting for a click (in `chat.db`), the
//! files of a turn, and what answers.
//!
//! The harness takes these as traits (`ai_harness::ports`); the server answers
//! them with its own tables.

use crate::db::Db;
use crate::files::{FileError, FileRecord, Files, Holder, Kind};
use crate::turns::services::RouterSide;
use crate::turns::users::Users;
use crate::turns::wire::FileObject;
use crate::util::now_ms;
use ai_contract::ai_services::ServiceKind;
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

/// What the machine offers a turn's tools: the server's file, and what the round
/// last heard AI-Router say of its services for the turn's AI-Router token
/// (`GET /v1/capabilities`, `liveness`), read when the turn began
/// (`upstream::router_for`). Whether a model answers is its row's.
pub struct ChatReach {
    /// What the machine says to the harness: the server's file.
    pub deployment: Arc<ai_harness::FixedDeployment>,
    /// AI-Router, for the AI-Router token bound to the turn's chat token; none
    /// when the token is bound to none, the machine has no `[router]`, or AI-Router
    /// was not heard lately: then no tool of its services is offered.
    pub router: Option<Arc<RouterSide>>,
}

impl Reachability for ChatReach {
    fn deployment(&self) -> &dyn ai_harness::Deployment {
        self.deployment.as_ref()
    }

    fn router_service(&self, kind: ServiceKind) -> Option<bool> {
        self.router.as_ref().map(|router| router.answers(kind))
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
    /// made by (`None` for one tied to none), and the card. `None` for no such
    /// card, one that ran out, and one that is another's.
    pub fn peek(&self, owner: &str, operation_id: &str) -> Option<(Option<String>, Value)> {
        self.db
            .with(|conn| {
                Ok(conn
                    .query_row("SELECT turn_id, body FROM cards WHERE id = ?1 AND owner = ?2 AND expires_at > ?3", params![operation_id, owner, now_ms()], |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?)))
                    .optional()?)
            })
            .ok()
            .flatten()
            .map(|(turn, body)| (turn, serde_json::from_str(&body).unwrap_or(Value::Null)))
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

/// A file a tool of the turn said it makes (`append`), and whether its bytes
/// landed in the store (`write_bytes`). The two come in either order.
struct Made {
    row: FileRow,
    stored: bool,
}

/// The files of a turn: what the caller gave it (`input.files`), what its tools
/// make, and every other file of the turn's holder (an earlier turn's, an app's
/// tool's), which the model may name by `chat:<id>`. They are the holder's files
/// in the chat's store (`files::Files`): a tool's file is kept there as its bytes
/// come, under the id the model reads it by, so what a turn presents and the
/// thumbnails of a search are read after it ends, until they run out. Nothing of
/// another holder's is found here.
pub struct TurnFiles {
    store: Files,
    holder: Holder,
    /// What stands for the conversation: the turn.
    pub session: String,
    /// The files the caller gave the turn, in its order.
    given: Mutex<Vec<FileRecord>>,
    /// The ids the turn's tools were given or gave, and what they said of each.
    made: Mutex<HashMap<String, Made>>,
}

impl TurnFiles {
    pub fn new(store: Files, holder: Holder, session: String) -> Self {
        Self { store, holder, session, given: Mutex::default(), made: Mutex::default() }
    }

    /// Whose files these are.
    pub fn holder(&self) -> &Holder {
        &self.holder
    }

    /// A file of the holder's that the caller gave the turn.
    pub fn give(&self, record: FileRecord) {
        self.given.lock().push(record);
    }

    /// The files the caller gave the turn, in its order.
    pub fn given(&self) -> Vec<FileRecord> {
        self.given.lock().clone()
    }

    /// The store's bytes of a file the caller gave, for the copy the model is
    /// shown (no more than `max`).
    pub async fn read_given(&self, record: &FileRecord, max: u64) -> Option<Vec<u8>> {
        self.store.read(&self.holder.key, &record.id, max).await.ok().map(|(_, bytes)| bytes)
    }

    /// What the turn's tools made, as the store keeps it (not a search's
    /// thumbnail: those are the search's own pictures), and the names of the ones
    /// whose bytes never landed.
    pub fn settle(&self) -> (Vec<FileObject>, Vec<String>) {
        let made: Vec<(String, Made)> = self.made.lock().drain().collect();
        let (mut kept, mut lost) = (Vec::new(), Vec::new());
        for (id, made) in made {
            if !ai_harness::is_file(&made.row) {
                continue;
            }
            match made.stored.then(|| self.store.get_now(&self.holder.key, &id)).flatten() {
                Some(record) => kept.push(record),
                None => lost.push(made.row.name),
            }
        }
        kept.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        (kept.iter().map(FileRecord::object).collect(), lost)
    }

    /// Whether `id` may be written by this turn's tool: one it made, or one nobody
    /// has (not the holder's other files, not another holder's).
    fn writable(&self, id: &str) -> bool {
        self.made.lock().contains_key(id) || self.store.is_free(id)
    }

    // ------------------------------------------------- the server's own tools (C3)

    /// The holder's file `id` (`chat:<id>` or the bare id) a tool works on, and
    /// where its bytes are: the one way a tool of the server's finds its input, so
    /// another holder's file (another token's, another end user's) is never found,
    /// as by `Files::read`.
    pub fn input(&self, id: &str) -> Option<(FileRecord, PathBuf)> {
        let record = self.store.get_now(&self.holder.key, ai_harness::bare_id(id))?;
        let path = self.store.path_of(&record);
        Some((record, path))
    }

    /// The holder's file `id` and its bytes, when they are no more than `max`
    /// (`Files::read`): a picture a tool shows the model.
    pub async fn read_input(&self, id: &str, max: u64) -> Result<(FileRecord, Vec<u8>), FileError> {
        self.store.read(&self.holder.key, ai_harness::bare_id(id), max).await
    }

    /// The most one file a tool makes may hold: the holder's room, the token's and
    /// one file's limit. What it holds already is counted when the file is taken in.
    pub fn room_for_one(&self) -> u64 {
        self.holder.room.min(self.holder.token_room).min(self.store.config().max_file_bytes())
    }

    /// A place in the store's temporary directory for a file a tool makes (a
    /// conversion, a frame, a job's output fetched from AI-Router, a download),
    /// held to [`Self::room_for_one`]. It is outside the uploads' spool and its
    /// limit, so the writer keeps to the cap, and it is removed when dropped unless
    /// it was taken in ([`Self::keep`]): a tool that fails, or a turn that is
    /// stopped, leaves nothing there.
    pub fn scratch(&self) -> Result<Scratch, FileError> {
        Ok(Scratch { path: Some(self.store.temp_path()?), cap: self.room_for_one() })
    }

    /// What a tool wrote into `scratch` taken in as a file the turn made (by a
    /// rename: it is never read into memory), named `name`: the holder's in the
    /// store, under a new id, told in the turn's `files` as what the tools made.
    /// More than the scratch's cap, or than the holder's room, is refused and
    /// removed.
    pub async fn keep(&self, mut scratch: Scratch, name: &str, mime: &str, kind: Kind) -> Result<FileRecord, FileError> {
        let path = scratch.path.take().ok_or_else(|| FileError::Failed("the scratch was taken in already".to_string()))?;
        let bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(u64::MAX);
        if bytes > scratch.cap {
            let _ = std::fs::remove_file(&path);
            return Err(FileError::TooLarge);
        }
        let id = crate::files::new_id();
        match self.store.adopt(&self.holder, Some(&id), path.clone(), name, mime, kind).await {
            Ok(record) => {
                self.made.lock().insert(record.id.clone(), Made { row: record.row(), stored: true });
                Ok(record)
            }
            Err(error) => {
                // What `adopt` did not move or remove.
                let _ = std::fs::remove_file(&path);
                Err(error)
            }
        }
    }

    /// `bytes` a tool has in hand (a generated picture, which AI-Router answers in
    /// its JSON) kept as a file the turn made, as [`Self::keep`] keeps a written one.
    pub async fn keep_bytes(&self, bytes: &[u8], name: &str, mime: &str, kind: Kind) -> Result<FileRecord, FileError> {
        let record = self.store.put(&self.holder, Some(&crate::files::new_id()), bytes, name, mime, kind).await?;
        self.made.lock().insert(record.id.clone(), Made { row: record.row(), stored: true });
        Ok(record)
    }
}

/// A file of the store's temporary directory a tool writes what it makes into
/// (`TurnFiles::scratch`): removed when dropped, unless taken in.
pub struct Scratch {
    path: Option<PathBuf>,
    cap: u64,
}

impl Scratch {
    pub fn path(&self) -> &std::path::Path {
        self.path.as_deref().expect("a scratch is a path until it is taken in")
    }

    /// The most it may hold.
    pub fn cap(&self) -> u64 {
        self.cap
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[async_trait::async_trait]
impl ai_harness::ChatFiles for TurnFiles {
    fn find(&self, _uid: u32, id: &str) -> Result<Option<(String, FileRow)>, String> {
        let id = ai_harness::bare_id(id);
        if let Some(record) = self.store.get_now(&self.holder.key, id) {
            return Ok(Some((self.session.clone(), record.row())));
        }
        // Said and not written yet: found, and its bytes are not there.
        Ok(self.made.lock().get(id).map(|made| (self.session.clone(), made.row.clone())))
    }

    fn list(&self, _uid: u32, session_id: &str) -> Result<Vec<ListedFile>, String> {
        if session_id != self.session {
            return Ok(Vec::new());
        }
        let made: Vec<String> = self.made.lock().iter().filter(|(_, made)| made.stored).map(|(id, _)| id.clone()).collect();
        let mut listed: Vec<ListedFile> = made.iter().filter_map(|id| self.store.get_now(&self.holder.key, id)).map(|record| ListedFile { row: record.row(), made_by: Maker::Assistant }).collect();
        listed.extend(self.given.lock().iter().rev().map(|record| ListedFile { row: record.row(), made_by: Maker::User }));
        Ok(listed)
    }

    fn path_of(&self, session_id: &str, id: &str) -> Option<PathBuf> {
        if session_id != self.session {
            return None;
        }
        self.store.get_now(&self.holder.key, id).map(|record| self.store.path_of(&record))
    }

    fn staged(&self, _uid: u32, _id: &str) -> Option<StagedFile> {
        None
    }

    /// The bytes kept in the store as the holder's file `id`, with what the tool
    /// said of it (`append`) when it said it first. The room is the holder's and
    /// the token's (`files_bytes`), taken in the transaction that records the
    /// file: tools that write at once never pass it together, and one that finds
    /// no room keeps nothing. An id of the holder's this turn did not make is
    /// not written over.
    async fn write_bytes(&self, _session_id: &str, id: &str, bytes: &[u8]) -> bool {
        if !self.writable(id) {
            return false;
        }
        let told = self.made.lock().get(id).map(|made| made.row.clone());
        let (name, mime, kind) = match &told {
            Some(row) => (row.name.clone(), row.mime.clone(), told_kind(&row.kind, &row.mime)),
            None => (id.to_string(), "application/octet-stream".to_string(), Kind::Document),
        };
        match self.store.put(&self.holder, Some(id), bytes, &name, &mime, kind).await {
            Ok(record) => {
                let mut made = self.made.lock();
                let entry = made.entry(id.to_string()).or_insert_with(|| Made { row: record.row(), stored: false });
                entry.stored = true;
                entry.row.size = record.bytes as i64;
                true
            }
            Err(error) => {
                tracing::warn!(code = error.code(), "a tool's file was not kept");
                false
            }
        }
    }

    fn append(&self, _message_id: &str, id: Option<&str>, kind: &str, name: &str, mime: &str, size: i64) -> Result<String, String> {
        let id = id.map(str::to_string).unwrap_or_else(crate::files::new_id);
        if !self.writable(&id) {
            return Err("その id のファイルは、このターンのものではありません".to_string());
        }
        let row = FileRow { id: id.clone(), name: crate::files::clean_name(name), mime: crate::files::sniff::clean_mime(mime), kind: kind.to_string(), size };
        let mut made = self.made.lock();
        let stored = made.get(&id).is_some_and(|made| made.stored);
        if stored {
            self.store.describe(&self.holder.key, &id, &row.name, &row.mime, told_kind(kind, &row.mime));
        }
        let size = made.get(&id).filter(|made| made.stored).map_or(size, |made| made.row.size);
        made.insert(id.clone(), Made { row: FileRow { size, ..row }, stored });
        Ok(id)
    }
}

/// The store's kind of what a tool said (`image`, `text`, `document`), with its
/// type for the sound and the video the loop calls documents.
fn told_kind(kind: &str, mime: &str) -> Kind {
    match Kind::parse(kind).unwrap_or(Kind::Document) {
        Kind::Document if mime.starts_with("audio/") => Kind::Audio,
        Kind::Document if mime.starts_with("video/") => Kind::Video,
        kind => kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_harness::ChatFiles;

    /// The store of a test's own, over `room` bytes for the holder `token/alice`.
    fn turn_files(room: u64) -> (TurnFiles, Files, std::path::PathBuf) {
        let dir = crate::db::test_dir();
        let config = crate::config::Config::parse(&format!("[server]\nlisten = \"127.0.0.1:0\"\ndata_dir = \"{}\"\n", dir.display())).unwrap();
        let store = Files::open(Db::open_in_memory(), config.files).unwrap();
        let holder = Holder { token: "token".into(), key: "token/alice".into(), room, token_room: room, ttl_ms: 60_000 };
        (TurnFiles::new(store.clone(), holder, "turn_a".into()), store, dir)
    }

    /// What a tool makes is kept in the store as the holder's, under the id the
    /// model reads it by, as its bytes come: read back by the turn, listed as the
    /// assistant's, kept after the turn (`settle` names it), within the room.
    #[tokio::test]
    async fn a_tools_file_is_the_holders_in_the_store_from_its_bytes_on() {
        let (files, store, dir) = turn_files(10);
        let id = files.append("m", None, "image", "../plot.png", "image/png", 8).unwrap();
        assert!(id.starts_with("file_") && id.len() == 37, "{id}");
        assert!(files.write_bytes("turn_a", &id, b"12345678").await);
        let path = files.path_of("turn_a", &id).expect("its bytes are in the store");
        assert_eq!(std::fs::read(&path).unwrap(), b"12345678");
        assert_eq!(files.find(0, &format!("chat:{id}")).unwrap().unwrap().1.name, "plot.png", "the name's last part only");
        assert_eq!(files.list(0, "turn_a").unwrap().len(), 1);
        assert!(files.list(0, "turn_b").unwrap().is_empty() && files.path_of("turn_b", &id).is_none(), "another turn's are not found");
        assert!(!files.write_bytes("turn_a", "f2", b"abc").await, "past the holder's room");
        assert!(files.write_bytes("turn_a", &id, b"0123456789").await, "a file written again counts once");
        // The bytes first, then what they are (a search's way, an MCP tool's).
        assert!(!files.write_bytes("turn_a", "later", b"x").await, "no room left");
        let (kept, lost) = files.settle();
        assert_eq!((kept.len(), kept[0].id.as_str(), kept[0].bytes, kept[0].filename.as_str(), kept[0].purpose.as_str()), (1, id.as_str(), 10, "plot.png", "output"));
        assert!(lost.is_empty());
        assert!(store.get_now("token/alice", &id).is_some(), "kept after the turn, until it runs out");
        assert!(store.get_now("token/bob", &id).is_none(), "the holder's alone");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The bytes may come before what the tool says of them; a file said and never
    /// written is named as not kept; a search's thumbnails are kept and not named.
    #[tokio::test]
    async fn the_bytes_and_the_row_come_in_either_order() {
        let (files, store, dir) = turn_files(1 << 20);
        let id = "7d6a1f2e-0000-4000-8000-000000000001";
        assert!(files.write_bytes("turn_a", id, b"%PDF-1.7").await);
        assert_eq!(store.get_now("token/alice", id).unwrap().name, id, "a name till the tool says one");
        files.append("m", Some(id), "document", "report.pdf", "application/pdf", 8).unwrap();
        let record = store.get_now("token/alice", id).unwrap();
        assert_eq!((record.name.as_str(), record.mime.as_str(), record.bytes), ("report.pdf", "application/pdf", 8));
        files.append("m", None, "image", "never.png", "image/png", 3).unwrap();
        let thumb = "7d6a1f2e-0000-4000-8000-000000000002";
        assert!(files.write_bytes("turn_a", thumb, b"\x89PNG").await);
        files.append("m", Some(thumb), "image", &format!("{}1.webp", ai_harness::SEARCH_THUMBNAIL_PREFIX), "image/webp", 4).unwrap();
        let (kept, lost) = files.settle();
        assert_eq!(kept.iter().map(|file| file.id.as_str()).collect::<Vec<_>>(), [id]);
        assert_eq!(lost, ["never.png"]);
        assert!(store.get_now("token/alice", thumb).is_some(), "the thumbnail is read by its id after the turn");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A file of the holder's that this turn did not make is not written over,
    /// whatever id a tool gives; another holder's id is not taken either.
    #[tokio::test]
    async fn a_tool_writes_over_no_file_it_did_not_make() {
        let (files, store, dir) = turn_files(1 << 20);
        let theirs = Holder { token: "token".into(), key: "token/bob".into(), room: 1 << 20, token_room: 1 << 20, ttl_ms: 60_000 };
        let bobs = store.put(&theirs, None, b"bob's", "bob.txt", "text/plain", Kind::Text).await.unwrap();
        let mine = store.put(files.holder(), None, b"mine", "mine.txt", "text/plain", Kind::Text).await.unwrap();
        for id in [&mine.id, &bobs.id] {
            assert!(!files.write_bytes("turn_a", id, b"over").await, "{id}");
            assert!(files.append("m", Some(id), "text", "x", "text/plain", 4).is_err(), "{id}");
        }
        assert_eq!(store.read("token/alice", &mine.id, 100).await.unwrap().1, b"mine");
        assert_eq!(store.read("token/bob", &bobs.id, 100).await.unwrap().1, b"bob's");
        assert!(files.find(0, &bobs.id).unwrap().is_none(), "another holder's is not found");
        assert!(files.find(0, &mine.id).unwrap().is_some(), "the holder's own is, for the model to name");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Tools of one turn that write at once never pass the room together: it is
    /// taken in the transaction that records each file.
    #[tokio::test]
    async fn tools_that_write_at_once_keep_to_the_room() {
        let (files, store, dir) = turn_files(100);
        let files = Arc::new(files);
        let writes: Vec<_> = (0..16)
            .map(|at| {
                let files = files.clone();
                tokio::spawn(async move { files.write_bytes("turn_a", &format!("file_{at:032x}"), &[at as u8; 30]).await })
            })
            .collect();
        let mut kept = 0;
        for write in writes {
            kept += usize::from(write.await.unwrap());
        }
        assert_eq!(kept, 3, "30 bytes each in a room of 100");
        assert_eq!(store.held(), 90);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What a tool writes for the turn (C3): a scratch dropped leaves nothing; one
    /// past its cap is refused and removed; one kept is the holder's file, moved
    /// rather than copied, told as the turn's; a tool's input is the holder's file
    /// alone.
    #[tokio::test]
    async fn a_tools_scratch_is_kept_whole_or_not_at_all() {
        let (files, store, dir) = turn_files(100);
        let scratch = files.scratch().unwrap();
        std::fs::write(scratch.path(), b"x").unwrap();
        let path = scratch.path().to_path_buf();
        drop(scratch);
        assert!(!path.exists(), "a scratch nobody kept is gone");

        let scratch = files.scratch().unwrap();
        assert_eq!(scratch.cap(), 100, "the holder's room");
        std::fs::write(scratch.path(), [0u8; 101]).unwrap();
        let path = scratch.path().to_path_buf();
        assert!(matches!(files.keep(scratch, "big.bin", "application/octet-stream", Kind::Document).await, Err(FileError::TooLarge)));
        assert!(!path.exists(), "what was past the cap is removed");

        let scratch = files.scratch().unwrap();
        std::fs::write(scratch.path(), b"hello").unwrap();
        let path = scratch.path().to_path_buf();
        let record = files.keep(scratch, "../made.txt", "text/plain", Kind::Text).await.unwrap();
        assert_eq!((record.name.as_str(), record.bytes), ("made.txt", 5));
        assert!(!path.exists(), "taken in by a rename");
        assert_eq!(store.read("token/alice", &record.id, 100).await.unwrap().1, b"hello");
        let pictured = files.keep_bytes(b"\x89PNG", "p.png", "image/png", Kind::Image).await.unwrap();
        let (kept, lost) = files.settle();
        assert_eq!((kept.len(), lost.len()), (2, 0), "told as what the turn made");
        assert!(kept.iter().any(|file| file.id == pictured.id));

        assert_eq!(files.input(&format!("chat:{}", record.id)).map(|(found, _)| found.id), Some(record.id.clone()));
        let bob = Holder { token: "token".into(), key: "token/bob".into(), room: 100, token_room: 100, ttl_ms: 60_000 };
        let bobs = store.put(&bob, None, b"bob's", "bob.txt", "text/plain", Kind::Text).await.unwrap();
        assert!(files.input(&bobs.id).is_none(), "another holder's file is not a tool's input");
        assert!(files.read_input(&bobs.id, 100).await.is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What the machine says of AI-Router's services is what AI-Router said for the
    /// turn's token: a service it may use that AI-Router found up, or not (not
    /// asked yet is not offered: C6); nothing known without AI-Router.
    #[test]
    fn ai_routers_services_are_what_it_said() {
        let capabilities: ai_router_client::Capabilities = serde_json::from_value(serde_json::json!({
            "router": {"version": "0.2.0"},
            "token": {"id": "t", "name": "chat", "default_class": "interactive", "max_class": "interactive", "classes": ["interactive"],
                      "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}, "rate_per_minute": 60, "external_providers": false, "files_bytes": 0, "files_ttl_seconds": 60},
            "services": [{"kind": "whisper", "state": "up", "rows": 1, "up": 1}, {"kind": "music", "state": "down", "rows": 1, "up": 0}, {"kind": "search", "state": "unknown", "rows": 0, "up": 0}],
            "rows": [], "bundles": [], "tools": {"providers": {}}
        }))
        .unwrap();
        let client = ai_router_client::RouterClient::of(&reqwest::Client::new(), "http://127.0.0.1:1", "air_x").unwrap();
        let router = RouterSide::new(client, Arc::new(capabilities), Arc::new(tokio::sync::Semaphore::new(1)), ai_contract::lease::LeaseClass::Interactive);
        assert!(!router.keeps_files());
        let reach = ChatReach { deployment: Arc::default(), router: Some(Arc::new(router)) };
        assert_eq!(reach.router_service(ServiceKind::Whisper), Some(true));
        assert_eq!(reach.router_service(ServiceKind::Search), Some(false), "not asked yet by AI-Router is not offered");
        assert_eq!(reach.router_service(ServiceKind::Music), Some(false), "found down");
        assert_eq!(reach.router_service(ServiceKind::ImageGen), Some(false), "not the token's");
        let alone = ChatReach { deployment: Arc::default(), router: None };
        assert_eq!(alone.router_service(ServiceKind::Whisper), None);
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
