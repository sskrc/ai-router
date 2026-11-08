//! Where a turn's model is called (chat-product-split-2026-11-07.md section 2, C2):
//! the rows of the first of the token's connections that has the model the turn
//! names.
//!
//! An external API's rows are the file's (`connections`). AI-Router's are what
//! the AI-Router token bound to the chat token may use, as the round last heard
//! AI-Router's public API say it (`GET /v1/capabilities`, `liveness`; C6): its LLM
//! rows and its bundles, with what AI-Router says each offers (the window,
//! pictures, thinking and its depths, tools, whether it answers, whether it
//! reaches a hosted API). A model it does not have is refused as AI-Router's own
//! turn API refused it (`404 model_not_found`), one that is down too (`503
//! model_down`). An AI-Router not heard lately has no rows here (`503
//! router_unavailable`): the turn does not wait for it.
//!
//! The harness calls them in Anthropic's form with the extension headers
//! (`ai_harness::router_call`): who the turn is for, its class, the row it is
//! on, the waits. Which row of a bundle answers, the rows' slots and the GPUs are
//! AI-Router's. AI-Router counts the bound token's calls at once (its
//! `concurrency` for the class it serves a call in) and refuses one past them:
//! the calls of every turn of that AI-Router token take a place here first
//! (`Turns::router_places`), so none is refused in the middle of a turn.

use super::services::RouterSide;
use super::Turns;
use crate::api::ApiError;
use crate::connections::{Connection, Reach as ConnectionReach};
use crate::liveness::{fingerprint, RouterNow};
use crate::tokens::{RouterToken, TokenRecord};
use ai_contract::ai_services::ServiceKind;
use ai_contract::lease::LeaseClass;
use ai_harness::capabilities::RowState;
use ai_harness::{ModelRow, RouterLink, Via, ROUTER_IDLE};
use ai_router_client::{Availability, Capabilities, Reach, RouterClient};
use axum::http::StatusCode;
use llm_wire::llm::{LlmProvider, LlmRow};
use std::sync::Arc;

/// The longest name of a model a request may give: AI-Router's ids and
/// bundle names are far shorter.
const MODEL_MAX_CHARS: usize = 256;

/// Who a turn's model is called for.
pub struct TurnAsk<'a> {
    pub token: &'a TokenRecord,
    /// The app's user, as AI-Router is told (`metadata.user_id`).
    pub end_user: Option<&'a str>,
    /// The class the turn asks for (`X-AI-Priority`).
    pub class: LeaseClass,
}

/// Why nothing is known of AI-Router for a chat token now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unheard {
    /// The machine has no `[router]`.
    NoRouter,
    /// The chat token is bound to no AI-Router token.
    Unbound,
    /// AI-Router refused the bound token, and it is left alone a while (`liveness`).
    Refused,
    /// No round has asked it yet: the round was woken to.
    NotYet,
    /// Nothing was heard of it for `[router] stale_seconds`, or never though it was
    /// asked; it last answered then, if ever.
    Stale { at_ms: Option<i64> },
}

impl Unheard {
    /// The code a turn on AI-Router's rows is refused with.
    pub fn refusal(self) -> ApiError {
        match self {
            Self::NoRouter => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "connection_not_configured"),
            Self::Unbound => ApiError::new(StatusCode::FORBIDDEN, "router_token_missing"),
            // Not a status a caller reads as "try again later" (502, 503): it lasts
            // until the operator binds the chat token to another AI-Router token.
            Self::Refused => ApiError::new(StatusCode::FAILED_DEPENDENCY, "router_token_refused"),
            // The round asks it now (a turn waited for it a moment): soon.
            Self::NotYet => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "router_unavailable").retry_after(1),
            Self::Stale { .. } => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "router_unavailable").retry_after(5),
        }
    }
}

/// What the round last heard AI-Router say the AI-Router token bound to `token`
/// may use, and when (milliseconds since the epoch): read, never asked (`liveness`).
pub fn heard(turns: &Turns, token: &TokenRecord) -> Result<(Arc<Capabilities>, i64), Unheard> {
    let bound = bound_of(turns, token)?;
    from_round(turns.liveness.router(bound))
}

/// [`heard`], and for a binding no round has asked yet, the round's first answer
/// waited for `liveness::FIRST_ANSWER_WAIT` at most: a turn's start.
pub async fn heard_waiting(turns: &Turns, token: &TokenRecord) -> Result<(Arc<Capabilities>, i64), Unheard> {
    let bound = bound_of(turns, token)?;
    from_round(turns.liveness.router_waiting(bound, crate::liveness::FIRST_ANSWER_WAIT).await)
}

