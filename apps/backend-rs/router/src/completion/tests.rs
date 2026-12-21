//! The compatible API against upstream servers of the three families, made in
//! the tests: each family a request comes in by against each a row speaks,
//! streamed and whole, tool calls, thoughts, bundles, classes, limits.

use super::*;
use crate::api::{self, AppState};
use crate::db::Db;
use crate::liveness::{Liveness, Reach};
use crate::policy::Policy;
use crate::tokens;
use axum::body::Body;
use axum::extract::State as AxumState;
use axum::http::Request;
use axum::routing::{get, post};
use axum::Router;
use futures::StreamExt;
use tower::ServiceExt;

// ---------------------------------------------------------------- upstreams

#[derive(Clone)]
struct Fake {
    received: Arc<Mutex<Vec<Value>>>,
    delay: Duration,
    /// The status the upstream fails with: 500 (`failing`), 400 (`refusing`).
    fail: Option<StatusCode>,
    /// An Anthropic upstream thinks, and signs it.
    signature: Option<&'static str>,
    /// How many requests are being answered at once.
    answering: Arc<std::sync::atomic::AtomicUsize>,
    /// The upstream cuts its reply at the length it was allowed.
    cut: bool,
    /// The `anthropic-beta` of each request an Anthropic upstream was sent.
    betas: Arc<Mutex<Vec<Option<String>>>>,
}

impl Fake {
    fn new() -> Self {
        Self { received: Arc::default(), delay: Duration::ZERO, fail: None, signature: None, answering: Arc::default(), cut: false, betas: Arc::default() }
    }

    fn slow(delay_ms: u64) -> Self {
        Self { delay: Duration::from_millis(delay_ms), ..Self::new() }
    }

    fn failing() -> Self {
        Self { fail: Some(StatusCode::INTERNAL_SERVER_ERROR), ..Self::new() }
    }

    /// Refuses the request itself, as a server refuses an image it cannot read.
    fn refusing() -> Self {
        Self { fail: Some(StatusCode::BAD_REQUEST), ..Self::new() }
    }

    fn cutting() -> Self {
        Self { cut: true, ..Self::new() }
    }

    fn signing(signature: &'static str) -> Self {
        Self { signature: Some(signature), ..Self::new() }
    }

    fn requests(&self) -> Vec<Value> {
        self.received.lock().clone()
    }

    async fn begin(&self, body: &Value) {
        self.received.lock().push(body.clone());
        tokio::time::sleep(self.delay).await;
    }
}

async fn serve_app(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

fn sse(events: Vec<Value>, done: bool) -> Response {
    let mut text: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
    if done {
        text.push_str("data: [DONE]\n\n");
    }
    Response::builder().header("content-type", "text/event-stream").body(Body::from(text)).unwrap()
}

async fn openai_chat(AxumState(fake): AxumState<Fake>, Json(body): Json<Value>) -> Response {
    fake.begin(&body).await;
    if let Some(status) = fake.fail {
        return (status, "boom").into_response();
    }
    if fake.cut {
        return if body["stream"] == true {
            sse(vec![json!({"choices": [{"delta": {"content": "hel"}}]}), json!({"choices": [{"delta": {}, "finish_reason": "length"}], "usage": {"prompt_tokens": 7, "completion_tokens": 3}})], true)
        } else {
            Json(json!({"choices": [{"message": {"role": "assistant", "content": "hel"}, "finish_reason": "length"}], "usage": {"prompt_tokens": 7, "completion_tokens": 3}})).into_response()
        };
    }
    if body["stream"] == true {
        sse(
            vec![
                json!({"choices": [{"delta": {"content": "hel"}}]}),
                json!({"choices": [{"delta": {"content": "lo"}}]}),
                json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": "look", "arguments": "{\"x\":"}}]}}]}),
                json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "1}"}}]}}]}),
                json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}], "usage": {"prompt_tokens": 7, "completion_tokens": 3}}),
            ],
            true,
        )
    } else {
        Json(json!({
            "choices": [{"message": {"role": "assistant", "content": "hello", "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": "look", "arguments": "{\"x\":1}"}}]}, "finish_reason": "tool_calls"}],
            "usage": {"prompt_tokens": 7, "completion_tokens": 3}
        }))
        .into_response()
    }
}

async fn openai_upstream(fake: Fake) -> String {
    let app = Router::new().route("/v1/chat/completions", post(openai_chat)).with_state(fake);
    format!("{}/v1", serve_app(app).await)
}

async fn ollama_chat(AxumState(fake): AxumState<Fake>, Json(body): Json<Value>) -> Response {
    fake.begin(&body).await;
    if let Some(status) = fake.fail {
        return (status, "boom").into_response();
    }
    if fake.cut {
        let done = json!({"message": {"role": "assistant", "content": ""}, "done": true, "done_reason": "length", "prompt_eval_count": 7, "eval_count": 3});
        return if body["stream"] == true {
            let text = format!("{}\n{done}\n", json!({"message": {"role": "assistant", "content": "hel"}, "done": false}));
            Response::builder().header("content-type", "application/x-ndjson").body(Body::from(text)).unwrap()
        } else {
            Json(json!({"message": {"role": "assistant", "content": "hel"}, "done": true, "done_reason": "length", "prompt_eval_count": 7, "eval_count": 3})).into_response()
        };
    }
    let call = json!({"function": {"name": "look", "arguments": {"x": 1}}});
    if body["stream"] == true {
        let lines = [
            json!({"message": {"role": "assistant", "content": "hel"}, "done": false}),
            json!({"message": {"role": "assistant", "content": "lo"}, "done": false}),
            json!({"message": {"role": "assistant", "content": "", "tool_calls": [call]}, "done": false}),
            json!({"message": {"role": "assistant", "content": ""}, "done": true, "prompt_eval_count": 7, "eval_count": 3}),
        ];
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        Response::builder().header("content-type", "application/x-ndjson").body(Body::from(text)).unwrap()
    } else {
        Json(json!({"message": {"role": "assistant", "content": "hello", "tool_calls": [call]}, "done": true, "prompt_eval_count": 7, "eval_count": 3})).into_response()
    }
}

async fn ollama_upstream(fake: Fake) -> String {
    let app = Router::new()
        .route("/api/show", post(|| async { Json(json!({"capabilities": ["completion", "tools"]})) }))
        .route("/api/chat", post(ollama_chat))
        .with_state(fake);
    serve_app(app).await
}

async fn anthropic_messages(AxumState(fake): AxumState<Fake>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    fake.betas.lock().push(headers.get("anthropic-beta").and_then(|beta| beta.to_str().ok()).map(str::to_string));
    fake.answering.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    fake.begin(&body).await;
    fake.answering.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(status) = fake.fail {
        return (status, "boom").into_response();
    }
    if fake.cut {
        return if body["stream"] == true {
            sse(
                vec![
                    json!({"type": "message_start", "message": {"usage": {"input_tokens": 7}}}),
                    json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
                    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "hel"}}),
                    json!({"type": "content_block_stop", "index": 0}),
                    json!({"type": "message_delta", "delta": {"stop_reason": "max_tokens"}, "usage": {"output_tokens": 3}}),
                    json!({"type": "message_stop"}),
                ],
                false,
            )
        } else {
            Json(json!({"id": "msg_1", "type": "message", "role": "assistant", "content": [{"type": "text", "text": "hel"}], "stop_reason": "max_tokens", "usage": {"input_tokens": 7, "output_tokens": 3}})).into_response()
        };
    }
    let signature = fake.signature;
    if body["stream"] == true {
        let mut events = vec![json!({"type": "message_start", "message": {"usage": {"input_tokens": 7}}})];
        let mut index = 0;
        if let Some(signature) = signature {
            events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}));
            events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "thinking_delta", "thinking": "hm"}}));
            events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "signature_delta", "signature": signature}}));
            events.push(json!({"type": "content_block_stop", "index": index}));
            index += 1;
        }
        events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}}));
        events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": "hel"}}));
        events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": "lo"}}));
        events.push(json!({"type": "content_block_stop", "index": index}));
        index += 1;
        events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}}}));
        events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": "{\"x\":"}}));
        events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": "1}"}}));
        events.push(json!({"type": "content_block_stop", "index": index}));
        events.push(json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 3}}));
        events.push(json!({"type": "message_stop"}));
        sse(events, false)
    } else {
        let mut content = Vec::new();
        if let Some(signature) = signature {
            content.push(json!({"type": "thinking", "thinking": "hm", "signature": signature}));
        }
        content.push(json!({"type": "text", "text": "hello"}));
        content.push(json!({"type": "tool_use", "id": "toolu_1", "name": "look", "input": {"x": 1}}));
        Json(json!({"id": "msg_1", "type": "message", "role": "assistant", "content": content, "stop_reason": "tool_use", "usage": {"input_tokens": 7, "output_tokens": 3}})).into_response()
    }
}

async fn anthropic_upstream(fake: Fake) -> String {
    let app = Router::new().route("/v1/messages", post(anthropic_messages)).route("/v1/models/:model", get(|| async { StatusCode::NOT_FOUND })).with_state(fake);
    serve_app(app).await
}

// ------------------------------------------------------------------ the router

struct Env {
    app: Router,
    state: AppState,
    token: String,
}

/// A router over `rows` (a JSON table), `bundles` and a token with `policy`.
fn env_with(rows: Value, bundles: Value, policy: &str, configure: impl FnOnce(&mut Serving)) -> Env {
    let db = Db::open_in_memory();
    let table = crate::endpoints::parse(&rows.to_string()).unwrap();
    crate::endpoints::replace(&db, &table).unwrap();
    crate::bundles::replace(&db, &crate::bundles::parse(&bundles.to_string(), &table).unwrap()).unwrap();
    let (_, secret) = tokens::create(&db, "app", Policy::parse(policy).unwrap()).unwrap();
    let mut serving = Serving::new(ai_router_core::http::Clients::new().unwrap().llm(), crate::windows::test_groups(), Default::default());
    configure(&mut serving);
    let state = AppState::testing(db, Arc::new(Liveness::default()), Arc::new(serving));
    Env { app: api::router(state.clone()), state, token: secret.expose().to_string() }
}

fn env(rows: Value, bundles: Value, policy: &str) -> Env {
    env_with(rows, bundles, policy, |_| {})
}

const WIDE: &str = r#"{"models": ["*"], "services": ["llm"], "max_class": "interactive", "concurrency": {"interactive": 50, "user_job": 50, "batch": 50}, "rate_per_minute": 1000}"#;

fn row(service: &str, url: &str, id: &str, group: &str, extra: Value) -> Value {
    let mut row = json!({"service": service, "url": url, "model": "gemma4", "id": id, "group": group, "temperature": ""});
    row.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
    row
}

async fn send(app: &Router, token: &str, path: &str, headers: &[(&str, &str)], body: Value) -> Response {
    let mut request = Request::builder().method("POST").uri(path).header("authorization", format!("Bearer {token}")).header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    app.clone().oneshot(request.body(Body::from(body.to_string())).unwrap()).await.unwrap()
}

async fn call(app: &Router, token: &str, path: &str, headers: &[(&str, &str)], body: Value) -> (StatusCode, HeaderMap, String) {
    let response = send(app, token, path, headers, body).await;
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 24).await.unwrap();
    (parts.status, parts.headers, String::from_utf8(bytes.to_vec()).unwrap())
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"))
}

fn tool_schema() -> Value {
    json!({"type": "object", "properties": {"x": {"type": "integer"}}})
}

fn request_in(dialect: Dialect, model: &str, stream: bool) -> Value {
    match dialect {
        Dialect::OpenAi => json!({
            "model": model, "stream": stream, "stream_options": {"include_usage": true},
            "messages": [{"role": "user", "content": "say hello"}],
            "tools": [{"type": "function", "function": {"name": "look", "description": "d", "parameters": tool_schema()}}]
        }),
        Dialect::Anthropic => json!({
            "model": model, "max_tokens": 100, "stream": stream,
            "messages": [{"role": "user", "content": "say hello"}],
            "tools": [{"name": "look", "description": "d", "input_schema": tool_schema()}]
        }),
    }
}

fn path_of(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::OpenAi => "/v1/chat/completions",
        Dialect::Anthropic => "/v1/messages",
    }
}

