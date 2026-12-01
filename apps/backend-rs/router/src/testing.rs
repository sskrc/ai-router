//! What the tests of the HTTP endpoints share: a router over an in-memory
//! database and a table, tokens made with a policy, and requests (JSON,
//! multipart, plain) with the answer read back.

use crate::api::{self, AppState};
use crate::completion::Serving;
use crate::db::Db;
use crate::liveness::{Liveness, Reach};
use crate::policy::Policy;
use crate::tokens;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::Router;
use serde_json::Value;
use std::sync::Arc;
use tower::ServiceExt;

pub struct Env {
    pub app: Router,
    pub state: AppState,
    pub db: Db,
}

/// What a request carries as a part of a multipart body.
pub enum Part<'a> {
    Text(&'a str, &'a str),
    /// The field's name, the file's name and its bytes.
    File(&'a str, &'a str, &'a [u8]),
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|error| panic!("{error}: {}", self.text()))
    }

    /// The `code` of an error answer.
    pub fn code(&self) -> String {
        self.json()["error"]["code"].as_str().unwrap_or_default().to_string()
    }

    pub fn header(&self, name: &str) -> Option<String> {
        self.headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_string)
    }

    /// The answer of `POST /v1/jobs` read as it ends: its parts, in order.
    pub fn job(&self) -> JobAnswer {
        let content_type = self.header("content-type").unwrap_or_default();
        let boundary = content_type.split("boundary=").nth(1).unwrap_or_else(|| panic!("not a job's answer ({}): {}", self.status, self.text())).to_string();
        JobAnswer::read(&boundary, &self.body)
    }
}

