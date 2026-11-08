//! Where the tests of the chat's crates write the TypeScript of the chat's
//! types, and the one writer they share. Compiled with the feature `ts`.

use std::path::{Path, PathBuf};

/// Where the workspace package `chat/apps/chat-types` keeps its generated
/// TypeScript: the files the tests of the crates that own the chat's agreements
/// write (this crate's, and the chat server's for the turn's).
pub fn chat_types_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../chat-types/src")
}

/// A generated TypeScript file is what its test makes: with
/// `AI_CHAT_WRITE_GENERATED` set the test writes it into `dir`, and either way
/// it fails when the file on disk is not `text`. The switch is the chat's own,
/// as its other variables are: `ai-contract`'s writer of the same shape goes by
/// AI-Router's (chat-product-split-g5-2026-11-08.md).
pub fn settle_generated(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    if std::env::var_os("AI_CHAT_WRITE_GENERATED").is_some() {
        std::fs::write(&path, text).unwrap();
    }
    let written = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(written == text, "{file} is not what its test makes: write it again with AI_CHAT_WRITE_GENERATED=1 and commit it");
}
