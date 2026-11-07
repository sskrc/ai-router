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
use axum::body::{Body, Bytes};
use axum::extract::multipart::{Multipart, MultipartError, MultipartRejection};
use axum::extract::{FromRequest, Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The most parts a multipart request of the router may have: the field
/// that has the file, and a few small ones.
pub const MAX_PARTS: usize = 16;
/// The longest text field (a model's name, a format).
pub const MAX_TEXT_FIELD: usize = 64 * 1024;

/// How far what the multipart reader of an upload has been handed may run ahead
/// of what the upload has read out of its parts. The reader (multer, which axum
/// runs with no limits) takes all the body it can get into its buffer, and keeps
/// it until it finds the end of a part's head or a boundary: a head that never
/// ends would be kept up to the route's limit. Past this, the body is not handed
/// on until the upload reads (while it reads a part), or the upload is ended
/// (while the reader looks for a part's head). As the chat's (`Gauged`,
/// chat-product-split-c4-2026-11-08.md).
const LOOSE_BYTES: u64 = 1 << 20;

/// The largest piece the reader is handed at once: what it holds is counted
/// piece by piece, not by the frames a caller chose.
const PIECE_BYTES: usize = 64 << 10;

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

/// What the multipart reader was handed of a body, what the upload read out of
/// its parts, and whether the reader is looking for a part's head.
#[derive(Default)]
struct Gauge {
    handed: AtomicU64,
    read: AtomicU64,
    heads: AtomicBool,
    /// The body's reader, waiting for the upload to read (`Gauged`).
    waiting: parking_lot::Mutex<Option<std::task::Waker>>,
}

impl Gauge {
    fn loose(&self) -> u64 {
        self.handed.load(Ordering::SeqCst).saturating_sub(self.read.load(Ordering::SeqCst))
    }

    /// The upload read `bytes` of a part: the body is handed on again.
    fn took(&self, bytes: usize) {
        self.read.fetch_add(bytes as u64, Ordering::SeqCst);
        if let Some(waker) = self.waiting.lock().take() {
            waker.wake();
        }
    }
}

/// A body as the multipart reader is handed it: in pieces of `PIECE_BYTES` at
/// most, and no further than `LOOSE_BYTES` past what the upload read. Past it,
/// the next piece waits for the upload to read while it reads a part. While the
/// reader looks for a part's head, it is let look once at what it holds (it
/// takes all it can before it looks); asked again, the head runs past what is
/// kept of it (one that never ends), and that is an error. Nothing more is
/// handed after an error.
struct Gauged {
    inner: axum::body::BodyDataStream,
    left: Bytes,
    gauge: Arc<Gauge>,
    /// The reader was let look at what it holds for a part's head.
    looked: bool,
    failed: bool,
}

impl futures::Stream for Gauged {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Self::Item>> {
        use std::task::Poll;
        let this = &mut *self;
        if this.failed {
            return Poll::Ready(None);
        }
        if this.gauge.loose() > LOOSE_BYTES {
            if this.gauge.heads.load(Ordering::SeqCst) {
                if this.looked {
                    this.failed = true;
                    return Poll::Ready(Some(Err(std::io::Error::other("a part's head runs past what is kept of it"))));
                }
                this.looked = true;
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            // Reading a part: the next head is looked for afresh.
            this.looked = false;
            *this.gauge.waiting.lock() = Some(cx.waker().clone());
            // The upload may have read since it was looked at.
            if this.gauge.loose() > LOOSE_BYTES {
                return Poll::Pending;
            }
        }
        this.looked = false;
        while this.left.is_empty() {
            match futures::ready!(this.inner.poll_next_unpin(cx)) {
                None => return Poll::Ready(None),
                Some(Err(error)) => {
                    this.failed = true;
                    return Poll::Ready(Some(Err(std::io::Error::other(error))));
                }
                Some(Ok(bytes)) => this.left = bytes,
            }
        }
        let piece = this.left.split_to(this.left.len().min(PIECE_BYTES));
        this.gauge.handed.fetch_add(piece.len() as u64, Ordering::SeqCst);
        Poll::Ready(Some(Ok(piece)))
    }
}

fn gauged(body: Body, gauge: Arc<Gauge>) -> Body {
    Body::from_stream(Gauged { inner: body.into_data_stream(), left: Bytes::new(), gauge, looked: false, failed: false })
}

/// `step`, if it takes no longer than `idle`: an upload that sends nothing that
/// long is ended, and gives back its place and its room.
async fn within<T>(idle: Duration, step: impl std::future::Future<Output = T>) -> Result<T, ApiError> {
    tokio::time::timeout(idle, step).await.map_err(|_| ApiError::new(StatusCode::REQUEST_TIMEOUT, "upload_idle"))
}

/// An upload to keep. Its place among the token's is taken before anything of
/// its body is read (`FileStore::begin_upload`), and every part is read as it
/// comes and counted: the file's into the store's temporary directory
/// (`files::Spool`, which ends it at the byte past a limit, whatever the request
/// said its length was), the others dropped. The multipart reader is never left
/// holding more than `LOOSE_BYTES` that nobody reads (`gauged`), and an upload
/// that sends nothing for `[files] upload_idle_seconds` is ended
/// (chat-product-split-v1a-2026-11-08.md).
pub async fn upload(State(state): State<AppState>, Extension(principal): Extension<Principal>, request: Request) -> Result<Json<Value>, ApiError> {
    let token = principal.0;
    let owner = owner_of(&token);
    let place = state.files.begin_upload(&token.id, &token.policy).map_err(|error| error.api())?;
    let idle = state.files.config().upload_idle();
    let gauge = Arc::new(Gauge::default());
    let (parts, body) = request.into_parts();
    let request = Request::from_parts(parts, gauged(body, gauge.clone()));
    let mut multipart = Multipart::from_request(request, &state).await.map_err(|_| invalid("invalid_multipart"))?;
    let mut received = None;
    let mut parts = 0usize;
    loop {
        gauge.heads.store(true, Ordering::SeqCst);
        let field = within(idle, multipart.next_field()).await?.map_err(multipart_error)?;
        gauge.heads.store(false, Ordering::SeqCst);
        let Some(mut field) = field else { break };
        parts += 1;
        if parts > MAX_PARTS {
            return Err(invalid("too_many_parts"));
        }
        let is_file = field.name() == Some("file");
        if is_file && received.is_some() {
            return Err(invalid("file_twice"));
        }
        let name = field.file_name().unwrap_or("file").to_string();
        let mut spool = if is_file { Some(state.files.receive(&place, &token.policy).await.map_err(|error| error.api())?) } else { None };
        while let Some(chunk) = within(idle, field.chunk()).await?.map_err(multipart_error)? {
            gauge.took(chunk.len());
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
