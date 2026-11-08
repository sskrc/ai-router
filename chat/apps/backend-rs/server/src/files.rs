//! The chat's files (chat-product-split-2026-11-07.md section 4, "the chat's
//! files"): what a caller uploads for its turns (`POST /v1/files`), what a
//! turn's tools make, and what an app's tool hands a conversation, kept for a
//! while and named `chat:<id>`. Copied from AI-Router's store
//! (`router/src/files.rs`) and made the chat's.
//!
//! The chat keeps no conversation, so the store is small and temporary: a
//! token has a room (`files_bytes`) and a time (`files_ttl_seconds`), what has
//! run out is swept, and past the whole store's limit a holder's own oldest
//! files go. A caller that wants a file kept keeps it itself.
//!
//! - **Whose.** A file is its holder's ([`Holder`]): the token, or the token and
//!   the end user the caller named. Nobody else reads, lists or removes it, and a
//!   file of another holder is "not found" by the same query, in the same time,
//!   as an id that never was, so an id says nothing.
//! - **How much.** The holder's room (an end user's is `files_bytes_per_user`)
//!   and the token's room (every holder of the token together, so naming new end
//!   users makes no more room) are taken in the same transaction that records the
//!   file: two writes at once never pass either together. The bytes are written to
//!   the store's temporary directory first and taken in by a rename inside that
//!   transaction; when there is no room, the temporary file is removed and nothing
//!   was taken. What the copies hold, each and in all, is kept with them
//!   (`blobs`, `files_held`) and changed in the same transaction, so a write does
//!   not count every file of the store.
//! - **Coming in.** An upload takes its place among the token's before anything
//!   of it is read (`begin`): the token's uploads at once, the bytes they hold in
//!   the temporary directory (no more than the token's room) and the bytes of all
//!   of them together are each bounded.
//! - **The same content.** Kept once for one holder (`blob_of`): an upload again,
//!   or a tool's file that is an upload's bytes, takes no more room. Never shared
//!   between holders: a holder cannot learn by the room, the store's limit or the
//!   time an upload takes that someone else has the same bytes.
//! - **Names.** The bytes are named by a hash, never by what a caller called the
//!   file; the name is kept to show ([`clean_name`]). What a file is, is looked
//!   at in its bytes (`sniff`).
//! - **Ids.** `file_` and 128 random bits ([`new_id`]); a tool's file keeps the id
//!   the tool gave it (a UUID or one of these), which nobody else's can take.
//! - **Logs.** Nothing of a file's content or name is logged.

pub mod sniff;

use crate::api::ApiError;
use crate::config::FilesConfig;
use crate::db::Db;
use crate::error::Result;
use crate::tokens::{holder_of, TokenRecord};
use crate::turns::wire::FileObject;
use crate::util::now_ms;
use axum::http::StatusCode;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
pub use sniff::Kind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

/// The longest name kept for a file, in characters.
pub const NAME_MAX_CHARS: usize = 200;
/// The most a list of a holder's files shows.
pub const LIST_MAX: usize = 200;
/// The longest id a file may be given (a tool's UUID, `file_` and 32 hex).
const ID_MAX_CHARS: usize = 64;

/// Who holds a file, and the room and the time the token's policy gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    /// The token's id: its room counts every holder of the token together.
    pub token: String,
    /// The holder's key (`tokens::holder_of`): the token, or the token and its end user.
    pub key: String,
    /// What the holder may keep, in bytes (0: nothing).
    pub room: u64,
    /// What the token may keep, all its holders together.
    pub token_room: u64,
    /// How long a file is kept, in milliseconds.
    pub ttl_ms: i64,
}

impl Holder {
    /// The holder `token`'s request names (`named`): the token's own, or its end
    /// user's. The one place a holder is made of a token. A short token's end user
    /// is its own (`TokenRecord::end_user_for`: a request that names another is
    /// refused), and its narrowing makes the user's room no more than it said
    /// (`narrow.files_bytes`, which the narrowed policy carries as
    /// `files_bytes_per_user`); the token's room, which every holder of the token
    /// shares, stays the token's.
    pub fn of(token: &TokenRecord, named: Option<&str>) -> std::result::Result<Self, crate::tokens::NotItsUser> {
        let end_user = token.end_user_for(named)?;
        let policy = &token.policy;
        // An end user's room is the policy's for one user (`files_bytes_per_user`); the token's own is the token's.
        let room = match end_user {
            Some(_) => policy.files_bytes_per_user.unwrap_or(policy.files_bytes).min(policy.files_bytes),
            None => policy.files_bytes,
        };
        Ok(Self {
            token: token.id.clone(),
            key: holder_of(&token.id, end_user),
            room,
            token_room: policy.files_bytes,
            ttl_ms: i64::try_from(policy.files_ttl_seconds).unwrap_or(i64::MAX).saturating_mul(1000),
        })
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
    pub token: String,
    blob: String,
    pub sha256: String,
    pub bytes: u64,
    pub name: String,
    pub mime: String,
    pub kind: Kind,
    pub origin: Origin,
    pub created_at: i64,
    pub expires_at: i64,
}

impl FileRecord {
    /// What a caller is told of it: OpenAI's file object with the chat's fields.
    /// Times are seconds.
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

