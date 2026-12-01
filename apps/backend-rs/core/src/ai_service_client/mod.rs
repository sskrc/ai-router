//! The client of the AI services (the ai-worker's yomitoku, face and clip,
//! and the whisper service): one for every caller
//! (architecture-review-ai-worker-2026-10-18.md AR-108).
//!
//! Images go as multipart only: `images` parts in batch order and an
//! `options` JSON part, or the OCR's one `image` part. Every reply is read up
//! to a limit (the service may be one that was taken over, SD-28).
//!
//! The heavy services (speech, separation, image and music generation)
//! speak the protocols of docs/ai-service-protocols.md: [`heavy`], with an
//! engine that speaks them for the tests ([`mock`]). Music is also made by
//! YuE2-Turbo through its own API ([`yue2_turbo`], [`mock_turbo`]); [`music`]
//! is the one face of both.
//!
//! haru-server ([`haru_server`], the full-duplex dialogue over a WebSocket,
//! dialogue-haru-2026-11-21.md; [`mock_haru_server`] for the tests) speaks one too.
//!
//! Three more engines speak an API of their own (new-backends-2026-11-15.md):
//! the VOICEVOX/COEIROINK wrapper ([`tts_wrapper`], speech: [`speech`] is the
//! one face of it and the protocols' `tts`), TripoSR ([`triposr`], a 3D mesh from a
//! picture) and HyperFlow ([`hyperflow`], a video). What the code above asks of
//! all three alike is in [`own_api`]: the row's key goes as `X-API-Key`
//! (`RowServer::x_api_key`). Each has an engine of its own for the tests
//! ([`mock_tts_wrapper`], [`mock_triposr`], [`mock_hyperflow`]). A `llama-server` in
//! router mode, which an `openai` row that says `router_mode` is unloaded
//! through, has a stand-in too ([`mock_llama_router`]).

pub mod haru_server;
pub mod heavy;
pub mod hyperflow;
#[cfg(any(test, feature = "test-support"))]
pub mod mock;
#[cfg(any(test, feature = "test-support"))]
pub mod mock_haru_server;
#[cfg(any(test, feature = "test-support"))]
pub mod mock_hyperflow;
#[cfg(any(test, feature = "test-support"))]
pub mod mock_llama_router;
#[cfg(any(test, feature = "test-support"))]
pub mod mock_trellis2;
#[cfg(any(test, feature = "test-support"))]
pub mod mock_triposr;
#[cfg(any(test, feature = "test-support"))]
pub mod mock_tts_wrapper;
#[cfg(any(test, feature = "test-support"))]
pub mod mock_turbo;
pub mod music;
pub mod own_api;
pub mod speech;
pub mod trellis2;
pub mod triposr;
pub mod tts_wrapper;
pub mod yue2_turbo;

pub use heavy::{
    BackgroundRemovalCapabilities, BackgroundRemovalModel, CutOutput, EngineAbout, ImageCapabilities, ImageRequest, MusicRequest, OutputShape, RemoteJob, RemoteJobState, RemoteOutput, SeparationModel,
    SeparationOptions, SpeechRequest, Voice,
};

use serde::de::DeserializeOwned;
use serde_json::Value;
use std::time::Duration;

/// Options passed to `POST /api/ai/transcribe`.
#[derive(Debug, Clone, Default)]
pub struct TranscribeOptions<'a> {
    pub language: Option<&'a str>,
    pub prompt: Option<&'a str>,
}

/// One event from `POST /api/ai/transcribe` when `stream=true`.
#[derive(Debug, Clone)]
pub enum TranscribeStreamEvent {
    Delta {
        delta: String,
        chunk: Option<ai_contract::transcription::TranscriptionChunk>,
    },
    Done(ai_contract::transcription::TranscriptionResult),
}

async fn build_transcribe_form(
    media: &std::path::Path,
    filename: &str,
    options: &TranscribeOptions<'_>,
    stream: bool,
) -> Result<reqwest::multipart::Form, String> {
    let file = tokio::fs::File::open(media).await.map_err(|error| format!("failed to open media file: {error}"))?;
    let part = reqwest::multipart::Part::stream(reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file)))
        .file_name(filename.to_string());
    let mut form = reqwest::multipart::Form::new().part("file", part);
    if let Some(language) = options.language.map(str::trim).filter(|s| !s.is_empty()) {
        form = form.text("language", language.to_string());
    }
    if let Some(prompt) = options.prompt.map(str::trim).filter(|s| !s.is_empty()) {
        form = form.text("prompt", prompt.to_string());
    }
    if stream {
        form = form.text("stream", "true");
    }
    Ok(form)
}

