//! The file store (ai-router-2026-11-01.md section 8): where the router keeps,
//! for a while, the files it is asked to work on and the files its jobs make.
//!
//! The plan's rule is that the router keeps only what it is working on, so
//! the store is small and temporary: each token has a room (`files_bytes`) and a
//! time (`files_ttl_seconds`), the same content is kept once, what has expired
//! is swept, and past the whole store's limit the oldest files go. A caller
//! that wants a file kept keeps it itself.
//!
//! - A file is read by its holder only: the token, or for a short token its end
//!   user ([`owner_of`]). A file of another holder is "not found", not
//!   "forbidden", so its id says nothing.
//! - What a file is, is looked at in its bytes ([`crate::sniff`]); what a
//!   caller calls it is not believed.
//! - The bytes are named by their SHA-256 in the store's directory. Two holders
//!   of the same content share one copy, and each holds a row for it that
//!   counts in his own room.
//! - What was made from a file's content (a transcript) is remembered by the
//!   content's hash ([`FileStore::memo_get`]), for the holder who had it made, so
//!   the same file is not worked on twice.
//! - Nothing of a file's content is logged.

use crate::api::ApiError;
use crate::config::FilesConfig;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::policy::Policy;
use crate::sniff::{self, Kind};
use crate::tokens::TokenRecord;
use crate::util::now_ms;
use axum::http::StatusCode;
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

/// The longest name kept for a file.
const NAME_MAX_CHARS: usize = 128;
/// The most a list of a holder's files shows.
pub const LIST_MAX: usize = 200;
/// The largest note of what was made from a file (a transcript of hours).
const MEMO_MAX_BYTES: usize = 4 << 20;

/// Who holds files: the token, and for a short token its end user too, so
/// that two users of one app do not read each other's files; the one place that
/// names the holder is this one.
pub fn owner_of(token: &TokenRecord) -> String {
    holder_of(&token.id, token.end_user.as_deref())
}

/// The holder of `end_user` of the token `token_id` (none: the token's own).
/// The id has no `/` in it, so the first `/` of the key always ends it
/// (`tokens::end_user_name`).
pub fn holder_of(token_id: &str, end_user: Option<&str>) -> String {
    match end_user {
        Some(end_user) => format!("{token_id}/{end_user}"),
        None => token_id.to_string(),
    }
}

/// Where a file came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Upload,
    Output,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Origin::Upload => "upload",
            Origin::Output => "output",
        }
    }
}

/// A file as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    pub id: String,
    pub owner: String,
    pub sha256: String,
    pub bytes: u64,
    pub name: String,
    pub mime: String,
    pub kind: Kind,
    pub origin: Origin,
    pub job_id: Option<String>,
    pub created_at: i64,
    pub expires_at: i64,
}

/// What a caller is told of a file: OpenAI's file object, with the router's own
/// fields. Times are seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct FileObject {
    pub id: String,
    /// Always `file`.
    #[cfg_attr(test, ts(type = "\"file\""))]
    pub object: String,
    pub bytes: u64,
    pub created_at: i64,
    pub expires_at: i64,
    pub filename: String,
    /// `input` (the caller's upload) or `output` (what a job or a tool made).
    #[cfg_attr(test, ts(type = "\"input\" | \"output\""))]
    pub purpose: String,
    pub mime_type: String,
    /// `audio`, `video`, `image` or `text`.
    pub kind: String,
    pub sha256: String,
}

impl FileRecord {
    pub fn object(&self) -> FileObject {
        FileObject {
            id: self.id.clone(),
            object: "file".to_string(),
            bytes: self.bytes,
            created_at: self.created_at / 1000,
            expires_at: self.expires_at / 1000,
            filename: self.name.clone(),
            purpose: match self.origin {
                Origin::Upload => "input",
                Origin::Output => "output",
            }
            .to_string(),
            mime_type: self.mime.clone(),
            kind: self.kind.as_str().to_string(),
            sha256: self.sha256.clone(),
        }
    }

    pub fn json(&self) -> Value {
        serde_json::to_value(self.object()).unwrap_or_else(|_| json!({}))
    }
}

