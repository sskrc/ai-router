//! The HTTP side of the chat's files (`files`), in AI-Router's paths, bodies and
//! codes (`router/src/file_api.rs`), so a caller and the SDK read both alike:
//!
//! - `POST /v1/files` (multipart, the field `file`) keeps a file and answers
//!   what it is; its `id` is what a turn's `input.files` and an app's tool's
//!   `files` name, and what the model reads as `chat:<id>`.
//! - `GET /v1/files` lists the holder's files; `GET /v1/files/{id}` says what one
//!   is; `GET /v1/files/{id}/content` is its bytes (one range of them when asked).
//! - `DELETE /v1/files/{id}` removes it.
//!
//! The holder is the token and the end user the request names in
//! `X-AI-End-User` ([`END_USER_HEADER`]): an app keeps a user's files under the
//! user, as its turns for the user name them (`end_user`). A file of another
//! token or another end user is "not found" to every one of these.

use crate::api::{ApiError, AppState, Principal};
use crate::files::{FileError, FileRecord, Holder};
use axum::body::{Body, Bytes};
use axum::extract::multipart::{Multipart, MultipartError};
use axum::extract::{FromRequest, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The header a request names its end user by: the name percent-encoded as
/// UTF-8 (`encodeURIComponent`), so a name of any script goes in a header. A
/// name of plain ASCII without `%` is itself.
pub const END_USER_HEADER: &str = "x-ai-end-user";

/// The most parts a multipart request may have: the field that has the file,
/// and a few small ones (`purpose`), which are read and dropped.
const MAX_PARTS: usize = 16;

/// How far what the multipart reader has been handed may run ahead of what the
/// upload has read out of its parts. The reader takes all the body it can get
/// into its buffer, and keeps it until it finds the end of a part's head or a
/// boundary: a head that never ends would be kept up to the body's limit. Past
/// this, the body is not handed on until the upload reads (while it reads a
/// part), or the upload is ended (while the reader looks for a part's head).
const LOOSE_BYTES: u64 = 1 << 20;

/// The largest piece the reader is handed at once: what it holds is counted
/// piece by piece, not by the frames a caller chose.
const PIECE_BYTES: usize = 64 << 10;

fn invalid(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, code)
}

/// `%XX` as the byte, the rest as it is; none when a `%` is not followed by two
/// hex digits, or the bytes are not UTF-8.
fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let digits = bytes.get(at + 1..at + 3).filter(|digits| digits.iter().all(u8::is_ascii_hexdigit))?;
            out.push(u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The end user a request names (`X-AI-End-User`), in the one form every place
/// keeps a name in (`tokens::end_user_name`); `invalid_end_user` when it is not one.
pub fn named_end_user(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    let Some(value) = headers.get(END_USER_HEADER) else {
        return Ok(None);
    };
    let text = value.to_str().map_err(|_| invalid("invalid_end_user"))?;
    let name = percent_decoded(text).and_then(|name| crate::tokens::end_user_name(&name)).ok_or_else(|| invalid("invalid_end_user"))?;
    Ok(Some(name))
}

/// Whose files a request reads and writes.
fn holder(principal: &Principal, headers: &HeaderMap) -> Result<Holder, ApiError> {
    Ok(Holder::of(&principal.0, named_end_user(headers)?.as_deref()))
}

/// A multipart body that could not be read: too large for the route, or not
/// multipart (a part's head that ran past `LOOSE_BYTES` too).
fn multipart_error(error: MultipartError) -> ApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        FileError::TooLarge.api()
    } else {
        invalid("invalid_multipart")
    }
}

/// What the multipart reader was handed of a body, what the upload read out of
/// its parts, and whether the reader is looking for a part's head.
#[derive(Default)]
struct Gauge {
    handed: AtomicU64,
    read: AtomicU64,
    heads: std::sync::atomic::AtomicBool,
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

/// An upload. Its place among the token's uploads is taken before anything of
/// its body is read (`Files::begin`), and every part is read as it comes and
/// counted: the file's into the store's temporary directory (`files::Spool`,
/// which ends it at the byte past a limit, whatever the request said its length
/// was), the others dropped. The multipart reader is never left holding more than
/// `LOOSE_BYTES` that nobody reads (`gauged`), and an upload that sends nothing for
/// `[files] upload_idle_seconds` is ended.
pub async fn upload(State(state): State<AppState>, Extension(principal): Extension<Principal>, request: Request) -> Result<Json<Value>, ApiError> {
    let holder = holder(&principal, request.headers())?;
    let hold = state.files.begin(&holder).map_err(|error| error.api())?;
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
        let mut spool = if is_file { Some(state.files.receive(&holder, hold.clone()).await.map_err(|error| error.api())?) } else { None };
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
    let record = state.files.commit_upload(&holder, spooled, &name).await.map_err(|error| error.api())?;
    Ok(Json(json!(record.object())))
}

pub async fn list(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    let holder = holder(&principal, &headers)?;
    let (files, more) = state.files.list(&holder.key, crate::files::LIST_MAX).await;
    Ok(Json(json!({"object": "list", "data": files.iter().map(FileRecord::object).collect::<Vec<_>>(), "has_more": more})))
}

async fn found(state: &AppState, principal: &Principal, headers: &HeaderMap, id: &str) -> Result<FileRecord, ApiError> {
    let holder = holder(principal, headers)?;
    state.files.get(&holder.key, id).await.ok_or_else(|| FileError::NotFound.api())
}

pub async fn show(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!(found(&state, &principal, &headers, &id).await?.object())))
}

