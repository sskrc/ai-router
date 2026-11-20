//! The answer of `POST /v1/jobs`: a `multipart/mixed` body that goes on until the
//! job ends (router-holds-no-files-2026-11-20.md J3, J4).
//!
//! - It is never silent: a `heartbeat` every [`crate::jobs::HEARTBEAT`], and a
//!   `progress` whenever the job's state changes.
//! - The caller going away ends the job: the job's token is cancelled, the job
//!   is waited for to its end (its engine's job is let go by the cancel, as
//!   a job that was deleted always was), and the files it made are removed.
//!   So is a caller that is connected and reads nothing for [`SEND_IDLE`].
//! - What the job made is streamed one file at a time, straight from the work
//!   directory, and removed as it has gone. The turn the job held on its engine
//!   is let go before the first byte of it, so a slow reader does not hold a GPU.
//! - It ends with one `done` or `failed` part. A body that ends without either
//!   means the router stopped: the caller takes the job as failed.

use crate::api::AppState;
use crate::calls::Call;
use crate::job_runner::{execute, Done, Failure, Output, Work};
use crate::jobs::{Progress, Run};
use axum::body::{Body, Bytes};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

/// How long a caller that is connected may leave the router unable to send a
/// piece to it before the job is given up.
#[cfg(not(test))]
const SEND_IDLE: Duration = Duration::from_secs(120);
#[cfg(test)]
const SEND_IDLE: Duration = Duration::from_secs(2);
/// The size of a piece of a file the answer carries.
const PIECE_BYTES: usize = 64 * 1024;
/// How many pieces wait for the caller to take them.
const QUEUE_PIECES: usize = 4;

type Piece = Result<Bytes, std::io::Error>;

/// The answer: the job runs in the background of it.
pub(super) fn answer(state: AppState, call: Call, work: Work) -> Response {
    let boundary = format!("ai-router-{}", hex::encode(rand::random::<[u8; 12]>()));
    let (tx, rx) = mpsc::channel::<Piece>(QUEUE_PIECES);
    let counted = state.jobs.start();
    let served = call.served();
    let heartbeat = state.jobs.heartbeat();
    let (run, events) = Run::new();
    tokio::spawn(drive(state, call, run, events, work, Parts { tx, boundary: boundary.clone() }, heartbeat, counted));
    let mut response = Response::new(Body::from_stream(futures::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|piece| (piece, rx)) })));
    *response.status_mut() = StatusCode::OK;
    let content_type = format!("multipart/mixed; boundary={boundary}");
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_str(&content_type).expect("a boundary is ASCII"));
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.extensions_mut().insert(served);
    // A proxy in front must not hold the answer back to fill its buffer.
    response.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

/// Where the parts of the answer go, and how they are framed.
struct Parts {
    tx: mpsc::Sender<Piece>,
    boundary: String,
}

impl Parts {
    /// A piece, waited for as long as [`SEND_IDLE`]. False when the caller is gone or does not read.
    async fn send(&self, bytes: impl Into<Bytes>) -> bool {
        matches!(timeout(SEND_IDLE, self.tx.send(Ok(bytes.into()))).await, Ok(Ok(())))
    }

    /// A piece that is not worth waiting for (a progress, a heartbeat): dropped when the caller has
    /// not taken the ones before. False when the caller is gone.
    fn offer(&self, bytes: impl Into<Bytes>) -> bool {
        !matches!(self.tx.try_send(Ok(bytes.into())), Err(mpsc::error::TrySendError::Closed(_)))
    }

    fn event(&self, value: &Value) -> Vec<u8> {
        let mut part = format!("--{}\r\nContent-Type: application/json\r\n\r\n", self.boundary).into_bytes();
        part.extend_from_slice(value.to_string().as_bytes());
        part.extend_from_slice(b"\r\n");
        part
    }

    fn end(&self) -> Vec<u8> {
        format!("--{}--\r\n", self.boundary).into_bytes()
    }
}

fn progress_event(progress: &Progress) -> Value {
    let mut event = json!({"type": "progress", "state": progress.state});
    if let Some(stage) = &progress.stage {
        event["stage"] = json!(stage);
    }
    if let Some(fraction) = progress.progress {
        event["progress"] = json!(fraction);
    }
    if let Some(ahead) = progress.ahead {
        event["ahead"] = json!(ahead);
    }
    event
}

