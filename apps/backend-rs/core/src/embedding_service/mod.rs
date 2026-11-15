//! Standalone embedding service (`ai-embedding`): BGE-M3 on llama.cpp, loaded
//! when it is used and unloaded when it is not
//! (embedding-not-resident-2026-11-15.md, step E2).
//!
//! It listens on the loopback only and asks for no key: who may connect is the
//! loopback guard's (the setup's nftables), as for the Whisper service. It
//! reads what a request carries and nothing of the caller's files.
//!
//! It speaks the lifecycle every AI service keeps (`/api/ai/status`, `load`,
//! `unload`, `about`: docs/ai-service-protocols.md) and passes
//! `POST /v1/embeddings` on, untouched, to a `llama-server --embedding` child
//! that it starts on the first request (or on `load`) and kills on `unload`
//! and when the model has not been used for `AI_EMBEDDING_MODEL_IDLE_TIMEOUT`
//! seconds: the end of the process is the one sure sign that the memory is
//! back.
//!
//! - **One slot.** The child runs `--parallel 1` and serves in the order calls
//!   arrive; this service adds no queue and no parallelism of its own. The
//!   AI-Router in front of it keeps the order between its callers
//!   (`embedding_server::BATCH`).
//! - **Requests and unload.** A request holds the session for reading, for its
//!   whole run; a start, an unload and the idle unloading take it for writing.
//!   An unload waits for the requests in flight and kills the child after them;
//!   a request that comes while it waits goes after it, and starts a child
//!   again. A cold start is made by one request, under the write lock; the ones
//!   that came with it wait for it and use its child (`acquire`).
//! - **`status` never waits for the lock** (a request holds it for its whole
//!   run, and the liveness poll that waited would make the service look dead
//!   while it works).
//! - **What the child says is not believed**: its answer is read up to a limit,
//!   and has to be the vectors asked for (one per text, finite numbers, one
//!   size, the size it gave before) before it is passed on.

mod child;
#[cfg(test)]
mod tests;

use crate::child_service::{IdleClock, Resident};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use child::{ChildSettings, EmbeddingChild, Launch};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{RwLock, RwLockReadGuard};

/// The most a request may carry: 16 passages of the model's whole context are
/// about half a megabyte.
const REQUEST_MAX_BYTES: usize = 8 * 1024 * 1024;

/// The most texts in a request. The AI-Router sends 16 at a time
/// (`embedding_server::BATCH`).
const INPUTS_MAX: usize = 64;

/// How long a call may take at the child (the router's own limit is
/// `embedding_server::CALL_TIMEOUT`).
const CALL_TIMEOUT: Duration = Duration::from_secs(330);

/// How often the idle clock is looked at.
const IDLE_CHECK_INTERVAL: Duration = Duration::from_secs(30);

/// The unit's default for `AI_EMBEDDING_MODEL_IDLE_TIMEOUT`, in seconds.
const DEFAULT_IDLE_SECONDS: i64 = 600;

pub(crate) struct ServiceState {
    settings: ChildSettings,
    launches: Vec<Launch>,
    /// The client of the child, which is on the loopback.
    http: reqwest::Client,
    /// The child that holds the model, if any. Held for reading by a request
    /// for its whole run, for writing by what starts or ends the child.
    session: RwLock<Option<EmbeddingChild>>,
    in_flight: AtomicUsize,
    /// What `status` says without the lock.
    resident: Resident,
    idle: IdleClock,
    /// `None`: the model is not unloaded for being idle.
    idle_timeout: Option<Duration>,
    /// The size of the vectors the model made first; the later ones have it too.
    dimension: AtomicUsize,
    /// When a start that failed may be tried again.
    start_backoff: parking_lot::Mutex<StartBackoff>,
    /// Set by an unload that waits for the lock a start holds: the start gives
    /// up the child it is waiting for (`child::start_child`).
    abort_start: AtomicBool,
}

/// The pause after starts that fail: 5 s after the first, twice as long after
/// each next, 60 s at most, and none again after one that came up. The
/// requests that were waiting for a start would each start the child again,
/// one after the other, and a child that cannot load is not helped by it.
#[derive(Debug, Default)]
pub(crate) struct StartBackoff {
    failures: u32,
    retry_at: Option<Instant>,
}

