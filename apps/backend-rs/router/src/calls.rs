//! What a call to one of the AI services has at its start and its end,
//! whichever service it is (ai-router-2026-11-01.md sections 2, 3 and 6):
//! the transcription, the reading aloud, the picture made, the OCR, the faces,
//! the CLIP vectors and the jobs, and the start of the web search's.
//!
//! The same things happen to each: the token's policy lets it use the kind of
//! service; the class is read (`priority` of the body, or `X-AI-Priority`) and
//! brought down to the token's most urgent; a `batch` call is taken only under a
//! window (`X-AI-Window`); the token's running calls of the class are counted
//! (429 over them); a row of the kind is chosen among those the token may use;
//! and the call waits its turn for the row's slot, in the order of the class
//! and the tokens' turns (`engage`), and for the row's model on its GPU group
//! (the arbiter's `use_model`), as the chat's and the embeddings' calls do.
//!
//! The engines of the heavy services serve one request at a time, in the order
//! the requests reach them; the slot is how the router puts that order its own
//! way (and how a second separation waits for the first instead of being
//! refused by the engine with a 409, section 8).

use crate::api::{ApiError, AppState};
use crate::chat_request::invalid;
use crate::completion::{refused, requested_class};
use crate::embeddings::queue_key;
use crate::engine_info::Need;
use crate::disabled::Disabled;
use crate::liveness::Reach;
use crate::limits::Permit;
use crate::policy::ServiceKind;
use crate::tokens::TokenRecord;
use crate::window_api::{refused as window_refused, window_class};
use crate::windows::{Refusal, WindowPermit};
use ai_router_core::ai_service_client::heavy::Refusal as EngineRefusal;
use ai_router_client::extensions::{self, class_name, class_of};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use ai_router_core::ai_services::{family_of, Family};
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::config::AiEndpoint;
use ai_router_core::arbiter::models::{ModelKey, ModelWait};
use ai_router_core::gpu_group::{endpoint_key, row_takes_gpu, use_key_noting, ModelHeld};
use ai_router_core::llm_slots::{LlmSlot, Patience};
use ai_router_core::row_choice::RowUse;
use std::time::Duration;

/// What a call asks for.
pub struct Wanted<'a> {
    pub kind: ServiceKind,
    /// A row's id, or the model name of a row. None: any row the token may use.
    pub model: Option<&'a str>,
    /// The call's class as the body says it (`priority`); `X-AI-Priority` is
    /// read when the body has none.
    pub priority: Option<&'a str>,
    /// Only the rows of this family (a cover is made by YuE2-Turbo alone).
    pub family: Option<Family>,
    /// Only the rows of this kind of engine, by its name in the table (`ace-step`, `music-gen`):
    /// a job's `engine` (ace-step-service-2026-12-12.md).
    pub service: Option<&'a str>,
    /// What the row must be able to do, when no row is named: the rows whose engine
    /// said it can are preferred (`engine_info`), and when none did the choice is as
    /// if nothing were needed, the call's own check then saying no.
    pub need: Option<Need<'a>>,
}

impl<'a> Wanted<'a> {
    pub fn of(kind: ServiceKind) -> Self {
        Self { kind, model: None, priority: None, family: None, service: None, need: None }
    }
}

const NOT_WAITED: u64 = u64::MAX;

/// A call that is admitted: counted against its token, with a row chosen, but
/// not yet waiting for the row ([`Self::engage`]).
pub struct Call {
    pub token: TokenRecord,
    /// Who holds what the call makes (`files::owner_of`).
    pub owner: String,
    pub class: LeaseClass,
    pub row: AiEndpoint,
    pub row_id: String,
    window: Option<WindowPermit>,
    _permit: Permit,
    /// How long the call waited for its row's turn (`engage`), in milliseconds; `u64::MAX` before it has.
    waited_ms: std::sync::atomic::AtomicU64,
}

/// A call's turn at its row: the row's slot, and its model on the group.
/// Given back when dropped.
pub struct Engaged {
    _slot: LlmSlot,
    _held: Option<ModelHeld>,
    _used: Option<RowUse>,
}

impl Engaged {
    /// Whether the call's model was not loaded: its server loads it for this call.
    pub fn model_is_fresh(&self) -> bool {
        self._held.as_ref().is_some_and(ModelHeld::is_fresh)
    }
}

