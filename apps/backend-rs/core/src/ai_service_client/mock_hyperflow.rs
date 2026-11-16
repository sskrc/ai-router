//! A server that speaks HyperFlow H3 Flash's API (`:7861`), for the tests only: the backend's side of a `hyperflow` row is
//! tried against it (`hyperflow::Hyperflow` and the job `video`).
//!
//! It keeps the shapes the engine's README gives (its "AI-Router から呼ぶときの API", pull request 1 of
//! `sskrc/HyperFlow-H3-Flash-V100`): `POST /api/jobs` answers `202 {"id"}` (a
//! queue of 8, a `429 queue_full` with `Retry-After` when it is full), `GET /api/jobs/<id>` the state
//! (`queued`/`running`/`done`/`error`/`cancelled`), the progress and, when done, the `url`; a job that
//! failed has `error` (a line) and `code` (`out_of_memory`, ...); `POST /api/jobs/<id>/cancel` (a
//! running job is `running` until its process is gone, [`HyperflowBehavior::stop_takes`]), `DELETE
//! /api/jobs/<id>` (an older engine has no such route: [`HyperflowBehavior::no_delete`]), `GET /api/jobs`
//! the last 20, `GET /api/status` (`running`: bool, `queue`: number), `POST /api/offload` and the
//! `/out/<id>.webm`. Every refusal's body is `{"error": {"code", "message"}}`. With a key set, every route wants it as `X-API-Key`.
//! A test turns its misbehaviours on with [`MockHyperflow::set`]: a start whose answer is lost or held,
//! a refusal, an output path that goes elsewhere, a body that is not a WebM, too large, or cut.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use futures::StreamExt as _;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

/// A small real WebM (VP8 and Opus, 64x48): the output a job makes.
pub fn webm_bytes() -> Vec<u8> {
    include_bytes!("mock_hyperflow.webm").to_vec()
}

/// What `url` a done job carries.
#[derive(Debug, Clone, PartialEq)]
pub enum UrlShape {
    /// `/out/<id>.webm`.
    Own,
    /// This text, whatever it is (an address elsewhere, a `..`, another job's file).
    Said(String),
    /// None.
    Missing,
}

/// What `GET /out/<id>.webm` gives.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// The real WebM.
    Webm,
    /// Text that is not a WebM.
    NotWebm,
    /// A WebM's header and then nothing ffprobe reads.
    BrokenWebm,
    /// The first half, then the connection is cut.
    Cut,
    /// It says it is longer than any limit and sends a little.
    ClaimsHuge,
    /// The WebM with no length (chunked).
    NoLength,
    /// Half of the WebM, then nothing more comes and the connection stays open.
    Stalls,
    /// A redirect to this address.
    Redirect(String),
}

/// What the server does wrong, or how long it takes.
#[derive(Debug, Clone)]
pub struct HyperflowBehavior {
    /// How many answers a job is running for before it ends.
    pub polls_to_finish: u32,
    /// Jobs end `error` with this message.
    pub fail_with: Option<String>,
    /// A failed job's `code` (`out_of_memory`, `timeout`, `invalid_input`, `failed`), as the engine says it; none: no `code`
    /// (an older engine's).
    pub fail_code: Option<String>,
    /// The engine has no `DELETE /api/jobs/<id>` (`405`), as before the pull request.
    pub no_delete: bool,
    /// `DELETE /api/jobs/<id>` fails with a `500`.
    pub delete_fails: bool,
    /// The next this many starts are refused (nothing made), with `refuse_status`.
    pub refuse: u32,
    pub refuse_status: u16,
    /// What a refusal's `Retry-After` says.
    pub retry_after: Option<String>,
    /// The next this many starts make their job, and the answer is cut.
    pub lose_answers: u32,
    /// The next this many starts make their job and answer `202` with a body that is not an id.
    pub garbled_answers: u32,
    /// The next this many starts answer `500`, after making the job.
    pub broken_after_making: u32,
    /// `GET /api/jobs` fails.
    pub list_fails: bool,
    /// Each start (a refused one too) makes this many jobs more (another caller's, in the same moment:
    /// `another caller's clip`, seed 1).
    pub bystanders: u32,
    /// `GET /api/jobs` says what each job was asked (`prompt`, `seed`).
    pub list_shows_prompts: bool,
    /// A cancel takes this many answers about the job to end its process: it is `running` until then.
    pub stop_takes: u32,
    pub url: UrlShape,
    pub output: Output,
}

