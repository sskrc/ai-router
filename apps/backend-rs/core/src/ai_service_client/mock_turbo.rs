//! A server that speaks YuE2-Turbo's API (NoizAI/YuE2-Turbo at 7c88813b,
//! yue2-capabilities-2026-10-29.md 9), for the tests only: the backend's
//! side of a `yue2-turbo` row is tried against it.
//!
//! It keeps Turbo's shapes where the backend reads them: the bearer key, the
//! job's `status`/`stage`/`result`/`error`, the pair of `n: 2`, the 429 with
//! `Retry-After`, artifacts only for a finished job, FastAPI's `{"detail"}`
//! errors. A test turns its misbehaviours on with [`MockTurbo::set`].

use super::mock::{SAMPLE_MELODY, SAMPLE_SCORE};
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// What the server does wrong, or how long it takes.
#[derive(Debug, Clone)]
pub struct TurboBehavior {
    /// How many answers a job is running for before it ends.
    pub polls_to_finish: u32,
    /// Jobs end `failed` with this `error.code`.
    pub fail_with: Option<String>,
    /// Jobs end `truncated`.
    pub truncated: bool,
    /// The next this many submissions are refused with 429.
    pub queue_full: u32,
    /// `/internal/load` says it is not ready.
    pub not_ready: bool,
    /// The audio says it is FLAC and is not.
    pub wrong_magic: bool,
    /// The second song of a pair fails (`partial_failed`).
    pub fail_second: bool,
    /// The seconds a 429 asks to be waited.
    pub retry_after: u64,
}

impl Default for TurboBehavior {
    fn default() -> Self {
        Self { polls_to_finish: 2, fail_with: None, truncated: false, queue_full: 0, not_ready: false, wrong_magic: false, fail_second: false, retry_after: 0 }
    }
}

struct TurboJob {
    polls: u32,
    request: Value,
    cancel_requested: bool,
    /// The two candidates of an `n: 2` group; empty for a job of its own.
    children: Vec<String>,
}

#[derive(Default)]
struct Server {
    key: String,
    behavior: Mutex<TurboBehavior>,
    jobs: Mutex<HashMap<String, TurboJob>>,
    idempotency: Mutex<HashMap<String, (Value, String)>>,
    requests: Mutex<HashMap<&'static str, usize>>,
    bodies: Mutex<HashMap<&'static str, Value>>,
    cover_audio: Mutex<Option<Vec<u8>>>,
    /// The answers of [`MockTurbo::hold_answers`].
    hold: std::sync::atomic::AtomicBool,
    held: std::sync::atomic::AtomicUsize,
    permits: tokio::sync::Notify,
}

/// A running mock of YuE2-Turbo.
pub struct MockTurbo {
    /// Its base URL (a row's `url`).
    pub url: String,
    server: Arc<Server>,
}

