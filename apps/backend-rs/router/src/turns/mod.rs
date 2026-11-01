//! The turn API (ai-router-2026-11-01.md section 7): the harness's loop run for
//! a caller, with the caller's tools asked over the stream the caller opened.
//!
//! - `POST /v1/turns` runs a turn and streams its events (`api::create`).
//! - `GET /v1/turns/{id}/stream?after=` follows one again (`api::stream`).
//! - `POST /v1/turns/{id}/host-results` answers a call of a caller's tool.
//! - `POST /v1/turns/{id}/decisions` answers the card that stopped a turn and
//!   goes on with the turn (a turn of its own, streamed as the first is).
//! - `POST /v1/turns/{id}/stop` ends a running turn.
//!
//! The router keeps no conversation: what a turn adds to what the model reads
//! (`transcript_append`, in its `turn_end`) is the caller's to keep and send
//! back as `messages`. What it keeps of a turn is the card that waits for a
//! click (`router.db`) and, for a while after it ends, the turn's events, for a
//! reader that comes back.

pub mod api;
pub mod events;
pub mod live;
pub mod media;
pub mod own;
pub mod ports;
pub mod remote;
pub mod request;
pub mod run;
pub mod settings;
pub mod transcript;
pub mod users;

use crate::config::TurnsConfig;
use ai_harness::ChatState;
use live::LiveTurn;
use parking_lot::Mutex;
use rag_core::http::Clients;
use rag_core::llm::ModelCatalog;
use rag_core::ollama::Pulls;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// How long the events of a turn that ended are kept for a reader that comes
/// back.
pub const RETAIN: Duration = Duration::from_secs(10 * 60);

/// What the turns share: the harness's state that outlives a turn (the MCP
/// servers' connections), the HTTP clients, the numbers the harness knows the
/// holders by, and the turns themselves.
pub struct Turns {
    pub config: TurnsConfig,
    pub clients: Clients,
    /// The MCP servers' connections are shared; the rest of a turn's state
    /// (the runs of its cards, the caller's tools) is made for the turn.
    pub chat: Arc<ChatState>,
    pub models: Arc<ModelCatalog<Pulls>>,
    pub users: Arc<users::Users>,
    live: Mutex<HashMap<String, Arc<LiveTurn>>>,
}

impl Turns {
    pub fn new(clients: Clients, config: TurnsConfig) -> Arc<Self> {
        Arc::new(Self { config, clients, chat: Arc::default(), models: Arc::default(), users: Arc::default(), live: Mutex::default() })
    }

    pub fn insert(&self, turn: Arc<LiveTurn>) {
        self.live.lock().insert(turn.id.clone(), turn);
    }

    /// The turn `id`, if it is `holder`'s (the token's) and is still kept.
    pub fn get(&self, id: &str, holder: &str) -> Option<Arc<LiveTurn>> {
        self.live.lock().get(id).filter(|turn| turn.holder == holder).cloned()
    }

    /// How many turns are running.
    pub fn running(&self) -> usize {
        self.live.lock().values().filter(|turn| turn.ended_at().is_none()).count()
    }

    /// The turns that ended a while ago are forgotten. How many went.
    pub fn sweep(&self) -> usize {
        let mut live = self.live.lock();
        let before = live.len();
        live.retain(|_, turn| turn.ended_at().is_none_or(|at| at.elapsed() < RETAIN));
        before - live.len()
    }
}

#[cfg(test)]
mod tests;
