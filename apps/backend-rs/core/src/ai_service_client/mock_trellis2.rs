//! A server that speaks TRELLIS.2's API (`/api/*`, docs/backends/trellis2.md), for the tests only:
//! the backend's side of a `trellis2` row is tried against it (`trellis2::Trellis2` and the job `mesh`).
//!
//! It keeps the shapes of sskrc/ai-router#22: `POST /api/jobs` (JSON, the picture as base64, the
//! caller's `id`) answers `202 {"id","state","seed","created": true}`, or `200` with `created: false`
//! for an id it already has; a queue of 8 (`429 queue_full`, `Retry-After: 30`). `GET /api/jobs/<id>`
//! says `state`, `stage`, `progress` and, when done, `url` (`/out/<id>.<format>`); a cancel makes a
//! running job `cancelled` after [`Trellis2Behavior::stop_takes`] answers. `GET /api/status`,
//! `GET /api/info` (two pipelines with their peaks), `POST /api/offload` (`409` while a job runs),
//! `DELETE /api/jobs/<id>`, `GET /out/<id>.<glb|obj>`. Every refusal is `{"error": {"code", "message"}}`;
//! with a key set, every route wants it as `X-API-Key`.

use super::mock_triposr::{glb_bytes, obj_text};
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// What a done job's `url` is.
#[derive(Debug, Clone, PartialEq)]
pub enum UrlShape {
    Own,
    Said(String),
}

/// What `GET /out/...` gives.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// The mesh of the format asked.
    Mesh,
    /// Text that is no mesh, as `model/gltf-binary`.
    NotMesh,
    /// The right bytes as `text/html`.
    WrongType,
}

/// What the server does wrong, or how long it takes.
#[derive(Debug, Clone)]
pub struct Trellis2Behavior {
    /// How many answers about a job it is running for before it is done.
    pub polls_to_finish: u32,
    /// Jobs end `error` with this `code`.
    pub fail_code: Option<String>,
    /// The next this many starts make their job, and their answer is cut.
    pub lose_answers: u32,
    /// The next this many starts are refused `429 queue_full` (nothing made).
    pub refuse: u32,
    /// A cancel takes this many answers about the job to end it: `running` until then.
    pub stop_takes: u32,
    /// `/api/info` fails.
    pub no_info: bool,
    pub url: UrlShape,
    pub output: Output,
}

impl Default for Trellis2Behavior {
    fn default() -> Self {
        Self { polls_to_finish: 3, fail_code: None, lose_answers: 0, refuse: 0, stop_takes: 0, no_info: false, url: UrlShape::Own, output: Output::Mesh }
    }
}

#[derive(Debug, Clone)]
struct Job {
    state: &'static str,
    polls: u32,
    cancel_polls: Option<u32>,
    format: String,
    pipeline: String,
}

#[derive(Default)]
struct Server {
    key: Option<String>,
    behavior: Mutex<Trellis2Behavior>,
    jobs: Mutex<HashMap<String, Job>>,
    /// How many times each route was asked, and the last body of a start.
    counts: Mutex<HashMap<&'static str, usize>>,
    last_start: Mutex<Option<Value>>,
    last_image: Mutex<Option<Vec<u8>>>,
    deleted: Mutex<Vec<String>>,
}

pub struct MockTrellis2 {
    pub url: String,
    server: Arc<Server>,
}

/// The peaks `/api/info` says, in MB.
pub const PEAK_512_MB: u64 = 4_800;
pub const PEAK_1024_MB: u64 = 14_500;

impl MockTrellis2 {
    pub async fn start() -> Self {
        Self::start_with(None).await
    }

    pub async fn start_keyed(key: &str) -> Self {
        Self::start_with(Some(key.to_string())).await
    }