impl StartBackoff {
    const FIRST: Duration = Duration::from_secs(5);
    const LONGEST: Duration = Duration::from_secs(60);

    fn failed(&mut self, now: Instant) {
        let pause = Self::FIRST.saturating_mul(1u32 << self.failures.min(10)).min(Self::LONGEST);
        self.failures = self.failures.saturating_add(1);
        self.retry_at = Some(now + pause);
    }

    fn succeeded(&mut self) {
        *self = Self::default();
    }

    /// Whether a start may be tried at `now`.
    fn allows(&self, now: Instant) -> bool {
        self.retry_at.is_none_or(|at| now >= at)
    }
}

/// A request that is being served: `busy` while it exists.
struct InFlight<'a>(&'a ServiceState);

impl<'a> InFlight<'a> {
    fn new(state: &'a ServiceState) -> Self {
        state.in_flight.fetch_add(1, Ordering::Relaxed);
        Self(state)
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::Relaxed);
        // The end of a long request is a use too.
        self.0.idle.touch(Instant::now());
    }
}

/// What a start or unload did to the child, for the idle watch.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reaped {
    Nothing,
    Idle,
    Dead,
}

impl ServiceState {
    pub(crate) fn new(settings: ChildSettings, launches: Vec<Launch>, idle_timeout: Option<Duration>) -> Self {
        Self {
            settings,
            launches,
            http: crate::http::Clients::new().expect("the HTTP clients").ai,
            session: RwLock::new(None),
            in_flight: AtomicUsize::new(0),
            resident: Resident::new(false),
            idle: IdleClock::new(Instant::now()),
            idle_timeout,
            dimension: AtomicUsize::new(0),
            start_backoff: parking_lot::Mutex::new(StartBackoff::default()),
            abort_start: AtomicBool::new(false),
        }
    }

    fn busy(&self) -> bool {
        self.in_flight.load(Ordering::Relaxed) > 0 || self.session.try_read().is_err()
    }

    /// The session, held for reading, with a child that runs in it: the one
    /// there is, or one this call starts. The calls that arrive while a start
    /// is on wait for it (the write lock) and use its child; a child that has
    /// died or was found wedged is killed and replaced.
    async fn acquire(&self) -> Result<RwLockReadGuard<'_, Option<EmbeddingChild>>, StartFailed> {
        self.idle.touch(Instant::now());
        let read = self.session.read().await;
        if read.as_ref().is_some_and(EmbeddingChild::is_alive) {
            return Ok(read);
        }
        drop(read);
        let mut write = self.session.write().await;
        if !write.as_ref().is_some_and(EmbeddingChild::is_alive) {
            // The mirror first: if this call is dropped while the old child is
            // being ended, the mirror does not keep its number.
            self.resident.mark_loaded(false);
            if let Some(gone) = write.take() {
                gone.shutdown().await;
            }
            if !self.start_backoff.lock().allows(Instant::now()) {
                return Err(StartFailed);
            }
            let start = child::start_child(&self.launches, &self.settings, &self.http, &self.abort_start);
            // A model on the CPU takes nothing of a device: no process of the
            // driver's list is its own.
            let started = if self.settings.gpu_layers == 0 { start.await } else { self.resident.find_device_pid(start, EmbeddingChild::pid).await };
            self.resident.mark_session(started.as_ref().and_then(EmbeddingChild::pid));
            let Some(started) = started else {
                // A start that an unload ended is not a child that cannot load.
                if !self.abort_start.load(Ordering::Relaxed) {
                    self.start_backoff.lock().failed(Instant::now());
                }
                return Err(StartFailed);
            };
            self.start_backoff.lock().succeeded();
            *write = Some(started);
            self.idle.touch(Instant::now());
        }
        Ok(tokio::sync::RwLockWriteGuard::downgrade(write))
    }

    /// End the child, after the requests that are in flight. The memory is back
    /// when this returns.
    async fn unload(&self) {
        // A start that holds the lock (the model is loading) is ended, not
        // waited for: it would hold the lock for as long as the child takes.
        self.abort_start.store(true, Ordering::Relaxed);
        let mut write = self.session.write().await;
        self.abort_start.store(false, Ordering::Relaxed);
        self.resident.mark_loaded(false);
        if let Some(child) = write.take() {
            child.shutdown().await;
        }
    }

    /// The idle watch's one look at `now`: the child is ended when nothing
    /// uses it and it has not been used for the timeout, or when it is not
    /// running any more. Never waits for a request in flight.
    pub(crate) async fn reap_idle(&self, now: Instant) -> Reaped {
        let Ok(mut write) = self.session.try_write() else {
            return Reaped::Nothing;
        };
        let reaped = match write.as_ref() {
            None => return Reaped::Nothing,
            Some(child) if !child.is_alive() => Reaped::Dead,
            Some(_) if self.idle.is_due(self.idle_timeout, now) => Reaped::Idle,
            Some(_) => return Reaped::Nothing,
        };
        self.resident.mark_loaded(false);
        if let Some(child) = write.take() {
            child.shutdown().await;
        }
        reaped
    }

    /// Ends the child when the service ends.
    async fn stop(&self) {
        self.unload().await;
    }
}

