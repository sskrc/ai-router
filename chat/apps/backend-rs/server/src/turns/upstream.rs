//! Where a turn's model is called, until C2 (chat-product-split-2026-11-07.md
//! section 2): AI-Router, with the AI-Router token bound to the chat token.
//!
//! What that token may use is asked of AI-Router's public API
//! (`GET /v1/capabilities`, through `ai-router-client`): the model the request
//! names has to be one of its LLM rows or bundles, or the turn is refused as
//! AI-Router's own turn API refused it (`404 model_not_found`,
//! `503 model_down`). The harness then calls one row of its table
//! (`chat_once`), made here: AI-Router's compatible API in the OpenAI form
//! (`<router>/v1/chat/completions`), the model by its name, the bound token as
//! the row's key, and the abilities AI-Router says the model has (the window,
//! pictures, thinking).
//!
//! Which of AI-Router's rows answers and the order of its GPUs are AI-Router's.
//! What the harness keeps of its own around a call (a row's slots and a group's
//! model, `ai-router-core`'s) is made not to hold anything back here: every
//! model is a group of its own, so two models never wait for each other in
//! this process, and a model takes as many calls at once as a row may. The
//! temperature is not sent, so AI-Router's row's own is used.
//!
//! What a read returns waits for the user's click before the model reads it
//! (`confirm_reads`, SR-25), wherever AI-Router is: the row a call lands on is
//! AI-Router's choice, which may be on another node or a hosted API, so using
//! AI-Router is taken for sending the result elsewhere. C2 decides it for each
//! connection.
//!
//! C2 replaces this with the connections: `llm-wire`'s client in Anthropic's
//! form, with the headers of R1 to R3 (the end user, the row a turn stays on,
//! the waits), and the rows a task's child may go to.

use crate::api::ApiError;
use crate::tokens::RouterToken;
use ai_contract::ai_services::ServiceKind;
use ai_router_client::{Availability, Reach, RouterClient};
use ai_router_core::config::AiEndpoint;
use ai_router_core::http::Clients;
use axum::http::StatusCode;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The longest name of a model a request may give: AI-Router's ids and
/// bundle names are far shorter.
const MODEL_MAX_CHARS: usize = 256;

/// The prefix of the groups of the turns' rows: a model is a group of its own.
const GROUP_PREFIX: &str = "ai-router/";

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
fn fingerprint(token: &RouterToken) -> String {
    hex::encode(Sha256::digest(token.expose().as_bytes()))
}

/// What AI-Router says of the model a turn asked for, as the token bound to
/// the chat token sees it.
struct Model {
    state_down: bool,
    context_length: Option<u64>,
    images: Option<bool>,
    thinking: Option<ai_contract::thinking::ThinkingSupport>,
    thinking_levels: Option<Vec<ai_contract::thinking::ThinkingLevel>>,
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

    /// The row a turn of the chat token `chat_token`, bound to `token`, calls
    /// `model` by, at the AI-Router at `router_url`; or why the turn is refused.
    pub async fn row_for(&self, clients: &Clients, router_url: &str, chat_token: &str, token: &RouterToken, model: &str) -> Result<AiEndpoint, ApiError> {
        let name = model.trim();
        if name.is_empty() || name.chars().count() > MODEL_MAX_CHARS || name.chars().any(char::is_control) {
            return Err(ApiError::new(StatusCode::NOT_FOUND, "model_not_found"));
        }
        let print = fingerprint(token);
        if self.refused_lately(chat_token, &print, Instant::now()) {
            return Err(refused_binding());
        }
        let router = RouterClient::of(&clients.ai, router_url, token.expose()).ok_or_else(|| ApiError::new(StatusCode::FORBIDDEN, "router_token_missing"))?;
        let capabilities = router.capabilities().await.map_err(|error| {
            // The code AI-Router gave and the status, never the token or the URL.
            tracing::warn!(status = error.status(), code = error.code(), unreachable = error.is_unreachable(), "AI-Router did not say what the chat token's AI-Router token may use");
            if error.is_invalid_token() {
                self.remember_refused(chat_token, print.clone(), Instant::now());
                refused_binding()
            } else {
                ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "router_unavailable").retry_after(5)
            }
        })?;
        let found = capabilities
            .rows
            .iter()
            .find(|row| row.kind == ServiceKind::Llm && row.id == name)
            .map(|row| Model { state_down: row.state == Reach::Down, context_length: row.context_length, images: row.images, thinking: row.thinking, thinking_levels: row.thinking_levels.clone() })
            .or_else(|| {
                capabilities.bundles.iter().find(|bundle| bundle.name == name && bundle.state != Availability::Unavailable).map(|bundle| Model {
                    state_down: bundle.state == Availability::Down,
                    context_length: bundle.context_length,
                    images: bundle.images,
                    thinking: bundle.thinking,
                    thinking_levels: bundle.thinking_levels.clone(),
                })
            })
            .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
        if found.state_down {
            return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
        }
        Ok(row(router_url, name, token, found))
    }
}

fn row(router_url: &str, name: &str, token: &RouterToken, model: Model) -> AiEndpoint {
    let mut row = AiEndpoint::new("openai", &format!("{}/v1", router_url.trim_end_matches('/')), &format!("{GROUP_PREFIX}{name}"));
    row.id = Some(name.to_string());
    row.model = Some(name.to_string());
    row.label = Some(name.to_string());
    row.api_key = Some(token.expose().to_string());
    // Empty: the field is not sent, and AI-Router's row's own is used.
    row.temperature = Some(String::new());
    row.max_parallel = Some(ai_router_core::config::MAX_PARALLEL_CALLS);
    // AI-Router may hand the call to a row on another node: every read waits
    // for a click, wherever AI-Router itself is (the module's comment).
    row.confirm_reads = Some(true);
    row.context_length = model.context_length;
    row.images = model.images;
    row.thinking = model.thinking;
    row.thinking_levels = model.thinking_levels;
    ai_router_core::config::normalize_ai_endpoints(vec![row]).remove(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The row is AI-Router's compatible API, the model by its own name, the
    /// bound token as the key, AI-Router's abilities of the model, a group of
    /// the model's own that takes as many calls as a row may, and reads that
    /// wait for a click though AI-Router is on this machine.
    #[test]
    fn the_row_is_ai_routers_compatible_api_with_the_bound_token() {
        let token = RouterToken::parse("air_bound").unwrap();
        let made = row("http://127.0.0.1:8700/", "gemma4", &token, Model { state_down: false, context_length: Some(8192), images: Some(true), thinking: None, thinking_levels: None });
        assert_eq!((made.service.as_str(), made.url.as_str(), made.group.as_str()), ("openai", "http://127.0.0.1:8700/v1", "ai-router/gemma4"));
        assert_eq!((made.id.as_deref(), made.model.as_deref(), made.api_key.as_deref()), (Some("gemma4"), Some("gemma4"), Some("air_bound")));
        assert_eq!((made.context_length, made.images, made.max_parallel), (Some(8192), Some(true), Some(ai_router_core::config::MAX_PARALLEL_CALLS)));
        let models = ai_router_core::config::llm_models(&[made], &Default::default());
        assert_eq!(models.len(), 1, "the harness reads it as an LLM row");
        assert_eq!(models[0].temperature, None, "no temperature is sent");
        assert_eq!(models[0].max_parallel, ai_router_core::config::MAX_PARALLEL_CALLS as usize);
        assert!(models[0].confirm_reads, "a read waits for a click, AI-Router on this machine or not");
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
