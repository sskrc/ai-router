//! What the chat server last heard of AI-Router and of the external APIs: found
//! by background rounds, and read by the requests, which never ask themselves
//! (chat-product-split-2026-11-07.md, C6). AI-Router's own liveness round does the
//! same for its servers. A turn's start, the tools it is offered and
//! `GET /v1/capabilities` read what was heard, so none of them waits on an
//! AI-Router that does not answer (a turn waits a moment for a binding no round
//! has asked yet, below).
//!
//! - **AI-Router**, every `[router] poll_seconds`: `GET /v1/capabilities` with each
//!   AI-Router token bound to a live chat token whose turns may use it
//!   (`run::may_use_router`) and that a request has read (a binding nobody uses is
//!   not asked). What is heard is kept by the token's fingerprint, never by the
//!   token: the chat tokens bound to one AI-Router token share what it may use (it
//!   is all any of them may use), and none reads another binding's. A binding no
//!   live chat token has any more is forgotten.
//! - **Not heard** (not asked yet, or nothing heard for `[router] stale_seconds`):
//!   not known, and what is not known is not offered: no tool of AI-Router's
//!   services, no row of it (a turn on one is refused `503 router_unavailable`). A
//!   request that reads a binding no round has asked yet wakes the round, which
//!   asks it at once; a turn waits for that answer [`FIRST_ANSWER_WAIT`] at most.
//! - **Refused** (`401 invalid_token`): AI-Router counts the refused tokens of an
//!   address (the chat server's, for every app) and stops answering it for the
//!   rest of a minute past 30 of them (RS-13): one app's refused token would stop
//!   every app's. So the round keeps what it sends that may be refused far below
//!   that: no more than [`REFUSALS_PER_MINUTE`] refusals in any minute, of which
//!   the bindings heard before keep [`KEPT_FOR_THE_HEARD`] (the others are asked
//!   only within the rest). A refused binding is left out of the rounds (its turns
//!   are refused here, `424 router_token_refused`), and asked again only once a
//!   request reads it after its wait, which starts at
//!   [`REFUSED_BINDING_REMEMBERED`] and doubles each time it is refused again, to
//!   [`REFUSED_BINDING_LONGEST`]. Binding the chat token to another AI-Router token
//!   is another binding.
//! - **A round's length.** It asks the bindings by how long ago each was asked
//!   last (so every one is asked in its turn), no more than [`MAX_BINDINGS`], a few
//!   at once; it starts no question that would end past half of `stale_seconds`,
//!   and leaves the rest to the next round.
//! - **The external APIs**, in a round of their own (a slow API does not hold up
//!   AI-Router's): each connection a live token names, its models' route with its
//!   key (`llm-wire`'s probe), and, when it answers, what each model offers
//!   (`LlmClient::abilities`, through the catalog the turns use), the models at
//!   once, the connection within [`EXTERNAL_DEADLINE`]. A turn on one is not held
//!   back by what was heard: the turn tries.
//!
//! The rounds take no place among a token's calls (a light GET), and stop with
//! the server. What they log is a state, a status, a code and a count: never a
//! token, a key, a fingerprint or an address.

use crate::connections::Reach as ConnectionReach;
use crate::db::Db;
use crate::tokens::{RouterToken, TokenRecord};
use crate::turns::Turns;
use crate::util::now_ms;
use ai_router_client::{Capabilities, RouterClient};
use futures::StreamExt;
use llm_wire::llm::{Abilities, LlmClient, LlmServer, ServerState};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{watch, Notify};

/// How long an AI-Router token AI-Router refused is left alone at first: the turns
/// of the chat tokens bound to it are refused here meanwhile. Each refusal after
/// doubles it, to [`REFUSED_BINDING_LONGEST`].
pub const REFUSED_BINDING_REMEMBERED: Duration = Duration::from_secs(60);
pub const REFUSED_BINDING_LONGEST: Duration = Duration::from_secs(60 * 60);

/// The most refusals the rounds draw from AI-Router in any minute, all bindings
/// together: AI-Router stops answering an address for the rest of a minute past
/// 30 (its `AUTH_FAILURES_PER_MINUTE`).
pub const REFUSALS_PER_MINUTE: usize = 5;

/// Of those, what the bindings heard before keep for themselves: one revoked of
/// them is refused once, and the bindings never heard, or refused before, are
/// asked only within the rest, so they never keep the heard ones from being asked.
pub const KEPT_FOR_THE_HEARD: usize = 2;

/// What one question of the round waits, well inside a round.
const ASK_TIMEOUT: Duration = Duration::from_secs(5);

