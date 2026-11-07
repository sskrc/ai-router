//! Standalone whisper transcription service.
//!
//! It listens on the loopback only and asks for no key: who may connect is
//! the loopback guard's (the setup's nftables), and another node reaches it
//! through the AI gateway, which checks the key (ai-backend-api-keys-2026-10-28.md).
//! It reads what a request carries and nothing of the caller's files.
//!
//! Always-on HTTP API that manages a `whisper-server` child process: the
//! model is loaded by spawning the child (POST /api/ai/load or lazily on the
//! first request) and evicted by killing it (POST /api/ai/unload) — process
//! exit is a hard guarantee that the memory is back. Transcriptions are
//! handled strictly one at a time; concurrent callers queue on the session
//! lock. Liveness (`/api/ai/status`) must never queue there: a transcription
//! holds the lock for its whole run, so a status poll waiting on it would
//! hang for up to an hour and make the service look dead while it is working.

use axum::extract::{DefaultBodyLimit, Multipart, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;
use uuid::Uuid;

mod runtime;

pub(crate) use runtime::{transcription_looks_degenerate, WhisperRuntime, WhisperServerSession};

struct ServiceState {
    runtime: WhisperRuntime,
    /// Also serves as the inference lock: held for the whole transcription,
    /// so requests run one at a time in arrival order.
    session: Mutex<Option<WhisperServerSession>>,
    /// Mirrors `session.is_some()` so liveness polls can report whether the
    /// model is resident without taking the inference lock.
    loaded: AtomicBool,
    /// The pid of the whisper-server child that holds the model (0 when none),
    /// kept outside the lock for the same reason: `status` says what the model
    /// takes of the device.
    child_pid: AtomicU32,
    /// The number the driver gives the child, found when it began to use the
    /// device (a unit in its own PID namespace does not know the host's
    /// number for it); 0 when not found.
    device_pid: AtomicU32,
}

impl ServiceState {
    /// Record the session state after every mutation, so `status` never has
    /// to look inside the lock.
    fn mark_loaded(&self, loaded: bool) {
        self.loaded.store(loaded, Ordering::Relaxed);
        if !loaded {
            self.child_pid.store(0, Ordering::Relaxed);
            self.device_pid.store(0, Ordering::Relaxed);
        }
    }

    /// Starts the whisper-server child, and finds which process of the driver's
    /// list it is: the one that was not there before it started.
    async fn start_session(&self) -> Option<WhisperServerSession> {
        let before = crate::gpu_memory::compute_pids().await;
        let session = self.runtime.start_server().await;
        let found = match (&session, before) {
            (Some(_), Some(before)) => crate::gpu_memory::compute_pids().await.and_then(|after| crate::gpu_memory::the_new_pid(&before, &after)),
            _ => None,
        };
        self.device_pid.store(found.unwrap_or(0), Ordering::Relaxed);
        session
    }

    /// [`Self::mark_loaded`] for a session just started (or none).
    fn mark_session(&self, session: &Option<WhisperServerSession>) {
        self.child_pid.store(session.as_ref().and_then(|session| session.child.id()).unwrap_or(0), Ordering::Relaxed);
        self.loaded.store(session.is_some(), Ordering::Relaxed);
    }
}

async fn status(State(state): State<Arc<ServiceState>>) -> Result<impl IntoResponse, (StatusCode, String)> {
    // Lock-free by design: `try_lock` only reports whether a transcription is
    // in flight, and `loaded` is a mirror kept outside the lock. Waiting on
    // the lock here is what made this endpoint hang mid-transcription.
    let busy = state.session.try_lock().is_err();
    let loaded = state.loaded.load(Ordering::Relaxed);
    // What the model takes of the device: the child's, which only a loaded
    // model has. `null` when the machine cannot say (no NVIDIA tool, or the
    // child is not in the tool's view).
    let pids: Vec<u32> = [state.child_pid.load(Ordering::Relaxed), state.device_pid.load(Ordering::Relaxed)].into_iter().filter(|pid| *pid != 0).collect();
    let vram_bytes = if loaded && !pids.is_empty() { crate::gpu_memory::process_memory(&pids).await } else { None };
    Ok(Json(json!({
        "status": "ok",
        "mode": "whisper",
        "enabled": state.runtime.is_enabled(),
        "loaded": loaded,
        "busy": busy,
        "model": state.runtime.model_path(),
        "vram_bytes": vram_bytes,
    })))
}

async fn load(State(state): State<Arc<ServiceState>>) -> Result<impl IntoResponse, (StatusCode, String)> {
    // A transcription in flight already implies a resident model, so answer
    // immediately instead of queueing behind it for the whole run.
    let Ok(mut session) = state.session.try_lock() else {
        return Ok(Json(json!({"status": "ok", "loaded": true, "busy": true})));
    };
    if session.is_none() {
        *session = state.start_session().await;
    }
    let loaded = session.is_some();
    state.mark_session(&session);
    Ok(Json(
        json!({"status": "ok", "loaded": loaded, "busy": false}),
    ))
}

async fn unload(State(state): State<Arc<ServiceState>>) -> Result<impl IntoResponse, (StatusCode, String)> {
    // Unlike `load`, this one does wait for the lock: the caller (the group
    // scheduler) needs the memory actually freed before handing the GPU over.
    let mut session = state.session.lock().await;
    if let Some(active) = session.take() {
        // Killing the child is the hard memory-eviction guarantee.
        active.shutdown().await;
    }
    state.mark_loaded(false);
    Ok(Json(json!({"status": "ok"})))
}

async fn transcribe(
    State(state): State<Arc<ServiceState>>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if !state.runtime.is_enabled() {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "whisper model is not configured".to_string(),
        ));
    }

    // Persist the uploaded media to a temp file (any container format; the
    // runtime normalizes it with ffmpeg).
    let mut media_path: Option<crate::scratch::ScratchPath> = None;
    let mut suffix = ".bin".to_string();
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?
    {
        if field.name() != Some("file") {
            continue;
        }
        if let Some(file_name) = field.file_name() {
            if let Some(extension) = std::path::Path::new(file_name)
                .extension()
                .and_then(|value| value.to_str())
            {
                suffix = format!(".{extension}");
            }
        }
        // Removed however this request ends — a client that disconnects
        // mid-upload or mid-transcription drops this future, and the file
        // used to stay (PA-104). On the data disk, not the tmpfs (PA-103).
        let path = crate::scratch::ScratchPath::new(
            crate::scratch::work_dir(WORK_KIND).join(format!("whisper-svc-{}{suffix}", Uuid::new_v4())),
        );
        let mut file = tokio::fs::File::create(path.path())
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        // Chunk-by-chunk: a multi-GB video must not be buffered in memory
        // (the body limit allows 8GB), or the RSS spike takes the host down
        // with it.
        loop {
            let chunk = match field.chunk().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(error) => {
                    return Err((StatusCode::BAD_REQUEST, error.to_string()));
                }
            };
            if let Err(error) = file.write_all(&chunk).await {
                return Err((StatusCode::INTERNAL_SERVER_ERROR, error.to_string()));
            }
        }
        file.flush()
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        media_path = Some(path);
        break;
    }
    let Some(media_scratch) = media_path else {
        return Err((
            StatusCode::BAD_REQUEST,
            "multipart field 'file' is required".to_string(),
        ));
    };
    let media_path = media_scratch.path().to_path_buf();

    // One transcription at a time; the child server is started lazily and
    // stays resident until an explicit unload.
    let mut session = state.session.lock().await;
    if session.is_none() {
        *session = state.start_session().await;
        state.mark_session(&session);
    }
    let outcome = match session.as_ref() {
        Some(active) => {
            let result = state
                .runtime
                .transcribe_via_server(active, &media_path)
                .await;
            if result.is_err() {
                // The child may be wedged; kill it so the next request
                // starts fresh, then fall back to the CLI for this one.
                if let Some(active) = session.take() {
                    active.shutdown().await;
                    state.mark_loaded(false);
                }
            }
            result
        }
        None => Err("whisper-server failed to start".to_string()),
    };
    let outcome = match outcome {
        // whisper-server's decoder state degrades across requests: the same
        // audio that decodes fine on a fresh server collapses into one
        // hallucinated phrase per window after a few files. Treat a
        // degenerate result like a failure — kill the server so the next
        // file starts clean, and redo this file via the CLI.
        Ok(result) if transcription_looks_degenerate(&result) => {
            tracing::warn!(
                "whisper service: server output looks like a repetition loop; restarting the server and using the CLI fallback"
            );
            if let Some(active) = session.take() {
                active.shutdown().await;
                state.mark_loaded(false);
            }
            match state
                .runtime
                .transcribe_media_file(&media_path, "upload", "media")
                .await
            {
                Ok(cli_result) => Ok(cli_result),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "whisper service: CLI fallback failed; keeping the server output"
                    );
                    Ok(result)
                }
            }
        }
        Ok(result) => Ok(result),
        Err(server_error) => {
            tracing::warn!(error = %server_error, "whisper service: server path failed; using the CLI fallback");
            state
                .runtime
                .transcribe_media_file(&media_path, "upload", "media")
                .await
        }
    };
    drop(session);
    drop(media_scratch);

    match outcome {
        Ok(result) => Ok(Json(serde_json::to_value(result).unwrap_or_default())),
        Err(error) => Err((StatusCode::INTERNAL_SERVER_ERROR, error)),
    }
}

