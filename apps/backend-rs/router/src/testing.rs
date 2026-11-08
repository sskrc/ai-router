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
}

pub const WIDE_FILES: &str = r#"{"models": ["*"], "services": ["llm", "whisper", "tts", "image-gen", "ocr", "faces", "clip", "separation", "music", "upscale"], "max_class": "interactive", "concurrency": {"interactive": 50, "user_job": 50, "batch": 50}, "rate_per_minute": 100000, "files_bytes": 104857600, "files_ttl_seconds": 3600}"#;

impl Env {
    /// A router over the endpoint table `rows` (a JSON array).
    pub fn new(rows: Value) -> Self {
        Self::configured(rows, |_| {})
    }

    pub fn configured(rows: Value, configure: impl FnOnce(&mut Serving)) -> Self {
        Self::built(rows, Default::default(), Default::default(), configure)
    }

    /// A router whose turn API is held to `turns` (the operator's `[turns]`).
    pub fn with_turns(rows: Value, turns: crate::config::TurnsConfig) -> Self {
        Self::built(rows, turns, Default::default(), |_| {})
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

    /// A router whose harness is given what `[harness]` says.
    pub fn with_harness(rows: Value, harness: crate::config::HarnessConfig) -> Self {
        Self::built(rows, Default::default(), harness, |_| {})
    }

    fn built(rows: Value, turns: crate::config::TurnsConfig, harness: crate::config::HarnessConfig, configure: impl FnOnce(&mut Serving)) -> Self {
        let db = Db::open_in_memory();
        if rows.as_array().is_some_and(|rows| !rows.is_empty()) {
            crate::endpoints::replace(&db, &crate::endpoints::parse(&rows.to_string()).unwrap()).unwrap();
        }
        let mut serving = Serving::new(ai_router_core::http::Clients::new(None).unwrap().llm(), crate::windows::test_groups(), Default::default());
        configure(&mut serving);
        let mut state = AppState::testing(db.clone(), Arc::new(Liveness::default()), Arc::new(serving));
        state.turns = crate::turns::Turns::new(ai_router_core::http::Clients::new(None).unwrap(), turns, &harness, Vec::new());
        Self { app: api::router(state.clone()), state, db }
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
        let clients = ai_router_core::http::Clients::new(None).unwrap();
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

    /// Keep `bytes` for the token as an upload; the file's id.
    pub async fn upload(&self, token: &str, name: &str, bytes: &[u8]) -> String {
        let answer = self.post_form(token, "/v1/files", &[], &[Part::File("file", name, bytes)]).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        answer.json()["id"].as_str().unwrap().to_string()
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

/// What the code wrote to the log, every level, while this is held: on this
/// thread, where a `#[tokio::test]` runs its tasks (the handlers and the
/// servers made in the test). For a test that something is not in the log.
///
/// The subscriber is the process's (set once, by the first capture), and writes
/// an event into the buffer of the thread it happens on, if that thread is
/// capturing. A subscriber of this thread alone (`set_default`) would miss an
/// event whose place in the code was first reached by another test's thread:
/// with one scoped subscriber, tracing remembers such a place as never wanted.
pub struct Logs {
    written: Arc<parking_lot::Mutex<Vec<u8>>>,
}

thread_local! {
    static CAPTURED: std::cell::RefCell<Option<Arc<parking_lot::Mutex<Vec<u8>>>>> = const { std::cell::RefCell::new(None) };
}

/// Writes into the buffer of the thread it writes on, or nowhere.
struct LogWriter;

impl std::io::Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        CAPTURED.with(|captured| {
            if let Some(written) = captured.borrow().as_ref() {
                written.lock().extend_from_slice(bytes);
            }
        });
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Logs {
    pub fn capture() -> Self {
        static INSTALLED: std::sync::Once = std::sync::Once::new();
        INSTALLED.call_once(|| {
            let subscriber = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(|| LogWriter).finish();
            tracing::subscriber::set_global_default(subscriber).expect("no other test sets the process's subscriber");
        });
        let written = Arc::new(parking_lot::Mutex::new(Vec::new()));
        CAPTURED.with(|captured| *captured.borrow_mut() = Some(written.clone()));
        Self { written }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.written.lock()).to_string()
    }
}

impl Drop for Logs {
    fn drop(&mut self) {
        CAPTURED.with(|captured| *captured.borrow_mut() = None);
    }
}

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
            .route("/api/ai/transcribe", post(transcribe))
            .route("/api/ai/ocr", post(ocr))
            .route("/api/ai/faces", post(faces))
            .route("/api/ai/embed", post(embed))
            .route("/api/ai/encode-text", post(encode_text))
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
    while let Ok(Some(field)) = form.next_field().await {
        if field.name() == Some("file") {
            let name = field.file_name().unwrap_or_default().to_string();
            let bytes = field.bytes().await.unwrap();
            seen.files.lock().push((name, bytes.len()));
        }
    }
    let gate = seen.gate.lock().clone();
    if let Some(gate) = gate {
        gate.acquire().await.unwrap().forget();
    }
    Json(json!({
        "text": "こんにちは 世界", "language": "ja", "provider": "fake", "model": "fake-model", "device": "cpu",
        "chunks": [{"text": "こんにちは", "start": 0.0, "end": 1.5}, {"text": "世界", "start": 1.5, "end": 3725.25}],
        "warnings": []
    }))
    .into_response()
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
    crate::search::Search::of(&crate::config::SearchConfig { searxng_url: Some(url.to_string()), timeout_seconds: 5 }, ai_router_core::http::Clients::new(None).unwrap().support)
}
