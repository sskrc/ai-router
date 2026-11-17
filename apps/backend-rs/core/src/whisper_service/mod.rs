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

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Multipart, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use std::convert::Infallible;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::sync::{mpsc, Mutex};
use uuid::Uuid;

mod runtime;

use crate::child_service::Resident;

pub(crate) use runtime::{
    transcription_looks_degenerate, WhisperRuntime, WhisperServerSession, WhisperTranscribeOptions,
};
use runtime::{build_pcm_wav_header, inspect_pcm_wav, resample_to_transcription_wav};

struct ServiceState {
    runtime: WhisperRuntime,
    /// Also serves as the inference lock: held for the whole transcription,
    /// so requests run one at a time in arrival order.
    session: Mutex<Option<WhisperServerSession>>,
    /// What `status` says without the inference lock: whether the model is
    /// resident (mirrors `session.is_some()`) and what its child takes of the
    /// device (`child_service`).
    resident: Resident,
}

impl ServiceState {
    /// Record the session state after every mutation, so `status` never has
    /// to look inside the lock.
    fn mark_loaded(&self, loaded: bool) {
        self.resident.mark_loaded(loaded);
    }

    /// Starts the whisper-server child, and finds which process of the driver's
    /// list it is: the one that was not there before it started.
    async fn start_session(&self) -> Option<WhisperServerSession> {
        self.resident.find_device_pid(self.runtime.start_server(), |session| session.child.id()).await
    }

    /// [`Self::mark_loaded`] for a session just started (or none).
    fn mark_session(&self, session: &Option<WhisperServerSession>) {
        self.resident.mark_session(session.as_ref().and_then(|session| session.child.id()));
    }
}