    /// The row the loop knows it by (`ai_harness::FileRow`).
    pub fn row(&self) -> ai_harness::FileRow {
        ai_harness::FileRow { id: self.id.clone(), name: self.name.clone(), mime: self.mime.clone(), kind: self.kind.row_kind().to_string(), size: self.bytes as i64 }
    }
}

/// Why a file was not taken, made or found.
#[derive(Debug)]
pub enum FileError {
    /// The holder has no room for files (`files_bytes` is 0).
    NotAllowed,
    /// No file of the holder's has the id (or it ran out).
    NotFound,
    /// The holder's room, the token's, its count of files or the whole store has
    /// no room for it.
    Full,
    /// One file is larger than one file may be.
    TooLarge,
    /// The uploads coming in are at their limit (the token's, or the temporary room in all).
    Busy,
    /// The id is not one this caller may write: another holder's, or not an id.
    Taken,
    /// The store could not be written or read.
    Failed(String),
}

impl FileError {
    pub fn api(&self) -> ApiError {
        match self {
            FileError::NotAllowed => ApiError::new(StatusCode::FORBIDDEN, "files_not_allowed"),
            FileError::NotFound => ApiError::new(StatusCode::NOT_FOUND, "file_not_found"),
            FileError::Full => ApiError::new(StatusCode::INSUFFICIENT_STORAGE, "files_full"),
            FileError::TooLarge => ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large"),
            FileError::Busy => ApiError::new(StatusCode::TOO_MANY_REQUESTS, "uploads_busy").retry_after(5),
            FileError::Taken => ApiError::new(StatusCode::CONFLICT, "file_id_taken"),
            FileError::Failed(what) => {
                tracing::error!(%what, "the file store failed");
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
        }
    }

    /// The code of it, for a log or a tool that tells why its file was not kept.
    pub fn code(&self) -> &'static str {
        match self {
            FileError::NotAllowed => "files_not_allowed",
            FileError::NotFound => "file_not_found",
            FileError::Full => "files_full",
            FileError::TooLarge => "file_too_large",
            FileError::Busy => "uploads_busy",
            FileError::Taken => "file_id_taken",
            FileError::Failed(_) => "internal",
        }
    }
}

impl From<crate::error::Error> for FileError {
    fn from(error: crate::error::Error) -> Self {
        FileError::Failed(error.to_string())
    }
}

impl From<std::io::Error> for FileError {
    fn from(error: std::io::Error) -> Self {
        FileError::Failed(error.to_string())
    }
}

/// The chat's files: the rows in `chat.db` (`files`) and the bytes in a
/// directory of the server's user's alone (0700, the files 0600).
#[derive(Clone)]
pub struct Files {
    db: Db,
    root: PathBuf,
    config: FilesConfig,
    intake: Arc<Intake>,
}

/// The uploads coming in and not yet kept, by token and in all: a caller cannot
/// make the temporary directory grow by sending many at once, nor one token take
/// the room of every other's (`[files] uploads_per_token`, `spool_mb`, and the
/// token's own room). One is counted from the moment its request is taken until
/// it is kept or dropped (`Hold`).
#[derive(Default)]
struct Intake {
    /// By token: its uploads coming in, and the bytes they hold.
    per_token: parking_lot::Mutex<std::collections::HashMap<String, (usize, u64)>>,
    bytes: std::sync::atomic::AtomicU64,
}

/// One upload's place in [`Intake`]: its token's count and the bytes it has
/// written, given back when it goes.
pub struct Hold {
    intake: Arc<Intake>,
    token: String,
    /// What the token's uploads coming in may hold together: its room.
    token_room: u64,
    bytes: std::sync::atomic::AtomicU64,
}

impl Hold {
    /// `more` bytes written, if the token's uploads and the room in all have them.
    fn grow(&self, more: u64, room: u64) -> std::result::Result<(), FileError> {
        use std::sync::atomic::Ordering::SeqCst;
        {
            let mut tokens = self.intake.per_token.lock();
            let entry = tokens.entry(self.token.clone()).or_insert((0, 0));
            if entry.1.saturating_add(more) > self.token_room {
                return Err(FileError::Busy);
            }
            entry.1 += more;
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
        if let Some(entry) = tokens.get_mut(&self.token) {
            entry.0 -= 1;
            entry.1 = entry.1.saturating_sub(bytes);
            if entry.0 == 0 {
                tokens.remove(&self.token);
            }
        }
    }
}

/// A file being received: written to the store's own temporary directory,
/// hashed on the way, and no larger than what may come. Whatever ends it short
/// removes the file. What a caller says its length is is not read: the bytes
/// are counted as they come, and the one past the limit ends it.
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
    /// Take `chunk`; an error when it takes the file past one file's limit
    /// ([`FileError::TooLarge`]), past the holder's room ([`FileError::Full`]) or
    /// past the room of the uploads coming in ([`FileError::Busy`]).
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

/// A file received whole and not in the store yet. Removed when dropped,
/// unless the store took it in.
pub struct Spooled {
    path: Option<PathBuf>,
    sha256: String,
    bytes: u64,
    head: Vec<u8>,
    _hold: Option<Arc<Hold>>,
}

impl Spooled {
    fn path(&self) -> &Path {
        self.path.as_deref().expect("a spooled file that is not taken has its path")
    }