fn bound_of<'a>(turns: &Turns, token: &'a TokenRecord) -> Result<&'a RouterToken, Unheard> {
    if turns.router.is_none() {
        return Err(Unheard::NoRouter);
    }
    token.router_token.as_ref().ok_or(Unheard::Unbound)
}

fn from_round(now: RouterNow) -> Result<(Arc<Capabilities>, i64), Unheard> {
    match now {
        RouterNow::Heard { capabilities, at_ms } => Ok((capabilities, at_ms)),
        RouterNow::Refused => Err(Unheard::Refused),
        RouterNow::NotYet => Err(Unheard::NotYet),
        RouterNow::Stale { at_ms } => Err(Unheard::Stale { at_ms }),
    }
}

/// AI-Router for the turn: what the round last heard the AI-Router token bound to
/// the chat token may use, and the places of its calls in the class AI-Router serves
/// the turn in. The turn's AI-Router rows are made of it ([`rows_for`]), and its
/// tools of AI-Router's services ask it (`services::RouterSide`). Nothing is asked
/// of AI-Router here; a binding no round has asked yet is waited for a moment
/// ([`heard_waiting`]). `Err` with the code a turn on AI-Router's rows is refused
/// with ([`Unheard::refusal`]); a turn on another connection goes on without
/// AI-Router's tools.
pub async fn router_for(turns: &Turns, ask: &TurnAsk<'_>) -> Result<Arc<RouterSide>, ApiError> {
    let (capabilities, _) = heard_waiting(turns, ask.token).await.map_err(Unheard::refusal)?;
    side_of(turns, ask, capabilities).ok_or_else(|| Unheard::Unbound.refusal())
}

/// The turn's side of AI-Router, from what AI-Router said the bound token may use.
pub fn side_of(turns: &Turns, ask: &TurnAsk<'_>, capabilities: Arc<Capabilities>) -> Option<Arc<RouterSide>> {
    let (router_url, token) = (turns.router.as_deref()?, ask.token.router_token.as_ref()?);
    let router = RouterClient::of(&turns.clients.ai, router_url, token.expose())?;
    // AI-Router serves a call no more urgently than the token's `max_class`, and
    // counts it among that class's calls.
    let served = ask.class.max(capabilities.token.max_class);
    let places = turns.router_places(&fingerprint(token), served, capabilities.token.concurrency.of(served));
    Some(Arc::new(RouterSide::new(router, capabilities, places, ask.class)))
}

/// The rows of the connection that has `model` (the first of the token's
/// connections, in the order its policy names them, that has it), and the key of
/// the row the turn names (`ModelRow::id`); or why the turn is refused.
///
/// A connection that cannot be asked (AI-Router is away, refused the bound
/// token, or the chat token is bound to none) does not stop the others: its rows
/// are passed over, and its failure is the answer only when no connection has
/// the model (it may be the one that had it).
/// `router` is what [`router_for`] answered, when AI-Router was asked (it is,
/// whenever a connection of the token's is AI-Router's).
pub async fn rows_for(turns: &Turns, ask: &TurnAsk<'_>, model: &str, router: Option<&Result<Arc<RouterSide>, ApiError>>) -> Result<(Vec<ModelRow>, String), ApiError> {
    let policy = &ask.token.policy;
    // A token just made calls no model: the operator names its connections.
    if policy.connections.is_empty() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "connection_not_allowed"));
    }
    // The machine's configuration lacks what the token names: the operator's
    // mistake, said rather than passed over (a turn on another of its connections
    // would hide it), and not a status a caller reads as "try again later", since
    // it lasts until the operator mends it. The CLI refuses such a policy too.
    let mut connections: Vec<&Connection> = Vec::new();
    for name in &policy.connections {
        match turns.connections.get(name) {
            Some(connection) => connections.push(connection),
            None => {
                tracing::warn!(connection = %name, "a token names a connection this machine does not have");
                return Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "connection_not_configured"));
            }
        }
    }
    let name = model.trim();
    if name.is_empty() || name.chars().count() > MODEL_MAX_CHARS || name.chars().any(char::is_control) {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "model_not_found"));
    }
    let mut failed: Option<ApiError> = None;
    for connection in connections {
        let rows = match &connection.reach {
            ConnectionReach::Router => match (router, turns.router.as_deref(), ask.token.router_token.as_ref()) {
                (Some(Ok(side)), Some(router_url), Some(token)) => rows_of_capabilities(side.said(), connection, router_url, token, ask, side.places()),
                (Some(Err(error)), ..) => {
                    failed.get_or_insert(error.clone());
                    continue;
                }
                // Not asked, or asked of no `[router]` or binding: `router_for` answers
                // for both, and is asked whenever a connection is AI-Router's.
                _ => {
                    failed.get_or_insert(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "router_unavailable").retry_after(5));
                    continue;
                }
            },
            ConnectionReach::Direct { .. } => connection.direct_rows(),
        };
        if let Some(row) = rows.iter().find(|row| row.name == name) {
            if !row.up {
                return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
            }
            let id = row.id.clone();
            return Ok((rows, id));
        }
    }
    Err(failed.unwrap_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found")))
}

