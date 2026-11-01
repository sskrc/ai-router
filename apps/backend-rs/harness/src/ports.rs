//! What the loop asks of the server, and does not own: the current settings,
//! the cards waiting for a click, and the files of a conversation.
//!
//! The loop (the turn's steps, the tools it runs itself) used to read and
//! write the conversation's store and the pools where it stood. It reaches
//! them through these three instead, so what it needs of the server is these
//! three and a few handles, and a loop that runs somewhere else (another
//! process, another node: ai-router-2026-11-01.md B4, B5) is given the same
//! three. The server's own implementations are in `server_ports.rs`: SQLite
//! and the pools. Nothing here names a store or a pool.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use rag_core::settings::Settings;

// ---------------------------------------------------------------------------
// The settings now
// ---------------------------------------------------------------------------

/// The settings as they are now. The loop looks again at each step and tool,
/// so a switch the admin turns while a turn runs is seen by it.
pub trait CurrentSettings: Send + Sync {
    fn current(&self) -> Arc<Settings>;
}

// ---------------------------------------------------------------------------
// The cards waiting for a click
// ---------------------------------------------------------------------------

/// What taking a card found.
#[derive(Debug, Clone, PartialEq)]
pub enum PendingTake {
    /// The card, and the conversation it was asked for in (none for a card
    /// not tied to one).
    Found { operation: Value, session_id: Option<String> },
    /// Never registered, already run, or expired.
    Missing,
    /// Registered by another user.
    Forbidden,
}

/// The cards that wait for the user's click. They outlive the turn that made
/// them (and a restart), so the click is a request of its own; what runs is
/// what was put here, never what the click carries.
pub trait PendingStore: Send + Sync {
    /// Registers `operation` under `operation_id` for `owner_uid`, tied to
    /// `session_id` when it is one of the owner's conversations. Expired
    /// cards go first, and past `max_per_owner` the owner's oldest.
    fn put(
        &self,
        operation_id: &str,
        owner_uid: u32,
        session_id: Option<&str>,
        operation: &Value,
        ttl_secs: i64,
        max_per_owner: i64,
    ) -> Result<(), String>;

    /// Takes the card out, for running it. Someone else's is refused and left
    /// where it is.
    fn take(&self, operation_id: &str, owner_uid: u32, ttl_secs: i64) -> Result<PendingTake, String>;
}

// ---------------------------------------------------------------------------
// The files of a conversation
// ---------------------------------------------------------------------------

/// The MIME type of the marker a shared camera frame leaves in a
/// conversation's row in place of the picture. The frontend says the same
/// (`cameraCapture.ts`).
pub const CAMERA_FRAME_MIME: &str = "application/x-camera-frame";

/// The head of the name a tool is given in place of a path.
pub const PREFIX: &str = "chat:";

/// The name the pictures of a web search's results are filed under; they are
/// the search's own thumbnails, not files of the conversation.
pub const SEARCH_THUMBNAIL_PREFIX: &str = "search-thumbnail-";

/// How a tool names the file `id` of a conversation, as the model is told.
pub fn reference(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// Whose a file of the conversation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maker {
    /// The user attached it.
    User,
    /// A tool made it for the conversation.
    Assistant,
}

impl Maker {
    /// How the model is told whose the file is.
    pub fn label(self) -> &'static str {
        match self {
            Maker::User => "利用者の添付",
            Maker::Assistant => "AI が作成",
        }
    }
}

/// A file of a conversation, as the conversation stores it.
#[derive(Debug, Clone)]
pub struct FileRow {
    pub id: String,
    pub name: String,
    pub mime: String,
    /// `image`, `text` or `document`.
    pub kind: String,
    pub size: i64,
}

/// A file of a conversation and whose it is.
#[derive(Debug, Clone)]
pub struct ListedFile {
    pub row: FileRow,
    pub made_by: Maker,
}

/// A recording sent ahead of the message that carries it: no conversation
/// holds it yet.
#[derive(Debug, Clone)]
pub struct StagedFile {
    pub path: PathBuf,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

/// The files of the conversations: what the user attached and what the tools
/// made. Every lookup is of the files the user owns.
#[async_trait::async_trait]
pub trait ChatFiles: Send + Sync {
    /// The file `id` among every conversation `uid` owns, and the
    /// conversation it is in.
    fn find(&self, uid: u32, id: &str) -> Result<Option<(String, FileRow)>, String>;

    /// [`Self::find`] for a call that runs in the conversation `session`: a
    /// store that holds one file for the same bytes in several conversations
    /// finds the one of this conversation first.
    fn find_in(&self, uid: u32, _session: Option<&str>, id: &str) -> Result<Option<(String, FileRow)>, String> {
        self.find(uid, id)
    }

    /// The files of the conversation `session_id`, newest first.
    fn list(&self, uid: u32, session_id: &str) -> Result<Vec<ListedFile>, String>;

    /// Where the bytes of the file `id` of the conversation lie, when they
    /// are still there.
    fn path_of(&self, session_id: &str, id: &str) -> Option<PathBuf>;

    /// The recording `uid` sent that no message carries yet.
    fn staged(&self, uid: u32, id: &str) -> Option<StagedFile>;

    /// Puts the bytes of a file where `path_of` finds them. `false` when they
    /// went nowhere (no room, no pool); the caller then files no row, or
    /// takes the one it made back, as it did when it wrote them itself.
    async fn write_bytes(&self, session_id: &str, id: &str, bytes: &[u8]) -> bool;

    /// Files a row for a file of the assistant's message `message_id`, under
    /// `id` when one is given (the bytes were written under it first).
    /// Returns the file's id.
    fn append(&self, message_id: &str, id: Option<&str>, kind: &str, name: &str, mime: &str, size: i64) -> Result<String, String>;
}

// ---------------------------------------------------------------------------
// A copy of a picture
// ---------------------------------------------------------------------------

/// The longer edge of the copy a model is shown: what the photo analysis sends
/// too, and more than a vision model looks at.
pub const MAX_EDGE: u32 = 1536;

/// The longer edge of a web search result's thumbnail as the chat files it: a
/// tile of the result grid, sharp at twice its size.
pub const THUMBNAIL_EDGE: u32 = 320;

/// The copy, and its type.
pub struct ImageCopy {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

/// The coder of a picture fetched from the web, read off its first bytes:
/// JPEG, PNG, GIF and WebP only, whatever the server said it was.
pub fn sniffed_coder(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some("jpeg"),
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => Some("png"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}