    /// What its bytes are (`name` says only which text a text is).
    fn sniffed(&self, name: &str) -> sniff::Sniffed {
        sniff::sniff(&self.head, self.bytes <= sniff::HEAD_BYTES as u64, name)
    }
}

impl Drop for Spooled {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A name a caller or a tool gave, as a name to show: the last part of a path,
/// without control characters, the separators of lines and paragraphs, or the
/// marks that turn a text's direction (a name that reads `txt.exe` shown as
/// `exe.txt`), not too long; `file` when nothing is left. It never names where
/// the bytes are.
pub fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let turns = |ch: char| matches!(ch, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    let cleaned: String = last.chars().filter(|ch| !ch.is_control() && !turns(*ch)).take(NAME_MAX_CHARS).collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".to_string()
    } else {
        cleaned
    }
}

/// A new file's id: `file_` and 128 random bits, which nobody guesses.
pub fn new_id() -> String {
    format!("file_{}", crate::util::random_hex(16))
}

/// Whether a tool may name a file `id`: what a UUID and [`new_id`] are made of.
fn usable_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= ID_MAX_CHARS && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The name the bytes of `owner`'s content `sha256` are kept under: of the holder
/// and the content together, so the same content of two holders is two copies,
/// and a name says neither whose nor what.
fn blob_of(owner: &str, sha256: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ai-chat file\0");
    hasher.update(owner.as_bytes());
    hasher.update(b"\0");
    hasher.update(sha256.as_bytes());
    hex::encode(hasher.finalize())
}

const COLUMNS: &str = "id, owner, token, blob, sha256, bytes, name, mime, kind, origin, created_at, expires_at";

fn record_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<FileRecord> {
    let kind: String = row.get(8)?;
    let origin: String = row.get(9)?;
    Ok(FileRecord {
        id: row.get(0)?,
        owner: row.get(1)?,
        token: row.get(2)?,
        blob: row.get(3)?,
        sha256: row.get(4)?,
        bytes: row.get::<_, i64>(5)?.max(0) as u64,
        name: row.get(6)?,
        mime: row.get(7)?,
        kind: Kind::parse(&kind).unwrap_or(Kind::Document),
        origin: if origin == "output" { Origin::Output } else { Origin::Upload },
        created_at: row.get(10)?,
        expires_at: row.get(11)?,
    })
}

/// What a file about to be kept is, besides its bytes.
struct Incoming {
    holder: Holder,
    name: String,
    kind: Kind,
    mime: String,
    origin: Origin,
    /// The id the row is to have: a tool's, which the model reads it by; none: a new one.
    id: Option<String>,
}

impl Files {
    /// The store in `config`'s directory, as the server starts: its directories
    /// made the server's user's alone, the temporary files of a run that was
    /// killed removed, the copies no row holds removed and the rows whose copy
    /// is gone removed (a crash between the two), and what the copies hold
    /// counted again. A directory that has something in it and is not a store
    /// (no `MARKER`: a directory of the operator's that `[files] dir` named by
    /// mistake) is not touched, and the start is refused.
    pub fn open(db: Db, config: FilesConfig) -> Result<Self> {
        let root = config.place();
        let marker = root.join(MARKER);
        let empty = match std::fs::read_dir(&root) {
            Ok(mut entries) => entries.next().is_none(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
            Err(error) => return Err(error.into()),
        };
        let marked = std::fs::symlink_metadata(&marker).is_ok_and(|found| found.is_file());
        if !empty && !marked {
            return Err(crate::error::Error::Invalid(format!(
                "{} is not the chat's file store (it has things in it and no {MARKER}): name an empty directory, or the store's own, in [files] dir",
                root.display()
            )));
        }
        for dir in [root.clone(), root.join("blobs"), root.join("tmp")] {
            crate::db::make_private_dir(&dir)?;
        }
        if marked {
            crate::db::hold_private(&marker, 0o600)?;
        } else {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&marker)?;
        }
        let store = Self { db, root, config, intake: Arc::default() };
        for entry in std::fs::read_dir(store.tmp_dir())? {
            let _ = std::fs::remove_file(entry?.path());
        }
        let (rows, copies) = store.reconcile()?;
        if rows + copies > 0 {
            tracing::warn!(rows, copies, "files whose rows and copies did not match were removed");
        }
        Ok(store)
    }

