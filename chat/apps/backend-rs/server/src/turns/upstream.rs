//! Where a turn's model is called (chat-product-split-2026-11-07.md section 2, C2):
//! the rows of the first of the token's connections that has the model the turn
//! names.
//!
//! An external API's rows are the file's (`connections`). AI-Router's are what
//! the AI-Router token bound to the chat token may use, asked of AI-Router's
//! public API when the turn starts (`GET /v1/capabilities`, through
//! `ai-router-client`): its LLM rows and its bundles, with what AI-Router says
//! each offers (the window, pictures, thinking and its depths, tools, whether it
//! answers, whether it reaches a hosted API). A model it does not have is
//! refused as AI-Router's own turn API refused it (`404 model_not_found`), one
//! that is down too (`503 model_down`).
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
use crate::tokens::{RouterToken, TokenRecord};
use ai_contract::ai_services::ServiceKind;
use ai_contract::lease::LeaseClass;
use ai_harness::{ModelRow, RouterLink, Via, ROUTER_IDLE};
use ai_router_client::{Availability, Capabilities, Reach, RouterClient};
use axum::http::StatusCode;
use llm_wire::llm::{LlmProvider, LlmRow};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The longest name of a model a request may give: AI-Router's ids and
/// bundle names are far shorter.
const MODEL_MAX_CHARS: usize = 256;

/// How long an AI-Router token AI-Router refused is not sent again for its chat
/// token: the turns of that chat token are refused here meanwhile. AI-Router
/// counts the refused tokens of an address (the chat server's, for all its
/// apps) and stops answering it for the rest of a minute past a number of them
/// (RS-13), so one app whose AI-Router token was revoked would otherwise stop
/// the others. Binding the chat token to another AI-Router token
/// (`ai_chat token set-router-token`) ends it at once.
pub const REFUSED_BINDING_REMEMBERED: Duration = Duration::from_secs(60);

/// The AI-Router tokens AI-Router refused lately, by chat token: the
/// fingerprint of the one refused (never the token) and when.
#[derive(Default)]
pub struct Upstream {
    refused: Mutex<HashMap<String, (String, Instant)>>,
}

/// What stands for an AI-Router token in memory: its SHA-256, so a binding that
/// changed is told from the one refused without keeping a second copy of either.
pub fn fingerprint(token: &RouterToken) -> String {
    hex::encode(Sha256::digest(token.expose().as_bytes()))
}

fn refused_binding() -> ApiError {
    // Not a status a caller reads as "try again later" (502, 503): it lasts
    // until the operator binds the chat token to another AI-Router token.
    ApiError::new(StatusCode::FAILED_DEPENDENCY, "router_token_refused")
}

impl Upstream {
    /// Whether the chat token `chat_token`'s binding `print` was refused less
    /// than [`REFUSED_BINDING_REMEMBERED`] before `now`. A refusal of another
    /// binding (the chat token was bound again) is forgotten.
    fn refused_lately(&self, chat_token: &str, print: &str, now: Instant) -> bool {
        let mut refused = self.refused.lock();
        match refused.get(chat_token) {
            Some((was, at)) if was == print && now.duration_since(*at) < REFUSED_BINDING_REMEMBERED => true,
            Some(_) => {
                refused.remove(chat_token);
                false
            }
            None => false,
        }
    }

    fn remember_refused(&self, chat_token: &str, print: String, now: Instant) {
        let mut refused = self.refused.lock();
        // The map holds the operator's tokens, a handful; past a thousand the old ones go.
        if refused.len() >= 1024 {
            refused.retain(|_, (_, at)| now.duration_since(*at) < REFUSED_BINDING_REMEMBERED);
        }
        refused.insert(chat_token.to_string(), (print, now));
    }
}

/// Who a turn's model is called for.
pub struct TurnAsk<'a> {
    pub token: &'a TokenRecord,
    /// The app's user, as AI-Router is told (`metadata.user_id`).
    pub end_user: Option<&'a str>,
    /// The class the turn asks for (`X-AI-Priority`).
    pub class: LeaseClass,
}

/// AI-Router for the turn, asked once when it begins: what the AI-Router token
/// bound to the chat token may use (`GET /v1/capabilities`) and the places of its
/// calls in the class AI-Router serves the turn in. The turn's AI-Router rows are
/// made of it ([`rows_for`]), and its tools of AI-Router's services ask it
/// (`services::RouterSide`). `Err` with the code a turn on AI-Router's rows is
/// refused with: the machine has no `[router]`, the chat token is bound to none,
/// AI-Router refused the binding (remembered, `REFUSED_BINDING_REMEMBERED`), or it
/// did not answer. A turn on another connection goes on without AI-Router's tools.
pub async fn router_for(turns: &Turns, ask: &TurnAsk<'_>) -> Result<Arc<RouterSide>, ApiError> {
    let router_url = turns.router.as_deref().ok_or_else(|| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "connection_not_configured"))?;
    let token = ask.token.router_token.as_ref().ok_or_else(|| ApiError::new(StatusCode::FORBIDDEN, "router_token_missing"))?;
    let print = fingerprint(token);
    if turns.upstream.refused_lately(&ask.token.id, &print, Instant::now()) {
        return Err(refused_binding());
    }
    let router = RouterClient::of(&turns.clients.ai, router_url, token.expose()).ok_or_else(|| ApiError::new(StatusCode::FORBIDDEN, "router_token_missing"))?;
    let capabilities = router.capabilities().await.map_err(|error| {
        // The code AI-Router gave and the status, never the token or the URL.
        tracing::warn!(status = error.status(), code = error.code(), unreachable = error.is_unreachable(), "AI-Router did not say what the chat token's AI-Router token may use");
        if error.is_invalid_token() {
            turns.upstream.remember_refused(&ask.token.id, print.clone(), Instant::now());
            refused_binding()
        } else {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "router_unavailable").retry_after(5)
        }
    })?;
    // AI-Router serves a call no more urgently than the token's `max_class`, and
    // counts it among that class's calls.
    let served = ask.class.max(capabilities.token.max_class);
    let places = turns.router_places(&print, served, capabilities.token.concurrency.of(served));
    Ok(Arc::new(RouterSide::new(router, capabilities, places, ask.class)))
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
                (Some(Ok(side)), Some(router_url), Some(token)) => rows_of_capabilities(side.capabilities(), connection, router_url, token, ask, side.places()),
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
struct Offers {
    context_length: Option<u64>,
    images: Option<bool>,
    thinking: Option<ai_contract::thinking::ThinkingSupport>,
    thinking_levels: Option<Vec<ai_contract::thinking::ThinkingLevel>>,
    tools: Option<bool>,
}