/// Why a file was not taken or made.
#[derive(Debug)]
pub enum FileError {
    /// The token has no file store (`files_bytes` is 0).
    NotAllowed,
    /// The token's room, or the whole store, has no room for it.
    Full,
    /// One file is larger than one file may be.
    TooLarge,
    /// The bytes are not a kind of file the router works on.
    Unsupported,
    /// The callers' uploads in flight are at their limit (the token's, or the temporary room in all).
    Busy,
    /// The store could not be written or read.
    Failed(String),
}

impl FileError {
    pub fn api(&self) -> ApiError {
        match self {
            FileError::NotAllowed => ApiError::new(StatusCode::FORBIDDEN, "files_not_allowed"),
            FileError::Full => ApiError::new(StatusCode::INSUFFICIENT_STORAGE, "files_full"),
            FileError::TooLarge => ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large"),
            FileError::Unsupported => ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media"),
            FileError::Busy => ApiError::new(StatusCode::TOO_MANY_REQUESTS, "uploads_busy").retry_after(5),
            FileError::Failed(what) => {
                tracing::error!(%what, "the file store failed");
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
        }
    }

    /// The code a job that could not store its output fails with.
    pub fn code(&self) -> &'static str {
        match self {
            FileError::NotAllowed => "files_not_allowed",
            FileError::Full => "files_full",
            FileError::TooLarge => "file_too_large",
            FileError::Unsupported => "unsupported_media",
            FileError::Busy => "uploads_busy",
            FileError::Failed(_) => "internal",
        }
    }
}

impl From<Error> for FileError {
    fn from(error: Error) -> Self {
        FileError::Failed(error.to_string())
    }
}

impl From<std::io::Error> for FileError {
    fn from(error: std::io::Error) -> Self {
        FileError::Failed(error.to_string())
    }
}

#[derive(Clone)]
pub struct FileStore {
    db: Db,
    root: PathBuf,
    config: FilesConfig,
    intake: Arc<Intake>,
}

/// The files being received and not yet kept, by token and in all: a caller cannot make the temporary
/// directory grow by sending many at once (`[files] uploads_per_token`, `spool_mb`;
/// ai-router-security-review-2026-11-01.md RS-8). A file is counted from the moment it starts to come
/// until it is kept or dropped (`Hold`).
#[derive(Default)]
struct Intake {
    per_token: parking_lot::Mutex<std::collections::HashMap<String, usize>>,
    bytes: std::sync::atomic::AtomicU64,
}

/// One request's place in [`Intake`] (the files of one request share it): its token's count and
/// the bytes its files have written, given back when the last of them goes.
pub struct Hold {
    intake: Arc<Intake>,
    token: String,
    bytes: std::sync::atomic::AtomicU64,
}

impl Hold {
    /// `more` bytes written, if the room in all has them.
    fn grow(&self, more: u64, room: u64) -> std::result::Result<(), FileError> {
        use std::sync::atomic::Ordering::SeqCst;
        let after = self.intake.bytes.fetch_add(more, SeqCst).saturating_add(more);
        self.bytes.fetch_add(more, SeqCst);
        if after > room {
            return Err(FileError::Busy);
        }
        Ok(())
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.intake.bytes.fetch_sub(self.bytes.load(std::sync::atomic::Ordering::SeqCst), std::sync::atomic::Ordering::SeqCst);
        let mut tokens = self.intake.per_token.lock();
        if let Some(count) = tokens.get_mut(&self.token) {
            *count -= 1;
            if *count == 0 {
                tokens.remove(&self.token);
            }
        }
    }
}

/// A file being received: written to the store's own temporary directory,
/// hashed on the way, and no larger than what its holder may bring. Whatever
/// ends it short removes the file.
pub struct Spool {
    path: Option<PathBuf>,
    file: Option<tokio::fs::File>,
    hasher: Sha256,
    bytes: u64,
    head: Vec<u8>,
    max_file: u64,
    room: u64,
    hold: Option<Arc<Hold>>,
    spool_room: u64,
}

