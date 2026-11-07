//! What the harness asks of the app that runs it, as the router answers:
//! the settings of a turn, the cards waiting for a click (in `router.db`), the
//! files of a turn (the file store), and what answers (the liveness round).
//!
//! The harness takes these as traits (`ai_harness::ports`); RAG-System answers
//! them with SQLite and its pools, and the router with its own tables.

use crate::db::Db;
use crate::files::FileStore;
use crate::liveness::{Liveness, Reach};
use crate::policy::Policy;
use crate::sniff::Kind;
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

/// The settings a turn runs with: what was made of the token's table and policy
/// when it began. A change of the table in the middle of a turn is the next
/// turn's.
pub struct RunSettings(pub Arc<ai_harness::TurnSettings>);

impl CurrentSettings for RunSettings {
    fn current(&self) -> Arc<ai_harness::TurnSettings> {
        self.0.clone()
    }
}

/// What answers: the round's findings. A row the round has not looked at is
/// taken to answer, as the compatible API takes it.
pub struct RouterReach {
    pub liveness: Arc<Liveness>,
    /// What the machine says to the harness: the router's file.
    pub deployment: Arc<ai_harness::FixedDeployment>,
}

impl ai_router_core::row_choice::RowLiveness for RouterReach {
    fn answers(&self, service: &str, url: &str) -> bool {
        self.liveness.reach_of(service, url) != Reach::Down
    }
}

impl Reachability for RouterReach {
    fn deployment(&self) -> &dyn ai_harness::Deployment {
        self.deployment.as_ref()
    }

    fn music_capabilities(&self, _service: &str, _url: &str) -> Option<ai_router_core::ai_service_client::music::MusicCapabilities> {
        None
    }
}

/// The cards waiting for a click, in `router.db` (the table `cards`). A card
/// is the token's (and its end user's): nobody else takes it.
pub struct RouterPending {
    pub db: Db,
    pub users: Arc<Users>,
    pub ttl: Duration,
}

impl RouterPending {
    fn owner(&self, uid: u32) -> Result<String, String> {
        self.users.owner_of(uid).ok_or_else(|| "nobody holds this user".to_string())
    }
}

impl RouterPending {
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

impl PendingStore for RouterPending {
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

/// A file a tool made in the turn that is not yet in the store: its bytes are
/// in a file of the store's temporary directory, and its row says what it is.
struct Made {
    path: Option<PathBuf>,
    row: FileRow,
}

/// The files of a turn: what the caller gave it (`input.files`) and what its
/// tools made. They are the token's files in the store; a file the tools made
/// is kept there under the name the model read it by when the turn ends
/// (`settle`).
pub struct TurnFiles {
    pub store: FileStore,
    /// Whose files they are in the store.
    pub holder: String,
    pub policy: Policy,
    /// What stands for the conversation: the turn.
    pub session: String,
    given: Mutex<Vec<(FileRow, PathBuf)>>,
    made: Mutex<HashMap<String, Made>>,
    /// The ids of the files a job made for the turn, which are in the store
    /// already.
    produced: Mutex<Vec<String>>,
}

fn kind_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Image => "image",
        Kind::Text => "text",
        Kind::Audio | Kind::Video => "document",
    }
}

fn row_of(record: &crate::files::FileRecord) -> FileRow {
    FileRow { id: record.id.clone(), name: record.name.clone(), mime: record.mime.clone(), kind: kind_of(record.kind).to_string(), size: record.bytes as i64 }
}

impl TurnFiles {
    pub fn new(store: FileStore, holder: String, policy: Policy, session: String) -> Self {
        Self { store, holder, policy, session, given: Mutex::default(), made: Mutex::default(), produced: Mutex::default() }
    }

    /// A file of the token that the user gave the turn.
    pub fn give(&self, record: &crate::files::FileRecord) {
        let path = self.store.path_of(record);
        self.given.lock().push((row_of(record), path));
    }

    /// A file a job made for the turn is in the store already: it is told with
    /// the turn's files when the turn ends.
    pub fn produced(&self, id: &str) {
        self.produced.lock().push(id.to_string());
    }

