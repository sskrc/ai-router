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
//! - `turns`: the turn API, copied from AI-Router's and made the chat's.
//!
//! The steps after this one fill what is still missing, and until they do the
//! place each fills answers that it is not there yet (`api::not_yet`): the
//! media and generation tools (C3), the chat's files (C4), the short tokens
//! (C5) and the capabilities (C6).

pub mod api;
pub mod cli;
pub mod config;
pub mod connections;
pub mod cors;
pub mod db;
pub mod error;
pub mod limits;
pub mod policy;
pub mod server;
pub mod tokens;
pub mod turns;
pub mod util;

#[cfg(test)]
mod guards;
#[cfg(test)]
pub mod testing;
