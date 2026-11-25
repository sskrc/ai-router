//! `GET /v1/dialogue`: a full-duplex speech-to-speech dialogue, relayed to a `haru-server` row
//! (dialogue-haru-2026-11-21.md; the messages are `ai_router_client::dialogue`'s, the wire is
//! docs/backends/haru-server.md).
//!
//! **The order.** The connection is upgraded first. Then the router waits for `start` (10
//! seconds), admits the call (the token's policy and limits, the row), takes the row's turn (its
//! slot and its model on the GPU group, telling the caller `wait` while it waits) and opens the
//! WebSocket to the engine (the row's key as `X-API-Key`), sends it the `start` as it came, and
//! relays every message both ways, unchanged. The turn and the call are held for the whole
//! session and given back when it ends, however it ends: the slot and the model's use are
//! dropped with the session's task.
//!
//! **What the router checks and what it keeps.** A binary message is exactly one frame (6,400
//! bytes), a text message is JSON with a `type` the dialogue knows, on both stretches; a message
//! that is not is an `error` (`invalid`) and the session ends. The router does not repair, pad
//! or reorder anything. The caller's frames before `ready` are dropped (the engine is not
//! reading yet). From `ready` the router keeps two clocks of its own: the row's
//! `max_session_seconds` (`end`, `time_limit`) and 15 seconds with no frame from the caller
//! (`end`, `idle`); the engine has its own limit too.
//!
//! A token the router does not know is refused before the upgrade (`401`, by the token layer,
//! which counts the refusals); a token that does not list `dialogue` is told `not_allowed` after
//! it.

use crate::api::{ApiError, AppState, Principal};
use crate::calls::{Call, Wanted, Waiting};
use crate::policy::ServiceKind;
use crate::tokens::TokenRecord;
use ai_router_client::dialogue::{Control, EndReason, WaitStage, FRAME_BYTES, IDLE_SECONDS, MESSAGE_MAX_BYTES, START_WAIT_SECONDS};
use ai_router_core::ai_service_client::haru_server::{HaruServer, Message as BackendMessage, Socket as BackendSocket};
use ai_router_core::arbiter::models::ModelWait;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Extension;
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use std::time::Duration;
use tokio::time::Instant;

/// How long a send to the caller may take before it is taken to be gone.
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

/// The engine may take this long to say `ready` once it has the `start` (it may load its model).
const READY_WAIT: Duration = Duration::from_secs(300);

#[derive(Deserialize)]
pub struct Params {
    /// A row's id (or the model name of a row); none: any row of the kind the token may use.
    model: Option<String>,
}

/// The clocks of a session. The row's limit is its `max_session_seconds`; the rest are the wire's.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    pub session: Duration,
    pub idle: Duration,
    pub ready_wait: Duration,
}

impl Timing {
    fn of_row(row: &ai_router_core::config::AiEndpoint) -> Self {
        Self { session: Duration::from_secs(row.session_seconds_limit() as u64), idle: Duration::from_secs(IDLE_SECONDS), ready_wait: READY_WAIT }
    }
}

type CallerTx = SplitSink<WebSocket, Message>;
type CallerRx = SplitStream<WebSocket>;

/// `GET /v1/dialogue`.
pub async fn dialogue(State(state): State<AppState>, Extension(Principal(token)): Extension<Principal>, Query(params): Query<Params>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MESSAGE_MAX_BYTES)
        .max_frame_size(MESSAGE_MAX_BYTES)
        .on_upgrade(move |socket| session(state, token, params.model, headers, socket))
}

/// How a session ends, and what the caller is told of it that the engine has not told it.
#[derive(Debug, PartialEq, Eq)]
enum Closing {
    /// The caller is gone, or has said it ends, or the engine's own `end` or `error` was relayed:
    /// nothing more to say to it.
    Quiet,
    /// The router ends it (`time_limit`, `idle`): the caller and the engine are told.
    End(EndReason),
    /// A refusal or a failure, told as an `error` message.
    Error(&'static str, &'static str),
}

async fn session(state: AppState, token: TokenRecord, model: Option<String>, headers: HeaderMap, socket: WebSocket) {
    let (mut tx, mut rx) = socket.split();
    let closing = serve(&state, &token, model.as_deref(), &headers, &mut tx, &mut rx).await;
    match closing {
        Closing::Quiet => {}
        Closing::End(reason) => {
            let _ = send(&mut tx, Message::Text(Control::End { reason }.to_text())).await;
        }
        Closing::Error(code, message) => {
            let _ = send(&mut tx, Message::Text(Control::error(code, message).to_text())).await;
        }
    }
    let _ = tx.close().await;
}

async fn send(tx: &mut CallerTx, message: Message) -> Result<(), ()> {
    match tokio::time::timeout(SEND_TIMEOUT, tx.send(message)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(()),
    }
}

/// A send to the engine, given up after [`SEND_TIMEOUT`]: an engine that stops reading must not hold the
/// session (and the row's slot and model) past its clocks and the caller's close.
async fn send_backend(backend: &mut BackendSocket, message: BackendMessage) -> Result<(), ()> {
    match tokio::time::timeout(SEND_TIMEOUT, backend.send(message)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(()),
    }
}