/// The `data:` payloads of an event stream, with the event name of each
/// (OpenAI's have none).
fn sse_events(text: &str) -> Vec<(String, Value)> {
    text.split("\n\n")
        .filter(|chunk| !chunk.trim().is_empty())
        .filter_map(|chunk| {
            let name = chunk.lines().find_map(|line| line.strip_prefix("event: ")).unwrap_or("").to_string();
            let data = chunk.lines().find_map(|line| line.strip_prefix("data: "))?;
            (data != "[DONE]").then(|| (name, json_of(data)))
        })
        .collect()
}

/// What a reply says in the form a family writes it: its text, and its tool
/// calls as (name, arguments).
fn answer_of(dialect: Dialect, stream: bool, text: &str) -> (String, Vec<(String, Value)>) {
    match (dialect, stream) {
        (Dialect::OpenAi, false) => {
            let message = &json_of(text)["choices"][0]["message"];
            let calls = message["tool_calls"].as_array().cloned().unwrap_or_default();
            (
                message["content"].as_str().unwrap_or("").to_string(),
                calls.iter().map(|call| (call["function"]["name"].as_str().unwrap().to_string(), json_of(call["function"]["arguments"].as_str().unwrap()))).collect(),
            )
        }
        (Dialect::OpenAi, true) => {
            let mut content = String::new();
            let mut calls: Vec<(String, String)> = Vec::new();
            for (_, chunk) in sse_events(text) {
                let Some(choice) = chunk["choices"].get(0) else { continue };
                content.push_str(choice["delta"]["content"].as_str().unwrap_or(""));
                for call in choice["delta"]["tool_calls"].as_array().into_iter().flatten() {
                    let at = call["index"].as_u64().unwrap() as usize;
                    while calls.len() <= at {
                        calls.push((String::new(), String::new()));
                    }
                    calls[at].0.push_str(call["function"]["name"].as_str().unwrap_or(""));
                    calls[at].1.push_str(call["function"]["arguments"].as_str().unwrap_or(""));
                }
            }
            (content, calls.into_iter().map(|(name, arguments)| (name, json_of(&arguments))).collect())
        }
        (Dialect::Anthropic, false) => {
            let message = json_of(text);
            let blocks = message["content"].as_array().unwrap();
            (
                blocks.iter().filter(|block| block["type"] == "text").map(|block| block["text"].as_str().unwrap()).collect(),
                blocks.iter().filter(|block| block["type"] == "tool_use").map(|block| (block["name"].as_str().unwrap().to_string(), block["input"].clone())).collect(),
            )
        }
        (Dialect::Anthropic, true) => {
            let mut content = String::new();
            let mut calls: Vec<(usize, String, String)> = Vec::new();
            for (_, event) in sse_events(text) {
                match event["type"].as_str() {
                    Some("content_block_start") if event["content_block"]["type"] == "tool_use" => {
                        calls.push((event["index"].as_u64().unwrap() as usize, event["content_block"]["name"].as_str().unwrap().to_string(), String::new()))
                    }
                    Some("content_block_delta") => match event["delta"]["type"].as_str() {
                        Some("text_delta") => content.push_str(event["delta"]["text"].as_str().unwrap()),
                        Some("input_json_delta") => {
                            let index = event["index"].as_u64().unwrap() as usize;
                            calls.iter_mut().find(|call| call.0 == index).unwrap().2.push_str(event["delta"]["partial_json"].as_str().unwrap());
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            (content, calls.into_iter().map(|(_, name, arguments)| (name, json_of(&arguments))).collect())
        }
    }
}

/// Every family a request comes in by, to every family a row speaks, whole and
/// streamed: the caller gets the text and the tool call in its own family's
/// form, and the row's server is spoken to in its own.
#[tokio::test]
async fn every_family_in_reaches_every_family_out() {
    let (openai, ollama, anthropic) = (Fake::new(), Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(openai.clone()).await, "oa", "g1", json!({})),
        row("ollama", &ollama_upstream(ollama.clone()).await, "ol", "g2", json!({})),
        row("anthropic", &anthropic_upstream(anthropic.clone()).await, "an", "g3", json!({"thinking": "toggle"})),
    ]);
    let env = env(rows, json!([]), WIDE);
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        for (row_id, upstream) in [("oa", &openai), ("ol", &ollama), ("an", &anthropic)] {
            for stream in [false, true] {
                let before = upstream.requests().len();
                let (status, headers, body) = call(&env.app, &env.token, path_of(dialect), &[], request_in(dialect, row_id, stream)).await;
                let said = format!("{dialect:?} -> {row_id} stream={stream}: {body}");
                assert_eq!(status, StatusCode::OK, "{said}");
                assert!(headers.get("x-ai-row").is_none(), "the row is not told: it is the name the caller used");
                assert_eq!(headers.get("x-ai-class").unwrap(), "interactive");
                let (text, calls) = answer_of(dialect, stream, &body);
                assert_eq!(text, "hello", "{said}");
                assert_eq!(calls, vec![("look".to_string(), json!({"x": 1}))], "{said}");

                let sent = &upstream.requests()[before];
                assert_eq!(sent["stream"] == true, stream, "{said}");
                match row_id {
                    "oa" => {
                        assert_eq!(sent["tools"][0]["function"]["name"], "look", "{said}");
                        assert_eq!(sent["messages"][0], json!({"role": "user", "content": "say hello"}), "{said}");
                    }
                    "ol" => {
                        assert_eq!(sent["tools"][0]["function"]["parameters"], tool_schema(), "{said}");
                        assert_eq!(sent["messages"][0]["content"], "say hello", "{said}");
                    }
                    _ => {
                        assert_eq!(sent["tools"][0]["input_schema"], tool_schema(), "{said}");
                        assert_eq!(sent["messages"][0]["content"][0]["text"], "say hello", "{said}");
                    }
                }
            }
        }
    }
}

/// A call of a tool marked `eager_input_streaming` is told as it is written
/// (`ai_router_tool_draft`: counts, not the arguments), before the call itself
/// comes whole; a tool not marked, and the OpenAI family, are told nothing
/// (tool-draft-events-2026-12-21.md).
#[tokio::test]
async fn a_call_asked_to_be_drafted_is_told_as_it_is_written() {
    let (openai, anthropic) = (Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(openai.clone()).await, "oa", "g1", json!({})),
        row("anthropic", &anthropic_upstream(anthropic.clone()).await, "an", "g2", json!({})),
    ]);
    let env = env(rows, json!([]), WIDE);
    let drafted = |row_id: &str| {
        let mut request = request_in(Dialect::Anthropic, row_id, true);
        request["tools"][0]["eager_input_streaming"] = json!(true);
        request
    };
    for (row_id, upstream) in [("oa", &openai), ("an", &anthropic)] {
        let (status, _, body) = call(&env.app, &env.token, "/v1/messages", &[], drafted(row_id)).await;
        assert_eq!(status, StatusCode::OK, "{row_id}: {body}");
        let events = sse_events(&body);
        let drafts: Vec<_> = events.iter().filter(|(name, _)| name == "ai_router_tool_draft").collect();
        assert!(!drafts.is_empty(), "{row_id}: {body}");
        for (_, data) in &drafts {
            let draft = ai_router_client::extensions::Draft::of(data).unwrap_or_else(|| panic!("{row_id}: {data}"));
            assert_eq!(draft.tool, "look", "{row_id}");
            assert!(data.get("partial_json").is_none() && data.get("input").is_none(), "the arguments are not told: {data}");
        }
        let first_draft = events.iter().position(|(name, _)| name == "ai_router_tool_draft").unwrap();
        let call_opens = events.iter().position(|(name, data)| name == "content_block_start" && data["content_block"]["type"] == "tool_use").unwrap();
        assert!(first_draft < call_opens, "{row_id}: told before the call comes: {body}");
        assert_eq!(answer_of(Dialect::Anthropic, true, &body).1, vec![("look".to_string(), json!({"x": 1}))], "the call itself is as ever");
        let sent = upstream.requests().last().cloned().unwrap();
        if row_id == "an" {
            assert_eq!(sent["tools"][0]["eager_input_streaming"], true, "an Anthropic row is asked to stream the call too");
        }
    }
    // Not marked, or asked in the OpenAI family: no draft.
    let (_, _, plain) = call(&env.app, &env.token, "/v1/messages", &[], request_in(Dialect::Anthropic, "oa", true)).await;
    assert!(!plain.contains("ai_router_tool_draft"), "{plain}");
    let (_, _, openai_family) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "oa", true)).await;
    assert!(!openai_family.contains("ai_router_tool_draft"), "{openai_family}");
}

/// A usage report goes out the way each family gives it.
#[tokio::test]
async fn usage_and_the_end_of_the_reply_are_reported() {
    let fake = Fake::new();
    let env = env(json!([row("ollama", &ollama_upstream(fake.clone()).await, "ol", "g1", json!({}))]), json!([]), WIDE);
    let (_, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "ol", false)).await;
    let out = json_of(&body);
    assert_eq!(out["usage"], json!({"prompt_tokens": 7, "completion_tokens": 3, "total_tokens": 10}));
    assert_eq!(out["choices"][0]["finish_reason"], "tool_calls");
    assert_eq!(out["model"], "ol");
    let (_, _, body) = call(&env.app, &env.token, "/v1/messages", &[], request_in(Dialect::Anthropic, "ol", true)).await;
    let events = sse_events(&body);
    let delta = events.iter().find(|(name, _)| name == "message_delta").unwrap();
    assert_eq!((delta.1["delta"]["stop_reason"].as_str(), delta.1["usage"]["output_tokens"].as_u64()), (Some("tool_use"), Some(3)));
    assert_eq!(events.last().unwrap().0, "message_stop");
    let (_, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "ol", true)).await;
    let chunks = sse_events(&body);
    assert_eq!(chunks.last().unwrap().1["usage"]["completion_tokens"], 3, "the usage chunk a caller asked for");
    assert!(body.ends_with("data: [DONE]\n\n"));
}

/// A tool call and its result go to each family in its own form: arguments as
/// a string to OpenAI, an object to Ollama, `tool_use` and `tool_result` to
/// Anthropic.
#[tokio::test]
async fn a_tool_result_goes_to_each_family_in_its_own_form() {
    let (openai, ollama, anthropic) = (Fake::new(), Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(openai.clone()).await, "oa", "g1", json!({})),
        row("ollama", &ollama_upstream(ollama.clone()).await, "ol", "g2", json!({})),
        row("anthropic", &anthropic_upstream(anthropic.clone()).await, "an", "g3", json!({})),
    ]);
    let env = env(rows, json!([]), WIDE);
    let by_openai = |model: &str| {
        json!({"model": model, "messages": [
            {"role": "user", "content": "look"},
            {"role": "assistant", "content": null, "tool_calls": [{"id": "call_9", "type": "function", "function": {"name": "look", "arguments": "{\"x\": 2}"}}]},
            {"role": "tool", "tool_call_id": "call_9", "content": "seen"}
        ], "tools": [{"type": "function", "function": {"name": "look", "parameters": tool_schema()}}]})
    };
    let by_anthropic = |model: &str| {
        json!({"model": model, "max_tokens": 10, "messages": [
            {"role": "user", "content": "look"},
            {"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_9", "name": "look", "input": {"x": 2}}]},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_9", "content": "seen"}]}
        ], "tools": [{"name": "look", "input_schema": tool_schema()}]})
    };
    for (dialect, make) in [(Dialect::OpenAi, &by_openai as &dyn Fn(&str) -> Value), (Dialect::Anthropic, &by_anthropic)] {
        for (row_id, upstream) in [("oa", &openai), ("ol", &ollama), ("an", &anthropic)] {
            let before = upstream.requests().len();
            let (status, _, body) = call(&env.app, &env.token, path_of(dialect), &[], make(row_id)).await;
            assert_eq!(status, StatusCode::OK, "{dialect:?} -> {row_id}: {body}");
            let sent = &upstream.requests()[before];
            let messages = sent["messages"].as_array().unwrap();
            let id = if dialect == Dialect::OpenAi { "call_9" } else { "toolu_9" };
            match row_id {
                "oa" => {
                    let call = &messages[1]["tool_calls"][0];
                    assert_eq!(call["function"]["arguments"], "{\"x\":2}", "a string, {dialect:?}");
                    assert_eq!(call["id"], id);
                    assert_eq!((messages[2]["role"].as_str(), messages[2]["tool_call_id"].as_str(), messages[2]["content"].as_str()), (Some("tool"), Some(id), Some("seen")));
                }
                "ol" => {
                    assert_eq!(messages[1]["tool_calls"][0]["function"]["arguments"], json!({"x": 2}), "an object, {dialect:?}");
                    assert_eq!(messages[2]["tool_name"], "look");
                    assert_eq!(messages[2]["content"], "seen");
                }
                _ => {
                    assert_eq!(messages[1]["content"][0], json!({"type": "tool_use", "id": id, "name": "look", "input": {"x": 2}}), "{dialect:?}");
                    assert_eq!(messages[2]["content"][0]["type"], "tool_result");
                    assert_eq!(messages[2]["content"][0]["tool_use_id"], id);
                }
            }
        }
    }
}

