//! Strata's own commands: the one thing a `strata` row does that an `anthropic`
//! row does not. Strata speaks Anthropic's Messages API (`anthropic_compat`
//! carries every call to it); what it adds is `POST /v1/unload`, which ends its
//! engine process so that the VRAM and RAM are free at once (about 0.3 s), and
//! `GET /health`, whose `loaded` says whether a model is in memory.
//! The next call to Strata loads the model again by itself, so nothing here loads.
//!
//! The commands are at the server root, `/health` beside `/v1`, and carry the
//! row's key (`Authorization: Bearer`, which Strata takes as it takes
//! `x-api-key`), to the row's URL only. `/unload` asks for
//! `Content-Type: application/json` (its CSRF guard; the body is `{}`), and
//! answers `409` while a request is running. It is not sent `?wait=`: a caller
//! that is told "busy" tells it, and does not hang on another client's turn.

use crate::llm::Release;
use crate::openai_compat::{request, Endpoint};
use serde_json::{json, Value};
use std::time::Duration;

/// How many times `/health` is read to see the model go after the unload was
/// accepted, and how long to wait between them: the unload itself takes a
/// fraction of a second, so this is slack, not a wait.
pub const UNLOAD_CHECKS: u32 = 10;
pub const UNLOAD_PAUSE: Duration = Duration::from_millis(500);

/// What `GET /health` says of the model: whether one is in memory (`loaded`, none:
/// the server says nothing of it) and the model's name (`model`; Strata serves one).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Health {
    pub loaded: Option<bool>,
    pub model: Option<String>,
}

/// `GET /health` at the server root, which asks for no key (the row's is sent all
/// the same, to the row's URL only); `Err` for a server that did not answer or
/// answered with an error or a page that is not JSON.
pub async fn health(client: &reqwest::Client, endpoint: &Endpoint, timeout: Duration) -> Result<Health, ()> {
    use crate::http::{read_json_capped, AI_STATUS_MAX_BYTES};
    let root = Endpoint { base_url: endpoint.server_root(), api_key: endpoint.api_key.clone() };
    let response = request(client, reqwest::Method::GET, &root, "health").timeout(timeout).send().await.map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let payload = read_json_capped(response, AI_STATUS_MAX_BYTES).await.map_err(|_| ())?;
    Ok(Health {
        loaded: payload.get("loaded").and_then(Value::as_bool),
        model: payload.get("model").and_then(Value::as_str).map(str::trim).filter(|model| !model.is_empty()).map(str::to_string),
    })
}

async fn loaded(client: &reqwest::Client, root: &Endpoint) -> Result<Option<bool>, ()> {
    health(client, root, Duration::from_secs(10)).await.map(|health| health.loaded)
}

/// Ask Strata to let go of its model and wait until `/health` says it has gone.
/// A server that already holds none is sent nothing. [`Release::Refused`] is
/// every answer that is not a success (`409` while it is busy, `401` for a wrong
/// key, `403` for an `Origin`); [`Release::Unlisted`] is a server that does not
/// answer; a server whose `/health` has no `loaded` is taken at its `200`.
pub async fn unload(client: &reqwest::Client, endpoint: &Endpoint, checks: u32, pause: Duration) -> Release {
    let root = Endpoint { base_url: endpoint.server_root(), api_key: endpoint.api_key.clone() };
    match loaded(client, &root).await {
        Err(()) => return Release::Unlisted,
        Ok(Some(false)) => return Release::Gone,
        Ok(_) => {}
    }
    let sent = request(client, reqwest::Method::POST, &root, "v1/unload").timeout(Duration::from_secs(60)).json(&json!({})).send().await;
    match sent {
        Ok(response) if response.status().is_success() => {}
        Ok(response) => {
            tracing::debug!(base_url = root.base_url.as_str(), status = %response.status(), "Strata's unload was refused");
            return Release::Refused(response.status());
        }
        Err(error) => {
            tracing::debug!(base_url = root.base_url.as_str(), %error, "Strata's unload was not sent");
            return Release::Unlisted;
        }
    }
    for check in 0..checks {
        if check > 0 {
            tokio::time::sleep(pause).await;
        }
        match loaded(client, &root).await {
            Ok(Some(true)) => {}
            Ok(_) => return Release::Gone,
            Err(()) => return Release::Unlisted,
        }
    }
    Release::StillLoaded
}