/// What a refusal of the admission is told to the caller as: the wire's codes.
fn told(error: &ApiError) -> (&'static str, &'static str) {
    match error.code() {
        "service_not_allowed" => ("not_allowed", "the token may not use dialogue"),
        "model_not_found" | "model_down" => ("model_down", "no dialogue engine answers"),
        // The wire has no code of its own for it: to the caller it is an engine that does not answer.
        "model_disabled" => ("model_down", "the dialogue engine is turned off by the admin"),
        "model_busy" => ("busy", "every dialogue session is taken"),
        "window_required" | "invalid_priority" | "window_not_supported" => ("invalid", "a dialogue is an interactive call and takes no window"),
        code if error.status() == axum::http::StatusCode::TOO_MANY_REQUESTS && !code.is_empty() => ("busy", "the token has too many calls running"),
        _ => ("engine_failed", "the dialogue could not be started"),
    }
}

/// The session from the first message to the last. Everything it holds (the call's permit, the
/// row's turn, the engine's socket) is dropped when it returns.
async fn serve(state: &AppState, token: &TokenRecord, model: Option<&str>, headers: &HeaderMap, tx: &mut CallerTx, rx: &mut CallerRx) -> Closing {
    // 1. `start`: the first message, text, from the caller.
    let start = match tokio::time::timeout(Duration::from_secs(START_WAIT_SECONDS), rx.next()).await {
        Err(_) => return Closing::Error("invalid", "no start message came in time"),
        Ok(None | Some(Err(_) | Ok(Message::Close(_)))) => return Closing::Quiet,
        Ok(Some(Ok(Message::Text(text)))) => text,
        Ok(Some(Ok(_))) => return Closing::Error("invalid", "the first message is a start message, as text"),
    };
    match serde_json::from_str::<Control>(&start) {
        Ok(Control::Start(parsed)) => {
            if let Some(problem) = parsed.problem() {
                tracing::debug!(problem, "a dialogue start was refused");
                return Closing::Error("invalid", problem);
            }
        }
        Ok(Control::End { .. }) => return Closing::Quiet,
        _ => return Closing::Error("invalid", "the first message is a start message"),
    }
    // 2. Admit the call: the policy, the class, the token's limits, the row. A dialogue takes no window.
    if headers.contains_key(ai_router_client::extensions::WINDOW) {
        return Closing::Error("invalid", "a dialogue takes no window");
    }
    let wanted = Wanted::of(ServiceKind::Dialogue);
    let wanted = Wanted { model, ..wanted };
    let call = match Call::begin(state, token, headers, wanted).await {
        Ok(call) => call,
        Err(error) => {
            let (code, message) = told(&error);
            return Closing::Error(code, message);
        }
    };
    let timing = Timing::of_row(&call.row);
    // 3. The row's turn, with `wait` told while it waits.
    let (waits, mut heard) = tokio::sync::mpsc::unbounded_channel::<Waiting>();
    let engaging = call.engage_staged(state, state.serving.model_wait, move |waiting| {
        let _ = waits.send(waiting);
    });
    tokio::pin!(engaging);
    let engaged = loop {
        tokio::select! {
            done = &mut engaging => break done,
            Some(waiting) = heard.recv() => {
                if send(tx, wait_message(waiting)).await.is_err() {
                    return Closing::Quiet;
                }
            }
            message = rx.next() => if let Some(closing) = caller_while_waiting(message) {
                return closing;
            },
        }
    };
    while let Ok(waiting) = heard.try_recv() {
        if send(tx, wait_message(waiting)).await.is_err() {
            return Closing::Quiet;
        }
    }
    let _engaged = match engaged {
        Ok(engaged) => engaged,
        Err(error) => {
            let (code, message) = told(&error);
            return Closing::Error(code, message);
        }
    };
    // 4. The engine's socket, the `start` as it came.
    let row = &call.row;
    let engine = HaruServer::for_row(state.serving.http.ai.clone(), row);
    let opening = engine.open_dialogue();
    tokio::pin!(opening);
    let opened = loop {
        tokio::select! {
            opened = &mut opening => break opened,
            // Frames and pings the caller sends meanwhile are let go (as before `ready`); a close or a wrong message ends it.
            message = rx.next() => if let Some(closing) = caller_while_waiting(message) {
                return closing;
            },
        }
    };
    let mut backend = match opened {
        Ok(socket) => socket,
        Err(error) => {
            tracing::warn!(row = %call.row_id, %error, "a dialogue engine could not be opened");
            return match error.contains("did not answer") {
                true => Closing::Error("model_down", "the dialogue engine does not answer"),
                false => Closing::Error("engine_failed", "the dialogue engine refused the session"),
            };
        }
    };
    if send_backend(&mut backend, BackendMessage::Text(start)).await.is_err() {
        return Closing::Error("engine_failed", "the dialogue engine went away");
    }
    let closing = relay(tx, rx, &mut backend, timing).await;
    // The engine is told how it ended, best effort, and the socket closed.
    if let Closing::End(reason) = &closing {
        let _ = send_backend(&mut backend, BackendMessage::Text(Control::End { reason: *reason }.to_text())).await;
    }
    let _ = tokio::time::timeout(SEND_TIMEOUT, backend.close(None)).await;
    closing
}