/// AI-Router's LLM rows (those with a model) and bundles, as `capabilities` says
/// the bound token may use them, called at `router_url` with `token`; the turn's
/// calls take a place among `places`.
fn rows_of_capabilities(capabilities: &Capabilities, connection: &Connection, router_url: &str, token: &RouterToken, ask: &TurnAsk<'_>, places: Arc<tokio::sync::Semaphore>) -> Vec<ModelRow> {
    let rows: Vec<_> = capabilities.rows_of(ServiceKind::Llm).filter(|row| row.model.is_some()).collect();
    let link = Arc::new(RouterLink { end_user: ask.end_user.map(str::to_string), class: ask.class, calls: places, named_rows: rows.iter().map(|row| row.id.clone()).collect(), idle: ROUTER_IDLE });
    let made = |id: &str, label: &str, bundle: bool, up: bool, external: bool, offers: Offers| ModelRow {
        id: ModelRow::key(&connection.name, id),
        name: id.to_string(),
        label: label.to_string(),
        connection: connection.name.clone(),
        wire: LlmRow {
            id: ModelRow::key(&connection.name, id),
            provider: LlmProvider::Anthropic,
            url: router_url.to_string(),
            api_key: Some(token.expose().to_string()),
            // The name AI-Router knows it by.
            model: id.to_string(),
            temperature: None,
            context_length: offers.context_length,
            images: offers.images,
            thinking: offers.thinking,
            thinking_level: None,
            thinking_levels: offers.thinking_levels.unwrap_or_default(),
            thinking_wire: None,
        },
        confirm_reads: connection.confirm_reads,
        external,
        up,
        tools: offers.tools,
        bundle,
        via: Via::Router(link.clone()),
    };
    let mut out: Vec<ModelRow> = rows
        .iter()
        .map(|row| {
            let label = row.label.clone().or_else(|| row.model.clone()).unwrap_or_else(|| row.id.clone());
            let offers = Offers { context_length: row.context_length, images: row.images, thinking: row.thinking, thinking_levels: row.thinking_levels.clone(), tools: row.tools };
            made(&row.id, &label, false, row.state != Reach::Down, row.external, offers)
        })
        .collect();
    out.extend(
        capabilities
            .bundles
            .iter()
            .filter(|bundle| bundle.state != Availability::Unavailable)
            .map(|bundle| {
                let offers = Offers { context_length: bundle.context_length, images: bundle.images, thinking: bundle.thinking, thinking_levels: bundle.thinking_levels.clone(), tools: bundle.tools };
                made(&bundle.name, &bundle.label, true, bundle.state.answers(), bundle.external, offers)
            }),
    );
    out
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
        let link = gemma.router_link().unwrap();
        assert_eq!(link.named_rows.iter().cloned().collect::<std::collections::BTreeSet<_>>(), ["cloud".to_string(), "gemma".to_string()].into(), "the rows, not the bundles");
        assert_eq!((link.end_user.as_deref(), link.class), (Some("alice"), LeaseClass::Interactive));
    }

    /// A refused binding is remembered for its chat token alone, for
    /// `REFUSED_BINDING_REMEMBERED`, and forgotten when the chat token is bound
    /// to another AI-Router token.
    #[test]
    fn a_refused_binding_is_remembered_for_a_while() {
        let upstream = Upstream::default();
        let (old, new) = (fingerprint(&RouterToken::parse("air_old").unwrap()), fingerprint(&RouterToken::parse("air_new").unwrap()));
        let start = Instant::now();
        assert!(!upstream.refused_lately("chat-a", &old, start));
        upstream.remember_refused("chat-a", old.clone(), start);
        assert!(upstream.refused_lately("chat-a", &old, start + Duration::from_secs(59)));
        assert!(!upstream.refused_lately("chat-b", &old, start), "another chat token is not held back");
        assert!(!upstream.refused_lately("chat-a", &old, start + REFUSED_BINDING_REMEMBERED), "tried again after the while");

        upstream.remember_refused("chat-a", old.clone(), start);
        assert!(!upstream.refused_lately("chat-a", &new, start + Duration::from_secs(1)), "bound again: the new binding is tried");
        assert!(!upstream.refused_lately("chat-a", &old, start + Duration::from_secs(2)), "and the old refusal is forgotten");
        assert!(!format!("{:?}", upstream.refused.lock()).contains("air_"), "only fingerprints are kept");
    }
}
