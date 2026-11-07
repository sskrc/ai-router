//! The AI worker's readers of pictures, under the token and the order of the
//! router (ai-router-2026-11-01.md section 6): `POST /v1/ocr`, `POST /v1/faces`,
//! `POST /v1/clip/image` and `POST /v1/clip/text`. They are the router's own
//! API (there is no standard one); each answers what the worker answers, as
//! JSON, and the pictures go in as the worker takes them.
//!
//! A picture is the multipart part `image` (OCR) or `images` (faces, CLIP), or a
//! file the token kept (`file_id`, again for each). What it is, is looked at in
//! its bytes: a PNG, JPEG, GIF, WebP, BMP or TIFF, at most 64 MiB, and for the
//! batches at most 32 of them and 128 MiB in all. The worker is sent the
//! picture as it is, so a caller sends the shrunken copy it means to have read
//! (the router does not know what size the caller's coordinates were made for,
//! ai-analysis-image-is-not-the-original.md): a box the worker answers is a
//! fraction of the picture it was sent.
//!
//! A batch may name the moment of a video each picture was cut at (the field
//! `frame_ms`, a JSON list with one entry for each picture, in their order):
//! the worker dates a face by it, and the caller cannot, since the caller cut
//! the frames.
//!
//! The OCR is remembered by the picture's hash for the token that had it read.

use crate::api::{ApiError, AppState, Principal};
use crate::calls::{upstream_failed, Call, Wanted};
use crate::chat_request::invalid;
use crate::inputs::{read_form, Form, FormLimits, Input};
use crate::policy::ServiceKind;
use crate::sniff::Kind;
use crate::tokens::TokenRecord;
use axum::body::Bytes;
use axum::extract::multipart::{Multipart, MultipartRejection};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use ai_router_core::ai_service_client::{AiService, ImageInput};
use serde_json::{json, Value};
use std::time::Duration;

const ENGINE_WAIT: Duration = Duration::from_secs(600);
/// How long the worker may take on one call: a page of text, or a batch.
const WORK_TIMEOUT: Duration = Duration::from_secs(600);
const TEXT_TIMEOUT: Duration = Duration::from_secs(120);
/// The largest picture, and what a batch of them is in all.
pub const IMAGE_MAX_BYTES: u64 = 64 << 20;
pub const BATCH_MAX_BYTES: u64 = 128 << 20;
/// The most pictures one call takes.
pub const BATCH_MAX_IMAGES: usize = 32;
/// The most texts one call encodes, and the longest of them.
pub const TEXTS_MAX: usize = 256;
pub const TEXT_MAX_CHARS: usize = 1_000;
/// The largest JSON body of the text route.
pub const TEXT_BODY_MAX_BYTES: usize = 1 << 20;

fn kind_check(token: &TokenRecord, kind: ServiceKind) -> Result<(), ApiError> {
    if token.policy.allows_service(kind) {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"))
    }
}

/// The device the OCR runs on: what the worker takes.
fn ocr_device(form: &Form) -> Result<String, ApiError> {
    let device = form.text("device").unwrap_or("auto");
    let cuda = device.strip_prefix("cuda:").is_some_and(|index| !index.is_empty() && index.len() <= 2 && index.chars().all(|ch| ch.is_ascii_digit()));
    if device == "auto" || device == "cpu" || cuda {
        Ok(device.to_string())
    } else {
        Err(invalid("invalid_device"))
    }
}

