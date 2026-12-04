//! `POST /v1/images/generations`: OpenAI's image generation, over the
//! `image-gen` row of the table (ai-router-2026-11-01.md section 6).
//!
//! The engine makes pictures as a job; the call waits for it (a caller that goes
//! away ends the engine's job), takes each picture as a PNG the bytes of which
//! are looked at, and answers them as OpenAI does: `data[].b64_json`,
//! nothing else: the router keeps no picture for a caller to fetch later, so `response_format: "url"` is
//! refused (router-holds-no-files-2026-11-20.md J2).
//!
//! The sizes are the row's: its `max_images` and `max_image_side`, which the
//! admin sets, bound `n` and `size`; with no row named, the call goes to one that
//! takes the size and the count whole. A side is 64 to 4096 in steps of 16 (the
//! protocol's). What OpenAI's models take that the engine does not
//! (`quality`, `style`, ...) is read and left out, and said in `X-AI-Ignored`;
//! `negative_prompt`, `seed` and `steps` are the engine's own, as fields of the
//! request.
//!
//! `POST /v1/images/edits` is the same with an input picture (OpenAI's route, multipart: the
//! picture in `image`, the other fields as text parts, and `strength`, the engine's own: how far
//! the pictures may go from it). It goes only to a row whose engine says it takes one
//! (`GET /api/ai/image`'s `image_input`); a row known not to is refused with
//! `400 image_input_not_supported`, never asked from the prompt alone. The picture is not sent
//! as the caller's bytes: the picture child (`ai_router_image`) makes an upright PNG of it no
//! longer than the asked side, on white where it is transparent; where the child is not installed,
//! a PNG or JPEG within the video's first picture's limit goes as it is (img2img-2026-12-04.md).

use crate::api::{ApiError, AppState, Principal};
use crate::calls::{upstream_failed, Call, Wanted};
use crate::chat_request::invalid;
use crate::engine_info::Need;
use crate::engine_jobs;
use crate::inputs::{read_form, FormLimits, Input};
use crate::policy::ServiceKind;
use crate::sniff::Kind;
use axum::body::Bytes;
use axum::extract::{Request, State};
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
    /// With an input picture only (`/v1/images/edits`): more than 0, at most 1.
    pub strength: Option<f32>,
}

struct Asked {
    model: Option<String>,
    priority: Option<String>,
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
        strength: ask.strength,
    })
}

fn parse(body: &Bytes) -> Result<Asked, ApiError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| invalid("invalid_json"))?;
    let prompt = check_prompt(text_field(&value, "prompt")?.as_deref().unwrap_or_default())?;
    let negative = check_negative(text_field(&value, "negative_prompt")?.as_deref())?;
    let size = parse_size(text_field(&value, "size")?.as_deref())?;
    match text_field(&value, "response_format")?.as_deref() {
        None | Some("b64_json") => {}
        Some(_) => return Err(invalid("unsupported_response_format")),
    }
    Ok(Asked {
        model: text_field(&value, "model")?,
        priority: text_field(&value, "priority")?,
        ask: ImageAsk {
            prompt,
            negative,
            count: whole(&value, "n", "invalid_n", 1..=8)?,
            size,
            seed: whole(&value, "seed", "invalid_seed", 0..=u32::MAX as u64)?,
            steps: whole(&value, "steps", "invalid_steps", 1..=200)?,
            strength: None,
        },
    })
}

/// The largest input picture taken (the OCR's).
pub const PICTURE_MAX_BYTES: u64 = crate::vision_api::IMAGE_MAX_BYTES;
/// The longest text part: a prompt of 4,000 characters of up to 4 bytes.
const TEXT_PART_MAX_BYTES: usize = 16_000;

/// A whole number of a text part, in `range`.
fn whole_text(text: Option<&str>, code: &'static str, range: std::ops::RangeInclusive<u32>) -> Result<Option<u32>, ApiError> {
    text.map(|text| text.parse::<u32>().ok().filter(|number| range.contains(number)).ok_or_else(|| invalid(code))).transpose()
}

/// `strength`: more than 0, at most 1.
pub(crate) fn check_strength(text: Option<&str>) -> Result<Option<f32>, ApiError> {
    text.map(|text| text.parse::<f32>().ok().filter(|strength| *strength > 0.0 && *strength <= 1.0).ok_or_else(|| invalid("invalid_strength"))).transpose()
}

/// The fields of `/v1/images/edits`, the picture's aside.
fn parse_form(form: &crate::inputs::Form) -> Result<Asked, ApiError> {
    let prompt = check_prompt(form.text("prompt").unwrap_or_default())?;
    match form.text("response_format") {
        None | Some("b64_json") => {}
        Some(_) => return Err(invalid("unsupported_response_format")),
    }
    Ok(Asked {
        model: form.text("model").map(str::to_string),
        priority: form.text("priority").map(str::to_string),
        ask: ImageAsk {
            prompt,
            negative: check_negative(form.text("negative_prompt"))?,
            count: whole_text(form.text("n"), "invalid_n", 1..=8)?,
            size: parse_size(form.text("size"))?,
            seed: whole_text(form.text("seed"), "invalid_seed", 0..=u32::MAX)?,
            steps: whole_text(form.text("steps"), "invalid_steps", 1..=200)?,
            strength: check_strength(form.text("strength"))?,
        },
    })
}

