//! A job whose caller goes away in the moment its engine takes it (ai-router-job-cancel-race-2026-11-01.md).
//!
//! The engine here answers behind a gate: the request reaches the real mock
//! engine at once, so the engine has made its job, and the answer that carries
//! the job's id is held until the test lets it through. The caller leaves in
//! between, so the order is fixed by the test and not by how loaded the machine
//! is. The engine's job has to go all the same.

use crate::testing::{Env, WIDE_FILES};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use ai_router_core::ai_service_client::mock::{wav_bytes, Behavior, MockEngine};
use ai_router_core::ai_service_client::mock_turbo::{MockTurbo, TurboBehavior};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

/// Forwards every request to the engine; the answer to a request that starts
/// a job (`POST /api/ai/separate`, `POST /api/ai/generate`) waits for a permit.
struct Gate {
    upstream: String,
    client: reqwest::Client,
    /// Answers of starts that the engine has made and the gate holds.
    held: AtomicUsize,
    permits: Semaphore,
}

impl Gate {
    async fn start(upstream: &str) -> (Arc<Self>, String) {
        let gate = Arc::new(Self {
            upstream: upstream.to_string(),
            client: ai_router_core::http::Clients::new().expect("the AI client").ai,
            held: AtomicUsize::new(0),
            permits: Semaphore::new(0),
        });
        let app = axum::Router::new().fallback(forward).layer(axum::extract::DefaultBodyLimit::disable()).with_state(gate.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the gate");
        let url = format!("http://{}", listener.local_addr().expect("the gate's address"));
        tokio::spawn(async move { axum::serve(listener, app).await });
        (gate, url)
    }

    /// Lets one held answer through.
    fn open(&self) {
        self.permits.add_permits(1);
    }

    /// Waits until the engine has taken a job and its answer is held.
    async fn held(&self) {
        for _ in 0..1200 {
            if self.held.load(Ordering::SeqCst) >= 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the job never reached the engine");
    }
}

async fn forward(State(gate): State<Arc<Gate>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX).await.expect("the body of a request to the engine");
    let path = parts.uri.path_and_query().map(|path| path.as_str()).unwrap_or("/");
    let mut upstream = gate.client.request(parts.method.clone(), format!("{}{path}", gate.upstream)).body(body);
    for (name, value) in &parts.headers {
        if name != header::HOST && name != header::CONTENT_LENGTH {
            upstream = upstream.header(name, value);
        }
    }
    let answer = upstream.send().await.expect("the engine answers the gate");
    let (status, headers) = (answer.status(), answer.headers().clone());
    let bytes = answer.bytes().await.expect("the engine's answer");
    if parts.method == axum::http::Method::POST && matches!(parts.uri.path(), "/api/ai/separate" | "/api/ai/generate") {
        gate.held.fetch_add(1, Ordering::SeqCst);
        gate.permits.acquire().await.expect("the gate is open").forget();
    }
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = status;
    for (name, value) in &headers {
        if name != header::CONTENT_LENGTH && name != header::TRANSFER_ENCODING {
            response.headers_mut().insert(name, value.clone());
        }
    }
    response
}

struct Rig {
    env: Env,
    engine: MockEngine,
    gate: Arc<Gate>,
}

async fn rig() -> Rig {
    let engine = MockEngine::start().await;
    // Long enough that the engine's job would run on for ever.
    engine.set(Behavior { polls_to_finish: 100_000, ..Behavior::default() });
    let (gate, url) = Gate::start(&engine.url).await;
    let env = Env::new(json!([
        {"service": "separator", "url": url, "id": "sep", "group": "g1"},
        {"service": "music-gen", "url": url, "id": "music", "group": "g2"}
    ]));
    Rig { env, engine, gate }
}

/// The caller goes away while the engine's answer is held, then the answer is let through, and the router is waited for to be done with the job.
async fn leave_while_the_answer_is_held(r: &Rig, token: &str, spec: Value, input: Option<(&str, &[u8])>) {
    let stream = r.env.job_stream(token, spec, input).await;
    assert_eq!(stream.status(), StatusCode::OK);
    r.gate.held().await;
    assert_eq!(r.engine.jobs(), 1, "the engine has the job, and the router has not heard its id");
    drop(stream);
    r.gate.open();
    // The job's task is over when it gives its place back; what it leaves on the engine is what is looked at.
    for _ in 0..400 {
        if r.engine.jobs() == 0 && r.env.state.jobs.running() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(r.engine.jobs(), 0, "the engine's job was deleted, so it does not go on with the GPU for nobody");
    assert_eq!(r.env.state.jobs.running(), 0);
}

#[tokio::test]
async fn a_separation_deleted_as_the_engine_takes_it_does_not_leave_the_engines_job() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    leave_while_the_answer_is_held(&r, &token, json!({"kind": "separation", "model": "sep"}), Some(("song.wav", &wav_bytes(24_000)))).await;
    assert_eq!(r.engine.requests("separate"), 1);
    assert!(std::fs::read_dir(r.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0) == 0, "nothing of the work stays on the disk");
}

#[tokio::test]
async fn a_music_job_deleted_as_the_engine_takes_it_does_not_leave_the_engines_job() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    leave_while_the_answer_is_held(&r, &token, json!({"kind": "music", "model": "music", "params": {"tags": "pop", "lyrics": "la"}}), None).await;
    assert_eq!(r.engine.requests("generate"), 1);
}

/// The same for YuE2-Turbo (yue2-turbo-cancel-race-2026-11-01.md): the mock holds the answer that carries the job's id, the job is deleted in between, and the job Turbo made is stopped by its id.
#[tokio::test]
async fn a_turbo_job_deleted_as_turbo_takes_it_does_not_leave_turbos_job() {
    const KEY: &str = "a-key-of-sixteen-chars";
    for covering in [false, true] {
        let turbo = MockTurbo::start(KEY).await;
        // Long enough that Turbo's job would run on for ever.
        turbo.set(TurboBehavior { polls_to_finish: 100_000, ..TurboBehavior::default() });
        turbo.hold_answers();
        let env = Env::new(json!([{"service": "yue2-turbo", "url": turbo.url, "id": "turbo", "group": "g3", "api_key": KEY}]));
        let token = env.token("app", WIDE_FILES);
        let sound = wav_bytes(24_000);
        let (spec, input) = if covering {
            (json!({"kind": "cover", "params": {"tags": "rock", "lyrics": "[verse]\nla"}}), Some(("song.wav", sound.as_slice())))
        } else {
            (json!({"kind": "music", "model": "turbo", "params": {"tags": "pop", "lyrics": "[verse]\nla"}}), None)
        };
        let stream = env.job_stream(&token, spec, input).await;
        assert_eq!(stream.status(), StatusCode::OK);
        for _ in 0..1200 {
            if turbo.held() >= 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(turbo.jobs(), 1, "Turbo has the job, and the router has not heard its id (covering: {covering})");
        drop(stream);
        tokio::time::sleep(Duration::from_millis(100)).await;
        turbo.release();
        for _ in 0..400 {
            if turbo.cancelled_jobs() == 1 && env.state.jobs.running() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(turbo.cancelled_jobs(), 1, "the job Turbo made was stopped, so it does not go on with the GPU for nobody (covering: {covering})");
        assert_eq!(env.state.jobs.running(), 0);
    }
}