/// What AI-Router says a row or a bundle offers (`/v1/capabilities`, R5).
#[derive(Debug, Clone)]
pub struct Offers {
    pub context_length: Option<u64>,
    pub images: Option<bool>,
    pub thinking: Option<ai_contract::thinking::ThinkingSupport>,
    pub thinking_levels: Option<Vec<ai_contract::thinking::ThinkingLevel>>,
    pub tools: Option<bool>,
}

/// One of AI-Router's models a turn may name: an LLM row that has a model, or a
/// bundle the token may use, as AI-Router said.
#[derive(Debug, Clone)]
pub struct RouterEntry<'a> {
    /// AI-Router's id of the row, or the bundle's name: what a turn names it by.
    pub id: &'a str,
    /// The label AI-Router's administrator gave it (a bundle's is its name when none).
    pub label: Option<&'a str>,
    /// The row's model, as AI-Router names it (none for a bundle).
    pub model: Option<&'a str>,
    pub bundle: bool,
    pub state: RowState,
    pub external: bool,
    pub offers: Offers,
}

/// AI-Router's LLM rows (those with a model) and bundles (those the token may use)
/// in `capabilities`: the one reading of them, for a turn's rows
/// ([`rows_of_capabilities`]) and for `/v1/capabilities`.
pub fn router_entries(capabilities: &Capabilities) -> Vec<RouterEntry<'_>> {
    let rows = capabilities.rows_of(ServiceKind::Llm).filter(|row| row.model.is_some()).map(|row| RouterEntry {
        id: &row.id,
        label: row.label.as_deref(),
        model: row.model.as_deref(),
        bundle: false,
        state: match row.state {
            Reach::Up => RowState::Up,
            Reach::Down => RowState::Down,
            Reach::Unknown => RowState::Unknown,
        },
        external: row.external,
        offers: Offers { context_length: row.context_length, images: row.images, thinking: row.thinking, thinking_levels: row.thinking_levels.clone(), tools: row.tools },
    });
    let bundles = capabilities.bundles.iter().filter_map(|bundle| {
        let state = match bundle.state {
            Availability::Up => RowState::Up,
            Availability::Down => RowState::Down,
            Availability::Unknown => RowState::Unknown,
            Availability::Unavailable => return None,
        };
        Some(RouterEntry {
            id: &bundle.name,
            label: Some(&bundle.label),
            model: None,
            bundle: true,
            state,
            external: bundle.external,
            offers: Offers { context_length: bundle.context_length, images: bundle.images, thinking: bundle.thinking, thinking_levels: bundle.thinking_levels.clone(), tools: bundle.tools },
        })
    });
    rows.chain(bundles).collect()
}

