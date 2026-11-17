//! `POST /v1/images/generations`: OpenAI's image generation, over the
//! `image-gen` row of the table (ai-router-2026-11-01.md section 6).
//!
//! The engine makes pictures as a job; the call waits for it (a caller that goes
//! away ends the engine's job), takes each picture as a PNG the bytes of which
//! are looked at, and answers them as OpenAI does: `data[].b64_json`, or
//! `data[].url` for the caller who keeps files at the router (the path of the
//! picture's `GET /v1/files/{id}/content`, which wants the same token).
//!
//! The sizes are the row's: its `max_images` and `max_image_side`, which the
//! admin sets, bound `n` and `size`; with no row named, the call goes to one that
//! takes the size and the count whole. A side is 64 to 4096 in steps of 16 (the
//! protocol's). What OpenAI's models take that the engine does not
//! (`quality`, `style`, ...) is read and left out, and said in `X-AI-Ignored`;
//! `negative_prompt`, `seed` and `steps` are the engine's own, as fields of the
//! request.

use crate::api::{ApiError, AppState, Principal};
use crate::calls::{upstream_failed, Call, Wanted};
use crate::chat_request::invalid;
use crate::engine_info::Need;
use crate::engine_jobs;
use crate::files::FileError;
use crate::policy::ServiceKind;
use crate::sniff::Kind;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine as _;
use ai_router_core::ai_service_client::heavy::IMAGE_OUTPUT_MAX_BYTES;
use ai_router_core::ai_service_client::{AiService, ImageRequest, OutputShape};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How long an image engine may take to take a job.
const START_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a call waits for the engine's turn.
const ENGINE_WAIT: Duration = Duration::from_secs(600);
/// What OpenAI's models take and an engine of the protocol does not.
const LEFT_OUT: [&str; 7] = ["quality", "style", "background", "output_format", "output_compression", "moderation", "user"];

/// Validated parameters for an image generation request, shared with `POST /v1/jobs` (`kind: "image"`).
pub(crate) struct ImageAsk {
    pub prompt: String,
    pub negative: Option<String>,
    pub count: Option<u32>,
    pub size: Option<(u32, u32)>,
    pub seed: Option<u32>,
    pub steps: Option<u32>,
}

struct Asked {
    model: Option<String>,
    priority: Option<String>,
    url: bool,
    ask: ImageAsk,
}

fn whole(value: &Value, field: &str, code: &'static str, range: std::ops::RangeInclusive<u64>) -> Result<Option<u32>, ApiError> {
    match value.get(field).filter(|value| !value.is_null()) {
        None => Ok(None),
        Some(number) => number.as_u64().filter(|number| range.contains(number)).map(|number| Some(number as u32)).ok_or_else(|| invalid(code)),
    }
}

fn text_field(value: &Value, field: &str) -> Result<Option<String>, ApiError> {
    value.get(field).filter(|value| !value.is_null()).map(|value| value.as_str().map(|text| text.trim().to_string()).ok_or_else(|| invalid("invalid_request"))).transpose()
}