/// The working directory for received media (`$AI_ROUTER_DATA_DIR/tmp/whisper`).
const WORK_KIND: &str = "whisper";

fn router(state: Arc<ServiceState>) -> Router {
    Router::new()
        .route("/api/ai/status", get(status))
        .route("/api/ai/load", post(load))
        .route("/api/ai/unload", post(unload))
        .route("/api/ai/transcribe", post(transcribe))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024 * 1024))
        .with_state(state)
}

pub async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // What a previous run left behind (it was killed mid-request).
    crate::scratch::clear_work_dir(WORK_KIND);
    let state = Arc::new(ServiceState {
        // Its whisper-server children are on the loopback and take no token.
        runtime: WhisperRuntime::from_env(crate::http::Clients::new(None)?.ai),
        session: Mutex::new(None),
        loaded: AtomicBool::new(false),
        child_pid: AtomicU32::new(0),
        device_pid: AtomicU32::new(0),
    });

    let app = router(state);

    // The loopback only, whatever the deployment: it asks for no key. Its
    // port is the list's (`deploy/ai-services.json`), as the setup's routes
    // and loopback guard read it: not a setting.
    let port = crate::ai_services::port("whisper").expect("deploy/ai-services.json gives the whisper service a port");
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    tracing::info!(port, "whisper service listening on the loopback");
    // On a stop request the server stops taking connections and the running
    // transcription's child dies with its request (`kill_on_drop`); the caller
    // sees a failure and tries again later.
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            crate::process::stop_requested().await;
            tracing::info!("whisper service: stop requested");
            // A transcription can run for minutes: do not wait for it.
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                crate::scratch::clear_work_dir(WORK_KIND);
                std::process::exit(0);
            });
        })
        .await?;
    crate::scratch::clear_work_dir(WORK_KIND);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn test_state() -> Arc<ServiceState> {
        Arc::new(ServiceState {
            runtime: WhisperRuntime::from_env(crate::http::Clients::new(None).unwrap().ai),
            session: Mutex::new(None),
            loaded: AtomicBool::new(true),
            child_pid: AtomicU32::new(0),
            device_pid: AtomicU32::new(0),
        })
    }

    async fn body_json(response: axum::response::Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body");
        serde_json::from_slice(&bytes).expect("json body")
    }

    /// The regression this endpoint existed to fail: `status` used to take the
    /// inference lock, so a transcription (up to an hour) made the liveness
    /// probe hang and the service read as dead while it was working.
    #[tokio::test]
    async fn status_answers_while_a_transcription_holds_the_lock() {
        let state = test_state();
        let held = state.session.lock().await;

        let response = tokio::time::timeout(
            Duration::from_secs(1),
            status(State(state.clone())),
        )
        .await
        .expect("status must not wait on the inference lock")
        .expect("status must succeed");

        let payload = body_json(response.into_response()).await;
        assert_eq!(payload["busy"], serde_json::json!(true));
        assert_eq!(payload["loaded"], serde_json::json!(true));
        drop(held);
    }

    /// `load` is a no-op while a transcription runs (the model is resident by
    /// definition), so it reports busy instead of queueing for the whole run.
    #[tokio::test]
    async fn load_reports_busy_instead_of_waiting() {
        let state = test_state();
        let held = state.session.lock().await;

        let response = tokio::time::timeout(
            Duration::from_secs(1),
            load(State(state.clone())),
        )
        .await
        .expect("load must not wait on the inference lock")
        .expect("load must succeed");

        let payload = body_json(response.into_response()).await;
        assert_eq!(payload["busy"], serde_json::json!(true));
        drop(held);
    }

    /// The lifecycle every AI service keeps (`/api/ai/status`, `load`,
    /// `unload`), as `docs/ai-service-lifecycle.json` gives it. The Python
    /// ai-worker's test reads the same file: the two implementations stay two
    /// (whisper is Rust on purpose), the agreement is the example
    /// (ai-worker-lifecycle-contract-2026-10-30.md).
    #[tokio::test]
    async fn it_keeps_the_lifecycle_the_shared_example_gives() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use tower::ServiceExt;

        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/ai-service-lifecycle.json");
        let contract: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("the shared example")).expect("json");
        let scenarios = contract["scenarios"].as_array().expect("scenarios");
        assert!(scenarios.len() >= 3, "the example lost its scenarios");

        for scenario in scenarios {
            let name = scenario["name"].as_str().expect("name");
            let state = test_state();
            state.mark_loaded(scenario["initially"]["loaded"].as_bool().expect("initially.loaded"));
            let app = router(state.clone());
            for step in scenario["steps"].as_array().expect("steps") {
                let request = step["request"].as_str().expect("request");
                let (method, uri) = match request {
                    "status" => (Method::GET, "/api/ai/status"),
                    "load" => (Method::POST, "/api/ai/load"),
                    "unload" => (Method::POST, "/api/ai/unload"),
                    other => panic!("{name}: unknown request {other}"),
                };
                let response = app
                    .clone()
                    .oneshot(Request::builder().method(method).uri(uri).body(Body::empty()).unwrap())
                    .await
                    .expect("response");
                assert_eq!(response.status(), StatusCode::OK, "{name}: {request}");
                let body = body_json(response).await;
                for (field, value) in step["expect"].as_object().expect("expect") {
                    assert_eq!(&body[field], value, "{name}: {request}: {field} in {body}");
                }
                if request == "status" {
                    assert!(body["loaded"].is_boolean(), "{name}: loaded is a bool in {body}");
                    assert!(body.get("busy").is_none_or(|busy| busy.is_boolean()), "{name}: busy is a bool in {body}");
                }
            }
            assert_eq!(
                state.loaded.load(Ordering::Relaxed),
                scenario["finally"]["loaded"].as_bool().expect("finally.loaded"),
                "{name}: the model's state at the end"
            );
        }
    }
}
