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
use ai_harness::{ChatCatalog, ChatState};
use live::LiveTurn;
use parking_lot::Mutex;
use rag_core::http::Clients;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// How long the events of a turn that ended are kept for a reader that comes
/// back.
pub const RETAIN: Duration = Duration::from_secs(10 * 60);

/// How many ended turns are kept at most, whatever their age: each holds its
/// events, which a token that runs turns fast could pile up in ten minutes.
pub const KEEP_ENDED: usize = 1_000;

/// What the turns share: the harness's state that outlives a turn (the MCP
/// servers' connections), the HTTP clients, the numbers the harness knows the
/// holders by, and the turns themselves.
pub struct Turns {
    pub config: TurnsConfig,
    pub clients: Clients,
    /// The MCP servers' connections are shared; the rest of a turn's state
    /// (the runs of its cards, the caller's tools) is made for the turn.
    pub chat: Arc<ChatState>,
    /// The models' state of the turns: a model missing from its server is never
    /// fetched on a caller's request (`ChatCatalog::refusing`).
    pub models: Arc<ChatCatalog>,
    pub users: Arc<users::Users>,
    live: Mutex<HashMap<String, Arc<LiveTurn>>>,
}

impl Turns {
    pub fn new(clients: Clients, config: TurnsConfig, harness: &crate::config::HarnessConfig) -> Arc<Self> {
        // Made with every field given, so that nothing is read of the
        // process's environment (`ChatState::default` would).
        let chat = ChatState {
            operation_runs: Default::default(),
            trace: Default::default(),
            mcp: Arc::new(ai_harness::McpHost::with_settings(harness.mcp())),
            hosts: Default::default(),
            search: harness.search(),
        };
        Arc::new(Self { config, clients, chat: Arc::new(chat), models: Arc::new(ChatCatalog::refusing()), users: Arc::default(), live: Mutex::default() })
    }

    pub fn insert(&self, turn: Arc<LiveTurn>) {
        let mut live = self.live.lock();
        live.insert(turn.id.clone(), turn);
        // Past the limit, the turns that ended longest ago go (a running turn
        // is never dropped: it is counted by `max_running`).
        let ended = live.values().filter(|turn| turn.ended_at().is_some()).count();
        if ended > KEEP_ENDED {
            let mut by_age: Vec<(std::time::Instant, String)> = live.values().filter_map(|turn| turn.ended_at().map(|at| (at, turn.id.clone()))).collect();
            by_age.sort();
            for (_, id) in by_age.into_iter().take(ended - KEEP_ENDED) {
                live.remove(&id);
            }
        }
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

#[cfg(test)]
mod keeping_tests {
    use super::*;

    /// Turns that ended are kept to a number, the oldest going first; running
    /// ones stay.
    #[test]
    fn ended_turns_are_kept_to_a_number() {
        let turns = Turns::new(Clients::new(None).unwrap(), Default::default(), &Default::default());
        let running = LiveTurn::new("running".into(), "h".into());
        turns.insert(running.clone());
        for at in 0..KEEP_ENDED + 5 {
            let turn = LiveTurn::new(format!("t{at}"), "h".into());
            turn.end();
            turns.insert(turn);
        }
        assert!(turns.get("running", "h").is_some());
        assert!(turns.get("t0", "h").is_none(), "the oldest went");
        assert!(turns.get(&format!("t{}", KEEP_ENDED + 4), "h").is_some());
        assert_eq!(turns.running(), 1);
        assert!(turns.live.lock().len() <= KEEP_ENDED + 1);
    }
}
