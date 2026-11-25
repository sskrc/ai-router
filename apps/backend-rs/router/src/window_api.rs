//! The HTTP side of the windows (ai-router-2026-11-01.md section 4):
//!
//! - `POST /v1/windows` asks for a window for a model and waits for it, at most
//!   20 seconds. 200 with the window, or 204 when none was given in time (ask
//!   again).
//! - `POST /v1/windows/{id}/renew` renews it and says `ok` or `yield`. A 404
//!   means there is no such window (it lapsed): stop, as for a `yield`.
//! - `DELETE /v1/windows/{id}` gives it back.
//!
//! and `GET /admin/arbiter`, what the arbiter holds, for the admin's dashboard.

use crate::api::{ApiError, AppState, Principal};
use crate::chat_request::invalid;
use crate::completion::load_tables;
use crate::liveness::Reach;
use crate::models::{self, Target};
use crate::windows::{Ask, Granted, Refusal, Renewed, Why, Work, MAX_WAIT};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::config::{AiEndpoint, LlmModel};
use ai_router_core::gpu_group::{endpoint_key, llm_key, row_takes_gpu, takes_gpu};
use ai_router_core::llm_bundles::choose_member;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenRequest {
    work: WorkSpec,
    /// Only `batch`: the other classes do not wait for a window.
    #[serde(default)]
    class: Option<String>,
    #[serde(default)]
    pending: u64,
    #[serde(default)]
    oldest_age_seconds: u64,
    #[serde(default)]
    wait_seconds: Option<u64>,
}

/// What the window is for: a model the caller names the way a chat request does
/// (a row's id, or a bundle's name), or a row of any service by its id.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkSpec {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    row: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RenewRequest {
    #[serde(default)]
    pending: Option<u64>,
    #[serde(default)]
    oldest_age_seconds: Option<u64>,
}

/// What the window is for, and how many requests the caller may have running
/// under it: what the token may run in the batch class, and what the row takes
/// at once.
struct Resolved {
    work: Work,
    max_parallel: usize,
}

fn resolve_model(state: &AppState, token: &str, target: Target) -> Result<Resolved, ApiError> {
    let serving = &state.serving;
    let (row, _used): (LlmModel, _) = match target {
        Target::Row(row) => {
            let used = serving.choice.use_row(&row);
            (row, used)
        }
        Target::Bundle { bundle, members } => {
            let members: Vec<&LlmModel> = members.iter().collect();
            // A window is the token's, not one of its end users'.
            let previous = serving.previous_row(token, None, &bundle.id);
            let (row, used) = choose_member(&serving.choice, &serving.slots, serving.gpu, &state.liveness, &members, previous.as_deref())
                .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
            (row.clone(), used)
        }
    };
    if state.liveness.reach_of(row.provider.as_str(), &row.url) == Reach::Down {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
    }
    Ok(Resolved { work: Work { key: llm_key(&row), row: row.id.clone(), takes_gpu: takes_gpu(&row.url) }, max_parallel: row.max_parallel })
}

fn resolve_row(state: &AppState, policy: &crate::policy::Policy, rows: &[AiEndpoint], bundles: &[ai_router_core::llm_bundles::ModelBundle], disabled: &crate::disabled::Disabled, id: &str) -> Result<Resolved, ApiError> {
    // A row a bundle holds is the bundle's: it is no name of a window either.
    let held = models::held_by_a_bundle(bundles);
    let row = rows
        .iter()
        .find(|row| row.id.as_deref() == Some(id))
        .filter(|row| policy.allows_row(row) && !held.contains(id))
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
    if disabled.row_off(row) {
        return Err(models::disabled_error());
    }
    if state.liveness.reach_of(&row.service, &row.url) == Reach::Down {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
    }
    Ok(Resolved { work: Work { key: endpoint_key(row), row: id.to_string(), takes_gpu: row_takes_gpu(row) }, max_parallel: usize::MAX })
}

/// A number the body gave as it is, or what the body left out.
fn parse<T: for<'de> Deserialize<'de>>(body: &Bytes) -> Result<T, ApiError> {
    serde_json::from_slice(body).map_err(|_| invalid("invalid_json"))
}