/// The endpoint table and what of it the admin has turned off, read together for a call.
pub(crate) async fn load_rows(state: &AppState) -> Result<(Vec<AiEndpoint>, Disabled), ApiError> {
    state.db.run(|db| Ok((crate::endpoints::load(db)?, crate::disabled::load(db)?))).await.map_err(|error| {
        tracing::error!(%error, "the endpoint table could not be read");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    })
}

/// The row a call names among `rows`, of the kind the token may use. By its id,
/// else by the model name of a row; none named means the first that is not down
/// (those that answered, then those not yet seen). A row the admin has turned
/// off (`disabled`: it, or its group) is not one to choose: another that does
/// the same is taken, and when only rows that are off would do, the call is
/// `503 model_disabled` (disable-switches-2026-11-25.md).
pub fn pick_row<'a>(state: &AppState, token: &TokenRecord, rows: &'a [AiEndpoint], disabled: &Disabled, wanted: &Wanted<'_>) -> Result<&'a AiEndpoint, ApiError> {
    let usable: Vec<&AiEndpoint> = rows
        .iter()
        .filter(|row| ServiceKind::of_service(&row.service) == Some(wanted.kind))
        .filter(|row| wanted.family.is_none_or(|family| family_of(&row.service) == Some(family)))
        .filter(|row| wanted.service.is_none_or(|service| row.service == service))
        .filter(|row| token.policy.allows_row(row))
        .collect();
    // A row named by its id is that row: off, it is refused, not given to another row whose model has the name.
    let named = wanted.model.map(str::trim).filter(|name| !name.is_empty());
    if named.is_some_and(|name| usable.iter().any(|row| row.id.as_deref() == Some(name) && disabled.row_off(row))) {
        return Err(crate::models::disabled_error());
    }
    let on: Vec<&AiEndpoint> = usable.iter().copied().filter(|row| !disabled.row_off(row)).collect();
    if let Some(row) = pick_among(state, on, wanted) {
        return Ok(row);
    }
    match pick_among(state, usable, wanted) {
        Some(_) => Err(crate::models::disabled_error()),
        None => Err(ApiError::new(StatusCode::NOT_FOUND, "model_not_found")),
    }
}

/// [`pick_row`] among `usable`, the rows the call may be given.
fn pick_among<'a>(state: &AppState, usable: Vec<&'a AiEndpoint>, wanted: &Wanted<'_>) -> Option<&'a AiEndpoint> {
    let rank = |row: &&AiEndpoint| {
        let reach = match state.liveness.reach_of(&row.service, &row.url) {
            Reach::Up => 0,
            Reach::Unknown => 1,
            Reach::Down => 2,
        };
        let busy = row_takes_gpu(row) && state.serving.gpu.would_wait(&endpoint_key(row));
        (reach == 2, busy, reach)
    };
    if let Some(name) = wanted.model.map(str::trim).filter(|name| !name.is_empty()) {
        let by_id = usable.iter().copied().find(|row| row.id.as_deref() == Some(name));
        let by_model = || usable.iter().copied().filter(|row| row.model.as_deref() == Some(name)).min_by_key(rank);
        return by_id.or_else(by_model);
    }
    // The rows that can do what is needed; if none says so, all of them.
    let usable = match wanted.need {
        Some(need) => {
            let register = state.liveness.engines();
            // A row that is down says nothing of itself, and is not the one to try for what no row has.
            let able: Vec<&AiEndpoint> = usable.iter().copied().filter(|row| register.takes(row, need) && (register.is_known(row) || state.liveness.reach_of(&row.service, &row.url) != Reach::Down)).collect();
            if able.is_empty() {
                usable
            } else {
                able
            }
        }
        None => usable,
    };
    usable.iter().copied().min_by_key(rank)
}

/// The class a call asks for: its body's `priority`, else `X-AI-Priority`.
fn asked_class(headers: &HeaderMap, priority: Option<&str>) -> Result<Option<LeaseClass>, ApiError> {
    match priority.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => Ok(Some(class_of(text).ok_or_else(|| invalid("invalid_priority"))?)),
        None => requested_class(headers),
    }
}