impl Default for HyperflowBehavior {
    fn default() -> Self {
        Self {
            polls_to_finish: 2,
            fail_with: None,
            fail_code: None,
            no_delete: false,
            delete_fails: false,
            refuse: 0,
            refuse_status: 429,
            retry_after: None,
            lose_answers: 0,
            garbled_answers: 0,
            broken_after_making: 0,
            list_fails: false,
            bystanders: 0,
            list_shows_prompts: false,
            stop_takes: 0,
            url: UrlShape::Own,
            output: Output::Webm,
        }
    }
}

struct Job {
    id: String,
    state: &'static str,
    polls: u32,
    prompt: String,
    seed: u64,
    /// A cancel is taking effect: the answers still to give before it is `cancelled`.
    stopping: Option<u32>,
}

#[derive(Default)]
struct Server {
    key: Option<String>,
    behavior: Mutex<HyperflowBehavior>,
    jobs: Mutex<Vec<Job>>,
    requests: Mutex<HashMap<&'static str, usize>>,
    bodies: Mutex<HashMap<&'static str, Value>>,
    /// The `X-API-Key` of every request, and whether any carried an `Authorization`.
    keys: Mutex<Vec<Option<String>>>,
    bearer: AtomicBool,
    cancels: AtomicUsize,
    deleted: AtomicUsize,
    hold: AtomicBool,
    held: AtomicUsize,
    permits: tokio::sync::Notify,
}

/// A running mock of HyperFlow.
pub struct MockHyperflow {
    /// Its base URL (a row's `url`).
    pub url: String,
    server: Arc<Server>,
}

impl MockHyperflow {
    /// A server that wants no key.
    pub async fn start() -> Self {
        Self::start_with(None).await
    }

    /// A server whose key is `key`.
    pub async fn start_keyed(key: &str) -> Self {
        Self::start_with(Some(key.to_string())).await
    }

    async fn start_with(key: Option<String>) -> Self {
        let server = Arc::new(Server { key, ..Server::default() });
        let app = axum::Router::new()
            .route("/api/jobs", post(create).get(list))
            .route("/api/jobs/:id", get(show).delete(delete))
            .route("/api/jobs/:id/cancel", post(cancel))
            .route("/api/status", get(status))
            .route("/api/offload", post(offload))
            .route("/out/:file", get(out))
            .fallback(other)
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock");
        let address = listener.local_addr().expect("the mock's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url: format!("http://{address}"), server }
    }

    /// The AI client the backend uses.
    pub fn client(&self) -> reqwest::Client {
        crate::http::Clients::new().expect("the AI client").ai
    }

    pub fn set(&self, behavior: HyperflowBehavior) {
        *self.server.behavior.lock() = behavior;
    }

    /// How many requests reached the route `name`: `create`, `list`, `job`, `cancel`, `status`, `offload`, `out`,
    /// `other` (a path it has no route for) and `unauthorized` (refused for want of the key).
    pub fn requests(&self, name: &str) -> usize {
        self.server.requests.lock().get(name).copied().unwrap_or(0)
    }

    /// The last body sent to `create` or `offload`.
    pub fn last_body(&self, name: &str) -> Option<Value> {
        self.server.bodies.lock().get(name).cloned()
    }

    /// The `X-API-Key` each request carried.
    pub fn keys_seen(&self) -> Vec<Option<String>> {
        self.server.keys.lock().clone()
    }

    /// Whether any request carried an `Authorization` header.
    pub fn bearer_seen(&self) -> bool {
        self.server.bearer.load(Ordering::SeqCst)
    }

    /// How many jobs it has made.
    pub fn jobs(&self) -> usize {
        self.server.jobs.lock().len()
    }

    /// How many jobs a cancel took effect on.
    pub fn cancelled_jobs(&self) -> usize {
        self.server.jobs.lock().iter().filter(|job| job.state == "cancelled").count()
    }

    /// How many jobs a `DELETE` let go (the record and its file).
    pub fn deleted_jobs(&self) -> usize {
        self.server.deleted.load(Ordering::SeqCst)
    }

    /// How many cancel requests it was sent.
    pub fn cancel_requests(&self) -> usize {
        self.server.cancels.load(Ordering::SeqCst)
    }

    /// How many jobs use the device now: neither over nor cancelled.
    pub fn running_jobs(&self) -> usize {
        self.server.jobs.lock().iter().filter(|job| matches!(job.state, "queued" | "running")).count()
    }

    /// From now on a start makes its job at once and holds the answer that carries the job's
    /// id until [`MockHyperflow::release`].
    pub fn hold_answers(&self) {
        self.server.hold.store(true, Ordering::SeqCst);
    }

    /// How many answers are held now.
    pub fn held(&self) -> usize {
        self.server.held.load(Ordering::SeqCst)
    }

    /// Lets one held answer go.
    pub fn release(&self) {
        self.server.permits.notify_one();
    }
}

/// The engine's refusal: `{"error": {"code", "message"}}`.
fn refusal(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"error": {"code": code, "message": message}}))).into_response()
}

