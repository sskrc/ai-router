//! The embeddings API against an embedding service made in the tests (it speaks
//! `/v1/embeddings` and `/api/ai/status`): the answer's shape and its
//! `model`, the batches of sixteen, the order of the callers, the model that is
//! unloaded like any other, the windows, and what is refused.

use super::*;
use crate::api::{self, AppState};
use crate::completion::Serving;
use crate::db::Db;
use crate::liveness::Liveness;
use crate::policy::Policy;
use crate::tokens;
use axum::body::Body;
use axum::extract::State as AxumState;
use axum::http::{HeaderMap, Request};
use axum::routing::{get, post};
use axum::Router;
use parking_lot::Mutex;
use ai_router_core::arbiter::gpu::GpuGroups;
use ai_router_core::arbiter::models::Evictor;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tower::ServiceExt;

// ------------------------------------------------------------ the server

/// What the embedding server was asked, and how it answers.
#[derive(Clone, Default)]
struct Fake {
    /// The texts of each call, in the order the calls arrived.
    calls: Arc<Mutex<Vec<Vec<String>>>>,
    /// While it has no permit, a call is held after it is noted (one batch in
    /// flight, for the test to put others behind it).
    gate: Option<Arc<Semaphore>>,
    /// The status it answers every call with, when it is not a success.
    refuse: Arc<Mutex<Option<u16>>>,
    /// The model it says made the vectors.
    says_model: Option<&'static str>,
    paths: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn gated() -> Self {
        Self { gate: Some(Arc::new(Semaphore::new(0))), ..Self::default() }
    }

    fn calls(&self) -> Vec<Vec<String>> {
        self.calls.lock().clone()
    }

    /// The first text of each call: which batch of which request it was.
    fn firsts(&self) -> Vec<String> {
        self.calls().iter().map(|call| call[0].clone()).collect()
    }
}

/// The number in a text ("a17" is 17): the vector of a text says which it is.
fn number_in(text: &str) -> f32 {
    text.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0.0)
}

async fn embeddings_of(AxumState(fake): AxumState<Fake>, Json(body): Json<Value>) -> Response {
    let texts: Vec<String> = body["input"].as_array().unwrap().iter().map(|text| text.as_str().unwrap().to_string()).collect();
    assert_eq!((body["encoding_format"].as_str(), body["embd_normalize"].as_i64()), (Some("float"), Some(2)), "the call the setup's server is given");
    fake.calls.lock().push(texts.clone());
    if let Some(gate) = &fake.gate {
        gate.acquire().await.unwrap().forget();
    }
    if let Some(status) = *fake.refuse.lock() {
        return (StatusCode::from_u16(status).unwrap(), "input is too large").into_response();
    }
    let data: Vec<Value> = texts.iter().enumerate().map(|(index, text)| json!({"object": "embedding", "index": index, "embedding": [number_in(text), 0.1, -0.25]})).collect();
    let mut answer = json!({"object": "list", "data": data, "usage": {"prompt_tokens": texts.len(), "total_tokens": texts.len()}});
    if let Some(model) = fake.says_model {
        answer["model"] = json!(model);
    }
    Json(answer).into_response()
}

async fn status_of(AxumState(fake): AxumState<Fake>) -> Response {
    fake.paths.lock().push("/api/ai/status".to_string());
    match *fake.refuse.lock() {
        Some(status) => (StatusCode::from_u16(status).unwrap(), "no").into_response(),
        None => Json(json!({"status": "ok", "loaded": false})).into_response(),
    }
}