impl MockTurbo {
    /// A server whose `YUE2_API_KEY` is `key`.
    pub async fn start(key: &str) -> Self {
        let server = Arc::new(Server { key: key.to_string(), ..Server::default() });
        let app = axum::Router::new()
            .route("/health/ready", get(ready))
            .route("/internal/load", get(load))
            .route("/v1/jobs", post(submit))
            .route("/v1/covers", post(cover))
            .route("/v1/jobs/:id", get(status))
            .route("/v1/jobs/:id/cancel", post(cancel))
            .route("/v1/jobs/:id/audio", get(audio))
            .route("/v1/jobs/:id/score", get(score))
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock Turbo");
        let address = listener.local_addr().expect("the mock Turbo's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url: format!("http://{address}"), server }
    }

    /// The AI client the backend uses.
    pub fn client(&self) -> reqwest::Client {
        crate::http::Clients::new(None).expect("the AI client").ai
    }

    pub fn key(&self) -> &str {
        &self.server.key
    }

    pub fn set(&self, behavior: TurboBehavior) {
        *self.server.behavior.lock() = behavior;
    }

    /// How many requests reached the route `name` (`submit`, `cover`, ...).
    pub fn requests(&self, name: &str) -> usize {
        self.server.requests.lock().get(name).copied().unwrap_or(0)
    }

    /// The last body sent to `name` (a cover's form fields as an object).
    pub fn last_body(&self, name: &str) -> Option<Value> {
        self.server.bodies.lock().get(name).cloned()
    }

    /// The audio of the last cover.
    pub fn cover_audio(&self) -> Option<Vec<u8>> {
        self.server.cover_audio.lock().clone()
    }

    /// Whether the job `id` was asked to stop.
    pub fn cancelled(&self, id: &str) -> bool {
        self.server.jobs.lock().get(id).is_some_and(|job| job.cancel_requested)
    }

    /// From now on a submission or a cover makes its job at once and holds
    /// the answer that carries the job's id until [`MockTurbo::release`]: the
    /// moment a test cancels in, with the order set by the test.
    pub fn hold_answers(&self) {
        self.server.hold.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// How many answers are held now.
    pub fn held(&self) -> usize {
        self.server.held.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Lets one held answer go.
    pub fn release(&self) {
        self.server.permits.notify_one();
    }

    /// How many jobs were asked to stop (a pair counts its group and both
    /// candidates).
    pub fn cancelled_jobs(&self) -> usize {
        self.server.jobs.lock().values().filter(|job| job.cancel_requested).count()
    }

    /// The jobs it has made (a pair counts its group and both candidates).
    pub fn jobs(&self) -> usize {
        self.server.jobs.lock().len()
    }
}

/// A FLAC of `samples` silent 16-bit mono samples at 24 kHz: frames of one
/// CONSTANT subframe each, with their CRCs, so ffmpeg reads it to its end.
pub fn flac_bytes(samples: u32) -> Vec<u8> {
    fn crc8(bytes: &[u8]) -> u8 {
        bytes.iter().fold(0u8, |mut crc, byte| {
            crc ^= byte;
            for _ in 0..8 {
                crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x07 } else { crc << 1 };
            }
            crc
        })
    }
    fn crc16(bytes: &[u8]) -> u16 {
        bytes.iter().fold(0u16, |mut crc, byte| {
            crc ^= u16::from(*byte) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x8005 } else { crc << 1 };
            }
            crc
        })
    }
    /// The frame number as FLAC writes it (UTF-8's way of coding a number).
    fn coded(number: u32) -> Vec<u8> {
        let mut buffer = [0u8; 4];
        char::from_u32(number).map_or_else(Vec::new, |ch| ch.encode_utf8(&mut buffer).as_bytes().to_vec())
    }
    const BLOCK: u32 = 4096;
    const RATE: u64 = 24_000;
    let mut flac = b"fLaC".to_vec();
    // The last metadata block, STREAMINFO, 34 bytes.
    flac.extend_from_slice(&[0x80, 0, 0, 34]);
    flac.extend_from_slice(&(BLOCK as u16).to_be_bytes());
    flac.extend_from_slice(&(BLOCK as u16).to_be_bytes());
    flac.extend_from_slice(&[0; 6]);
    let packed = (RATE << 44) | (15u64 << 36) | u64::from(samples);
    flac.extend_from_slice(&packed.to_be_bytes());
    flac.extend_from_slice(&[0; 16]);
    let mut left = samples;
    let mut number = 0u32;
    while left > 0 {
        let size = left.min(BLOCK);
        let start = flac.len();
        // Sync, fixed blocks; a 16-bit block size at the end of the header,
        // the rate and the sample size from STREAMINFO, one channel.
        flac.extend_from_slice(&[0xFF, 0xF8, 0x70, 0x00]);
        flac.extend_from_slice(&coded(number));
        flac.extend_from_slice(&((size - 1) as u16).to_be_bytes());
        let header_crc = crc8(&flac[start..]);
        flac.push(header_crc);
        // A CONSTANT subframe of the value 0.
        flac.extend_from_slice(&[0x00, 0x00, 0x00]);
        let frame_crc = crc16(&flac[start..]);
        flac.extend_from_slice(&frame_crc.to_be_bytes());
        left -= size;
        number += 1;
    }
    flac
}

fn detail(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "detail": message }))).into_response()
}

fn admit(server: &Server, headers: &HeaderMap, route: &'static str) -> Result<(), Response> {
    let bearer = headers.get(axum::http::header::AUTHORIZATION).and_then(|value| value.to_str().ok());
    if bearer != Some(format!("Bearer {}", server.key).as_str()) {
        return Err(detail(StatusCode::UNAUTHORIZED, "Invalid bearer token"));
    }
    *server.requests.lock().entry(route).or_default() += 1;
    Ok(())
}

async fn ready(State(server): State<Arc<Server>>) -> Response {
    if server.behavior.lock().not_ready {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "status": "loading" }))).into_response();
    }
    Json(json!({ "status": "ready" })).into_response()
}