/// One part of a job's answer: the headers (lower case) and the body.
#[derive(Debug, Clone)]
pub struct MixedPart {
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl MixedPart {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(field, _)| field == name).map(|(_, value)| value.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// What a job's answer said, whole.
#[derive(Debug)]
pub struct JobAnswer {
    pub parts: Vec<MixedPart>,
}

impl JobAnswer {
    fn read(boundary: &str, body: &[u8]) -> Self {
        let delimiter = format!("\r\n--{boundary}");
        let text = [b"\r\n".as_slice(), body].concat();
        let mut parts = Vec::new();
        let mut at = 0;
        while let Some(found) = find(&text[at..], delimiter.as_bytes()) {
            let start = at + found + delimiter.len();
            if text[start..].starts_with(b"--") {
                break;
            }
            let rest = &text[start + 2..];
            let head_end = find(rest, b"\r\n\r\n").expect("a part's head ends");
            let headers = String::from_utf8_lossy(&rest[..head_end])
                .split("\r\n")
                .filter_map(|line| line.split_once(':'))
                .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
                .collect();
            let body_start = head_end + 4;
            let end = find(&rest[body_start..], delimiter.as_bytes()).expect("a part's body ends");
            parts.push(MixedPart { headers, body: rest[body_start..body_start + end].to_vec() });
            at = start + 2 + body_start + end;
        }
        Self { parts }
    }

    /// The events (the JSON parts), in order.
    pub fn events(&self) -> Vec<Value> {
        self.parts.iter().filter(|part| part.header("content-disposition").is_none()).map(MixedPart::json).collect()
    }

    /// The files the job made, in order.
    pub fn files(&self) -> Vec<&MixedPart> {
        self.parts.iter().filter(|part| part.header("content-disposition").is_some()).collect()
    }

    /// The names of the files.
    pub fn names(&self) -> Vec<String> {
        self.files().iter().map(|part| serde_json::from_str::<Value>(part.header("x-ai-output-meta").unwrap_or("{}")).unwrap_or_default()["name"].as_str().unwrap_or_default().to_string()).collect()
    }

    /// What the job came to, in the shape a caller of the old record read: `state` (`done`, `failed`, or `cut` when the
    /// answer ended before either), `error.code`, the `outputs` (name, mime type, bytes) and the `warnings`.
    pub fn record(&self) -> Value {
        let last = self.last();
        let state = match last["type"].as_str() {
            Some("done") => "done",
            Some("failed") => "failed",
            _ => "cut",
        };
        let outputs: Vec<Value> = self.files().iter().map(|part| serde_json::from_str(part.header("x-ai-output-meta").unwrap_or("{}")).unwrap_or(Value::Null)).collect();
        serde_json::json!({"state": state, "error": last.get("error").cloned().unwrap_or(Value::Null), "outputs": outputs, "warnings": self.warnings()})
    }

    /// The last event: `done` or `failed`.
    pub fn last(&self) -> Value {
        self.events().pop().unwrap_or(Value::Null)
    }

    pub fn is_done(&self) -> bool {
        self.last()["type"] == "done"
    }

    /// The code the job failed with, if it failed.
    pub fn failure(&self) -> Option<String> {
        let last = self.last();
        (last["type"] == "failed").then(|| last["error"]["code"].as_str().unwrap_or_default().to_string())
    }

    pub fn warnings(&self) -> Vec<String> {
        self.last()["warnings"].as_array().map(|list| list.iter().filter_map(|code| code.as_str().map(str::to_string)).collect()).unwrap_or_default()
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

pub const WIDE_FILES: &str = r#"{"models": ["*"], "services": ["llm", "whisper", "tts", "image-gen", "video-gen", "mesh-gen", "ocr", "faces", "clip", "separation", "music", "upscale", "background-removal"], "max_class": "interactive", "concurrency": {"interactive": 50, "user_job": 50, "batch": 50}, "rate_per_minute": 100000, "jobs": true, "memo": true}"#;

impl Env {
    /// A router over the endpoint table `rows` (a JSON array).
    pub fn new(rows: Value) -> Self {
        Self::configured(rows, |_| {})
    }

    pub fn configured(rows: Value, configure: impl FnOnce(&mut Serving)) -> Self {
        let db = Db::open_in_memory();
        if rows.as_array().is_some_and(|rows| !rows.is_empty()) {
            crate::endpoints::replace(&db, &crate::endpoints::parse(&rows.to_string()).unwrap()).unwrap();
        }
        let mut serving = Serving::new(ai_router_core::http::Clients::new().unwrap().llm(), crate::windows::test_groups(), Default::default());
        configure(&mut serving);
        let state = AppState::testing(db.clone(), Arc::new(Liveness::default()), Arc::new(serving));
        Self { app: api::router(state.clone()), state, db }
    }

    /// A router over the endpoint table `rows` whose file store is held to
    /// `files` (the operator's `[files]`).
    pub fn with_files(rows: Value, files: crate::config::FilesConfig) -> Self {
        let mut env = Self::new(rows);
        let root = std::env::temp_dir().join(format!("ai-router-files-{}", uuid::Uuid::new_v4()));
        env.state.files = crate::files::FileStore::new(env.db.clone(), root, files);
        env.app = api::router(env.state.clone());
        env
    }

    /// A token with `policy`, its secret.
    pub fn token(&self, name: &str, policy: &str) -> String {
        tokens::create(&self.db, name, Policy::parse(policy).unwrap()).unwrap().1.expose().to_string()
    }

    /// What the round learns of the engines of the table: every row found up, each
    /// asked what it can do (`engine_info::warm`).
    pub async fn learn(&self) {
        let rows = crate::endpoints::load(&self.db).unwrap();
        let register = crate::engine_info::warm(&self.probes(), &rows, |_| Reach::Up, crate::util::now_ms()).await;
        self.state.liveness.learned(register);
    }

    /// What the round hears of the LLM rows' servers: each row's server found
    /// as `reach` says of the row (by its id; rows on one server are to say the
    /// same), and those up asked what their models are (`row_facts::warm`),
    /// through the calls' catalog as the server's round asks them.
    pub async fn hear(&self, reach: impl Fn(&str) -> Reach) {
        let rows = crate::endpoints::load(&self.db).unwrap();
        for row in rows.iter().filter(|row| row.is_llm()) {
            self.found(&row.service, &row.url, reach(row.id.as_deref().unwrap_or_default()));
        }
        let register = crate::row_facts::warm(&self.probes(), &rows, |row| reach(&row.id), &self.state.liveness.row_facts()).await;
        self.state.liveness.heard(register);
    }

    /// The clients a round of this router uses.
    fn probes(&self) -> crate::liveness::Probes {
        let clients = ai_router_core::http::Clients::new().unwrap();
        crate::liveness::Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: self.state.serving.catalog.clone(), search: None }
    }

    /// The round's finding for a row of the table.
    pub fn found(&self, service: &str, url: &str, reach: Reach) {
        self.state.liveness.found(service, url, reach);
    }

    pub async fn send(&self, token: &str, method: &str, path: &str, headers: &[(&str, &str)], content_type: Option<&str>, body: Vec<u8>) -> Answer {
        let mut request = Request::builder().method(method).uri(path).header("authorization", format!("Bearer {token}"));
        if let Some(content_type) = content_type {
            request = request.header("content-type", content_type);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self.app.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, 1 << 28).await.unwrap();
        Answer { status: parts.status, headers: parts.headers, body: bytes.to_vec() }
    }

    pub async fn get(&self, token: &str, path: &str) -> Answer {
        self.send(token, "GET", path, &[], None, Vec::new()).await
    }

    pub async fn delete(&self, token: &str, path: &str) -> Answer {
        self.send(token, "DELETE", path, &[], None, Vec::new()).await
    }

    pub async fn post_json(&self, token: &str, path: &str, headers: &[(&str, &str)], body: Value) -> Answer {
        self.send(token, "POST", path, headers, Some("application/json"), body.to_string().into_bytes()).await
    }

    pub async fn post_form(&self, token: &str, path: &str, headers: &[(&str, &str)], parts: &[Part<'_>]) -> Answer {
        let boundary = "----airouter-test-boundary";
        let mut body: Vec<u8> = Vec::new();
        for part in parts {
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            match part {
                Part::Text(name, value) => {
                    body.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
                }
                Part::File(name, file, bytes) => {
                    body.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{file}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
                    body.extend_from_slice(bytes);
                    body.extend_from_slice(b"\r\n");
                }
            }
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        self.send(token, "POST", path, headers, Some(&format!("multipart/form-data; boundary={boundary}")), body).await
    }

    /// `POST /v1/jobs`: the `spec` and the one input file, if there is one. The answer is read to its end.
    pub async fn job(&self, token: &str, spec: Value, input: Option<(&str, &[u8])>) -> Answer {
        self.job_with(token, &[], spec, input).await
    }

    pub async fn job_with(&self, token: &str, headers: &[(&str, &str)], spec: Value, input: Option<(&str, &[u8])>) -> Answer {
        let spec = spec.to_string();
        let mut parts = vec![Part::Text("spec", &spec)];
        if let Some((name, bytes)) = input {
            parts.push(Part::File("input", name, bytes));
        }
        self.post_form(token, "/v1/jobs", headers, &parts).await
    }

    /// A job's answer that was handed back as it streams (`job_stream`), read to its end.
    pub async fn finish(response: axum::response::Response) -> Answer {
        let (parts, body) = response.into_parts();
        Answer { status: parts.status, headers: parts.headers, body: axum::body::to_bytes(body, 1 << 28).await.unwrap().to_vec() }
    }

    /// `POST /v1/jobs` whose answer is handed back as it streams (the caller may drop it: the
    /// caller going away).
    pub async fn job_stream(&self, token: &str, spec: Value, input: Option<(&str, &[u8])>) -> axum::response::Response {
        let boundary = "----airouter-test-boundary";
        let mut body: Vec<u8> = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"spec\"\r\n\r\n{spec}\r\n").into_bytes();
        if let Some((name, bytes)) = input {
            body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"input\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        let request = Request::builder()
            .method("POST")
            .uri("/v1/jobs")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", format!("multipart/form-data; boundary={boundary}"))
            .body(Body::from(body))
            .unwrap();
        self.app.clone().oneshot(request).await.unwrap()
    }
}

/// A body handed to the server as it comes: `pieces` of it, then nothing more
/// (`hang`: the request stays open), counting what the server has taken.
pub fn trickle(pieces: Vec<Vec<u8>>, taken: Arc<std::sync::atomic::AtomicUsize>, hang: bool) -> Body {
    let stream = futures::stream::iter(pieces.into_iter().map(move |piece| {
        taken.fetch_add(piece.len(), std::sync::atomic::Ordering::SeqCst);
        Ok::<_, std::io::Error>(axum::body::Bytes::from(piece))
    }));
    if hang {
        Body::from_stream(futures::StreamExt::chain(stream, futures::stream::pending()))
    } else {
        Body::from_stream(stream)
    }
}

/// `POST path` of `body` (a multipart body with the boundary `b`, as
/// [`form`] makes one), as the body comes.
pub async fn post_multipart(app: Router, token: &str, path: &str, body: Body) -> Answer {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "multipart/form-data; boundary=b")
        .body(body)
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    Answer { status: parts.status, headers: parts.headers, body: axum::body::to_bytes(body, 1 << 20).await.unwrap().to_vec() }
}

/// The parts of a multipart body with the boundary `b`: a file part `field`
/// named `name` of `bytes`, after the text parts `texts`.
pub fn form(texts: &[(&str, &[u8])], field: &str, name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    for (text, value) in texts {
        body.extend_from_slice(format!("--b\r\nContent-Disposition: form-data; name=\"{text}\"\r\n\r\n").as_bytes());
        body.extend_from_slice(value);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--b\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--b--\r\n");
    body
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.state.files.root());
    }
}

// ------------------------------------------------------------ the log

/// What the code wrote to the log (see `ai_router_core::test_logs`).
pub use ai_router_core::test_logs::Logs;

// ------------------------------------------------------------ the AI worker

use axum::extract::{Multipart, Query, State as AxumState};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::json;
use std::collections::HashMap;
use tokio::sync::Semaphore;

/// What the fake worker was sent, and what it is made to do.
#[derive(Default)]
pub struct Seen {
    /// Requests by route name.
    pub requests: Mutex<HashMap<&'static str, usize>>,
    /// The file names and sizes the transcription was sent.
    pub files: Mutex<Vec<(String, usize)>>,
    /// The `device` of each OCR call.
    pub devices: Mutex<Vec<String>>,
    /// The sizes of the images of each batch call.
    pub batches: Mutex<Vec<Vec<usize>>>,
    /// The options of each batch call.
    pub options: Mutex<Vec<Value>>,
    /// Non-file fields sent to `/api/ai/transcribe` (`language`, `prompt`, `stream`).
    pub transcribe_fields: Mutex<Vec<HashMap<String, String>>>,
    /// Optional `(avg_logprob, no_speech_prob)` attached to mock transcribe chunks.
    pub transcribe_probs: Mutex<Option<(f64, f64)>>,
    pub texts: Mutex<Vec<Vec<String>>>,
    /// While it has no permit, a transcription is held after it is noted.
    pub gate: Mutex<Option<Arc<Semaphore>>>,
    /// A status the routes answer with instead of their work.
    pub refuse: Mutex<Option<u16>>,
}

/// A worker of the whisper service, the OCR, the faces and the CLIP routes,
/// which answers each as the real one does in shape.
pub struct Worker {
    pub url: String,
    pub seen: Arc<Seen>,
}

impl Worker {
    pub fn count(&self, route: &str) -> usize {
        self.seen.requests.lock().get(route).copied().unwrap_or(0)
    }

    /// Hold every transcription until `release` is given permits.
    pub fn gate(&self) -> Arc<Semaphore> {
        let gate = Arc::new(Semaphore::new(0));
        *self.seen.gate.lock() = Some(gate.clone());
        gate
    }

    pub async fn start() -> Self {
        let seen = Arc::new(Seen::default());
        let app = axum::Router::new()
            .route("/api/ai/status", get(|| async { Json(json!({"status": "ok"})) }))
            .route("/api/ai/load", post(|AxumState(seen): AxumState<Arc<Seen>>| async move { *seen.requests.lock().entry("load").or_default() += 1; Json(json!({"status": "ok"})) }))
            .route("/api/ai/unload", post(|AxumState(seen): AxumState<Arc<Seen>>| async move { *seen.requests.lock().entry("unload").or_default() += 1; Json(json!({"status": "ok"})) }))
            .route("/api/ai/transcribe", post(transcribe))
            .route("/api/ai/ocr", post(ocr))
            .route("/api/ai/faces", post(faces))
            .route("/api/ai/embed", post(embed))
            .route("/api/ai/encode-text", post(encode_text))
            .route("/api/ai/background-removal", get(background_removal))
            .route("/api/ai/remove-background", post(remove_background))
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { url: format!("http://{address}"), seen }
    }
}

fn note(seen: &Seen, route: &'static str) -> Option<axum::response::Response> {
    *seen.requests.lock().entry(route).or_default() += 1;
    seen.refuse.lock().map(|status| (axum::http::StatusCode::from_u16(status).unwrap(), "refused").into_response())
}

async fn transcribe(AxumState(seen): AxumState<Arc<Seen>>, mut form: Multipart) -> axum::response::Response {
    if let Some(refused) = note(&seen, "transcribe") {
        return refused;
    }
    let mut fields = HashMap::new();
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("file") => {
                let name = field.file_name().unwrap_or_default().to_string();
                let bytes = field.bytes().await.unwrap();
                seen.files.lock().push((name, bytes.len()));
            }
            Some(other) => {
                let key = other.to_string();
                let val = field.text().await.unwrap_or_default();
                fields.insert(key, val);
            }
            None => {}
        }
    }
    let is_stream = fields.get("stream").map(String::as_str) == Some("true");
    seen.transcribe_fields.lock().push(fields);
    let gate = seen.gate.lock().clone();
    // A stream answers its head at once and waits at the gate before its events, so a test can
    // hold a call that the router has already answered.
    if let (Some(gate), false) = (&gate, is_stream) {
        gate.acquire().await.unwrap().forget();
    }
    let probs = *seen.transcribe_probs.lock();
    let make_chunk = |text: &str, start: f64, end: f64| {
        let mut c = json!({"text": text, "start": start, "end": end});
        if let Some((avg_logprob, no_speech_prob)) = probs {
            c["avg_logprob"] = json!(avg_logprob);
            c["no_speech_prob"] = json!(no_speech_prob);
        }
        c
    };
    let result = json!({
        "text": "こんにちは 世界", "language": "ja", "provider": "fake", "model": "fake-model", "device": "cpu",
        "chunks": [make_chunk("こんにちは", 0.0, 1.5), make_chunk("世界", 1.5, 3725.25)],
        "warnings": []
    });
    if is_stream {
        let mut body = String::new();
        for chunk in result["chunks"].as_array().unwrap() {
            let delta = json!({"type": "delta", "delta": chunk["text"], "chunk": chunk});
            body.push_str(&format!("event: delta\ndata: {delta}\n\n"));
        }
        let done = json!({"type": "done", "result": result});
        body.push_str(&format!("event: done\ndata: {done}\n\n"));
        let events = futures::stream::once(async move {
            if let Some(gate) = gate {
                gate.acquire().await.unwrap().forget();
            }
            Ok::<_, std::convert::Infallible>(body)
        });
        return ([(axum::http::header::CONTENT_TYPE, "text/event-stream")], axum::body::Body::from_stream(events)).into_response();
    }
    Json(result).into_response()
}

async fn ocr(AxumState(seen): AxumState<Arc<Seen>>, Query(query): Query<HashMap<String, String>>, mut form: Multipart) -> axum::response::Response {
    if let Some(refused) = note(&seen, "ocr") {
        return refused;
    }
    seen.devices.lock().push(query.get("device").cloned().unwrap_or_default());
    let mut size = 0;
    while let Ok(Some(field)) = form.next_field().await {
        if field.name() == Some("image") {
            size = field.bytes().await.unwrap().len();
        }
    }
    Json(json!({"text": format!("{size} bytes of text"), "layout": {}, "coordinate_space": "normalized", "image_size": {"width": 8, "height": 8}, "provider": "fake", "device": "cpu", "warnings": []})).into_response()
}

/// The images of a batch and its options.
async fn batch_of(seen: &Seen, mut form: Multipart) -> usize {
    let (mut sizes, mut options) = (Vec::new(), Value::Null);
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("images") => sizes.push(field.bytes().await.unwrap().len()),
            Some("options") => options = serde_json::from_str(&field.text().await.unwrap()).unwrap(),
            _ => {}
        }
    }
    let count = sizes.len();
    seen.batches.lock().push(sizes);
    seen.options.lock().push(options);
    count
}