    pub fn config(&self) -> &FilesConfig {
        &self.config
    }

    fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    fn blob_path(&self, blob: &str) -> PathBuf {
        self.root.join("blobs").join(&blob[..2.min(blob.len())]).join(blob)
    }

    /// The copies no row holds and the rows whose copy is gone, removed: how many of each.
    fn reconcile(&self) -> Result<(usize, usize)> {
        let held: std::collections::HashSet<String> =
            self.db.with(|conn| Ok(conn.prepare("SELECT DISTINCT blob FROM files")?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?))?;
        let mut on_disk = std::collections::HashSet::new();
        let mut copies = 0;
        if let Ok(shards) = std::fs::read_dir(self.root.join("blobs")) {
            for shard in shards.flatten() {
                crate::db::hold_private(&shard.path(), 0o700)?;
                for entry in std::fs::read_dir(shard.path())?.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if held.contains(&name) {
                        crate::db::hold_private(&entry.path(), 0o600)?;
                        on_disk.insert(name);
                    } else {
                        let _ = std::fs::remove_file(entry.path());
                        copies += 1;
                    }
                }
            }
        }
        let gone: Vec<&String> = held.iter().filter(|blob| !on_disk.contains(*blob)).collect();
        let rows = self.db.with(|conn| {
            let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let mut removed = 0;
            for blob in &gone {
                removed += tx.execute("DELETE FROM files WHERE blob = ?1", [blob])?;
            }
            // What the copies hold, counted again from the files: the one time it is.
            tx.execute("DELETE FROM blobs", [])?;
            tx.execute("INSERT INTO blobs (blob, owner, token, bytes, refs) SELECT blob, MIN(owner), MIN(token), MAX(bytes), COUNT(*) FROM files GROUP BY blob", [])?;
            tx.execute("INSERT OR REPLACE INTO files_held (one, bytes) VALUES (1, (SELECT COALESCE(SUM(bytes), 0) FROM blobs))", [])?;
            tx.commit()?;
            Ok(removed)
        })?;
        Ok((rows, copies))
    }

    /// A new temporary path in the store's own directory, for a file to be written
    /// to and taken in ([`Self::adopt`]): the same filesystem as the copies, so
    /// taking it in is a rename.
    pub fn temp_path(&self) -> std::result::Result<PathBuf, FileError> {
        crate::db::make_private_dir(&self.tmp_dir())?;
        Ok(self.tmp_dir().join(crate::util::random_hex(16)))
    }

    fn new_temp(&self) -> std::result::Result<(PathBuf, std::fs::File), FileError> {
        use std::os::unix::fs::OpenOptionsExt;
        let path = self.temp_path()?;
        let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
        Ok((path, file))
    }

    // ------------------------------------------------------------ uploads

    /// An upload's place among the ones coming in, taken before anything of the
    /// request is read: refused at once when the policy gives the holder no room
    /// for files, and when the token has `uploads_per_token` coming in already.
    /// Counted until it is kept or dropped.
    pub fn begin(&self, holder: &Holder) -> std::result::Result<Arc<Hold>, FileError> {
        if holder.room == 0 || holder.token_room == 0 {
            return Err(FileError::NotAllowed);
        }
        let mut tokens = self.intake.per_token.lock();
        let entry = tokens.entry(holder.token.clone()).or_insert((0, 0));
        if entry.0 >= self.config.uploads_per_token {
            if entry.0 == 0 {
                tokens.remove(&holder.token);
            }
            return Err(FileError::Busy);
        }
        entry.0 += 1;
        Ok(Arc::new(Hold { intake: self.intake.clone(), token: holder.token.clone(), token_room: holder.token_room, bytes: Default::default() }))
    }