/// The child could not be started (its reason is in the log).
#[derive(Debug)]
struct StartFailed;

fn error(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (status, Json(json!({"error": {"code": code, "message": message.into()}}))).into_response()
}

fn start_failed() -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, "failed", "the embedding model could not be loaded")
}

async fn status(State(state): State<Arc<ServiceState>>) -> Json<Value> {
    // Lock-free by design (the module's note). A child that is not running any
    // more is not loaded, though the idle watch has not cleared it yet.
    let loaded = match state.session.try_read() {
        Ok(session) => session.as_ref().is_some_and(EmbeddingChild::is_alive),
        Err(_) => state.resident.is_loaded(),
    };
    Json(json!({
        "status": "ok",
        "mode": "embedding",
        "enabled": state.settings.model.is_some() && !state.launches.is_empty(),
        "loaded": loaded,
        "busy": state.busy(),
        "model": state.settings.model.as_ref().and_then(|path| path.file_name()).and_then(|name| name.to_str()),
        "vram_bytes": state.resident.vram_bytes().await,
    }))
}

async fn load(State(state): State<Arc<ServiceState>>) -> Response {
    match state.acquire().await {
        Ok(session) => {
            drop(session);
            Json(json!({"status": "ok", "loaded": true, "busy": state.busy()})).into_response()
        }
        Err(StartFailed) => start_failed(),
    }
}

async fn unload(State(state): State<Arc<ServiceState>>) -> Json<Value> {
    // Unlike `status`, this one waits for the lock: the caller (the group
    // scheduler) needs the memory actually freed before it hands the GPU over.
    state.unload().await;
    Json(json!({"status": "ok"}))
}

async fn about() -> Json<Value> {
    Json(json!({
        "engine": "llama.cpp",
        "version": "",
        "model": "BAAI/bge-m3 (GGUF, Q8_0)",
        "license": "MIT",
        "credits": [
            {"text": "BGE M3-Embedding: Multi-Lingual, Multi-Functionality, Multi-Granularity Text Embeddings Through Self-Knowledge Distillation (BAAI, MIT License; GGUF by ggml-org)", "url": "https://huggingface.co/BAAI/bge-m3"},
            {"text": "llama.cpp (ggml-org, MIT License)", "url": "https://github.com/ggml-org/llama.cpp"},
        ],
    }))
}

/// How many vectors the request asks for: `input` is a text or a list of
/// texts. A list of numbers (token ids) is not one: the model is asked in
/// text.
fn inputs_asked(request: &Value) -> Result<usize, &'static str> {
    match request.get("input") {
        Some(Value::String(_)) => Ok(1),
        Some(Value::Array(items)) if items.is_empty() => Err("input is an empty list"),
        Some(Value::Array(items)) if items.len() > INPUTS_MAX => Err("input has more texts than one request may carry"),
        Some(Value::Array(items)) if items.iter().all(Value::is_string) => Ok(items.len()),
        _ => Err("input is a text or a list of texts"),
    }
}