async fn faces(AxumState(seen): AxumState<Arc<Seen>>, form: Multipart) -> axum::response::Response {
    if let Some(refused) = note(&seen, "faces") {
        return refused;
    }
    let count = batch_of(&seen, form).await;
    Json(json!({"results": (0..count).map(|index| json!({"faces": [{"index": index}]})).collect::<Vec<_>>()})).into_response()
}

async fn embed(AxumState(seen): AxumState<Arc<Seen>>, form: Multipart) -> axum::response::Response {
    if let Some(refused) = note(&seen, "embed") {
        return refused;
    }
    let count = batch_of(&seen, form).await;
    Json(json!({"results": (0..count).map(|index| json!({"embedding": [index as f32, 0.5]})).collect::<Vec<_>>()})).into_response()
}

/// What the background remover takes: two models, at most 36 megapixels.
async fn background_removal() -> Json<Value> {
    Json(json!({"models": [{"id": "general", "label": "BiRefNet general", "description": "objects"}, {"id": "matting", "label": "BiRefNet matting"}, {"id": "bad id!"}], "max_pixels": 36_000_000}))
}

/// A picture's background taken away: a PNG of 2x2, and the picture's size and the options noted
/// (`batches` and `options`, as a batch's are).
async fn remove_background(AxumState(seen): AxumState<Arc<Seen>>, form: Multipart) -> axum::response::Response {
    if let Some(refused) = note(&seen, "remove-background") {
        return refused;
    }
    let mut form = form;
    let (mut sizes, mut options) = (Vec::new(), Value::Null);
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("image") => sizes.push(field.bytes().await.unwrap().len()),
            Some("options") => options = serde_json::from_str(&field.text().await.unwrap()).unwrap(),
            _ => {}
        }
    }
    seen.batches.lock().push(sizes);
    seen.options.lock().push(options);
    ([(axum::http::header::CONTENT_TYPE, "image/png")], ai_router_core::ai_service_client::mock::png_bytes(2, 2)).into_response()
}

