//! An engine that speaks the heavy AI services' protocols
//! (docs/ai-service-protocols.md), for the tests only: the backend's side of
//! speech, separation and generation is tried against it, as no engine for
//! image or music generation is part of this repository
//! (chat-features-2026-10-22.md S).
//!
//! It serves every family at once (the routes do not overlap: `generate`
//! tells an image job from a music job by its fields), and a test turns its
//! misbehaviours on with [`MockEngine::set`].

use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What the engine does wrong, or how long it takes.
#[derive(Debug, Clone)]
pub struct Behavior {
    /// How many answers a job is running for before it is done.
    pub polls_to_finish: u32,
    /// Jobs fail instead of finishing.
    pub fail_jobs: bool,
    /// Speech and outputs say they are one kind and are bytes of another.
    pub wrong_magic: bool,
    /// An output's body goes on past what the job said it is.
    pub longer_than_said: bool,
    /// A job's answer carries an id outside the protocol.
    pub bad_job_id: bool,
}

impl Default for Behavior {
    fn default() -> Self {
        Self { polls_to_finish: 2, fail_jobs: false, wrong_magic: false, longer_than_said: false, bad_job_id: false }
    }
}

struct Job {
    polls: u32,
    /// (name, content type, bytes), made when the job is.
    outputs: Vec<(String, &'static str, Vec<u8>)>,
}

#[derive(Default)]
struct Engine {
    key: Option<String>,
    behavior: Mutex<Behavior>,
    jobs: Mutex<HashMap<String, Job>>,
    deleted: Mutex<HashSet<String>>,
    /// Requests by route name.
    requests: Mutex<HashMap<&'static str, usize>>,
    /// The last JSON body of each route.
    bodies: Mutex<HashMap<&'static str, Value>>,
    /// The last audio a route was sent (a separation's WAV).
    audios: Mutex<HashMap<&'static str, Vec<u8>>>,
}

/// A running mock engine.
pub struct MockEngine {
    /// Its base URL (a row's `url`).
    pub url: String,
    engine: Arc<Engine>,
}

impl MockEngine {
    /// An engine that takes any request.
    pub async fn start() -> Self {
        Self::serve(None).await
    }

    /// An engine that refuses a request without `key` as its bearer, as an
    /// AI node's gateway does.
    pub async fn start_with_key(key: &str) -> Self {
        Self::serve(Some(key.to_string())).await
    }