pub async fn ocr(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, multipart: Result<Multipart, MultipartRejection>) -> Result<Response, ApiError> {
    let token = principal.0;
    kind_check(&token, ServiceKind::Ocr)?;
    let mut form = read_form(&state, &token.id, multipart, FormLimits { file_fields: &["image"], max_files: 1, max_total: IMAGE_MAX_BYTES }).await?;
    let device = ocr_device(&form)?;
    let input = Input::of_form(&state, &token, &mut form, "image").await?;
    input.must_be(&[Kind::Image])?;
    let (model, priority) = (form.text("model").map(str::to_string), form.text("priority").map(str::to_string));
    let call = Call::begin(&state, &token, &headers, Wanted { model: model.as_deref(), priority: priority.as_deref(), ..Wanted::of(ServiceKind::Ocr) }).await?;
    let key = format!("{}:{}:{device}", input.sha256, call.row_id);
    if let Some(read) = state.files.memo_get(&call.owner, "ocr", &key).await {
        return Ok(call.answer(Json(read).into_response(), &[]));
    }
    let image = input.read(IMAGE_MAX_BYTES).await?;
    let _turn = call.engage(&state, ENGINE_WAIT).await?;
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    let read = service.ocr(&image, &input.sent_as("image"), &input.mime, &device, WORK_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?;
    state.files.memo_put(&call.owner, &token.policy, "ocr", &key, &read).await;
    Ok(call.answer(Json(read).into_response(), &[]))
}

/// The pictures of a batch call: the parts `images` and the stored files
/// `file_id` (each given again for another), in that order, all pictures.
async fn images_of(state: &AppState, token: &TokenRecord, form: &mut Form) -> Result<Vec<Input>, ApiError> {
    let mut inputs = Vec::new();
    for upload in form.take_files("images") {
        inputs.push(Input::from_upload(upload)?);
    }
    for id in form.texts_of("file_id") {
        inputs.push(Input::stored(state, &crate::files::owner_of(token), id).await?);
    }
    if inputs.is_empty() {
        return Err(invalid("file_missing"));
    }
    if inputs.len() > BATCH_MAX_IMAGES {
        return Err(invalid("too_many_files"));
    }
    let mut total = 0u64;
    for input in &inputs {
        input.must_be(&[Kind::Image])?;
        total += input.bytes;
    }
    if total > BATCH_MAX_BYTES || inputs.iter().any(|input| input.bytes > IMAGE_MAX_BYTES) {
        return Err(crate::files::FileError::TooLarge.api());
    }
    Ok(inputs)
}

/// What a batch route reads: the pictures, and the call's own fields.
struct Batch {
    call: Call,
    form: Form,
    images: Vec<Vec<u8>>,
    /// The moment of a video each picture was cut at (milliseconds), in the
    /// order of the pictures: what the worker dates a face or a vector by.
    frame_ms: Vec<Option<i64>>,
}

/// The field `frame_ms`: a JSON list with one entry (a number of
/// milliseconds, or null for a still) for each picture, or none at all.
fn frame_times(form: &Form, pictures: usize) -> Result<Vec<Option<i64>>, ApiError> {
    let Some(text) = form.text("frame_ms") else {
        return Ok(vec![None; pictures]);
    };
    let times: Vec<Option<i64>> = serde_json::from_str(text).map_err(|_| invalid("invalid_frame_ms"))?;
    if times.len() != pictures || times.iter().flatten().any(|ms| *ms < 0) {
        return Err(invalid("invalid_frame_ms"));
    }
    Ok(times)
}

async fn batch(state: &AppState, token: &TokenRecord, headers: &HeaderMap, multipart: Result<Multipart, MultipartRejection>, kind: ServiceKind) -> Result<Batch, ApiError> {
    kind_check(token, kind)?;
    let mut form = read_form(state, &token.id, multipart, FormLimits { file_fields: &["images"], max_files: BATCH_MAX_IMAGES, max_total: BATCH_MAX_BYTES }).await?;
    let inputs = images_of(state, token, &mut form).await?;
    let (model, priority) = (form.text("model").map(str::to_string), form.text("priority").map(str::to_string));
    let call = Call::begin(state, token, headers, Wanted { model: model.as_deref(), priority: priority.as_deref(), ..Wanted::of(kind) }).await?;
    let mut images = Vec::with_capacity(inputs.len());
    for input in &inputs {
        images.push(input.read(IMAGE_MAX_BYTES).await?);
    }
    let frame_ms = frame_times(&form, images.len())?;
    Ok(Batch { call, form, images, frame_ms })
}

fn inputs_of<'a>(images: &'a [Vec<u8>], frame_ms: &[Option<i64>]) -> Vec<ImageInput<'a>> {
    images.iter().zip(frame_ms).map(|(bytes, frame_ms)| ImageInput { bytes, frame_ms: *frame_ms }).collect()
}

pub async fn faces(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, multipart: Result<Multipart, MultipartRejection>) -> Result<Response, ApiError> {
    let Batch { call, images, frame_ms, .. } = batch(&state, &principal.0, &headers, multipart, ServiceKind::Faces).await?;
    let _turn = call.engage(&state, ENGINE_WAIT).await?;
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    let results: Vec<Value> = service.faces(&inputs_of(&images, &frame_ms), WORK_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?;
    Ok(call.answer(Json(json!({"results": results})).into_response(), &[]))
}

pub async fn clip_image(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, multipart: Result<Multipart, MultipartRejection>) -> Result<Response, ApiError> {
    let Batch { call, form, images, frame_ms } = batch(&state, &principal.0, &headers, multipart, ServiceKind::Clip).await?;
    let with_hash = match form.text("include_perceptual_hash") {
        None | Some("false") | Some("0") => false,
        Some("true") | Some("1") => true,
        Some(_) => return Err(invalid("invalid_request")),
    };
    let _turn = call.engage(&state, ENGINE_WAIT).await?;
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    let results: Vec<Value> = service.embed(&inputs_of(&images, &frame_ms), with_hash, WORK_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?;
    Ok(call.answer(Json(json!({"results": results})).into_response(), &[]))
}

pub async fn clip_text(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    kind_check(&token, ServiceKind::Clip)?;
    let value: Value = serde_json::from_slice(&body).map_err(|_| invalid("invalid_json"))?;
    drop(body);
    let texts: Vec<String> = match value.get("texts") {
        Some(Value::Array(items)) if !items.is_empty() => {
            if items.len() > TEXTS_MAX {
                return Err(invalid("too_many_inputs"));
            }
            items.iter().map(|item| item.as_str().map(str::to_string).ok_or_else(|| invalid("unsupported_input"))).collect::<Result<_, _>>()?
        }
        _ => return Err(invalid("invalid_input")),
    };
    if texts.iter().any(|text| text.trim().is_empty() || text.chars().count() > TEXT_MAX_CHARS) {
        return Err(invalid("invalid_input"));
    }
    let text_field = |field: &str| value.get(field).and_then(Value::as_str).map(str::to_string);
    let (model, priority) = (text_field("model"), text_field("priority"));
    let call = Call::begin(&state, &token, &headers, Wanted { model: model.as_deref(), priority: priority.as_deref(), ..Wanted::of(ServiceKind::Clip) }).await?;
    let _turn = call.engage(&state, ENGINE_WAIT).await?;
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    let encoded = service.encode_text(&texts, TEXT_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?;
    Ok(call.answer(Json(json!({"model": encoded.model, "vectors": encoded.vectors})).into_response(), &[]))
}

#[cfg(test)]
mod tests;