/// A system message among an Anthropic request's messages (Anthropic's
/// mid-conversation system messages) reaches each family, whole and streamed:
/// a row of OpenAI's form or Ollama's is sent it at its place, an Anthropic row
/// has it joined to its `system` (what every server of that family takes).
#[tokio::test]
async fn a_system_message_amid_the_conversation_reaches_each_family() {
    let (openai, ollama, anthropic) = (Fake::new(), Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(openai.clone()).await, "oa", "g1", json!({})),
        row("ollama", &ollama_upstream(ollama.clone()).await, "ol", "g2", json!({})),
        row("anthropic", &anthropic_upstream(anthropic.clone()).await, "an", "g3", json!({})),
    ]);
    let env = env(rows, json!([]), WIDE);
    let body = |model: &str, stream: bool| {
        json!({"model": model, "max_tokens": 10, "stream": stream, "system": "top", "messages": [
            {"role": "user", "content": "look"},
            {"role": "system", "content": "first"},
            {"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_9", "name": "look", "input": {"x": 2}}]},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_9", "content": "seen"}]},
            {"role": "system", "content": [{"type": "text", "text": "now be brief", "cache_control": {"type": "ephemeral"}}]}
        ], "tools": [{"name": "look", "input_schema": tool_schema()}]})
    };
    for stream in [false, true] {
        for (row_id, upstream) in [("oa", &openai), ("ol", &ollama), ("an", &anthropic)] {
            let before = upstream.requests().len();
            let (status, _, text) = call(&env.app, &env.token, "/v1/messages", &[], body(row_id, stream)).await;
            assert_eq!(status, StatusCode::OK, "{row_id} stream={stream}: {text}");
            assert_eq!(answer_of(Dialect::Anthropic, stream, &text).0, "hello");
            let sent = &upstream.requests()[before];
            let messages = sent["messages"].as_array().unwrap();
            let said: Vec<(&str, &str)> = messages.iter().map(|message| (message["role"].as_str().unwrap(), message["content"].as_str().unwrap_or(""))).collect();
            match row_id {
                "oa" | "ol" => {
                    assert_eq!(said[..2], [("system", "top"), ("user", "look")], "{row_id}");
                    assert_eq!(said[2], ("system", "first"), "{row_id}");
                    assert_eq!((said[3].0, said[4].0), ("assistant", "tool"), "{row_id}");
                    assert_eq!(said[5], ("system", "now be brief"), "{row_id}");
                    assert_eq!(said.len(), 6);
                }
                _ => {
                    assert_eq!(sent["system"], "top\n\nfirst\n\nnow be brief");
                    assert_eq!(said.iter().map(|(role, _)| *role).collect::<Vec<_>>(), ["user", "assistant", "user"]);
                }
            }
        }
    }
}

/// An Anthropic row has the system messages joined to its `system`: the
/// thoughts a caller sends back reach it while that is what it was when they
/// were made, and are left out (their call kept) once a system message is said
/// after them. The row a bundle gives the request still decides first (a
/// thought goes only to the row that made it).
#[tokio::test]
async fn a_system_message_said_after_a_thought_leaves_it_out() {
    let (first, second) = (Fake::signing("SIG-1"), Fake::signing("SIG-2"));
    let rows = json!([
        row("anthropic", &anthropic_upstream(first.clone()).await, "an1", "g1", json!({})),
        row("anthropic", &anthropic_upstream(second.clone()).await, "an2", "g2", json!({})),
    ]);
    let env = env(rows, json!([{"id": "claude", "members": ["an1", "an2"]}]), WIDE);
    let ask = |messages: Value| {
        let mut body = request_in(Dialect::Anthropic, "claude", false);
        body["thinking"] = json!({"type": "adaptive"});
        body["messages"] = messages;
        body
    };
    let thought = json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "hm", "signature": "SIG-1"}, {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {"x": 1}}]});
    let results = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "seen"}]});
    let user = json!({"role": "user", "content": "look"});
    let note = |text: &str| json!({"role": "system", "content": text});
    let first_block = |fake: &Fake| fake.requests().last().unwrap()["messages"][1]["content"][0].clone();

    // Said before the thought: it goes back, the system as it was.
    let (status, _, body) = call(&env.app, &env.token, "/v1/messages", &[], ask(json!([user.clone(), note("now"), thought.clone(), results.clone()]))).await;
    assert_eq!((status, first.requests().len()), (StatusCode::OK, 1), "the bundle's first row: {body}");
    assert_eq!(first_block(&first), json!({"type": "thinking", "thinking": "hm", "signature": "SIG-1"}));
    assert_eq!(first.requests().last().unwrap()["system"], "now");

    // Said after it: the system the thought was made under is gone, and the thought with it.
    let (status, _, body) = call(&env.app, &env.token, "/v1/messages", &[], ask(json!([user.clone(), note("now"), thought.clone(), results.clone(), note("then")]))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(first_block(&first), json!({"type": "tool_use", "id": "toolu_1", "name": "look", "input": {"x": 1}}));
    assert_eq!(first.requests().last().unwrap()["system"], "now\n\nthen");

    // The row that made it is busy and the bundle gives the request to the other: left out whatever the system messages.
    let row_one = ai_router_core::config::llm_models(&crate::endpoints::load(&env.state.db).unwrap()).remove(0);
    let busy = env.state.serving.slots.acquire(&row_one, "someone", Duration::from_secs(1)).await.unwrap();
    let (status, ..) = call(&env.app, &env.token, "/v1/messages", &[], ask(json!([user, note("now"), thought, results]))).await;
    assert_eq!((status, second.requests().len()), (StatusCode::OK, 1), "the other row took it");
    assert_eq!(first_block(&second)["type"], "tool_use");
    assert_eq!(second.requests().last().unwrap()["system"], "now");
    drop(busy);
}

/// Which Anthropic rows a test's server stands in the Claude API for: those of
/// a model that has the system messages in their place (the host is the
/// test's).
fn as_on_the_claude_api(row: &LlmRow) -> bool {
    ant::SYSTEM_MESSAGE_MODELS.contains(&row.model.as_str())
}

/// ai-router-web-search-w8-2026-11-08.md: an Anthropic row that takes the
/// system messages in their place is sent each where it stands (a turn-scoped
/// one with its `clear_at`, under the beta, and still once a user message has
/// cleared it), its `system` the same from request to request. A conversation
/// sent back is sent on as the start of the next request, each signed thought
/// in the same form it came in, whatever system messages come after it. A row
/// of a model that has them not (Claude Sonnet 5) has them joined, as before:
/// its `system` changes, the thoughts made before go, and no `clear_at`. A row
/// of another family is sent the ones said, in their place.
#[tokio::test]
async fn a_row_that_takes_system_messages_is_sent_them_in_their_place() {
    let (in_place, joined, openai) = (Fake::signing("SIG"), Fake::signing("SIG"), Fake::new());
    let rows = json!([
        row("anthropic", &anthropic_upstream(in_place.clone()).await, "opus", "g1", json!({"model": "claude-opus-5-5"})),
        row("anthropic", &anthropic_upstream(joined.clone()).await, "sonnet", "g2", json!({"model": "claude-sonnet-5"})),
        row("openai", &openai_upstream(openai.clone()).await, "oa", "g3", json!({"model": "claude-opus-5-5"})),
    ]);
    let env = env_with(rows, json!([]), WIDE, |serving| serving.system_in_place = as_on_the_claude_api);
    let note = |text: &str| json!({"role": "system", "content": text});
    let scoped = |text: &str| json!({"role": "system", "content": text, "clear_at": "next_user_message"});
    let looked = |text: &str| json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": text}]});
    let ask = |model: &str, stream: bool, messages: &[Value]| {
        let mut body = request_in(Dialect::Anthropic, model, stream);
        body["system"] = json!("top");
        body["thinking"] = json!({"type": "adaptive"});
        body["messages"] = json!(messages);
        body
    };
    let reply_of = |text: &str| json_of(text)["content"].clone();

    for stream in [false, true] {
        let mut messages = vec![json!({"role": "user", "content": "look"}), note("cite"), scoped("this turn")];
        let (status, _, text) = call(&env.app, &env.token, "/v1/messages", &[], ask("opus", stream, &messages)).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        let first = in_place.requests().last().unwrap().clone();
        assert_eq!(first["system"], "top");
        assert_eq!(first["messages"], json!([{"role": "user", "content": [{"type": "text", "text": "look"}]}, note("cite"), scoped("this turn")]));
        assert_eq!(in_place.betas.lock().last().unwrap().as_deref(), Some(ant::CLEAR_AT_BETA));
        if stream {
            continue;
        }

        // Sent back with the results and a reminder after them.
        let reply = reply_of(&text);
        assert_eq!(reply[0], json!({"type": "thinking", "thinking": "hm", "signature": "SIG"}));
        messages.extend([json!({"role": "assistant", "content": reply}), looked("seen"), scoped("again")]);
        let (status, _, text) = call(&env.app, &env.token, "/v1/messages", &[], ask("opus", false, &messages)).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        let second = in_place.requests().last().unwrap().clone();
        assert_eq!(second["system"], first["system"], "the system is what it was");
        let sent = second["messages"].as_array().unwrap();
        assert_eq!(sent[..3], first["messages"].as_array().unwrap()[..], "the request answered is the start, the cleared reminder in its place");
        assert_eq!(sent[3], json!({"role": "assistant", "content": reply}), "the signed thought in the form it came in");
        assert_eq!(sent[4]["content"][0]["tool_use_id"], "toolu_1");
        assert_eq!(sent[5], scoped("again"));
        assert_eq!(sent.len(), 6);

        // Once more, with a system message that says on.
        let second_reply = reply_of(&text);
        messages.extend([json!({"role": "assistant", "content": second_reply}), looked("seen again"), note("be brief")]);
        let (status, _, text) = call(&env.app, &env.token, "/v1/messages", &[], ask("opus", false, &messages)).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        let third = in_place.requests().last().unwrap().clone();
        assert_eq!(third["system"], "top");
        let sent = third["messages"].as_array().unwrap();
        assert_eq!(sent[..6], second["messages"].as_array().unwrap()[..]);
        assert_eq!(sent[6], json!({"role": "assistant", "content": second_reply}));
        assert_eq!(sent[8], note("be brief"));
        assert_eq!(sent.iter().filter(|message| message["content"].get(0).is_some_and(|block| block["type"] == "thinking")).count(), 2, "every thought goes");

        // Joined, as before: the system changes, the thoughts made under it go.
        let (status, _, text) = call(&env.app, &env.token, "/v1/messages", &[], ask("sonnet", false, &messages[..3])).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        assert_eq!(joined.requests().last().unwrap()["system"], "top\n\ncite\n\nthis turn");
        let (status, _, text) = call(&env.app, &env.token, "/v1/messages", &[], ask("sonnet", false, &messages[..6])).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        let sent = joined.requests().last().unwrap().clone();
        assert_eq!(sent["system"], "top\n\ncite\n\nagain");
        assert_eq!(sent["messages"].as_array().unwrap().iter().map(|message| message["role"].as_str().unwrap()).collect::<Vec<_>>(), ["user", "assistant", "user"]);
        assert_eq!(sent["messages"][1]["content"][0]["type"], "text", "the thought is left out: {sent}");
        assert!(!sent.to_string().contains("clear_at") && joined.betas.lock().iter().all(Option::is_none));

        // Another family: the ones said, in their place, as before.
        let (status, _, text) = call(&env.app, &env.token, "/v1/messages", &[], ask("oa", false, &messages)).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        let sent = openai.requests().last().unwrap().clone();
        let said: Vec<(&str, &str)> = sent["messages"].as_array().unwrap().iter().map(|message| (message["role"].as_str().unwrap(), message["content"].as_str().unwrap_or(""))).collect();
        assert_eq!(said.iter().filter(|(role, _)| *role == "system").copied().collect::<Vec<_>>(), [("system", "top"), ("system", "cite"), ("system", "be brief")]);
        assert!(!sent.to_string().contains("clear_at") && !sent.to_string().contains("SIG"));

        // OpenAI's form to a row that takes them: its system messages in their place too.
        let by_openai = json!({"model": "opus", "messages": [{"role": "system", "content": "top"}, {"role": "user", "content": "q"}, {"role": "developer", "content": "now"}]});
        let (status, _, text) = call(&env.app, &env.token, "/v1/chat/completions", &[], by_openai).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        let sent = in_place.requests().last().unwrap().clone();
        assert_eq!(sent["system"], "top");
        assert_eq!(sent["messages"], json!([{"role": "user", "content": [{"type": "text", "text": "q"}]}, note("now")]));
    }
}

