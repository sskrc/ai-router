//! `POST /v1/embeddings` (OpenAI's embeddings API, ai-router-2026-11-01.md
//! section 9).
//!
//! The embedding server is `llama-server --embedding --parallel 1`: it serves in
//! the order calls reach it, so a search's one query waited for every text an
//! index had sent before it. The router puts
//! the order of its own in front of it:
//!
//! - A request of many texts is sent [`BATCH`] at a time, and each batch asks
//!   for the server's slot again (`LlmSlots::acquire_for`, keyed by the server's
//!   address). The slot goes to the most urgent class first, and to the tokens in
//!   turn within a class, so an `interactive` request that comes in the middle of
//!   a `batch` one of thousands of texts is served at the end of the batch in
//!   flight, and the rest of the big request goes on after it.
//! - The model is a model like the others (embedding-not-resident-2026-11-15.md):
//!   the embedding service loads it when it is used and lets it go when another
//!   model needs the room or it is idle, so the use the call takes of it
//!   (`use_model`) waits in the group's queue, by class, as any model's does (up
//!   to `Serving::model_wait`, then `503 model_busy`). The use is taken once for
//!   the whole request, so the arbiter does not unload the model between its
//!   batches.
//! - `batch` work is taken under a window like any other (`X-AI-Window`, section
//!   4), for the embedding row: the window holds the model's use, and is given
//!   when the group has room for it (`204` while it has not).
//!
//! The answer is OpenAI's: `data[].embedding` as floats or, for the SDKs that
//! ask for it, base64 of little-endian `f32`s; `model` is the row's model (what
//! the caller records beside the vectors, to know whether an index it built is
//! still the one this model answers for), else what the server says, else the
//! row's id. The vectors are L2-normalised by the server.

use crate::api::{ApiError, AppState, Principal};
use crate::chat_request::invalid;
use crate::completion::{refused, requested_class};
use crate::liveness::Reach;
use crate::policy::{Policy, ServiceKind};
use crate::window_api::{refused as window_refused, window_class};
use crate::windows::Refusal;
use ai_router_client::extensions::{self, class_name};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine as _;
use ai_router_core::ai_services::{family_of, Family};
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::arbiter::models::ModelKey;
use ai_router_core::config::AiEndpoint;
use ai_router_core::embedding_server::{EmbedError, EmbeddingServer, BATCH};
use ai_router_core::gpu_group::{endpoint_key, row_takes_gpu, use_key_in, ModelHeld};
use ai_router_core::llm_slots::Patience;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

/// How many texts one request may carry (OpenAI's own limit).
pub const MAX_INPUTS: usize = 2048;
/// The largest request body: 2,048 passages of some thousand characters.
pub const MAX_BODY_BYTES: usize = 16 << 20;
/// How long one batch of a request waits for the server's slot before the
/// request is refused.
pub const QUEUE_WAIT: Duration = Duration::from_secs(600);

/// What a request asked.
#[derive(Debug)]
struct Asked {
    /// A row's id, or the model name of a row.
    model: String,
    inputs: Vec<String>,
    base64: bool,
}

fn parse(value: &Value) -> Result<Asked, ApiError> {
    let model = value.get("model").and_then(Value::as_str).map(str::trim).filter(|model| !model.is_empty()).ok_or_else(|| invalid("invalid_model"))?;
    let inputs: Vec<String> = match value.get("input") {
        Some(Value::String(text)) => vec![text.clone()],
        Some(Value::Array(items)) if !items.is_empty() => {
            if items.len() > MAX_INPUTS {
                return Err(invalid("too_many_inputs"));
            }
            items.iter().map(|item| item.as_str().map(str::to_string).ok_or_else(|| invalid("unsupported_input"))).collect::<Result<_, _>>()?
        }
        _ => return Err(invalid("invalid_input")),
    };
    if inputs.iter().any(|text| text.trim().is_empty()) {
        return Err(invalid("empty_input"));
    }
    let base64 = match value.get("encoding_format").filter(|format| !format.is_null()).map(Value::as_str) {
        None | Some(Some("float")) => false,
        Some(Some("base64")) => true,
        _ => return Err(invalid("unsupported_encoding_format")),
    };
    // The model has one size: a shorter vector is not a cut of it.
    if value.get("dimensions").is_some_and(|dimensions| !dimensions.is_null()) {
        return Err(invalid("dimensions_not_supported"));
    }
    Ok(Asked { model: model.to_string(), inputs, base64 })
}