fn parse_sse_frame(frame: &str) -> Option<Result<TranscribeStreamEvent, String>> {
    let mut event_name: Option<&str> = None;
    let mut data_lines: Vec<&str> = Vec::new();
    for line in frame.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(ev) = line.strip_prefix("event:") {
            event_name = Some(ev.trim());
        } else if let Some(data) = line.strip_prefix("data:") {
            data_lines.push(data.trim_start());
        }
    }
    if data_lines.is_empty() {
        return None;
    }
    let raw = data_lines.join("\n");
    let value: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(error) => return Some(Err(format!("invalid SSE JSON: {error}"))),
    };
    let kind = event_name.or_else(|| value.get("type").and_then(Value::as_str)).unwrap_or("");
    match kind {
        "delta" => {
            let delta = value.get("delta").and_then(Value::as_str).unwrap_or("").to_string();
            let chunk = value.get("chunk").and_then(|c| serde_json::from_value(c.clone()).ok());
            Some(Ok(TranscribeStreamEvent::Delta { delta, chunk }))
        }
        "done" => {
            let result_val = value.get("result").cloned().unwrap_or(value);
            match serde_json::from_value(result_val) {
                Ok(result) => Some(Ok(TranscribeStreamEvent::Done(result))),
                Err(error) => Some(Err(format!("unexpected done payload: {error}"))),
            }
        }
        "error" => {
            let msg = value.get("message").and_then(Value::as_str).unwrap_or("transcription failed");
            Some(Err(msg.to_string()))
        }
        _ => None,
    }
}

/// The longest line, and the longest event, of a transcription stream.
const TRANSCRIBE_FRAME_MAX_BYTES: usize = 8 * 1024 * 1024;

/// The most images one request to a service carries.
const BATCH_MAX_IMAGES: usize = 32;
/// The most image bytes one request carries (the first image always goes,
/// whatever its size).
const BATCH_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Where to cut `sizes` into requests: each range holds at most `max_images`
/// images and, past its first image, at most `max_bytes` bytes.
fn batch_ranges(sizes: &[usize], max_images: usize, max_bytes: usize) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let (mut start, mut bytes) = (0usize, 0usize);
    for (index, size) in sizes.iter().enumerate() {
        if index > start && (index - start >= max_images || bytes.saturating_add(*size) > max_bytes) {
            ranges.push(start..index);
            start = index;
            bytes = 0;
        }
        bytes = bytes.saturating_add(*size);
    }
    if start < sizes.len() {
        ranges.push(start..sizes.len());
    }
    ranges
}

/// One image of a batch, and the frame of the video it was cut from.
#[derive(Debug, Clone, Copy)]
pub struct ImageInput<'a> {
    pub bytes: &'a [u8],
    pub frame_ms: Option<i64>,
}

pub use crate::http::{ProbeOutcome, StatusProbe};

pub use ai_contract::engine::EncodedTexts;

#[derive(serde::Deserialize)]
struct BatchReply<T> {
    results: Vec<T>,
}

/// The service at `base_url`, asked through `client` (`Clients::ai`, which
/// follows no redirect), with its row's key as a bearer when the row has one
/// (ai-backend-api-keys-2026-10-28.md).
#[derive(Debug, Clone)]
pub struct AiService {
    server: crate::http::RowServer,
}

