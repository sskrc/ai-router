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
//! answers `409` while a request is running or the engine is starting. The
//! admin's unload ([`unload`]) is not sent `?wait=`: it is told "busy", and
//! does not hang on another client's turn. The arbiter's, which makes room on
//! the GPU for another model ([`unload_for_room`]), is sent `?wait=<s>`: Strata
//! lets go as soon as the turn in hand ends, which a stopped `batch` call's does
//! at once (model-switch-unload-refused-2026-12-02.md). It is sent whatever
//! `/health` says: Strata says `loaded: false` while its engine starts, and the
//! engine takes the VRAM all the same.
//!
//! A row's URL may be a llama-swap in front of several Strata servers, which it
//! starts and stops by the request's `model` (strata-llama-swap-2026-11-28.md,
//! #21). llama-swap's `/health` is a plain `OK`, and it has no `/v1/unload`;
//! what it has is `GET /running` (the models whose process is up, by the name in
//! its config, with a `state`) and `POST /api/models/unload/<model>`, which stops
//! that model's process alone. A `/health` that is not JSON is taken for such a
//! server, and `/running` is asked. Its `GET /unload`, which stops every model,
//! is never sent.

use crate::llm::Release;
use crate::openai_compat::{request, Endpoint};
use serde_json::{json, Value};
use std::time::Duration;

/// How many times the server is asked again whether the model has gone after
/// the unload was accepted, and how long to wait between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checks {
    pub count: u32,
    pub pause: Duration,
}

impl Checks {
    /// Strata's `/health`: the unload itself takes a fraction of a second, so
    /// this is slack, not a wait.
    pub const STRATA: Self = Self { count: 10, pause: Duration::from_millis(500) };
    /// llama-swap's `/running`: it stops the model's process, which may take its
    /// time to end, so it is given the router's budget
    /// (`openai_compat::ROUTER_UNLOAD_CHECKS`).
    pub const SWAP: Self = Self { count: 30, pause: Duration::from_millis(1000) };
}

/// What `GET /health` says of the model: whether one is in memory (`loaded`, none:
/// the server says nothing of it) and the model's name (`model`; Strata serves one).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Health {
    pub loaded: Option<bool>,
    pub model: Option<String>,
}

/// What the server at a `strata` row's URL says it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holds {
    /// Strata itself: its `/health`.
    Strata(Health),
    /// A llama-swap: the models of its `/running` whose process is up (`starting`,
    /// `ready` or `stopping`), by the names of its config.
    Swap(Vec<String>),
}

/// `GET /health` at the server root, which asks for no key (the row's is sent all
/// the same, to the row's URL only), and, when what answers is not JSON,
/// llama-swap's `GET /running`. `Err` for a server that did not answer, or
/// answered neither as Strata nor as llama-swap.
pub async fn holds(client: &reqwest::Client, endpoint: &Endpoint, timeout: Duration) -> Result<Holds, ()> {
    use crate::http::{read_json_capped, AI_STATUS_MAX_BYTES};
    let root = Endpoint { base_url: endpoint.server_root(), api_key: endpoint.api_key.clone() };
    let response = request(client, reqwest::Method::GET, &root, "health").timeout(timeout).send().await.map_err(|_| ())?;
    if response.status().is_success() {
        if let Ok(payload) = read_json_capped(response, AI_STATUS_MAX_BYTES).await {
            return Ok(Holds::Strata(Health {
                loaded: payload.get("loaded").and_then(Value::as_bool),
                model: payload.get("model").and_then(Value::as_str).map(str::trim).filter(|model| !model.is_empty()).map(str::to_string),
            }));
        }
    }
    swap_running(client, &root, timeout).await.map(Holds::Swap)
}

/// llama-swap's `GET /running`: the models whose process is not stopped.
async fn swap_running(client: &reqwest::Client, root: &Endpoint, timeout: Duration) -> Result<Vec<String>, ()> {
    use crate::http::{read_json_capped, AI_STATUS_MAX_BYTES};
    let response = request(client, reqwest::Method::GET, root, "running").timeout(timeout).send().await.map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let payload = read_json_capped(response, AI_STATUS_MAX_BYTES).await.map_err(|_| ())?;
    running_models(&payload).ok_or(())
}

/// The models a `/running` payload holds: each entry's `model`, unless its
/// `state` is `stopped` or `shutdown` (an entry without a `state` is held).
/// `None` for a payload that is not llama-swap's.
pub fn running_models(payload: &Value) -> Option<Vec<String>> {
    let entries = payload.get("running")?.as_array()?;
    Some(
        entries
            .iter()
            .filter(|entry| !matches!(entry.get("state").and_then(Value::as_str), Some("stopped" | "shutdown")))
            .filter_map(|entry| entry.get("model").and_then(Value::as_str))
            .map(str::to_string)
            .collect(),
    )
}

/// `GET /health` alone, read as Strata's: `Err` for a server that is not Strata
/// (llama-swap's `OK` included).
pub async fn health(client: &reqwest::Client, endpoint: &Endpoint, timeout: Duration) -> Result<Health, ()> {
    match holds(client, endpoint, timeout).await? {
        Holds::Strata(health) => Ok(health),
        Holds::Swap(_) => Err(()),
    }
}

/// `model` as one part of a path: what is not a URL's own character is
/// escaped, a `/` is kept (llama-swap's route takes `{model...}`).
fn path_part(model: &str) -> String {
    let mut part = String::with_capacity(model.len());
    for byte in model.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':') {
            part.push(byte as char);
        } else {
            part.push_str(&format!("%{byte:02X}"));
        }
    }
    part
}