    async fn start_with(key: Option<String>) -> Self {
        let server = Arc::new(Server { key, ..Server::default() });
        let app = axum::Router::new()
            .route("/api/status", get(status))
            .route("/api/info", get(info))
            .route("/api/offload", post(offload))
            .route("/api/jobs", post(create))
            .route("/api/jobs/:id", get(job).delete(delete))
            .route("/api/jobs/:id/cancel", post(cancel))
            .route("/out/:file", get(out))
            .with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url, server }
    }

    pub fn set(&self, behavior: Trellis2Behavior) {
        *self.server.behavior.lock() = behavior;
    }

    /// How many times `route` was asked (`create`, `job`, `cancel`, `delete`, `info`, `status`, `offload`, `out`, `unauthorized`).
    pub fn requests(&self, route: &str) -> usize {
        self.server.counts.lock().get(route).copied().unwrap_or(0)
    }

    /// The jobs the engine has.
    pub fn jobs(&self) -> usize {
        self.server.jobs.lock().len()
    }

    /// The jobs that are queued or running.
    pub fn running_jobs(&self) -> usize {
        self.server.jobs.lock().values().filter(|job| matches!(job.state, "queued" | "running")).count()
    }

    /// The state of the job `id`.
    pub fn state_of(&self, id: &str) -> Option<&'static str> {
        self.server.jobs.lock().get(id).map(|job| job.state)
    }

    /// The last start's body, the picture taken out (`image` is its length in base64 characters).
    pub fn last_start(&self) -> Option<Value> {
        self.server.last_start.lock().clone()
    }

    /// The picture the last start sent, decoded.
    pub fn last_image(&self) -> Option<Vec<u8>> {
        self.server.last_image.lock().clone()
    }

    /// The ids of the jobs the engine was asked to make, the ones it answered for.
    pub fn job_ids(&self) -> Vec<String> {
        self.server.jobs.lock().keys().cloned().collect()
    }

    pub fn deleted(&self) -> Vec<String> {
        self.server.deleted.lock().clone()
    }

    /// A job made as if by another caller, `running` until it is cancelled.
    pub fn add_running(&self, id: &str) {
        self.server.jobs.lock().insert(id.to_string(), Job { state: "running", polls: 0, cancel_polls: None, format: "glb".into(), pipeline: "512".into() });
    }
}

fn refusal(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"error": {"code": code, "message": message}}))).into_response()
}

fn admit(server: &Server, headers: &HeaderMap, route: &'static str) -> Result<(), Response> {
    let mut counts = server.counts.lock();
    if let Some(key) = &server.key {
        if headers.get("x-api-key").and_then(|value| value.to_str().ok()) != Some(key.as_str()) {
            *counts.entry("unauthorized").or_default() += 1;
            return Err(refusal(StatusCode::UNAUTHORIZED, "unauthorized", "the API key is missing or wrong"));
        }
    }
    *counts.entry(route).or_default() += 1;
    Ok(())
}

async fn status(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&server, &headers, "status") {
        return refused;
    }
    let jobs = server.jobs.lock();
    let running = jobs.values().any(|job| job.state == "running");
    let queue = jobs.values().filter(|job| job.state == "queued").count();
    Json(json!({"status": "ok", "running": running, "queue": queue, "model_in_memory": !jobs.is_empty(), "model_on_gpu": running, "vram_reserved_mb": if running { 4200 } else { 0 }})).into_response()
}

async fn info(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&server, &headers, "info") {
        return refused;
    }
    if server.behavior.lock().no_info {
        return refusal(StatusCode::INTERNAL_SERVER_ERROR, "failed", "no info");
    }
    Json(json!({
        "fields": {"pipeline": {"type": "string", "default": "512"}},
        "pipelines": {
            "512": {"measured_seconds": 57, "measured_peak_vram_mb": PEAK_512_MB},
            "1024_cascade": {"measured_seconds": 272, "measured_peak_vram_mb": PEAK_1024_MB},
        }
    }))
    .into_response()
}

async fn offload(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&server, &headers, "offload") {
        return refused;
    }
    if server.jobs.lock().values().any(|job| job.state == "running") {
        return refusal(StatusCode::CONFLICT, "busy", "a job is running");
    }
    Json(json!({"status": "ok"})).into_response()
}

async fn create(State(server): State<Arc<Server>>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    if let Err(refused) = admit(&server, &headers, "create") {
        return refused;
    }
    {
        let mut live = server.behavior.lock();
        if live.refuse > 0 {
            live.refuse -= 1;
            let mut response = refusal(StatusCode::TOO_MANY_REQUESTS, "queue_full", "the queue is full");
            response.headers_mut().insert("retry-after", HeaderValue::from_static("1"));
            return response;
        }
    }
    let Ok(mut request) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_params", "the body is not JSON");
    };
    let id = request.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let image = request.get("image").and_then(Value::as_str).map(str::len).unwrap_or(0);
    if id.is_empty() || image == 0 {
        return refusal(StatusCode::BAD_REQUEST, "invalid_params", "id and image are required");
    }
    {
        use base64::Engine;
        *server.last_image.lock() = request.get("image").and_then(Value::as_str).and_then(|text| base64::engine::general_purpose::STANDARD.decode(text).ok());
    }
    request["image"] = json!(image);
    *server.last_start.lock() = Some(request.clone());
    let created = {
        let mut jobs = server.jobs.lock();
        if jobs.contains_key(&id) {
            false
        } else {
            if jobs.values().filter(|job| matches!(job.state, "queued" | "running")).count() >= 8 {
                let mut response = refusal(StatusCode::TOO_MANY_REQUESTS, "queue_full", "the queue is full (8)");
                response.headers_mut().insert("retry-after", HeaderValue::from_static("1"));
                return response;
            }
            let format = request["format"].as_str().unwrap_or("glb").to_string();
            let pipeline = request["pipeline"].as_str().unwrap_or("512").to_string();
            jobs.insert(id.clone(), Job { state: "queued", polls: 0, cancel_polls: None, format, pipeline });
            true
        }
    };
    let mut live = server.behavior.lock();
    if live.lose_answers > 0 {
        live.lose_answers -= 1;
        let cut = futures::stream::once(async { Err::<bytes::Bytes, std::io::Error>(std::io::Error::other("the answer is lost")) });
        return Response::builder().status(StatusCode::ACCEPTED).header("content-type", "application/json").body(Body::from_stream(cut)).unwrap();
    }
    let status = if created { StatusCode::ACCEPTED } else { StatusCode::OK };
    (status, Json(json!({"id": id, "state": "queued", "seed": request["seed"], "created": created}))).into_response()
}

