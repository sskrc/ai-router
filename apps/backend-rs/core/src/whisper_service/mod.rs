//! Standalone whisper transcription service.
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
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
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
    internal_token: Option<String>,
}

impl ServiceState {
    /// Record the session state after every mutation, so `status` never has
    /// to look inside the lock.
    fn mark_loaded(&self, loaded: bool) {
        self.loaded.store(loaded, Ordering::Relaxed);
    }
}

fn check_token(state: &ServiceState, headers: &HeaderMap) -> Result<(), (StatusCode, String)> {
    let Some(expected) = state.internal_token.as_deref() else {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "Internal API token is not configured".to_string(),
        ));
    };
    let provided = headers
        .get(crate::http::INTERNAL_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    // Constant-time like every other token check in the tree
    // (`api::util::internal_token_matches`, ai-worker's `hmac.compare_digest`):
    // a plain `!=` short-circuits on the first differing byte.
    if !crate::util::constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        return Err((StatusCode::FORBIDDEN, "Invalid internal token".to_string()));
    }
    Ok(())
}

async fn status(
    headers: HeaderMap,
    State(state): State<Arc<ServiceState>>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    check_token(&state, &headers)?;
    // Lock-free by design: `try_lock` only reports whether a transcription is
    // in flight, and `loaded` is a mirror kept outside the lock. Waiting on
    // the lock here is what made this endpoint hang mid-transcription.
    let busy = state.session.try_lock().is_err();
    Ok(Json(json!({
        "status": "ok",
        "mode": "whisper",
        "enabled": state.runtime.is_enabled(),
        "loaded": state.loaded.load(Ordering::Relaxed),
        "busy": busy,
        "model": state.runtime.model_path(),
    })))
}

async fn load(
    headers: HeaderMap,
    State(state): State<Arc<ServiceState>>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    check_token(&state, &headers)?;
    // A transcription in flight already implies a resident model, so answer
    // immediately instead of queueing behind it for the whole run.
    let Ok(mut session) = state.session.try_lock() else {
        return Ok(Json(json!({"status": "ok", "loaded": true, "busy": true})));
    };
    if session.is_none() {
        *session = state.runtime.start_server().await;
    }
    let loaded = session.is_some();
    state.mark_loaded(loaded);
    Ok(Json(
        json!({"status": "ok", "loaded": loaded, "busy": false}),
    ))
}

async fn unload(
    headers: HeaderMap,
    State(state): State<Arc<ServiceState>>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    check_token(&state, &headers)?;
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
    headers: HeaderMap,
    State(state): State<Arc<ServiceState>>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    check_token(&state, &headers)?;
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
        *session = state.runtime.start_server().await;
        state.mark_loaded(session.is_some());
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

/// The working directory for received media (`$RAG_DATA_DIR/tmp/whisper`).
const WORK_KIND: &str = "whisper";

pub async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // What a previous run left behind (it was killed mid-request).
    crate::scratch::clear_work_dir(WORK_KIND);
    let state = Arc::new(ServiceState {
        // Its whisper-server children are on the loopback and take no token.
        runtime: WhisperRuntime::from_env(crate::http::Clients::new(None, None)?.ai),
        session: Mutex::new(None),
        loaded: AtomicBool::new(false),
        // AI-side service: it verifies what the backend sends, and the
        // backend now sends the AI-node token.
        internal_token: crate::http::ai_internal_api_token_from_env(),
    });

    let app = Router::new()
        .route("/api/ai/status", get(status))
        .route("/api/ai/load", post(load))
        .route("/api/ai/unload", post(unload))
        .route("/api/ai/transcribe", post(transcribe))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024 * 1024))
        .with_state(state);

    let host = crate::env::env_string("WHISPER_SERVICE_HOST", "127.0.0.1");
    // Its port is the list's (`deploy/ai-services.json`), as the setup's
    // routes and loopback guard read it: not a setting.
    let port = crate::ai_services::port("whisper").expect("deploy/ai-services.json gives the whisper service a port");
    let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
    tracing::info!(host, port, "whisper service listening");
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
            runtime: WhisperRuntime::from_env(crate::http::Clients::new(None, None).unwrap().ai),
            session: Mutex::new(None),
            loaded: AtomicBool::new(true),
            internal_token: Some("test-token".to_string()),
        })
    }

    fn authorized_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("X-Internal-Token", "test-token".parse().unwrap());
        headers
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
            status(authorized_headers(), State(state.clone())),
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
            load(authorized_headers(), State(state.clone())),
        )
        .await
        .expect("load must not wait on the inference lock")
        .expect("load must succeed");

        let payload = body_json(response.into_response()).await;
        assert_eq!(payload["busy"], serde_json::json!(true));
        drop(held);
    }

    #[tokio::test]
    async fn status_rejects_a_wrong_token() {
        let state = test_state();
        let mut headers = HeaderMap::new();
        headers.insert("X-Internal-Token", "nope".parse().unwrap());
        let error = status(headers, State(state)).await.err().expect("rejected");
        assert_eq!(error.0, StatusCode::FORBIDDEN);
    }
}