impl Spool {
    /// Take `chunk`; an error when it takes the file past the one-file limit
    /// ([`FileError::TooLarge`]) or past the room it was given ([`FileError::Full`]).
    pub async fn write(&mut self, chunk: &[u8]) -> std::result::Result<(), FileError> {
        self.bytes = self.bytes.saturating_add(chunk.len() as u64);
        if self.bytes > self.max_file {
            return Err(FileError::TooLarge);
        }
        if self.bytes > self.room {
            return Err(FileError::Full);
        }
        if let Some(hold) = self.hold.as_ref() {
            hold.grow(chunk.len() as u64, self.spool_room)?;
        }
        if self.head.len() < sniff::HEAD_BYTES {
            let take = (sniff::HEAD_BYTES - self.head.len()).min(chunk.len());
            self.head.extend_from_slice(&chunk[..take]);
        }
        self.hasher.update(chunk);
        let file = self.file.as_mut().ok_or_else(|| FileError::Failed("the spool is closed".to_string()))?;
        file.write_all(chunk).await?;
        Ok(())
    }

    /// The bytes so far.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub async fn finish(mut self) -> std::result::Result<Spooled, FileError> {
        if let Some(mut file) = self.file.take() {
            file.flush().await?;
        }
        let digest = std::mem::take(&mut self.hasher).finalize();
        Ok(Spooled { path: self.path.take(), sha256: hex::encode(digest), bytes: self.bytes, head: std::mem::take(&mut self.head), _hold: self.hold.take() })
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A file that has been received whole and is not in the store yet: a
/// working file for a caller that uses it once ([`Self::path`]), or what
/// [`FileStore::commit`] makes a stored file of. Removed when dropped,
/// unless the store has taken it.
pub struct Spooled {
    path: Option<PathBuf>,
    pub sha256: String,
    pub bytes: u64,
    pub head: Vec<u8>,
    /// Its place among the files being received, until it is kept or dropped.
    _hold: Option<Arc<Hold>>,
}

impl Spooled {
    pub fn path(&self) -> &Path {
        self.path.as_deref().expect("a spooled file that is not taken has its path")
    }

    /// What the bytes are, if they are a kind the router works on.
    pub fn sniffed(&self) -> Option<sniff::Sniffed> {
        sniff::sniff(&self.head)
    }
}

impl Drop for Spooled {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A name a caller gave, as a name to show: the last part of a path, without
/// control characters, not too long; `file` when nothing is left.
pub fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last.chars().filter(|ch| !ch.is_control()).take(NAME_MAX_CHARS).collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".to_string()
    } else {
        cleaned
    }
}

fn new_id() -> String {
    let mut bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("file_{}", hex::encode(bytes))
}

fn record_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<FileRecord> {
    let kind: String = row.get(6)?;
    let origin: String = row.get(7)?;
    Ok(FileRecord {
        id: row.get(0)?,
        owner: row.get(1)?,
        sha256: row.get(2)?,
        bytes: row.get::<_, i64>(3)?.max(0) as u64,
        name: row.get(4)?,
        mime: row.get(5)?,
        kind: Kind::parse(&kind).unwrap_or(Kind::Audio),
        origin: if origin == "output" { Origin::Output } else { Origin::Upload },
        job_id: row.get(8)?,
        created_at: row.get(9)?,
        expires_at: row.get(10)?,
    })
}

const COLUMNS: &str = "id, owner, sha256, bytes, name, mime, kind, origin, job_id, created_at, expires_at";

impl FileStore {
    /// A store in `root`, whose directories are made when they are first
    /// written to.
    pub fn new(db: Db, root: PathBuf, config: FilesConfig) -> Self {
        Self { db, root, config, intake: Arc::default() }
    }