async fn embeddings(State(state): State<Arc<ServiceState>>, body: Bytes) -> Response {
    let expected = match serde_json::from_slice::<Value>(&body) {
        Ok(request) => match inputs_asked(&request) {
            Ok(expected) => expected,
            Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request", message),
        },
        Err(_) => return error(StatusCode::BAD_REQUEST, "invalid_request", "the body is not JSON"),
    };
    // A child that is found gone as the call is made is started again, once:
    // nothing of the call was done.
    for attempt in 0..2 {
        let session = match state.acquire().await {
            Ok(session) => session,
            Err(StartFailed) => return start_failed(),
        };
        let _in_flight = InFlight::new(&state);
        let Some(child) = session.as_ref() else {
            return start_failed();
        };
        let sent = state
            .http
            .post(child.url("/v1/embeddings"))
            .bearer_auth(child.key())
            .header(header::CONTENT_TYPE, "application/json")
            .timeout(CALL_TIMEOUT)
            .body(body.clone())
            .send()
            .await;
        let response = match sent {
            Ok(response) => response,
            Err(failure) => {
                // Not answering: dead, or wedged. The next call starts another.
                if failure.is_connect() || failure.is_timeout() || !child.is_alive() {
                    child.mark_broken();
                }
                if failure.is_connect() && attempt == 0 {
                    continue;
                }
                tracing::warn!(error = %failure, "the embedding child did not answer");
                return error(StatusCode::BAD_GATEWAY, "failed", "the embedding model did not answer");
            }
        };
        return relay(&state, response, expected).await;
    }
    error(StatusCode::BAD_GATEWAY, "failed", "the embedding model did not answer")
}

/// The child's answer, passed on when it is the vectors asked for.
async fn relay(state: &ServiceState, response: reqwest::Response, expected: usize) -> Response {
    let status = response.status();
    if !status.is_success() {
        let said = crate::http::read_error_body(response).await;
        let said: String = said.trim().chars().take(300).collect();
        // What the caller sent and the model refused is the caller's to fix.
        let (code, message) = match status.as_u16() {
            400 | 413 | 422 => (status, format!("the embedding model refused the texts: {said}")),
            _ => (StatusCode::BAD_GATEWAY, format!("the embedding model failed: {said}")),
        };
        let code_name = if code == StatusCode::BAD_GATEWAY { "failed" } else if code == StatusCode::PAYLOAD_TOO_LARGE { "too_large" } else { "invalid_request" };
        return error(code, code_name, message);
    }
    let body = match crate::http::read_capped(response, crate::http::AI_RESPONSE_MAX_BYTES).await {
        Ok(body) if !body.truncated => body.bytes,
        Ok(_) => return error(StatusCode::BAD_GATEWAY, "failed", "the embedding model's answer is too large"),
        Err(_) => return error(StatusCode::BAD_GATEWAY, "failed", "the embedding model's answer could not be read"),
    };
    let checked = serde_json::from_slice::<Value>(&body)
        .map_err(|_| "is not JSON".to_string())
        .and_then(|payload| crate::embedding_server::parse(&payload, expected).map_err(|failure| failure.to_string()))
        .and_then(|embedded| {
            let size = embedded.vectors.first().map_or(0, Vec::len);
            match state.dimension.compare_exchange(0, size, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => Ok(()),
                Err(known) if known == size => Ok(()),
                Err(known) => Err(format!("has vectors of {size} numbers, not the {known} the model gave before")),
            }
        });
    match checked {
        Ok(()) => ([(header::CONTENT_TYPE, "application/json")], body).into_response(),
        Err(why) => {
            tracing::warn!(%why, "the embedding model's answer is not the vectors asked for");
            error(StatusCode::BAD_GATEWAY, "failed", format!("the embedding model's answer {why}"))
        }
    }
}

pub(crate) fn router(state: Arc<ServiceState>) -> Router {
    Router::new()
        .route("/api/ai/status", get(status))
        .route("/api/ai/load", post(load))
        .route("/api/ai/unload", post(unload))
        .route("/api/ai/about", get(about))
        .route("/v1/embeddings", post(embeddings))
        .layer(DefaultBodyLimit::max(REQUEST_MAX_BYTES))
        .with_state(state)
}

/// `AI_EMBEDDING_MODEL_IDLE_TIMEOUT` in seconds: how long the model may be
/// unused before it is unloaded; 0 or less never unloads it.
fn idle_timeout_from_env() -> Option<Duration> {
    let seconds = match crate::env::env_raw("AI_EMBEDDING_MODEL_IDLE_TIMEOUT") {
        None => DEFAULT_IDLE_SECONDS,
        Some(value) if value.trim().is_empty() => DEFAULT_IDLE_SECONDS,
        Some(value) => value.trim().parse::<i64>().unwrap_or_else(|_| {
            crate::env::warn_unreadable("AI_EMBEDDING_MODEL_IDLE_TIMEOUT", &value, "a whole number of seconds");
            DEFAULT_IDLE_SECONDS
        }),
    };
    u64::try_from(seconds).ok().filter(|seconds| *seconds > 0).map(Duration::from_secs)
}