    /// Start receiving the upload that holds `hold`, the holder's: it ends when it
    /// grows past the holder's whole room, one file's limit, or the room of the
    /// uploads coming in. What the holder keeps already is counted when the file
    /// is taken in ([`Self::commit_upload`]): the content may be one it holds.
    pub async fn receive(&self, holder: &Holder, hold: Arc<Hold>) -> std::result::Result<Spool, FileError> {
        let (path, file) = self.new_temp()?;
        Ok(Spool {
            path: Some(path),
            file: Some(tokio::fs::File::from_std(file)),
            hasher: Sha256::new(),
            bytes: 0,
            head: Vec::new(),
            max_file: self.config.max_file_bytes(),
            room: holder.room.min(holder.token_room),
            hold: Some(hold),
            spool_room: self.config.spool_bytes(),
        })
    }

    /// Take a received upload in as the holder's: what it is, is read off its bytes.
    pub async fn commit_upload(&self, holder: &Holder, spooled: Spooled, name: &str) -> std::result::Result<FileRecord, FileError> {
        let name = clean_name(name);
        let sniffed = spooled.sniffed(&name);
        let incoming = Incoming { holder: holder.clone(), name, kind: sniffed.kind, mime: sniffed.mime.to_string(), origin: Origin::Upload, id: None };
        self.commit(spooled, incoming).await
    }

    // ------------------------------------------------------------ a tool's files

    /// Keep `bytes` as the holder's file `id` (a new id when none), made by a tool:
    /// `name`, `mime` and `kind` are what the tool says of it (the type held to one
    /// type, the name to a name). The file `id` of the same holder is written again;
    /// another holder's id is [`FileError::Taken`]. The room is taken in the same
    /// transaction that records it.
    pub async fn put(&self, holder: &Holder, id: Option<&str>, bytes: &[u8], name: &str, mime: &str, kind: Kind) -> std::result::Result<FileRecord, FileError> {
        if holder.room == 0 || holder.token_room == 0 {
            return Err(FileError::NotAllowed);
        }
        if id.is_some_and(|id| !usable_id(id)) {
            return Err(FileError::Taken);
        }
        if bytes.len() as u64 > self.config.max_file_bytes() {
            return Err(FileError::TooLarge);
        }
        if bytes.len() as u64 > holder.room.min(holder.token_room) {
            return Err(FileError::Full);
        }
        let (path, file) = self.new_temp()?;
        // Removed with the spooled file when anything below fails.
        let spooled = Spooled { path: Some(path), sha256: hex::encode(Sha256::digest(bytes)), bytes: bytes.len() as u64, head: bytes[..bytes.len().min(sniff::HEAD_BYTES)].to_vec(), _hold: None };
        let mut file = tokio::fs::File::from_std(file);
        file.write_all(bytes).await?;
        file.flush().await?;
        drop(file);
        let incoming = Incoming { holder: holder.clone(), name: clean_name(name), kind, mime: sniff::clean_mime(mime), origin: Origin::Output, id: id.map(str::to_string) };
        self.commit(spooled, incoming).await
    }

    /// Take the file at `path` (from [`Self::temp_path`], which it is moved out of)
    /// in as the holder's file `id`, made by a tool: what [`Self::put`] does for
    /// bytes in hand, for a file a tool streamed in (a job's result).
    pub async fn adopt(&self, holder: &Holder, id: Option<&str>, path: PathBuf, name: &str, mime: &str, kind: Kind) -> std::result::Result<FileRecord, FileError> {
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
        if holder.room == 0 || holder.token_room == 0 {
            return Err(FileError::NotAllowed);
        }
        if id.is_some_and(|id| !usable_id(id)) {
            return Err(FileError::Taken);
        }
        if spooled.bytes > self.config.max_file_bytes() {
            return Err(FileError::TooLarge);
        }
        let incoming = Incoming { holder: holder.clone(), name: clean_name(name), kind, mime: sniff::clean_mime(mime), origin: Origin::Output, id: id.map(str::to_string) };
        self.commit(spooled, incoming).await
    }

    /// What a tool says of its file `id` after its bytes (a name, a type, a
    /// kind), for the holder's file. Whether there was one.
    pub fn describe(&self, owner: &str, id: &str, name: &str, mime: &str, kind: Kind) -> bool {
        let (name, mime) = (clean_name(name), sniff::clean_mime(mime));
        self.db
            .with(|conn| Ok(conn.execute("UPDATE files SET name = ?3, mime = ?4, kind = ?5 WHERE id = ?1 AND owner = ?2", params![id, owner, name, mime, kind.as_str()])? > 0))
            .unwrap_or(false)
    }