/// Ask the server to let go of `model` and wait until it says it has gone.
/// Strata: `POST /v1/unload`, then `/health`'s `loaded`. llama-swap:
/// `POST /api/models/unload/<model>`, then `/running`; a `model` it does not run
/// (or names otherwise, as an alias) is sent nothing. A server that already holds
/// none is sent nothing. [`Release::Refused`] is every answer that is not a
/// success (`409` while Strata is busy, `401` for a wrong key, `403` for an
/// `Origin`, `404` for a model llama-swap does not know); [`Release::Unlisted`]
/// is a server that does not answer; a Strata whose `/health` has no `loaded`
/// is taken at its `200`.
/// `strata` and `swap` are the checks made after the unload of each.
pub async fn unload(client: &reqwest::Client, endpoint: &Endpoint, model: &str, strata: Checks, swap: Checks) -> Release {
    let root = Endpoint { base_url: endpoint.server_root(), api_key: endpoint.api_key.clone() };
    match holds(client, &root, Duration::from_secs(10)).await {
        Err(()) => Release::Unlisted,
        Ok(Holds::Strata(health)) => match health.loaded {
            Some(false) => Release::Gone,
            _ => unload_strata(client, &root, None, strata).await,
        },
        Ok(Holds::Swap(running)) if !running.iter().any(|name| name == model) => Release::Gone,
        Ok(Holds::Swap(_)) => unload_swap(client, &root, model, swap).await,
    }
}

/// [`unload`] for the arbiter, which needs the GPU for another model: a Strata
/// is sent `POST /v1/unload?wait=<wait>` whatever its `/health` says (it says
/// `loaded: false` while its engine starts and takes the VRAM), and lets go when
/// the turn in hand ends. An answer that does not come within the wait (and some
/// slack) is [`Release::StillLoaded`]: the request was taken, and the model is
/// held for all that is known. A llama-swap is asked as [`unload`] asks it.
pub async fn unload_for_room(client: &reqwest::Client, endpoint: &Endpoint, model: &str, wait: Duration, strata: Checks, swap: Checks) -> Release {
    let root = Endpoint { base_url: endpoint.server_root(), api_key: endpoint.api_key.clone() };
    match holds(client, &root, Duration::from_secs(10)).await {
        Err(()) => Release::Unlisted,
        Ok(Holds::Strata(_)) => unload_strata(client, &root, Some(wait), strata).await,
        Ok(Holds::Swap(running)) if !running.iter().any(|name| name == model) => Release::Gone,
        Ok(Holds::Swap(_)) => unload_swap(client, &root, model, swap).await,
    }
}

/// How much longer than the asked wait an unload is given to answer.
const WAIT_SLACK: Duration = Duration::from_secs(15);

async fn unload_strata(client: &reqwest::Client, root: &Endpoint, wait: Option<Duration>, checks: Checks) -> Release {
    let (path, timeout) = match wait {
        Some(wait) => (format!("v1/unload?wait={}", wait.as_secs().max(1)), wait + WAIT_SLACK),
        None => ("v1/unload".to_string(), Duration::from_secs(60)),
    };
    let sent = request(client, reqwest::Method::POST, root, &path).timeout(timeout).json(&json!({})).send().await;
    match sent {
        Ok(response) if response.status().is_success() => {}
        Ok(response) => {
            tracing::debug!(base_url = root.base_url.as_str(), status = %response.status(), "Strata's unload was refused");
            return Release::Refused(response.status());
        }
        // Taken, and not answered within the wait: the turn in hand still runs.
        Err(error) if wait.is_some() && error.is_timeout() => {
            tracing::debug!(base_url = root.base_url.as_str(), %error, "Strata did not let go within the wait");
            return Release::StillLoaded;
        }
        Err(error) => {
            tracing::debug!(base_url = root.base_url.as_str(), %error, "Strata's unload was not sent");
            return Release::Unlisted;
        }
    }
    for check in 0..checks.count {
        if check > 0 {
            tokio::time::sleep(checks.pause).await;
        }
        match health(client, root, Duration::from_secs(10)).await.map(|health| health.loaded) {
            Ok(Some(true)) => {}
            Ok(_) => return Release::Gone,
            Err(()) => return Release::Unlisted,
        }
    }
    Release::StillLoaded
}

async fn unload_swap(client: &reqwest::Client, root: &Endpoint, model: &str, checks: Checks) -> Release {
    let path = format!("api/models/unload/{}", path_part(model));
    let sent = request(client, reqwest::Method::POST, root, &path).timeout(Duration::from_secs(90)).send().await;
    match sent {
        Ok(response) if response.status().is_success() => {}
        Ok(response) => {
            tracing::debug!(base_url = root.base_url.as_str(), model, status = %response.status(), "llama-swap's unload was refused");
            return Release::Refused(response.status());
        }
        Err(error) => {
            tracing::debug!(base_url = root.base_url.as_str(), model, %error, "llama-swap's unload was not sent");
            return Release::Unlisted;
        }
    }
    for check in 0..checks.count {
        if check > 0 {
            tokio::time::sleep(checks.pause).await;
        }
        match swap_running(client, root, Duration::from_secs(10)).await {
            Ok(running) if running.iter().any(|name| name == model) => {}
            Ok(_) => return Release::Gone,
            Err(()) => return Release::Unlisted,
        }
    }
    Release::StillLoaded
}