/// The first checks of a call that no row of the table serves (the upscaler, the
/// web search): the token's policy lets it use the kind, it names no window (a
/// window is for a row of the table), and its class is read and brought down to
/// the token's most urgent.
fn rowless_class(token: &TokenRecord, headers: &HeaderMap, kind: ServiceKind, priority: Option<&str>) -> Result<LeaseClass, ApiError> {
    if !token.policy.allows_service(kind) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    if headers.contains_key(extensions::WINDOW) {
        return Err(invalid("window_not_supported"));
    }
    Ok(token.policy.class_for(asked_class(headers, priority)?))
}

/// Admit a call of `kind` that no row serves and no GPU does (the web search):
/// the checks of [`rowless_class`], then the token's minute and its running calls
/// of the class. The call is counted among them until the permit is dropped.
/// Nothing of the arbiter is waited for, so a `batch` call needs no window.
pub fn admit_rowless(state: &AppState, token: &TokenRecord, headers: &HeaderMap, kind: ServiceKind, priority: Option<&str>) -> Result<(LeaseClass, Permit), ApiError> {
    let class = rowless_class(token, headers, kind, priority)?;
    let permit = state.serving.limits.admit(&token.id, &token.policy, class).map_err(refused)?;
    Ok((class, permit))
}

impl Call {
    /// Admit a call for work the router does with a program of its own (the
    /// upscaler), which no row of the table stands for: the policy, the class and
    /// the token's limits, as for any call, and a row made up for the program
    /// in the group of this machine's GPU (`upscale::row`), so that the call
    /// waits at its slot and for its model like the others.
    ///
    /// Such work is for a person who waits (`interactive` or `user_job`): it is
    /// not taken under a window (`X-AI-Window`) or as `batch`, which only a
    /// window lets in, and a window is for a row of the table.
    pub async fn begin_builtin(state: &AppState, token: &TokenRecord, headers: &HeaderMap, kind: ServiceKind, priority: Option<&str>) -> Result<Call, ApiError> {
        let policy = &token.policy;
        let class = rowless_class(token, headers, kind, priority)?;
        if class == LeaseClass::Batch {
            return Err(invalid("batch_not_supported"));
        }
        let permit = state.serving.limits.admit(&token.id, policy, class).map_err(refused)?;
        let (rows, disabled) = load_rows(state).await?;
        let row = crate::upscale::row(&ai_router_core::arbiter::local_group(&rows));
        // The program runs on this machine's GPU group: off with it.
        if disabled.group_off(&row.group) {
            return Err(crate::models::disabled_error());
        }
        let row_id = row.id.clone().unwrap_or_default();
        Ok(Call { token: token.clone(), owner: crate::files::owner_of(token), class, row, row_id, window: None, _permit: permit, waited_ms: NOT_WAITED.into() })
    }

    /// The row a call of the token would go to, with no place taken among the token's calls (no class,
    /// window or limit): for an answer the router has without asking the row (a voice's picture it
    /// remembers, sskrc/ai-router#23), which a screen asks many of at once.
    pub async fn row_for(state: &AppState, token: &TokenRecord, wanted: Wanted<'_>) -> Result<AiEndpoint, ApiError> {
        if !token.policy.allows_service(wanted.kind) {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
        }
        let (rows, disabled) = load_rows(state).await?;
        Ok(pick_row(state, token, &rows, &disabled, &wanted)?.clone())
    }