    // ------------------------------------------------------------ taking in

    async fn commit(&self, spooled: Spooled, incoming: Incoming) -> std::result::Result<FileRecord, FileError> {
        let store = self.clone();
        self.db.run(move |db| db.with(|conn| store.commit_in(conn, spooled, incoming))).await?
    }

    /// The room taken and the file recorded, in one transaction: the holder's and
    /// the token's rooms and count, and the whole store's limit, are read and
    /// written with nothing in between. The copies the rows that went no longer
    /// hold are removed once it is committed, never before (a transaction that is
    /// given up keeps its rows and their copies).
    fn commit_in(&self, conn: &mut Connection, mut spooled: Spooled, incoming: Incoming) -> Result<std::result::Result<FileRecord, FileError>> {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let now = now_ms();
        let holder = &incoming.holder;
        // What has run out frees its room first.
        let mut dropped = self.expired_in(&tx, now)?;
        if let Some(id) = &incoming.id {
            let held: Option<String> = tx.query_row("SELECT owner FROM files WHERE id = ?1", [id], |row| row.get(0)).optional()?;
            match held {
                // The holder's file written again: its old bytes count no more.
                Some(owner) if owner == holder.key => dropped.extend(remove_row(&tx, id)?),
                Some(_) => return Ok(Err(FileError::Taken)),
                None => {}
            }
        }
        let blob = blob_of(&holder.key, &spooled.sha256);
        // The holder's own copy of the same content takes no more room.
        let shared: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM blobs WHERE blob = ?1)", [&blob], |row| row.get(0))?;
        let adds = if shared { 0 } else { spooled.bytes };
        let used_by = |column: &str, key: &str| -> rusqlite::Result<u64> {
            let used: i64 = tx.query_row(&format!("SELECT COALESCE(SUM(bytes), 0) FROM blobs WHERE {column} = ?1"), [key], |row| row.get(0))?;
            Ok(used.max(0) as u64)
        };
        if used_by("owner", &holder.key)?.saturating_add(adds) > holder.room || used_by("token", &holder.token)?.saturating_add(adds) > holder.token_room {
            return Ok(Err(FileError::Full));
        }
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM files WHERE token = ?1", [&holder.token], |row| row.get(0))?;
        if count.max(0) as u64 >= self.config.files_per_token {
            return Ok(Err(FileError::Full));
        }
        let total = self.config.total_bytes();
        if adds > total {
            return Ok(Err(FileError::Full));
        }
        while held_bytes(&tx)?.saturating_add(adds) > total {
            // The holder's own oldest file goes, and no one else's: a holder that fills
            // its share of the store makes room in its own files, and cannot put another
            // holder's out before they run out (as AI-Router's store, RS-7). Not one that
            // holds the copy this one shares: that would free nothing.
            let oldest: Option<String> =
                tx.query_row("SELECT id FROM files WHERE owner = ?1 AND blob != ?2 ORDER BY created_at, id LIMIT 1", params![holder.key, blob], |row| row.get(0)).optional()?;
            let Some(oldest) = oldest else {
                return Ok(Err(FileError::Full));
            };
            dropped.extend(remove_row(&tx, &oldest)?);
        }
        if !shared {
            let path = self.blob_path(&blob);
            if let Some(shard) = path.parent() {
                crate::db::make_private_dir(shard)?;
            }
            std::fs::rename(spooled.path(), &path)?;
            spooled.path = None;
        }
        if shared {
            tx.execute("UPDATE blobs SET refs = refs + 1 WHERE blob = ?1", [&blob])?;
        } else {
            tx.execute("INSERT INTO blobs (blob, owner, token, bytes, refs) VALUES (?1, ?2, ?3, ?4, 1)", params![blob, holder.key, holder.token, spooled.bytes as i64])?;
            tx.execute("UPDATE files_held SET bytes = bytes + ?1 WHERE one = 1", [spooled.bytes as i64])?;
        }
        let record = FileRecord {
            id: incoming.id.unwrap_or_else(new_id),
            owner: holder.key.clone(),
            token: holder.token.clone(),
            blob,
            sha256: spooled.sha256.clone(),
            bytes: spooled.bytes,
            name: incoming.name,
            mime: incoming.mime,
            kind: incoming.kind,
            origin: incoming.origin,
            created_at: now,
            expires_at: now.saturating_add(holder.ttl_ms),
        };
        tx.execute(
            &format!("INSERT INTO files ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"),
            params![
                record.id,
                record.owner,
                record.token,
                record.blob,
                record.sha256,
                record.bytes as i64,
                record.name,
                record.mime,
                record.kind.as_str(),
                record.origin.as_str(),
                record.created_at,
                record.expires_at
            ],
        )?;
        tx.commit()?;
        self.let_go(conn, dropped)?;
        Ok(Ok(record))
    }