fn count(server: &Server, route: &'static str) {
    *server.requests.lock().entry(route).or_default() += 1;
}

/// The key, when the server wants one; the request is counted.
fn admit(server: &Server, headers: &HeaderMap, route: &'static str) -> Result<(), Response> {
    count(server, route);
    let key = headers.get("x-api-key").and_then(|value| value.to_str().ok()).map(str::to_string);
    if headers.contains_key(axum::http::header::AUTHORIZATION) {
        server.bearer.store(true, Ordering::SeqCst);
    }
    server.keys.lock().push(key.clone());
    if server.key.is_some() && key != server.key {
        count(server, "unauthorized");
        return Err(refusal(StatusCode::UNAUTHORIZED, "unauthorized", "the API key is missing or wrong"));
    }
    Ok(())
}

fn make_job(jobs: &mut Vec<Job>, prompt: &str, seed: u64) -> String {
    let id = format!("{:012x}", 0xab_c000u64 + jobs.len() as u64);
    jobs.push(Job { id: id.clone(), state: "queued", polls: 0, prompt: prompt.to_string(), seed, stopping: None });
    id
}

const BYSTANDER_PROMPT: &str = "another caller's clip";

async fn other(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    let _ = admit(&server, &headers, "other");
    StatusCode::NOT_FOUND.into_response()
}

async fn create(State(server): State<Arc<Server>>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    if let Err(refused) = admit(&server, &headers, "create") {
        return refused;
    }
    let behavior = server.behavior.lock().clone();
    {
        let mut live = server.behavior.lock();
        if live.refuse > 0 {
            live.refuse -= 1;
            let mut jobs = server.jobs.lock();
            for _ in 0..live.bystanders {
                make_job(&mut jobs, BYSTANDER_PROMPT, 1);
            }
            drop(jobs);
            let mut response = refusal(StatusCode::from_u16(live.refuse_status).unwrap_or(StatusCode::TOO_MANY_REQUESTS), "queue_full", "the queue is full");
            if let Some(after) = &live.retry_after {
                response.headers_mut().insert("retry-after", HeaderValue::from_str(after).unwrap());
            }
            return response;
        }
    }
    let Ok(request) = serde_json::from_slice::<Value>(&body) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_request", "the body is not JSON");
    };
    if request.get("prompt").and_then(Value::as_str).is_none_or(str::is_empty) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_request", "the prompt is required");
    }
    // The engine's queue is 8.
    let id = {
        let mut jobs = server.jobs.lock();
        if jobs.iter().filter(|job| matches!(job.state, "queued" | "running")).count() >= 8 {
            let mut response = refusal(StatusCode::TOO_MANY_REQUESTS, "queue_full", "the queue is full (8)");
            response.headers_mut().insert("retry-after", HeaderValue::from_static("0"));
            return response;
        }
        let id = make_job(&mut jobs, request["prompt"].as_str().unwrap_or_default(), request["seed"].as_u64().unwrap_or(42));
        for _ in 0..behavior.bystanders {
            make_job(&mut jobs, BYSTANDER_PROMPT, 1);
        }
        id
    };
    server.bodies.lock().insert("create", request);
    if server.hold.load(Ordering::SeqCst) {
        server.held.fetch_add(1, Ordering::SeqCst);
        server.permits.notified().await;
    }
    let mut live = server.behavior.lock();
    if live.lose_answers > 0 {
        live.lose_answers -= 1;
        // The head goes out and the body fails: the connection is reset in the answer.
        let cut = futures::stream::once(async { Err::<bytes::Bytes, std::io::Error>(std::io::Error::other("the answer is lost")) });
        return Response::builder().status(StatusCode::ACCEPTED).header("content-type", "application/json").body(Body::from_stream(cut)).unwrap();
    }
    if live.garbled_answers > 0 {
        live.garbled_answers -= 1;
        return (StatusCode::ACCEPTED, "queued, thanks").into_response();
    }
    if live.broken_after_making > 0 {
        live.broken_after_making -= 1;
        return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
    }
    (StatusCode::ACCEPTED, Json(json!({"id": id}))).into_response()
}