async fn encode_text(AxumState(seen): AxumState<Arc<Seen>>, Json(body): Json<Value>) -> axum::response::Response {
    if let Some(refused) = note(&seen, "encode") {
        return refused;
    }
    let texts: Vec<String> = body["texts"].as_array().unwrap().iter().map(|text| text.as_str().unwrap().to_string()).collect();
    seen.texts.lock().push(texts.clone());
    Json(json!({"model": "clip-fake", "vectors": texts.iter().map(|text| Some(vec![text.chars().count() as f32, 1.0])).collect::<Vec<_>>()})).into_response()
}

// ------------------------------------------------------------ the SearXNG

/// What the fake SearXNG was asked, and what it is made to answer.
#[derive(Default)]
pub struct SearxngSeen {
    /// The query of each `/search`, in order.
    pub searches: Mutex<Vec<HashMap<String, String>>>,
    /// The paths asked that are not SearXNG's: an address of a result, which the router must not go to.
    pub elsewhere: Mutex<Vec<String>>,
    /// The answer of each page, the first first; a page past them has no results.
    pub pages: Mutex<Vec<Value>>,
    /// A status and a body that `/search` answers instead, from the page `refuse_from` on (1 if 0).
    pub refuse: Mutex<Option<(u16, String)>>,
    pub refuse_from: Mutex<usize>,
    /// While it has no permit, a search is held after it is noted.
    pub gate: Mutex<Option<Arc<Semaphore>>>,
}