    /// The copies of `blobs` that no row holds now, removed (after the rows that
    /// held them were committed away).
    fn let_go(&self, conn: &Connection, blobs: Vec<String>) -> Result<()> {
        for blob in blobs {
            let held: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM blobs WHERE blob = ?1)", [&blob], |row| row.get(0))?;
            if !held {
                let _ = std::fs::remove_file(self.blob_path(&blob));
            }
        }
        Ok(())
    }

    /// The rows that ran out by `now` taken out: the copies no row holds any more.
    fn expired_in(&self, conn: &Connection, now: i64) -> Result<Vec<String>> {
        let ids: Vec<String> = conn.prepare("SELECT id FROM files WHERE expires_at <= ?1")?.query_map([now], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        let mut blobs = Vec::new();
        for id in ids {
            blobs.extend(remove_row(conn, &id)?);
        }
        Ok(blobs)
    }

    /// Remove what has run out, rows and copies. How many files went.
    pub async fn sweep(&self) -> usize {
        let store = self.clone();
        let swept = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    let now = now_ms();
                    let count: i64 = tx.query_row("SELECT COUNT(*) FROM files WHERE expires_at <= ?1", [now], |row| row.get(0))?;
                    let blobs = store.expired_in(&tx, now)?;
                    tx.commit()?;
                    store.let_go(conn, blobs)?;
                    Ok(count.max(0) as usize)
                })
            })
            .await;
        swept.unwrap_or_else(|error| {
            tracing::warn!(%error, "the chat's files could not be swept");
            0
        })
    }

    // ------------------------------------------------------------ reading

    /// The holder's file `id`, if there is one and it has not run out.
    pub async fn get(&self, owner: &str, id: &str) -> Option<FileRecord> {
        let store = self.clone();
        let (owner, id) = (owner.to_string(), id.to_string());
        self.db.run(move |_| Ok(store.get_now(&owner, &id))).await.ok().flatten()
    }

    /// [`Self::get`] for a caller that cannot wait (the loop's file ports are
    /// not async): a short read of one row. Another holder's file and an id that
    /// never was are the same query and the same answer.
    pub fn get_now(&self, owner: &str, id: &str) -> Option<FileRecord> {
        self.db
            .with(|conn| Ok(conn.query_row(&format!("SELECT {COLUMNS} FROM files WHERE id = ?1 AND owner = ?2 AND expires_at > ?3"), params![id, owner, now_ms()], record_of).optional()?))
            .ok()
            .flatten()
    }

    /// Whether no file has the id `id`, whoever's: what a tool may name a file it
    /// makes (`turns::ports::TurnFiles`). Not asked of the API, so it says nothing
    /// to a caller of another holder's ids.
    pub fn is_free(&self, id: &str) -> bool {
        self.db.with(|conn| Ok(!conn.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE id = ?1)", [id], |row| row.get::<_, bool>(0))?)).unwrap_or(false)
    }

    /// Where the bytes of `record` are, for a caller that reads them.
    pub fn path_of(&self, record: &FileRecord) -> PathBuf {
        self.blob_path(&record.blob)
    }

    /// The holder's file `id` and its bytes, when they are no more than `max`:
    /// what a tool reads a file by (C3).
    pub async fn read(&self, owner: &str, id: &str, max: u64) -> std::result::Result<(FileRecord, Vec<u8>), FileError> {
        let record = self.get(owner, id).await.ok_or(FileError::NotFound)?;
        if record.bytes > max {
            return Err(FileError::TooLarge);
        }
        match tokio::fs::read(self.path_of(&record)).await {
            Ok(bytes) => Ok((record, bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(FileError::NotFound),
            Err(error) => Err(error.into()),
        }
    }

    /// The holder's files, the newest first, no more than `limit`, and whether
    /// there are more.
    pub async fn list(&self, owner: &str, limit: usize) -> (Vec<FileRecord>, bool) {
        let owner = owner.to_string();
        let limit = limit.min(LIST_MAX);
        let listed = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM files WHERE owner = ?1 AND expires_at > ?2 ORDER BY created_at DESC, id LIMIT ?3"))?;
                    let rows = stmt.query_map(params![owner, now_ms(), limit as i64 + 1], record_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
                    Ok(rows)
                })
            })
            .await;
        let mut rows = listed.unwrap_or_default();
        let more = rows.len() > limit;
        rows.truncate(limit);
        (rows, more)
    }

    /// Remove the holder's file `id`. Whether there was one.
    pub async fn delete(&self, owner: &str, id: &str) -> bool {
        let (store, owner, id) = (self.clone(), owner.to_string(), id.to_string());
        let removed = self
            .db
            .run(move |db| {
                db.with(|conn| {
                    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    let held: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE id = ?1 AND owner = ?2 AND expires_at > ?3)", params![id, owner, now_ms()], |row| row.get(0))?;
                    let blobs = if held { remove_row(&tx, &id)? } else { Vec::new() };
                    tx.commit()?;
                    store.let_go(conn, blobs)?;
                    Ok(held)
                })
            })
            .await;
        removed.unwrap_or(false)
    }

    /// What the copies hold in all, as the store keeps it (the tests').
    #[cfg(test)]
    pub fn held(&self) -> u64 {
        self.db.with(|conn| Ok(held_bytes(conn)?)).unwrap_or(0)
    }

    /// What the store keeps of its copies, beside what the rows say it would be
    /// (the tests', to hold `files_held` and `blobs` to).
    #[cfg(test)]
    pub fn recounted(&self) -> Recount {
        self.db
            .with(|conn| {
                let counted: i64 = conn.query_row("SELECT COALESCE(SUM(bytes), 0) FROM (SELECT blob, MAX(bytes) AS bytes FROM files GROUP BY blob)", [], |row| row.get(0))?;
                let rows: Vec<(String, i64)> = conn.prepare("SELECT blob, COUNT(*) FROM files GROUP BY blob ORDER BY blob")?.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
                let refs: Vec<(String, i64)> = conn.prepare("SELECT blob, refs FROM blobs ORDER BY blob")?.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
                Ok(Recount { counted: counted.max(0) as u64, held: held_bytes(conn)?, rows, refs })
            })
            .unwrap()
    }

    /// The copies on disk (the tests').
    #[cfg(test)]
    pub fn copies(&self) -> usize {
        std::fs::read_dir(self.root.join("blobs")).map(|shards| shards.flatten().map(|shard| std::fs::read_dir(shard.path()).map(Iterator::count).unwrap_or(0)).sum()).unwrap_or(0)
    }

    /// Make a file's time run out now (what time does in a test).
    #[cfg(test)]
    pub fn age(&self, id: &str) {
        self.db.with(|conn| Ok(conn.execute("UPDATE files SET expires_at = 1 WHERE id = ?1", [id])?)).unwrap();
    }

    /// The store's directory (the tests').
    #[cfg(test)]
    pub fn root(&self) -> &Path {
        &self.root
    }
}