/// How many questions of a round are out at once.
const ASKS_AT_ONCE: usize = 8;

/// The most bindings a round asks: an operator's AI-Router tokens are a handful;
/// past this the rest are asked by the next rounds, the longest unasked first.
pub const MAX_BINDINGS: usize = 256;

/// The least time between two rounds when a request wakes the round.
const WOKEN_GAP: Duration = Duration::from_secs(1);

/// How long a turn waits for the first answer for a binding no round has asked
/// yet (the request woke the round), before it is refused for now.
pub const FIRST_ANSWER_WAIT: Duration = Duration::from_secs(2);

/// How long the external API of a connection is given in a round, its models'
/// abilities included.
const EXTERNAL_DEADLINE: Duration = Duration::from_secs(8);

/// How long a binding the rounds ask goes unheard from its first failure before
/// the log says so.
const UNHEARD_SAID_AFTER: Duration = Duration::from_secs(60);

/// What stands for an AI-Router token in memory: its SHA-256, so a binding is
/// told from another without keeping a second copy of the token.
pub fn fingerprint(token: &RouterToken) -> String {
    hex::encode(Sha256::digest(token.expose().as_bytes()))
}

/// What AI-Router last said a binding may use, and when.
struct Heard {
    capabilities: Arc<Capabilities>,
    at: Instant,
    at_ms: i64,
}

/// One binding, as the rounds and the requests know it.
#[derive(Default)]
struct Binding {
    heard: Option<Heard>,
    /// A request read it: the rounds ask it (until it is refused).
    wanted: bool,
    /// An answer or a failure came of asking it.
    asked: bool,
    last_asked: Option<Instant>,
    /// When AI-Router refused it, and how long it is left alone since.
    refused: Option<(Instant, Duration)>,
    /// When asking it first failed, never heard since.
    unheard_since: Option<Instant>,
    /// It was heard, and the rounds since have not heard it (said once in the log).
    failing: bool,
}

/// What an external API's connection did when the round asked it last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalState {
    Up,
    /// It did not answer, or answered with an error.
    Down,
    /// It refused the key (401, 403).
    Refused,
}

/// What the round heard of an external API's connection: its state, and what
/// each of its models offers (by the name a turn gives it) when it answered.
#[derive(Debug, Clone)]
pub struct External {
    pub state: ExternalState,
    pub at_ms: i64,
    pub abilities: HashMap<String, Abilities>,
    at: Instant,
}

/// What a request reads of AI-Router for one binding.
pub enum RouterNow {
    Heard { capabilities: Arc<Capabilities>, at_ms: i64 },
    /// AI-Router refused the AI-Router token lately.
    Refused,
    /// No round has asked it yet (it was woken to).
    NotYet,
    /// Nothing heard of it for `stale_seconds`, or never though it was asked: it
    /// last answered then, if ever.
    Stale { at_ms: Option<i64> },
}

/// What the log said last of the bindings, so it says it again only when it changes.
#[derive(Default)]
struct Said {
    unheard: usize,
    left_out: usize,
}

/// The register: the rounds fill it, the requests read it.
pub struct Liveness {
    poll: Duration,
    stale: Duration,
    bindings: Mutex<HashMap<String, Binding>>,
    /// When AI-Router refused a binding, in the last minute.
    refusals: Mutex<VecDeque<Instant>>,
    external: Mutex<HashMap<String, External>>,
    wake: Notify,
    /// Moves on each time a round has recorded what it heard: what a waiting turn
    /// looks at again.
    recorded: watch::Sender<u64>,
    said: Mutex<Said>,
}

// What it holds is by fingerprint: nothing of it is printed.
impl std::fmt::Debug for Liveness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Liveness").field("poll", &self.poll).field("stale", &self.stale).finish_non_exhaustive()
    }
}

/// What came of asking AI-Router for one binding.
enum Asked {
    Heard(Box<Capabilities>),
    Refused,
    Failed,
}

/// The live tokens, or none when the table cannot be read.
async fn live_tokens(db: &Db) -> Option<Vec<TokenRecord>> {
    match db.run(crate::tokens::list).await {
        Ok(tokens) => Some(tokens.into_iter().filter(|token| token.revoked_at.is_none()).collect()),
        Err(error) => {
            tracing::warn!(%error, "the round could not read the tokens");
            None
        }
    }
}

impl Liveness {
    /// A round every `poll`; what it heard believed for `stale`.
    pub fn new(poll: Duration, stale: Duration) -> Self {
        Self {
            poll,
            stale,
            bindings: Mutex::default(),
            refusals: Mutex::default(),
            external: Mutex::default(),
            wake: Notify::new(),
            recorded: watch::channel(0).0,
            said: Mutex::default(),
        }
    }