async fn job(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "job") {
        return refused;
    }
    let behavior = server.behavior.lock().clone();
    let mut jobs = server.jobs.lock();
    let Some(job) = jobs.get_mut(&id) else {
        return refusal(StatusCode::NOT_FOUND, "not_found", "no such job");
    };
    if let Some(left) = job.cancel_polls.as_mut() {
        if *left == 0 {
            job.state = "cancelled";
            job.cancel_polls = None;
        } else {
            *left -= 1;
        }
    } else if matches!(job.state, "queued" | "running") {
        job.polls += 1;
        job.state = "running";
        if job.polls > behavior.polls_to_finish {
            job.state = if behavior.fail_code.is_some() { "error" } else { "done" };
        }
    }
    let progress = (f64::from(job.polls) / f64::from(behavior.polls_to_finish.max(1) + 1)).min(0.95);
    let stage = match job.state {
        "queued" => "queued",
        "done" => "done",
        "running" if progress < 0.3 => "sparse_structure",
        "running" if progress < 0.6 => "shape",
        "running" => "texture",
        _ => "export",
    };
    let mut said = json!({"id": id, "state": job.state, "stage": stage, "progress": if job.state == "done" { 1.0 } else { progress }, "pipeline": job.pipeline, "cancel_requested": job.cancel_polls.is_some()});
    if job.state == "done" {
        said["url"] = json!(match &behavior.url {
            UrlShape::Own => format!("/out/{id}.{}", job.format),
            UrlShape::Said(text) => text.clone(),
        });
    }
    if job.state == "error" {
        said["error"] = json!("the job failed");
        said["code"] = json!(behavior.fail_code);
    }
    Json(said).into_response()
}

async fn cancel(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "cancel") {
        return refused;
    }
    let stop_takes = server.behavior.lock().stop_takes;
    let mut jobs = server.jobs.lock();
    let Some(job) = jobs.get_mut(&id) else {
        return refusal(StatusCode::NOT_FOUND, "not_found", "no such job");
    };
    match job.state {
        "queued" => job.state = "cancelled",
        "running" if job.cancel_polls.is_none() => job.cancel_polls = Some(stop_takes),
        "running" => {}
        _ => return refusal(StatusCode::CONFLICT, "finished", "the job is over"),
    }
    Json(json!({"id": id, "state": job.state})).into_response()
}

async fn delete(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "delete") {
        return refused;
    }
    let mut jobs = server.jobs.lock();
    match jobs.get(&id).map(|job| job.state) {
        None => refusal(StatusCode::NOT_FOUND, "not_found", "no such job"),
        Some("queued" | "running") => refusal(StatusCode::CONFLICT, "not_finished", "the job is not over"),
        Some(_) => {
            jobs.remove(&id);
            server.deleted.lock().push(id);
            StatusCode::NO_CONTENT.into_response()
        }
    }
}

async fn out(State(server): State<Arc<Server>>, headers: HeaderMap, Path(file): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "out") {
        return refused;
    }
    let Some((id, format)) = file.rsplit_once('.') else {
        return refusal(StatusCode::NOT_FOUND, "not_found", "no such file");
    };
    if server.jobs.lock().get(id).is_none_or(|job| job.state != "done" || job.format != format) {
        return refusal(StatusCode::NOT_FOUND, "not_found", "no such file");
    }
    let output = server.behavior.lock().output.clone();
    let (bytes, kind) = match (format, output) {
        ("glb", Output::Mesh) => (glb_bytes(), "model/gltf-binary"),
        ("obj", Output::Mesh) => (obj_text().into_bytes(), "text/plain; charset=utf-8"),
        (_, Output::NotMesh) => (b"<html>no mesh</html>".to_vec(), "model/gltf-binary"),
        ("glb", Output::WrongType) => (glb_bytes(), "text/html"),
        (_, Output::WrongType) => (obj_text().into_bytes(), "text/html"),
        _ => return refusal(StatusCode::NOT_FOUND, "not_found", "no such file"),
    };
    ([(axum::http::header::CONTENT_TYPE, kind)], bytes).into_response()
}
