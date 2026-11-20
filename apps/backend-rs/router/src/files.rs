//! The work directory and the memo (router-holds-no-files-2026-11-20.md J1, J5): where
//! the router puts, for as long as one request is at work, the files it is given and
//! the files its jobs make, and the notes it remembers of what it made from a
//! recording or a picture.
//!
//! **The router keeps no file of a caller's.** A file is in the work directory (`tmp/`)
//! only while the request that brought it, or the job that is making it, is at work:
//! it is removed when the request ends (`Spooled`, `Temp`), and what a killed run left
//! is removed when the router starts. There is no store, no id to ask for a file by, and
//! no time a file is kept for.
//!
//! - What a file is, is looked at in its bytes ([`crate::sniff`]); what a caller calls it is
//!   not believed.
//! - A request that brings a file takes its place among the token's before anything of its
//!   body is read ([`FileStore::begin`]): the token's requests at once, the bytes they hold in
//!   the directory together (no more than the token's share of it, `spool_mb_per_token`) and
//!   the bytes of all the files being received are each bounded
//!   (chat-product-split-v1b-2026-11-08.md).
//! - What was made from a file's content (a transcript, an OCR) is remembered by the content's
//!   hash ([`FileStore::memo_get`]), for the token that had it made and for `memo_ttl_seconds`,
//!   so the same recording is not worked on twice. It is the result's text, not the file, and a
//!   token whose policy says `memo: false` has none remembered (J5).
//! - Nothing of a file's content is logged.

use crate::api::ApiError;
use crate::config::FilesConfig;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::policy::Policy;
use crate::sniff;
use crate::tokens::TokenRecord;
use crate::util::now_ms;
use axum::http::StatusCode;
use rand::RngCore;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

/// The longest name shown for a file.
const NAME_MAX_CHARS: usize = 128;
/// The largest note of what was made from a file (a transcript of hours).
const MEMO_MAX_BYTES: usize = 4 << 20;

/// Who a call is for: the token. The one place that names the holder of a memo is this one.
pub fn owner_of(token: &TokenRecord) -> String {
    token.id.clone()
}

/// Why a file was not taken or made.
#[derive(Debug)]
pub enum FileError {
    /// One file is larger than one file may be, or than the request has room left for.
    TooLarge,
    /// The bytes are not a kind of file the router works on.
    Unsupported,
    /// The callers' requests in flight are at their limit (the token's, or the work directory's in all).
    Busy,
    /// The directory could not be written or read.
    Failed(String),
}