async fn list(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&server, &headers, "list") {
        return refused;
    }
    if server.behavior.lock().list_fails {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let shows = server.behavior.lock().list_shows_prompts;
    let jobs = server.jobs.lock();
    let last: Vec<Value> = jobs
        .iter()
        .rev()
        .take(20)
        .map(|job| if shows { json!({"id": job.id, "state": job.state, "prompt": job.prompt, "seed": job.seed}) } else { json!({"id": job.id, "state": job.state}) })
        .collect();
    Json(json!({"jobs": last})).into_response()
}

async fn show(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "job") {
        return refused;
    }
    let behavior = server.behavior.lock().clone();
    let mut jobs = server.jobs.lock();
    let Some(job) = jobs.iter_mut().find(|job| job.id == id) else {
        return refusal(StatusCode::NOT_FOUND, "not_found", "no such job");
    };
    if let Some(left) = job.stopping {
        // The process is ending: it is running until its time is out.
        if left > 0 {
            job.stopping = Some(left - 1);
        } else {
            job.stopping = None;
            job.state = "cancelled";
        }
    } else if matches!(job.state, "queued" | "running") {
        job.polls += 1;
        job.state = if job.polls < behavior.polls_to_finish {
            "running"
        } else if behavior.fail_with.is_some() {
            "error"
        } else {
            "done"
        };
    }
    let progress = (f64::from(job.polls) / f64::from(behavior.polls_to_finish.max(1))).min(1.0);
    let url = match (job.state, &behavior.url) {
        ("done", UrlShape::Own) => Value::String(format!("/out/{}.webm", job.id)),
        ("done", UrlShape::Said(text)) => Value::String(text.clone()),
        _ => Value::Null,
    };
    let (error, code) = match job.state {
        "error" => (json!(behavior.fail_with), json!(behavior.fail_code)),
        _ => (Value::Null, Value::Null),
    };
    let mut shown = json!({"id": job.id, "state": job.state, "progress": progress, "error": error, "url": url});
    if !code.is_null() {
        shown["code"] = code;
    }
    Json(shown).into_response()
}

async fn cancel(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "cancel") {
        return refused;
    }
    server.cancels.fetch_add(1, Ordering::SeqCst);
    let takes = server.behavior.lock().stop_takes;
    let mut jobs = server.jobs.lock();
    let Some(job) = jobs.iter_mut().find(|job| job.id == id) else {
        return refusal(StatusCode::NOT_FOUND, "not_found", "no such job");
    };
    if matches!(job.state, "queued" | "running") {
        if takes == 0 {
            job.state = "cancelled";
        } else {
            job.state = "running";
            job.stopping.get_or_insert(takes);
        }
        Json(json!({"ok": true})).into_response()
    } else {
        refusal(StatusCode::CONFLICT, "already_over", "the job is over")
    }
}

async fn delete(State(server): State<Arc<Server>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "delete") {
        return refused;
    }
    let behavior = server.behavior.lock().clone();
    if behavior.no_delete {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if behavior.delete_fails {
        return refusal(StatusCode::INTERNAL_SERVER_ERROR, "failed", "the file could not be removed");
    }
    let mut jobs = server.jobs.lock();
    let Some(at) = jobs.iter().position(|job| job.id == id) else {
        return refusal(StatusCode::NOT_FOUND, "not_found", "no such job");
    };
    if matches!(jobs[at].state, "queued" | "running") {
        return refusal(StatusCode::CONFLICT, "busy", "the job is not over");
    }
    jobs.remove(at);
    server.deleted.fetch_add(1, Ordering::SeqCst);
    Json(json!({"ok": true})).into_response()
}