/// The row a request names, among the embedding rows the token may use: by the
/// row's id, else by its model name (preferring one that is up and whose GPU
/// is not busy with another model). A row the admin has turned off is not
/// chosen; when only such rows would do, the request is `503 model_disabled`
/// (`calls::pick_row`, disable-switches-2026-11-25.md).
fn pick<'a>(policy: &Policy, rows: &'a [AiEndpoint], disabled: &crate::disabled::Disabled, liveness: &crate::liveness::Liveness, gpu: &ai_router_core::arbiter::gpu::GpuGroups, name: &str) -> Result<&'a AiEndpoint, ApiError> {
    let usable: Vec<&AiEndpoint> = rows.iter().filter(|row| family_of(&row.service) == Some(Family::Embedding) && policy.allows_row(row)).collect();
    // A row named by its id is that row: off, it is refused, not given to another row whose model has the name.
    if usable.iter().any(|row| row.id.as_deref() == Some(name) && disabled.row_off(row)) {
        return Err(crate::models::disabled_error());
    }
    let on: Vec<&AiEndpoint> = usable.iter().copied().filter(|row| !disabled.row_off(row)).collect();
    if let Some(row) = pick_among(on, liveness, gpu, name) {
        return Ok(row);
    }
    match pick_among(usable, liveness, gpu, name) {
        Some(_) => Err(crate::models::disabled_error()),
        None => Err(ApiError::new(StatusCode::NOT_FOUND, "model_not_found")),
    }
}

fn pick_among<'a>(usable: Vec<&'a AiEndpoint>, liveness: &crate::liveness::Liveness, gpu: &ai_router_core::arbiter::gpu::GpuGroups, name: &str) -> Option<&'a AiEndpoint> {
    if let Some(row) = usable.iter().find(|row| row.id.as_deref() == Some(name)) {
        return Some(row);
    }
    usable
        .iter()
        .copied()
        .filter(|row| row.model.as_deref() == Some(name))
        .min_by_key(|row| {
            let down = liveness.reach_of(&row.service, &row.url) == Reach::Down;
            let busy = row_takes_gpu(row) && gpu.would_wait(&endpoint_key(row));
            (down, busy)
        })
}

/// The key of the queue of a row's server: rows that name one server share it.
pub(crate) fn queue_key(row: &AiEndpoint) -> String {
    format!("{}:{}", row.service, row.url.trim_end_matches('/'))
}

/// The model of the row in the arbiter's table, for a row that takes a device
/// of ours; none for a row on a hosted API, which has no model to keep loaded.
fn model_of(row: &AiEndpoint) -> Option<ModelKey> {
    (family_of(&row.service) == Some(Family::Embedding) && row_takes_gpu(row)).then(|| endpoint_key(row))
}

/// The answer, written as it is rather than as a `Value`: a `Value` holds a
/// number as `f64`, which writes an `f32` with the digits it does not have.
#[derive(Serialize)]
struct Answer<'a> {
    object: &'static str,
    data: Vec<Item<'a>>,
    model: String,
    usage: Usage,
}

#[derive(Serialize)]
struct Usage {
    prompt_tokens: u64,
    total_tokens: u64,
}

#[derive(Serialize)]
struct Item<'a> {
    object: &'static str,
    index: usize,
    embedding: Vector<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Vector<'a> {
    Floats(&'a [f32]),
    Base64(String),
}

