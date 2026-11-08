//! The turn API's handlers: the URLs, bodies and codes of AI-Router's turn API.

use super::request::TurnBody;
use super::run::start;
use crate::api::{ApiError, AppState, Principal};
use ai_harness::HostToolOutcome;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

/// The largest body of a turn: the messages the caller sends back are in it.
pub const MAX_BODY_BYTES: usize = 32 << 20;

/// `POST /v1/turns`: run a turn and stream its events.
pub async fn create(State(state): State<AppState>, Extension(principal): Extension<Principal>, body: Bytes) -> Result<Response, ApiError> {
    let body = TurnBody::parse(&body)?;
    if body.decision.is_some() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "invalid_turn"));
    }
    start(state, principal.0, body, None, None).await
}

/// `POST /v1/turns/{id}/decisions`: the user's answer to the card that stopped
/// turn `id`, which runs the card when it was approved and goes on with the
/// turn. The body is a turn's, with the answer as `decision`; the messages are
/// those of the turns before it, the stopped one's included.
pub async fn decisions(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>, body: Bytes) -> Result<Response, ApiError> {
    let body = TurnBody::parse(&body)?;
    let Some(decision) = body.decision.clone() else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "decision_missing"));
    };
    if !matches!(decision.outcome.as_str(), "approved" | "rejected" | "answered" | "skipped") {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "invalid_decision"));
    }
    start(state, principal.0, body, Some(decision), Some(&id)).await
}

#[derive(Deserialize)]
pub struct After {
    after: Option<u64>,
}

/// `GET /v1/turns/{id}/stream?after=`: the events of turn `id` after number
/// `after`, and the ones still to come.
pub async fn stream(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>, Query(after): Query<After>) -> Result<Response, ApiError> {
    let turn = state.turns.get(&id, &owner_of(&principal)).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "turn_not_found"))?;
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-accel-buffering", "no")
        .header("x-turn-id", id)
        .body(Body::from_stream(turn.events(after.after)))
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal"))
}

/// `POST /v1/turns/{id}/stop`.
pub async fn stop(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> Result<Json<StopAnswer>, ApiError> {
    let turn = state.turns.get(&id, &owner_of(&principal)).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "turn_not_found"))?;
    let running = turn.ended_at().is_none();
    turn.stop.cancel();
    Ok(Json(StopAnswer { turn_id: id, stopped: running }))
}

/// The body of `POST /v1/turns/{id}/host-results`.
#[derive(Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct HostResult {
    call_id: String,
    outcome: HostToolOutcome,
}

/// What `host-results` answers.
#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct HostResultAnswer {
    turn_id: String,
    call_id: String,
    /// Always `true`: a call that was not waiting is a 404.
    accepted: bool,
}

/// What `stop` answers.
#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct StopAnswer {
    turn_id: String,
    /// Whether the turn was running (it had ended already when not).
    stopped: bool,
}

/// `POST /v1/turns/{id}/host-results`: the caller's answer to a call of its
/// tool (the event `host_tool_call`).
pub async fn host_results(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>, Json(result): Json<HostResult>) -> Result<Json<HostResultAnswer>, ApiError> {
    let turn = state.turns.get(&id, &owner_of(&principal)).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "turn_not_found"))?;
    if turn.answer(&result.call_id, result.outcome) {
        Ok(Json(HostResultAnswer { turn_id: id, call_id: result.call_id, accepted: true }))
    } else {
        // Not waited for: it ran out of time, or was answered already.
        Err(ApiError::new(StatusCode::NOT_FOUND, "call_not_waiting"))
    }
}

/// Whose a turn is to follow, stop and answer for: the token's, or a short
/// token's end user's (`tokens::owner_of`). The end user an app's token names in
/// a request is for the cards and the fairness, not for who may follow: a turn is
/// found by its id, which is not guessable, and by the token that started it. A
/// short token reaches only the turns its end user's short tokens started, never
/// another user's nor the app's.
fn owner_of(principal: &Principal) -> String {
    crate::tokens::owner_of(&principal.0)
}
