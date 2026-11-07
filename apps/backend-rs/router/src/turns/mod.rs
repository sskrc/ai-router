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
pub mod wire;
pub mod ytdlp;

use crate::config::TurnsConfig;
use ai_harness::{ChatCatalog, ChatState};
use live::LiveTurn;
use parking_lot::Mutex;
use ai_router_core::http::Clients;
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
    /// What the machine says to the harness (`[harness]`).
    pub deployment: Arc<ai_harness::FixedDeployment>,
    /// The models' state of the turns: a model missing from its server is never
    /// fetched on a caller's request (`ChatCatalog::refusing`).
    pub models: Arc<ChatCatalog>,
    pub users: Arc<users::Users>,
    live: Mutex<HashMap<String, Arc<LiveTurn>>>,
}

impl Turns {
    /// `hidden`: the places the stdio MCP servers do not see (what the configuration
    /// hides from the converters).
    pub fn new(clients: Clients, config: TurnsConfig, harness: &crate::config::HarnessConfig, hidden: Vec<std::path::PathBuf>) -> Arc<Self> {
        // What the machine says, from the file; the harness reads no variable.
        let deployment: Arc<ai_harness::FixedDeployment> = Arc::new(harness.deployment(config.card_ttl(), hidden));
        let chat = ChatState::new(deployment.clone());
        Arc::new(Self { config, clients, chat: Arc::new(chat), deployment, models: Arc::new(ChatCatalog::refusing()), users: Arc::default(), live: Mutex::default() })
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

/// The names of the tools a turn of `token` is offered, as the turn itself
/// would offer them (`api::create`): the harness's own (`run_code`,
/// `http_request`, `web_search`, `task`, ...) by the `[turns]` and `[harness]`
/// switches, the token's policy and the rows it may use, then the router's own
/// (`media`) by the token's services and the machine. A caller's tools are
/// not here: they come with the turn. What `GET /v1/capabilities` says of the
/// tools (`tools.names`), so an app does not offer what the turn would refuse.
pub fn offered_tool_names(state: &crate::api::AppState, token: &crate::tokens::TokenRecord, rows: &[ai_router_core::config::AiEndpoint], bundles: &[ai_router_core::llm_bundles::ModelBundle]) -> Vec<String> {
    use ai_harness::{offered_tools, Deployment, Offer, Reachability};
    struct Everything<'a>(&'a ai_harness::FixedDeployment);
    impl ai_router_core::row_choice::RowLiveness for Everything<'_> {
        fn answers(&self, _: &str, _: &str) -> bool {
            true
        }
    }
    impl Reachability for Everything<'_> {
        fn deployment(&self) -> &dyn Deployment {
            self.0
        }
        fn music_capabilities(&self, _: &str, _: &str) -> Option<ai_router_core::ai_service_client::music::MusicCapabilities> {
            None
        }
    }
    let policy = &token.policy;
    let own = media::specs().iter().map(|spec| (spec.name.to_string(), spec.provider.key().to_string())).collect();
    let servers = state.turns.chat.mcp.load_config().into_keys().collect();
    let tool_policy = settings::TurnPolicy { policy, builtin: None, servers, own }.tool_policy();
    let turn_settings = settings::turn_settings(&state.turns.config, policy, rows, bundles, tool_policy.clone());
    let models = ai_router_core::config::llm_models(&turn_settings.ai_endpoints, &Default::default());
    let liveness = Everything(state.turns.deployment.as_ref());
    let offer = Offer::new(&turn_settings, &liveness, &models);
    let mut names: Vec<String> = offered_tools(&offer).into_iter().map(|tool| tool.name().to_string()).collect();
    names.extend(media::offered_names(state, token, &tool_policy));
    names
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
        let turns = Turns::new(Clients::new(None).unwrap(), Default::default(), &Default::default(), Vec::new());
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