pub async fn open(State(state): State<AppState>, Extension(principal): Extension<Principal>, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    let policy = &token.policy;
    let request: OpenRequest = parse(&body)?;
    if request.class.as_deref().is_some_and(|class| !class.trim().eq_ignore_ascii_case("batch")) {
        return Err(invalid("window_is_batch"));
    }
    state.serving.limits.check_rate(&token.id, policy.rate_per_minute).map_err(|refused| {
        ApiError::new(StatusCode::TOO_MANY_REQUESTS, refused.code).retry_after(refused.retry_after_seconds)
    })?;
    if policy.concurrency.batch == 0 {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "class_not_allowed"));
    }
    let (rows, bundles, disabled) = load_tables(&state).await?;
    let (resolved, shown) = match (request.work.model.as_deref(), request.work.row.as_deref()) {
        (Some(name), None) => {
            let target = models::resolve(policy, &rows, &bundles, &disabled, name)?;
            let shown = target.name().to_string();
            (resolve_model(&state, &token.id, target)?, shown)
        }
        (None, Some(id)) => (resolve_row(&state, policy, &rows, &bundles, &disabled, id)?, id.to_string()),
        _ => return Err(invalid("invalid_work")),
    };
    let max_in_flight = resolved.max_parallel.min(policy.concurrency.batch as usize).max(1);
    let ask = Ask { pending: request.pending, oldest_age_seconds: request.oldest_age_seconds };
    let wait = Duration::from_secs(request.wait_seconds.unwrap_or(MAX_WAIT.as_secs())).min(MAX_WAIT);
    match state.serving.windows.open(&token.id, &resolved.work, ask, max_in_flight, wait).await {
        Some(granted) => Ok(Json(window_json(&granted, &shown)).into_response()),
        None => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}

/// `shown`: what the window is for as the caller named it. A bundle's window
/// says the bundle, not the row it was given.
fn window_json(granted: &Granted, shown: &str) -> Value {
    json!({
        "window_id": granted.id,
        "row": shown,
        "class": "batch",
        "max_in_flight": granted.max_in_flight,
        "lease_seconds": granted.lease_seconds,
    })
}

fn renewed_json(renewed: &Renewed) -> Value {
    let reason = renewed.yield_for.map(|why| match why {
        Why::Urgent => "urgent",
        Why::Drained => "drained",
        Why::OtherModel => "other_model",
    });
    json!({
        "state": if renewed.yield_for.is_some() { "yield" } else { "ok" },
        "reason": reason,
        "max_in_flight": renewed.max_in_flight,
        "expires_in_seconds": renewed.expires_in_seconds,
    })
}

pub async fn renew(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: RenewRequest = if body.iter().all(u8::is_ascii_whitespace) { RenewRequest::default() } else { parse(&body)? };
    let ask = request.pending.map(|pending| Ask { pending, oldest_age_seconds: request.oldest_age_seconds.unwrap_or(0) });
    state
        .serving
        .windows
        .renew(&principal.0.id, &id, ask)
        .map(|renewed| Json(renewed_json(&renewed)))
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "window_not_found"))
}

pub async fn close(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> StatusCode {
    state.serving.windows.close(&principal.0.id, &id);
    StatusCode::NO_CONTENT
}

/// What a batch request refused for its window is told.
pub fn refused(refusal: Refusal) -> ApiError {
    match refusal {
        Refusal::Unknown => ApiError::new(StatusCode::TOO_MANY_REQUESTS, "window_required").retry_after(5),
        Refusal::Closing => ApiError::new(StatusCode::TOO_MANY_REQUESTS, "window_closing").retry_after(5),
        Refusal::Full => ApiError::new(StatusCode::TOO_MANY_REQUESTS, "window_full").retry_after(1),
        Refusal::WrongRow => invalid("window_model_mismatch"),
    }
}

/// `GET /admin/arbiter`: the groups with their models, uses and what they wait
/// for, the windows and the demands. Admin tokens only.
pub async fn arbiter(State(state): State<AppState>, Extension(principal): Extension<Principal>) -> Result<Json<Value>, ApiError> {
    crate::admin::require_admin(&principal.0)?;
    let snapshot = state.serving.windows.snapshot();
    Ok(Json(json!({
        "gpu": state.serving.gpu.snapshot(),
        "windows": snapshot.windows,
        "demands": snapshot.demands,
    })))
}

/// The class a request under a window is: `batch`, whatever else it asks.
pub fn window_class(asked: Option<LeaseClass>) -> Result<LeaseClass, ApiError> {
    match asked {
        None | Some(LeaseClass::Batch) => Ok(LeaseClass::Batch),
        Some(_) => Err(invalid("window_is_batch")),
    }
}