async fn load(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&server, &headers, "load") {
        return refused;
    }
    let polls_to_finish = server.behavior.lock().polls_to_finish;
    let jobs = server.jobs.lock();
    let active = jobs.values().filter(|job| job.children.is_empty() && !job.cancel_requested && job.polls < polls_to_finish).count();
    Json(json!({
        "sampled_at": 0.0, "active_requests": active, "queue_depth": 0, "items": [], "schema_version": 1,
        "boot_id": "mock", "ready": !server.behavior.lock().not_ready, "capacity": 16, "ar_concurrency": 4, "nar_batch_size": 2,
    }))
    .into_response()
}

/// The request as Turbo's `GenerateRequest` takes it, or the 422 it answers.
fn checked(body: &Value) -> Result<(), Response> {
    let allowed = ["n", "style", "lyrics", "cot", "seed", "abc", "cfg_scale"];
    let unprocessable = |message: &str| detail(StatusCode::UNPROCESSABLE_ENTITY, message);
    let Some(fields) = body.as_object() else { return Err(unprocessable("not an object")) };
    if let Some(extra) = fields.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(unprocessable(&format!("Extra inputs are not permitted: {extra}")));
    }
    let text = |name: &str, max: usize| body[name].as_str().is_some_and(|text| !text.trim().is_empty() && text.chars().count() <= max);
    if !text("style", 2_000) || !text("lyrics", 16_000) {
        return Err(unprocessable("Text must not be blank"));
    }
    let cot = body["cot"].as_str().unwrap_or("full");
    if !["full", "melody", "off"].contains(&cot) {
        return Err(unprocessable("cot"));
    }
    if !body["abc"].is_null() && cot == "off" {
        return Err(unprocessable("ABC requires cot=full or melody"));
    }
    if !matches!(body["n"].as_u64(), None | Some(1 | 2)) {
        return Err(unprocessable("n"));
    }
    Ok(())
}

fn queued(id: &str) -> Value {
    json!({ "id": id, "admission_id": null, "status": "queued", "stage": "queued", "created_at": 0.0, "updated_at": 0.0,
            "started_at": null, "finished_at": null, "cancel_requested": false, "tokens": { "abc": 0, "semantic": 0 },
            "result": null, "error": null })
}