/// An image goes to each family as it takes one.
#[tokio::test]
async fn an_image_goes_to_each_family_as_it_takes_one() {
    let (openai, ollama, anthropic) = (Fake::new(), Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(openai.clone()).await, "oa", "g1", json!({"images": true})),
        row("ollama", &ollama_upstream(ollama.clone()).await, "ol", "g2", json!({"images": true})),
        row("anthropic", &anthropic_upstream(anthropic.clone()).await, "an", "g3", json!({"images": true})),
        row("openai", &openai_upstream(Fake::new()).await, "blind", "g4", json!({"images": false})),
    ]);
    let env = env(rows, json!([]), WIDE);
    let by_openai = |model: &str| json!({"model": model, "messages": [{"role": "user", "content": [{"type": "text", "text": "what"}, {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}]}]});
    for row_id in ["oa", "ol", "an"] {
        let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], by_openai(row_id)).await;
        assert_eq!(status, StatusCode::OK, "{row_id}: {body}");
    }
    let sent = &openai.requests()[0]["messages"][0]["content"];
    assert!(sent.as_array().unwrap().iter().any(|part| part["type"] == "image_url" && part["image_url"]["url"].as_str().unwrap().ends_with("iVBORw0KGgo=")), "{sent}");
    assert_eq!(ollama.requests()[0]["messages"][0]["images"], json!(["iVBORw0KGgo="]));
    assert_eq!(anthropic.requests()[0]["messages"][0]["content"][1]["type"], "image");
    // A row that takes none, and a link the router would have to fetch.
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], by_openai("blind")).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("images_not_supported")));
    let link = json!({"model": "oa", "messages": [{"role": "user", "content": [{"type": "image_url", "image_url": {"url": "https://example.com/a.png"}}]}]});
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], link).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("unsupported_image_url")));
}

/// An Anthropic row's thoughts are given with their signature, in a stream and
/// whole; a caller that sends them back gets them to the row, and a request
/// that goes to a row of another family leaves them out.
#[tokio::test]
async fn an_anthropic_rows_signed_thoughts_come_back_to_it() {
    let fake = Fake::signing("SIG-A");
    let ollama = Fake::new();
    let rows = json!([
        row("anthropic", &anthropic_upstream(fake.clone()).await, "an", "g1", json!({})),
        row("ollama", &ollama_upstream(ollama.clone()).await, "ol", "g2", json!({})),
    ]);
    let env = env(rows, json!([]), WIDE);
    let ask = |stream: bool| {
        let mut body = request_in(Dialect::Anthropic, "an", stream);
        body["thinking"] = json!({"type": "enabled", "budget_tokens": 1000});
        body
    };

    let (_, _, body) = call(&env.app, &env.token, "/v1/messages", &[], ask(false)).await;
    assert_eq!(json_of(&body)["content"][0], json!({"type": "thinking", "thinking": "hm", "signature": "SIG-A"}));

    let (_, _, body) = call(&env.app, &env.token, "/v1/messages", &[], ask(true)).await;
    let events = sse_events(&body);
    let at = |kind: &str| events.iter().position(|(_, event)| event["delta"]["type"] == kind).unwrap_or_else(|| panic!("no {kind}: {body}"));
    assert_eq!(events[at("signature_delta")].1["delta"]["signature"], "SIG-A");
    assert!(at("thinking_delta") < at("signature_delta") && at("signature_delta") < at("text_delta"), "a thought is signed before the text: {body}");

    // The caller returns what it was given.
    let history = json!([
        {"role": "user", "content": "look"},
        {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "hm", "signature": "SIG-A"},
            {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {"x": 1}}
        ]},
        {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "seen"}]}
    ]);
    let mut again = ask(false);
    again["messages"] = history.clone();
    let before = fake.requests().len();
    let (status, _, body) = call(&env.app, &env.token, "/v1/messages", &[], again).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sent = &fake.requests()[before]["messages"][1]["content"];
    assert_eq!(sent[0], json!({"type": "thinking", "thinking": "hm", "signature": "SIG-A"}), "the signature goes back as it came: {sent}");
    assert_eq!(sent[1]["type"], "tool_use");

    // A thought nobody signed is not sent to a row that would refuse it.
    let mut unsigned = ask(false);
    unsigned["messages"] = json!([
        {"role": "user", "content": "look"},
        {"role": "assistant", "content": [{"type": "thinking", "thinking": "hm", "signature": ""}, {"type": "text", "text": "ok"}]},
        {"role": "user", "content": "go on"}
    ]);
    let before = fake.requests().len();
    call(&env.app, &env.token, "/v1/messages", &[], unsigned).await;
    let sent = &fake.requests()[before]["messages"][1]["content"];
    assert!(sent.as_array().unwrap().iter().all(|block| block["type"] != "thinking"), "{sent}");

    // To a row of another family the thoughts do not go; the row is spoken to in its own form.
    let mut other = ask(false);
    other["model"] = json!("ol");
    other["messages"] = history;
    let (status, _, body) = call(&env.app, &env.token, "/v1/messages", &[], other).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!ollama.requests()[0].to_string().contains("SIG-A"));
    // And what it thinks is shown to a caller that asked, as a thought nobody signed.
    let mut thinking_ollama = ask(false);
    thinking_ollama["model"] = json!("ol");
    let (_, _, body) = call(&env.app, &env.token, "/v1/messages", &[], thinking_ollama).await;
    assert_eq!(json_of(&body)["content"][0]["type"], "text", "this model has no thoughts to show: {body}");
}

/// A bundle's thoughts stay with the row that made them: a request a bundle
/// gives to another row than the last leaves them out.
#[tokio::test]
async fn a_bundles_thoughts_do_not_move_to_another_row() {
    let (first, second) = (Fake::signing("SIG-1"), Fake::signing("SIG-2"));
    let rows = json!([
        row("anthropic", &anthropic_upstream(first.clone()).await, "an1", "g1", json!({})),
        row("anthropic", &anthropic_upstream(second.clone()).await, "an2", "g2", json!({})),
    ]);
    let env = env(rows, json!([{"id": "claude", "members": ["an1", "an2"]}]), WIDE);
    let ask = |messages: Value| {
        let mut body = request_in(Dialect::Anthropic, "claude", false);
        body["thinking"] = json!({"type": "adaptive"});
        body["messages"] = messages;
        body
    };
    let (_, headers, body) = call(&env.app, &env.token, "/v1/messages", &[], ask(json!([{"role": "user", "content": "hi"}]))).await;
    assert!(headers.get("x-ai-row").is_none(), "the caller is not told the row");
    assert_eq!((first.requests().len(), second.requests().len()), (1, 0), "the bundle's first row");
    let thought = json_of(&body)["content"][0].clone();
    assert_eq!(thought["signature"], "SIG-1");
    let history = json!([
        {"role": "user", "content": "hi"},
        {"role": "assistant", "content": [thought, {"type": "text", "text": "hello"}]},
        {"role": "user", "content": "go on"}
    ]);

    // The row is free: the conversation stays on it, and its thought goes back.
    let (..) = call(&env.app, &env.token, "/v1/messages", &[], ask(history.clone())).await;
    assert_eq!((first.requests().len(), second.requests().len()), (2, 0));
    assert_eq!(first.requests().last().unwrap()["messages"][1]["content"][0]["signature"], "SIG-1");

    // The row's slot is taken: the bundle gives the request to the other row, which never saw the thought.
    let row_one = ai_router_core::config::llm_models(&crate::endpoints::load(&env.state.db).unwrap()).remove(0);
    let busy = env.state.serving.slots.acquire(&row_one, "someone", Duration::from_secs(1)).await.unwrap();
    let (_, _, body) = call(&env.app, &env.token, "/v1/messages", &[], ask(history)).await;
    assert_eq!((first.requests().len(), second.requests().len()), (2, 1), "the other row took it: {body}");
    let received = second.requests();
    let sent = &received.last().unwrap()["messages"][1]["content"];
    assert!(sent.as_array().unwrap().iter().all(|block| block["type"] != "thinking"), "{sent}");
    drop(busy);
}

/// A bundle goes round a row that is down, and answers 503 when all are.
#[tokio::test]
async fn a_bundle_goes_round_a_row_that_is_down() {
    let (first, second) = (Fake::new(), Fake::new());
    let (first_url, second_url) = (openai_upstream(first.clone()).await, openai_upstream(second.clone()).await);
    let rows = json!([row("openai", &first_url, "one", "g1", json!({})), row("openai", &second_url, "two", "g2", json!({}))]);
    let env = env(rows, json!([{"id": "gemma", "members": ["one", "two"]}]), WIDE);
    let ask = || request_in(Dialect::OpenAi, "gemma", false);

    env.state.liveness.found("openai", &first_url, Reach::Down);
    let (status, ..) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask()).await;
    assert_eq!((status, second.requests().len()), (StatusCode::OK, 1));
    assert!(first.requests().is_empty());

    env.state.liveness.found("openai", &second_url, Reach::Down);
    let (status, headers, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask()).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("model_down")));
    assert!(headers.get("retry-after").is_some());
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "one", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("model_not_found")), "a row the bundle holds is not a name");
}

/// A bundle goes round a row the admin turned off (or whose group is off), even
/// the row of the turn before; a bundle with every row off, a bundle turned off
/// and a row off on its own are `503 model_disabled` with no `Retry-After`; a
/// token turned off is refused (disable-switches-2026-11-25.md).
#[tokio::test]
async fn a_bundle_goes_round_a_row_turned_off_and_one_on_its_own_is_refused() {
    use crate::disabled::{set, Kind};
    let (first, second, solo) = (Fake::new(), Fake::new(), Fake::new());
    let (first_url, second_url, solo_url) = (openai_upstream(first.clone()).await, openai_upstream(second.clone()).await, openai_upstream(solo.clone()).await);
    let rows = json!([row("openai", &first_url, "one", "g1", json!({})), row("openai", &second_url, "two", "g2", json!({})), row("openai", &solo_url, "solo", "g1", json!({}))]);
    let env = env(rows, json!([{"id": "gemma", "members": ["one", "two"]}]), WIDE);
    let db = env.state.db.clone();
    let ask = |model: &str| request_in(Dialect::OpenAi, model, false);
    let code = |body: &str| json_of(body)["error"]["code"].as_str().map(str::to_string);

    let (status, ..) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("gemma")).await;
    assert_eq!((status, first.requests().len()), (StatusCode::OK, 1), "the first row first");

    set(&db, Kind::Row, "one", true).unwrap();
    let (status, ..) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("gemma")).await;
    assert_eq!((status, first.requests().len(), second.requests().len()), (StatusCode::OK, 1, 1), "the other row takes it");

    set(&db, Kind::Row, "one", false).unwrap();
    set(&db, Kind::Group, "g2", true).unwrap();
    let (status, ..) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("gemma")).await;
    assert_eq!((status, first.requests().len(), second.requests().len()), (StatusCode::OK, 2, 1), "a group off is its row off");

    set(&db, Kind::Group, "g1", true).unwrap();
    let (status, headers, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("gemma")).await;
    assert_eq!((status, code(&body).as_deref()), (StatusCode::SERVICE_UNAVAILABLE, Some("model_disabled")), "every row off");
    assert!(headers.get("retry-after").is_none(), "not to be tried again in a moment");
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("solo")).await;
    assert_eq!((status, code(&body).as_deref()), (StatusCode::SERVICE_UNAVAILABLE, Some("model_disabled")), "a row on its own has no other: {body:?}");
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("nobody")).await;
    assert_eq!((status, code(&body).as_deref()), (StatusCode::NOT_FOUND, Some("model_not_found")));

    set(&db, Kind::Group, "g1", false).unwrap();
    set(&db, Kind::Group, "g2", false).unwrap();
    set(&db, Kind::Bundle, "gemma", true).unwrap();
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("gemma")).await;
    assert_eq!((status, code(&body).as_deref()), (StatusCode::SERVICE_UNAVAILABLE, Some("model_disabled")), "the bundle off");
    let (status, ..) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("solo")).await;
    assert_eq!((status, solo.requests().len()), (StatusCode::OK, 1), "and nothing else");

    let listed = env.app.clone().oneshot(Request::get("/v1/models").header("authorization", format!("Bearer {}", env.token)).body(Body::empty()).unwrap()).await.unwrap();
    let listed: Value = serde_json::from_slice(&axum::body::to_bytes(listed.into_body(), usize::MAX).await.unwrap()).unwrap();
    let state_of = |id: &str| listed["data"].as_array().unwrap().iter().find(|entry| entry["id"] == id).map(|entry| entry["state"].clone());
    assert_eq!(state_of("gemma"), Some(json!("down")), "listed, as down: {listed}");

    let token_id = tokens::list(&db).unwrap()[0].id.clone();
    tokens::set_disabled(&db, &token_id, true).unwrap();
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("solo")).await;
    assert_eq!((status, code(&body).as_deref()), (StatusCode::UNAUTHORIZED, Some("invalid_token")), "a token turned off");
    tokens::set_disabled(&db, &token_id, false).unwrap();
    let (status, ..) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask("solo")).await;
    assert_eq!(status, StatusCode::OK, "and on again");
}