    /// What was heard of AI-Router for the AI-Router token `token`: read, never
    /// asked. Reading it makes the rounds ask it; one no round has asked yet wakes
    /// the round (no more than once a second: `run`). A refused one is asked again
    /// once it is read after its wait.
    pub fn router(&self, token: &RouterToken) -> RouterNow {
        let now = Instant::now();
        let mut bindings = self.bindings.lock();
        let binding = bindings.entry(fingerprint(token)).or_default();
        if let Some((at, wait)) = binding.refused {
            if now.duration_since(at) >= wait && !binding.wanted {
                binding.wanted = true;
                self.wake.notify_one();
            }
            return RouterNow::Refused;
        }
        binding.wanted = true;
        match &binding.heard {
            Some(heard) if now.duration_since(heard.at) < self.stale => RouterNow::Heard { capabilities: heard.capabilities.clone(), at_ms: heard.at_ms },
            Some(heard) => RouterNow::Stale { at_ms: Some(heard.at_ms) },
            None if binding.asked => RouterNow::Stale { at_ms: None },
            None => {
                self.wake.notify_one();
                RouterNow::NotYet
            }
        }
    }

    /// [`Self::router`], and for a binding no round has asked yet, the round's
    /// first answer waited for `max` at most (a turn's start: before it takes a
    /// place among the running turns, and dropped with the request).
    pub async fn router_waiting(&self, token: &RouterToken, max: Duration) -> RouterNow {
        let mut recorded = self.recorded.subscribe();
        let until = tokio::time::Instant::now() + max;
        loop {
            let now = self.router(token);
            if !matches!(now, RouterNow::NotYet) {
                return now;
            }
            if tokio::time::timeout_at(until, recorded.changed()).await.is_err() {
                return RouterNow::NotYet;
            }
        }
    }

    /// What was heard of the external API's connection `name`, when it was heard
    /// lately.
    pub fn external(&self, name: &str) -> Option<External> {
        self.external.lock().get(name).filter(|heard| heard.at.elapsed() < self.stale).cloned()
    }

    /// One round of each (the tests' way: the server runs them apart, `run`).
    pub async fn round(&self, turns: &Turns, db: &Db) {
        tokio::join!(self.round_routers(turns, db), self.round_externals(turns, db));
    }

    /// How many more refusals the last minute leaves room for.
    fn room(&self) -> usize {
        let mut refusals = self.refusals.lock();
        while refusals.front().is_some_and(|at| at.elapsed() >= Duration::from_secs(60)) {
            refusals.pop_front();
        }
        REFUSALS_PER_MINUTE.saturating_sub(refusals.len())
    }

    /// One round of AI-Router: the bindings the live tokens may use it with and a
    /// request read, the ones heard before first, each in its turn, within the
    /// refusals' room and half of `stale_seconds`.
    pub async fn round_routers(&self, turns: &Turns, db: &Db) {
        let Some(url) = turns.router.as_deref() else { return };
        let Some(live) = live_tokens(db).await else { return };
        let started = Instant::now();
        let deadline = self.stale / 2;
        let ask_timeout = ASK_TIMEOUT.min(deadline / 2);
        // The bindings, each once.
        let mut bound: HashMap<String, RouterToken> = HashMap::new();
        for token in &live {
            if let Some(router_token) = token.router_token.as_ref().filter(|_| crate::turns::run::may_use_router(turns, &token.policy)) {
                bound.entry(fingerprint(router_token)).or_insert_with(|| router_token.clone());
            }
        }
        // The wanted ones, the longest unasked first (never asked before all, the
        // fingerprint settling a tie), so many at most: every one is asked in its turn.
        let mut wanted: Vec<(Option<Instant>, String, bool)> = {
            let mut bindings = self.bindings.lock();
            bindings.retain(|print, _| bound.contains_key(print));
            bindings.iter().filter(|(_, binding)| binding.wanted).map(|(print, binding)| (binding.last_asked, print.clone(), binding.heard.is_some() && binding.refused.is_none())).collect()
        };
        wanted.sort();
        let left_out = wanted.len().saturating_sub(MAX_BINDINGS);
        wanted.truncate(MAX_BINDINGS);
        let mut queue: VecDeque<(String, bool)> = wanted.into_iter().map(|(_, print, heard)| (print, heard)).collect();
        while !queue.is_empty() && started.elapsed() + ask_timeout <= deadline {
            // A batch draws no more refusals than the minute has room for: the heard
            // ones (one may have been revoked) within all of it, the others (never
            // heard, or refused before) within what the heard ones do not keep. One
            // of those with no room left in the minute waits for a later round.
            let room = self.room();
            let others_room = room.saturating_sub(KEPT_FOR_THE_HEARD);
            let (mut batch, mut others, mut later) = (Vec::new(), 0, VecDeque::new());
            while let Some((print, heard)) = queue.pop_front() {
                if batch.len() >= room.min(ASKS_AT_ONCE) {
                    later.push_back((print, heard));
                } else if heard {
                    batch.push(print);
                } else if others < others_room {
                    others += 1;
                    batch.push(print);
                } else if others_room > 0 {
                    later.push_back((print, heard));
                }
            }
            queue = later;
            if batch.is_empty() {
                break;
            }
            let answers = futures::future::join_all(batch.into_iter().map(|print| {
                let client = RouterClient::of(&turns.clients.ai, url, bound[&print].expose());
                async move { (print, ask(client, ask_timeout).await) }
            }))
            .await;
            for (print, answer) in answers {
                self.record(&print, answer);
            }
            // A turn that waits for one of these looks again.
            self.recorded.send_modify(|count| *count += 1);
        }
        self.say(left_out);
        self.recorded.send_modify(|count| *count += 1);
    }