impl AiService {
    /// The service of an endpoint row: its URL, and its key.
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: crate::http::RowServer::new(client, base_url, api_key) }
    }

    pub fn base_url(&self) -> &str {
        self.server.base_url()
    }

    /// Every request to the service: its URL, and the row's key.
    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.server.request(method, path)
    }

    /// `GET /api/ai/status`: the family's state. `ensure_loaded` loads its
    /// model; `device` is the OCR's setting.
    pub async fn status(&self, ensure_loaded: bool, device: Option<&str>, timeout: Duration) -> Result<Value, String> {
        match self.probe_with(ensure_loaded, device, timeout).await.outcome {
            ProbeOutcome::Answered(value) => Ok(value),
            ProbeOutcome::Unreadable(error) | ProbeOutcome::Down(error) => Err(error),
            ProbeOutcome::Refused(status, detail) => Err(format!("HTTP {}: {detail}", status.as_u16())),
        }
    }

    /// Whether the service process answers at all, whatever it says.
    pub async fn reachable(&self, timeout: Duration) -> bool {
        self.request(reqwest::Method::GET, "api/ai/status").timeout(timeout).send().await.is_ok()
    }

    /// A status probe for the health screens: what it answered, and how
    /// long it took.
    pub async fn probe(&self, timeout: Duration) -> StatusProbe {
        self.probe_with(false, None, timeout).await
    }

    /// [`Self::probe`], asking it to load its model (on `device`) first.
    pub async fn probe_with(&self, ensure_loaded: bool, device: Option<&str>, timeout: Duration) -> StatusProbe {
        let mut query = Vec::new();
        if ensure_loaded {
            query.push("ensure_loaded=true".to_string());
        }
        if let Some(device) = device {
            query.push(crate::config::ocr_device_query(device));
        }
        let path = match query.is_empty() {
            true => "api/ai/status".to_string(),
            false => format!("api/ai/status?{}", query.join("&")),
        };
        crate::http::probe_status(self.request(reqwest::Method::GET, &path).timeout(timeout)).await
    }

    /// `POST /api/ai/load`: warm the model ahead of a batch (the OCR's on
    /// `device`).
    pub async fn load(&self, device: Option<&str>, timeout: Duration) -> Result<(), String> {
        let path = match device {
            Some(device) => format!("api/ai/load?{}", crate::config::ocr_device_query(device)),
            None => "api/ai/load".to_string(),
        };
        self.post_empty(&path, timeout).await
    }

    /// `POST /api/ai/unload`: drop the model now (the group goes to another).
    pub async fn unload(&self, timeout: Duration) -> Result<(), String> {
        self.post_empty("api/ai/unload", timeout).await
    }

    async fn post_empty(&self, path: &str, timeout: Duration) -> Result<(), String> {
        let response = self.request(reqwest::Method::POST, path).timeout(timeout).send().await.map_err(|error| error.to_string())?;
        let status = response.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(format!("HTTP {status}: {}", crate::http::read_error_body(response).await))
        }
    }

    /// `POST /api/ai/ocr`: the OCR of one image on `device`, as the service
    /// answers it (the layout is the caller's to keep).
    pub async fn ocr(&self, image: &[u8], filename: &str, mime: &str, device: &str, timeout: Duration) -> Result<Value, String> {
        let part = reqwest::multipart::Part::bytes(image.to_vec()).file_name(filename.to_string());
        let part = match part.mime_str(mime) {
            Ok(part) => part,
            Err(_) => reqwest::multipart::Part::bytes(image.to_vec()).file_name(filename.to_string()),
        };
        let path = format!("api/ai/ocr?{}", crate::config::ocr_device_query(device));
        self.post_form(&path, reqwest::multipart::Form::new().part("image", part), timeout).await
    }

    /// `POST /api/ai/faces`: the faces of each image, in input order (an
    /// element that failed carries its `error`).
    pub async fn faces<T: DeserializeOwned>(&self, images: &[ImageInput<'_>], timeout: Duration) -> Result<Vec<T>, String> {
        self.batch("api/ai/faces", images, serde_json::json!({}), timeout).await
    }

    /// `POST /api/ai/embed`: the image embedding of each image, and its
    /// perceptual hash, in input order.
    pub async fn embed<T: DeserializeOwned>(
        &self,
        images: &[ImageInput<'_>],
        include_perceptual_hash: bool,
        timeout: Duration,
    ) -> Result<Vec<T>, String> {
        self.batch("api/ai/embed", images, serde_json::json!({ "include_perceptual_hash": include_perceptual_hash }), timeout)
            .await
    }

    /// The images go in requests of at most [`BATCH_MAX_IMAGES`] images and
    /// [`BATCH_MAX_BYTES`] bytes, one after another, and the results are
    /// joined in input order. A video's keyframes are hundreds of images:
    /// in one request the body, the service's decode and the reply (read up
    /// to `AI_RESPONSE_MAX_BYTES`, one vector each) all grew with the count,
    /// and a long enough video's reply was refused whole.
    async fn batch<T: DeserializeOwned>(
        &self,
        path: &str,
        images: &[ImageInput<'_>],
        options: Value,
        timeout: Duration,
    ) -> Result<Vec<T>, String> {
        let sizes: Vec<usize> = images.iter().map(|image| image.bytes.len()).collect();
        let mut results = Vec::with_capacity(images.len());
        for range in batch_ranges(&sizes, BATCH_MAX_IMAGES, BATCH_MAX_BYTES) {
            results.extend(self.batch_once(path, &images[range], options.clone(), timeout).await?);
        }
        Ok(results)
    }

    async fn batch_once<T: DeserializeOwned>(
        &self,
        path: &str,
        images: &[ImageInput<'_>],
        mut options: Value,
        timeout: Duration,
    ) -> Result<Vec<T>, String> {
        options["frame_ms"] = images.iter().map(|image| image.frame_ms).collect::<Vec<_>>().into();
        let mut form = reqwest::multipart::Form::new();
        for (index, image) in images.iter().enumerate() {
            // The name is for the logs: the service reads what the bytes are.
            form = form.part("images", reqwest::multipart::Part::bytes(image.bytes.to_vec()).file_name(format!("image-{index}")));
        }
        let reply = self.post_form(path, form.text("options", options.to_string()), timeout).await?;
        let reply: BatchReply<T> = serde_json::from_value(reply).map_err(|error| format!("unexpected reply: {error}"))?;
        if reply.results.len() != images.len() {
            return Err(format!("{} result(s) for {} image(s)", reply.results.len(), images.len()));
        }
        Ok(reply.results)
    }

    /// Options passed to `POST /api/ai/transcribe`.
    pub async fn transcribe<T: DeserializeOwned>(
        &self,
        media: &std::path::Path,
        filename: &str,
        options: &TranscribeOptions<'_>,
        timeout: Duration,
    ) -> Result<T, String> {
        let form = build_transcribe_form(media, filename, options, false).await?;
        let value = self.post_form("api/ai/transcribe", form, timeout).await?;
        serde_json::from_value(value).map_err(|error| format!("unexpected reply: {error}"))
    }

    /// `POST /api/ai/transcribe` with `stream=true`: yields `Delta` events as
    /// segments/windows finish and a final `Done(TranscriptionResult)` event.
    /// If the upstream server returns JSON instead of SSE, converts it into
    /// `Delta` + `Done` events transparently.
    pub async fn transcribe_stream(
        &self,
        media: &std::path::Path,
        filename: &str,
        options: &TranscribeOptions<'_>,
        timeout: Duration,
    ) -> Result<tokio::sync::mpsc::Receiver<Result<TranscribeStreamEvent, String>>, String> {
        use futures::StreamExt;

        let form = build_transcribe_form(media, filename, options, true).await?;
        let response = self
            .request(reqwest::Method::POST, "api/ai/transcribe")
            .multipart(form)
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| error.to_string())?;
        let status = response.status();
        if !status.is_success() {
            let detail = crate::http::read_error_body(response).await;
            return Err(if detail.trim().is_empty() {
                format!("HTTP {}", status.as_u16())
            } else {
                format!("HTTP {}: {}", status.as_u16(), detail.trim())
            });
        }
        let is_sse = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("text/event-stream"));

        let (tx, rx) = tokio::sync::mpsc::channel(32);
        if !is_sse {
            let value = crate::http::read_json_capped(response, crate::http::AI_RESPONSE_MAX_BYTES).await?;
            let result: ai_contract::transcription::TranscriptionResult =
                serde_json::from_value(value).map_err(|error| format!("unexpected reply: {error}"))?;
            tokio::spawn(async move {
                if result.chunks.is_empty() {
                    if !result.text.is_empty()
                        && tx
                            .send(Ok(TranscribeStreamEvent::Delta {
                                delta: result.text.clone(),
                                chunk: None,
                            }))
                            .await
                            .is_err()
                    {
                        return;
                    }
                } else {
                    for chunk in &result.chunks {
                        if tx
                            .send(Ok(TranscribeStreamEvent::Delta {
                                delta: chunk.text.clone(),
                                chunk: Some(chunk.clone()),
                            }))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                }
                let _ = tx.send(Ok(TranscribeStreamEvent::Done(result))).await;
            });
            return Ok(rx);
        }

        tokio::spawn(async move {
            let mut stream = response.bytes_stream();
            // Cut into lines as bytes with a limit (a line that never ends is an
            // error), and a frame is the lines up to the blank one, with its own
            // limit.
            let mut lines = ai_contract::byte_lines::ByteLineBuffer::with_max_line(TRANSCRIBE_FRAME_MAX_BYTES);
            let mut frame = String::new();
            let mut saw_done = false;
            while let Some(item) = stream.next().await {
                let bytes = match item {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        let _ = tx.send(Err(error.to_string())).await;
                        return;
                    }
                };
                let finished = match lines.push(&bytes) {
                    Ok(finished) => finished,
                    Err(error) => {
                        let _ = tx.send(Err(error.to_string())).await;
                        return;
                    }
                };
                for line in finished {
                    if !line.is_empty() {
                        if frame.len() + line.len() + 1 > TRANSCRIBE_FRAME_MAX_BYTES {
                            let _ = tx.send(Err(format!("an event of the stream is longer than {TRANSCRIBE_FRAME_MAX_BYTES} bytes"))).await;
                            return;
                        }
                        frame.push_str(&line);
                        frame.push('\n');
                        continue;
                    }
                    let Some(parsed) = parse_sse_frame(&std::mem::take(&mut frame)) else { continue };
                    let ends = matches!(parsed, Ok(TranscribeStreamEvent::Done(_))) || parsed.is_err();
                    saw_done |= matches!(parsed, Ok(TranscribeStreamEvent::Done(_)));
                    if tx.send(parsed).await.is_err() || ends {
                        return;
                    }
                }
            }
            if let Some(last) = lines.finish() {
                frame.push_str(&last);
            }
            if !frame.trim().is_empty() {
                if let Some(parsed) = parse_sse_frame(&frame) {
                    saw_done |= matches!(parsed, Ok(TranscribeStreamEvent::Done(_)));
                    let _ = tx.send(parsed).await;
                }
            }
            if !saw_done {
                let _ = tx.send(Err("whisper stream ended without done event".to_string())).await;
            }
        });
        Ok(rx)
    }

    /// `POST /api/ai/encode-text`: search queries in the image embedding
    /// space.
    pub async fn encode_text(&self, texts: &[String], timeout: Duration) -> Result<EncodedTexts, String> {
        let response = self
            .request(reqwest::Method::POST, "api/ai/encode-text")
            .json(&serde_json::json!({ "texts": texts }))
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| error.to_string())?;
        let value = Self::reply(response).await?;
        serde_json::from_value(value).map_err(|error| format!("unexpected reply: {error}"))
    }

    async fn post_form(&self, path: &str, form: reqwest::multipart::Form, timeout: Duration) -> Result<Value, String> {
        let response =
            self.request(reqwest::Method::POST, path).multipart(form).timeout(timeout).send().await.map_err(|error| error.to_string())?;
        Self::reply(response).await
    }

    async fn reply(response: reqwest::Response) -> Result<Value, String> {
        let status = response.status();
        if !status.is_success() {
            let detail = crate::http::read_error_body(response).await;
            return Err(if detail.trim().is_empty() { format!("HTTP {}", status.as_u16()) } else { format!("HTTP {}: {}", status.as_u16(), detail.trim()) });
        }
        crate::http::read_json_capped(response, crate::http::AI_RESPONSE_MAX_BYTES).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{get, post};

    /// The AI services' paths are written here only (and in the whisper
    /// and embedding services, which serve them): a caller that builds its own request
    /// is a second client again.
    #[test]
    fn the_ai_services_paths_are_written_here_only() {
        use crate::source_scan::{production_lines, rust_sources};
        const HOME: &[&str] = &["core/src/ai_service_client/", "core/src/whisper_service/mod.rs", "core/src/embedding_service/mod.rs"];
        let mut found = Vec::new();
        for (rel, file) in rust_sources() {
            if HOME.iter().any(|home| rel.starts_with(home)) {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            for (n, line) in production_lines(&text) {
                let code = line.split("//").next().unwrap_or_default();
                if code.contains("api/ai/") {
                    found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(found.is_empty(), "ask the AI services through common::ai_service_client:\n{}", found.join("\n"));
    }

    /// A service that answers each route with what it was sent: the parts'
    /// names and the options, as the ai-worker reads them.
    async fn echo_service() -> String {
        async fn batch(mut form: axum::extract::Multipart) -> axum::Json<Value> {
            let (mut images, mut options) = (0usize, Value::Null);
            while let Some(field) = form.next_field().await.unwrap() {
                match field.name() {
                    Some("images") => {
                        assert_eq!(field.file_name().map(str::to_string), Some(format!("image-{images}")));
                        images += 1;
                    }
                    Some("options") => options = serde_json::from_str(&field.text().await.unwrap()).unwrap(),
                    other => panic!("unexpected part {other:?}"),
                }
            }
            let results: Vec<Value> = (0..images).map(|index| serde_json::json!({ "index": index, "options": options })).collect();
            axum::Json(serde_json::json!({ "results": results }))
        }
        async fn ocr(axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>, mut form: axum::extract::Multipart) -> axum::Json<Value> {
            let field = form.next_field().await.unwrap().unwrap();
            assert_eq!((field.name(), field.file_name()), (Some("image"), Some("scan.png")));
            axum::Json(serde_json::json!({ "text": "hi", "device": query.get("device") }))
        }
        let app = axum::Router::new()
            .route("/api/ai/faces", post(batch))
            .route("/api/ai/embed", post(batch))
            .route("/api/ai/ocr", post(ocr))
            .route("/api/ai/status", get(|| async { axum::Json(serde_json::json!({ "status": "ok", "face": {} })) }))
            .route("/api/ai/unload", post(|| async { (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "busy") }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}/")
    }

    #[test]
    fn a_batch_is_cut_by_count_and_by_bytes() {
        assert!(batch_ranges(&[], 3, 10).is_empty());
        assert_eq!(batch_ranges(&[1; 7], 3, 100), vec![0..3, 3..6, 6..7]);
        assert_eq!(batch_ranges(&[6, 6, 6], 10, 10), vec![0..1, 1..2, 2..3]);
        // The first image of a request goes whatever its size.
        assert_eq!(batch_ranges(&[500, 1, 1], 10, 10), vec![0..1, 1..3]);
    }

    #[tokio::test]
    async fn a_long_batch_is_sent_in_pieces_and_joined_in_order() {
        let service = AiService::new(reqwest::Client::new(), &echo_service().await, None);
        let many = vec![ImageInput { bytes: b"x", frame_ms: Some(1) }; BATCH_MAX_IMAGES * 2 + 5];
        let results: Vec<Value> = service.faces(&many, Duration::from_secs(5)).await.unwrap();
        assert_eq!(results.len(), many.len());
        // The echo numbers the images of each request from 0.
        assert_eq!(results[BATCH_MAX_IMAGES]["index"], 0);
        assert_eq!(results[BATCH_MAX_IMAGES - 1]["index"], BATCH_MAX_IMAGES - 1);
    }

    #[tokio::test]
    async fn images_go_as_parts_in_order_with_their_frames() {
        let service = AiService::new(reqwest::Client::new(), &echo_service().await, None);
        let images = [ImageInput { bytes: b"a", frame_ms: Some(0) }, ImageInput { bytes: b"b", frame_ms: None }];
        let faces: Vec<Value> = service.faces(&images, Duration::from_secs(5)).await.unwrap();
        assert_eq!(faces[1]["index"], 1);
        assert_eq!(faces[0]["options"]["frame_ms"], serde_json::json!([0, null]));
        let embedded: Vec<Value> = service.embed(&images[..1], false, Duration::from_secs(5)).await.unwrap();
        assert_eq!(embedded[0]["options"]["include_perceptual_hash"], false);
        let ocr = service.ocr(b"png", "scan.png", "image/png", "cuda:1", Duration::from_secs(5)).await.unwrap();
        assert_eq!(ocr["device"], "cuda:1");
        assert_eq!(service.status(false, None, Duration::from_secs(5)).await.unwrap()["status"], "ok");
        assert!(service.reachable(Duration::from_secs(5)).await);
        let refused = service.unload(Duration::from_secs(5)).await.unwrap_err();
        assert!(refused.contains("500") && refused.contains("busy"), "{refused}");
    }
}