/// Make the job of `request` (a pair for `n: 2`) and answer it as Turbo does,
/// or the original one for a repeated `Idempotency-Key`.
fn make(server: &Server, headers: &HeaderMap, request: Value) -> Response {
    {
        let mut behavior = server.behavior.lock();
        if behavior.queue_full > 0 {
            behavior.queue_full -= 1;
            return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", behavior.retry_after.to_string())], Json(json!({ "detail": "Queue is full" }))).into_response();
        }
    }
    let key = headers.get("idempotency-key").and_then(|value| value.to_str().ok()).map(str::to_string);
    if let Some(key) = &key {
        if let Some((body, id)) = server.idempotency.lock().get(key).cloned() {
            if body != request {
                return detail(StatusCode::CONFLICT, "Idempotency-Key was already used with different input");
            }
            return (StatusCode::OK, Json(snapshot(server, &id))).into_response();
        }
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    let n = request["n"].as_u64().unwrap_or(1);
    let mut jobs = server.jobs.lock();
    let children = if n == 2 {
        (0..2)
            .map(|index| {
                let child = uuid::Uuid::new_v4().simple().to_string();
                let seed = request["seed"].as_u64().unwrap_or(831_001) + index;
                let child_request = json!({ "seed": seed, "index": index, "parent": request.clone() });
                jobs.insert(child.clone(), TurboJob { polls: 0, request: child_request, cancel_requested: false, children: Vec::new() });
                child
            })
            .collect()
    } else {
        Vec::new()
    };
    jobs.insert(id.clone(), TurboJob { polls: 0, request: request.clone(), cancel_requested: false, children });
    drop(jobs);
    if let Some(key) = key {
        server.idempotency.lock().insert(key, (request, id.clone()));
    }
    let body = if n == 2 { snapshot(server, &id) } else { queued(&id) };
    (StatusCode::ACCEPTED, [("location", format!("/v1/jobs/{id}"))], Json(body)).into_response()
}

async fn submit(State(server): State<Arc<Server>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(refused) = admit(&server, &headers, "submit") {
        return refused;
    }
    server.bodies.lock().insert("submit", body.clone());
    if let Err(refused) = checked(&body) {
        return refused;
    }
    let answer = make(&server, &headers, body);
    hold_answer(&server).await;
    answer
}

/// The wait of [`MockTurbo::hold_answers`], after the job is made.
async fn hold_answer(server: &Server) {
    if server.hold.load(std::sync::atomic::Ordering::SeqCst) {
        server.held.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        server.permits.notified().await;
    }
}

async fn cover(State(server): State<Arc<Server>>, headers: HeaderMap, mut form: Multipart) -> Response {
    if let Err(refused) = admit(&server, &headers, "cover") {
        return refused;
    }
    let mut fields = serde_json::Map::new();
    let mut audio = Vec::new();
    while let Ok(Some(field)) = form.next_field().await {
        match field.name().map(str::to_string).as_deref() {
            Some("audio") => audio = field.bytes().await.map(|bytes| bytes.to_vec()).unwrap_or_default(),
            Some(name @ ("style" | "lyrics" | "seed" | "cfg_scale")) => {
                let text = field.text().await.unwrap_or_default();
                fields.insert(name.to_string(), Value::String(text));
            }
            _ => return detail(StatusCode::UNPROCESSABLE_ENTITY, "unexpected field"),
        }
    }
    server.bodies.lock().insert("cover", Value::Object(fields.clone()));
    if audio.is_empty() {
        return detail(StatusCode::UNPROCESSABLE_ENTITY, "Audio file is empty");
    }
    if audio.len() > 40 * 1024 * 1024 {
        return detail(StatusCode::PAYLOAD_TOO_LARGE, "Request body exceeds 40 MiB");
    }
    *server.cover_audio.lock() = Some(audio);
    let seed = fields.get("seed").and_then(Value::as_str).and_then(|seed| seed.parse::<u64>().ok()).unwrap_or(831_001);
    let request = json!({
        "style": fields.get("style").cloned().unwrap_or(Value::Null),
        "lyrics": fields.get("lyrics").cloned().unwrap_or(Value::Null),
        "cot": "melody", "seed": seed, "abc": SAMPLE_MELODY, "cover": true,
    });
    if request["style"].as_str().is_none_or(|text| text.trim().is_empty()) || request["lyrics"].as_str().is_none_or(|text| text.trim().is_empty()) {
        return detail(StatusCode::UNPROCESSABLE_ENTITY, "Text must not be blank");
    }
    let answer = make(&server, &headers, request);
    hold_answer(&server).await;
    answer
}

/// The job `id` as it is now; a group's from its candidates, as Turbo's
/// store makes it.
fn snapshot(server: &Server, id: &str) -> Value {
    let jobs = server.jobs.lock();
    let Some(job) = jobs.get(id) else { return Value::Null };
    if job.children.is_empty() {
        return single(&server.behavior.lock(), id, job);
    }
    let behavior = server.behavior.lock().clone();
    let candidates: Vec<Value> = job.children.iter().filter_map(|child| jobs.get(child).map(|one| single(&behavior, child, one))).collect();
    let states: Vec<&str> = candidates.iter().map(|one| one["status"].as_str().unwrap_or("queued")).collect();
    let terminal = |state: &str| matches!(state, "succeeded" | "truncated" | "failed" | "cancelled");
    let status = if !states.iter().all(|state| terminal(state)) {
        if states.iter().all(|state| *state == "queued") { "queued" } else { "running" }
    } else if states.iter().all(|state| *state == "succeeded") {
        "succeeded"
    } else if states.iter().all(|state| matches!(*state, "succeeded" | "truncated")) {
        "truncated"
    } else if states.iter().all(|state| *state == "cancelled") {
        "cancelled"
    } else if states.iter().any(|state| matches!(*state, "succeeded" | "truncated")) {
        "partial_failed"
    } else {
        "failed"
    };
    let outputs: Vec<Value> = candidates
        .iter()
        .filter(|one| !one["result"].is_null())
        .map(|one| {
            let mut output = one["result"].clone();
            output["id"] = one["id"].clone();
            output["index"] = one["index"].clone();
            output["seed"] = one["seed"].clone();
            output
        })
        .collect();
    json!({ "id": id, "kind": "group", "n": 2, "candidate_ids": job.children, "status": status,
            "stage": if terminal(status) || status == "partial_failed" { "finished" } else { status },
            "candidates": candidates, "result": if outputs.is_empty() { Value::Null } else { json!({ "outputs": outputs }) }, "error": null })
}

fn single(behavior: &TurboBehavior, id: &str, job: &TurboJob) -> Value {
    let request = if job.request["parent"].is_object() { &job.request["parent"] } else { &job.request };
    let mut answer = queued(id);
    answer["index"] = job.request["index"].clone();
    answer["seed"] = job.request["seed"].clone();
    if job.cancel_requested {
        answer["status"] = json!("cancelled");
        answer["stage"] = json!("finished");
        answer["cancel_requested"] = json!(true);
        return answer;
    }
    if job.polls == 0 {
        return answer;
    }
    if job.polls < behavior.polls_to_finish {
        let stage = if request["cover"] == true && job.polls == 1 { "transcribing" } else { "semantic" };
        answer["status"] = json!("running");
        answer["stage"] = json!(stage);
        answer["tokens"] = json!({ "abc": 40, "semantic": 100 * job.polls });
        return answer;
    }
    answer["stage"] = json!("finished");
    let failing = behavior.fail_with.clone().or_else(|| (behavior.fail_second && job.request["index"] == 1).then(|| "inference_failed".to_string()));
    if let Some(code) = &failing {
        answer["status"] = json!("failed");
        answer["error"] = json!({ "code": code, "message": "Input could not be generated; check score and context length." });
        return answer;
    }
    let off = request["cot"] == "off";
    answer["status"] = json!(if behavior.truncated { "truncated" } else { "succeeded" });
    answer["result"] = json!({
        "audio_url": format!("/v1/jobs/{id}/audio"),
        "score_url": if off { Value::Null } else { json!(format!("/v1/jobs/{id}/score")) },
        "audio_seconds": 3.0, "sample_rate": 48_000,
        "truncated": { "abc": false, "semantic": behavior.truncated },
        "timing": {}, "configuration": {},
    });
    answer
}

async fn status(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "status") {
        return refused;
    }
    {
        let mut jobs = server.jobs.lock();
        let Some(job) = jobs.get_mut(&id) else { return detail(StatusCode::NOT_FOUND, "Job not found") };
        job.polls += 1;
        let children = job.children.clone();
        for child in children {
            if let Some(one) = jobs.get_mut(&child) {
                one.polls += 1;
            }
        }
    }
    Json(snapshot(&server, &id)).into_response()
}