async fn status(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&server, &headers, "status") {
        return refused;
    }
    let jobs = server.jobs.lock();
    let running = jobs.iter().filter(|job| job.state == "running").count();
    let queued = jobs.iter().filter(|job| job.state == "queued").count();
    Json(json!({"status": "ok", "engine": "hyperflow-h3-flash", "running": running > 0, "queue": queued, "current_job": null, "max_queue": 8})).into_response()
}

async fn offload(State(server): State<Arc<Server>>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    if let Err(refused) = admit(&server, &headers, "offload") {
        return refused;
    }
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    server.bodies.lock().insert("offload", request.clone());
    let running = server.jobs.lock().iter().any(|job| job.state == "running");
    if running && request["force"] != json!(true) {
        return refusal(StatusCode::CONFLICT, "busy", "a job runs");
    }
    Json(json!({"ok": true})).into_response()
}

async fn out(State(server): State<Arc<Server>>, headers: HeaderMap, Path(_file): Path<String>) -> Response {
    if let Err(refused) = admit(&server, &headers, "out") {
        return refused;
    }
    let output = server.behavior.lock().output.clone();
    let webm = webm_bytes();
    let typed = |body: Body, length: Option<usize>| {
        let mut response = Response::builder().status(StatusCode::OK).header("content-type", "video/webm");
        if let Some(length) = length {
            response = response.header("content-length", length);
        }
        response.body(body).unwrap()
    };
    match output {
        Output::Webm => typed(Body::from(webm.clone()), Some(webm.len())),
        Output::NotWebm => {
            let text = b"this is a page, not a video".to_vec();
            typed(Body::from(text.clone()), Some(text.len()))
        }
        Output::BrokenWebm => {
            let mut bytes = webm[..80].to_vec();
            bytes.extend(std::iter::repeat_n(0u8, 4096));
            typed(Body::from(bytes.clone()), Some(bytes.len()))
        }
        Output::Cut => {
            let half = webm[..webm.len() / 2].to_vec();
            let stream = futures::stream::iter(vec![Ok(bytes::Bytes::from(half)), Err(std::io::Error::other("cut"))]);
            typed(Body::from_stream(stream), Some(webm.len()))
        }
        Output::ClaimsHuge => {
            let stream = futures::stream::once(async move { Ok::<_, std::io::Error>(bytes::Bytes::from(webm)) }).chain(futures::stream::pending());
            typed(Body::from_stream(stream), Some(8 * 1024 * 1024 * 1024))
        }
        Output::Stalls => {
            let half = webm[..webm.len() / 2].to_vec();
            let stream = futures::stream::once(async move { Ok::<_, std::io::Error>(bytes::Bytes::from(half)) }).chain(futures::stream::pending());
            typed(Body::from_stream(stream), Some(webm.len()))
        }
        Output::NoLength => typed(Body::from_stream(futures::stream::once(async move { Ok::<_, std::io::Error>(bytes::Bytes::from(webm)) })), None),
        Output::Redirect(to) => Response::builder().status(StatusCode::FOUND).header("location", to).body(Body::empty()).unwrap(),
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    /// A job runs to its end by the polls, the key is wanted on every route, and a cancel stops a job.
    #[tokio::test]
    async fn the_mock_runs_a_job_and_wants_its_key() {
        let mock = MockHyperflow::start_keyed("k-1").await;
        let client = mock.client();
        let keyed = |builder: reqwest::RequestBuilder| builder.header("x-api-key", "k-1");
        let refused = client.get(format!("{}/api/status", mock.url)).send().await.unwrap();
        assert_eq!(refused.status(), 401);
        let started = keyed(client.post(format!("{}/api/jobs", mock.url))).json(&json!({"prompt": "a fox"})).send().await.unwrap();
        assert_eq!(started.status(), 202);
        let id = started.json::<Value>().await.unwrap()["id"].as_str().unwrap().to_string();
        let mut states = Vec::new();
        for _ in 0..3 {
            let job = keyed(client.get(format!("{}/api/jobs/{id}", mock.url))).send().await.unwrap().json::<Value>().await.unwrap();
            states.push(job["state"].as_str().unwrap().to_string());
        }
        assert_eq!(states, ["running", "done", "done"]);
        let video = keyed(client.get(format!("{}/out/{id}.webm", mock.url))).send().await.unwrap();
        assert_eq!(video.bytes().await.unwrap().to_vec(), webm_bytes());
        assert_eq!((mock.requests("unauthorized"), mock.jobs(), mock.running_jobs()), (1, 1, 0));
    }
}
