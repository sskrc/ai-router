//! What reads a multipart body of the router: the upload to keep (`POST
//! /v1/files`, `file_api::upload`) and the AI services' routes that take a file
//! in the request (`/v1/audio/transcriptions`, `/v1/ocr`, `/v1/faces`,
//! `/v1/clip/image`, `inputs::read_form`). A body is read only through
//! [`Parts`], so every one of them is held alike
//! (chat-product-split-v1a-2026-11-08.md, chat-product-split-v1b-2026-11-08.md):
//!
//! - The multipart reader is never left holding more than `LOOSE_BYTES` that
//!   nobody reads (`Gauged`): a part's head that never ends is an error, not a
//!   body kept up to the route's limit.
//! - Every part is read as it comes and counted, the ones that are not files
//!   too: a text part is read up to `MAX_TEXT_FIELD` and no further.
//! - A request that sends nothing for `[files] upload_idle_seconds` is ended
//!   (`408 upload_idle`), and gives back its place and its room.
//!
//! Its place among the token's (`files::FileStore::begin`, `begin_upload`) is
//! the caller's to take, before anything of the body is read.

use crate::api::ApiError;
use crate::chat_request::invalid;
use crate::files::FileError;
use axum::body::{Body, Bytes};
use axum::extract::multipart::{Field, Multipart, MultipartError};
use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use futures::StreamExt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The most parts a multipart request of the router may have: the field
/// that has the file, and a few small ones.
pub const MAX_PARTS: usize = 16;
/// The longest text field (a model's name, a format).
const MAX_TEXT_FIELD: usize = 64 * 1024;

/// How far what the multipart reader of a request has been handed may run ahead
/// of what the request's handler has read out of its parts. The reader (multer,
/// which axum runs with no limits) takes all the body it can get into its
/// buffer, and keeps it until it finds the end of a part's head or a boundary: a
/// head that never ends would be kept up to the route's limit. Past this, the
/// body is not handed on until the handler reads (while it reads a part), or the
/// request is ended (while the reader looks for a part's head). As the chat's
/// (`Gauged`, chat-product-split-c4-2026-11-08.md).
const LOOSE_BYTES: u64 = 1 << 20;

/// The largest piece the reader is handed at once: what it holds is counted
/// piece by piece, not by the frames a caller chose.
const PIECE_BYTES: usize = 64 << 10;

/// A multipart body that could not be read: too large for the limit of the
/// route, or not multipart at all.
fn multipart_error(error: MultipartError) -> ApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        FileError::TooLarge.api()
    } else {
        invalid("invalid_multipart")
    }
}

/// What the multipart reader was handed of a body, what the handler read out of
/// its parts, and whether the reader is looking for a part's head.
#[derive(Default)]
struct Gauge {
    handed: AtomicU64,
    read: AtomicU64,
    heads: AtomicBool,
    /// The body's reader, waiting for the handler to read (`Gauged`).
    waiting: parking_lot::Mutex<Option<std::task::Waker>>,
}

impl Gauge {
    fn loose(&self) -> u64 {
        self.handed.load(Ordering::SeqCst).saturating_sub(self.read.load(Ordering::SeqCst))
    }

    /// The handler read `bytes` of a part: the body is handed on again.
    fn took(&self, bytes: usize) {
        self.read.fetch_add(bytes as u64, Ordering::SeqCst);
        if let Some(waker) = self.waiting.lock().take() {
            waker.wake();
        }
    }
}

/// A body as the multipart reader is handed it: in pieces of `PIECE_BYTES` at
/// most, and no further than `LOOSE_BYTES` past what the handler read. Past it,
/// the next piece waits for the handler to read while it reads a part. While the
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
            // The handler may have read since it was looked at.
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

/// `step`, if it takes no longer than `idle`: a request that sends nothing that
/// long is ended, and gives back its place and its room.
async fn within<T>(idle: Duration, step: impl std::future::Future<Output = T>) -> Result<T, ApiError> {
    tokio::time::timeout(idle, step).await.map_err(|_| ApiError::new(StatusCode::REQUEST_TIMEOUT, "upload_idle"))
}

/// The parts of a multipart request, read as they come under the guard (above).
pub struct Parts {
    multipart: Multipart,
    gauge: Arc<Gauge>,
    idle: Duration,
    max_parts: usize,
    parts: usize,
}

impl Parts {
    /// The multipart body of `request`, nothing of it read yet: a request that
    /// sends nothing for `idle` is ended, and one of more than `max_parts` parts
    /// is refused (`too_many_parts`). A request that is not multipart is
    /// `invalid_multipart`. The route's own limit (`DefaultBodyLimit`) holds
    /// besides.
    pub async fn of(request: Request, idle: Duration, max_parts: usize) -> Result<Parts, ApiError> {
        let gauge = Arc::new(Gauge::default());
        let (head, body) = request.into_parts();
        let body = Body::from_stream(Gauged { inner: body.into_data_stream(), left: Bytes::new(), gauge: gauge.clone(), looked: false, failed: false });
        let multipart = Multipart::from_request(Request::from_parts(head, body), &()).await.map_err(|_| invalid("invalid_multipart"))?;
        Ok(Parts { multipart, gauge, idle, max_parts, parts: 0 })
    }

    /// The next part, or none after the last.
    pub async fn next(&mut self) -> Result<Option<Part<'_>>, ApiError> {
        self.gauge.heads.store(true, Ordering::SeqCst);
        let field = within(self.idle, self.multipart.next_field()).await?.map_err(multipart_error)?;
        self.gauge.heads.store(false, Ordering::SeqCst);
        let Some(field) = field else {
            return Ok(None);
        };
        self.parts += 1;
        if self.parts > self.max_parts {
            return Err(invalid("too_many_parts"));
        }
        Ok(Some(Part { field, gauge: self.gauge.clone(), idle: self.idle }))
    }
}

/// One part of a multipart request: what it is read out of is counted, and a
/// wait for its next piece is held to the request's idle time.
pub struct Part<'a> {
    field: Field<'a>,
    gauge: Arc<Gauge>,
    idle: Duration,
}

impl Part<'_> {
    pub fn name(&self) -> Option<&str> {
        self.field.name()
    }

    pub fn file_name(&self) -> Option<&str> {
        self.field.file_name()
    }

    /// The next piece of the part, or none at its end.
    pub async fn chunk(&mut self) -> Result<Option<Bytes>, ApiError> {
        let chunk = within(self.idle, self.field.chunk()).await?.map_err(multipart_error)?;
        if let Some(chunk) = &chunk {
            self.gauge.took(chunk.len());
        }
        Ok(chunk)
    }

    /// A part that is text, read as it comes up to `MAX_TEXT_FIELD`: longer is
    /// `field_too_large` (and no more of it is read), not UTF-8 `invalid_field`.
    pub async fn text(self) -> Result<String, ApiError> {
        self.text_up_to(None).await
    }

    /// [`Self::text`] with a limit of its own (`max`, in bytes) for a field that is allowed to be long.
    pub async fn text_up_to(mut self, max: Option<usize>) -> Result<String, ApiError> {
        let max = max.unwrap_or(MAX_TEXT_FIELD);
        let mut text = Vec::new();
        while let Some(chunk) = self.chunk().await? {
            if text.len() + chunk.len() > max {
                return Err(invalid("field_too_large"));
            }
            text.extend_from_slice(&chunk);
        }
        String::from_utf8(text).map_err(|_| invalid("invalid_field"))
    }
}