/// A request that fills a row's slots goes to the other row of a bundle, and a
/// bundle keeps a conversation on its row while the row is free.
#[tokio::test]
async fn a_bundle_keeps_its_row_and_goes_round_a_full_one() {
    let (first, second) = (Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(first.clone()).await, "one", "g1", json!({})),
        row("openai", &openai_upstream(second.clone()).await, "two", "g2", json!({})),
    ]);
    let env = env(rows, json!([{"id": "gemma", "label": "Gemma", "members": ["one", "two"]}]), WIDE);
    let ask = || request_in(Dialect::OpenAi, "gemma", false);
    // Which server took the request: the caller is not told.
    let row_of = |before: (usize, usize)| match (first.requests().len() - before.0, second.requests().len() - before.1) {
        (1, 0) => "one",
        (0, 1) => "two",
        other => panic!("{other:?}"),
    };
    let counts = || (first.requests().len(), second.requests().len());

    let before = counts();
    let (_, headers, _) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask()).await;
    assert_eq!(row_of(before), "one");
    assert!(headers.get("x-ai-row").is_none());
    let table = crate::endpoints::load(&env.state.db).unwrap();
    let models = ai_router_core::config::llm_models(&table);
    let held = env.state.serving.slots.acquire(&models[0], "someone", Duration::from_secs(1)).await.unwrap();
    let before = counts();
    call(&env.app, &env.token, "/v1/chat/completions", &[], ask()).await;
    assert_eq!(row_of(before), "two", "the first row has no free slot");
    drop(held);
    let before = counts();
    call(&env.app, &env.token, "/v1/chat/completions", &[], ask()).await;
    assert_eq!(row_of(before), "two", "the conversation stays on the row that answered last, while it is free");
    // The upstream is spoken to by its own model name, not the bundle's.
    assert_eq!(second.requests()[0]["model"], "gemma4");
}

/// The class a request is served in: the header, `service_tier`, the token's
/// default, and a cap.
#[tokio::test]
async fn the_class_is_read_and_lowered_to_what_the_token_may_have() {
    let fake = Fake::new();
    let rows = json!([row("openai", &openai_upstream(fake).await, "oa", "g1", json!({}))]);
    let policy = r#"{"models": ["*"], "services": ["llm"], "default_class": "user_job", "max_class": "user_job", "concurrency": {"user_job": 5, "batch": 5}}"#;
    let env = env(rows, json!([]), policy);
    let class_of = |headers: &HeaderMap| headers.get("x-ai-class").unwrap().to_str().unwrap().to_string();
    let ask = || request_in(Dialect::OpenAi, "oa", false);

    let (_, headers, _) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask()).await;
    assert_eq!(class_of(&headers), "user_job", "the token's default");
    let (_, headers, _) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-priority", "interactive")], ask()).await;
    assert_eq!(class_of(&headers), "user_job", "a request for more is brought down to the cap");
    // Background work is taken under a window only (windows::tests has the
    // requests under one): asked for without, in either of the two ways, it is
    // told to ask for a window.
    let (status, headers, body) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-priority", "batch")], ask()).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("window_required")));
    assert_eq!(headers.get("retry-after").unwrap(), "5");
    let mut flex = ask();
    flex["service_tier"] = json!("flex");
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], flex).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("window_required")), "flex is batch");
    let mut flex_and_header = request_in(Dialect::OpenAi, "oa", false);
    flex_and_header["service_tier"] = json!("flex");
    let (_, headers, _) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-priority", "user-job")], flex_and_header).await;
    assert_eq!(class_of(&headers), "user_job", "the header says it and wins; a dash is read as an underscore");
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-priority", "urgent")], ask()).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_priority")));
}

/// Over a class's running requests a token is told to come back; the classes
/// are counted apart; a request that ends makes room.
#[tokio::test]
async fn a_token_over_its_running_requests_gets_a_429_with_retry_after() {
    let fake = Fake::slow(400);
    let rows = json!([row("openai", &openai_upstream(fake.clone()).await, "oa", "g1", json!({"max_parallel": 4}))]);
    let policy = r#"{"models": ["*"], "services": ["llm"], "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}}"#;
    let env = env(rows, json!([]), policy);
    let ask = || request_in(Dialect::OpenAi, "oa", false);

    let running = tokio::spawn({
        let (app, token, body) = (env.app.clone(), env.token.clone(), ask());
        async move { call(&app, &token, "/v1/chat/completions", &[], body).await }
    });
    while fake.requests().is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (status, headers, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask()).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("too_many_running")));
    assert_eq!(headers.get("retry-after").unwrap(), "1");
    assert_eq!(json_of(&body)["error"]["type"], "rate_limit_error");
    let (status, _, _) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-priority", "user_job")], ask()).await;
    assert_eq!(status, StatusCode::OK, "another class has its own count");
    assert_eq!(running.await.unwrap().0, StatusCode::OK);
    let (status, _, _) = call(&env.app, &env.token, "/v1/chat/completions", &[], ask()).await;
    assert_eq!(status, StatusCode::OK, "a request that ended makes room");
    assert_eq!(env.state.serving.limits.running_of(&tokens::list(&env.state.db).unwrap()[0].id, LeaseClass::Interactive), 0);
}

#[tokio::test]
async fn a_token_over_its_requests_a_minute_gets_a_429() {
    let fake = Fake::new();
    let rows = json!([row("openai", &openai_upstream(fake.clone()).await, "oa", "g1", json!({}))]);
    let policy = r#"{"models": ["*"], "services": ["llm"], "rate_per_minute": 2, "concurrency": {"interactive": 9}}"#;
    let env = env(rows, json!([]), policy);
    for _ in 0..2 {
        assert_eq!(call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "oa", false)).await.0, StatusCode::OK);
    }
    let (status, headers, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "oa", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("rate_limited")));
    let wait: u64 = headers.get("retry-after").unwrap().to_str().unwrap().parse().unwrap();
    assert!((1..=60).contains(&wait), "{wait}");
    assert_eq!(fake.requests().len(), 2, "the third did not reach the row");
}

/// A request that waits too long for a row's slot is told so; one that would
/// wait behind a long queue is refused at once.
#[tokio::test]
async fn a_full_row_makes_a_request_wait_then_gives_up() {
    let fake = Fake::new();
    let rows = json!([row("openai", &openai_upstream(fake.clone()).await, "oa", "g1", json!({}))]);
    let env = env_with(rows, json!([]), WIDE, |serving| serving.slot_wait = Duration::from_millis(300));
    let table = crate::endpoints::load(&env.state.db).unwrap();
    let model = ai_router_core::config::llm_models(&table).remove(0);
    let held = env.state.serving.slots.acquire(&model, "someone", Duration::from_secs(1)).await.unwrap();

    let started = std::time::Instant::now();
    let (status, headers, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "oa", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("rows_busy")));
    assert!(headers.get("retry-after").is_some());
    assert!(started.elapsed() >= Duration::from_millis(250), "it waited its time first");
    assert_eq!(env.state.serving.slots.waiting(&model), 0, "and left the queue");
    assert!(fake.requests().is_empty());

    // 32 others wait already.
    let waiters: Vec<_> = (0..MAX_WAITING_PER_ROW)
        .map(|n| {
            let (state, model) = (env.state.clone(), model.clone());
            tokio::spawn(async move { state.serving.slots.acquire(&model, &format!("w{n}"), Duration::from_secs(30)).await })
        })
        .collect();
    while env.state.serving.slots.waiting(&model) < MAX_WAITING_PER_ROW {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (status, headers, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "oa", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("queue_full")));
    assert!(headers.get("retry-after").is_some());
    for waiter in waiters {
        waiter.abort();
    }
    drop(held);
}

/// The slots of a row are given round the tokens that wait: a token with one
/// request is not behind another's whole queue.
#[tokio::test]
async fn the_slots_of_a_row_are_given_round_the_tokens() {
    let fake = Fake::slow(150);
    let rows = json!([row("openai", &openai_upstream(fake.clone()).await, "oa", "g1", json!({}))]);
    let env = env(rows, json!([]), WIDE);
    let (_, other) = tokens::create(&env.state.db, "other", Policy::parse(WIDE).unwrap()).unwrap();
    let other = other.expose().to_string();
    let table = crate::endpoints::load(&env.state.db).unwrap();
    let model = ai_router_core::config::llm_models(&table).remove(0);

    let ask = |text: &str| json!({"model": "oa", "messages": [{"role": "user", "content": text}]});
    let spawn_call = |token: String, text: &'static str| {
        let (app, body) = (env.app.clone(), ask(text));
        tokio::spawn(async move { call(&app, &token, "/v1/chat/completions", &[], body).await.0 })
    };
    let mut calls = vec![spawn_call(env.token.clone(), "a1")];
    while fake.requests().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for (waiting, (token, text)) in [(1, (env.token.clone(), "a2")), (2, (env.token.clone(), "a3")), (3, (other, "b1"))] {
        calls.push(spawn_call(token, text));
        while env.state.serving.slots.waiting(&model) < waiting {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    for call in calls {
        assert_eq!(call.await.unwrap(), StatusCode::OK);
    }
    let order: Vec<String> = fake.requests().iter().map(|body| body["messages"][0]["content"].as_str().unwrap().to_string()).collect();
    assert_eq!(order, ["a1", "b1", "a2", "a3"], "the second token is served before the first token's second request");
}

/// The caller going away stops the row and gives everything back.
#[tokio::test]
async fn a_caller_that_goes_away_gives_the_request_back() {
    let rows = json!([row("openai", &slow_stream_upstream().await, "oa", "g1", json!({}))]);
    let env = env(rows, json!([]), WIDE);
    let table = crate::endpoints::load(&env.state.db).unwrap();
    let model = ai_router_core::config::llm_models(&table).remove(0);
    let token_id = tokens::list(&env.state.db).unwrap()[0].id.clone();

    let response = send(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "oa", true)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body().into_data_stream();
    let first = body.next().await.unwrap().unwrap();
    assert!(String::from_utf8_lossy(&first).contains("chat.completion.chunk"));
    assert_eq!(env.state.serving.limits.running_of(&token_id, LeaseClass::Interactive), 1);
    assert!(!env.state.serving.slots.is_free(&model), "the slot is held while it streams");
    drop(body);
    let started = std::time::Instant::now();
    while env.state.serving.limits.running_of(&token_id, LeaseClass::Interactive) != 0 || !env.state.serving.slots.is_free(&model) {
        assert!(started.elapsed() < Duration::from_secs(5), "the request was not given back");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// An upstream that streams a piece every 50 ms for a long time.
async fn slow_stream_upstream() -> String {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            let chunks = futures::stream::unfold(0usize, |n| async move {
                if n > 200 {
                    return None;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
                let line = format!("data: {}\n\n", json!({"choices": [{"delta": {"content": format!("t{n}")}}]}));
                Some((Ok::<_, Infallible>(Bytes::from(line)), n + 1))
            });
            Response::builder().header("content-type", "text/event-stream").body(Body::from_stream(chunks)).unwrap()
        }),
    );
    format!("{}/v1", serve_app(app).await)
}

#[tokio::test]
async fn a_failing_row_is_a_502_whole_and_streamed() {
    let rows = json!([
        row("openai", &openai_upstream(Fake::failing()).await, "bad_openai", "g1", json!({})),
        row("ollama", &ollama_upstream(Fake::failing()).await, "bad_ollama", "g2", json!({})),
        row("anthropic", &anthropic_upstream(Fake::failing()).await, "bad_anthropic", "g3", json!({})),
    ]);
    let env = env(rows, json!([]), WIDE);
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        for row_id in ["bad_openai", "bad_ollama", "bad_anthropic"] {
            for stream in [false, true] {
                let (status, _, body) = call(&env.app, &env.token, path_of(dialect), &[], request_in(dialect, row_id, stream)).await;
                assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_GATEWAY, Some("upstream_error")), "{dialect:?} {row_id} {stream}: {body}");
                assert!(!body.contains("boom"), "what the row said is not passed on");
            }
        }
    }
    let table = crate::endpoints::load(&env.state.db).unwrap();
    let model = ai_router_core::config::llm_models(&table).remove(0);
    assert!(env.state.serving.slots.is_free(&model), "a failed request gave its slot back");
}

