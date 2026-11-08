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
use crate::files::{owner_of, FileRecord};
use crate::upload_guard::{Parts, MAX_PARTS};
use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::{json, Value};

/// An upload to keep. Its place among the token's is taken before anything of
/// its body is read (`FileStore::begin_upload`), and its body is read under the
/// guard of the router's multipart bodies (`upload_guard::Parts`): every part as
/// it comes, the file's into the store's temporary directory (`files::Spool`,
/// which ends it at the byte past a limit, whatever the request said its length
/// was), the others dropped (chat-product-split-v1a-2026-11-08.md).
pub async fn upload(State(state): State<AppState>, Extension(principal): Extension<Principal>, request: Request) -> Result<Json<Value>, ApiError> {
    let token = principal.0;
    let owner = owner_of(&token);
    let place = state.files.begin_upload(&token.id, &token.policy).map_err(|error| error.api())?;
    let mut parts = Parts::of(request, state.files.config().upload_idle(), MAX_PARTS).await?;
    let mut received = None;
    while let Some(mut part) = parts.next().await? {
        let is_file = part.name() == Some("file");
        if is_file && received.is_some() {
            return Err(invalid("file_twice"));
        }
        let name = part.file_name().unwrap_or("file").to_string();
        let mut spool = if is_file { Some(state.files.receive(&place, &token.policy).await.map_err(|error| error.api())?) } else { None };
        while let Some(chunk) = part.chunk().await? {
            if let Some(spool) = spool.as_mut() {
                spool.write(&chunk).await.map_err(|error| error.api())?;
            }
        }
        if let Some(spool) = spool {
            received = Some((name, spool.finish().await.map_err(|error| error.api())?));
        }
    }
    let (name, spooled) = received.ok_or_else(|| invalid("file_missing"))?;
    let record = state.files.commit_upload(&owner, &token.policy, spooled, &name).await.map_err(|error| error.api())?;
    Ok(Json(record.json()))
}

/// The holder's files, the newest first: `LIST_MAX` of them, and whether there
/// are more.
pub async fn list(State(state): State<AppState>, Extension(principal): Extension<Principal>) -> Json<Value> {
    let (files, more) = state.files.list(&owner_of(&principal.0), crate::files::LIST_MAX).await;
    Json(json!({"object": "list", "data": files.iter().map(FileRecord::json).collect::<Vec<_>>(), "has_more": more}))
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