/// One range a request asks for of `length` bytes (`Range: bytes=a-b`, `a-`,
/// `-n`): the first and the last byte. None: the whole (no range, more than
/// one, or one that is not read); `Err` for one that is past the end.
fn asked_range(headers: &HeaderMap, length: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = headers.get(header::RANGE)?.to_str().ok()?.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (first, last) = spec.split_once('-')?;
    let number = |text: &str| -> Option<u64> { (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse().ok()).flatten() };
    let range = match (first.trim(), last.trim()) {
        ("", suffix) => {
            let suffix = number(suffix)?;
            if suffix == 0 || length == 0 {
                return Some(Err(()));
            }
            (length.saturating_sub(suffix), length - 1)
        }
        (first, "") => (number(first)?, length.saturating_sub(1)),
        (first, last) => {
            let (first, last) = (number(first)?, number(last)?);
            if last < first {
                return None;
            }
            (first, last.min(length.saturating_sub(1)))
        }
    };
    if range.0 >= length {
        return Some(Err(()));
    }
    Some(Ok(range))
}

/// `attachment` with the name: plain ASCII in `filename`, the whole name in
/// UTF-8 in `filename*` (RFC 6266).
fn disposition(name: &str) -> String {
    let ascii: String = name.chars().map(|ch| if (ch.is_ascii_graphic() && !matches!(ch, '"' | '\\' | ';' | '%')) || ch == ' ' { ch } else { '_' }).collect();
    let encoded: String = name
        .bytes()
        .map(|byte| if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) { (byte as char).to_string() } else { format!("%{byte:02X}") })
        .collect();
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

/// The bytes of a file, always as a download of the type found in them (a page
/// cannot be made of it by saying it is one): `nosniff`, and a sandbox that runs
/// nothing and reaches nothing when it is opened as it is anyway (as AI-Router's).
pub async fn content(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, Path(id): Path<String>) -> Result<Response, ApiError> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let record = found(&state, &principal, &headers, &id).await?;
    let mut file = tokio::fs::File::open(state.files.path_of(&record)).await.map_err(|_| FileError::NotFound.api())?;
    let length = record.bytes;
    let (status, body, sent) = match asked_range(&headers, length) {
        Some(Err(())) => {
            let mut refused = ApiError::new(StatusCode::RANGE_NOT_SATISFIABLE, "range_not_satisfiable").into_response();
            refused.headers_mut().insert(header::CONTENT_RANGE, HeaderValue::from_str(&format!("bytes */{length}")).map_err(|_| FileError::NotFound.api())?);
            return Ok(refused);
        }
        Some(Ok((first, last))) => {
            file.seek(std::io::SeekFrom::Start(first)).await.map_err(|error| FileError::from(error).api())?;
            let sent = last - first + 1;
            (StatusCode::PARTIAL_CONTENT, Body::from_stream(tokio_util::io::ReaderStream::new(file.take(sent))), Some((first, last)))
        }
        None => (StatusCode::OK, Body::from_stream(tokio_util::io::ReaderStream::new(file)), None),
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&record.mime) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    match sent {
        Some((first, last)) => {
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(last - first + 1));
            if let Ok(value) = HeaderValue::from_str(&format!("bytes {first}-{last}/{length}")) {
                headers.insert(header::CONTENT_RANGE, value);
            }
        }
        None => {
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
        }
    }
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    if let Ok(value) = HeaderValue::from_str(&disposition(&record.name)) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

pub async fn delete(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, Path(id): Path<String>) -> Result<Response, ApiError> {
    let holder = holder(&principal, &headers)?;
    if !state.files.delete(&holder.key, &id).await {
        return Err(FileError::NotFound.api());
    }
    Ok(Json(json!({"id": id, "object": "file", "deleted": true})).into_response())
}

#[cfg(test)]
mod tests;