    /// The files a job made for the turn, as the store has them.
    pub fn produced_records(&self) -> Vec<crate::files::FileRecord> {
        let ids = self.produced.lock().clone();
        ids.iter().filter_map(|id| self.store.get_now(&self.holder, id)).collect()
    }

    /// The files the turn's tools made, as they are now.
    pub fn made_files(&self) -> Vec<FileRow> {
        self.made.lock().values().map(|made| made.row.clone()).collect()
    }

    /// Keeps what the turn's tools made in the store, under the ids the model
    /// read them by. Returns the files kept (`kind` is the store's) and the
    /// ones it could not keep.
    pub async fn settle(&self) -> (Vec<crate::files::FileRecord>, Vec<String>) {
        let made: Vec<(String, Made)> = self.made.lock().drain().collect();
        let (mut kept, mut lost) = (Vec::new(), Vec::new());
        for (id, made) in made {
            let Some(path) = made.path else {
                lost.push(made.row.name);
                continue;
            };
            let kind = Kind::parse(&made.row.kind).unwrap_or(Kind::Text);
            match self.store.adopt_output_as(&id, &self.holder, &self.policy, path.clone(), &made.row.name, kind, &made.row.mime).await {
                Ok(record) => kept.push(record),
                Err(error) => {
                    tracing::warn!(error = %error.code(), "a file a tool made was not kept");
                    let _ = tokio::fs::remove_file(&path).await;
                    lost.push(made.row.name);
                }
            }
        }
        (kept, lost)
    }
}

#[async_trait::async_trait]
impl ai_harness::ChatFiles for TurnFiles {
    fn find(&self, _uid: u32, id: &str) -> Result<Option<(String, FileRow)>, String> {
        let id = id.trim().strip_prefix("file:").unwrap_or(id.trim());
        if let Some((row, _)) = self.given.lock().iter().find(|(row, _)| row.id == id) {
            return Ok(Some((self.session.clone(), row.clone())));
        }
        if let Some(made) = self.made.lock().get(id) {
            return Ok(Some((self.session.clone(), made.row.clone())));
        }
        // A file of the token's that the caller did not hand this turn: the
        // token's own, so the model may name it.
        Ok(self.store.get_now(&self.holder, id).map(|record| (self.session.clone(), row_of(&record))))
    }

    fn list(&self, _uid: u32, session_id: &str) -> Result<Vec<ListedFile>, String> {
        if session_id != self.session {
            return Ok(Vec::new());
        }
        let mut listed: Vec<ListedFile> = self.made.lock().values().map(|made| ListedFile { row: made.row.clone(), made_by: Maker::Assistant }).collect();
        listed.extend(self.given.lock().iter().rev().map(|(row, _)| ListedFile { row: row.clone(), made_by: Maker::User }));
        Ok(listed)
    }

    fn path_of(&self, session_id: &str, id: &str) -> Option<PathBuf> {
        if session_id != self.session {
            return None;
        }
        if let Some(made) = self.made.lock().get(id) {
            return made.path.clone();
        }
        if let Some((_, path)) = self.given.lock().iter().find(|(row, _)| row.id == id) {
            return Some(path.clone());
        }
        self.store.get_now(&self.holder, id).map(|record| self.store.path_of(&record))
    }

    fn staged(&self, _uid: u32, _id: &str) -> Option<StagedFile> {
        None
    }

    async fn write_bytes(&self, _session_id: &str, id: &str, bytes: &[u8]) -> bool {
        let room = self.store.room_left(&self.holder, &self.policy).await.unwrap_or(0);
        if (bytes.len() as u64) > room {
            return false;
        }
        let Ok(path) = self.store.temp_path() else {
            return false;
        };
        if tokio::fs::write(&path, bytes).await.is_err() {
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
        let id = id.map(str::to_string).unwrap_or_else(|| format!("file_{}", rand_hex()));
        let mut made = self.made.lock();
        let entry = made.entry(id.clone()).or_insert_with(|| Made { path: None, row: FileRow { id: id.clone(), name: String::new(), mime: String::new(), kind: String::new(), size: 0 } });
        entry.row = FileRow { id: id.clone(), name: crate::files::clean_name(name), mime: mime.to_string(), kind: kind.to_string(), size: if size > 0 { size } else { entry.row.size } };
        Ok(id)
    }
}

fn rand_hex() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}