/// The row `id` removed, and its copy's count with it: the copy, when no row
/// holds it any more, to let go of once committed (and what it held is no longer
/// the store's).
fn remove_row(conn: &Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let blob: Option<String> = conn.query_row("SELECT blob FROM files WHERE id = ?1", [id], |row| row.get(0)).optional()?;
    conn.execute("DELETE FROM files WHERE id = ?1", [id])?;
    let Some(blob) = blob else {
        return Ok(Vec::new());
    };
    conn.execute("UPDATE blobs SET refs = refs - 1 WHERE blob = ?1", [&blob])?;
    let left: Option<(i64, i64)> = conn.query_row("SELECT refs, bytes FROM blobs WHERE blob = ?1", [&blob], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
    match left {
        Some((refs, bytes)) if refs <= 0 => {
            conn.execute("DELETE FROM blobs WHERE blob = ?1", [&blob])?;
            conn.execute("UPDATE files_held SET bytes = bytes - ?1 WHERE one = 1", [bytes])?;
            Ok(vec![blob])
        }
        _ => Ok(Vec::new()),
    }
}

/// The bytes on the store's disk: each copy once, however many rows hold it, as
/// kept with the copies (`files_held`).
fn held_bytes(conn: &Connection) -> rusqlite::Result<u64> {
    let held: Option<i64> = conn.query_row("SELECT bytes FROM files_held WHERE one = 1", [], |row| row.get(0)).optional()?;
    Ok(held.unwrap_or(0).max(0) as u64)
}

/// What the store keeps of its copies (`held`, `refs`: each copy's count of
/// rows), beside what its rows say it would be (`counted`, `rows`): the tests'.
#[cfg(test)]
pub struct Recount {
    pub counted: u64,
    pub held: u64,
    pub rows: Vec<(String, i64)>,
    pub refs: Vec<(String, i64)>,
}

/// The file that says a directory is the chat's file store (`Files::open`).
pub const MARKER: &str = ".ai-chat-files";

#[cfg(test)]
mod tests;