    /// Admit a call of the token: its policy, class, window, limits and row.
    pub async fn begin(state: &AppState, token: &TokenRecord, headers: &HeaderMap, wanted: Wanted<'_>) -> Result<Call, ApiError> {
        let policy = &token.policy;
        if !policy.allows_service(wanted.kind) {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
        }
        let requested = asked_class(headers, wanted.priority)?;
        let window = headers.get(extensions::WINDOW).and_then(|value| value.to_str().ok()).map(str::trim).filter(|id| !id.is_empty()).map(str::to_string);
        // Background work (`batch`) is taken under a window only (section 4).
        let class = match &window {
            Some(_) => window_class(requested)?,
            None => policy.class_for(requested),
        };
        if class == LeaseClass::Batch && window.is_none() {
            return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "window_required").retry_after(5));
        }
        let serving = state.serving.clone();
        let permit = serving.limits.admit(&token.id, policy, class).map_err(refused)?;
        let (rows, disabled) = load_rows(state).await?;
        let row = pick_row(state, token, &rows, &disabled, &wanted)?.clone();
        let row_id = row.id.clone().unwrap_or_default();
        let held_window = match &window {
            Some(id) => {
                serving.windows.row_of(&token.id, id).ok_or_else(|| window_refused(Refusal::Unknown))?;
                Some(serving.windows.enter(&token.id, id, &[&row_id]).map_err(window_refused)?)
            }
            None => None,
        };
        if state.liveness.reach_of(&row.service, &row.url) == Reach::Down {
            return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
        }
        Ok(Call { token: token.clone(), owner: crate::files::owner_of(token), class, row, row_id, window: held_window, _permit: permit, waited_ms: NOT_WAITED.into() })
    }

    /// Wait for the row's turn: its slot (one call at a time for an engine
    /// that serves one, `max_parallel` for one that serves more), then its model
    /// on the group, up to `wait` each. A call under a window has its model
    /// held by the window.
    pub async fn engage(&self, state: &AppState, wait: Duration) -> Result<Engaged, ApiError> {
        self.engage_noting(state, wait, |_| {}).await
    }

    /// [`Self::engage`] that says how it waits: `on_wait` hears how many are ahead for the row's slot
    /// and for the GPU group (`ModelWait::Queued`) and when this call unloads what is in its way
    /// (`Loading`), each when it changes (what a job tells as `queued` and `loading`).
    pub async fn engage_noting(&self, state: &AppState, wait: Duration, on_wait: impl FnMut(ModelWait) + Send) -> Result<Engaged, ApiError> {
        let started = std::time::Instant::now();
        let engaged = engage_row_noting(state, &self.row, &self.owner, self.class, self.window.as_ref().is_some_and(WindowPermit::attached), wait, on_wait).await;
        self.waited_ms.store(started.elapsed().as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
        engaged
    }

    /// [`Self::engage_noting`] for a model of the row that is not the row's one key: a TRELLIS.2 job takes
    /// the model of its pipeline (`(group, trellis2, "512")`), whose size the engine says
    /// (trellis2-mesh-2026-11-30.md). `key` is of the row's group and service.
    pub async fn engage_noting_as(&self, state: &AppState, wait: Duration, key: &ModelKey, mut on_wait: impl FnMut(ModelWait) + Send) -> Result<Engaged, ApiError> {
        let started = std::time::Instant::now();
        let windowed = self.window.as_ref().is_some_and(WindowPermit::attached);
        let engaged = engage_row_keyed(state, &self.row, key, &self.owner, self.class, windowed, wait, |waiting| match waiting {
            Waiting::Slot { ahead } => on_wait(ModelWait::Queued { ahead }),
            Waiting::Gpu(wait) => on_wait(wait),
        })
        .await;
        self.waited_ms.store(started.elapsed().as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
        engaged
    }

    /// [`Self::engage_noting`] with the slot's wait and the GPU group's told apart ([`Waiting`]).
    pub async fn engage_staged(&self, state: &AppState, wait: Duration, on_wait: impl FnMut(Waiting) + Send) -> Result<Engaged, ApiError> {
        let started = std::time::Instant::now();
        let engaged = engage_row_staged(state, &self.row, &self.owner, self.class, self.window.as_ref().is_some_and(WindowPermit::attached), wait, on_wait).await;
        self.waited_ms.store(started.elapsed().as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
        engaged
    }

    /// What the answer says of the row that served the call (`activity::Served`), for the admin's screen of the
    /// latest calls; the caller is told nothing of it by this.
    pub fn served(&self) -> crate::activity::Served {
        let waited = self.waited_ms.load(std::sync::atomic::Ordering::Relaxed);
        crate::activity::Served { row_id: self.row_id.clone(), model: self.row.model.clone(), waited_ms: (waited != NOT_WAITED).then_some(waited) }
    }

    /// What the router says of how it served the call, in headers: the row and
    /// the class (a request for a more urgent one is lowered), and the fields
    /// of the request it read and did not use (`ignored`).
    pub fn answer(&self, mut response: Response, ignored: &[&str]) -> Response {
        let headers = response.headers_mut();
        if !ignored.is_empty() {
            if let Ok(value) = HeaderValue::from_str(&ignored.join(",")) {
                headers.insert(extensions::IGNORED, value);
            }
        }
        if let Ok(value) = HeaderValue::from_str(&self.row_id) {
            headers.insert(extensions::ROW, value);
        }
        headers.insert(extensions::CLASS, HeaderValue::from_static(class_name(self.class)));
        response.extensions_mut().insert(self.served());
        response
    }
}

/// A row's turn (the slot, then the model on its GPU group), for `owner` in `class`:
/// what [`Call::engage`] waits for, and what the work the router starts itself
/// (`benchmark`) waits for in the same way, with no token to admit. `windowed`: a
/// window holds the model.
pub async fn engage_row(state: &AppState, row: &AiEndpoint, owner: &str, class: LeaseClass, windowed: bool, wait: Duration) -> Result<Engaged, ApiError> {
    engage_row_noting(state, row, owner, class, windowed, wait, |_| {}).await
}

/// [`engage_row`] that says how it waits ([`Call::engage_noting`]).
pub async fn engage_row_noting(state: &AppState, row: &AiEndpoint, owner: &str, class: LeaseClass, windowed: bool, wait: Duration, mut on_wait: impl FnMut(ModelWait) + Send) -> Result<Engaged, ApiError> {
    engage_row_staged(state, row, owner, class, windowed, wait, |waiting| match waiting {
        Waiting::Slot { ahead } => on_wait(ModelWait::Queued { ahead }),
        Waiting::Gpu(wait) => on_wait(wait),
    })
    .await
}

/// What [`engage_row_staged`] says of its wait: where it is in the row's slot queue (`Slot`), or what
/// the GPU group's turn is doing (`Gpu`: `Queued` ahead of it, `Loading` the room it makes). The
/// two stages are told apart here, where [`engage_row_noting`] folds both into `ModelWait::Queued`
/// (a dialogue tells `slot`, `queue` and `loading`, as the chat's `ai_router_wait` does).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waiting {
    Slot { ahead: usize },
    Gpu(ModelWait),
}

/// [`engage_row_noting`] with the slot's wait and the GPU group's told apart ([`Waiting`]).
pub async fn engage_row_staged(state: &AppState, row: &AiEndpoint, owner: &str, class: LeaseClass, windowed: bool, wait: Duration, on_wait: impl FnMut(Waiting) + Send) -> Result<Engaged, ApiError> {
    engage_row_keyed(state, row, &endpoint_key(row), owner, class, windowed, wait, on_wait).await
}

/// [`engage_row_staged`] with the model on the group named by `key` instead of the row's own.
#[allow(clippy::too_many_arguments)]
async fn engage_row_keyed(state: &AppState, row: &AiEndpoint, key: &ModelKey, owner: &str, class: LeaseClass, windowed: bool, wait: Duration, mut on_wait: impl FnMut(Waiting) + Send) -> Result<Engaged, ApiError> {
    let serving = &state.serving;
    let busy = || ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_busy").retry_after(5);
    let slots = row.max_parallel.unwrap_or(1) as usize;
    // The row's slot: said at once and when the place in the queue changes.
    let patience = Patience { give_up_after: wait, notice_after: Duration::ZERO };
    let slot = serving.engines.acquire_for(&queue_key(row), slots, owner, class, patience, |ahead| on_wait(Waiting::Slot { ahead })).await.map_err(|_| busy())?;
    let used = row_takes_gpu(row).then(|| serving.choice.use_row(row));
    let held = match (windowed, row_takes_gpu(row)) {
        (false, true) => Some(use_key_noting(serving.gpu, key, class, wait, |wait| on_wait(Waiting::Gpu(wait))).await.map_err(|_| busy())?),
        _ => None,
    };
    Ok(Engaged { _slot: slot, _held: held, _used: used })
}

/// What a service said when it failed a call: in the log with the row (never
/// the request), and to the caller as a code.
///
/// An engine's **`400` or `422` that says its `code`** (`HTTP 400 invalid_request: steps must be
/// 2, 3 or 4`, the line `ai_service_client::heavy` writes of the protocol's `{error: {code,
/// message}}`) is the engine refusing a value that was asked, not the engine failing: the
/// caller is told which, as `422 engine_rejected` with the engine's own words in `error.detail` (cut,
/// and its addresses and paths taken out). Its other
/// failures (a `401` of the row's key, a `404`, a `409`, a `5xx`, a body that says no code, a
/// connection that broke) stay `502 upstream_error` with nothing of the engine's words in the answer
/// (backend-contract-followup-2026-11-16.md).
pub fn upstream_failed(row: &AiEndpoint, error: &str) -> ApiError {
    let said: String = error.chars().take(200).collect();
    tracing::warn!(row = row.id.as_deref().unwrap_or_default(), error = %said, "a row failed a call");
    match EngineRefusal::of(error) {
        Some(refusal) => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "engine_rejected").detail(told(&refusal)),
        None => ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error"),
    }
}