/// A SearXNG: `/search` (as `format=json` answers), `/healthz`, and every other
/// path noted.
pub struct Searxng {
    pub url: String,
    pub seen: Arc<SearxngSeen>,
}

impl Searxng {
    pub async fn start() -> Self {
        let seen = Arc::new(SearxngSeen::default());
        let app = axum::Router::new().route("/search", get(searxng_page)).route("/healthz", get(|| async { "OK" })).fallback(searxng_elsewhere).with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { url: format!("http://{address}"), seen }
    }

    pub fn answers(&self, pages: Vec<Value>) {
        *self.seen.pages.lock() = pages;
    }

    pub fn refuses(&self, status: u16, body: &str, from_page: usize) {
        *self.seen.refuse.lock() = Some((status, body.to_string()));
        *self.seen.refuse_from.lock() = from_page;
    }

    pub fn asked(&self) -> Vec<HashMap<String, String>> {
        self.seen.searches.lock().clone()
    }

    /// Hold every search until the returned semaphore is given permits.
    pub fn gate(&self) -> Arc<Semaphore> {
        let gate = Arc::new(Semaphore::new(0));
        *self.seen.gate.lock() = Some(gate.clone());
        gate
    }
}

async fn searxng_page(AxumState(seen): AxumState<Arc<SearxngSeen>>, Query(query): Query<HashMap<String, String>>) -> axum::response::Response {
    seen.searches.lock().push(query.clone());
    let gate = seen.gate.lock().clone();
    if let Some(gate) = gate {
        gate.acquire().await.unwrap().forget();
    }
    let page: usize = query.get("pageno").and_then(|page| page.parse().ok()).unwrap_or(1);
    let refused = seen.refuse.lock().clone().filter(|_| page >= (*seen.refuse_from.lock()).max(1));
    if let Some((status, body)) = refused {
        return (StatusCode::from_u16(status).unwrap(), body).into_response();
    }
    let answer = seen.pages.lock().get(page - 1).cloned().unwrap_or_else(|| json!({"results": []}));
    Json(answer).into_response()
}

async fn searxng_elsewhere(AxumState(seen): AxumState<Arc<SearxngSeen>>, uri: axum::http::Uri) -> &'static str {
    seen.elsewhere.lock().push(uri.to_string());
    "a page"
}

/// The search of a machine whose SearXNG is at `url`.
pub fn search_at(url: &str) -> Option<crate::search::Search> {
    crate::search::Search::of(&crate::config::SearchConfig { searxng_url: Some(url.to_string()), timeout_seconds: 5 }, ai_router_core::http::Clients::new().unwrap().support)
}