    async fn serve(key: Option<String>) -> Self {
        let engine = Arc::new(Engine { key, ..Engine::default() });
        let app = axum::Router::new()
            .route("/api/ai/status", get(status))
            .route("/api/ai/load", post(|State(engine): State<Arc<Engine>>, headers: HeaderMap| async move { simple(&engine, &headers, "load") }))
            .route("/api/ai/unload", post(unload))
            .route("/api/ai/about", get(about))
            .route("/api/ai/voices", get(voices))
            .route("/api/ai/speech", post(speech))
            .route("/api/ai/models", get(models))
            .route("/api/ai/separate", post(separate))
            .route("/api/ai/generate", post(generate))
            .route("/api/ai/jobs/:id", get(job).delete(delete_job))
            .route("/api/ai/jobs/:id/outputs/:index", get(output))
            // A WAV of a recording is more than axum's default of 2 MB.
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(engine.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock engine");
        let address = listener.local_addr().expect("the mock engine's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url: format!("http://{address}"), engine }
    }

    /// The AI client the backend uses.
    pub fn client(&self) -> reqwest::Client {
        crate::http::Clients::new(None).expect("the AI client").ai
    }

    /// The key a row of this engine is given.
    pub fn key(&self) -> Option<&str> {
        self.engine.key.as_deref()
    }

    pub fn set(&self, behavior: Behavior) {
        *self.engine.behavior.lock() = behavior;
    }

    /// How many requests reached the route `name` (`speech`, `generate`, ...).
    pub fn requests(&self, name: &str) -> usize {
        self.engine.requests.lock().get(name).copied().unwrap_or(0)
    }

    /// The last JSON body (or a separation's options) sent to `name`.
    pub fn last_body(&self, name: &str) -> Option<Value> {
        self.engine.bodies.lock().get(name).cloned()
    }

    /// The audio the route `name` was last sent.
    pub fn last_audio(&self, name: &str) -> Option<Vec<u8>> {
        self.engine.audios.lock().get(name).cloned()
    }

    /// Whether the job `id` was deleted.
    pub fn deleted(&self, id: &str) -> bool {
        self.engine.deleted.lock().contains(id)
    }

    /// The jobs it still has.
    pub fn jobs(&self) -> usize {
        self.engine.jobs.lock().len()
    }
}

/// A PCM WAV of `samples` silent 16-bit mono samples at 24 kHz.
pub fn wav_bytes(samples: u32) -> Vec<u8> {
    let data = samples * 2;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&24_000u32.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav.resize(44 + data as usize, 0);
    wav
}

/// A grey `width` × `height` RGB PNG (its pixels stored, not compressed).
pub fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    }
    let mut raw = Vec::new();
    for _ in 0..height {
        raw.push(0);
        raw.extend(std::iter::repeat_n(0x80u8, width as usize * 3));
    }
    // zlib with stored deflate blocks of at most 65535 bytes.
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (index, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(index + 1 == blocks.len()));
        let length = block.len() as u16;
        zlib.extend_from_slice(&length.to_le_bytes());
        zlib.extend_from_slice(&(!length).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": { "code": code, "message": message } }))).into_response()
}

/// The key checked and the request counted; a refusal when the key is
/// wrong.
fn admit(engine: &Engine, headers: &HeaderMap, route: &'static str) -> Result<(), Response> {
    if let Some(key) = &engine.key {
        if headers.get(axum::http::header::AUTHORIZATION).and_then(|value| value.to_str().ok()) != Some(format!("Bearer {key}").as_str()) {
            return Err(refuse(StatusCode::UNAUTHORIZED, "unauthorized", "no key"));
        }
    }
    *engine.requests.lock().entry(route).or_default() += 1;
    Ok(())
}

fn simple(engine: &Engine, headers: &HeaderMap, route: &'static str) -> Response {
    match admit(engine, headers, route) {
        Ok(()) => Json(json!({ "status": "ok" })).into_response(),
        Err(refused) => refused,
    }
}

fn busy(engine: &Engine) -> bool {
    let polls_to_finish = engine.behavior.lock().polls_to_finish;
    engine.jobs.lock().values().any(|job| job.polls < polls_to_finish)
}

async fn status(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "status") {
        return refused;
    }
    Json(json!({ "status": "ok", "loaded": true, "busy": busy(&engine) })).into_response()
}

async fn unload(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "unload") {
        return refused;
    }
    if busy(&engine) {
        return refuse(StatusCode::CONFLICT, "busy", "a job is running");
    }
    Json(json!({ "status": "ok" })).into_response()
}

async fn about(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "about") {
        return refused;
    }
    Json(json!({
        "engine": "mock",
        "version": "1",
        "license": "MIT",
        "credits": [{ "text": "Mock voices, after nobody in particular", "url": "javascript:alert(1)" }],
    }))
    .into_response()
}

async fn voices(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "voices") {
        return refused;
    }
    Json(json!({ "voices": [
        { "id": "jf_alpha", "name": "Alpha", "lang": "ja" },
        { "id": "af_heart", "name": "Heart", "lang": "en" },
        { "id": "../escape", "name": "Outside the protocol", "lang": "ja" },
    ] }))
    .into_response()
}

fn audio(engine: &Engine, bytes: Vec<u8>) -> Vec<u8> {
    if engine.behavior.lock().wrong_magic {
        b"ID3not a wav at all".to_vec()
    } else {
        bytes
    }
}

async fn speech(State(engine): State<Arc<Engine>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "speech") {
        return refused;
    }
    engine.bodies.lock().insert("speech", body.clone());
    if !matches!(body["voice"].as_str(), Some("jf_alpha" | "af_heart")) {
        return refuse(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", "unknown voice");
    }
    let samples = body["text"].as_str().map_or(0, |text| text.chars().count() as u32 * 2_400);
    ([("content-type", "audio/wav")], audio(&engine, wav_bytes(samples))).into_response()
}

async fn models(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "models") {
        return refused;
    }
    Json(json!({ "models": [
        { "id": "two-stems", "label": "Two stems", "stems": ["vocals", "instrumental"] },
        { "id": "four-stems", "label": "Four stems", "stems": ["vocals", "drums", "bass", "other"] },
    ] }))
    .into_response()
}

