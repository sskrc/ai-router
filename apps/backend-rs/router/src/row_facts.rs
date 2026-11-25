//! What each LLM row's server says of its model (the window, whether it takes
//! images, how it thinks, whether it calls tools), found by the liveness round
//! and read by `GET /v1/models` and `GET /v1/capabilities`
//! (chat-product-split-2026-11-07.md R5). What was found when the admin tried
//! the model (`model_checks`, kept in `router.db`) comes before it, where the
//! row leaves a field empty ([`Heard::abilities`]).
//!
//! A caller that chooses a row for a piece of work (a chat server handing a
//! task on, the menu of a chat) needs what the row's calls go by: the window a
//! step is counted against, and whether to send images, thinking and tools.
//! The table says only what the admin wrote, and an admin leaves those fields
//! empty where the server says them itself. So the round asks the server of
//! each row it found up, the way a call asks it
//! (`LlmClient::facts_without_pull`: no model is pulled, and none is loaded),
//! and a request reads what was heard with the row by the rule a call reads
//! each field by (`LlmClient::abilities_of`). A request never asks a server
//! itself: the answer is not held up by a slow server, nor taken away by one
//! that is down (the way a row's state is read, `liveness`).
//!
//! What a round heard stands until the next round ends ([`liveness::INTERVAL`]
//! apart), and a server's answers are kept a minute by the catalog the calls
//! share (`ModelCatalog`), so a value is at most about that old. A row the round
//! did not hear (not asked yet, its server down, its model missing, no answer
//! within [`ASK_TIMEOUT`]) is read from the table alone, as before any round:
//! nothing of an earlier round is carried over. A row whose server was up and
//! did not answer is not asked again for [`RETRY_AFTER`], so that a missing
//! model is asked of no more often than one that is there. What a server said
//! is kept with the row as it was asked, so a row the admin has changed since
//! (its server, key, model or window: `LlmRow::same_facts_as`) is read from
//! the table until the next round asks it again.
//!
//! [`liveness::INTERVAL`]: crate::liveness::INTERVAL

use crate::api::AppState;
use crate::completion::NoPull;
use crate::liveness::{Probes, Reach};
use ai_router_core::config::{llm_models, AiEndpoint, LlmModel};
use llm_wire::llm::{Abilities, LlmClient, LlmHttp, LlmRow, ModelCatalog, ModelFacts};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a row's server may take to say what it has: a round waits for the
/// slowest (an Ollama's `/api/show` would wait 20 seconds).
const ASK_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a row whose server was up and did not answer (a model an Ollama
/// lacks, no answer within [`ASK_TIMEOUT`]) is not asked again: as long as the
/// catalog keeps an answer, so a server is asked of a row about once a minute
/// whether it answers or not.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// What the last round heard, by row id: each row as it was asked, and what
/// its server said; and the rows whose server did not answer, and since when.
#[derive(Debug, Default)]
pub struct Register {
    heard: HashMap<String, (LlmRow, ModelFacts)>,
    missed: HashMap<String, (LlmRow, Instant)>,
}

impl Register {
    /// The tests' round: the servers of the rows said what is paired with them.
    #[cfg(test)]
    pub fn with<'a>(heard: impl IntoIterator<Item = (&'a LlmModel, ModelFacts)>) -> Self {
        Self { heard: heard.into_iter().map(|(row, facts)| (row.id.clone(), (row.wire(), facts))).collect(), missed: HashMap::new() }
    }

    /// What the server of `row` said in the last round, if the round asked it
    /// of the row as it stands now.
    fn facts(&self, row: &LlmRow) -> Option<&ModelFacts> {
        self.heard.get(&row.id).filter(|(asked, _)| asked.same_facts_as(row)).map(|(_, facts)| facts)
    }

    /// When the server of `row`, as it stands now, last did not answer, if
    /// that was less than [`RETRY_AFTER`] ago.
    fn missed_lately(&self, row: &LlmRow) -> Option<Instant> {
        self.missed.get(&row.id).filter(|(asked, at)| asked.same_facts_as(row) && at.elapsed() < RETRY_AFTER).map(|(_, at)| *at)
    }

    /// Whether the round heard the server of the row `id`.
    #[cfg(test)]
    pub fn heard(&self, id: &str) -> bool {
        self.heard.contains_key(id)
    }
}