    /// [`Self::new`] for the server: the directories made now, private to the
    /// user, the temporary files of a run that was killed removed, and the
    /// copies no row holds (a crash between the two) removed.
    pub fn open(db: Db, root: PathBuf, config: FilesConfig) -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        for dir in [root.clone(), root.join("blobs"), root.join("tmp")] {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        }
        let store = Self { db, root, config, intake: Arc::default() };
        for entry in std::fs::read_dir(store.tmp_dir())? {
            let _ = std::fs::remove_file(entry?.path());
        }
        store.remove_unheld_blobs()?;
        Ok(store)
    }

    pub fn config(&self) -> &FilesConfig {
        &self.config
    }

    /// The store's directory.
    #[cfg(test)]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    fn blob_path(&self, sha256: &str) -> PathBuf {
        self.root.join("blobs").join(&sha256[..2.min(sha256.len())]).join(sha256)
    }

    fn remove_unheld_blobs(&self) -> Result<()> {
        let blobs = self.root.join("blobs");
        let Ok(shards) = std::fs::read_dir(&blobs) else {
            return Ok(());
        };
        for shard in shards.flatten() {
            let Ok(entries) = std::fs::read_dir(shard.path()) else {
                continue;
            };
            for entry in entries.flatten() {
                let sha = entry.file_name().to_string_lossy().to_string();
                let held = self.db.with(|conn| Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE sha256 = ?1)", [&sha], |row| row.get::<_, bool>(0))?))?;
                if !held {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        Ok(())
    }

    /// A new temporary path in the store's own directory, for a job to write
    /// to and [`Self::adopt`] when it is done (the same filesystem as the copies,
    /// so taking it in is a rename).
    pub fn temp_path(&self) -> std::result::Result<PathBuf, FileError> {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(self.tmp_dir())?;
        let mut bytes = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        Ok(self.tmp_dir().join(hex::encode(bytes)))
    }

    /// Start receiving a file of at most `room` bytes (and at most one file's
    /// limit).
    pub async fn spool(&self, room: u64) -> std::result::Result<Spool, FileError> {
        let path = self.temp_path()?;
        let file = {
            use std::os::unix::fs::OpenOptionsExt;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true).mode(0o600);
            tokio::fs::File::from_std(options.open(&path)?)
        };
        Ok(Spool { path: Some(path), file: Some(file), hasher: Sha256::new(), bytes: 0, head: Vec::new(), max_file: self.config.max_file_bytes(), room, hold: None, spool_room: self.config.spool_bytes() })
    }

    /// [`Self::spool`] for what `token` sends: counted among the files being received, so that
    /// one token cannot have more than `uploads_per_token` of them at once and all the callers
    /// together cannot have more than `spool_mb` of them in the temporary directory
    /// (`FileError::Busy`, 429).
    pub async fn spool_for(&self, token: &str, room: u64) -> std::result::Result<Spool, FileError> {
        let place = self.begin(token)?;
        self.spool_under(&place, room).await
    }

    /// A request's place among the files being received: counted for `token` until the last of
    /// its files is kept or dropped.
    pub fn begin(&self, token: &str) -> std::result::Result<Arc<Hold>, FileError> {
        let mut tokens = self.intake.per_token.lock();
        let count = tokens.entry(token.to_string()).or_insert(0);
        if *count >= self.config.uploads_per_token {
            if *count == 0 {
                tokens.remove(token);
            }
            return Err(FileError::Busy);
        }
        *count += 1;
        Ok(Arc::new(Hold { intake: self.intake.clone(), token: token.to_string(), bytes: Default::default() }))
    }

    /// [`Self::spool`] for a file of the request that holds `place`.
    pub async fn spool_under(&self, place: &Arc<Hold>, room: u64) -> std::result::Result<Spool, FileError> {
        let mut spool = self.spool(room).await?;
        spool.hold = Some(place.clone());
        Ok(spool)
    }

    /// Start receiving a file for the holder: refused at once when his policy
    /// gives him no room for files, and when it grows past the whole of that
    /// room. What he has already kept is counted when the file is taken in
    /// ([`Self::commit_upload`]), not while it comes: the content may be one
    /// he holds, which takes no more room.
    pub async fn receive(&self, token: &str, policy: &Policy) -> std::result::Result<Spool, FileError> {
        if policy.files_bytes == 0 {
            return Err(FileError::NotAllowed);
        }
        self.spool_for(token, policy.files_bytes).await
    }

    /// How much more the holder may keep.
    pub async fn room_left(&self, owner: &str, policy: &Policy) -> std::result::Result<u64, FileError> {
        let owner = owner.to_string();
        let used = self.db.run(move |db| db.with(|conn| used_by(conn, &owner, now_ms()))).await?;
        Ok(policy.files_bytes.saturating_sub(used))
    }

    /// Take a received file in as the holder's upload. The bytes must be a
    /// kind the router works on; a file of the same content the holder
    /// already has is that file again (with its time renewed).
    pub async fn commit_upload(&self, owner: &str, policy: &Policy, spooled: Spooled, name: &str) -> std::result::Result<FileRecord, FileError> {
        let sniffed = spooled.sniffed().ok_or(FileError::Unsupported)?;
        self.commit(owner, policy, spooled, name, sniffed.kind, sniffed.mime, Origin::Upload, None, None).await
    }

    /// Take a file a job made (at `path`, from [`Self::temp_path`]) in as the
    /// holder's output. `kind` and `mime` are the job's: it checked the bytes
    /// of the engine's reply by the shape the protocol says.
    #[allow(clippy::too_many_arguments)]
    pub async fn adopt_output(&self, owner: &str, policy: &Policy, path: PathBuf, name: &str, kind: Kind, mime: &str, job_id: Option<&str>) -> std::result::Result<FileRecord, FileError> {
        self.adopt(owner, policy, path, name, kind, mime, job_id, None).await
    }

    /// [`Self::adopt_output`] under the id `id`: a turn's tool filed the file
    /// under it, and the model has read it by that name.
    #[allow(clippy::too_many_arguments)]
    pub async fn adopt_output_as(&self, id: &str, owner: &str, policy: &Policy, path: PathBuf, name: &str, kind: Kind, mime: &str) -> std::result::Result<FileRecord, FileError> {
        self.adopt(owner, policy, path, name, kind, mime, None, Some(id.to_string())).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn adopt(&self, owner: &str, policy: &Policy, path: PathBuf, name: &str, kind: Kind, mime: &str, job_id: Option<&str>, id: Option<String>) -> std::result::Result<FileRecord, FileError> {
        let spooled = tokio::task::spawn_blocking(move || -> std::io::Result<Spooled> {
            use std::io::Read;
            let mut file = std::fs::File::open(&path)?;
            let (mut hasher, mut bytes, mut head) = (Sha256::new(), 0u64, Vec::new());
            let mut buffer = vec![0u8; 1 << 16];
            loop {
                let read = file.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                if head.len() < sniff::HEAD_BYTES {
                    head.extend_from_slice(&buffer[..(sniff::HEAD_BYTES - head.len()).min(read)]);
                }
                hasher.update(&buffer[..read]);
                bytes += read as u64;
            }
            Ok(Spooled { path: Some(path), sha256: hex::encode(hasher.finalize()), bytes, head, _hold: None })
        })
        .await
        .map_err(|error| FileError::Failed(error.to_string()))??;
        if spooled.bytes > self.config.max_file_bytes() {
            return Err(FileError::TooLarge);
        }
        self.commit(owner, policy, spooled, name, kind, mime, Origin::Output, job_id, id).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn commit(&self, owner: &str, policy: &Policy, spooled: Spooled, name: &str, kind: Kind, mime: &str, origin: Origin, job_id: Option<&str>, id: Option<String>) -> std::result::Result<FileRecord, FileError> {
        if policy.files_bytes == 0 {
            return Err(FileError::NotAllowed);
        }
        let store = self.clone();
        let incoming = Incoming {
            owner: owner.to_string(),
            quota: policy.files_bytes,
            ttl_ms: (policy.files_ttl_seconds as i64).saturating_mul(1000),
            name: clean_name(name),
            kind,
            mime: mime.to_string(),
            origin,
            job_id: job_id.map(str::to_string),
            id,
        };
        let outcome = self.db.run(move |db| db.with(|conn| store.commit_in(conn, spooled, incoming))).await;
        outcome?
    }

    fn commit_in(&self, conn: &mut Connection, mut spooled: Spooled, incoming: Incoming) -> Result<std::result::Result<FileRecord, FileError>> {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let now = now_ms();
        let expires_at = now.saturating_add(incoming.ttl_ms);
        // What has run out frees its room first.
        self.sweep_in(&tx, now)?;
        if incoming.origin == Origin::Upload {
            let held: Option<FileRecord> = tx
                .query_row(
                    &format!("SELECT {COLUMNS} FROM files WHERE owner = ?1 AND sha256 = ?2 AND origin = 'upload'"),
                    params![incoming.owner, spooled.sha256],
                    record_of,
                )
                .optional()?;
            if let Some(mut held) = held {
                tx.execute("UPDATE files SET expires_at = ?2 WHERE id = ?1", params![held.id, expires_at])?;
                tx.commit()?;
                held.expires_at = expires_at;
                return Ok(Ok(held));
            }
        }
        let used = used_by(&tx, &incoming.owner, now)?;
        if used.saturating_add(spooled.bytes) > incoming.quota {
            return Ok(Err(FileError::Full));
        }
        let blob = self.blob_path(&spooled.sha256);
        // The copy a row of someone else already holds is shared, and takes
        // no room of the store's.
        let shared = blob.exists();
        let new_bytes = if shared { 0 } else { spooled.bytes };
        let total = self.config.total_bytes();
        if new_bytes > total {
            return Ok(Err(FileError::Full));
        }
        while held_bytes(&tx)?.saturating_add(new_bytes) > total {
            // The holder's own oldest file goes, and no one else's: a holder that fills
            // its share of the store makes room in its own files, and cannot put the
            // files and the outputs of another holder out before they run out
            // (ai-router-security-review-2026-11-01.md RS-7). What is left to it is
            // `Full`. Not a file that holds the copy this one shares: that would free
            // nothing.
            let oldest: Option<String> = tx
                .query_row("SELECT id FROM files WHERE owner = ?2 AND sha256 != ?1 ORDER BY created_at, id LIMIT 1", params![spooled.sha256, incoming.owner], |row| row.get(0))
                .optional()?;
            let Some(oldest) = oldest else {
                return Ok(Err(FileError::Full));
            };
            self.remove_row(&tx, &oldest)?;
        }
        if !shared {
            let Some(parent) = blob.parent() else {
                return Ok(Err(FileError::Failed("the copy has no directory".to_string())));
            };
            {
                use std::os::unix::fs::DirBuilderExt;
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(parent)?;
            }
            std::fs::rename(spooled.path(), &blob)?;
            spooled.path = None;
        }
        let record = FileRecord {
            id: incoming.id.unwrap_or_else(new_id),
            owner: incoming.owner,
            sha256: spooled.sha256.clone(),
            bytes: spooled.bytes,
            name: incoming.name,
            mime: incoming.mime,
            kind: incoming.kind,
            origin: incoming.origin,
            job_id: incoming.job_id,
            created_at: now,
            expires_at,
        };
        tx.execute(
            &format!("INSERT INTO files ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"),
            params![
                record.id,
                record.owner,
                record.sha256,
                record.bytes as i64,
                record.name,
                record.mime,
                record.kind.as_str(),
                record.origin.as_str(),
                record.job_id,
                record.created_at,
                record.expires_at
            ],
        )?;
        tx.commit()?;
        Ok(Ok(record))
    }

    /// The row `id` removed, and its copy with it when no other row holds it.
    fn remove_row(&self, conn: &Connection, id: &str) -> Result<()> {
        let sha: Option<String> = conn.query_row("SELECT sha256 FROM files WHERE id = ?1", [id], |row| row.get(0)).optional()?;
        conn.execute("DELETE FROM files WHERE id = ?1", [id])?;
        if let Some(sha) = sha {
            let held: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE sha256 = ?1)", [&sha], |row| row.get(0))?;
            if !held {
                let _ = std::fs::remove_file(self.blob_path(&sha));
            }
        }
        Ok(())
    }

    /// What has expired, removed. How many files went.
    fn sweep_in(&self, conn: &Connection, now: i64) -> Result<usize> {
        let ids: Vec<String> = {
            let mut stmt = conn.prepare("SELECT id FROM files WHERE expires_at <= ?1")?;
            let rows = stmt.query_map([now], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            rows
        };
        for id in &ids {
            self.remove_row(conn, id)?;
        }
        conn.execute("DELETE FROM memos WHERE expires_at <= ?1", [now])?;
        Ok(ids.len())
    }

    /// Remove what has expired (files and notes). How many files went.
    pub async fn sweep(&self) -> usize {
        let store = self.clone();
        let swept = self.db.run(move |db| db.with(|conn| store.sweep_in(conn, now_ms()))).await;
        swept.unwrap_or_else(|error| {
            tracing::warn!(%error, "the file store could not be swept");
            0
        })
    }

    /// The holder's file `id`, if there is one and it has not expired.
    pub async fn get(&self, owner: &str, id: &str) -> Option<FileRecord> {
        let (owner, id) = (owner.to_string(), id.to_string());
        let found = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    Ok(conn
                        .query_row(&format!("SELECT {COLUMNS} FROM files WHERE id = ?1 AND owner = ?2 AND expires_at > ?3"), params![id, owner, now_ms()], record_of)
                        .optional()?)
                })
            })
            .await;
        found.ok().flatten()
    }

    /// [`Self::get`] for a caller that cannot wait (the turn loop's file ports
    /// are not async): a short read of one row.
    pub fn get_now(&self, owner: &str, id: &str) -> Option<FileRecord> {
        self.db
            .with(|conn| Ok(conn.query_row(&format!("SELECT {COLUMNS} FROM files WHERE id = ?1 AND owner = ?2 AND expires_at > ?3"), params![id, owner, now_ms()], record_of).optional()?))
            .ok()
            .flatten()
    }

    /// Where the bytes of `record` are, for a caller that reads them.
    pub fn path_of(&self, record: &FileRecord) -> PathBuf {
        self.blob_path(&record.sha256)
    }

    /// The bytes of `record`, when they are no more than `max`.
    pub async fn read(&self, record: &FileRecord, max: u64) -> std::result::Result<Vec<u8>, FileError> {
        if record.bytes > max {
            return Err(FileError::TooLarge);
        }
        Ok(tokio::fs::read(self.path_of(record)).await?)
    }

    /// The holder's files, the newest first.
    pub async fn list(&self, owner: &str, limit: usize) -> Vec<FileRecord> {
        let owner = owner.to_string();
        let listed = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM files WHERE owner = ?1 AND expires_at > ?2 ORDER BY created_at DESC, id LIMIT ?3"))?;
                    let rows = stmt.query_map(params![owner, now_ms(), limit.min(LIST_MAX) as i64], record_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
                    Ok(rows)
                })
            })
            .await;
        listed.unwrap_or_default()
    }

    /// Remove the holder's file `id`. Whether there was one.
    pub async fn delete(&self, owner: &str, id: &str) -> bool {
        let (store, owner, id) = (self.clone(), owner.to_string(), id.to_string());
        let removed = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    let held: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE id = ?1 AND owner = ?2)", params![id, owner], |row| row.get(0))?;
                    if held {
                        store.remove_row(&tx, &id)?;
                    }
                    tx.commit()?;
                    Ok(held)
                })
            })
            .await;
        removed.unwrap_or(false)
    }

    /// Remove every file a job made, with the job (the holder's).
    pub async fn delete_job_outputs(&self, owner: &str, job_id: &str) {
        let (store, owner, job_id) = (self.clone(), owner.to_string(), job_id.to_string());
        let _ = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    let ids: Vec<String> = {
                        let mut stmt = tx.prepare("SELECT id FROM files WHERE owner = ?1 AND job_id = ?2")?;
                        let rows = stmt.query_map(params![owner, job_id], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
                        rows
                    };
                    for id in ids {
                        store.remove_row(&tx, &id)?;
                    }
                    tx.commit()?;
                    Ok(())
                })
            })
            .await;
    }

    // ------------------------------------------------------------ memos

    /// What was remembered of the content `key` for `kind` of work, for the
    /// holder.
    pub async fn memo_get(&self, owner: &str, kind: &str, key: &str) -> Option<Value> {
        let (owner, kind, key) = (owner.to_string(), kind.to_string(), key.to_string());
        let found = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    let text: Option<String> = conn
                        .query_row("SELECT value FROM memos WHERE owner = ?1 AND kind = ?2 AND key = ?3 AND expires_at > ?4", params![owner, kind, key, now_ms()], |row| row.get(0))
                        .optional()?;
                    Ok(text)
                })
            })
            .await;
        found.ok().flatten().and_then(|text| serde_json::from_str(&text).ok())
    }

    /// Remember `value` for the holder, for as long as his files are kept.
    /// A holder who has no room for files remembers nothing, and so does a
    /// note too large; past the notes' limit the oldest go.
    pub async fn memo_put(&self, owner: &str, policy: &Policy, kind: &str, key: &str, value: &Value) {
        if policy.files_bytes == 0 {
            return;
        }
        let Ok(text) = serde_json::to_string(value) else {
            return;
        };
        if text.len() > MEMO_MAX_BYTES {
            return;
        }
        let (owner, kind, key) = (owner.to_string(), kind.to_string(), key.to_string());
        let ttl_ms = (policy.files_ttl_seconds as i64).saturating_mul(1000);
        let cap = self.config.memo_bytes() as i64;
        let _ = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    let now = now_ms();
                    tx.execute(
                        "INSERT OR REPLACE INTO memos (owner, kind, key, value, bytes, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![owner, kind, key, text, text.len() as i64, now, now.saturating_add(ttl_ms)],
                    )?;
                    loop {
                        let held: i64 = tx.query_row("SELECT COALESCE(SUM(bytes), 0) FROM memos", [], |row| row.get(0))?;
                        if held <= cap {
                            break;
                        }
                        let removed = tx.execute("DELETE FROM memos WHERE (owner, kind, key) = (SELECT owner, kind, key FROM memos ORDER BY created_at, owner, kind, key LIMIT 1)", [])?;
                        if removed == 0 {
                            break;
                        }
                    }
                    tx.commit()?;
                    Ok(())
                })
            })
            .await;
    }

    /// What all the rows hold, a copy once.
    #[cfg(test)]
    pub async fn held(&self) -> u64 {
        self.db.run(|db| db.with(|conn| held_bytes(conn))).await.unwrap_or(0)
    }

    /// Make a file's time run out now (what time does in a test).
    #[cfg(test)]
    pub async fn age(&self, id: &str) {
        let id = id.to_string();
        self.db.run(move |db| db.with(|conn| Ok(conn.execute("UPDATE files SET expires_at = 1 WHERE id = ?1", [&id])?))).await.unwrap();
    }
}

/// What a file about to be kept is, besides its bytes.
struct Incoming {
    owner: String,
    quota: u64,
    ttl_ms: i64,
    name: String,
    kind: Kind,
    mime: String,
    origin: Origin,
    job_id: Option<String>,
    /// The id the row is to have, when the caller already told it of the file
    /// (a turn's tool named it in what the model read); none: a new one.
    id: Option<String>,
}

/// The bytes the holder's rows hold (not counting the ones that ran out).
fn used_by(conn: &Connection, owner: &str, now: i64) -> Result<u64> {
    let used: i64 = conn.query_row("SELECT COALESCE(SUM(bytes), 0) FROM files WHERE owner = ?1 AND expires_at > ?2", params![owner, now], |row| row.get(0))?;
    Ok(used.max(0) as u64)
}

/// The bytes on the store's disk: each copy once, however many rows hold it.
fn held_bytes(conn: &Connection) -> Result<u64> {
    let held: i64 = conn.query_row("SELECT COALESCE(SUM(bytes), 0) FROM (SELECT DISTINCT sha256, bytes FROM files)", [], |row| row.get(0))?;
    Ok(held.max(0) as u64)
}

#[cfg(test)]
mod tests;