/// The input picture as the engine is sent it, and its type: a PNG the picture child made (upright,
/// no longer than `edge`, on white), or where the child is not installed, a PNG or JPEG as it is.
async fn picture_for_engine(state: &AppState, input: &Input, edge: u32) -> Result<(crate::job_runner::Temp, &'static str), ApiError> {
    use crate::upscale::ImageError;
    let internal = || ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal");
    crate::video_job::check_picture(state, input).await?;
    let copy = crate::job_runner::Temp::new(state).map_err(|_| internal())?;
    if state.serving.upscale.pictures_offered() {
        state.serving.upscale.copy_png(&input.path, edge, Some(255), copy.path(), PICTURE_MAX_BYTES).await.map_err(|error| match error {
            ImageError::Unreadable => invalid("unreadable_image"),
            ImageError::TooLarge => invalid("image_too_large"),
            ImageError::Failed => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down"),
        })?;
        return Ok((copy, "image/png"));
    }
    // `check_picture` let only a PNG or JPEG within the limit through.
    tokio::fs::copy(&input.path, copy.path()).await.map_err(|_| internal())?;
    Ok((copy, if input.mime == "image/png" { "image/png" } else { "image/jpeg" }))
}

pub async fn generations(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    let asked = parse(&body)?;
    let ignored: Vec<&str> = serde_json::from_slice::<Value>(&body).map(|value| LEFT_OUT.into_iter().filter(|field| value.get(field).is_some_and(|value| !value.is_null())).collect()).unwrap_or_default();
    drop(body);
    make(&state, &token, &headers, asked, None, &ignored).await
}

pub async fn edits(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, request: Request) -> Result<Response, ApiError> {
    let token = principal.0;
    if !token.policy.allows_service(ServiceKind::ImageGen) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    let long_texts = &[("prompt", TEXT_PART_MAX_BYTES), ("negative_prompt", TEXT_PART_MAX_BYTES)];
    let mut form = read_form(&state, &token.id, request, FormLimits { file_fields: &["image"], max_files: 1, max_total: PICTURE_MAX_BYTES, long_texts }).await?;
    let asked = parse_form(&form)?;
    let ignored: Vec<&str> = LEFT_OUT.into_iter().filter(|field| form.text(field).is_some()).collect();
    let input = Input::of_form(&mut form, "image")?;
    input.must_be(&[Kind::Image])?;
    make(&state, &token, &headers, asked, Some(&input), &ignored).await
}

/// The pictures of `asked`, from `input` when there is one.
async fn make(state: &AppState, token: &crate::tokens::TokenRecord, headers: &HeaderMap, asked: Asked, input: Option<&Input>, ignored: &[&str]) -> Result<Response, ApiError> {
    let (side, count) = (asked.ask.size.map_or(0, |(width, height)| width.max(height)), asked.ask.count.unwrap_or(1));
    let need = if input.is_some() { Need::PictureFrom { side, count } } else { Need::Picture { side, count } };
    let call = Call::begin(state, token, headers, Wanted { model: asked.model.as_deref(), priority: asked.priority.as_deref(), need: Some(need), ..Wanted::of(ServiceKind::ImageGen) }).await?;
    // A row named, or the only one there is, whose engine is known not to take a picture: never asked from the prompt alone.
    if input.is_some() && !state.liveness.engines().takes(&call.row, need) {
        return Err(invalid("image_input_not_supported"));
    }
    let request = request_for_limits(call.row.image_count_limit(), call.row.image_side_limit(), &asked.ask)?;
    let count = request.count;
    let picture = match input {
        Some(input) => Some(picture_for_engine(state, input, request.width.max(request.height)).await?),
        None => None,
    };
    let _turn = call.engage(state, ENGINE_WAIT).await?;
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    // The engine's job ends when the caller goes away.
    let cancel = CancellationToken::new();
    let _ends_with_the_call = cancel.clone().drop_guard();
    let started = match &picture {
        Some((copy, mime)) => service.generate_image_from(&request, copy.path(), mime, START_TIMEOUT).await,
        None => service.generate_image(&request, START_TIMEOUT).await,
    }
    .map_err(|error| upstream_failed(&call.row, &error))?;
    let shape = |output: &ai_router_core::ai_service_client::RemoteOutput| output.name.starts_with("image-").then_some((OutputShape::Png, IMAGE_OUTPUT_MAX_BYTES));
    let mut finished = engine_jobs::finish(&service, &started, &cancel, &state.files, shape, |_| {}).await.map_err(|error| upstream_failed(&call.row, &error))?;
    if finished.made.len() != count as usize {
        return Err(upstream_failed(&call.row, "the engine made another number of pictures than asked"));
    }
    let mut data = Vec::new();
    for made in &mut finished.made {
        let bytes = tokio::fs::read(made.path()).await.map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal"))?;
        data.push(json!({"b64_json": base64::engine::general_purpose::STANDARD.encode(bytes)}));
    }
    let created = crate::util::now_ms() / 1000;
    Ok(call.answer(Json(json!({"created": created, "data": data})).into_response(), ignored))
}

#[cfg(test)]
mod tests;
