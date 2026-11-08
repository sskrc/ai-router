//! What an app that calls a turn of AI-Router reads and writes: its tools (the
//! definitions, the calls, the two phases, the cards and the answers), the
//! events a turn tells its screen, how a tool fails, which built-in tools a turn
//! may have (`tool_policy`), what a token's turns can do (`capabilities`), and
//! the small texts both sides agree on (ai-router-split-2026-11-02.md). The
//! loop that runs a turn is not here (`ai-harness`); nothing here reads the
//! settings or the models.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

pub mod answers;
pub mod args;
pub mod capabilities;
pub mod chat_api;
pub mod chat_files;
pub mod contract;
pub mod conversations;
pub mod error_text;
#[cfg(test)]
mod guards;
pub mod jobs;
pub mod limits;
pub mod lines;
pub mod result;
pub mod schema;
pub mod text;
pub mod tool_error;
pub mod tool_policy;
#[cfg(feature = "ts")]
pub mod testing;
#[cfg(all(test, feature = "ts"))]
mod ts_tests;
pub mod wire;

pub use answers::*;
pub use args::*;
pub use chat_files::*;
pub use contract::*;
pub use error_text::*;
pub use limits::*;
pub use result::*;
pub use schema::*;
pub use tool_error::*;
pub use wire::*;
