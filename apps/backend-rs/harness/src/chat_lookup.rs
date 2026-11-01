//! The files of a conversation as a tool names them (`chat:<id>`): found through
//! the files the loop is given (`ports::ChatFiles`), and only the ones the user
//! owns in the conversation the call runs in.

use super::*;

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
        crate::text::file_ext_lower(&self.name)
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
pub fn is_file(row: &super::ports::FileRow) -> bool {
    !(row.name.starts_with(SEARCH_THUMBNAIL_PREFIX) || row.mime == CAMERA_FRAME_MIME)
}

/// The file `id` of the conversation `session` that `uid` owns.
///
/// `session` is the conversation the call runs in. With none, only an upload
/// not yet sent with a message is found (the recording a message is about to
/// carry): a call that belongs to no conversation reads none of them. A file
/// of another conversation, even the same user's, is refused, and so is
/// another user's.
pub fn resolve(state: &ChatContext, uid: u32, session: Option<&str>, id: &str) -> Result<ChatFile, ToolError> {
    resolve_in(&*state.chat_files, uid, session, id)
}

/// [`resolve`] over the conversations' files of an app that holds them itself
/// (the backend's tools of the files, which have no loop around them).
pub fn resolve_in(files: &dyn ChatFiles, uid: u32, session: Option<&str>, id: &str) -> Result<ChatFile, ToolError> {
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