/// What an engine's refusal says, for the caller: `<code>: <message>`, with the message on one line, at most
/// [`REFUSAL_MAX_CHARS`] characters, and what looks like an address or a path (the protocol asks the engine to
/// say none; one that does is not repeated) as `<removed>`.
fn told(refusal: &EngineRefusal) -> String {
    let words: Vec<String> = refusal
        .message
        .split_whitespace()
        .map(|word| {
            let bare = word.trim_matches(|ch: char| !ch.is_alphanumeric() && ch != '/' && ch != '\\' && ch != '~');
            let address = bare.contains("://") || bare.starts_with('/') || bare.starts_with("~/") || bare.contains('\\') || bare.split_once(':').is_some_and(|(_, rest)| rest.starts_with('/') || rest.starts_with('\\'));
            if address { "<removed>".to_string() } else { word.to_string() }
        })
        .collect();
    let message: String = words.join(" ").chars().filter(|ch| !ch.is_control()).take(REFUSAL_MAX_CHARS).collect();
    match message.is_empty() {
        true => refusal.code.clone(),
        false => format!("{}: {message}", refusal.code),
    }
}

/// The most characters of an engine's refusal that go to the caller.
const REFUSAL_MAX_CHARS: usize = 300;

#[cfg(test)]
mod refusal_tests {
    use super::*;