/// Ask the servers of the LLM rows whose server answered the round's probe
/// (`reach`), side by side, but not of a row whose server did not answer
/// lately (`previous`, the last round's): the register of a round.
pub async fn warm(probes: &Probes, rows: &[AiEndpoint], reach: impl Fn(&LlmModel) -> Reach, previous: &Register) -> Register {
    let mut register = Register::default();
    let mut asked: Vec<LlmRow> = Vec::new();
    for row in llm_models(rows).iter().filter(|row| reach(row) == Reach::Up).map(|row| row.wire()) {
        match previous.missed_lately(&row) {
            Some(at) => {
                register.missed.insert(row.id.clone(), (row, at));
            }
            None => asked.push(row),
        }
    }
    let answers = futures::future::join_all(asked.iter().map(|row| async move {
        let client = LlmClient::new(row, &probes.llm);
        tokio::time::timeout(ASK_TIMEOUT, client.facts_without_pull(&probes.catalog)).await.ok()?.ok()
    }))
    .await;
    for (row, facts) in asked.into_iter().zip(answers) {
        let id = row.id.clone();
        match facts {
            Some(facts) => {
                register.heard.insert(id, (row, facts));
            }
            None => {
                register.missed.insert(id, (row, Instant::now()));
            }
        }
    }
    register
}

/// How a request reads the last round: with the clients and the catalog the
/// compatible API calls the rows with, so that a row's answer is read as its
/// calls read it.
pub struct Heard<'a> {
    register: Arc<Register>,
    /// What the models were found to do when tried, which fills what a row leaves empty before what its server
    /// said is read (model-checks-2026-11-25.md).
    checks: Arc<crate::model_checks::Checks>,
    http: &'a LlmHttp,
    catalog: &'a ModelCatalog<NoPull>,
}

impl<'a> Heard<'a> {
    /// The last round, read for a request to `state`.
    pub fn of(state: &'a AppState) -> Self {
        Self { register: state.liveness.row_facts(), checks: state.liveness.checks(), http: &state.serving.http, catalog: &state.serving.catalog }
    }

    /// What `row` offers: its row of the table, what was found when its model
    /// was tried where the row leaves a field empty (`model_checks`), and what
    /// its server said in the last round, read by the rule its calls follow;
    /// the row and the trial alone for a row the round did not hear. No server
    /// is asked. The one place `/v1/models`, `capabilities` and the compatible
    /// API's check of images take a row's from.
    pub fn abilities(&self, row: &LlmModel) -> Abilities {
        let wire = row.wire();
        let facts = self.register.facts(&wire);
        LlmClient::new(&self.checks.fill_beside(wire.clone(), facts), self.http).abilities_of(facts, self.catalog)
    }

    /// `row` as a call of it takes it: what was found when its model was tried fills what the row leaves empty,
    /// beside what its server said in the last round (`Checks::fill_beside`).
    pub fn call_row(&self, row: &LlmModel) -> LlmRow {
        let wire = row.wire();
        let facts = self.register.facts(&wire).copied();
        self.checks.fill_beside(wire, facts.as_ref())
    }

    /// What was found of `row`'s model when the admin tried it.
    pub fn checked(&self, row: &LlmModel) -> Option<&crate::model_checks::Checked> {
        self.checks.of(&row.wire())
    }

    /// What `row` would offer if the admin left its window, images and
    /// thinking to the server: what its server said in the last round, read
    /// by the same rule (an Ollama's window inside the catalog's bounds).
    /// `None`: the round did not hear it. The admin screen shows it beside
    /// the fields the admin left empty, and as the first value of a row it
    /// adds (model-facts-from-backend-2026-11-22.md).
    pub fn from_server(&self, row: &LlmModel) -> Option<Abilities> {
        let wire = row.wire();
        let facts = self.register.facts(&wire)?;
        let unstated = LlmRow { context_length: None, images: None, thinking: None, thinking_levels: Vec::new(), thinking_wire: None, ..wire };
        Some(LlmClient::new(&unstated, self.http).abilities_of(Some(facts), self.catalog))
    }

    /// The depths `row`'s server listed in the last round, each with what it is read as (sskrc/ai-router#20).
    pub fn listed_efforts(&self, row: &LlmModel) -> Option<llm_wire::model_list::ListedEfforts> {
        self.register.facts(&row.wire())?.efforts
    }
}

#[cfg(test)]
impl Heard<'static> {
    /// A request's reading of `register`, with clients and a catalog of the
    /// tests' own (nothing is sent through them).
    pub fn testing(register: Register) -> Self {
        static HTTP: std::sync::LazyLock<LlmHttp> = std::sync::LazyLock::new(|| ai_router_core::http::Clients::new().unwrap().llm());
        static CATALOG: std::sync::LazyLock<ModelCatalog<NoPull>> = std::sync::LazyLock::new(ModelCatalog::default);
        Self { register: Arc::new(register), checks: Default::default(), http: &HTTP, catalog: &CATALOG }
    }
}

#[cfg(test)]
mod tests;