fn new_job(engine: &Engine, outputs: Vec<(String, &'static str, Vec<u8>)>) -> Response {
    let id = uuid::Uuid::new_v4().simple().to_string();
    engine.jobs.lock().insert(id.clone(), Job { polls: 0, outputs });
    (StatusCode::ACCEPTED, Json(json!({ "job": { "id": id, "state": "queued", "progress": null, "outputs": [] } }))).into_response()
}

async fn separate(State(engine): State<Arc<Engine>>, headers: HeaderMap, mut form: Multipart) -> Response {
    if let Err(refused) = admit(&engine, &headers, "separate") {
        return refused;
    }
    let (mut options, mut input) = (Value::Null, Vec::new());
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("options") => options = serde_json::from_str(&field.text().await.unwrap_or_default()).unwrap_or(Value::Null),
            Some("audio") => input = field.bytes().await.map(|bytes| bytes.to_vec()).unwrap_or_default(),
            _ => return refuse(StatusCode::BAD_REQUEST, "invalid_request", "unexpected part"),
        }
    }
    engine.bodies.lock().insert("separate", options.clone());
    engine.audios.lock().insert("separate", input.clone());
    if !(input.len() >= 12 && &input[..4] == b"RIFF" && &input[8..12] == b"WAVE") {
        return refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media", "not a WAV");
    }
    let stems: Vec<String> = match options["model"].as_str() {
        Some("two-stems") => vec!["vocals".into(), "instrumental".into()],
        Some("four-stems") => vec!["vocals".into(), "drums".into(), "bass".into(), "other".into()],
        _ => return refuse(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", "unknown model"),
    };
    let stems = match options["stems"].as_array() {
        Some(asked) => stems.into_iter().filter(|stem| asked.iter().any(|one| one.as_str() == Some(stem))).collect(),
        None => stems,
    };
    let samples = (input.len().saturating_sub(44) / 2) as u32;
    let outputs = stems.into_iter().map(|stem| (stem, "audio/wav", audio(&engine, wav_bytes(samples)))).collect();
    new_job(&engine, outputs)
}

async fn generate(State(engine): State<Arc<Engine>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "generate") {
        return refused;
    }
    engine.bodies.lock().insert("generate", body.clone());
    if body.get("prompt").is_some() {
        let (width, height) = (body["width"].as_u64().unwrap_or(0) as u32, body["height"].as_u64().unwrap_or(0) as u32);
        let count = body["count"].as_u64().unwrap_or(1);
        let image = || if engine.behavior.lock().wrong_magic { b"GIF89a....".to_vec() } else { png_bytes(width, height) };
        let outputs = (1..=count).map(|index| (format!("image-{index}"), "image/png", image())).collect();
        return new_job(&engine, outputs);
    }
    if body.get("tags").is_some() {
        let seconds = body["duration"].as_u64().unwrap_or(5) as u32;
        return new_job(&engine, vec![("music".to_string(), "audio/wav", audio(&engine, wav_bytes(seconds * 100)))]);
    }
    refuse(StatusCode::BAD_REQUEST, "invalid_request", "neither an image nor a music request")
}

async fn job(State(engine): State<Arc<Engine>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "job") {
        return refused;
    }
    let behavior = engine.behavior.lock().clone();
    let mut jobs = engine.jobs.lock();
    let Some(job) = jobs.get_mut(&id) else {
        return refuse(StatusCode::NOT_FOUND, "not_found", "no such job");
    };
    job.polls += 1;
    let shown_id = if behavior.bad_job_id { "../other".to_string() } else { id.clone() };
    if job.polls < behavior.polls_to_finish {
        let progress = f64::from(job.polls) / f64::from(behavior.polls_to_finish);
        return Json(json!({ "id": shown_id, "state": "running", "progress": progress, "stage": "working", "outputs": [] })).into_response();
    }
    if behavior.fail_jobs {
        return Json(json!({ "id": shown_id, "state": "failed", "error": { "code": "failed", "message": "out of memory" }, "outputs": [] }))
            .into_response();
    }
    let outputs: Vec<Value> = job
        .outputs
        .iter()
        .map(|(name, content_type, bytes)| json!({ "name": name, "content_type": content_type, "bytes": bytes.len() }))
        .collect();
    Json(json!({ "id": shown_id, "state": "done", "progress": 1.0, "outputs": outputs })).into_response()
}

async fn delete_job(State(engine): State<Arc<Engine>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "delete") {
        return refused;
    }
    if engine.jobs.lock().remove(&id).is_none() {
        return refuse(StatusCode::NOT_FOUND, "not_found", "no such job");
    }
    engine.deleted.lock().insert(id);
    StatusCode::NO_CONTENT.into_response()
}

async fn output(State(engine): State<Arc<Engine>>, headers: HeaderMap, Path((id, index)): Path<(String, usize)>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "output") {
        return refused;
    }
    let longer = engine.behavior.lock().longer_than_said;
    let jobs = engine.jobs.lock();
    let Some((_, content_type, bytes)) = jobs.get(&id).and_then(|job| job.outputs.get(index)) else {
        return refuse(StatusCode::NOT_FOUND, "not_found", "no such output");
    };
    let mut body = bytes.clone();
    if longer {
        body.extend_from_slice(&[0; 4096]);
    }
    ([("content-type", *content_type)], body).into_response()
}