/// The idle watch: every `interval`, one look ([`ServiceState::reap_idle`]).
pub(crate) async fn watch_idle(state: Arc<ServiceState>, interval: Duration) {
    loop {
        tokio::time::sleep(interval).await;
        match state.reap_idle(Instant::now()).await {
            Reaped::Idle => tracing::info!("the embedding model was not used for a while; unloaded"),
            Reaped::Dead => tracing::warn!("the embedding child had ended; cleared"),
            Reaped::Nothing => {}
        }
    }
}

/// Starts the service and runs it until a stop is requested. `stop` is taken
/// by the caller before anything else is done (`StopSignal::install`), so a
/// stop that comes during the start — the probes of the binaries take seconds —
/// ends it at once instead of being dropped (early-sigterm-and-probe-warn-2026-11-15.md).
pub async fn run(stop: crate::process::StopSignal) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let port = crate::ai_services::port("embedding").expect("deploy/ai-services.json gives the embedding service a port");
    serve(stop, port, child::select_launches, crate::native_binaries::cancel_probes).await
}

/// The service on the loopback `port` (0: any), with the `llama-server`
/// binaries `select` finds. Blocking: `select` runs off the runtime. A stop
/// that comes before it is done gives it up, and `abandon` is called to make
/// it end (it is the probes' own cancel: a process-wide flag).
async fn serve(
    stop: crate::process::StopSignal,
    port: u16,
    select: impl FnOnce() -> Vec<Launch> + Send + 'static,
    abandon: impl FnOnce(),
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let settings = ChildSettings::from_env();
    // Once, here, not at every start of the child: the probe starts the binary.
    let Some(launches) = crate::process::blocking_unless_stopped(&stop, select).await? else {
        // The probe's program is ended (it checks this) and waited for by the
        // caller's runtime, which does not end before the thread does.
        abandon();
        tracing::info!("embedding service: stop requested while starting; not started");
        return Ok(());
    };
    let idle_timeout = idle_timeout_from_env();
    tracing::info!(idle_timeout_seconds = idle_timeout.map(|timeout| timeout.as_secs()), "embedding service: the model is loaded on the first request");
    let state = Arc::new(ServiceState::new(settings, launches, idle_timeout));
    tokio::spawn(watch_idle(state.clone(), IDLE_CHECK_INTERVAL));

    // The loopback only, whatever the deployment: it asks for no key. Its
    // port is the list's (`deploy/ai-services.json`), where the router's row and
    // the setup's loopback guard read it: not a setting.
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    tracing::info!(port = listener.local_addr()?.port(), "embedding service listening on the loopback");
    serve_state(stop, state, listener).await
}

/// Serves `state` on `listener` until a stop is requested, then ends its child.
async fn serve_state(stop: crate::process::StopSignal, state: Arc<ServiceState>, listener: tokio::net::TcpListener) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // On a stop request the server stops taking connections, and a child that a
    // request is still waiting for is given up; the child is ended after the
    // requests that are in flight. If they do not end in 5 s the service returns
    // without them, and the kernel kills the child with it (`die_with_the_service`).
    let serving = axum::serve(listener, router(state.clone())).with_graceful_shutdown({
        let (stop, state) = (stop.clone(), state.clone());
        async move {
            stop.requested().await;
            tracing::info!("embedding service: stop requested");
            state.abort_start.store(true, Ordering::Relaxed);
        }
    });
    tokio::select! {
        served = serving => served?,
        () = async { stop.requested().await; tokio::time::sleep(STOP_GRACE).await } => {
            tracing::warn!("embedding service: requests were still running {}s after the stop; ending", STOP_GRACE.as_secs());
            return Ok(());
        }
    }
    state.stop().await;
    Ok(())
}

/// How long the requests in flight are given after a stop request.
const STOP_GRACE: Duration = Duration::from_secs(5);