/// A row whose server refuses the request itself (a 4xx) is `upstream_refused`,
/// whole and streamed: the caller does not ask again what is refused again
/// (stream-whole-timeout-2026-12-09.md).
#[tokio::test]
async fn a_refused_request_is_upstream_refused_whole_and_streamed() {
    let rows = json!([
        row("openai", &openai_upstream(Fake::refusing()).await, "no_openai", "g1", json!({})),
        row("ollama", &ollama_upstream(Fake::refusing()).await, "no_ollama", "g2", json!({})),
        row("anthropic", &anthropic_upstream(Fake::refusing()).await, "no_anthropic", "g3", json!({})),
    ]);
    let env = env(rows, json!([]), WIDE);
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        for row_id in ["no_openai", "no_ollama", "no_anthropic"] {
            for stream in [false, true] {
                let (status, _, body) = call(&env.app, &env.token, path_of(dialect), &[], request_in(dialect, row_id, stream)).await;
                assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_GATEWAY, Some("upstream_refused")), "{dialect:?} {row_id} {stream}: {body}");
                assert!(!body.contains("boom"), "what the row said is not passed on");
            }
        }
    }
}

/// A failed chat call is recorded with what it was for, as an answer is: the row
/// it was given to, else the model it named; the record of calls showed no model
/// for one (failed-call-row-in-activity-2026-12-09.md).
#[tokio::test]
async fn a_failed_call_is_recorded_with_its_row() {
    let rows = json!([row("anthropic", &anthropic_upstream(Fake::refusing()).await, "no_anthropic", "g1", json!({}))]);
    let env = env(rows, json!([]), WIDE);
    for stream in [false, true] {
        let (status, _, _) = call(&env.app, &env.token, path_of(Dialect::Anthropic), &[], request_in(Dialect::Anthropic, "no_anthropic", stream)).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
    }
    let (status, _, _) = call(&env.app, &env.token, path_of(Dialect::Anthropic), &[], request_in(Dialect::Anthropic, "nowhere", false)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let recorded: Vec<(Option<String>, Option<String>)> = env.state.activity.entries(&crate::activity::Query { limit: 10, failed: true, ..Default::default() }).into_iter().map(|entry| (entry.row_id, entry.model)).collect();
    let row = (Some("no_anthropic".to_string()), Some("gemma4".to_string()));
    assert_eq!(recorded, [(None, Some("nowhere".to_string())), row.clone(), row]);
}

/// `GET /v1/models` lists what the token can name, once for both families; a
/// name the policy does not give is not found.
#[tokio::test]
async fn the_models_are_what_the_policy_gives() {
    let rows = json!([
        row("openai", "http://127.0.0.1:1/v1", "local", "g1", json!({"context_length": 4096})),
        row("openai", "https://api.openai.com/v1", "cloud", "g2", json!({"context_length": 1024})),
        row("openai", "http://127.0.0.1:2/v1", "solo", "g4", json!({"context_length": 2048})),
        json!({"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "g3"}),
    ]);
    let bundles = json!([{"id": "gemma", "label": "Gemma", "members": ["local", "cloud"]}]);
    let env = env(rows, bundles, r#"{"models": ["gemma", "solo"], "services": ["llm", "ocr"], "external_providers": true}"#);
    let get = |path: &str| {
        let request = Request::builder().uri(path.to_string()).header("authorization", format!("Bearer {}", env.token)).body(Body::empty()).unwrap();
        let app = env.app.clone();
        async move {
            let response = app.oneshot(request).await.unwrap();
            let (parts, body) = response.into_parts();
            (parts.status, json_of(core::str::from_utf8(&axum::body::to_bytes(body, 1 << 20).await.unwrap()).unwrap()))
        }
    };
    let (status, list) = get("/v1/models").await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = list["data"].as_array().unwrap().iter().map(|model| model["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["solo", "gemma"], "the OCR row is no model, and the bundle's rows are not listed: it is one model");
    assert_eq!((list["object"].as_str(), list["has_more"].as_bool(), list["first_id"].as_str(), list["last_id"].as_str()), (Some("list"), Some(false), Some("solo"), Some("gemma")));
    let gemma = &list["data"][1];
    assert_eq!((gemma["display_name"].as_str(), gemma["type"].as_str(), gemma["object"].as_str()), (Some("Gemma"), Some("model"), Some("model")));
    assert!(gemma.get("kind").is_none() && gemma.get("members").is_none() && list["data"][0].get("kind").is_none(), "nothing tells a bundle from a row");
    assert_eq!(gemma["context_length"], 1024, "the shortest window of its rows");
    assert!(!list.to_string().contains("api.openai.com"), "no address");

    let (status, one) = get("/v1/models/gemma").await;
    assert_eq!((status, one["id"].as_str()), (StatusCode::OK, Some("gemma")));
    for held in ["cloud", "local"] {
        let (status, missing) = get(&format!("/v1/models/{held}")).await;
        assert_eq!((status, missing["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("model_not_found")), "{held}");
    }

    for model in ["cloud", "local", "ocr", "nobody"] {
        let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], json!({"model": model, "messages": [{"role": "user", "content": "x"}]})).await;
        assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("model_not_found")), "{model}");
    }
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], json!({"messages": []})).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("model_missing")));
}

#[tokio::test]
async fn a_token_without_the_llm_service_is_refused_and_a_bad_body_is_named() {
    let rows = json!([row("openai", "http://127.0.0.1:1/v1", "local", "g1", json!({}))]);
    let env = env(rows, json!([]), r#"{"models": ["*"], "services": ["ocr"]}"#);
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "local", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("service_not_allowed")));
    let request = Request::builder().method("POST").uri("/v1/messages").header("authorization", format!("Bearer {}", env.token)).body(Body::from("not json")).unwrap();
    let response = env.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    // Anthropic's SDKs send the key in x-api-key, and the error is read by either family.
    let request = Request::builder().method("POST").uri("/v1/messages").header("x-api-key", &env.token).body(Body::from(request_in(Dialect::Anthropic, "local", false).to_string())).unwrap();
    let response = env.app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = json_of(core::str::from_utf8(&axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap()).unwrap());
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!((body["type"].as_str(), body["error"]["type"].as_str(), body["error"]["message"].as_str()), (Some("error"), Some("permission_error"), Some("service_not_allowed")));
}

// ------------------------------------------------------- the options of a call

/// A request with every option of the call set, in the form `dialect` writes
/// them; `force_tool` adds the forced tool.
fn request_with_options(dialect: Dialect, model: &str, stream: bool, force_tool: bool) -> Value {
    let schema = json!({"type": "object", "properties": {"a": {"type": "string"}}});
    let mut body = request_in(dialect, model, stream);
    match dialect {
        Dialect::OpenAi => {
            body["max_tokens"] = json!(48);
            body["temperature"] = json!(0.3);
            body["top_p"] = json!(0.8);
            body["stop"] = json!("END");
            body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "shape", "schema": schema, "strict": true}});
            if force_tool {
                body["tool_choice"] = json!({"type": "function", "function": {"name": "look"}});
            }
        }
        Dialect::Anthropic => {
            body["max_tokens"] = json!(48);
            body["temperature"] = json!(0.3);
            body["top_p"] = json!(0.8);
            body["stop_sequences"] = json!(["END"]);
            body["output_config"] = json!({"format": {"type": "json_schema", "schema": schema}});
            if force_tool {
                body["tool_choice"] = json!({"type": "tool", "name": "look"});
            }
        }
    }
    body
}

/// Each family a request comes in by, to each family a row speaks: what the
/// request set of the call reaches the row's server in the row's own fields
/// (the upstream is asked what it received); what the row's family cannot
/// take is refused by code, and what its models refuse is named in
/// `X-AI-Ignored`.
#[tokio::test]
async fn the_options_of_a_request_reach_each_row_in_its_own_form() {
    let (openai, ollama, anthropic) = (Fake::new(), Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(openai.clone()).await, "oa", "g1", json!({"temperature": "0.9"})),
        row("ollama", &ollama_upstream(ollama.clone()).await, "ol", "g2", json!({"temperature": "0.9"})),
        row("anthropic", &anthropic_upstream(anthropic.clone()).await, "an", "g3", json!({"thinking": "toggle"})),
    ]);
    let env = env(rows, json!([]), WIDE);
    let schema = json!({"type": "object", "properties": {"a": {"type": "string"}}});
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        for stream in [false, true] {
            let said = |row: &str| format!("{dialect:?} -> {row} stream={stream}");

            let before = openai.requests().len();
            let (status, headers, body) = call(&env.app, &env.token, path_of(dialect), &[], request_with_options(dialect, "oa", stream, true)).await;
            assert_eq!(status, StatusCode::OK, "{}: {body}", said("oa"));
            assert!(headers.get("x-ai-ignored").is_none());
            let sent = &openai.requests()[before];
            assert_eq!((sent["max_tokens"].clone(), sent["temperature"].clone(), sent["top_p"].clone(), sent["stop"].clone()), (json!(48), json!(0.3), json!(0.8), json!(["END"])), "{}", said("oa"));
            // OpenAI's name and `strict` have no place in Anthropic's request.
            let inner = if dialect == Dialect::OpenAi { json!({"name": "shape", "schema": schema, "strict": true}) } else { json!({"name": "response", "schema": schema}) };
            assert_eq!(sent["response_format"], json!({"type": "json_schema", "json_schema": inner}), "{}", said("oa"));
            assert_eq!(sent["tool_choice"], json!({"type": "function", "function": {"name": "look"}}), "{}", said("oa"));

            let before = anthropic.requests().len();
            let (status, headers, body) = call(&env.app, &env.token, path_of(dialect), &[], request_with_options(dialect, "an", stream, true)).await;
            assert_eq!(status, StatusCode::OK, "{}: {body}", said("an"));
            assert_eq!(headers.get("x-ai-ignored").unwrap(), "temperature,top_p", "the row's models refuse the sampling fields");
            let sent = &anthropic.requests()[before];
            assert_eq!((sent["max_tokens"].clone(), sent["stop_sequences"].clone()), (json!(48), json!(["END"])), "{}", said("an"));
            assert!(sent.get("temperature").is_none() && sent.get("top_p").is_none(), "{}", said("an"));
            assert_eq!(sent["output_config"]["format"], json!({"type": "json_schema", "schema": schema}), "{}", said("an"));
            assert_eq!(sent["tool_choice"], json!({"type": "tool", "name": "look"}), "{}", said("an"));

            // Ollama cannot force a tool: the request is refused before anything is sent.
            let before = ollama.requests().len();
            let (status, _, body) = call(&env.app, &env.token, path_of(dialect), &[], request_with_options(dialect, "ol", stream, true)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{}", said("ol"));
            assert_eq!(json_of(&body)["error"]["code"], "tool_choice_not_supported");
            assert_eq!(ollama.requests().len(), before);
            let (status, _, body) = call(&env.app, &env.token, path_of(dialect), &[], request_with_options(dialect, "ol", stream, false)).await;
            assert_eq!(status, StatusCode::OK, "{}: {body}", said("ol"));
            let sent = &ollama.requests()[before];
            assert_eq!(sent["options"]["num_predict"], json!(48), "{}", said("ol"));
            assert_eq!((sent["options"]["temperature"].clone(), sent["options"]["top_p"].clone(), sent["options"]["stop"].clone()), (json!(0.3), json!(0.8), json!(["END"])), "{}", said("ol"));
            assert_eq!(sent["format"], schema, "{}", said("ol"));
        }
    }
}