async fn status(State(state): State<Arc<ServiceState>>) -> Result<impl IntoResponse, (StatusCode, String)> {
    // Lock-free by design: `try_lock` only reports whether a transcription is
    // in flight, and `loaded` is a mirror kept outside the lock. Waiting on
    // the lock here is what made this endpoint hang mid-transcription.
    let busy = state.session.try_lock().is_err();
    let loaded = state.resident.is_loaded();
    // What the model takes of the device: the child's, which only a loaded
    // model has. `null` when the machine cannot say (no NVIDIA tool, or the
    // child is not in the tool's view).
    let vram_bytes = state.resident.vram_bytes().await;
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

/// Streaming window size: 15 seconds of 16 kHz mono 16-bit PCM (480 KB).
const STREAM_WINDOW_BYTES: u64 = 15 * (crate::transcription::TRANSCRIPTION_SAMPLE_RATE as u64) * 2;

fn sse_frame(event: &str, data: &serde_json::Value) -> Bytes {
    Bytes::from(format!("event: {event}\ndata: {data}\n\n"))
}

async fn run_once(
    state: &ServiceState,
    session: &mut Option<WhisperServerSession>,
    media_path: &std::path::Path,
    options: &WhisperTranscribeOptions<'_>,
) -> Result<crate::transcription::TranscriptionResult, String> {
    if session.is_none() {
        *session = state.start_session().await;
        state.mark_session(session);
    }
    let outcome = match session.as_ref() {
        Some(active) => {
            let result = state
                .runtime
                .transcribe_via_server(active, media_path, options)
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
    match outcome {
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
                .transcribe_media_file(media_path, "upload", "media", options)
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
                .transcribe_media_file(media_path, "upload", "media", options)
                .await
        }
    }
}

async fn emit_result_deltas(
    tx: &mpsc::Sender<Bytes>,
    result: &crate::transcription::TranscriptionResult,
) -> bool {
    if result.chunks.is_empty() {
        if !result.text.is_empty() {
            let frame = sse_frame("delta", &json!({"type": "delta", "delta": result.text}));
            if tx.send(frame).await.is_err() {
                return false;
            }
        }
        return true;
    }
    for chunk in &result.chunks {
        let frame = sse_frame(
            "delta",
            &json!({"type": "delta", "delta": chunk.text, "chunk": chunk}),
        );
        if tx.send(frame).await.is_err() {
            return false;
        }
    }
    true
}

async fn run_streaming(
    state: Arc<ServiceState>,
    media_scratch: crate::scratch::ScratchPath,
    language: Option<String>,
    prompt: Option<String>,
    tx: mpsc::Sender<Bytes>,
) {
    let media_path = media_scratch.path().to_path_buf();
    let options = WhisperTranscribeOptions {
        language: language.as_deref(),
        prompt: prompt.as_deref(),
    };

    // Normalize to 16 kHz mono PCM WAV once if needed so we can slice windows
    // in pure Rust without spawning ffmpeg per window.
    let mut _resampled_scratch: Option<crate::scratch::ScratchPath> = None;
    let (wav_path, wav_info) = if let Some(info) = inspect_pcm_wav(&media_path) {
        (media_path.clone(), Some(info))
    } else {
        let resampled = crate::scratch::ScratchPath::new(
            crate::scratch::work_dir(WORK_KIND)
                .join(format!("whisper-stream-{}.wav", Uuid::new_v4())),
        );
        match resample_to_transcription_wav(&media_path, resampled.path()).await {
            Ok(()) => {
                let info = inspect_pcm_wav(resampled.path());
                let path = resampled.path().to_path_buf();
                _resampled_scratch = Some(resampled);
                (path, info)
            }
            Err(error) => {
                let _ = tx
                    .send(sse_frame("error", &json!({"type": "error", "message": error})))
                    .await;
                return;
            }
        }
    };

    let mut session = state.session.lock().await;
    if tx.is_closed() {
        return;
    }

    let Some(info) = wav_info.filter(|info| info.data_len > STREAM_WINDOW_BYTES) else {
        // Short audio (<= 15s): single inference, emit each segment/chunk as delta then done.
        match run_once(&state, &mut session, &wav_path, &options).await {
            Ok(result) => {
                if emit_result_deltas(&tx, &result).await {
                    let _ = tx
                        .send(sse_frame("done", &json!({"type": "done", "result": result})))
                        .await;
                }
            }
            Err(error) => {
                let _ = tx
                    .send(sse_frame("error", &json!({"type": "error", "message": error})))
                    .await;
            }
        }
        return;
    };

    // Long audio (> 15s): slice into 15-second PCM windows and stream each window as it completes.
    if session.is_none() {
        *session = state.start_session().await;
        state.mark_session(&session);
    }
    let mut file = match tokio::fs::File::open(&wav_path).await {
        Ok(file) => file,
        Err(error) => {
            let _ = tx
                .send(sse_frame(
                    "error",
                    &json!({"type": "error", "message": format!("failed to open wav: {error}")}),
                ))
                .await;
            return;
        }
    };

    let mut all_chunks = Vec::new();
    let mut all_texts: Vec<String> = Vec::new();
    let mut detected_language = language.clone().unwrap_or_default();
    let mut model = state.runtime.model_path().unwrap_or_default();
    let mut device = String::new();
    let mut offset: u64 = 0;

    while offset < info.data_len {
        if tx.is_closed() {
            return;
        }
        let chunk_len = (info.data_len - offset).min(STREAM_WINDOW_BYTES) as usize;
        if let Err(error) = file
            .seek(std::io::SeekFrom::Start(info.data_offset + offset))
            .await
        {
            let _ = tx
                .send(sse_frame(
                    "error",
                    &json!({"type": "error", "message": format!("wav seek failed: {error}")}),
                ))
                .await;
            return;
        }
        let mut buf = Vec::with_capacity(44 + chunk_len);
        buf.extend_from_slice(&build_pcm_wav_header(chunk_len as u32));
        buf.resize(44 + chunk_len, 0);
        if let Err(error) = file.read_exact(&mut buf[44..]).await {
            let _ = tx
                .send(sse_frame(
                    "error",
                    &json!({"type": "error", "message": format!("wav read failed: {error}")}),
                ))
                .await;
            return;
        }

        let window_offset_secs =
            offset as f64 / (crate::transcription::TRANSCRIPTION_SAMPLE_RATE as f64 * 2.0);
        let window_prompt = match (&prompt, all_texts.last()) {
            (Some(base), _) => Some(base.as_str()),
            (None, Some(prev)) => Some(prev.as_str()),
            (None, None) => None,
        };
        let window_options = WhisperTranscribeOptions {
            language: options.language,
            prompt: window_prompt,
        };

        let window_res = match session.as_ref() {
            Some(active) => {
                let res = state
                    .runtime
                    .transcribe_wav_bytes_via_server(active, buf, &window_options)
                    .await;
                if res.is_err() {
                    if let Some(active) = session.take() {
                        active.shutdown().await;
                        state.mark_loaded(false);
                    }
                }
                res
            }
            None => Err("whisper-server failed to start".to_string()),
        };

        let mut window_result = match window_res {
            Ok(res) => res,
            Err(error) => {
                // Fall back to whole-file CLI for remaining audio if server failed.
                if offset == 0 {
                    match state
                        .runtime
                        .transcribe_media_file(&wav_path, "upload", "media", &options)
                        .await
                    {
                        Ok(cli_res) => {
                            if emit_result_deltas(&tx, &cli_res).await {
                                let _ = tx
                                    .send(sse_frame(
                                        "done",
                                        &json!({"type": "done", "result": cli_res}),
                                    ))
                                    .await;
                            }
                            return;
                        }
                        Err(cli_err) => {
                            let _ = tx
                                .send(sse_frame(
                                    "error",
                                    &json!({"type": "error", "message": cli_err}),
                                ))
                                .await;
                            return;
                        }
                    }
                }
                let _ = tx
                    .send(sse_frame("error", &json!({"type": "error", "message": error})))
                    .await;
                return;
            }
        };

        if detected_language.is_empty() && !window_result.language.is_empty() {
            detected_language = window_result.language.clone();
        }
        if !window_result.model.is_empty() {
            model = window_result.model.clone();
        }
        if !window_result.device.is_empty() {
            device = window_result.device.clone();
        }

        window_result = window_result.shifted(window_offset_secs);
        if !window_result.text.is_empty() {
            all_texts.push(window_result.text.clone());
        }
        if !emit_result_deltas(&tx, &window_result).await {
            return;
        }
        all_chunks.extend(window_result.chunks);
        offset += chunk_len as u64;
    }

    let full_text = if all_texts.is_empty() {
        String::new()
    } else if runtime::is_cjk_language(&detected_language) {
        all_texts.join("")
    } else {
        all_texts.join(" ")
    };
    let final_result = crate::transcription::TranscriptionResult {
        text: full_text,
        language: detected_language,
        provider: "whisper.cpp".to_string(),
        model,
        device,
        chunks: all_chunks,
        warnings: Vec::new(),
    };
    let _ = tx
        .send(sse_frame(
            "done",
            &json!({"type": "done", "result": final_result}),
        ))
        .await;
}

async fn transcribe(
    State(state): State<Arc<ServiceState>>,
    mut multipart: Multipart,
) -> Result<Response, (StatusCode, String)> {
    if !state.runtime.is_enabled() {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "whisper model is not configured".to_string(),
        ));
    }

    // Persist the uploaded media to a temp file (any container format; the
    // runtime normalizes it with ffmpeg when not already 16 kHz mono PCM WAV).
    let mut media_path: Option<crate::scratch::ScratchPath> = None;
    let mut suffix = ".bin".to_string();
    let mut language: Option<String> = None;
    let mut prompt: Option<String> = None;
    let mut stream = false;

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?
    {
        match field.name() {
            Some("file") if media_path.is_none() => {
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
                    crate::scratch::work_dir(WORK_KIND)
                        .join(format!("whisper-svc-{}{suffix}", Uuid::new_v4())),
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
            }
            Some("language") => {
                let val = field
                    .text()
                    .await
                    .map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?;
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    language = Some(trimmed.to_string());
                }
            }
            Some("prompt") => {
                let val = field
                    .text()
                    .await
                    .map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?;
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    prompt = Some(trimmed.to_string());
                }
            }
            Some("stream") => {
                let val = field
                    .text()
                    .await
                    .map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?;
                match val.trim() {
                    "true" => stream = true,
                    "false" | "" => stream = false,
                    _ => {
                        return Err((
                            StatusCode::BAD_REQUEST,
                            "multipart field 'stream' must be 'true' or 'false'".to_string(),
                        ));
                    }
                }
            }
            _ => continue,
        }
    }
    let Some(media_scratch) = media_path else {
        return Err((
            StatusCode::BAD_REQUEST,
            "multipart field 'file' is required".to_string(),
        ));
    };

    if stream {
        let (tx, rx) = mpsc::channel::<Bytes>(32);
        tokio::spawn(run_streaming(state, media_scratch, language, prompt, tx));
        let body_stream = futures::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|frame| (Ok::<Bytes, Infallible>(frame), rx))
        });
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-store")
            .header("x-accel-buffering", "no")
            .body(Body::from_stream(body_stream))
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()));
    }

    let media_path = media_scratch.path().to_path_buf();
    let options = WhisperTranscribeOptions {
        language: language.as_deref(),
        prompt: prompt.as_deref(),
    };

    // One transcription at a time; the child server is started lazily and
    // stays resident until an explicit unload.
    let mut session = state.session.lock().await;
    let outcome = run_once(&state, &mut session, &media_path, &options).await;
    drop(session);
    drop(media_scratch);

    match outcome {
        Ok(result) => Ok(Json(serde_json::to_value(result).unwrap_or_default()).into_response()),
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

pub async fn run(stop: crate::process::StopSignal) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // What a previous run left behind (it was killed mid-request).
    crate::scratch::clear_work_dir(WORK_KIND);
    let state = Arc::new(ServiceState {
        // Its whisper-server children are on the loopback and take no token.
        runtime: WhisperRuntime::from_env(crate::http::Clients::new()?.ai),
        session: Mutex::new(None),
        resident: Resident::new(false),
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
    // sees a failure and tries again later. `stop` was taken before the start
    // began, so a request that came during it is still here.
    let serving = axum::serve(listener, app).with_graceful_shutdown({
        let stop = stop.clone();
        async move {
            stop.requested().await;
            tracing::info!("whisper service: stop requested");
        }
    });
    tokio::select! {
        served = serving => served?,
        // A transcription can run for minutes: do not wait for it.
        () = async { stop.requested().await; tokio::time::sleep(std::time::Duration::from_secs(5)).await } => {}
    }
    crate::scratch::clear_work_dir(WORK_KIND);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn test_state() -> Arc<ServiceState> {
        Arc::new(ServiceState {
            runtime: WhisperRuntime::from_env(crate::http::Clients::new().unwrap().ai),
            session: Mutex::new(None),
            resident: Resident::new(true),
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
                state.resident.is_loaded(),
                scenario["finally"]["loaded"].as_bool().expect("finally.loaded"),
                "{name}: the model's state at the end"
            );
        }
    }
}