    fn row() -> AiEndpoint {
        AiEndpoint::new("image-gen", "http://127.0.0.1:1", "g1")
    }

    fn body(error: ApiError) -> (StatusCode, serde_json::Value) {
        use axum::response::IntoResponse;
        let response = error.into_response();
        let status = response.status();
        let bytes = futures::executor::block_on(axum::body::to_bytes(response.into_body(), 1 << 20)).unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    /// An engine's `400`/`422` that says its code is `422 engine_rejected` with its words; every other failure is the
    /// `502 upstream_error` with no word of the engine's.
    #[test]
    fn an_engines_refusal_is_told_and_its_other_failures_are_not() {
        for line in ["HTTP 400 invalid_request: steps must be 2, 3 or 4", "HTTP 422 unsupported: unknown voice"] {
            let (status, said) = body(upstream_failed(&row(), line));
            assert_eq!((status, said["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("engine_rejected")), "{line}");
            assert_eq!(said["error"]["detail"].as_str(), line.split_once(' ').and_then(|(_, rest)| rest.split_once(' ')).map(|(_, rest)| rest), "{line}");
        }
        for line in ["HTTP 401 unauthorized: no key", "HTTP 404 not_found: x", "HTTP 409 busy: x", "HTTP 500 failed: secret", "HTTP 400: not the protocol's", "HTTP 400", "the AI service did not answer: connection refused"] {
            let (status, said) = body(upstream_failed(&row(), line));
            assert_eq!((status, said["error"]["code"].as_str()), (StatusCode::BAD_GATEWAY, Some("upstream_error")), "{line}");
            assert!(said["error"].get("detail").is_none(), "{line}");
        }
    }

    /// What goes to the caller is one line of at most 300 characters, and what looks like an address or a path is not repeated.
    #[test]
    fn an_engines_words_are_cut_and_lose_their_addresses_and_paths() {
        let said = |message: &str| told(&EngineRefusal { status: 400, code: "invalid_request".to_string(), message: message.to_string() });
        assert_eq!(said("cannot open /srv/models/q.gguf or http://10.0.0.5:8188/x now"), "invalid_request: cannot open <removed> or <removed> now");
        assert_eq!(said("see C:\\models\\q and ~/models, not 2/3 or and/or"), "invalid_request: see <removed> and <removed> not 2/3 or and/or");
        assert_eq!(said("a\u{7}\nb"), "invalid_request: a b");
        assert_eq!(said(""), "invalid_request");
        assert_eq!(said(&"x ".repeat(400)).chars().count(), "invalid_request: ".len() + 300);
    }
}