    /// What came of asking for one binding, kept.
    fn record(&self, print: &str, answer: Asked) {
        let now = Instant::now();
        let mut bindings = self.bindings.lock();
        let Some(binding) = bindings.get_mut(print) else { return };
        binding.asked = true;
        binding.last_asked = Some(now);
        match answer {
            Asked::Heard(capabilities) => {
                binding.heard = Some(Heard { capabilities: Arc::from(capabilities), at: now, at_ms: now_ms() });
                binding.refused = None;
                binding.unheard_since = None;
                binding.failing = false;
            }
            Asked::Refused => {
                let wait = binding.refused.map_or(REFUSED_BINDING_REMEMBERED, |(_, wait)| (wait * 2).min(REFUSED_BINDING_LONGEST));
                binding.refused = Some((now, wait));
                binding.heard = None;
                binding.wanted = false;
                self.refusals.lock().push_back(now);
                tracing::warn!(wait_seconds = wait.as_secs(), "AI-Router refused an AI-Router token bound to a chat token; it is left alone, and asked again only when a request reads it after the wait");
            }
            // What was heard before stays until it is stale.
            Asked::Failed => {
                if binding.heard.is_some() {
                    if !binding.failing {
                        binding.failing = true;
                        tracing::warn!(stale_seconds = self.stale.as_secs(), "AI-Router stopped answering the round for a binding; what it said last is kept until it is stale");
                    }
                } else {
                    binding.unheard_since.get_or_insert(now);
                }
            }
        }
    }

    /// The log, when what it says of the bindings changed: how many were never
    /// heard though asked for a while, how many a round had to leave out.
    fn say(&self, left_out: usize) {
        let unheard = self.bindings.lock().values().filter(|binding| binding.heard.is_none() && binding.refused.is_none() && binding.unheard_since.is_some_and(|since| since.elapsed() >= UNHEARD_SAID_AFTER)).count();
        let mut said = self.said.lock();
        if unheard != said.unheard {
            if unheard > 0 {
                tracing::warn!(bindings = unheard, "AI-Router has not answered the rounds for bound AI-Router tokens since they were first asked, a minute or more");
            } else {
                tracing::info!("AI-Router answers the rounds for every bound AI-Router token they ask");
            }
            said.unheard = unheard;
        }
        if left_out != said.left_out {
            if left_out > 0 {
                tracing::warn!(left_out, asked = MAX_BINDINGS, "more AI-Router tokens are bound and used than a round asks; the rest are asked by the next rounds");
            }
            said.left_out = left_out;
        }
    }

    /// One round of the external APIs: each connection a live token names, at once,
    /// each within [`EXTERNAL_DEADLINE`].
    pub async fn round_externals(&self, turns: &Turns, db: &Db) {
        let Some(live) = live_tokens(db).await else { return };
        let mut named: Vec<String> = Vec::new();
        for name in live.iter().flat_map(|token| token.policy.connections.iter()) {
            let direct = turns.connections.get(name).is_some_and(|connection| matches!(connection.reach, ConnectionReach::Direct { .. }));
            if direct && !named.contains(name) {
                named.push(name.clone());
            }
        }
        self.external.lock().retain(|name, _| named.contains(name));
        let heard: Vec<(String, Option<External>)> = futures::stream::iter(named)
            .map(|name| async move {
                let heard = probe(turns, &name).await;
                (name, heard)
            })
            .buffer_unordered(ASKS_AT_ONCE)
            .collect()
            .await;
        self.external.lock().extend(heard.into_iter().filter_map(|(name, heard)| heard.map(|heard| (name, heard))));
    }

