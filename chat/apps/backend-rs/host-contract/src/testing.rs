//! Where the tests of the chat's crates write the TypeScript of the chat's
//! types, and the one writer they share. Compiled with the feature `ts`.

use std::path::{Path, PathBuf};

pub use ai_contract::testing::settle_generated;

/// Where the workspace package `chat/apps/chat-types` keeps its generated
/// TypeScript: the files the tests of the crates that own the chat's agreements
/// write (this crate's, and the chat server's for the turn's).
pub fn chat_types_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../chat-types/src")
}