/// AI-Router's LLM rows and bundles ([`router_entries`]), called at `router_url`
/// with `token`; the turn's calls take a place among `places`. One that is not
/// found down answers (not asked yet is tried: AI-Router decides).
pub fn rows_of_capabilities(capabilities: &Capabilities, connection: &Connection, router_url: &str, token: &RouterToken, ask: &TurnAsk<'_>, places: Arc<tokio::sync::Semaphore>) -> Vec<ModelRow> {
    let entries = router_entries(capabilities);
    let named_rows = entries.iter().filter(|entry| !entry.bundle).map(|entry| entry.id.to_string()).collect();
    let link = Arc::new(RouterLink { end_user: ask.end_user.map(str::to_string), class: ask.class, calls: places, named_rows, idle: ROUTER_IDLE });
    entries
        .into_iter()
        .map(|entry| {
            let offers = entry.offers;
            ModelRow {
                id: ModelRow::key(&connection.name, entry.id),
                name: entry.id.to_string(),
                // The administrator's label, else its name: never the upstream's name of the model.
                label: entry.label.unwrap_or(entry.id).to_string(),
                connection: connection.name.clone(),
                wire: LlmRow {
                    id: ModelRow::key(&connection.name, entry.id),
                    provider: LlmProvider::Anthropic,
                    url: router_url.to_string(),
                    api_key: Some(token.expose().to_string()),
                    // The name AI-Router knows it by.
                    model: entry.id.to_string(),
                    temperature: None,
                    context_length: offers.context_length,
                    images: offers.images,
                    thinking: offers.thinking,
                    thinking_level: None,
                    thinking_levels: offers.thinking_levels.unwrap_or_default(),
                    thinking_wire: None,
                },
                confirm_reads: connection.confirm_reads,
                external: entry.external,
                up: entry.state != RowState::Down,
                tools: offers.tools,
                bundle: entry.bundle,
                via: Via::Router(link.clone()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::Connection;

    fn capabilities() -> Capabilities {
        serde_json::from_value(serde_json::json!({
            "router": {"version": "0.2.0"},
            "token": {"id": "t", "name": "chat", "default_class": "interactive", "max_class": "user_job", "classes": ["user_job", "batch"],
                      "concurrency": {"interactive": 4, "user_job": 2, "batch": 1}, "rate_per_minute": 600, "external_providers": true, "files_bytes": 0, "files_ttl_seconds": 3600},
            "rows": [
                {"id": "gemma", "service": "ollama", "kind": "llm", "state": "up", "external": false, "model": "gemma3", "label": "Gemma", "context_length": 8192, "images": true, "thinking": "toggle", "thinking_levels": ["low"], "tools": true},
                {"id": "cloud", "service": "anthropic", "kind": "llm", "state": "down", "external": true, "model": "claude-x"},
                {"id": "empty", "service": "ollama", "kind": "llm", "state": "up", "external": false},
                {"id": "ocr", "service": "yomitoku", "kind": "ocr", "state": "up", "external": false}
            ],
            "bundles": [
                {"name": "pool", "label": "Pool", "state": "unknown", "rows": 2, "up": 0, "external": true, "context_length": 4096},
                {"name": "gone", "label": "gone", "state": "unavailable", "rows": 0, "up": 0, "external": false}
            ],
            "tools": {"providers": {}}
        }))
        .unwrap()
    }

    /// AI-Router's rows are its LLM rows with a model and its bundles the token
    /// may use, each with what AI-Router says of it, called at AI-Router in
    /// Anthropic's form with the bound token, the rows the token may name kept
    /// for holding a turn to one.
    #[test]
    fn ai_routers_rows_are_what_its_capabilities_say() {
        let connection = Connection { name: "router".to_string(), confirm_reads: true, reach: ConnectionReach::Router };
        let token = RouterToken::parse("air_bound").unwrap();
        let record = TokenRecord { id: "t".to_string(), name: "app".to_string(), policy: Default::default(), router_token: Some(token.clone()), created_at: 0, revoked_at: None, short: None };
        let ask = TurnAsk { token: &record, end_user: Some("alice"), class: LeaseClass::Interactive };
        let rows = rows_of_capabilities(&capabilities(), &connection, "http://127.0.0.1:8700", &token, &ask, Arc::new(tokio::sync::Semaphore::new(2)));
        assert_eq!(rows.iter().map(|row| (row.id.as_str(), row.name.as_str(), row.bundle, row.up, row.external)).collect::<Vec<_>>(), [("router/gemma", "gemma", false, true, false), ("router/cloud", "cloud", false, false, true), ("router/pool", "pool", true, true, true)]);
        let gemma = &rows[0];
        assert_eq!((gemma.label.as_str(), gemma.wire.model.as_str(), gemma.wire.provider, gemma.wire.url.as_str()), ("Gemma", "gemma", LlmProvider::Anthropic, "http://127.0.0.1:8700"));
        assert_eq!((gemma.wire.context_length, gemma.wire.images, gemma.tools, gemma.wire.thinking_levels.len()), (Some(8192), Some(true), Some(true), 1));
        assert_eq!((gemma.wire.api_key.as_deref(), gemma.confirm_reads, gemma.connection.as_str()), (Some("air_bound"), true, "router"));
        assert_eq!(rows[1].label, "cloud", "no label: its name, never the upstream's (claude-x)");
        let link = gemma.router_link().unwrap();
        assert_eq!(link.named_rows.iter().cloned().collect::<std::collections::BTreeSet<_>>(), ["cloud".to_string(), "gemma".to_string()].into(), "the rows, not the bundles");
        assert_eq!((link.end_user.as_deref(), link.class), (Some("alice"), LeaseClass::Interactive));
    }
}
