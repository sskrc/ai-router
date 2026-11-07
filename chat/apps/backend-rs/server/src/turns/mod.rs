//! The turn API (chat-product-split-2026-11-07.md section 1, "the app's own
//! tools"): the harness's loop run for an app, with the app's tools asked over
//! the stream the app opened. Copied from AI-Router's turn API
//! (`router/src/turns`, which stays until A1) and made the chat's: the chat's
//! tokens, the chat's database, and AI-Router called with the AI-Router token
//! bound to the chat token (`upstream`).
//!
//! - `POST /v1/turns` runs a turn and streams its events (`api::create`).
//! - `GET /v1/turns/{id}/stream?after=` follows one again (`api::stream`).
//! - `POST /v1/turns/{id}/host-results` answers a call of a caller's tool.
//! - `POST /v1/turns/{id}/decisions` answers the card that stopped a turn and
//!   goes on with the turn (a turn of its own, streamed as the first is).
//! - `POST /v1/turns/{id}/stop` ends a running turn.
//!
//! The server keeps no conversation: what a turn adds to what the model reads
//! (`transcript_append`, in its `turn_end`) is the caller's to keep and send
//! back as `messages`. What it keeps of a turn is the card that waits for a
//! click (`chat.db`) and, for a while after it ends, the turn's events, for a
//! reader that comes back.

pub mod api;
pub mod events;
pub mod live;
pub mod own;
pub mod ports;
pub mod remote;
pub mod request;
pub mod run;
pub mod settings;
pub mod transcript;
pub mod upstream;
pub mod users;
pub mod wire;

use crate::config::{Config, TurnsConfig};
use ai_harness::{ChatCatalog, ChatState};
use ai_router_core::http::Clients;
use live::LiveTurn;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How long the events of a turn that ended are kept for a reader that comes
/// back.
pub const RETAIN: Duration = Duration::from_secs(10 * 60);

/// How many ended turns are kept at most, whatever their age: each holds its
/// events, which a token that runs turns fast could pile up in ten minutes.
pub const KEEP_ENDED: usize = 1_000;

/// The directory of the data directory the turns' files are written in while
/// the turns run (`ports::TurnFiles`).
pub const SCRATCH_DIR: &str = "turn-files";

/// What the turns share: the harness's state that outlives a turn (the MCP
/// servers' connections), the HTTP clients, the numbers the harness knows the
/// holders by, and the turns themselves.
pub struct Turns {
    pub config: TurnsConfig,
    /// AI-Router's base URL (`[router] url`); none: no turn runs.
    pub router: Option<String>,
    pub clients: Clients,
    /// The MCP servers' connections are shared; the rest of a turn's state
    /// (the runs of its cards, the caller's tools) is made for the turn.
    pub chat: Arc<ChatState>,
    /// What the machine says to the harness (`[harness]`).
    pub deployment: Arc<ai_harness::FixedDeployment>,
    /// The models' state of the turns: a model missing from its server is never
    /// fetched on a caller's request (`ChatCatalog::refusing`).
    pub models: Arc<ChatCatalog>,
    /// The harness's own slots and row choice around a call (`ai-router-core`'s,
    /// until C2): the turns' rows take as many calls as a row may (`upstream`).
    pub slots: Arc<ai_router_core::llm_slots::LlmSlots>,
    pub choice: Arc<ai_router_core::row_choice::RowChoice>,
    pub users: Arc<users::Users>,
    /// What AI-Router refused lately (`upstream`).
    pub upstream: upstream::Upstream,
    /// Where the turns' files are written while they run.
    pub scratch: PathBuf,
    live: Mutex<HashMap<String, Arc<LiveTurn>>>,
}

impl Turns {
    /// `hidden`: the places the stdio MCP servers do not see (what the configuration
    /// hides from the converters).
    pub fn new(clients: Clients, config: &Config, hidden: Vec<PathBuf>) -> Arc<Self> {
        // What the machine says, from the file; the harness reads no variable.
        let deployment: Arc<ai_harness::FixedDeployment> = Arc::new(config.harness.deployment(config.turns.card_ttl(), hidden));
        let chat = ChatState::new(deployment.clone());
        Arc::new(Self {
            config: config.turns.clone(),
            router: config.router.as_ref().map(|router| router.url.clone()),
            clients,
            chat: Arc::new(chat),
            deployment,
            models: Arc::new(ChatCatalog::refusing()),
            slots: Arc::default(),
            choice: Arc::default(),
            users: Arc::default(),
            upstream: upstream::Upstream::default(),
            scratch: config.server.data_dir.join(SCRATCH_DIR),
            live: Mutex::default(),
        })
    }

    /// Takes `turn` among the running turns, unless `[turns] max_running` are
    /// running already. The count and the taking are one step under the lock,
    /// so turns that start at once never pass the number together.
    pub fn admit(&self, turn: Arc<LiveTurn>) -> bool {
        let mut live = self.live.lock();
        if live.values().filter(|turn| turn.ended_at().is_none()).count() >= self.config.max_running {
            return false;
        }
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
        true
    }

    /// The turn `id`, if it is `holder`'s (the token's) and is still kept.
    pub fn get(&self, id: &str, holder: &str) -> Option<Arc<LiveTurn>> {
        self.live.lock().get(id).filter(|turn| turn.holder == holder).cloned()
    }

    /// How many turns are running.
    #[cfg(test)]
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
mod keeping_tests {
    use super::*;

    /// Turns that ended are kept to a number, the oldest going first; running
    /// ones stay.
    #[test]
    fn ended_turns_are_kept_to_a_number() {
        let config = Config::parse("[server]\nlisten = \"127.0.0.1:0\"\n").unwrap();
        let turns = Turns::new(Clients::new(None).unwrap(), &config, Vec::new());
        let running = LiveTurn::new("running".into(), "h".into());
        assert!(turns.admit(running.clone()));
        for at in 0..KEEP_ENDED + 5 {
            let turn = LiveTurn::new(format!("t{at}"), "h".into());
            turn.end();
            assert!(turns.admit(turn), "an ended turn takes no place of the running");
        }
        assert!(turns.get("running", "h").is_some());
        assert!(turns.get("running", "other").is_none(), "another holder's");
        assert!(turns.get("t0", "h").is_none(), "the oldest went");
        assert!(turns.get(&format!("t{}", KEEP_ENDED + 4), "h").is_some());
        assert_eq!(turns.running(), 1);
        assert!(turns.live.lock().len() <= KEEP_ENDED + 1);
        assert_eq!(turns.sweep(), 0, "none ended ten minutes ago");
    }

    /// No more than `max_running` turns run at once; one that ends makes room.
    #[test]
    fn no_more_turns_run_than_the_machine_says() {
        let config = Config::parse("[server]\nlisten = \"127.0.0.1:0\"\n[turns]\nmax_running = 2\n").unwrap();
        let turns = Turns::new(Clients::new(None).unwrap(), &config, Vec::new());
        let (first, second) = (LiveTurn::new("a".into(), "h".into()), LiveTurn::new("b".into(), "h".into()));
        assert!(turns.admit(first.clone()) && turns.admit(second));
        assert!(!turns.admit(LiveTurn::new("c".into(), "h".into())));
        assert!(turns.get("c", "h").is_none(), "a turn refused is not kept");
        first.end();
        assert!(turns.admit(LiveTurn::new("d".into(), "h".into())));
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ts_tests;