impl FileError {
    pub fn api(&self) -> ApiError {
        match self {
            FileError::TooLarge => ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large"),
            FileError::Unsupported => ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media"),
            FileError::Busy => ApiError::new(StatusCode::TOO_MANY_REQUESTS, "uploads_busy").retry_after(5),
            FileError::Failed(what) => {
                tracing::error!(%what, "the work directory failed");
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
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

/// The files being received, by token and in all: a caller cannot make the work directory grow by sending
/// many at once (`[files] uploads_per_token`, `spool_mb`; ai-router-security-review-2026-11-01.md RS-8), nor one
/// token take the whole of it (its share, `spool_mb_per_token`, whatever its requests are). A file is counted
/// from the moment its request is taken until it is dropped (`Hold`).
#[derive(Default)]
struct Intake {
    per_token: parking_lot::Mutex<std::collections::HashMap<String, Tally>>,
    bytes: std::sync::atomic::AtomicU64,
}

/// What one token's requests receiving files are, and hold.
#[derive(Default)]
struct Tally {
    requests: usize,
    /// The bytes all its requests hold (its share, `spool_mb_per_token`).
    bytes: u64,
}

/// One request's place in [`Intake`] (the files of one request share it): its token's count and
/// the bytes its files have written, given back when the last of them goes.
pub struct Hold {
    intake: Arc<Intake>,
    token: String,
    /// What the token's requests may hold together (`spool_mb_per_token`).
    token_share: u64,
    bytes: std::sync::atomic::AtomicU64,
}

impl Hold {
    /// `more` bytes written, if the token's share and the room in all have them.
    fn grow(&self, more: u64, room: u64) -> std::result::Result<(), FileError> {
        use std::sync::atomic::Ordering::SeqCst;
        {
            let mut tokens = self.intake.per_token.lock();
            let tally = tokens.entry(self.token.clone()).or_default();
            if tally.bytes.saturating_add(more) > self.token_share {
                return Err(FileError::Busy);
            }
            tally.bytes += more;
        }
        self.bytes.fetch_add(more, SeqCst);
        let after = self.intake.bytes.fetch_add(more, SeqCst).saturating_add(more);
        if after > room {
            return Err(FileError::Busy);
        }
        Ok(())
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering::SeqCst;
        let bytes = self.bytes.load(SeqCst);
        self.intake.bytes.fetch_sub(bytes, SeqCst);
        let mut tokens = self.intake.per_token.lock();
        if let Some(tally) = tokens.get_mut(&self.token) {
            tally.requests -= 1;
            tally.bytes = tally.bytes.saturating_sub(bytes);
            if tally.requests == 0 {
                tokens.remove(&self.token);
            }
        }
    }
}

/// A file being received: written to the store's own temporary directory,
/// hashed on the way, and no larger than what the request may bring. Whatever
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
    /// Take `chunk`; an error when it takes the file past the one-file limit or past the room it was given
    /// ([`FileError::TooLarge`]).
    pub async fn write(&mut self, chunk: &[u8]) -> std::result::Result<(), FileError> {
        self.bytes = self.bytes.saturating_add(chunk.len() as u64);
        if self.bytes > self.max_file {
            return Err(FileError::TooLarge);
        }
        if self.bytes > self.room {
            return Err(FileError::TooLarge);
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

impl FileStore {
    /// A work directory in `root`, whose directories are made when they are first written to.
    pub fn new(db: Db, root: PathBuf, config: FilesConfig) -> Self {
        Self { db, root, config, intake: Arc::default() }
    }

    /// [`Self::new`] for the server: the directory made now, private to the user, and the temporary
    /// files of a run that was killed removed. A `blobs/` directory is what an earlier router kept
    /// callers' files in: it is removed, since the router holds none now.
    pub fn open(db: Db, root: PathBuf, config: FilesConfig) -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        for dir in [root.clone(), root.join("tmp")] {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        }
        let _ = std::fs::remove_dir_all(root.join("blobs"));
        let store = Self { db, root, config, intake: Arc::default() };
        for entry in std::fs::read_dir(store.tmp_dir())? {
            let _ = std::fs::remove_file(entry?.path());
        }
        Ok(store)
    }

    pub fn config(&self) -> &FilesConfig {
        &self.config
    }

    /// The work directory's place.
    #[cfg(test)]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// A new temporary path in the work directory, for a job to write to (removed by whoever
    /// owns it when the request is over).
    pub fn temp_path(&self) -> std::result::Result<PathBuf, FileError> {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(self.tmp_dir())?;
        let mut bytes = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        Ok(self.tmp_dir().join(hex::encode(bytes)))
    }

    /// Start receiving a file of at most `room` bytes (and at most one file's limit).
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

    /// A request's place among the files being received, taken before anything of its body is read
    /// (`inputs::read_form`): counted for `token` until the last of its files is dropped, so that one
    /// token cannot have more than `uploads_per_token` requests receiving at once nor more than its
    /// share (`spool_mb_per_token`) in the work directory, and all the callers together cannot have more
    /// than `spool_mb` there (`FileError::Busy`, 429).
    pub fn begin(&self, token: &str) -> std::result::Result<Arc<Hold>, FileError> {
        let mut tokens = self.intake.per_token.lock();
        let tally = tokens.entry(token.to_string()).or_default();
        if tally.requests >= self.config.uploads_per_token {
            if tally.requests == 0 {
                tokens.remove(token);
            }
            return Err(FileError::Busy);
        }
        tally.requests += 1;
        Ok(Arc::new(Hold { intake: self.intake.clone(), token: token.to_string(), token_share: self.config.spool_bytes_per_token(), bytes: Default::default() }))
    }

    /// [`Self::spool`] for a file of the request that holds `place`.
    pub async fn spool_under(&self, place: &Arc<Hold>, room: u64) -> std::result::Result<Spool, FileError> {
        let mut spool = self.spool(room).await?;
        spool.hold = Some(place.clone());
        Ok(spool)
    }

    /// Remove the notes that have expired. How many went.
    pub async fn sweep(&self) -> usize {
        let swept = self.db.run(move |db| db.with(|conn| Ok(conn.execute("DELETE FROM memos WHERE expires_at <= ?1", [now_ms()])?))).await;
        swept.unwrap_or_else(|error| {
            tracing::warn!(%error, "the notes could not be swept");
            0
        })
    }

    // ------------------------------------------------------------ memos

    /// What was remembered of the content `key` for `kind` of work, for the holder.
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

    /// Remember `value` for the holder, for `memo_ttl_seconds`. A token whose policy has no memo
    /// remembers nothing, and so does a note too large; past the notes' limit the oldest go.
    pub async fn memo_put(&self, owner: &str, policy: &Policy, kind: &str, key: &str, value: &Value) {
        if !policy.memo {
            return;
        }
        let Ok(text) = serde_json::to_string(value) else {
            return;
        };
        if text.len() > MEMO_MAX_BYTES {
            return;
        }
        let (owner, kind, key) = (owner.to_string(), kind.to_string(), key.to_string());
        let ttl_ms = (self.config.memo_ttl_seconds as i64).saturating_mul(1000);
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
}

#[cfg(test)]
mod tests;
