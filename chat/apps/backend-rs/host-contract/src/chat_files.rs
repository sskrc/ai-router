//! The files of a conversation as a tool names them (`chat:<id>`) and as the
//! conversation's store holds them: the head of the name, the rows, whose a file
//! is, and the way a name is found among them. The backend's files' tools and
//! the loop's own tools name them the same way; the store that holds them is
//! each side's (`ChatFiles`).

use crate::text::file_ext_lower;
use crate::tool_error::ToolError;
use std::path::PathBuf;

/// The head of the name a tool is given in place of a path.
pub const PREFIX: &str = "chat:";

/// The name the pictures of a web search's results are filed under; they are
/// the search's own thumbnails, not files of the conversation.
pub const SEARCH_THUMBNAIL_PREFIX: &str = "search-thumbnail-";

/// How a tool names the file `id` of a conversation, as the model is told.
pub fn reference(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// The conversation a turn runs in, as the tools need to know it: whose files
/// these are, and the assistant's message the files a tool makes go under.
#[derive(Debug, Clone)]
pub struct TurnRecord {
    pub session_id: String,
    pub assistant_message_id: String,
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

/// A file of the conversation, found and ready to read.
#[derive(Debug, Clone)]
pub struct ChatFile {
    pub id: String,
    pub name: String,
    pub mime: String,
    /// `image`, `text` or `document`, as the conversation stores it.
    pub kind: String,
    pub size: u64,
    pub path: PathBuf,
    pub made_by: Maker,
}

impl ChatFile {
    /// How a tool names it, as the model is told.
    pub fn reference(&self) -> String {
        reference(&self.id)
    }

    pub fn extension(&self) -> String {
        file_ext_lower(&self.name)
    }
}

/// The id of a `chat:<id>` target; `None` for a path.
pub fn reference_id(target: &str) -> Option<&str> {
    target.trim().strip_prefix(PREFIX).map(str::trim)
}

/// An id as the model may write it: with the head, or without.
pub fn bare_id(id: &str) -> &str {
    reference_id(id).unwrap_or(id.trim())
}

/// Whether a row is a file of the conversation: not a search's thumbnail,
/// and not the marker a shared camera frame leaves.
pub fn is_file(row: &FileRow) -> bool {
    !(row.name.starts_with(SEARCH_THUMBNAIL_PREFIX) || row.mime == crate::wire::CAMERA_FRAME_MIME)
}

/// The file `id` of the conversation `session` that `uid` owns.
///
/// `session` is the conversation the call runs in. With none, only an upload
/// not yet sent with a message is found (the recording a message is about to
/// carry): a call that belongs to no conversation reads none of them. A file
/// of another conversation, even the same user's, is refused, and so is
/// another user's.
pub fn resolve_chat_file(files: &dyn ChatFiles, uid: u32, session: Option<&str>, id: &str) -> Result<ChatFile, ToolError> {
    let id = bare_id(id);
    if id.is_empty() {
        return Err("chat:<id> の id がありません".into());
    }
    let found = files.find_in(uid, session, id)?;
    let Some((owner_session, row)) = found else {
        // Not on a message yet: the upload the next message carries.
        let staged = files.staged(uid, id).ok_or_else(|| ToolError::from(format!("chat:{id} が見つかりません")))?;
        return Ok(ChatFile {
            id: id.to_string(),
            name: staged.name,
            mime: staged.mime,
            kind: "document".to_string(),
            size: staged.size,
            path: staged.path,
            made_by: Maker::User,
        });
    };
    if session != Some(owner_session.as_str()) {
        return Err(ToolError::final_error(format!("chat:{id} はこの会話のファイルではありません。この会話のファイルを確かめてください")));
    }
    if !is_file(&row) {
        return Err(ToolError::final_error(format!("chat:{id} は会話のファイルではありません")));
    }
    let path = files
        .path_of(&owner_session, &row.id)
        .ok_or_else(|| ToolError::from(format!("chat:{id} の実体が見つかりません (会話のファイルは消えたか、期限切れです)")))?;
    let made_by = files
        .list(uid, &owner_session)?
        .into_iter()
        .find(|file| file.row.id == row.id)
        .map_or(Maker::Assistant, |file| file.made_by);
    Ok(ChatFile { id: row.id, name: row.name, mime: row.mime, kind: row.kind, size: row.size.max(0) as u64, path, made_by })
}