/// A request that sets none of the options sends the rows what it always did.
#[tokio::test]
async fn a_request_without_options_sends_none() {
    let (openai, ollama, anthropic) = (Fake::new(), Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(openai.clone()).await, "oa", "g1", json!({})),
        row("ollama", &ollama_upstream(ollama.clone()).await, "ol", "g2", json!({})),
        row("anthropic", &anthropic_upstream(anthropic.clone()).await, "an", "g3", json!({})),
    ]);
    let env = env(rows, json!([]), WIDE);
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        for row_id in ["oa", "ol", "an"] {
            // Anthropic's API requires `max_tokens`, so a request in its form has one.
            let mut request = request_in(dialect, row_id, false);
            request.as_object_mut().unwrap().remove("max_tokens");
            let (status, headers, _) = call(&env.app, &env.token, path_of(dialect), &[], request).await;
            assert_eq!(status, StatusCode::OK);
            assert!(headers.get("x-ai-ignored").is_none());
        }
        let (a, o, c) = (openai.requests().pop().unwrap(), ollama.requests().pop().unwrap(), anthropic.requests().pop().unwrap());
        for key in ["top_p", "stop", "response_format", "tool_choice", "temperature"] {
            assert!(a.get(key).is_none(), "{key} in {a}");
        }
        assert_eq!(o["options"].as_object().unwrap().keys().collect::<Vec<_>>(), vec!["num_ctx"], "{o}");
        assert!(o.get("format").is_none());
        // The Anthropic API's own `max_tokens` of the request is not the row's default.
        assert_eq!(c["max_tokens"], json!(llm_wire::anthropic_compat::DEFAULT_MAX_TOKENS));
        for key in ["stop_sequences", "tool_choice"] {
            assert!(c.get(key).is_none(), "{key} in {c}");
        }
    }
}

/// A body the router cannot read as options is refused by its code.
#[tokio::test]
async fn options_that_cannot_be_taken_are_refused_by_code() {
    let anthropic = Fake::new();
    let env = env(json!([row("anthropic", &anthropic_upstream(anthropic.clone()).await, "an", "g1", json!({}))]), json!([]), WIDE);
    let code = |status_and_body: (StatusCode, HeaderMap, String)| {
        assert_eq!(status_and_body.0, StatusCode::BAD_REQUEST, "{}", status_and_body.2);
        json_of(&status_and_body.2)["error"]["code"].as_str().unwrap().to_string()
    };
    let by_openai = |extra: Value| {
        let mut body = json!({"model": "an", "messages": [{"role": "user", "content": "x"}]});
        body.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap());
        body
    };
    let tool = json!([{"type": "function", "function": {"name": "look", "parameters": tool_schema()}}]);
    let mut cases = vec![
        (json!({"max_tokens": 0}), "invalid_max_tokens"),
        (json!({"max_tokens": "many"}), "invalid_max_tokens"),
        (json!({"temperature": 9}), "invalid_temperature"),
        (json!({"top_p": -1}), "invalid_top_p"),
        (json!({"stop": [""]}), "invalid_stop"),
        (json!({"response_format": {"type": "xml"}}), "unsupported_response_format"),
        (json!({"response_format": {"type": "json_schema", "json_schema": {}}}), "unsupported_response_format"),
        (json!({"tool_choice": "required"}), "tool_choice_needs_tools"),
        (json!({"tools": tool, "tool_choice": {"type": "function", "function": {"name": "other"}}}), "unknown_tool_choice"),
        (json!({"tools": tool, "tool_choice": {"type": "allowed_tools"}}), "unsupported_tool_choice"),
        // "any JSON object" has no form in the Messages API.
        (json!({"response_format": {"type": "json_object"}}), "response_format_not_supported"),
    ];
    for (extra, expected) in cases.drain(..) {
        assert_eq!(code(call(&env.app, &env.token, "/v1/chat/completions", &[], by_openai(extra.clone())).await), expected, "{extra}");
    }
    assert!(anthropic.requests().is_empty(), "nothing reached the row");
    // `null` fields are the same as none, and `none`/`auto` are not options.
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], by_openai(json!({"temperature": null, "stop": null, "tool_choice": "auto", "max_completion_tokens": 20}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(anthropic.requests()[0]["max_tokens"], json!(20), "max_completion_tokens is max_tokens");
    let (status, _, body) = call(&env.app, &env.token, "/v1/messages", &[], json!({"model": "an", "max_tokens": 5, "messages": [{"role": "user", "content": "x"}], "tool_choice": {"type": "any"}})).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("tool_choice_needs_tools")));
}

/// A reply the model cut at its length ends as `length` for OpenAI and
/// `max_tokens` for Anthropic, from a row of every family, whole and streamed.
#[tokio::test]
async fn a_reply_cut_at_its_length_ends_as_length() {
    let (openai, ollama, anthropic) = (Fake::cutting(), Fake::cutting(), Fake::cutting());
    let rows = json!([
        row("openai", &openai_upstream(openai).await, "oa", "g1", json!({})),
        row("ollama", &ollama_upstream(ollama).await, "ol", "g2", json!({})),
        row("anthropic", &anthropic_upstream(anthropic).await, "an", "g3", json!({})),
    ]);
    let env = env(rows, json!([]), WIDE);
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        for row_id in ["oa", "ol", "an"] {
            for stream in [false, true] {
                let said = format!("{dialect:?} -> {row_id} stream={stream}");
                let (status, _, body) = call(&env.app, &env.token, path_of(dialect), &[], request_in(dialect, row_id, stream)).await;
                assert_eq!(status, StatusCode::OK, "{said}: {body}");
                let (text, calls) = answer_of(dialect, stream, &body);
                assert_eq!((text.as_str(), calls.is_empty()), ("hel", true), "{said}");
                let ended = match (dialect, stream) {
                    (Dialect::OpenAi, false) => json_of(&body)["choices"][0]["finish_reason"].clone(),
                    (Dialect::OpenAi, true) => sse_events(&body).iter().rev().find_map(|(_, chunk)| chunk["choices"].get(0).map(|choice| choice["finish_reason"].clone()).filter(|reason| !reason.is_null())).unwrap(),
                    (Dialect::Anthropic, false) => json_of(&body)["stop_reason"].clone(),
                    (Dialect::Anthropic, true) => sse_events(&body).iter().find(|(name, _)| name == "message_delta").unwrap().1["delta"]["stop_reason"].clone(),
                };
                assert_eq!(ended, if dialect == Dialect::OpenAi { "length" } else { "max_tokens" }, "{said}");
            }
        }
    }
}

// ------------------------------------------------------- the GPU and the windows

async fn raw(app: &Router, method: &str, token: &str, path: &str, headers: &[(&str, &str)], body: Option<Value>) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path).header("authorization", format!("Bearer {token}")).header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 24).await.unwrap();
    (parts.status, parts.headers, String::from_utf8(bytes.to_vec()).unwrap())
}

const BATCH: &str = r#"{"models": ["*"], "services": ["llm"], "max_class": "interactive", "concurrency": {"interactive": 50, "user_job": 50, "batch": 3}, "rate_per_minute": 1000}"#;

/// What the group's table says of a model: how many uses hold it.
fn uses_of(env: &Env, model: &str) -> usize {
    env.state.serving.gpu.snapshot().into_iter().flat_map(|group| group.models).find(|shown| shown.model == model).map_or(0, |shown| shown.users)
}

