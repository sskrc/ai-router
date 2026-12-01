//! `POST /v1/images/background-removal`: a picture with its background taken
//! away, under the token and the order of the router (birefnet-background-removal-2026-12-01.md).
//! The router's own API (there is no standard one), in the shape of the OCR's: one
//! picture in a multipart part `image`, the answer the engine's PNG itself.
//!
//! The picture is looked at in its bytes (a PNG, JPEG, GIF, WebP, BMP or TIFF, at
//! most 64 MiB) and sent to the engine as it is: the engine decodes it, turns it as
//! its EXIF says, and refuses one of more pixels than it takes (`413
//! image_too_large`) or that it cannot read (`415 unreadable_image`). The answer is
//! the size of the picture as it is shown: its colours with the foreground's
//! transparency (`output=rgba`, the default), or the transparency alone, a grey PNG
//! (`output=mask`). Nothing is kept: the PNG goes to the caller and the picture's
//! file goes with the request.

use crate::api::{ApiError, AppState, Principal};
use crate::calls::{upstream_failed, Call, Wanted};
use crate::chat_request::invalid;
use crate::engine_info::Need;
use crate::inputs::{read_form, FormLimits, Input};
use crate::policy::ServiceKind;
use crate::sniff::Kind;
use ai_router_core::ai_service_client::{AiService, CutOutput};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Extension;
use std::time::Duration;

/// The largest picture: the OCR's.
pub const IMAGE_MAX_BYTES: u64 = crate::vision_api::IMAGE_MAX_BYTES;
/// How long a call may wait for its row's turn, and how long the engine may take on one
/// picture (a second or two on a GPU, tens of seconds on a CPU, and the model's load).
const ENGINE_WAIT: Duration = Duration::from_secs(600);
const WORK_TIMEOUT: Duration = Duration::from_secs(300);

/// What the field `background_removal_model` may be: the engine's model id.
fn model_id(text: &str) -> Result<String, ApiError> {
    let ok = !text.is_empty() && text.len() <= 64 && text.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'));
    ok.then(|| text.to_string()).ok_or_else(|| invalid("invalid_background_removal_model"))
}

/// An engine's refusal of the picture, as the caller is told it: one of more pixels than it takes,
/// or one it cannot read. Any other failure is the calls' (`engine_rejected`, `upstream_error`).
fn refused_picture(error: &str) -> Option<ApiError> {
    if error.starts_with("HTTP 413") {
        Some(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "image_too_large"))
    } else if error.starts_with("HTTP 415") {
        Some(ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unreadable_image"))
    } else {
        None
    }
}

pub async fn remove(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, request: Request) -> Result<Response, ApiError> {
    let token = principal.0;
    if !token.policy.allows_service(ServiceKind::BackgroundRemoval) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    let mut form = read_form(&state, &token.id, request, FormLimits { file_fields: &["image"], max_files: 1, max_total: IMAGE_MAX_BYTES, long_texts: &[] }).await?;
    let output = match form.text("output") {
        None => CutOutput::default(),
        Some(said) => CutOutput::of(said).ok_or_else(|| invalid("invalid_output"))?,
    };
    let engine_model = form.text("background_removal_model").map(model_id).transpose()?;
    let input = Input::of_form(&mut form, "image")?;
    input.must_be(&[Kind::Image])?;
    let (model, priority) = (form.text("model").map(str::to_string), form.text("priority").map(str::to_string));
    let wanted = Wanted { model: model.as_deref(), priority: priority.as_deref(), need: engine_model.as_deref().map(Need::BackgroundRemovalModel), ..Wanted::of(ServiceKind::BackgroundRemoval) };
    let call = Call::begin(&state, &token, &headers, wanted).await?;
    let image = input.read(IMAGE_MAX_BYTES).await?;
    let _turn = call.engage(&state, ENGINE_WAIT).await?;
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    let png = service
        .remove_background(&image, &input.sent_as("image"), &input.mime, engine_model.as_deref(), output, WORK_TIMEOUT)
        .await
        .map_err(|error| refused_picture(&error).unwrap_or_else(|| upstream_failed(&call.row, &error)))?;
    let mut response = (StatusCode::OK, png).into_response();
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    let stem: String = input.name.rsplit_once('.').map_or(input.name.as_str(), |(stem, _)| stem).chars().filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')).take(64).collect();
    let name = format!("{}-{}.png", if stem.is_empty() { "image" } else { stem.as_str() }, if output == CutOutput::Mask { "mask" } else { "cutout" });
    if let Ok(value) = HeaderValue::from_str(&format!("inline; filename=\"{name}\"")) {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(call.answer(response, &[]))
}

#[cfg(test)]
mod tests;
