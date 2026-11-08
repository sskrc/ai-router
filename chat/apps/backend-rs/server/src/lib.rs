//! The chat server (chat-product-split-2026-11-07.md, C1): the turn API that
//! runs the harness's loop for an app, with the app's own tools asked over the
//! stream the app opened, behind the chat's own tokens.
//!
//! - `cli`: `ai_chat serve` and the admin's commands on the tokens.
//! - `config`: the file (`/etc/ai-chat/ai-chat.toml`): `[server]`, `[router]`,
//!   `[[connections]]`, `[turns]`, `[harness]`.
//! - `connections`: where a turn's model is called: AI-Router, and the external
//!   APIs the server calls itself (C2).
//! - `db`, `tokens`, `policy`: `chat.db`, the chat's tokens and what each may
//!   do (section 3 of the plan), with the AI-Router token bound to each.
//! - `api`, `cors`, `limits`: the HTTP side, `GET /healthz` and the token layer.
//! - `capabilities`: `GET /v1/capabilities`, what a turn of the calling token can
//!   do now (C6).
//! - `liveness`: the round that hears AI-Router (what each bound AI-Router token
//!   may use) and the external APIs, which the turns and the capabilities read.
//! - `files`, `file_api`: the chat's files (`chat:<id>`), kept for a while for a
//!   token and its end users, and `/v1/files` (C4).
//! - `session_tokens`: the short tokens an app's server makes for its users'
//!   screens, signed, narrowed and for one end user (C5).
//! - `turns`: the turn API, copied from AI-Router's and made the chat's.

pub mod api;
pub mod capabilities;
pub mod cli;
pub mod config;
pub mod connections;
pub mod cors;
pub mod db;
pub mod error;
pub mod file_api;
pub mod files;
pub mod limits;
pub mod liveness;
pub mod policy;
pub mod server;
pub mod session_tokens;
pub mod tokens;
pub mod turns;
pub mod util;

#[cfg(test)]
mod guards;
#[cfg(test)]
pub mod testing;