/// What a message of the caller means while the router has not begun to relay: it is gone or
/// ends the dialogue (`Some(Quiet)`), or it is audio sent early or a ping, which are let go
/// (`None`).
fn caller_while_waiting(message: Option<Result<Message, axum::Error>>) -> Option<Closing> {
    match message {
        None | Some(Err(_) | Ok(Message::Close(_))) => Some(Closing::Quiet),
        Some(Ok(Message::Text(text))) => match serde_json::from_str::<Control>(&text) {
            Ok(Control::End { .. }) => Some(Closing::Quiet),
            _ => Some(Closing::Error("invalid", "only end may be sent before ready")),
        },
        Some(Ok(Message::Binary(frame))) if frame.len() != FRAME_BYTES => Some(Closing::Error("invalid", "a frame is 6400 bytes")),
        Some(Ok(_)) => None,
    }
}

fn wait_message(waiting: Waiting) -> Message {
    let (stage, ahead) = match waiting {
        Waiting::Slot { ahead } => (WaitStage::Slot, ahead),
        Waiting::Gpu(ModelWait::Queued { ahead }) => (WaitStage::Queue, ahead),
        Waiting::Gpu(ModelWait::Loading) => (WaitStage::Loading, 0),
    };
    Message::Text(Control::Wait { stage, ahead: ahead as u32 }.to_text())
}

/// The relay: both ways, until one side ends it, the router's clocks do, or a message is wrong.
async fn relay(tx: &mut CallerTx, rx: &mut CallerRx, backend: &mut BackendSocket, timing: Timing) -> Closing {
    let began = Instant::now();
    // The clocks start at `ready`; before it the engine has `ready_wait`.
    let mut ready: Option<Instant> = None;
    let mut last_frame = began;
    loop {
        let (idle_at, session_at) = match ready {
            Some(at) => (last_frame + timing.idle, at + timing.session),
            None => (began + timing.ready_wait, began + timing.ready_wait),
        };
        let clock = idle_at.min(session_at);
        tokio::select! {
            message = rx.next() => match message {
                None | Some(Err(_) | Ok(Message::Close(_))) => return Closing::Quiet,
                Some(Ok(Message::Binary(frame))) => {
                    if frame.len() != FRAME_BYTES {
                        return Closing::Error("invalid", "a frame is 6400 bytes");
                    }
                    last_frame = Instant::now();
                    // Frames before `ready` are let go: the engine is not reading yet.
                    if ready.is_some() && send_backend(backend, BackendMessage::Binary(frame)).await.is_err() {
                        return Closing::Error("engine_failed", "the dialogue engine went away");
                    }
                }
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<Control>(&text) {
                    Ok(Control::End { .. }) => {
                        let _ = send_backend(backend, BackendMessage::Text(text)).await;
                        return Closing::Quiet;
                    }
                    _ => return Closing::Error("invalid", "after start the caller sends frames and end"),
                },
                Some(Ok(_)) => {}
            },
            message = backend.next() => match message {
                None | Some(Err(_) | Ok(BackendMessage::Close(_))) => return Closing::Error("engine_failed", "the dialogue engine went away"),
                Some(Ok(BackendMessage::Binary(frame))) => {
                    if frame.len() != FRAME_BYTES {
                        return Closing::Error("invalid", "the engine sent a frame that is not 6400 bytes");
                    }
                    if send(tx, Message::Binary(frame)).await.is_err() {
                        return Closing::Quiet;
                    }
                }
                Some(Ok(BackendMessage::Text(text))) => {
                    let control = match serde_json::from_str::<Control>(&text) {
                        Ok(control) => control,
                        Err(_) => return Closing::Error("invalid", "the engine sent a message the dialogue does not know"),
                    };
                    match control {
                        Control::Wait { .. } | Control::Text { .. } => {}
                        Control::Ready { .. } => {
                            if ready.is_none() {
                                ready = Some(Instant::now());
                                last_frame = Instant::now();
                            }
                        }
                        // The engine's own end or error is relayed as it came, and the session is over.
                        Control::End { .. } | Control::Error { .. } => {
                            let _ = send(tx, Message::Text(text)).await;
                            return Closing::Quiet;
                        }
                        Control::Start(_) => return Closing::Error("invalid", "the engine sent a start"),
                    }
                    if send(tx, Message::Text(text)).await.is_err() {
                        return Closing::Quiet;
                    }
                }
                Some(Ok(_)) => {}
            },
            _ = tokio::time::sleep_until(clock) => {
                return match ready {
                    None => Closing::Error("timeout", "the engine did not say ready in time"),
                    Some(_) if session_at <= idle_at => Closing::End(EndReason::TimeLimit),
                    Some(_) => Closing::End(EndReason::Idle),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests;