/// The little-endian bytes of the numbers, in base64: what OpenAI's SDKs ask
/// for by default and decode.
fn base64_of(vector: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(vector.len() * 4);
    for number in vector {
        bytes.extend_from_slice(&number.to_le_bytes());
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn failed(row: &AiEndpoint, error: &EmbedError) -> ApiError {
    let said: String = error.to_string().chars().take(200).collect();
    tracing::warn!(row = row.id.as_deref().unwrap_or_default(), error = %said, "an embedding row failed a request");
    match error {
        EmbedError::Rejected(_) => invalid("input_rejected"),
        EmbedError::Failed(_) => ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error"),
    }
}

pub async fn embeddings(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: axum::http::HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    let policy = &token.policy;
    // A token without the service is told so before its body is read (issue-audit-fixes-2026-11-24.md).
    if !policy.allows_service(ServiceKind::Embedding) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    let value: Value = serde_json::from_slice(&body).map_err(|_| invalid("invalid_json"))?;
    let asked = parse(&value)?;
    drop(value);
    let requested = requested_class(&headers)?;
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
    let _permit = serving.limits.admit(&token.id, policy, class).map_err(refused)?;

    let (rows, disabled) = crate::calls::load_rows(&state).await?;
    let row = pick(policy, &rows, &disabled, &state.liveness, serving.gpu, &asked.model)?.clone();
    let row_id = row.id.clone().unwrap_or_default();
    let _window = match &window {
        Some(id) => {
            serving.windows.row_of(&token.id, id).ok_or_else(|| window_refused(Refusal::Unknown))?;
            Some(serving.windows.enter(&token.id, id, &[&row_id]).map_err(window_refused)?)
        }
        None => None,
    };
    if state.liveness.reach_of(&row.service, &row.url) == Reach::Down {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
    }
    let server = EmbeddingServer::for_endpoint(&row, &serving.http).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
    let model = model_of(&row);
    let engine = queue_key(&row);
    let slots = row.max_parallel.unwrap_or(1) as usize;

    // The model's use for the whole request, not for each batch: between two batches of a
    // big request another model that waits would unload it, and the next batch would
    // wait to load it again (up to `model_wait`, then the vectors made so far are lost to
    // a 503). Under a window the window holds it. Taken before the first slot: the call
    // waits for the model without holding the server's turn from others.
    let _used = row_takes_gpu(&row).then(|| serving.choice.use_row(&row));
    let windowed = _window.as_ref().is_some_and(crate::windows::WindowPermit::attached);
    let _use: Option<ModelHeld> = match (windowed, &model) {
        (false, Some(key)) => Some(use_key_in(serving.gpu, key, class, serving.model_wait).await.map_err(|_| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_busy").retry_after(5))?),
        _ => None,
    };
    let mut vectors: Vec<Vec<f32>> = Vec::with_capacity(asked.inputs.len());
    let (mut tokens, mut said_model) = (0u64, None);
    for batch in asked.inputs.chunks(BATCH) {
        // The server's slot for this batch, in the order of the class and the
        // tokens' turns.
        let _slot = serving
            .engines
            .acquire_for(&engine, slots, &token.id, class, Patience::up_to(QUEUE_WAIT), |_| {})
            .await
            .map_err(|_| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_busy").retry_after(5))?;
        let embedded = server.embed(batch).await.map_err(|error| failed(&row, &error))?;
        tokens += embedded.prompt_tokens;
        said_model = said_model.or(embedded.model);
        vectors.extend(embedded.vectors);
    }

    let shown_model = row.model.clone().or(said_model).unwrap_or_else(|| row_id.clone());
    let data: Vec<Item<'_>> = vectors
        .iter()
        .enumerate()
        .map(|(index, vector)| Item { object: "embedding", index, embedding: if asked.base64 { Vector::Base64(base64_of(vector)) } else { Vector::Floats(vector) } })
        .collect();
    let mut response = Json(Answer { object: "list", data, model: shown_model, usage: Usage { prompt_tokens: tokens, total_tokens: tokens } }).into_response();
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&row_id) {
        headers.insert(extensions::ROW, value);
    }
    headers.insert(extensions::CLASS, HeaderValue::from_static(class_name(class)));
    Ok(response)
}

#[cfg(test)]
mod tests;