#[allow(clippy::too_many_arguments)]
async fn drive(state: AppState, call: Call, run: Run, mut events: mpsc::UnboundedReceiver<Progress>, work: Work, parts: Parts, heartbeat: Duration, _counted: crate::jobs::Counted) {
    let cancel = CancellationToken::new();
    parts.offer(parts.event(&progress_event(&Progress { state: "queued", stage: Some("queued".to_string()), progress: None, ahead: None })));
    let outcome = {
        let work = execute(&state, &call, &run, work, &cancel);
        tokio::pin!(work);
        let mut beat = tokio::time::interval_at(tokio::time::Instant::now() + heartbeat, heartbeat);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                outcome = &mut work => break outcome,
                Some(progress) = events.recv() => {
                    if !parts.offer(parts.event(&progress_event(&progress))) {
                        cancel.cancel();
                    }
                }
                _ = beat.tick() => {
                    if !parts.offer(parts.event(&json!({"type": "heartbeat"}))) {
                        cancel.cancel();
                    }
                }
                // The caller went away: the job is ended, and waited for to its end.
                _ = parts.tx.closed(), if !cancel.is_cancelled() => cancel.cancel(),
            }
        }
    };
    match outcome {
        Ok(done) if !cancel.is_cancelled() => deliver(&call, &parts, done).await,
        // Cut off: what it made is dropped here, with its files.
        Ok(_) | Err(Failure::Cancelled) => {}
        Err(Failure::Code(code)) => {
            parts.send(parts.event(&failed_event(code))).await;
            parts.send(parts.end()).await;
        }
    }
}

fn failed_event(code: &str) -> Value {
    json!({"type": "failed", "error": {"code": code, "message": code.replace('_', " ")}})
}

/// The files the job made, one after another, and the end.
async fn deliver(call: &Call, parts: &Parts, done: Done) {
    for output in done.outputs {
        if !send_output(parts, &output).await {
            tracing::warn!(row = call.row_id, "a caller went away or stopped reading while a job's output was sent");
            return;
        }
        // The file goes as soon as it has gone, not when the last one has.
        drop(output);
    }
    let mut event = json!({"type": "done"});
    if !done.warnings.is_empty() {
        event["warnings"] = json!(done.warnings);
    }
    if parts.send(parts.event(&event)).await {
        parts.send(parts.end()).await;
    }
}

async fn send_output(parts: &Parts, output: &Output) -> bool {
    let meta = ascii_json(&json!({"name": output.name, "mime_type": output.mime, "bytes": output.bytes}));
    let head = format!(
        "--{}\r\nContent-Type: {}\r\nContent-Disposition: attachment; name=\"{}\"; filename=\"{}\"; filename*=UTF-8''{}\r\nX-AI-Output-Meta: {}\r\n\r\n",
        parts.boundary,
        safe_mime(&output.mime),
        ascii_name(&output.name),
        ascii_name(&output.name),
        percent_encode(&output.name),
        meta
    );
    if !parts.send(head).await {
        return false;
    }
    let Ok(mut file) = tokio::fs::File::open(output.file.path()).await else {
        return false;
    };
    let mut buffer = vec![0u8; PIECE_BYTES];
    loop {
        match file.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => {
                if !parts.send(Bytes::copy_from_slice(&buffer[..read])).await {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    parts.send("\r\n").await
}

/// A media type as a header's value: what is not a token of one is not sent.
fn safe_mime(mime: &str) -> String {
    let cleaned: String = mime.chars().filter(|ch| ch.is_ascii_alphanumeric() || "/+-.;= ".contains(*ch)).collect();
    if cleaned.contains('/') {
        cleaned
    } else {
        "application/octet-stream".to_string()
    }
}

/// A name as a quoted ASCII string of a header: a quote, a backslash, a control or a non-ASCII
/// character is `_` (the full name is in `filename*` and in `X-AI-Output-Meta`).
fn ascii_name(name: &str) -> String {
    name.chars().map(|ch| if ch.is_ascii() && !ch.is_ascii_control() && ch != '"' && ch != '\\' { ch } else { '_' }).collect()
}

/// RFC 5987 percent-encoding of a UTF-8 name.
fn percent_encode(name: &str) -> String {
    let mut out = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// JSON with every non-ASCII character escaped: a header's value is ASCII.
fn ascii_json(value: &Value) -> String {
    let mut out = String::new();
    for ch in value.to_string().chars() {
        if ch.is_ascii() {
            out.push(ch);
        } else {
            let mut units = [0u16; 2];
            for unit in ch.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_a_header_cannot_break_it() {
        assert_eq!(ascii_name("a\"b\\c\r\nd.wav"), "a_b_c__d.wav");
        assert_eq!(ascii_name("曲.wav"), "_.wav");
        assert_eq!(percent_encode("曲 a.wav"), "%E6%9B%B2%20a.wav");
        let meta = ascii_json(&json!({"name": "曲\"\u{1F600}.wav"}));
        assert!(meta.is_ascii() && !meta.contains('\n'), "{meta}");
        assert_eq!(serde_json::from_str::<Value>(&meta).unwrap(), json!({"name": "曲\"\u{1F600}.wav"}));
        assert_eq!(safe_mime("audio/wav\r\nX: y"), "audio/wavX y");
        assert_eq!(safe_mime("nonsense"), "application/octet-stream");
    }
}