async fn serve_fake(fake: Fake) -> String {
    let app = Router::new()
        .route("/v1/embeddings", post(embeddings_of))
        .route("/api/ai/status", get(status_of))
        .fallback(|uri: axum::http::Uri, AxumState(fake): AxumState<Fake>| async move {
            fake.paths.lock().push(uri.path().to_string());
            StatusCode::NOT_FOUND
        })
        .with_state(fake);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

// ------------------------------------------------------------ the router

struct Env {
    app: Router,
    state: AppState,
    token: String,
}

const POLICY: &str = r#"{"models": ["*"], "services": ["embedding"], "max_class": "interactive", "concurrency": {"interactive": 50, "user_job": 50, "batch": 50}, "rate_per_minute": 1000}"#;

fn bge(url: &str) -> Value {
    json!({"service": "embedding", "url": url, "id": "bge", "group": "g1", "model": "bge-m3"})
}

fn env_in(rows: Value, policy: &str, gpu: &'static GpuGroups, configure: impl FnOnce(&mut Serving)) -> Env {
    let db = Db::open_in_memory();
    crate::endpoints::replace(&db, &crate::endpoints::parse(&rows.to_string()).unwrap()).unwrap();
    let (_, secret) = tokens::create(&db, "app", Policy::parse(policy).unwrap()).unwrap();
    let mut serving = Serving::new(ai_router_core::http::Clients::new().unwrap().llm(), gpu, Default::default());
    configure(&mut serving);
    let state = AppState::testing(db, Arc::new(Liveness::default()), Arc::new(serving));
    Env { app: api::router(state.clone()), state, token: secret.expose().to_string() }
}

fn env(rows: Value, policy: &str) -> Env {
    env_in(rows, policy, crate::windows::test_groups(), |_| {})
}

async fn post_to(app: &Router, token: &str, path: &str, headers: &[(&str, &str)], body: Value) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().method("POST").uri(path).header("authorization", format!("Bearer {token}")).header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app.clone().oneshot(request.body(Body::from(body.to_string())).unwrap()).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 26).await.unwrap();
    (parts.status, parts.headers, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn embed(env: &Env, headers: &[(&str, &str)], body: Value) -> (StatusCode, HeaderMap, Value) {
    let (status, headers, text) = post_to(&env.app, &env.token, "/v1/embeddings", headers, body).await;
    (status, headers, serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn code(body: &Value) -> Option<&str> {
    body["error"]["code"].as_str()
}

fn texts(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|index| format!("{prefix}{index}")).collect()
}

/// How many uses of the embedding model the arbiter's table shows, and its
/// size; none when the table has no row of it (it is not loaded).
fn embedding_in(env: &Env) -> Option<(usize, Option<u64>)> {
    env.state.serving.gpu.snapshot().into_iter().flat_map(|group| group.models).find(|shown| shown.service == "embedding").map(|shown| (shown.users, shown.size))
}

/// What the arbiter was asked to unload, as `service/model`.
#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

#[async_trait::async_trait]
impl Evictor for Recorder {
    async fn evict(&self, key: &ModelKey) -> bool {
        self.0.lock().push(format!("{}/{}", key.service, key.model));
        true
    }
}

fn gpu_with(recorder: &Arc<Recorder>) -> &'static GpuGroups {
    let gpu: &'static GpuGroups = Box::leak(Box::new(GpuGroups::default()));
    gpu.set_evictor(recorder.clone());
    gpu
}

async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..400 {
        if done() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}

// ------------------------------------------------------------------ tests

/// The answer is OpenAI's: a list in the order of the texts, the model of the
/// row, the tokens, and which row answered in which class.
#[tokio::test]
async fn the_answer_is_openais_with_the_rows_model() {
    let fake = Fake { says_model: Some("bge-m3-file.gguf"), ..Fake::default() };
    let env = env(json!([bge(&serve_fake(fake.clone()).await)]), POLICY);
    let (status, headers, body) = embed(&env, &[], json!({"model": "bge", "input": ["a7", "a3"]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!((body["object"].as_str(), body["model"].as_str()), (Some("list"), Some("bge-m3")), "the row's model, not the file the server loaded");
    let data = body["data"].as_array().unwrap();
    assert_eq!(data.iter().map(|item| (item["object"].as_str().unwrap(), item["index"].as_u64().unwrap(), item["embedding"][0].as_f64().unwrap())).collect::<Vec<_>>(), [("embedding", 0, 7.0), ("embedding", 1, 3.0)]);
    assert_eq!(data[0]["embedding"], json!([7.0, 0.1, -0.25]), "an f32 is written with the digits it has");
    assert_eq!((body["usage"]["prompt_tokens"].as_u64(), body["usage"]["total_tokens"].as_u64()), (Some(2), Some(2)));
    assert_eq!((headers.get("x-ai-row").unwrap().to_str().unwrap(), headers.get("x-ai-class").unwrap().to_str().unwrap()), ("bge", "interactive"));
    assert_eq!(headers.get("cache-control").unwrap(), "no-store");

    // A string is one text; the row's model may name it; with no model on the
    // row, the server's says; with neither, the row's id.
    let (status, _, body) = embed(&env, &[], json!({"model": "bge-m3", "input": "a1", "encoding_format": "float"})).await;
    assert_eq!((status, body["data"].as_array().map(Vec::len)), (StatusCode::OK, Some(1)), "{body}");
    let no_model = json!({"service": "embedding", "url": serve_fake(fake.clone()).await, "id": "plain", "group": "g1"});
    let (_, _, body) = embed(&self::env(json!([no_model.clone()]), POLICY), &[], json!({"model": "plain", "input": "x"})).await;
    assert_eq!(body["model"], "bge-m3-file.gguf");
    let silent = Fake::default();
    let no_model = json!({"service": "embedding", "url": serve_fake(silent).await, "id": "plain", "group": "g1"});
    let (_, _, body) = embed(&self::env(json!([no_model]), POLICY), &[], json!({"model": "plain", "input": "x"})).await;
    assert_eq!(body["model"], "plain");
}

/// What OpenAI's SDKs ask for by default: base64 of little-endian f32s.
#[tokio::test]
async fn base64_is_the_floats_bytes() {
    let env = env(json!([bge(&serve_fake(Fake::default()).await)]), POLICY);
    let (status, _, body) = embed(&env, &[], json!({"model": "bge", "input": ["a5"], "encoding_format": "base64"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let bytes = base64::engine::general_purpose::STANDARD.decode(body["data"][0]["embedding"].as_str().unwrap()).unwrap();
    let numbers: Vec<f32> = bytes.chunks(4).map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap())).collect();
    assert_eq!(numbers, [5.0, 0.1, -0.25]);
}

/// Sixteen texts to the server at a time, in order, and the answer holds them
/// all in the order they came.
#[tokio::test]
async fn a_large_request_goes_to_the_server_sixteen_at_a_time() {
    let fake = Fake::default();
    let env = env(json!([bge(&serve_fake(fake.clone()).await)]), POLICY);
    let (status, _, body) = embed(&env, &[], json!({"model": "bge", "input": texts("t", 40)})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fake.calls().iter().map(Vec::len).collect::<Vec<_>>(), [16, 16, 8]);
    let data = body["data"].as_array().unwrap();
    assert_eq!(data.iter().map(|item| item["embedding"][0].as_f64().unwrap() as usize).collect::<Vec<_>>(), (0..40).collect::<Vec<_>>());
    assert_eq!(data.iter().map(|item| item["index"].as_u64().unwrap() as usize).collect::<Vec<_>>(), (0..40).collect::<Vec<_>>());
    assert_eq!(body["usage"]["total_tokens"], 40);
}

/// A search's one query that comes in the middle of a request of many texts
/// is served at the end of the batch in flight, not at the end of the request:
/// the more urgent class takes the server's slot at each batch.
#[tokio::test]
async fn an_interactive_request_passes_the_rest_of_a_large_one() {
    let fake = Fake::gated();
    let env = env(json!([bge(&serve_fake(fake.clone()).await)]), POLICY);
    let big = tokio::spawn({
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { post_to(&app, &token, "/v1/embeddings", &[("x-ai-priority", "user_job")], json!({"model": "bge", "input": texts("a", 64)})).await }
    });
    wait_until("the first batch of the big request is at the server", || fake.calls().len() == 1).await;
    let query = tokio::spawn({
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { post_to(&app, &token, "/v1/embeddings", &[], json!({"model": "bge", "input": ["query7"]})).await }
    });
    wait_until("the query waits for the slot", || env.state.serving.engines.waiting_for(&queue_key(&crate::endpoints::load(&env.state.db).unwrap()[0])) == 1).await;
    fake.gate.as_ref().unwrap().add_permits(16);
    let (status, _, text) = query.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(fake.firsts(), ["a0", "query7"], "the query went next, ahead of the big request's second batch");
    assert!(!big.is_finished(), "the big request is not done");
    fake.gate.as_ref().unwrap().add_permits(100);
    let (status, _, text) = big.await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fake.firsts(), ["a0", "query7", "a16", "a32", "a48"]);
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["data"].as_array().unwrap().len(), 64);
}

/// Within a class the tokens take turns: the token that had the server last
/// goes behind the one that waits, however many requests it has waiting.
#[tokio::test]
async fn tokens_of_a_class_take_turns() {
    let fake = Fake::gated();
    let env = env(json!([bge(&serve_fake(fake.clone()).await)]), POLICY);
    let (_, other) = tokens::create(&env.state.db, "other", Policy::parse(POLICY).unwrap()).unwrap();
    let other = other.expose().to_string();
    let key = queue_key(&crate::endpoints::load(&env.state.db).unwrap()[0]);
    let spawn_as = |token: String, text: &'static str| {
        let app = env.app.clone();
        tokio::spawn(async move { post_to(&app, &token, "/v1/embeddings", &[], json!({"model": "bge", "input": [text]})).await })
    };
    let mut requests = vec![spawn_as(env.token.clone(), "h0")];
    wait_until("the first request is at the server", || fake.calls().len() == 1).await;
    for (index, (token, text)) in [(env.token.clone(), "a1"), (env.token.clone(), "a2"), (env.token.clone(), "a3"), (other, "b1")].into_iter().enumerate() {
        requests.push(spawn_as(token, text));
        wait_until("the request waits", || env.state.serving.engines.waiting_for(&key) == index + 1).await;
    }
    fake.gate.as_ref().unwrap().add_permits(1000);
    for request in requests {
        assert_eq!(request.await.unwrap().0, StatusCode::OK);
    }
    assert_eq!(fake.firsts(), ["h0", "b1", "a1", "a2", "a3"], "the token that had the server last waits behind the one that did not");
}

/// The embedding model is a model like the others: the call loads it into the
/// arbiter's table (the use is counted while the call is made and given back),
/// and the models that come and go on its group unload it as they unload each
/// other, one at a time while no size is known.
#[tokio::test]
async fn the_embedding_model_is_unloaded_for_another_model_like_any_other() {
    let recorder = Arc::new(Recorder::default());
    let gpu = gpu_with(&recorder);
    let env = env_in(json!([bge(&serve_fake(Fake::default()).await)]), POLICY, gpu, |_| {});
    assert_eq!(embedding_in(&env), None, "nothing is said before the first call");
    assert_eq!(embed(&env, &[], json!({"model": "bge", "input": "x"})).await.0, StatusCode::OK);
    assert_eq!(embedding_in(&env), Some((0, None)), "loaded by the call, its use given back, no size until its service says it");

    let (gemma, qwen) = (ModelKey::new("g1", "ollama", "gemma4"), ModelKey::new("g1", "ollama", "qwen"));
    drop(gpu.use_model(&gemma, LeaseClass::Interactive, Duration::ZERO).await.unwrap());
    assert_eq!(*recorder.0.lock(), ["embedding/"], "the embedding model went for the other, as any model does");
    assert_eq!(embedding_in(&env), None);
    assert_eq!(embed(&env, &[], json!({"model": "bge", "input": "y"})).await.0, StatusCode::OK, "and it is loaded again by the next call");
    assert_eq!(*recorder.0.lock(), ["embedding/", "ollama/gemma4"], "taking the room back from the model that went in for it");
    drop(gpu.use_model(&qwen, LeaseClass::Interactive, Duration::ZERO).await.unwrap());
    assert_eq!(*recorder.0.lock(), ["embedding/", "ollama/gemma4", "embedding/"]);
}

/// A call in flight keeps the model loaded: the model that wants the room waits
/// for the call, and unloads it after.
#[tokio::test]
async fn the_embedding_model_is_not_unloaded_under_a_call() {
    let recorder = Arc::new(Recorder::default());
    let gpu = gpu_with(&recorder);
    let fake = Fake::gated();
    let env = env_in(json!([bge(&serve_fake(fake.clone()).await)]), POLICY, gpu, |_| {});
    let call = tokio::spawn({
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { post_to(&app, &token, "/v1/embeddings", &[], json!({"model": "bge", "input": ["q1"]})).await }
    });
    wait_until("the call is at the service", || fake.calls().len() == 1).await;
    assert_eq!(embedding_in(&env), Some((1, None)), "the call's use");
    let gemma = ModelKey::new("g1", "ollama", "gemma4");
    assert!(gpu.use_model(&gemma, LeaseClass::Interactive, Duration::from_millis(100)).await.is_none(), "it waits for the call, then gives up");
    assert!(recorder.0.lock().is_empty(), "nothing was unloaded under the call");
    let waiter = tokio::spawn(async move { gpu.use_model(&gemma, LeaseClass::Interactive, Duration::from_secs(30)).await.map(|_| ()) });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!waiter.is_finished());
    fake.gate.as_ref().unwrap().add_permits(1);
    assert_eq!(call.await.unwrap().0, StatusCode::OK);
    waiter.await.unwrap().unwrap();
    assert_eq!(*recorder.0.lock(), ["embedding/"], "unloaded once the call was done");
}

/// A request of many texts keeps the model's use for the whole request, not one
/// per batch: with another model waiting for the room, the model is not unloaded
/// between two batches (it would be loaded again, waiting for the model that
/// took its place, and the vectors made so far would be lost to a 503).
#[tokio::test]
async fn a_large_request_keeps_the_model_between_its_batches() {
    let recorder = Arc::new(Recorder::default());
    let gpu = gpu_with(&recorder);
    let fake = Fake::gated();
    let env = env_in(json!([bge(&serve_fake(fake.clone()).await)]), POLICY, gpu, |_| {});
    let big = tokio::spawn({
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { post_to(&app, &token, "/v1/embeddings", &[("x-ai-priority", "user_job")], json!({"model": "bge", "input": texts("a", 40)})).await }
    });
    wait_until("the first batch is at the service", || fake.calls().len() == 1).await;
    // Another model of a more urgent class waits for the room, and holds it once it has it.
    let gemma = ModelKey::new("g1", "ollama", "gemma4");
    let (release, released) = tokio::sync::oneshot::channel::<()>();
    let waiter = tokio::spawn(async move {
        let used = gpu.use_model(&gemma, LeaseClass::Interactive, Duration::from_secs(30)).await?;
        let _ = released.await;
        drop(used);
        Some(())
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    fake.gate.as_ref().unwrap().add_permits(1);
    wait_until("the second batch reaches the service while the other model waits", || fake.calls().len() == 2).await;
    assert!(recorder.0.lock().is_empty(), "the model was not unloaded between the batches");
    assert!(!waiter.is_finished());
    fake.gate.as_ref().unwrap().add_permits(100);
    let (status, _, text) = big.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["data"].as_array().unwrap().len(), 40);
    wait_until("the waiting model took the room once the request was done", || recorder.0.lock().len() == 1).await;
    assert_eq!(*recorder.0.lock(), ["embedding/"]);
    let _ = release.send(());
    waiter.await.unwrap().unwrap();
}

/// The search's call keeps its place by class: it goes before a batch use of
/// another model that is waiting for the room, and behind a use of the
/// same class that was waiting first (it is queued like any model's).
#[tokio::test]
async fn a_search_is_queued_by_class_with_the_other_models() {
    let recorder = Arc::new(Recorder::default());
    let gpu = gpu_with(&recorder);
    let env = env_in(json!([bge(&serve_fake(Fake::default()).await)]), POLICY, gpu, |_| {});
    let (gemma, qwen) = (ModelKey::new("g1", "ollama", "gemma4"), ModelKey::new("g1", "ollama", "qwen"));
    let held = gpu.use_model(&gemma, LeaseClass::UserJob, Duration::ZERO).await.unwrap();
    let batch = tokio::spawn(async move {
        let used = gpu.use_model(&qwen, LeaseClass::Batch, Duration::from_secs(30)).await?;
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop(used);
        Some(())
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let search = tokio::spawn({
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { post_to(&app, &token, "/v1/embeddings", &[], json!({"model": "bge", "input": ["q1"]})).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(held);
    assert_eq!(search.await.unwrap().0, StatusCode::OK);
    assert!(!batch.is_finished(), "the batch waited behind the search");
    batch.await.unwrap().unwrap();
    assert_eq!(*recorder.0.lock(), ["ollama/gemma4", "embedding/"], "the search's embedding took the room first, and was unloaded for the batch's model");

    // Behind a waiter of its own class that came first.
    let held = gpu.use_model(&ModelKey::new("g1", "ollama", "other"), LeaseClass::Interactive, Duration::from_secs(5)).await.unwrap();
    let first = tokio::spawn(async move {
        let used = gpu.use_model(&ModelKey::new("g1", "ollama", "gemma4"), LeaseClass::Interactive, Duration::from_secs(30)).await?;
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop(used);
        Some(())
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let search = tokio::spawn({
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { post_to(&app, &token, "/v1/embeddings", &[], json!({"model": "bge", "input": ["q2"]})).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(held);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!search.is_finished(), "behind the model that was waiting first, in its class");
    first.await.unwrap().unwrap();
    assert_eq!(search.await.unwrap().0, StatusCode::OK);
}

/// The size is what the service says (the router's round gives it to the
/// arbiter), and counts in the group's budget like any model's: with it, the
/// embedding model (the one used longest ago) is the one unloaded for a model
/// that does not fit beside it; a row on the CPU is a group of its own, takes
/// nothing of the GPU's, and is never in the way.
#[tokio::test]
async fn the_embedding_models_size_counts_in_the_budget_unless_it_is_on_the_cpu() {
    const GB: u64 = 1 << 30;
    for (group, embedding_stays) in [("g1", false), ("cpu", true)] {
        let recorder = Arc::new(Recorder::default());
        let gpu = gpu_with(&recorder);
        gpu.set_budget("g1", Some(12 * GB), GB / 2);
        let row = json!({"service": "embedding", "url": serve_fake(Fake::default()).await, "id": "bge", "group": group, "model": "bge-m3"});
        let env = env_in(json!([row]), POLICY, gpu, |_| {});
        assert_eq!(embed(&env, &[], json!({"model": "bge", "input": "x"})).await.0, StatusCode::OK);
        let (gemma, qwen) = (ModelKey::new("g1", "ollama", "gemma4"), ModelKey::new("g1", "ollama", "qwen"));
        gpu.observe_size(&ModelKey::new(group, "embedding", ""), GB);
        gpu.observe_size(&gemma, 6 * GB);
        gpu.observe_size(&qwen, 5 * GB + GB / 2);
        drop(gpu.use_model(&gemma, LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        drop(gpu.use_model(&qwen, LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        let evicted = recorder.0.lock().clone();
        // g1: 1 + 6 + 5.5 = 12.5 > 11.5, so the embedding model, the oldest, goes and gemma4 stays.
        // cpu: 6 + 5.5 = 11.5 fits beside each other and the CPU's model is not asked.
        let want: &[&str] = if group == "g1" { &["embedding/"] } else { &[] };
        assert_eq!(evicted, want, "group {group}");
        assert!(gpu.is_loaded(&gemma) && gpu.is_loaded(&qwen), "both of the two stay");
        assert_eq!(gpu.is_loaded(&ModelKey::new(group, "embedding", "")), embedding_stays, "group {group}");
    }
}

/// Background work is taken under a window for the embedding row, and the
/// window holds the model's use; the request takes none beside it.
#[tokio::test]
async fn background_work_goes_through_a_window_of_the_row() {
    let fake = Fake::default();
    let env = env(json!([bge(&serve_fake(fake.clone()).await)]), POLICY);
    let body = json!({"model": "bge", "input": ["a1"]});
    let (status, headers, answer) = embed(&env, &[("x-ai-priority", "batch")], body.clone()).await;
    assert_eq!((status, code(&answer), headers.get("retry-after").map(|value| value.to_str().unwrap())), (StatusCode::TOO_MANY_REQUESTS, Some("window_required"), Some("5")));
    assert!(fake.calls().is_empty(), "nothing reached the server");

    let (status, _, text) = post_to(&env.app, &env.token, "/v1/windows", &[], json!({"work": {"row": "bge"}, "pending": 100, "wait_seconds": 1})).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let window: Value = serde_json::from_str(&text).unwrap();
    let id = window["window_id"].as_str().unwrap().to_string();
    assert_eq!(embedding_in(&env), Some((1, None)), "the window's use");
    let (status, headers, answer) = embed(&env, &[("x-ai-window", &id)], body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(headers.get("x-ai-class").unwrap(), "batch");
    assert_eq!(embedding_in(&env).map(|(users, _)| users), Some(1), "the window's use only");
    let (status, _, answer) = embed(&env, &[("x-ai-window", "win_nope")], body.clone()).await;
    assert_eq!((status, code(&answer)), (StatusCode::TOO_MANY_REQUESTS, Some("window_required")));
    let (status, _, answer) = embed(&env, &[("x-ai-window", &id), ("x-ai-priority", "interactive")], body).await;
    assert_eq!((status, code(&answer)), (StatusCode::BAD_REQUEST, Some("window_is_batch")));
}

/// A window for the embedding row needs room like any model's: while a model
/// of the group is in use there is none (`204`, ask again), and once it is
/// given back the window is given and the other model is unloaded for it.
#[tokio::test]
async fn a_window_for_the_embedding_row_waits_for_room_like_any_model() {
    let recorder = Arc::new(Recorder::default());
    let gpu = gpu_with(&recorder);
    let env = env_in(json!([bge(&serve_fake(Fake::default()).await)]), POLICY, gpu, |_| {});
    let gemma = ModelKey::new("g1", "ollama", "gemma4");
    let held = gpu.use_model(&gemma, LeaseClass::Interactive, Duration::ZERO).await.unwrap();
    let ask = json!({"work": {"row": "bge"}, "pending": 100, "wait_seconds": 1});
    let (status, _, text) = post_to(&env.app, &env.token, "/v1/windows", &[], ask.clone()).await;
    assert_eq!((status, text.as_str()), (StatusCode::NO_CONTENT, ""), "no room while gemma4 is in use");
    assert_eq!(embedding_in(&env), None, "the embedding model is not taken in beside it");
    assert!(recorder.0.lock().is_empty());
    drop(held);
    let (status, _, text) = post_to(&env.app, &env.token, "/v1/windows", &[], ask).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(*recorder.0.lock(), ["ollama/gemma4"], "gemma4 went for the window");
    assert_eq!(embedding_in(&env), Some((1, None)), "the window holds the model");
}

/// What is not a request, a token that may not, a row that is not there or
/// that the token has no leave to, is told by code.
#[tokio::test]
async fn what_is_refused_is_told_by_code() {
    let fake = Fake::default();
    let url = serve_fake(fake.clone()).await;
    let env = env(json!([bge(&url), {"service": "ollama", "url": "http://127.0.0.1:9", "model": "gemma4", "id": "chat", "group": "g1"}]), POLICY);
    let long: Vec<String> = texts("t", MAX_INPUTS + 1);
    for (body, status, why) in [
        (json!({"input": "x"}), 400, "invalid_model"),
        (json!({"model": "bge"}), 400, "invalid_input"),
        (json!({"model": "bge", "input": []}), 400, "invalid_input"),
        (json!({"model": "bge", "input": 5}), 400, "invalid_input"),
        (json!({"model": "bge", "input": [[1, 2, 3]]}), 400, "unsupported_input"),
        (json!({"model": "bge", "input": ["fine", "  "]}), 400, "empty_input"),
        (json!({"model": "bge", "input": long}), 400, "too_many_inputs"),
        (json!({"model": "bge", "input": "x", "dimensions": 256}), 400, "dimensions_not_supported"),
        (json!({"model": "bge", "input": "x", "encoding_format": "int8"}), 400, "unsupported_encoding_format"),
        (json!({"model": "nobody", "input": "x"}), 404, "model_not_found"),
        (json!({"model": "chat", "input": "x"}), 404, "model_not_found"),
    ] {
        let (got, _, answer) = embed(&env, &[], body.clone()).await;
        assert_eq!((got.as_u16(), code(&answer)), (status, Some(why)), "{body}");
    }
    assert!(fake.calls().is_empty(), "nothing of these reached the server");
    assert_eq!(post_to(&env.app, &env.token, "/v1/embeddings", &[], json!(7)).await.0, StatusCode::BAD_REQUEST);

    let narrow = |policy: &str| {
        let env = self::env(json!([bge(&url)]), policy);
        async move { embed(&env, &[], json!({"model": "bge", "input": "x"})).await }
    };
    let (status, _, answer) = narrow(r#"{"models": ["*"], "services": ["llm"]}"#).await;
    assert_eq!((status, code(&answer)), (StatusCode::FORBIDDEN, Some("service_not_allowed")));
    let (status, _, answer) = narrow(r#"{"models": ["other"], "services": ["embedding"]}"#).await;
    assert_eq!((status, code(&answer)), (StatusCode::NOT_FOUND, Some("model_not_found")), "a row the token has no leave to is not told apart from one that is not there");
    let (status, _, answer) = narrow(r#"{"models": ["*"], "services": ["embedding"], "concurrency": {"interactive": 0}}"#).await;
    assert_eq!((status, code(&answer)), (StatusCode::TOO_MANY_REQUESTS, Some("too_many_running")));
}

/// A server that refuses the texts is the caller's mistake; one that fails or
/// is known to be down is the server's.
#[tokio::test]
async fn a_failing_server_is_told_from_a_refusal_of_the_texts() {
    let fake = Fake::default();
    let url = serve_fake(fake.clone()).await;
    let env = env(json!([bge(&url)]), POLICY);
    let body = json!({"model": "bge", "input": ["a1"]});
    *fake.refuse.lock() = Some(400);
    let (status, _, answer) = embed(&env, &[], body.clone()).await;
    assert_eq!((status, code(&answer)), (StatusCode::BAD_REQUEST, Some("input_rejected")));
    *fake.refuse.lock() = Some(500);
    let (status, _, answer) = embed(&env, &[], body.clone()).await;
    assert_eq!((status, code(&answer)), (StatusCode::BAD_GATEWAY, Some("upstream_error")));
    assert!(!answer.to_string().contains("too large"), "what the server said is not passed on");
    assert_eq!(embedding_in(&env).map(|(users, _)| users), Some(0), "the use was given back");
    *fake.refuse.lock() = None;
    env.state.liveness.found("embedding", &url, crate::liveness::Reach::Down);
    let (status, headers, answer) = embed(&env, &[], body).await;
    assert_eq!((status, code(&answer), headers.get("retry-after").map(|value| value.to_str().unwrap())), (StatusCode::SERVICE_UNAVAILABLE, Some("model_down"), Some("5")));
}

/// A row is found by the model it names when the id is not it, and a row
/// that is down is passed over for one that is not.
#[tokio::test]
async fn a_model_name_finds_a_row_that_is_up() {
    let (a, b) = (Fake::default(), Fake::default());
    let (url_a, url_b) = (serve_fake(a.clone()).await, serve_fake(b.clone()).await);
    let rows = json!([
        {"service": "embedding", "url": url_a, "id": "first", "group": "g1", "model": "bge-m3"},
        {"service": "embedding", "url": url_b, "id": "second", "group": "g2", "model": "bge-m3"},
    ]);
    let env = env(rows, POLICY);
    env.state.liveness.found("embedding", &url_a, crate::liveness::Reach::Down);
    let (status, headers, _) = embed(&env, &[], json!({"model": "bge-m3", "input": "x"})).await;
    assert_eq!((status, headers.get("x-ai-row").unwrap().to_str().unwrap()), (StatusCode::OK, "second"));
    assert!(a.calls().is_empty() && b.calls().len() == 1);
    let (_, headers, _) = embed(&env, &[], json!({"model": "first", "input": "x"})).await;
    assert!(headers.get("x-ai-row").is_none(), "an id names its row, and that one is down");
}

/// A row the admin turned off is not chosen by its model name: the other row
/// takes it. Named by its id it is refused, even when another row's model has
/// that name; with every row off the request is `503 model_disabled`
/// (disable-switches-2026-11-25.md).
#[tokio::test]
async fn a_row_turned_off_is_skipped_by_model_and_refused_by_id() {
    use crate::disabled::{set, Kind};
    let (a, b) = (Fake::default(), Fake::default());
    let (url_a, url_b) = (serve_fake(a.clone()).await, serve_fake(b.clone()).await);
    let rows = json!([
        {"service": "embedding", "url": url_a, "id": "bge-m3", "group": "g1", "model": "bge-m3"},
        {"service": "embedding", "url": url_b, "id": "second", "group": "g2", "model": "bge-m3"},
    ]);
    let env = env(rows, POLICY);
    set(&env.state.db, Kind::Row, "second", true).unwrap();
    let (status, headers, _) = embed(&env, &[], json!({"model": "bge-m3", "input": "x"})).await;
    assert_eq!((status, headers.get("x-ai-row").unwrap().to_str().unwrap()), (StatusCode::OK, "bge-m3"));
    set(&env.state.db, Kind::Row, "second", false).unwrap();
    set(&env.state.db, Kind::Row, "bge-m3", true).unwrap();
    let (status, _, body) = embed(&env, &[], json!({"model": "bge-m3", "input": "x"})).await;
    assert_eq!((status, body["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("model_disabled")), "the id names the row that is off, not the other whose model has the name: {body}");
    assert_eq!(b.calls().len(), 0);
    set(&env.state.db, Kind::Row, "bge-m3", false).unwrap();
    set(&env.state.db, Kind::Group, "g1", true).unwrap();
    set(&env.state.db, Kind::Group, "g2", true).unwrap();
    let (status, _, body) = embed(&env, &[], json!({"model": "second", "input": "x"})).await;
    assert_eq!((status, body["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("model_disabled")));
}

/// The token's capabilities show the embedding rows with their model.
#[tokio::test]
async fn capabilities_name_the_embedding_model() {
    let env = env(json!([bge("http://127.0.0.1:9")]), POLICY);
    let response = env
        .app
        .clone()
        .oneshot(Request::builder().uri("/v1/capabilities").header("authorization", format!("Bearer {}", env.token)).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let capabilities: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!((capabilities["rows"][0]["service"].as_str(), capabilities["rows"][0]["kind"].as_str(), capabilities["rows"][0]["model"].as_str()), (Some("embedding"), Some("embedding"), Some("bge-m3")));
    assert_eq!(capabilities["services"][0]["kind"], "embedding");
}

use axum::response::{IntoResponse, Response};
use std::time::Duration;