/// A window is asked for, renewed and given back; the ones that are not the
/// token's, not a model of the token's, or not for batch work are refused.
#[tokio::test]
async fn a_window_is_opened_renewed_and_given_back() {
    let rows = json!([row("openai", &openai_upstream(Fake::new()).await, "oa", "g1", json!({"max_parallel": 4}))]);
    let env = env(rows, json!([]), BATCH);
    let open = |body: Value| {
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { raw(&app, "POST", &token, "/v1/windows", &[], Some(body)).await }
    };

    let (status, _, body) = open(json!({"work": {"model": "oa"}, "pending": 12, "oldest_age_seconds": 30, "wait_seconds": 1})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let window = json_of(&body);
    assert_eq!((window["row"].as_str(), window["max_in_flight"].as_u64(), window["class"].as_str()), (Some("oa"), Some(3), Some("batch")), "the most the token may run in batch, of what the row takes");
    let path = format!("/v1/windows/{}/renew", window["window_id"].as_str().unwrap());
    assert_eq!(uses_of(&env, "gemma4"), 1, "the window holds the model");

    let (status, _, body) = raw(&env.app, "POST", &env.token, &path, &[], Some(json!({"pending": 5, "oldest_age_seconds": 40}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!((json_of(&body)["state"].as_str(), json_of(&body)["max_in_flight"].as_u64()), (Some("ok"), Some(3)));
    assert_eq!(raw(&env.app, "POST", &env.token, &path, &[], None).await.0, StatusCode::OK, "a renewal may say nothing");
    assert_eq!(raw(&env.app, "POST", &env.token, &path, &[], Some(json!({"pending": "many"}))).await.0, StatusCode::BAD_REQUEST);

    let (status, _, _) = raw(&env.app, "DELETE", &env.token, &path.replace("/renew", ""), &[], None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(uses_of(&env, "gemma4"), 0, "given back");
    let (status, _, body) = raw(&env.app, "POST", &env.token, &path, &[], None).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("window_not_found")), "gone: stop as for a yield");
    assert_eq!(raw(&env.app, "DELETE", &env.token, "/v1/windows/win_nope", &[], None).await.0, StatusCode::NO_CONTENT, "giving back what is not there is no error");

    for (body, code) in [
        (json!({"work": {"model": "oa"}, "class": "interactive"}), "window_is_batch"),
        (json!({"work": {"model": "oa", "row": "oa"}}), "invalid_work"),
        (json!({"work": {}}), "invalid_work"),
        (json!({"work": {"model": "oa"}, "unknown": 1}), "invalid_json"),
    ] {
        let (status, _, answer) = open(body.clone()).await;
        assert_eq!((status, json_of(&answer)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some(code)), "{body}");
    }
    let (status, _, answer) = open(json!({"work": {"model": "nope"}})).await;
    assert_eq!((status, json_of(&answer)["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("model_not_found")));
    let (status, _, answer) = open(json!({"work": {"row": "oa"}, "wait_seconds": 0})).await;
    assert_eq!(status, StatusCode::OK, "a row by its id: {answer}");
}

/// A token that may run no batch work is told so; a window is not for a model
/// the token cannot name.
#[tokio::test]
async fn a_token_without_batch_work_or_the_model_has_no_window() {
    let rows = json!([row("openai", &openai_upstream(Fake::new()).await, "oa", "g1", json!({}))]);
    let none = r#"{"models": ["*"], "services": ["llm"], "concurrency": {"batch": 0}}"#;
    let env = env(rows.clone(), json!([]), none);
    let (status, _, body) = raw(&env.app, "POST", &env.token, "/v1/windows", &[], Some(json!({"work": {"model": "oa"}}))).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("class_not_allowed")));
    let narrow = env_with(rows, json!([]), r#"{"models": ["other"], "services": ["llm"]}"#, |_| {});
    let (status, _, _) = raw(&narrow.app, "POST", &narrow.token, "/v1/windows", &[], Some(json!({"work": {"model": "oa"}}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a row the policy does not list is not found");
}

/// Background work goes through a window: the window's row serves it
/// (a bundle's name included), the window holds the model, the number at once
/// is the window's, and nobody else can use it.
#[tokio::test]
async fn a_batch_request_is_taken_under_a_window_and_no_other_way() {
    let (first, second, third) = (Fake::slow(300), Fake::new(), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(first.clone()).await, "one", "g1", json!({"max_parallel": 2})),
        row("openai", &openai_upstream(second.clone()).await, "two", "g1", json!({"model": "qwen", "max_parallel": 4})),
        row("openai", &openai_upstream(third.clone()).await, "solo", "g1", json!({"model": "other"})),
    ]);
    let env = env(rows, json!([{"id": "pair", "label": "pair", "members": ["one", "two"]}]), BATCH);
    let (_, other) = {
        let created = tokens::create(&env.state.db, "other", Policy::parse(BATCH).unwrap()).unwrap();
        (created.0, created.1.expose().to_string())
    };
    let open = |model: &str| raw(&env.app, "POST", &env.token, "/v1/windows", &[], Some(json!({"work": {"model": model}, "pending": 9, "wait_seconds": 1})));
    let (status, _, body) = open("pair").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(json_of(&body)["row"], "pair", "the window says the model it was asked for, not the row of the bundle it was given");
    let id = json_of(&body)["window_id"].as_str().unwrap().to_string();
    let under = [("x-ai-window", id.as_str())];

    // No window, a window that is not there, another token's: all told to ask.
    for (token, headers) in [(&env.token, vec![("x-ai-priority", "batch")]), (&env.token, vec![("x-ai-window", "win_nope")]), (&other, vec![("x-ai-window", id.as_str())])] {
        let (status, headers, body) = call(&env.app, token, "/v1/chat/completions", &headers, request_in(Dialect::OpenAi, "pair", false)).await;
        let code = json_of(&body)["error"]["code"].as_str().map(str::to_string);
        assert_eq!((status, code.as_deref(), headers.get("retry-after").map(|value| value.to_str().unwrap())), (StatusCode::TOO_MANY_REQUESTS, Some("window_required"), Some("5")));
    }
    // A request under a window is batch work, whatever else it asks, and for
    // the window's model.
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-window", id.as_str()), ("x-ai-priority", "interactive")], request_in(Dialect::OpenAi, "pair", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("window_is_batch")));
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &under, request_in(Dialect::OpenAi, "solo", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("window_model_mismatch")));
    assert!(second.requests().is_empty() && third.requests().is_empty());

    // Under the window: served, as batch, by its row; the model is the window's
    // one use, not another beside it; and no more than the window allows at once (what the row takes: the token may run three).
    let running: Vec<_> = (0..3)
        .map(|_| {
            let (app, token, id) = (env.app.clone(), env.token.clone(), id.clone());
            tokio::spawn(async move { call(&app, &token, "/v1/chat/completions", &[("x-ai-window", id.as_str())], request_in(Dialect::OpenAi, "pair", false)).await })
        })
        .collect();
    while first.requests().len() < 2 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(uses_of(&env, "gemma4"), 1, "the window's use, and none of the requests'");
    assert_eq!(env.state.serving.windows.snapshot().windows[0].in_flight, 2);
    let mut answers = Vec::new();
    for request in running {
        answers.push(request.await.unwrap());
    }
    let refused: Vec<_> = answers.iter().filter(|(status, ..)| *status == StatusCode::TOO_MANY_REQUESTS).collect();
    assert_eq!(refused.len(), 1, "the third is over what the window takes (the row takes two at once): {answers:?}");
    assert_eq!(json_of(&refused[0].2)["error"]["code"], "window_full");
    for (status, headers, _) in answers.iter().filter(|(status, ..)| *status == StatusCode::OK) {
        assert_eq!((*status, headers.get("x-ai-class").unwrap().to_str().unwrap(), headers.get("x-ai-row").is_none()), (StatusCode::OK, "batch", true), "the bundle's name went to the window's row, unsaid");
    }
    assert!(second.requests().is_empty(), "the other row of the bundle was not asked");
    assert_eq!(env.state.serving.windows.snapshot().windows[0].in_flight, 0);

    // Told to yield, the window takes no new request.
    let (status, ..) = raw(&env.app, "DELETE", &env.token, &format!("/v1/windows/{id}"), &[], None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &under, request_in(Dialect::OpenAi, "pair", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("window_required")), "a window given back");
}

/// A chat request uses its row's model for the call, and a request for another
/// model of the group waits for it: the arbiter's rule, in the router.
#[tokio::test]
async fn a_request_uses_its_rows_model_for_the_call_and_another_model_waits() {
    let (first, second) = (Fake::slow(300), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(first.clone()).await, "one", "g1", json!({})),
        row("openai", &openai_upstream(second.clone()).await, "two", "g1", json!({"model": "qwen"})),
    ]);
    let env = env(rows, json!([]), WIDE);
    let start = |model: &'static str| {
        let (app, token) = (env.app.clone(), env.token.clone());
        tokio::spawn(async move { call(&app, &token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, model, false)).await })
    };
    let one = start("one");
    while first.requests().is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(uses_of(&env, "gemma4"), 1, "in use while it answers");
    let two = start("two");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(second.requests().is_empty(), "the other model of the group waits for the first call");
    assert_eq!(one.await.unwrap().0, StatusCode::OK);
    assert_eq!(two.await.unwrap().0, StatusCode::OK);
    assert_eq!(second.requests().len(), 1);
    assert_eq!((uses_of(&env, "gemma4"), uses_of(&env, "qwen")), (0, 0), "given back when the calls ended");
}

/// A request that waits too long for the group's model is refused, not held.
#[tokio::test]
async fn a_request_that_waits_too_long_for_the_model_is_refused() {
    let first = Fake::slow(400);
    let rows = json!([
        row("openai", &openai_upstream(first.clone()).await, "one", "g1", json!({})),
        row("openai", &openai_upstream(Fake::new()).await, "two", "g1", json!({"model": "qwen"})),
    ]);
    let env = env_with(rows, json!([]), WIDE, |serving| serving.model_wait = Duration::from_millis(100));
    let running = {
        let (app, token) = (env.app.clone(), env.token.clone());
        tokio::spawn(async move { call(&app, &token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "one", false)).await })
    };
    while first.requests().is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (status, headers, body) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "two", false)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str(), headers.get("retry-after").unwrap().to_str().unwrap()), (StatusCode::SERVICE_UNAVAILABLE, Some("model_busy"), "5"));
    assert_eq!(running.await.unwrap().0, StatusCode::OK);
}

/// Opens a window for `model` and starts a request under it, which has
/// reached `upstream` when this returns.
async fn batch_running(env: &Env, model: &str, upstream: &Fake) -> (String, tokio::task::JoinHandle<(StatusCode, HeaderMap, String)>) {
    let (status, _, body) = raw(&env.app, "POST", &env.token, "/v1/windows", &[], Some(json!({"work": {"model": model}, "pending": 9, "wait_seconds": 1}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let id = json_of(&body)["window_id"].as_str().unwrap().to_string();
    let batch = {
        let (app, token, id, model) = (env.app.clone(), env.token.clone(), id.clone(), model.to_string());
        tokio::spawn(async move { call(&app, &token, "/v1/chat/completions", &[("x-ai-window", id.as_str())], request_in(Dialect::OpenAi, &model, false)).await })
    };
    while upstream.requests().is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    (id, batch)
}

/// An interactive request that finds the row's one slot taken by a batch
/// request stops it: the interactive one is answered first, and the batch one
/// runs again and is answered as if nothing happened (batch-preemption-2026-11-29.md).
#[tokio::test]
async fn an_interactive_request_stops_a_batch_one_on_its_row_and_the_batch_one_runs_again() {
    let upstream = Fake::slow(400);
    let rows = json!([row("openai", &openai_upstream(upstream.clone()).await, "oa", "g1", json!({"max_parallel": 1}))]);
    let env = env(rows, json!([]), BATCH);
    let (_, batch) = batch_running(&env, "oa", &upstream).await;
    let started = std::time::Instant::now();
    let (status, headers, _) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "oa", false)).await;
    assert_eq!((status, headers.get("x-ai-class").unwrap().to_str().unwrap()), (StatusCode::OK, "interactive"));
    assert!(started.elapsed() < Duration::from_millis(750), "it did not wait for the batch request to end: {:?}", started.elapsed());
    assert!(!batch.is_finished(), "the batch request is still being answered");
    let (status, headers, body) = batch.await.unwrap();
    assert_eq!((status, headers.get("x-ai-class").unwrap().to_str().unwrap()), (StatusCode::OK, "batch"), "{body}");
    assert_eq!(json_of(&body)["choices"][0]["message"]["content"], "hello", "a whole answer, as ever");
    assert_eq!(upstream.requests().len(), 3, "the batch request was sent again");
    let streamed: Vec<bool> = upstream.requests().iter().map(|sent| sent["stream"] == true).collect();
    assert_eq!(streamed, [true, false, true], "a batch step that may be stopped is streamed from the row, so that closing it stops the server; the interactive one is asked for whole, as it asked");
}

/// An interactive request for another model of the group does not wait for the
/// window's renewal nor for the batch request in hand: the request is stopped,
/// the window lets the model go, and the batch request runs again after,
/// holding a use of its own; the window's caller hears `yield` when it renews.
#[tokio::test]
async fn an_interactive_request_for_another_model_stops_the_batch_under_a_window() {
    let (first, second) = (Fake::slow(400), Fake::new());
    let rows = json!([
        row("openai", &openai_upstream(first.clone()).await, "one", "g1", json!({"max_parallel": 2})),
        row("openai", &openai_upstream(second.clone()).await, "two", "g1", json!({"model": "qwen"})),
    ]);
    let env = env(rows, json!([]), BATCH);
    let (id, batch) = batch_running(&env, "one", &first).await;
    let started = std::time::Instant::now();
    let (status, ..) = call(&env.app, &env.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "two", false)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(started.elapsed() < Duration::from_millis(350), "the chat did not wait for the batch request: {:?}", started.elapsed());
    let (status, _, body) = batch.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(first.requests().len(), 2, "the batch request was sent again");
    let (status, _, body) = raw(&env.app, "POST", &env.token, &format!("/v1/windows/{id}/renew"), &[], None).await;
    assert_eq!((status, json_of(&body)["state"].as_str(), json_of(&body)["reason"].as_str()), (StatusCode::OK, Some("yield"), Some("urgent")), "{body}");
}

/// A request for a job does not stop the batch request in hand: it goes after.
#[tokio::test]
async fn a_job_request_waits_for_the_batch_request_in_hand() {
    let upstream = Fake::slow(300);
    let rows = json!([row("openai", &openai_upstream(upstream.clone()).await, "oa", "g1", json!({"max_parallel": 1}))]);
    let env = env(rows, json!([]), BATCH);
    let (_, batch) = batch_running(&env, "oa", &upstream).await;
    let (status, ..) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-priority", "user_job")], request_in(Dialect::OpenAi, "oa", false)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(batch.is_finished(), "the batch request ended first");
    assert_eq!(upstream.requests().len(), 2, "nothing was sent again");
}

/// What the arbiter holds is for an admin token to read.
#[tokio::test]
async fn the_arbiters_state_is_for_an_admin_token() {
    let rows = json!([row("openai", &openai_upstream(Fake::new()).await, "oa", "g1", json!({}))]);
    let env = env(rows, json!([]), BATCH);
    let (status, _, body) = raw(&env.app, "GET", &env.token, "/admin/arbiter", &[], None).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("admin_required")));
    let admin = tokens::create(&env.state.db, "admin", Policy::parse(r#"{"admin": true}"#).unwrap()).unwrap().1.expose().to_string();
    let (status, _, _) = raw(&env.app, "POST", &env.token, "/v1/windows", &[], Some(json!({"work": {"model": "oa"}, "pending": 4}))).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, body) = raw(&env.app, "GET", &admin, "/admin/arbiter", &[], None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let shown = json_of(&body);
    assert_eq!(shown["gpu"][0]["group"], "g1");
    assert_eq!((shown["gpu"][0]["models"][0]["model"].as_str(), shown["gpu"][0]["models"][0]["users"].as_u64()), (Some("gemma4"), Some(1)));
    assert_eq!((shown["windows"][0]["row"].as_str(), shown["windows"][0]["pending"].as_u64()), (Some("oa"), Some(4)));
    assert!(shown["demands"].as_array().unwrap().is_empty(), "the demand was answered by the window");
}

mod extensions;
