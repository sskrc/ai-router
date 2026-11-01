//! The HTTP side of the file store (ai-router-2026-11-01.md sections 6 and 8):
//!
//! - `POST /v1/files` (multipart, the field `file`) keeps a file for the token
//!   and answers its id.
//! - `GET /v1/files` lists the token's files; `GET /v1/files/{id}` says what
//!   one is; `GET /v1/files/{id}/content` is its bytes.
//! - `DELETE /v1/files/{id}` removes it.
//!
//! A file of another token is "not found" to every one of these.

use crate::api::{ApiError, AppState, Principal};
use crate::chat_request::invalid;
use crate::files::{owner_of, FileError, FileRecord};
use axum::body::Body;
use axum::extract::multipart::{Multipart, MultipartError, MultipartRejection};
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::{json, Value};

/// The most parts a multipart request of the router may have: the field
/// that has the file, and a few small ones.
pub const MAX_PARTS: usize = 16;
/// The longest text field (a model's name, a format).
pub const MAX_TEXT_FIELD: usize = 64 * 1024;

/// A multipart body that could not be read: too large for the limit of the
/// route, or not multipart at all.
pub fn multipart_error(error: MultipartError) -> ApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        FileError::TooLarge.api()
    } else {
        invalid("invalid_multipart")
    }
}

/// The multipart body of a request, or the router's own error for a request
/// that is not one.
pub fn multipart_of(multipart: Result<Multipart, MultipartRejection>) -> Result<Multipart, ApiError> {
    multipart.map_err(|_| invalid("invalid_multipart"))
}

/// A field that is text, read whole up to `MAX_TEXT_FIELD`.
pub async fn text_of(field: axum::extract::multipart::Field<'_>) -> Result<String, ApiError> {
    let bytes = field.bytes().await.map_err(multipart_error)?;
    if bytes.len() > MAX_TEXT_FIELD {
        return Err(invalid("field_too_large"));
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| invalid("invalid_field"))
}

pub async fn upload(State(state): State<AppState>, Extension(principal): Extension<Principal>, multipart: Result<Multipart, MultipartRejection>) -> Result<Json<Value>, ApiError> {
    let token = principal.0;
    let owner = owner_of(&token);
    let mut multipart = multipart_of(multipart)?;
    let mut received = None;
    let mut parts = 0usize;
    while let Some(mut field) = multipart.next_field().await.map_err(multipart_error)? {
        parts += 1;
        if parts > MAX_PARTS {
            return Err(invalid("too_many_parts"));
        }
        if field.name() != Some("file") {
            continue;
        }
        if received.is_some() {
            return Err(invalid("file_twice"));
        }
        let name = field.file_name().unwrap_or("file").to_string();
        let mut spool = state.files.receive(&token.id, &token.policy).await.map_err(|error| error.api())?;
        while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
            spool.write(&chunk).await.map_err(|error| error.api())?;
        }
        received = Some((name, spool.finish().await.map_err(|error| error.api())?));
    }
    let (name, spooled) = received.ok_or_else(|| invalid("file_missing"))?;
    let record = state.files.commit_upload(&owner, &token.policy, spooled, &name).await.map_err(|error| error.api())?;
    Ok(Json(record.json()))
}

pub async fn list(State(state): State<AppState>, Extension(principal): Extension<Principal>) -> Json<Value> {
    let files = state.files.list(&owner_of(&principal.0), crate::files::LIST_MAX).await;
    Json(json!({"object": "list", "data": files.iter().map(FileRecord::json).collect::<Vec<_>>(), "has_more": false}))
}

async fn found(state: &AppState, principal: &Principal, id: &str) -> Result<FileRecord, ApiError> {
    state.files.get(&owner_of(&principal.0), id).await.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "file_not_found"))
}

pub async fn show(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    Ok(Json(found(&state, &principal, &id).await?.json()))
}

/// The bytes of a file, as an attachment of the kind the router found in them
/// (a page cannot be made of it by saying it is one).
pub async fn content(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let record = found(&state, &principal, &id).await?;
    let file = tokio::fs::File::open(state.files.path_of(&record)).await.map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "file_not_found"))?;
    let mut response = Response::new(Body::from_stream(tokio_util::io::ReaderStream::new(file)));
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&record.mime) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(record.bytes));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    // Whatever the file is (a tool's SVG or HTML keeps the type the tool gave), opened as it is it is a page of no origin
    // that runs nothing and reaches nothing (ai-router-security-review-2026-11-01.md RS-8).
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    let ascii: String = record.name.chars().map(|ch| if ch.is_ascii_graphic() && !matches!(ch, '"' | '\\' | ';') { ch } else { '_' }).collect();
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{ascii}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

pub async fn delete(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> Result<Response, ApiError> {
    if !state.files.delete(&owner_of(&principal.0), &id).await {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "file_not_found"));
    }
    Ok(Json(json!({"id": id, "object": "file", "deleted": true})).into_response())
}

#[cfg(test)]
mod tests;
