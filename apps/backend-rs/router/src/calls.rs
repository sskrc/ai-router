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
use crate::liveness::Reach;
use crate::limits::Permit;
use crate::policy::ServiceKind;
use crate::tokens::TokenRecord;
use crate::window_api::{refused as window_refused, window_class};
use crate::windows::{Refusal, WindowPermit};
use ai_router_client::extensions::{self, class_name, class_of};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use ai_router_core::ai_services::{family_of, Family};
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::config::AiEndpoint;
use ai_router_core::gpu_group::{endpoint_key, row_takes_gpu, use_key_in, ModelHeld};
use ai_router_core::llm_slots::{LlmSlot, Patience};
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
    /// What the row must be able to do, when no row is named: the rows whose engine
    /// said it can are preferred (`engine_info`), and when none did the choice is as
    /// if nothing were needed, the call's own check then saying no.
    pub need: Option<Need<'a>>,
}

impl<'a> Wanted<'a> {
    pub fn of(kind: ServiceKind) -> Self {
        Self { kind, model: None, priority: None, family: None, need: None }
    }
}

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
}

/// A call's turn at its row: the row's slot, and its model on the group.
/// Given back when dropped.
pub struct Engaged {
    _slot: LlmSlot,
    _held: Option<ModelHeld>,
}

/// The row a call names among `rows`, of the kind the token may use. By its id,
/// else by the model name of a row; none named means the first that is not down
/// (those that answered, then those not yet seen).
pub fn pick_row<'a>(state: &AppState, token: &TokenRecord, rows: &'a [AiEndpoint], wanted: &Wanted<'_>) -> Result<&'a AiEndpoint, ApiError> {
    let usable: Vec<&AiEndpoint> = rows
        .iter()
        .filter(|row| ServiceKind::of_service(&row.service) == Some(wanted.kind))
        .filter(|row| wanted.family.is_none_or(|family| family_of(&row.service) == Some(family)))
        .filter(|row| token.policy.allows_row(row))
        .collect();
    let not_found = || ApiError::new(StatusCode::NOT_FOUND, "model_not_found");
    if let Some(name) = wanted.model.map(str::trim).filter(|name| !name.is_empty()) {
        let by_id = usable.iter().copied().find(|row| row.id.as_deref() == Some(name));
        let by_model = || {
            let named: Vec<&AiEndpoint> = usable.iter().copied().filter(|row| row.model.as_deref() == Some(name)).collect();
            named.iter().copied().find(|row| state.liveness.reach_of(&row.service, &row.url) != Reach::Down).or(named.first().copied())
        };
        return by_id.or_else(by_model).ok_or_else(not_found);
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
    let rank = |row: &&AiEndpoint| match state.liveness.reach_of(&row.service, &row.url) {
        Reach::Up => 0,
        Reach::Unknown => 1,
        Reach::Down => 2,
    };
    usable.iter().copied().min_by_key(rank).ok_or_else(not_found)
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
        let rows = state.db.run(crate::endpoints::load).await.map_err(|error| {
            tracing::error!(%error, "the endpoint table could not be read");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        })?;
        let row = crate::upscale::row(&ai_router_core::arbiter::local_group(&rows));
        let row_id = row.id.clone().unwrap_or_default();
        Ok(Call { token: token.clone(), owner: crate::files::owner_of(token), class, row, row_id, window: None, _permit: permit })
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
        let rows = state.db.run(crate::endpoints::load).await.map_err(|error| {
            tracing::error!(%error, "the endpoint table could not be read");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        })?;
        let row = pick_row(state, token, &rows, &wanted)?.clone();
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
        Ok(Call { token: token.clone(), owner: crate::files::owner_of(token), class, row, row_id, window: held_window, _permit: permit })
    }

    /// Wait for the row's turn: its slot (one call at a time for an engine
    /// that serves one, `max_parallel` for one that serves more), then its model
    /// on the group, up to `wait` each. A call under a window has its model
    /// held by the window.
    pub async fn engage(&self, state: &AppState, wait: Duration) -> Result<Engaged, ApiError> {
        let serving = &state.serving;
        let busy = || ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_busy").retry_after(5);
        let slots = self.row.max_parallel.unwrap_or(1) as usize;
        let slot = serving.engines.acquire_for(&queue_key(&self.row), slots, &self.owner, self.class, Patience::up_to(wait), |_| {}).await.map_err(|_| busy())?;
        let held = match (&self.window, row_takes_gpu(&self.row)) {
            (None, true) => Some(use_key_in(serving.gpu, &endpoint_key(&self.row), self.class, wait).await.map_err(|_| busy())?),
            _ => None,
        };
        Ok(Engaged { _slot: slot, _held: held })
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
        response
    }
}

/// What a service said when it failed a call: in the log with the row (never
/// the request), and to the caller as a code.
pub fn upstream_failed(row: &AiEndpoint, error: &str) -> ApiError {
    let said: String = error.chars().take(200).collect();
    tracing::warn!(row = row.id.as_deref().unwrap_or_default(), error = %said, "a row failed a call");
    ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error")
}
