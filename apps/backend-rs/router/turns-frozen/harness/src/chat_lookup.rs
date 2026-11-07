//! The files of a conversation as a tool names them (`chat:<id>`): found through
//! the files the loop is given (`ports::ChatFiles`), and only the ones the user
//! owns in the conversation the call runs in (`ai_host_contract::chat_files`).

use super::*;

pub use ai_host_contract::chat_files::{bare_id, is_file, reference_id, ChatFile};

/// The file `id` of the conversation `session` that `uid` owns, among the files
/// the loop is given (`ChatContext::chat_files`).
pub fn resolve(state: &ChatContext, uid: u32, session: Option<&str>, id: &str) -> Result<ChatFile, ToolError> {
    ai_host_contract::chat_files::resolve_chat_file(&*state.chat_files, uid, session, id)
}