pub(crate) fn check_prompt(prompt: &str) -> Result<String, ApiError> {
    let trimmed = prompt.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 4_000 {
        return Err(invalid("invalid_prompt"));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn check_negative(negative: Option<&str>) -> Result<Option<String>, ApiError> {
    let trimmed = negative.map(str::trim).filter(|text| !text.is_empty());
    if trimmed.is_some_and(|text| text.chars().count() > 4_000) {
        return Err(invalid("invalid_negative_prompt"));
    }
    Ok(trimmed.map(str::to_string))
}

pub(crate) fn parse_size(size: Option<&str>) -> Result<Option<(u32, u32)>, ApiError> {
    match size.map(str::trim).filter(|s| !s.is_empty() && *s != "auto") {
        None => Ok(None),
        Some(size) => {
            let (width, height) = size.split_once('x').ok_or_else(|| invalid("invalid_size"))?;
            let side = |text: &str| text.parse::<u32>().ok().filter(|side| (64..=4096).contains(side) && side % 16 == 0);
            Ok(Some((side(width).ok_or_else(|| invalid("invalid_size"))?, side(height).ok_or_else(|| invalid("invalid_size"))?)))
        }
    }
}

pub(crate) fn check_count(count: Option<u32>) -> Result<Option<u32>, ApiError> {
    if count.is_some_and(|n| !(1..=8).contains(&n)) {
        return Err(invalid("invalid_n"));
    }
    Ok(count)
}

pub(crate) fn check_steps(steps: Option<u32>) -> Result<Option<u32>, ApiError> {
    if steps.is_some_and(|s| !(1..=200).contains(&s)) {
        return Err(invalid("invalid_steps"));
    }
    Ok(steps)
}

pub(crate) fn request_for_limits(limit_count: u32, limit_side: u32, ask: &ImageAsk) -> Result<ImageRequest, ApiError> {
    let count = ask.count.unwrap_or(1);
    let (width, height) = ask.size.unwrap_or((1024.min(limit_side), 1024.min(limit_side)));
    if count > limit_count {
        return Err(invalid("n_over_limit"));
    }
    if width > limit_side || height > limit_side {
        return Err(invalid("size_over_limit"));
    }
    Ok(ImageRequest {
        prompt: ask.prompt.clone(),
        negative: ask.negative.clone(),
        width,
        height,
        count,
        seed: ask.seed,
        steps: ask.steps,
    })
}

fn parse(body: &Bytes) -> Result<Asked, ApiError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| invalid("invalid_json"))?;
    let prompt = check_prompt(text_field(&value, "prompt")?.as_deref().unwrap_or_default())?;
    let negative = check_negative(text_field(&value, "negative_prompt")?.as_deref())?;
    let size = parse_size(text_field(&value, "size")?.as_deref())?;
    let url = match text_field(&value, "response_format")?.as_deref() {
        None | Some("b64_json") => false,
        Some("url") => true,
        Some(_) => return Err(invalid("unsupported_response_format")),
    };
    Ok(Asked {
        model: text_field(&value, "model")?,
        priority: text_field(&value, "priority")?,
        url,
        ask: ImageAsk {
            prompt,
            negative,
            count: whole(&value, "n", "invalid_n", 1..=8)?,
            size,
            seed: whole(&value, "seed", "invalid_seed", 0..=u32::MAX as u64)?,
            steps: whole(&value, "steps", "invalid_steps", 1..=200)?,
        },
    })
}

pub async fn generations(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    let asked = parse(&body)?;
    let ignored: Vec<&str> = serde_json::from_slice::<Value>(&body).map(|value| LEFT_OUT.into_iter().filter(|field| value.get(field).is_some_and(|value| !value.is_null())).collect()).unwrap_or_default();
    drop(body);
    let call = Call::begin(&state, &token, &headers, Wanted { model: asked.model.as_deref(), priority: asked.priority.as_deref(), need: Some(Need::Picture { side: asked.ask.size.map_or(0, |(width, height)| width.max(height)), count: asked.ask.count.unwrap_or(1) }), ..Wanted::of(ServiceKind::ImageGen) }).await?;
    let request = request_for_limits(call.row.image_count_limit(), call.row.image_side_limit(), &asked.ask)?;
    let count = request.count;
    if asked.url && token.policy.files_bytes == 0 {
        return Err(FileError::NotAllowed.api());
    }
    let _turn = call.engage(&state, ENGINE_WAIT).await?;
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    // The engine's job ends when the caller goes away.
    let cancel = CancellationToken::new();
    let _ends_with_the_call = cancel.clone().drop_guard();
    let started = service.generate_image(&request, START_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?;
    let shape = |output: &ai_router_core::ai_service_client::RemoteOutput| output.name.starts_with("image-").then_some((OutputShape::Png, IMAGE_OUTPUT_MAX_BYTES));
    let mut finished = engine_jobs::finish(&service, &started, &cancel, &state.files, shape, |_| {}).await.map_err(|error| upstream_failed(&call.row, &error))?;
    if finished.made.len() != count as usize {
        return Err(upstream_failed(&call.row, "the engine made another number of pictures than asked"));
    }
    let mut data = Vec::new();
    for made in &mut finished.made {
        if asked.url {
            // Kept for the token as an output, for its own time.
            let record = state.files.adopt_output(&call.owner, &token.policy, made.take(), &format!("{}.png", made.name), Kind::Image, "image/png", None).await.map_err(|error| error.api())?;
            data.push(json!({"url": format!("{}/v1/files/{}/content", state.public_url.as_deref().unwrap_or_default(), record.id), "file_id": record.id}));
        } else {
            let bytes = tokio::fs::read(made.path()).await.map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal"))?;
            data.push(json!({"b64_json": base64::engine::general_purpose::STANDARD.encode(bytes)}));
        }
    }
    let created = crate::util::now_ms() / 1000;
    Ok(call.answer(Json(json!({"created": created, "data": data})).into_response(), &ignored))
}

#[cfg(test)]
mod tests;
