//! The chat's foundations: what the harness and the chat server build on that
//! is no part of a turn (B1 of chat-product-split-2026-11-07.md).
//!
//! Copied from AI-Router's foundations (the copy's source: `ai-router-core`,
//! `apps/backend-rs/core/src/` of AI-Router's tree) and kept by the chat from
//! then on. Only what the chat uses came over, and what it was tied to there was
//! cut: the converters take no turn at a media queue (the chat server holds its
//! own count of runs, `[turns] media_runs`), hide the chat's data directory and
//! the places its configuration names rather than an app's storage, use no GPU
//! and no converter broker; the log reads `AI_CHAT_LOG` and `AI_CHAT_LOG_FORMAT`;
//! the users and the places the installer makes are the chat's own
//! (`setup_constants`), so AI-Router and the chat on one machine do not meet.
//!
//! The copies that may drift apart from AI-Router's, and the tests both keep the
//! same, are listed in AI-Router's repo-split-2026-11-02.md
//! ("ずれの恐れがある写し"); `guards.rs` holds this side's to their fingerprints.

pub mod converter;
pub mod converter_sandbox;
pub mod egress_proxy;
pub mod env;
pub mod ffmpeg;
pub mod http;
pub mod language;
pub mod logging;
pub mod process;
pub mod scratch;
pub mod setup_constants;
pub mod util;

// What the tests read: the crate's own sources, and the reader of the chat's
// sources as Rust's tokens that every crate's guards share.
#[cfg(test)]
mod source_scan;
#[cfg(any(test, feature = "test-support"))]
pub mod source_tokens;
#[cfg(test)]
mod guards;
