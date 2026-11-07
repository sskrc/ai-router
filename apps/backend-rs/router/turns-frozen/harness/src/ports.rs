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

use std::sync::Arc;

use serde_json::Value;

use super::turn_settings::TurnSettings;

// ---------------------------------------------------------------------------
// The settings now
// ---------------------------------------------------------------------------

/// The settings as they are now. The loop looks again at each step and tool,
/// so a switch the admin turns while a turn runs is seen by it.
pub trait CurrentSettings: Send + Sync {
    fn current(&self) -> Arc<TurnSettings>;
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

// What a file of a conversation is, how a tool names it and the trait of the app
// that holds them are the contract's (the backend's own tools name them the same
// way); the paths stay.
pub use ai_host_contract::chat_files::{reference, ChatFiles, FileRow, ImageCopy, ListedFile, Maker, StagedFile, MAX_EDGE, PREFIX, SEARCH_THUMBNAIL_PREFIX, THUMBNAIL_EDGE};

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