    /// AI-Router's round every `poll` (or sooner when a request wakes it, no sooner
    /// than a second after the last), and the external APIs' every `poll` apart
    /// from it, until the server stops.
    pub async fn run(turns: Arc<Turns>, db: Db) {
        let liveness = &turns.liveness;
        let routers = async {
            loop {
                let started = Instant::now();
                liveness.round_routers(&turns, &db).await;
                tokio::select! {
                    _ = tokio::time::sleep(liveness.poll.saturating_sub(started.elapsed())) => {}
                    _ = liveness.wake.notified() => tokio::time::sleep(WOKEN_GAP.saturating_sub(started.elapsed())).await,
                }
            }
        };
        let externals = async {
            loop {
                let started = Instant::now();
                liveness.round_externals(&turns, &db).await;
                tokio::time::sleep(liveness.poll.saturating_sub(started.elapsed())).await;
            }
        };
        tokio::join!(routers, externals);
    }

    /// What was heard, made `by` older (the tests' clock).
    #[cfg(test)]
    pub fn age(&self, by: Duration) {
        let older = |at: &mut Instant| *at = at.checked_sub(by).unwrap_or(*at);
        for binding in self.bindings.lock().values_mut() {
            if let Some(heard) = binding.heard.as_mut() {
                older(&mut heard.at);
            }
            if let Some((at, _)) = binding.refused.as_mut() {
                older(at);
            }
            binding.last_asked.as_mut().map(older);
            binding.unheard_since.as_mut().map(older);
        }
        self.refusals.lock().iter_mut().for_each(older);
        self.external.lock().values_mut().for_each(|heard| older(&mut heard.at));
    }
}

/// AI-Router asked what a binding may use (`GET /v1/capabilities`), for so long:
/// the one place the chat server asks it (the guard
/// `ai_routers_capabilities_are_asked_by_the_round_alone`).
async fn ask(client: Option<RouterClient>, timeout: Duration) -> Asked {
    // A bound token is printable ASCII (`RouterToken::parse`): it always goes in a header.
    let Some(client) = client else { return Asked::Failed };
    match tokio::time::timeout(timeout, client.capabilities()).await {
        Ok(Ok(capabilities)) => Asked::Heard(Box::new(capabilities)),
        Ok(Err(error)) if error.is_invalid_token() => Asked::Refused,
        Ok(Err(error)) => {
            // The status and AI-Router's code: never the token or the address.
            tracing::debug!(status = error.status(), code = error.code(), unreachable = error.is_unreachable(), "AI-Router did not answer the round for a binding");
            Asked::Failed
        }
        Err(_) => {
            tracing::debug!("AI-Router did not answer the round for a binding in time");
            Asked::Failed
        }
    }
}

/// The external API's connection `name` asked (its models' route with its key),
/// and, when it answers, what each of its models offers, all at once, within
/// [`EXTERNAL_DEADLINE`]. None: not one of the file's.
async fn probe(turns: &Turns, name: &str) -> Option<External> {
    let connection = turns.connections.get(name)?;
    let ConnectionReach::Direct { provider, url, api_key, .. } = &connection.reach else { return None };
    let started = tokio::time::Instant::now();
    let http = ai_harness::llm_http(&turns.clients);
    let server = LlmServer::new(*provider, url, api_key.as_ref().map(|key| key.expose().to_string()), &http);
    let state = match server.probe(ASK_TIMEOUT).await.state {
        ServerState::Up { .. } => ExternalState::Up,
        ServerState::Refused { status, .. } if status.as_u16() == 401 || status.as_u16() == 403 => ExternalState::Refused,
        // What the server said (it may name the address) is not kept.
        ServerState::Refused { .. } | ServerState::Down(_) => ExternalState::Down,
    };
    let mut abilities = HashMap::new();
    if state == ExternalState::Up {
        let until = started + EXTERNAL_DEADLINE;
        let asked = futures::future::join_all(connection.direct_rows().into_iter().map(|row| {
            let client = LlmClient::new(&row.wire, &http);
            async move { (row.name.clone(), tokio::time::timeout_at(until, turns.models.abilities(&client)).await) }
        }))
        .await;
        abilities.extend(asked.into_iter().filter_map(|(name, found)| found.ok().and_then(Result::ok).map(|found| (name, found))));
    }
    Some(External { state, at_ms: now_ms(), abilities, at: Instant::now() })
}