async fn cancel(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "cancel") {
        return refused;
    }
    {
        let mut jobs = server.jobs.lock();
        let Some(job) = jobs.get_mut(&id) else { return detail(StatusCode::NOT_FOUND, "Job not found") };
        job.cancel_requested = true;
        let children = job.children.clone();
        for child in children {
            if let Some(one) = jobs.get_mut(&child) {
                one.cancel_requested = true;
            }
        }
    }
    Json(snapshot(&server, &id)).into_response()
}

/// The finished single job `id` and its request, or Turbo's refusal.
fn finished(server: &Server, id: &str) -> Result<Value, Response> {
    let answer = snapshot(server, id);
    if answer.is_null() {
        return Err(detail(StatusCode::NOT_FOUND, "Job not found"));
    }
    if !matches!(answer["status"].as_str(), Some("succeeded" | "truncated")) {
        return Err(detail(StatusCode::CONFLICT, "Artifact is not available for this job state"));
    }
    let jobs = server.jobs.lock();
    let job = jobs.get(id).ok_or_else(|| detail(StatusCode::NOT_FOUND, "Job not found"))?;
    Ok(if job.request["parent"].is_object() { job.request["parent"].clone() } else { job.request.clone() })
}

async fn audio(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "audio") {
        return refused;
    }
    if let Err(refused) = finished(&server, &id) {
        return refused;
    }
    let body = if server.behavior.lock().wrong_magic { b"ID3 not a flac".to_vec() } else { flac_bytes(3 * 24_000) };
    ([("content-type", "audio/flac")], body).into_response()
}

async fn score(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "score") {
        return refused;
    }
    let request = match finished(&server, &id) {
        Ok(request) => request,
        Err(refused) => return refused,
    };
    if request["cot"] == "off" {
        return detail(StatusCode::NOT_FOUND, "Artifact not found");
    }
    let score = request["abc"].as_str().unwrap_or(if request["cot"] == "melody" { SAMPLE_MELODY } else { SAMPLE_SCORE }).to_string();
    ([("content-type", "text/plain; charset=utf-8")], score).into_response()
}
