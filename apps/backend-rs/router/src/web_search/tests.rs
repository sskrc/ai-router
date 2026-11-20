//! The server tool `web_search` over HTTP (W4 of ai-router-web-search-2026-11-07.md):
//! a request of the standard form against rows made in the tests, whose models
//! call the tool as a script says, and a SearXNG made in the tests.

use super::*;
use crate::liveness::Reach;
use crate::testing::{search_at, Answer, Env, Logs, Searxng};
use ai_router_core::arbiter::gpu::LeaseClass;
use axum::body::Body;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::StreamExt;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::time::Duration;
use tower::ServiceExt;

// ------------------------------------------------------------ the rows

/// What the model says in one step: maybe a thought (signed by an Anthropic
/// row), its text, its calls.
#[derive(Clone, Debug)]
struct Said {
    text: &'static str,
    calls: Vec<(&'static str, Value)>,
    /// The reply is cut at its length (`finish_reason: length`).
    cut: bool,
}

fn says(text: &'static str) -> Said {
    Said { text, calls: Vec::new(), cut: false }
}

fn searches(query: &str) -> Said {
    Said { calls: vec![(NAME, json!({"query": query}))], ..says("") }
}

/// Calls of these tools (with their inputs) in one step.
fn calls(calls: Vec<(&'static str, Value)>) -> Said {
    Said { calls, ..says("") }
}

/// A row's server of each family, whose model says what its script says, step
/// by step (then `done`), and keeps what it was sent.
#[derive(Clone, Default)]
struct Model {
    received: Arc<Mutex<Vec<Value>>>,
    script: Arc<Mutex<VecDeque<Said>>>,
    /// An Anthropic row thinks at each step and signs it with this.
    signature: Option<&'static str>,
}

impl Model {
    fn scripted(script: Vec<Said>) -> Self {
        Self { script: Arc::new(Mutex::new(script.into())), ..Self::default() }
    }

    fn requests(&self) -> Vec<Value> {
        self.received.lock().clone()
    }

    /// The step's number and what the model says in it.
    fn next(&self, body: &Value) -> (usize, Said) {
        let mut received = self.received.lock();
        received.push(body.clone());
        (received.len(), self.script.lock().pop_front().unwrap_or_else(|| says("done")))
    }

    async fn start(self) -> String {
        let app = Router::new()
            .route("/v1/chat/completions", post(openai))
            .route("/v1/messages", post(anthropic))
            .route("/v1/models/:model", get(|| async { StatusCode::NOT_FOUND }))
            .route("/api/show", post(|| async { Json(json!({"capabilities": ["completion", "tools"]})) }))
            .route("/api/chat", post(ollama))
            .with_state(self);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}")
    }
}

fn sse(events: Vec<Value>, done: bool) -> Response {
    let mut text: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
    if done {
        text.push_str("data: [DONE]\n\n");
    }
    Response::builder().header("content-type", "text/event-stream").body(Body::from(text)).unwrap()
}

async fn openai(State(model): State<Model>, Json(body): Json<Value>) -> Response {
    let (step, said) = model.next(&body);
    let calls: Vec<Value> =
        said.calls.iter().enumerate().map(|(at, (name, input))| json!({"id": format!("call_{step}_{at}"), "type": "function", "function": {"name": name, "arguments": input.to_string()}})).collect();
    let finish = match (said.cut, calls.is_empty()) {
        (true, _) => "length",
        (false, true) => "stop",
        (false, false) => "tool_calls",
    };
    let usage = json!({"prompt_tokens": 7, "completion_tokens": 3});
    if body["stream"] == true {
        let mut events = Vec::new();
        if !said.text.is_empty() {
            events.push(json!({"choices": [{"delta": {"content": said.text}}]}));
        }
        for (at, call) in calls.iter().enumerate() {
            events.push(json!({"choices": [{"delta": {"tool_calls": [{"index": at, "id": call["id"], "type": "function", "function": call["function"]}]}}]}));
        }
        events.push(json!({"choices": [{"delta": {}, "finish_reason": finish}], "usage": usage}));
        return sse(events, true);
    }
    let mut message = json!({"role": "assistant", "content": said.text});
    if !calls.is_empty() {
        message["tool_calls"] = json!(calls);
    }
    Json(json!({"choices": [{"message": message, "finish_reason": finish}], "usage": usage})).into_response()
}

async fn ollama(State(model): State<Model>, Json(body): Json<Value>) -> Response {
    let (_, said) = model.next(&body);
    // Ollama gives its calls no id.
    let calls: Vec<Value> = said.calls.iter().map(|(name, input)| json!({"function": {"name": name, "arguments": input}})).collect();
    let mut message = json!({"role": "assistant", "content": said.text});
    if !calls.is_empty() {
        message["tool_calls"] = json!(calls);
    }
    let done = json!({"message": message, "done": true, "prompt_eval_count": 7, "eval_count": 3});
    if body["stream"] == true {
        return Response::builder().header("content-type", "application/x-ndjson").body(Body::from(format!("{done}\n"))).unwrap();
    }
    Json(done).into_response()
}

async fn anthropic(State(model): State<Model>, Json(body): Json<Value>) -> Response {
    let (step, said) = model.next(&body);
    let mut blocks = Vec::new();
    if let Some(signature) = model.signature {
        blocks.push(json!({"type": "thinking", "thinking": format!("thought {step}"), "signature": format!("{signature}{step}")}));
    }
    if !said.text.is_empty() {
        blocks.push(json!({"type": "text", "text": said.text}));
    }
    for (at, (name, input)) in said.calls.iter().enumerate() {
        blocks.push(json!({"type": "tool_use", "id": format!("toolu_{step}x{at}"), "name": name, "input": input}));
    }
    let stop = if said.calls.is_empty() { "end_turn" } else { "tool_use" };
    if body["stream"] != true {
        return Json(json!({"id": "msg_1", "type": "message", "role": "assistant", "content": blocks, "stop_reason": stop, "usage": {"input_tokens": 7, "output_tokens": 3}})).into_response();
    }
    let mut events = vec![json!({"type": "message_start", "message": {"usage": {"input_tokens": 7}}})];
    for (index, block) in blocks.iter().enumerate() {
        match block["type"].as_str().unwrap() {
            "thinking" => {
                events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}));
                events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "thinking_delta", "thinking": block["thinking"]}}));
                events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "signature_delta", "signature": block["signature"]}}));
            }
            "text" => {
                events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}}));
                events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": block["text"]}}));
            }
            _ => {
                events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "tool_use", "id": block["id"], "name": block["name"], "input": {}}}));
                events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": block["input"].to_string()}}));
            }
        }
        events.push(json!({"type": "content_block_stop", "index": index}));
    }
    events.push(json!({"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 3}}));
    events.push(json!({"type": "message_stop"}));
    sse(events, false)
}

// ------------------------------------------------------------ the router

/// A token that may chat and search, with room to.
const SEARCHING: &str = r#"{"models": ["*"], "services": ["llm", "search"], "max_class": "interactive", "concurrency": {"interactive": 50, "user_job": 50, "batch": 50}, "rate_per_minute": 100000}"#;

/// A router over one row of `family` at `url` (the model's server), with the
/// SearXNG at `searxng` (none: no search on the machine).
fn router(family: &str, url: &str, searxng: Option<&str>) -> Env {
    let url = if family == "ollama" { url.to_string() } else { format!("{url}/v1") };
    let search = searxng.and_then(search_at);
    Env::configured(json!([{"service": family, "url": url, "model": "m", "id": "row", "group": "g1"}]), move |serving| serving.search = search)
}

/// The SearXNG's answer: a result on `host` for each of `paths`.
fn found_on(host: &str, paths: &[&str]) -> Value {
    let results: Vec<Value> = paths
        .iter()
        .map(|path| json!({"title": format!("Page {path}"), "url": format!("https://{host}/{path}"), "content": format!("lines of {path}"), "engine": "google", "publishedDate": "2026-11-01T00:00:00"}))
        .collect();
    json!({"results": results})
}

async fn searxng_finding(host: &str, paths: &[&str]) -> Searxng {
    let searxng = Searxng::start().await;
    searxng.answers(vec![found_on(host, paths)]);
    searxng
}

fn declared() -> Value {
    json!({"type": "web_search_20250305", "name": "web_search"})
}

fn asking(stream: bool, tools: Value) -> Value {
    json!({"model": "row", "max_tokens": 100, "stream": stream, "messages": [{"role": "user", "content": "what is new"}], "tools": tools})
}

async fn messages(env: &Env, token: &str, body: Value) -> Answer {
    env.post_json(token, "/v1/messages", &[], body).await
}

/// The events of a stream, by name.
fn events_of(text: &str) -> Vec<(String, Value)> {
    text.split("\n\n")
        .filter(|chunk| !chunk.trim().is_empty())
        .filter_map(|chunk| {
            let name = chunk.lines().find_map(|line| line.strip_prefix("event: "))?.to_string();
            let data = chunk.lines().find_map(|line| line.strip_prefix("data: "))?;
            Some((name, serde_json::from_str(data).unwrap()))
        })
        .collect()
}

/// A stream read as an SDK reads it: the message of `message_start`, each block
/// of `content_block_start` grown by its deltas, and the `message_delta`.
/// The indexes are checked to come in order, each block opened once and
/// closed before the next.
fn message_of_stream(text: &str) -> Value {
    let events = events_of(text);
    let mut message = Value::Null;
    let mut blocks: Vec<Value> = Vec::new();
    let mut partial = String::new();
    let mut open: Option<usize> = None;
    for (name, data) in events {
        match name.as_str() {
            "message_start" => message = data["message"].clone(),
            "content_block_start" => {
                assert!(open.is_none(), "a block opened before {open:?} closed: {data}");
                let index = data["index"].as_u64().unwrap() as usize;
                assert_eq!(index, blocks.len(), "the blocks come in order: {data}");
                blocks.push(data["content_block"].clone());
                open = Some(index);
                partial.clear();
            }
            "content_block_delta" => {
                let index = data["index"].as_u64().unwrap() as usize;
                assert_eq!(Some(index), open, "a delta of the open block: {data}");
                let block = &mut blocks[index];
                let delta = &data["delta"];
                match delta["type"].as_str().unwrap() {
                    "text_delta" => block["text"] = json!(format!("{}{}", block["text"].as_str().unwrap(), delta["text"].as_str().unwrap())),
                    "thinking_delta" => block["thinking"] = json!(format!("{}{}", block["thinking"].as_str().unwrap(), delta["thinking"].as_str().unwrap())),
                    "signature_delta" => block["signature"] = delta["signature"].clone(),
                    "input_json_delta" => partial.push_str(delta["partial_json"].as_str().unwrap()),
                    other => panic!("a delta of {other}"),
                }
            }
            "content_block_stop" => {
                let index = data["index"].as_u64().unwrap() as usize;
                assert_eq!(Some(index), open);
                if !partial.is_empty() {
                    blocks[index]["input"] = serde_json::from_str(&partial).unwrap();
                }
                open = None;
            }
            "message_delta" => {
                message["stop_reason"] = data["delta"]["stop_reason"].clone();
                message["usage"] = data["usage"].clone();
            }
            "message_stop" | "ping" | "ai_router_wait" => {}
            other => panic!("an event {other}: {data}"),
        }
    }
    message["content"] = json!(blocks);
    message
}

/// A reply, whole or streamed, as the message the SDK gives.
fn message_of(answer: &Answer, stream: bool) -> Value {
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    if stream {
        message_of_stream(&answer.text())
    } else {
        answer.json()
    }
}

fn kinds(message: &Value) -> Vec<String> {
    message["content"].as_array().unwrap().iter().map(|block| block["type"].as_str().unwrap().to_string()).collect()
}

fn blocks_of_kind<'a>(message: &'a Value, kind: &str) -> Vec<&'a Value> {
    message["content"].as_array().unwrap().iter().filter(|block| block["type"] == kind).collect()
}

/// How many searches the SearXNG was asked (each reads a second page when
/// the first did not fill the count).
fn searched(searxng: &Searxng) -> usize {
    searxng.asked().iter().filter(|asked| asked.get("pageno").map(String::as_str) == Some("1")).count()
}

/// What the model was sent at step `step` (1 is the first).
fn sent(model: &Model, step: usize) -> Value {
    model.requests()[step - 1].clone()
}

// ------------------------------------------------------------ the tests

/// A declared search runs and the model goes on: the caller is shown the call
/// and its results as Anthropic's blocks, whole and streamed alike; the model
/// was shown a tool of one `query` and the results as the call's result; the
/// usage is the request's; the words and the results stay out of the log.
#[tokio::test]
async fn a_declared_search_runs_and_the_model_goes_on() {
    let searxng = searxng_finding("docs.example.org", &["a", "b"]).await;
    for stream in [false, true] {
        let model = Model::scripted(vec![Said { text: "Let me look.", ..searches("rust 2026") }, says("Rust is new.")]);
        let env = router("openai", &model.clone().start().await, Some(&searxng.url));
        let token = env.token("app", SEARCHING);
        let logs = Logs::capture();
        let answer = messages(&env, &token, asking(stream, json!([declared(), {"name": "look", "input_schema": {"type": "object"}}]))).await;
        let message = message_of(&answer, stream);
        assert_eq!(kinds(&message), ["text", "server_tool_use", "web_search_tool_result", "text"], "stream={stream}: {message}");
        let call = &message["content"][1];
        let id = call["id"].as_str().unwrap();
        assert!(id.starts_with("srvtoolu_"), "{id}");
        assert_eq!((call["name"].as_str(), &call["input"]), (Some("web_search"), &json!({"query": "rust 2026"})));
        let result = &message["content"][2];
        assert_eq!(result["tool_use_id"], id);
        let results = result["content"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!((results[0]["type"].as_str(), results[0]["url"].as_str(), results[0]["title"].as_str()), (Some("web_search_result"), Some("https://docs.example.org/a"), Some("Page a")));
        assert_eq!(results[0]["page_age"], "2026-11-01T00:00:00");
        let sealed = results[0]["encrypted_content"].as_str().unwrap();
        assert!(!sealed.contains("lines of a"), "the lines are sealed");
        assert_eq!(message["content"][3]["text"], "Rust is new.");
        assert_eq!(message["stop_reason"], "end_turn");
        assert_eq!(message["usage"]["server_tool_use"], json!({"web_search_requests": 1}));
        assert_eq!((message["usage"]["input_tokens"].as_u64(), message["usage"]["output_tokens"].as_u64()), (Some(14), Some(6)), "the two steps'");

        // The model was shown the tool in the declaration's place, then its call's result.
        let first = sent(&model, 1);
        assert_eq!(first["tools"][0]["function"]["name"], "web_search");
        assert_eq!(first["tools"][0]["function"]["parameters"]["required"], json!(["query"]));
        assert_eq!(first["tools"][1]["function"]["name"], "look");
        let second = sent(&model, 2);
        let turn = second["messages"].as_array().unwrap();
        assert_eq!(turn.len(), 3, "{second}");
        assert_eq!(turn[1]["tool_calls"][0]["function"]["name"], "web_search");
        let row_id = turn[1]["tool_calls"][0]["id"].as_str().unwrap();
        assert_eq!(row_id, row_id_of(id), "the id later requests give it");
        assert_eq!((turn[2]["role"].as_str(), turn[2]["tool_call_id"].as_str()), (Some("tool"), Some(row_id)));
        let read = turn[2]["content"].as_str().unwrap();
        assert!(read.starts_with("[1] Page a\nURL: https://docs.example.org/a\nPublished: 2026-11-01T00:00:00\nlines of a"), "{read}");
        assert_eq!(answer.header("x-ai-row"), None, "the row is not told");

        let log = logs.text();
        for secret in ["rust 2026", "docs.example.org", "lines of a", "Page a"] {
            assert!(!log.contains(secret), "{secret} is in the log: {log}");
        }
    }
    assert_eq!(searched(&searxng), 2);
    assert_eq!(searxng.asked()[0]["q"], "rust 2026");
    assert!(searxng.seen.elsewhere.lock().is_empty(), "the router went to an address of the results");
}

/// The blocks of a reply sent back go on with the conversation: the results
/// are read back from their `encrypted_content` into what the model read when
/// it searched, and a new message of the caller's starts a new turn.
#[tokio::test]
async fn the_blocks_sent_back_go_on_with_the_conversation() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    for family in ["openai", "ollama", "anthropic"] {
        let model = Model::scripted(vec![searches("rust"), says("Rust is new."), says("And then.")]);
        let env = router(family, &model.clone().start().await, Some(&searxng.url));
        let token = env.token("app", SEARCHING);
        let first = messages(&env, &token, asking(false, json!([declared()]))).await.json();
        let read_then = sent(&model, 2)["messages"].clone();
        let mut body = asking(false, json!([declared()]));
        body["messages"] = json!([{"role": "user", "content": "what is new"}, {"role": "assistant", "content": first["content"]}, {"role": "user", "content": "more"}]);
        let answer = messages(&env, &token, body).await;
        assert_eq!(answer.status, StatusCode::OK, "{family}: {}", answer.text());
        assert_eq!(answer.json()["content"][0]["text"], "And then.");
        let read_now = sent(&model, 3)["messages"].clone();
        match family {
            "anthropic" => {
                // The row's own form: the call and its result as a tool_use and a tool_result.
                assert_eq!(read_now[1]["content"][0]["type"], "tool_use");
                assert_eq!(read_now[1]["content"][0], read_then[1]["content"][0], "{family}");
                assert_eq!(read_now[2]["content"][0], read_then[2]["content"][0], "{family}");
            }
            _ => assert_eq!(read_now.as_array().unwrap()[..3], read_then.as_array().unwrap()[..3], "{family}: the model reads the turn as it did"),
        }
        let said_after = read_now.as_array().unwrap().iter().rev().find(|message| message["role"] == "assistant").unwrap().clone();
        assert!(said_after.to_string().contains("Rust is new."), "{said_after}");
    }
}

/// An `encrypted_content` that is changed, missing, another token's or under
/// another call is refused, before the model is called.
#[tokio::test]
async fn a_changed_or_anothers_encrypted_content_is_refused() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::scripted(vec![searches("rust"), says("Rust is new.")]);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    let other = env.token("other", SEARCHING);
    let first = messages(&env, &token, asking(false, json!([declared()]))).await.json();
    let sent_back = |content: Value| {
        let mut body = asking(false, json!([declared()]));
        body["messages"] = json!([{"role": "user", "content": "what is new"}, {"role": "assistant", "content": content}, {"role": "user", "content": "more"}]);
        body
    };
    let content = first["content"].clone();
    assert_eq!(messages(&env, &token, sent_back(content.clone())).await.status, StatusCode::OK);
    let calls = model.requests().len();

    let mut changed = content.clone();
    let text = changed[1]["content"][0]["encrypted_content"].as_str().unwrap().to_string();
    let flipped = if text.ends_with('A') { 'B' } else { 'A' };
    changed[1]["content"][0]["encrypted_content"] = json!(format!("{}{flipped}", &text[..text.len() - 1]));
    let mut missing = content.clone();
    missing[1]["content"][0].as_object_mut().unwrap().remove("encrypted_content");
    let mut moved = content.clone();
    moved[0]["id"] = json!("srvtoolu_0123456789abcdef01234567");
    moved[1]["tool_use_id"] = json!("srvtoolu_0123456789abcdef01234567");
    for (body, holder, said) in [(changed, &token, "changed"), (missing, &token, "missing"), (moved, &token, "under another call"), (content, &other, "another token's")] {
        let answer = messages(&env, holder, sent_back(body)).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_encrypted_content"), "{said}");
    }
    assert_eq!(model.requests().len(), calls, "the model was not called");

    // The plain fields are not what is read back: the sealed lines are.
    let mut retitled = first["content"].clone();
    retitled[1]["content"][0]["title"] = json!("Something else");
    assert_eq!(messages(&env, &token, sent_back(retitled)).await.status, StatusCode::OK);
    assert!(sent(&model, model.requests().len())["messages"][2]["content"].as_str().unwrap().starts_with("[1] Page a"));
}

/// `max_uses` counts the searches of a turn: past it the call's result is
/// `max_uses_exceeded` and SearXNG is not asked. A turn that goes on in a
/// later request (the caller's tool results) counts the searches before it.
#[tokio::test]
async fn max_uses_counts_the_searches_of_the_turn() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::scripted(vec![searches("one"), searches("two"), says("done")]);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    let tool = json!({"type": "web_search_20250305", "name": "web_search", "max_uses": 1});
    let message = messages(&env, &token, asking(false, json!([tool.clone()]))).await.json();
    assert_eq!(kinds(&message), ["server_tool_use", "web_search_tool_result", "server_tool_use", "web_search_tool_result", "text"]);
    assert!(message["content"][1]["content"].is_array());
    assert_eq!(message["content"][3]["content"], json!({"type": "web_search_tool_result_error", "error_code": "max_uses_exceeded"}));
    assert_eq!(message["usage"]["server_tool_use"]["web_search_requests"], 1);
    assert_eq!(searched(&searxng), 1);
    assert!(sent(&model, 3)["messages"][4]["content"].as_str().unwrap().contains("max_uses_exceeded"));

    // A turn of two requests: a search and a tool of the caller's, then its result.
    model.script.lock().extend([calls(vec![(NAME, json!({"query": "three"})), ("look", json!({}))]), searches("four"), says("done")]);
    let mut body = asking(false, json!([tool.clone(), {"name": "look", "input_schema": {"type": "object"}}]));
    let first = messages(&env, &token, body.clone()).await.json();
    assert_eq!(first["stop_reason"], "tool_use");
    let look = blocks_of_kind(&first, "tool_use")[0]["id"].clone();
    body["messages"] = json!([
        {"role": "user", "content": "what is new"},
        {"role": "assistant", "content": first["content"]},
        {"role": "user", "content": [{"type": "tool_result", "tool_use_id": look, "content": "seen"}]}
    ]);
    let second = messages(&env, &token, body.clone()).await.json();
    assert_eq!(kinds(&second), ["web_search_tool_result", "server_tool_use", "web_search_tool_result", "text"], "{second}");
    assert!(second["content"][0]["content"].is_array(), "the first of the turn ran");
    assert_eq!(second["content"][2]["content"]["error_code"], "max_uses_exceeded", "the second of the turn, in a later request");
    assert_eq!(searched(&searxng), 2);

    // A message of the caller's own starts a turn again.
    model.script.lock().extend([searches("five"), says("done")]);
    let mut messages_then = body["messages"].as_array().unwrap().clone();
    messages_then.push(json!({"role": "assistant", "content": second["content"]}));
    messages_then.push(json!({"role": "user", "content": "and now"}));
    body["messages"] = json!(messages_then);
    let third = messages(&env, &token, body).await.json();
    assert!(blocks_of_kind(&third, "web_search_tool_result")[0]["content"].is_array(), "{third}");
}

/// A search and a tool of the caller's in one step: the request stops with
/// `tool_use`, the search not run; the request with the caller's results runs
/// it first, and its result is the first block of that reply. The model reads
/// both results after its call, as the next request reads them back.
#[tokio::test]
async fn a_tool_of_the_callers_beside_a_search_stops_the_request() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    for stream in [false, true] {
        let model = Model::scripted(vec![Said { text: "Both.", ..calls(vec![(NAME, json!({"query": "rust"})), ("look", json!({"x": 1}))]) }, says("Here.")]);
        let env = router("openai", &model.clone().start().await, Some(&searxng.url));
        let token = env.token("app", SEARCHING);
        let asked_before = searched(&searxng);
        let mut body = asking(stream, json!([declared(), {"name": "look", "input_schema": {"type": "object"}}]));
        let first = message_of(&messages(&env, &token, body.clone()).await, stream);
        assert_eq!(kinds(&first), ["text", "server_tool_use", "tool_use"], "{first}");
        assert_eq!(first["stop_reason"], "tool_use");
        assert_eq!(first["usage"]["server_tool_use"]["web_search_requests"], 0);
        assert_eq!(searched(&searxng), asked_before, "not run yet");
        let search = first["content"][1]["id"].as_str().unwrap().to_string();
        let look = first["content"][2]["id"].clone();
        body["messages"] = json!([
            {"role": "user", "content": "what is new"},
            {"role": "assistant", "content": first["content"]},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": look, "content": "seen"}]}
        ]);
        let second = message_of(&messages(&env, &token, body.clone()).await, stream);
        assert_eq!(kinds(&second), ["web_search_tool_result", "text"], "{second}");
        assert_eq!(second["content"][0]["tool_use_id"], search);
        assert_eq!(second["stop_reason"], "end_turn");
        assert_eq!(second["usage"]["server_tool_use"]["web_search_requests"], 1);
        assert_eq!(searched(&searxng), asked_before + 1);
        let read = sent(&model, 2)["messages"].clone();
        assert_eq!(read[1]["tool_calls"].as_array().unwrap().len(), 2);
        assert_eq!((read[2]["role"].as_str(), read[2]["content"].as_str()), (Some("tool"), Some("seen")));
        assert_eq!((read[3]["role"].as_str(), read[3]["tool_call_id"].as_str()), (Some("tool"), Some(row_id_of(&search).as_str())));

        // The whole exchange sent back reads as the model read it.
        let mut all = body["messages"].as_array().unwrap().clone();
        all.push(json!({"role": "assistant", "content": second["content"]}));
        all.push(json!({"role": "user", "content": "more"}));
        body["messages"] = json!(all);
        assert_eq!(message_of(&messages(&env, &token, body).await, stream)["content"][0]["text"], "done");
        assert_eq!(sent(&model, 3)["messages"].as_array().unwrap()[..4], read.as_array().unwrap()[..4]);
    }
}

/// A search that fails is a block of its own, the reply 200: SearXNG does not
/// answer (`unavailable`), the machine has none (`unavailable`), the token's
/// minute is used up (`too_many_requests`), the words are too long
/// (`query_too_long`), the model gave no words (`invalid_tool_input`).
#[tokio::test]
async fn a_failed_search_is_a_block_of_its_own() {
    let searxng = Searxng::start().await;
    searxng.refuses(500, "boom", 1);
    let long = "w".repeat(crate::search::QUERY_MAX_CHARS + 1);
    let cases: Vec<(Option<&str>, &str, Said, &str)> = vec![
        (Some(&searxng.url), SEARCHING, searches("rust"), "unavailable"),
        (None, SEARCHING, searches("rust"), "unavailable"),
        (Some(&searxng.url), SEARCHING, calls(vec![(NAME, json!({"words": "rust"}))]), "invalid_tool_input"),
        (
            Some(&searxng.url),
            r#"{"models": ["*"], "services": ["llm", "search"], "max_class": "interactive", "concurrency": {"interactive": 50}, "rate_per_minute": 1}"#,
            searches("rust"),
            "too_many_requests",
        ),
        (Some(&searxng.url), SEARCHING, searches(&long), "query_too_long"),
    ];
    for (at, policy, said, code) in cases {
        let model = Model::scripted(vec![said, says("Sorry.")]);
        let env = router("openai", &model.clone().start().await, at);
        let token = env.token("app", policy);
        let message = messages(&env, &token, asking(false, json!([declared()]))).await.json();
        assert_eq!(message["content"][1]["content"], json!({"type": "web_search_tool_result_error", "error_code": code}), "{code}: {message}");
        assert_eq!(message["usage"]["server_tool_use"]["web_search_requests"], 0, "{code}");
        assert_eq!(message["content"][2]["text"], "Sorry.");
        assert!(sent(&model, 2)["messages"][2]["content"].as_str().unwrap().contains(code), "{code}: the model is told");
    }
}

/// The domains of the declaration keep the results to them; both lists, or a
/// domain that is none, are refused. `user_location`'s country is SearXNG's
/// language.
#[tokio::test]
async fn the_declaration_keeps_the_search_to_its_domains_and_place() {
    let searxng = Searxng::start().await;
    let mut both = found_on("docs.example.org", &["a"]);
    both["results"].as_array_mut().unwrap().extend(found_on("blog.other.net", &["b"])["results"].as_array().unwrap().clone());
    searxng.answers(vec![both]);
    let model = Model::scripted(vec![searches("rust"), says("ok"), searches("rust"), says("ok")]);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    let tool = json!({"type": "web_search_20260318", "name": "web_search", "allowed_domains": ["example.org"], "user_location": {"type": "approximate", "country": "jp", "city": "Tokyo", "timezone": "Asia/Tokyo"}});
    let message = messages(&env, &token, asking(false, json!([tool]))).await.json();
    let urls: Vec<&str> = message["content"][1]["content"].as_array().unwrap().iter().map(|result| result["url"].as_str().unwrap()).collect();
    assert_eq!(urls, ["https://docs.example.org/a"]);
    assert_eq!(searxng.asked()[0]["language"], "ja-JP");
    let blocked = json!({"type": "web_search_20260209", "name": "web_search", "blocked_domains": ["example.org"], "user_location": {"type": "approximate", "country": "AQ"}});
    let message = messages(&env, &token, asking(false, json!([blocked]))).await.json();
    let urls: Vec<&str> = message["content"][1]["content"].as_array().unwrap().iter().map(|result| result["url"].as_str().unwrap()).collect();
    assert_eq!(urls, ["https://blog.other.net/b"]);
    assert!(!searxng.asked().last().unwrap().contains_key("language"), "a country SearXNG has no locale for");

    let calls = model.requests().len();
    for (tool, code) in [
        (json!({"type": "web_search_20250305", "name": "web_search", "allowed_domains": ["a.example"], "blocked_domains": ["b.example"]}), "conflicting_domains"),
        (json!({"type": "web_search_20250305", "name": "web_search", "allowed_domains": ["https://a.example"]}), "invalid_domains"),
        (json!({"type": "web_search_20250305", "name": "web_search", "allowed_domains": "a.example"}), "invalid_domains"),
        (json!({"type": "web_search_20250305", "name": "web_search", "user_location": {"type": "approximate", "country": "JPN"}}), "invalid_user_location"),
        (json!({"type": "web_search_20250305", "name": "web_search", "user_location": {"type": "exact", "country": "JP"}}), "invalid_user_location"),
        (json!({"type": "web_search_20250305", "name": "web_search", "user_location": {"type": "approximate"}}), "invalid_user_location"),
    ] {
        let answer = messages(&env, &token, asking(false, json!([tool]))).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, code), "{tool}");
    }
    assert_eq!(model.requests().len(), calls);
}

/// The three versions are taken and each is called directly, whatever its
/// `allowed_callers`; `response_inclusion`, `cache_control` and the like are
/// read and have nothing to act on. A version the router does not know, a
/// name that is not the tool's, the tool twice or beside a tool of the
/// caller's of its name are refused.
#[tokio::test]
async fn the_versions_and_the_fields_of_the_declaration() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::default();
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    for tool in [
        json!({"type": "web_search_20250305", "name": "web_search", "max_uses": 3, "cache_control": {"type": "ephemeral"}}),
        json!({"type": "web_search_20260209", "name": "web_search", "allowed_callers": ["code_execution_20260120"]}),
        json!({"type": "web_search_20260318", "name": "web_search", "allowed_callers": ["direct"], "response_inclusion": "excluded", "max_uses": null, "defer_loading": false, "strict": true}),
    ] {
        model.script.lock().extend([searches("rust"), says("ok")]);
        let message = messages(&env, &token, asking(false, json!([tool]))).await.json();
        assert_eq!(kinds(&message), ["server_tool_use", "web_search_tool_result", "text"], "{tool}");
    }
    let calls = model.requests().len();
    let custom = json!({"name": "web_search", "input_schema": {"type": "object"}});
    for (tools, code) in [
        (json!([{"type": "web_search_20990101", "name": "web_search"}]), "unsupported_tool_version"),
        (json!([{"type": "web_search", "name": "web_search"}]), "unsupported_tool_version"),
        (json!([{"type": "web_search_20250305", "name": "search"}]), "invalid_web_search_tool"),
        (json!([declared(), declared()]), "invalid_web_search_tool"),
        (json!([declared(), custom]), "invalid_web_search_tool"),
        (json!([{"type": "web_search_20250305", "name": "web_search", "max_uses": 0}]), "invalid_web_search_tool"),
        (json!([{"type": "web_search_20250305", "name": "web_search", "allowed_callers": "direct"}]), "invalid_web_search_tool"),
        (json!([{"type": "web_search_20260318", "name": "web_search", "response_inclusion": "some"}]), "invalid_web_search_tool"),
        (json!([{"type": "web_fetch_20250910", "name": "web_fetch"}]), "unsupported_tool"),
    ] {
        let answer = messages(&env, &token, asking(false, tools.clone())).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, code), "{tools}");
    }
    assert_eq!(model.requests().len(), calls);
}

/// A token that may not search is refused a request that declares the tool
/// (rather than answered without a search it would not see); one whose row's
/// model calls no tools is refused it too. A request without the declaration
/// is served as before, a tool of the caller's named `web_search` included.
#[tokio::test]
async fn who_may_search_and_a_request_without_the_declaration() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::scripted(vec![searches("rust")]);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let chat_only = env.token("chat", r#"{"models": ["*"], "services": ["llm"]}"#);
    let answer = messages(&env, &chat_only, asking(false, json!([declared()]))).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "web_search_not_allowed"));
    assert!(model.requests().is_empty());

    // Without the declaration: the caller's own `web_search` is its tool, and its call comes back.
    let answer = messages(&env, &chat_only, asking(false, json!([{"name": "web_search", "input_schema": {"type": "object"}}]))).await.json();
    assert_eq!(kinds(&answer), ["tool_use"]);
    assert_eq!(answer["stop_reason"], "tool_use");
    assert!(answer["usage"].get("server_tool_use").is_none(), "{answer}");
    assert!(searxng.asked().is_empty());
    let streamed = message_of(&messages(&env, &chat_only, asking(true, json!([]))).await, true);
    assert!(streamed["usage"].get("server_tool_use").is_none());

    // A row whose model calls no tools, as its server said in the last round.
    let ollama = Router::new().route("/api/show", post(|| async { Json(json!({"capabilities": ["completion"]})) })).route("/api/version", get(|| async { Json(json!({"version": "0.40.0"})) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, ollama).await.unwrap() });
    let env = router("ollama", &url, Some(&searxng.url));
    env.hear(|_| Reach::Up).await;
    let token = env.token("app", SEARCHING);
    let answer = messages(&env, &token, asking(false, json!([declared()]))).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "web_search_not_supported"));
}

/// A model that searches at every step is stopped after the request's steps
/// with `pause_turn`, its last call not run; sent back as it is, the reply goes
/// on: that call runs first, then the model.
#[tokio::test]
async fn the_steps_of_a_request_end_in_pause_turn() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let mut script: Vec<Said> = (0..STEPS_PER_REQUEST).map(|_| searches("again")).collect();
    script.push(says("At last."));
    for stream in [false, true] {
        let model = Model::scripted(script.clone());
        let env = router("openai", &model.clone().start().await, Some(&searxng.url));
        let token = env.token("app", r#"{"models": ["*"], "services": ["llm", "search"], "rate_per_minute": 100000}"#);
        let tool = json!({"type": "web_search_20250305", "name": "web_search", "max_uses": 50});
        let mut body = asking(stream, json!([tool]));
        let first = message_of(&messages(&env, &token, body.clone()).await, stream);
        assert_eq!(model.requests().len(), STEPS_PER_REQUEST);
        assert_eq!(first["stop_reason"], "pause_turn");
        assert_eq!(blocks_of_kind(&first, "server_tool_use").len(), STEPS_PER_REQUEST);
        assert_eq!(blocks_of_kind(&first, "web_search_tool_result").len(), STEPS_PER_REQUEST - 1);
        assert_eq!(kinds(&first).last().map(String::as_str), Some("server_tool_use"), "the last call is not run");
        assert_eq!(first["usage"]["server_tool_use"]["web_search_requests"], STEPS_PER_REQUEST - 1);
        let pending = blocks_of_kind(&first, "server_tool_use").last().unwrap()["id"].clone();
        body["messages"] = json!([{"role": "user", "content": "what is new"}, {"role": "assistant", "content": first["content"]}]);
        let second = message_of(&messages(&env, &token, body).await, stream);
        assert_eq!(kinds(&second), ["web_search_tool_result", "text"], "{second}");
        assert_eq!(second["content"][0]["tool_use_id"], pending);
        assert_eq!(second["stop_reason"], "end_turn");
    }
}

/// A caller that goes away while a search runs stops it: the request's place
/// among the token's and the row's slot are given back, and the model is not
/// called again.
#[tokio::test]
async fn a_caller_that_goes_away_during_a_search_stops_the_request() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let gate = searxng.gate();
    let model = Model::scripted(vec![searches("rust"), says("never")]);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let (record, secret) = crate::tokens::create(&env.db, "app", crate::policy::Policy::parse(SEARCHING).unwrap()).unwrap();
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header("authorization", format!("Bearer {}", secret.expose()))
        .header("content-type", "application/json")
        .body(Body::from(asking(true, json!([declared()])).to_string()))
        .unwrap();
    let response = env.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body().into_data_stream();
    let mut seen = String::new();
    let started = std::time::Instant::now();
    while !seen.contains("server_tool_use") || searxng.asked().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(10), "the search did not start: {seen}");
        tokio::select! {
            chunk = body.next() => seen.push_str(&String::from_utf8_lossy(&chunk.unwrap().unwrap())),
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
    }
    assert_eq!(env.state.serving.limits.running_of(&record.id, LeaseClass::Interactive), 1, "held while it searches");
    drop(body);
    let started = std::time::Instant::now();
    while env.state.serving.limits.running_of(&record.id, LeaseClass::Interactive) != 0 {
        assert!(started.elapsed() < Duration::from_secs(5), "the request was not given back");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(model.requests().len(), 1, "the model was not called again");
    let table = crate::endpoints::load(&env.db).unwrap();
    let row = ai_router_core::config::llm_models(&table).remove(0);
    assert!(env.state.serving.slots.is_free(&row));
}

/// An Anthropic row's signed thoughts go on with the loop as they came: its
/// second step is sent its thought and call of the first, and the result as
/// the call's; sent back by the caller, they reach it the same.
#[tokio::test]
async fn an_anthropic_rows_signed_thoughts_go_on_through_the_searches() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    for stream in [false, true] {
        let model = Model { signature: Some("SIG"), ..Model::scripted(vec![searches("rust"), says("Rust is new."), says("More.")]) };
        let env = router("anthropic", &model.clone().start().await, Some(&searxng.url));
        let token = env.token("app", SEARCHING);
        let mut body = asking(stream, json!([declared()]));
        body["thinking"] = json!({"type": "adaptive"});
        let message = message_of(&messages(&env, &token, body.clone()).await, stream);
        assert_eq!(kinds(&message), ["thinking", "server_tool_use", "web_search_tool_result", "thinking", "text"], "{message}");
        assert_eq!(message["content"][0]["signature"], "SIG1");
        assert_eq!(message["content"][1]["id"], "srvtoolu_1x0", "the row's own id, as the router's");
        assert_eq!(message["content"][3]["signature"], "SIG2");
        let second = sent(&model, 2);
        assert_eq!(
            second["messages"][1]["content"],
            json!([{"type": "thinking", "thinking": "thought 1", "signature": "SIG1"}, {"type": "tool_use", "id": "toolu_1x0", "name": "web_search", "input": {"query": "rust"}}])
        );
        assert_eq!(second["messages"][2]["content"][0]["type"], "tool_result");
        assert_eq!(second["messages"][2]["content"][0]["tool_use_id"], "toolu_1x0");
        assert_eq!(second["tools"], sent(&model, 1)["tools"], "the tools a thought is bound to stay");

        body["messages"] = json!([{"role": "user", "content": "what is new"}, {"role": "assistant", "content": message["content"]}, {"role": "user", "content": "more"}]);
        assert_eq!(messages(&env, &token, body).await.status, StatusCode::OK);
        let third = sent(&model, 3);
        assert_eq!(third["messages"][1], second["messages"][1], "the first step as it came");
        assert_eq!(third["messages"][2], second["messages"][2]);
        assert_eq!(third["messages"][3]["content"][0], json!({"type": "thinking", "thinking": "thought 2", "signature": "SIG2"}));
        assert_eq!(third["tools"], second["tools"]);
    }
}

/// A system message among the messages (Anthropic's mid-conversation system
/// messages) keeps its place through the searches: the model reads it before
/// its steps, and the blocks sent back with system messages after them read
/// back as they were, request after request. While a call has no result
/// (`pause_turn`, a tool of the caller's beside it) a system message that says
/// something is refused: the call's result begins the next reply, and the
/// system message would stand between the call and its result, then and in
/// every request after. One that says nothing may stand there.
#[tokio::test]
async fn system_messages_keep_their_place_through_the_searches() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let roles = |messages: &Value| messages.as_array().unwrap().iter().map(|message| message["role"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    // Each result follows the call it answers, with nothing but other results between.
    let results_follow_calls = |messages: &Value| roles(messages).windows(2).all(|pair| pair[1] != "tool" || pair[0] == "assistant" || pair[0] == "tool");
    let note = |text: &str| json!({"role": "system", "content": text});
    let effort_only = json!({"role": "system", "content": [], "output_config": {"effort": "low"}});
    let refused = |answer: Answer| (answer.status, answer.code());
    for stream in [false, true] {
        let model = Model::scripted(vec![searches("rust"), says("Rust is new."), says("And then."), says("At last.")]);
        let env = router("openai", &model.clone().start().await, Some(&searxng.url));
        let token = env.token("app", SEARCHING);
        let mut body = asking(stream, json!([declared()]));
        body["messages"] = json!([{"role": "user", "content": "what is new"}, note("cite the pages")]);
        let first = message_of(&messages(&env, &token, body.clone()).await, stream);
        assert_eq!(kinds(&first), ["server_tool_use", "web_search_tool_result", "text"], "{first}");
        let read_then = sent(&model, 2)["messages"].clone();
        assert_eq!(roles(&read_then), ["user", "system", "assistant", "tool"]);
        assert_eq!(read_then[1]["content"], "cite the pages");

        // Sent back, with a system message after the caller's next: read back as it was.
        let mut conversation = vec![json!({"role": "user", "content": "what is new"}), note("cite the pages"), json!({"role": "assistant", "content": first["content"]}), json!({"role": "user", "content": "more"}), note("be brief")];
        body["messages"] = json!(conversation);
        let second = message_of(&messages(&env, &token, body.clone()).await, stream);
        let read_now = sent(&model, 3)["messages"].clone();
        assert_eq!(read_now.as_array().unwrap()[..4], read_then.as_array().unwrap()[..4], "the model reads the turn as it did");
        assert_eq!(roles(&read_now)[4..], ["assistant", "user", "system"]);

        // And the request after that: the same again, with the next reply and system message after it.
        conversation.extend([json!({"role": "assistant", "content": second["content"]}), json!({"role": "user", "content": "again"}), note("shorter")]);
        body["messages"] = json!(conversation);
        assert_eq!(message_of(&messages(&env, &token, body).await, stream)["content"][0]["text"], "At last.");
        let read_after = sent(&model, 4)["messages"].clone();
        assert_eq!(read_after.as_array().unwrap()[..7], read_now.as_array().unwrap()[..7]);
        assert_eq!(roles(&read_after)[7..], ["assistant", "user", "system"]);
    }

    // A turn paused with its call not run. A system message after it is refused, alone or with the
    // reply that would begin with the call's result; one that says nothing goes on.
    let mut script: Vec<Said> = (0..STEPS_PER_REQUEST).map(|_| searches("again")).collect();
    script.push(says("At last."));
    let model = Model::scripted(script);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    let tool = json!({"type": "web_search_20250305", "name": "web_search", "max_uses": 50});
    let mut body = asking(false, json!([tool]));
    let paused = messages(&env, &token, body.clone()).await.json();
    assert_eq!(paused["stop_reason"], "pause_turn");
    let pending = blocks_of_kind(&paused, "server_tool_use").last().unwrap()["id"].clone();
    let failed = json!({"type": "web_search_tool_result", "tool_use_id": pending, "content": {"type": "web_search_tool_result_error", "error_code": "unavailable"}});
    let paused_turn = vec![json!({"role": "user", "content": "what is new"}), json!({"role": "assistant", "content": paused["content"]})];
    let asked = model.requests().len();
    for after in [vec![note("answer now")], vec![note("answer now"), json!({"role": "assistant", "content": [failed, {"type": "text", "text": "so"}]}), json!({"role": "user", "content": "more"})]] {
        let mut conversation = paused_turn.clone();
        conversation.extend(after);
        body["messages"] = json!(conversation);
        assert_eq!(refused(messages(&env, &token, body.clone()).await), (StatusCode::BAD_REQUEST, "invalid_message".to_string()));
    }
    assert_eq!(model.requests().len(), asked, "the model was not called");
    let mut conversation = paused_turn.clone();
    conversation.push(effort_only.clone());
    body["messages"] = json!(conversation);
    let went_on = messages(&env, &token, body.clone()).await;
    assert_eq!(went_on.status, StatusCode::OK, "{}", went_on.text());
    assert_eq!(kinds(&went_on.json()), ["web_search_tool_result", "text"]);
    conversation.extend([json!({"role": "assistant", "content": went_on.json()["content"]}), json!({"role": "user", "content": "more"}), note("be brief")]);
    body["messages"] = json!(conversation);
    assert_eq!(messages(&env, &token, body).await.status, StatusCode::OK);
    let read = sent(&model, model.requests().len())["messages"].clone();
    assert!(results_follow_calls(&read), "{:?}", roles(&read));
    assert_eq!(roles(&read)[read.as_array().unwrap().len() - 5..], ["assistant", "tool", "assistant", "user", "system"]);

    // A tool of the caller's beside a search: a system message after the caller's results is refused
    // (the search's result begins the next reply); one that says nothing goes before them or after.
    let model = Model::scripted(vec![calls(vec![(NAME, json!({"query": "rust"})), ("look", json!({}))]), says("Here.")]);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    let mut body = asking(false, json!([declared(), {"name": "look", "input_schema": {"type": "object"}}]));
    let first = messages(&env, &token, body.clone()).await.json();
    assert_eq!(first["stop_reason"], "tool_use");
    let look = blocks_of_kind(&first, "tool_use")[0]["id"].clone();
    let search = blocks_of_kind(&first, "server_tool_use")[0]["id"].clone();
    let looked = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": look, "content": "seen"}]});
    let called = json!({"role": "assistant", "content": first["content"]});
    let user = json!({"role": "user", "content": "what is new"});
    let failed = json!({"type": "web_search_tool_result", "tool_use_id": search, "content": {"type": "web_search_tool_result_error", "error_code": "unavailable"}});
    for conversation in [
        json!([user, called, looked, note("answer now")]),
        json!([user, called, looked, note("answer now"), {"role": "assistant", "content": [failed, {"type": "text", "text": "so"}]}, {"role": "user", "content": "more"}]),
        json!([user, called, note("answer now"), looked]),
    ] {
        body["messages"] = conversation.clone();
        assert_eq!(refused(messages(&env, &token, body.clone()).await), (StatusCode::BAD_REQUEST, "invalid_message".to_string()), "{conversation}");
    }
    assert_eq!(model.requests().len(), 1, "the model was not called");
    body["messages"] = json!([user, called, effort_only, looked, effort_only]);
    let second = messages(&env, &token, body).await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.text());
    assert_eq!(kinds(&second.json()), ["web_search_tool_result", "text"]);
    let mut body = asking(false, json!([declared(), {"name": "look", "input_schema": {"type": "object"}}]));
    body["messages"] = json!([user, called, looked, {"role": "assistant", "content": second.json()["content"]}, {"role": "user", "content": "more"}, note("be brief")]);
    assert_eq!(messages(&env, &token, body).await.status, StatusCode::OK);
    let read = sent(&model, 3)["messages"].clone();
    assert_eq!(roles(&read), ["user", "assistant", "tool", "tool", "assistant", "user", "system"]);
    assert!(results_follow_calls(&read));
    assert_eq!((read[2]["content"].as_str(), read[6]["content"].as_str()), (Some("seen"), Some("be brief")));
}

/// An Anthropic row's signed thoughts go on through the searches under a system
/// message said before them; sent back with a system message said after them,
/// they are left out (the row has the system messages joined to its `system`,
/// which the thoughts are bound to), and the calls and results stay.
#[tokio::test]
async fn an_anthropic_rows_thoughts_and_the_system_messages() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model { signature: Some("SIG"), ..Model::scripted(vec![searches("rust"), says("Rust is new."), says("More."), says("Again.")]) };
    let env = router("anthropic", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    let note = |text: &str| json!({"role": "system", "content": text});
    let mut body = asking(false, json!([declared()]));
    body["thinking"] = json!({"type": "adaptive"});
    body["messages"] = json!([{"role": "user", "content": "what is new"}, note("cite the pages")]);
    let message = messages(&env, &token, body.clone()).await.json();
    assert_eq!(kinds(&message), ["thinking", "server_tool_use", "web_search_tool_result", "thinking", "text"], "{message}");
    let second = sent(&model, 2);
    assert_eq!(second["system"], "cite the pages");
    assert_eq!(second["messages"][1]["content"][0], json!({"type": "thinking", "thinking": "thought 1", "signature": "SIG1"}), "the thought goes on in the loop");

    body["messages"] = json!([{"role": "user", "content": "what is new"}, note("cite the pages"), {"role": "assistant", "content": message["content"]}, {"role": "user", "content": "more"}]);
    assert_eq!(messages(&env, &token, body.clone()).await.status, StatusCode::OK);
    let third = sent(&model, 3);
    assert_eq!(third["system"], second["system"]);
    assert_eq!(third["messages"][1], second["messages"][1], "said before the thoughts: they go back");

    let mut later = body["messages"].as_array().unwrap().clone();
    later.push(note("be brief"));
    body["messages"] = json!(later);
    let answer = messages(&env, &token, body).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let fourth = sent(&model, 4);
    assert_eq!(fourth["system"], "cite the pages\n\nbe brief");
    assert!(!fourth["messages"].to_string().contains("\"thinking\""), "said after the thoughts: left out: {}", fourth["messages"]);
    assert_eq!(fourth["messages"][1]["content"][0], json!({"type": "tool_use", "id": "toolu_1x0", "name": "web_search", "input": {"query": "rust"}}));
    assert_eq!(fourth["messages"][2]["content"][0]["tool_use_id"], "toolu_1x0", "the result read back under its call");
}

/// An Anthropic row that takes the system messages in their place
/// (ai-router-web-search-w8-2026-11-08.md) is sent them where they stand
/// through the searches, and its `system` stays: each step's request is the
/// start of the next, and sent back with a system message said after them,
/// the signed thoughts of the loop go on as they came.
#[tokio::test]
async fn an_anthropic_row_that_takes_system_messages_keeps_its_thoughts_through_the_searches() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model { signature: Some("SIG"), ..Model::scripted(vec![searches("rust"), says("Rust is new."), says("More.")]) };
    let url = format!("{}/v1", model.clone().start().await);
    let search = search_at(&searxng.url);
    let env = Env::configured(json!([{"service": "anthropic", "url": url, "model": "m", "id": "row", "group": "g1"}]), move |serving| {
        serving.search = search;
        serving.system_in_place = |_| true;
    });
    let token = env.token("app", SEARCHING);
    let note = |text: &str| json!({"role": "system", "content": text});
    let mut body = asking(false, json!([declared()]));
    body["thinking"] = json!({"type": "adaptive"});
    body["messages"] = json!([{"role": "user", "content": "what is new"}, note("cite the pages")]);
    let message = messages(&env, &token, body.clone()).await.json();
    assert_eq!(kinds(&message), ["thinking", "server_tool_use", "web_search_tool_result", "thinking", "text"], "{message}");
    let (first, second) = (sent(&model, 1), sent(&model, 2));
    assert_eq!(first["messages"], json!([{"role": "user", "content": [{"type": "text", "text": "what is new"}]}, note("cite the pages")]));
    assert!(first.get("system").is_none() && second.get("system").is_none(), "no system joined");
    assert_eq!(second["messages"].as_array().unwrap()[..2], first["messages"].as_array().unwrap()[..]);
    assert_eq!(second["messages"][2]["content"][0], json!({"type": "thinking", "thinking": "thought 1", "signature": "SIG1"}));

    body["messages"] = json!([{"role": "user", "content": "what is new"}, note("cite the pages"), {"role": "assistant", "content": message["content"]}, {"role": "user", "content": "more"}, note("be brief")]);
    let answer = messages(&env, &token, body).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let third = sent(&model, 3);
    assert!(third.get("system").is_none());
    let sent_now = third["messages"].as_array().unwrap();
    assert_eq!(sent_now[..4], second["messages"].as_array().unwrap()[..], "the loop's request is the start, its thought as it came");
    assert_eq!(sent_now[4]["content"][0], json!({"type": "thinking", "thinking": "thought 2", "signature": "SIG2"}), "the last step's thought goes too");
    assert_eq!((sent_now[5]["role"].as_str(), &sent_now[6]), (Some("user"), &note("be brief")));
}

/// Blocks of the server tool that do not fit are refused: a result for no
/// call, a call left without a result where no result can follow, a call with
/// no result and no declaration, another server tool.
#[tokio::test]
async fn blocks_that_do_not_fit_are_refused() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::default();
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    let call = json!({"type": "server_tool_use", "id": "srvtoolu_abc", "name": "web_search", "input": {"query": "rust"}});
    let failed = json!({"type": "web_search_tool_result", "tool_use_id": "srvtoolu_abc", "content": {"type": "web_search_tool_result_error", "error_code": "unavailable"}});
    let asked = |assistant: Value, after: Option<Value>, tools: Value| {
        let mut messages = vec![json!({"role": "user", "content": "q"}), json!({"role": "assistant", "content": assistant})];
        messages.extend(after);
        json!({"model": "row", "max_tokens": 10, "messages": messages, "tools": tools})
    };
    let cases = [
        (asked(json!([failed.clone()]), Some(json!({"role": "user", "content": "x"})), json!([declared()])), "invalid_web_search_block"),
        (asked(json!([call.clone()]), Some(json!({"role": "user", "content": "x"})), json!([declared()])), "invalid_web_search_block"),
        (asked(json!([call.clone()]), None, json!([])), "web_search_not_declared"),
        (asked(json!([{"type": "server_tool_use", "id": "x", "name": "web_search", "input": {}}]), None, json!([declared()])), "invalid_web_search_block"),
        (asked(json!([{"type": "server_tool_use", "id": "srvtoolu_abc", "name": "web_fetch", "input": {}}]), None, json!([declared()])), "unsupported_content"),
        (asked(json!([call.clone(), {"type": "web_search_tool_result", "tool_use_id": "srvtoolu_abc", "content": {"type": "web_search_tool_result_error", "error_code": "nope"}}]), None, json!([declared()])), "invalid_web_search_block"),
    ];
    for (body, code) in cases {
        let answer = messages(&env, &token, body.clone()).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, code), "{body}");
    }
    assert!(model.requests().is_empty());
    // A failed search sent back needs no declaration and nothing sealed: the model is told it failed.
    let answer = messages(&env, &token, asked(json!([call, failed]), Some(json!({"role": "user", "content": "x"})), json!([]))).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert!(sent(&model, 1)["messages"][2]["content"].as_str().unwrap().contains("unavailable"));
}

/// What `/v1/models` says of the server tool for the first model, and `capabilities` for the first row.
async fn said_of(env: &Env, token: &str) -> (Value, Value) {
    let listed = env.get(token, "/v1/models").await.json();
    let capabilities = env.get(token, "/v1/capabilities").await.json();
    (listed["data"][0]["capabilities"].clone(), capabilities["rows"][0]["web_search"].clone())
}

/// `/v1/models` and `capabilities` say whether the server tool runs for a
/// row and a bundle: the token may search, the machine has a SearXNG, and the
/// model calls tools or is not known not to.
#[tokio::test]
async fn the_models_say_whether_the_server_tool_runs() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::default();
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let searching = env.token("app", SEARCHING);
    let (listed, row) = said_of(&env, &searching).await;
    assert_eq!(listed, json!({"server_tools": {"supported": true, "web_search": {"supported": true}, "code_execution": {"supported": false}}}));
    assert_eq!(row, true);
    let chat_only = env.token("chat", r#"{"models": ["*"], "services": ["llm"]}"#);
    let (listed, row) = said_of(&env, &chat_only).await;
    assert_eq!(listed["server_tools"]["web_search"]["supported"], false);
    assert_eq!(row, false);
    let unconfigured = router("openai", &model.clone().start().await, None);
    let token = unconfigured.token("app", SEARCHING);
    let (listed, row) = said_of(&unconfigured, &token).await;
    assert_eq!((listed["server_tools"]["supported"].as_bool(), row.as_bool()), (Some(false), Some(false)), "no SearXNG on the machine");
}

/// A request under a window (`batch` work) searches as the chat it is: the
/// search is no call of its own under the window (`POST /v1/search` refuses
/// one, `window_not_supported`), and takes no second place among the
/// token's running calls.
#[tokio::test]
async fn a_request_under_a_window_searches() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::scripted(vec![searches("rust"), says("ok")]);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", r#"{"models": ["*"], "services": ["llm", "search"], "max_class": "interactive", "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}, "rate_per_minute": 1000}"#);
    let window = env.post_json(&token, "/v1/windows", &[], json!({"work": {"model": "row"}, "pending": 2, "wait_seconds": 1})).await;
    assert_eq!(window.status, StatusCode::OK, "{}", window.text());
    let id = window.json()["window_id"].as_str().unwrap().to_string();
    let answer = env.post_json(&token, "/v1/messages", &[("x-ai-window", id.as_str())], asking(false, json!([declared()]))).await;
    assert_eq!(answer.header("x-ai-class").as_deref(), Some("batch"));
    let message = message_of(&answer, false);
    assert!(message["content"][1]["content"].is_array(), "searched, with one batch call allowed: {message}");
}

/// A request that forces the tool (`tool_choice`) has it forced once: the
/// steps after a search are free to answer.
#[tokio::test]
async fn a_forced_search_is_forced_once() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::scripted(vec![searches("rust"), says("ok")]);
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    for choice in [json!({"type": "tool", "name": "web_search"}), json!({"type": "any"})] {
        model.script.lock().extend([searches("rust"), says("ok")]);
        let before = model.requests().len();
        let mut body = asking(false, json!([declared()]));
        body["tool_choice"] = choice.clone();
        assert_eq!(kinds(&messages(&env, &token, body).await.json()), ["server_tool_use", "web_search_tool_result", "text"]);
        assert!(sent(&model, before + 1).get("tool_choice").is_some(), "{choice}: the first step is made to call");
        assert!(sent(&model, before + 2).get("tool_choice").is_none(), "{choice}: the next is free");
    }
}

/// Blocks sent back out of the order Anthropic's API keeps are refused, before
/// the model is called: a turn of the caller's while a call has no result (P1),
/// a request that ends with a call beside a tool of the caller's that nothing
/// answers (P9), one id for two calls (P2), a result that is not the first thing
/// of the next message, the caller's results with more after them, a call left
/// without a result that is not among its message's last calls, the caller's
/// results twice. A call made from code execution is content the router does
/// not take.
#[tokio::test]
async fn blocks_out_of_order_are_refused() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::default();
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", SEARCHING);
    let call = |id: &str| json!({"type": "server_tool_use", "id": format!("srvtoolu_{id}"), "name": "web_search", "input": {"query": "rust"}});
    let failed = |id: &str| json!({"type": "web_search_tool_result", "tool_use_id": format!("srvtoolu_{id}"), "content": {"type": "web_search_tool_result_error", "error_code": "unavailable"}});
    let look = json!({"type": "tool_use", "id": "toolu_look", "name": "look", "input": {}});
    let looked = json!({"type": "tool_result", "tool_use_id": "toolu_look", "content": "seen"});
    let text = |said: &str| json!({"type": "text", "text": said});
    let conversation = |after: Vec<Value>| {
        let mut messages = vec![json!({"role": "user", "content": "q"})];
        messages.extend(after);
        json!({"model": "row", "max_tokens": 10, "messages": messages, "tools": [declared(), {"name": "look", "input_schema": {"type": "object"}}]})
    };
    let assistant = |content: Vec<Value>| json!({"role": "assistant", "content": content});
    let user = |content: Value| json!({"role": "user", "content": content});
    let cases = [
        ("P1", vec![assistant(vec![call("a"), look.clone()]), user(json!("plain")), assistant(vec![failed("a")]), user(json!("more"))], "invalid_web_search_block"),
        ("P9", vec![assistant(vec![call("a"), look.clone()])], "invalid_web_search_block"),
        ("P2", vec![assistant(vec![call("a"), failed("a"), call("a"), failed("a")]), user(json!("more"))], "invalid_web_search_block"),
        ("a result after the next message's text", vec![assistant(vec![call("a"), look.clone()]), user(json!([looked.clone()])), assistant(vec![text("so"), failed("a")]), user(json!("more"))], "invalid_web_search_block"),
        ("the caller's results and more", vec![assistant(vec![call("a"), look.clone()]), user(json!([looked.clone(), text("and")]))], "invalid_web_search_block"),
        ("left among the message, not after it", vec![assistant(vec![call("a"), call("b"), failed("a")])], "invalid_web_search_block"),
        ("the caller's results twice", vec![assistant(vec![call("a"), look.clone()]), user(json!([looked.clone()])), user(json!([looked.clone()]))], "invalid_web_search_block"),
        (
            "from code execution",
            vec![assistant(vec![json!({"type": "server_tool_use", "id": "srvtoolu_a", "name": "web_search", "input": {"query": "rust"}, "caller": {"type": "code_execution_20260120", "tool_id": "srvtoolu_code"}})])],
            "unsupported_content",
        ),
    ];
    for (said, after, code) in cases {
        let answer = messages(&env, &token, conversation(after)).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, code), "{said}: {}", answer.text());
    }
    assert!(model.requests().is_empty(), "the model was not called");

    // The orders the router gives are taken: two calls of one step and their
    // results; a call left beside a tool of the caller's, answered first in the
    // next message; a call made directly (`caller: direct`).
    let direct = json!({"type": "server_tool_use", "id": "srvtoolu_c", "name": "web_search", "input": {"query": "rust"}, "caller": {"type": "direct"}});
    for after in [
        vec![assistant(vec![call("a"), call("b"), failed("a"), failed("b"), text("so")]), user(json!("more"))],
        vec![assistant(vec![text("both"), call("a"), look.clone()]), user(json!([looked.clone()])), assistant(vec![failed("a"), text("so")]), user(json!("more"))],
        vec![assistant(vec![direct, failed("c")]), user(json!("more"))],
    ] {
        let answer = messages(&env, &token, conversation(after.clone())).await;
        assert_eq!(answer.status, StatusCode::OK, "{}: {}", json!(after), answer.text());
    }
}

/// A search refused for the token's minute makes the next step the last: the
/// model is told, and a call it makes then is not run (`pause_turn`); the
/// request that goes on is held by the minute before any model is called.
#[tokio::test]
async fn a_minute_used_up_ends_the_request_at_the_next_step() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::scripted((0..STEPS_PER_REQUEST).map(|_| searches("again")).collect());
    let env = router("openai", &model.clone().start().await, Some(&searxng.url));
    let token = env.token("app", r#"{"models": ["*"], "services": ["llm", "search"], "max_class": "interactive", "concurrency": {"interactive": 50}, "rate_per_minute": 3}"#);
    let tool = json!({"type": "web_search_20250305", "name": "web_search", "max_uses": 50});
    let message = messages(&env, &token, asking(false, json!([tool.clone()]))).await.json();
    // The chat, two searches: the minute's three. The third search is refused, and its step is the last but one.
    assert_eq!(model.requests().len(), 4, "{message}");
    assert_eq!(searched(&searxng), 2);
    let results: Vec<Value> = blocks_of_kind(&message, "web_search_tool_result").iter().map(|block| block["content"]["error_code"].clone()).collect();
    assert_eq!(results, [Value::Null, Value::Null, json!("too_many_requests")]);
    assert_eq!(message["stop_reason"], "pause_turn");
    assert_eq!(kinds(&message).last().map(String::as_str), Some("server_tool_use"), "the last step's call is not run");
    assert!(sent(&model, 4)["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().contains("too_many_requests"), "the model is told");
    let mut body = asking(false, json!([tool]));
    body["messages"] = json!([{"role": "user", "content": "what is new"}, {"role": "assistant", "content": message["content"]}]);
    let answer = messages(&env, &token, body).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "rate_limited"));
    assert_eq!(model.requests().len(), 4);
}

/// A step cut at its length (or refused) has calls that may be cut too: they
/// are not run and not shown, so the conversation sent back has no call
/// without a result.
#[tokio::test]
async fn the_calls_of_a_step_cut_short_are_left_out() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    for stream in [false, true] {
        let model = Model::scripted(vec![Said { text: "Let me", cut: true, ..searches("rust") }]);
        let env = router("openai", &model.clone().start().await, Some(&searxng.url));
        let token = env.token("app", SEARCHING);
        let message = message_of(&messages(&env, &token, asking(stream, json!([declared()]))).await, stream);
        assert_eq!(kinds(&message), ["text"], "{message}");
        assert_eq!(message["stop_reason"], "max_tokens");
        assert_eq!(model.requests().len(), 1);
    }
    assert_eq!(searched(&searxng), 0);
}

/// A request that goes on from a call left without a result runs it first,
/// holding no slot of the row: a caller that asked to hear of the wait for the
/// slot is told of it before anything else, then gets the call's result, then
/// the model's words.
/// A step after a search waits for the row's slot like the first, and the caller that asked is told of it
/// (router-holds-no-files-2026-11-20.md W1): the notice comes after the search's result, before the words.
#[tokio::test]
async fn the_wait_of_a_later_step_is_told_too() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let gate = searxng.gate();
    let model = Model::scripted(vec![searches("rust"), says("Here.")]);
    let url = model.clone().start().await;
    let search = search_at(&searxng.url);
    let env = Env::configured(json!([{"service": "openai", "url": format!("{url}/v1"), "model": "m", "id": "row", "group": "g1"}]), move |serving| {
        serving.search = search;
        serving.slot_notice = Duration::from_millis(50);
    });
    let token = env.token("app", SEARCHING);
    let table = crate::endpoints::load(&env.db).unwrap();
    let row = ai_router_core::config::llm_models(&table).remove(0);
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("x-ai-wait-events", "1")
        .body(Body::from(asking(true, json!([declared()])).to_string()))
        .unwrap();
    let app = env.app.clone();
    let running = tokio::spawn(async move {
        let response = app.oneshot(request).await.unwrap();
        String::from_utf8(axum::body::to_bytes(response.into_body(), 1 << 24).await.unwrap().to_vec()).unwrap()
    });
    // The first step has answered and its search is held: the slot is free, and another caller takes it.
    let started = std::time::Instant::now();
    while searched(&searxng) == 0 {
        assert!(started.elapsed() < Duration::from_secs(10), "the request did not search");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let held = env.state.serving.slots.acquire(&row, "someone", Duration::from_secs(5)).await.unwrap();
    gate.add_permits(10);
    let started = std::time::Instant::now();
    while env.state.serving.slots.waiting(&row) == 0 {
        assert!(started.elapsed() < Duration::from_secs(10), "the second step did not wait");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(held);
    let text = running.await.unwrap();
    let names: Vec<String> = events_of(&text).into_iter().map(|(name, data)| if name == "content_block_start" { data["content_block"]["type"].as_str().unwrap().to_string() } else { name }).collect();
    let result = names.iter().position(|name| name == "web_search_tool_result").expect("the result");
    let waits: Vec<usize> = names.iter().enumerate().filter(|(_, name)| *name == "ai_router_wait").map(|(index, _)| index).collect();
    let words = names.iter().position(|name| name == "text").expect("the words");
    // (The first step's cold model was told as `loading`, before the result.)
    let later: Vec<&usize> = waits.iter().filter(|wait| **wait > result).collect();
    assert!(later.len() >= 2 && later.iter().all(|wait| **wait < words), "told of the second step's wait, after the result and before the words: {names:?}");
}

#[tokio::test]
async fn a_wait_is_told_before_the_result_of_a_call_left_over() {
    let searxng = searxng_finding("docs.example.org", &["a"]).await;
    let model = Model::scripted(vec![Said { text: "Both.", ..calls(vec![(NAME, json!({"query": "rust"})), ("look", json!({}))]) }, says("Here.")]);
    let url = model.clone().start().await;
    let search = search_at(&searxng.url);
    let env = Env::configured(json!([{"service": "openai", "url": format!("{url}/v1"), "model": "m", "id": "row", "group": "g1"}]), move |serving| {
        serving.search = search;
        serving.slot_notice = Duration::from_millis(50);
    });
    let token = env.token("app", SEARCHING);
    let mut body = asking(false, json!([declared(), {"name": "look", "input_schema": {"type": "object"}}]));
    let first = messages(&env, &token, body.clone()).await.json();
    body["stream"] = json!(true);
    body["messages"] = json!([
        {"role": "user", "content": "what is new"},
        {"role": "assistant", "content": first["content"]},
        {"role": "user", "content": [{"type": "tool_result", "tool_use_id": first["content"][2]["id"], "content": "seen"}]}
    ]);
    let table = crate::endpoints::load(&env.db).unwrap();
    let row = ai_router_core::config::llm_models(&table).remove(0);
    let held = env.state.serving.slots.acquire(&row, "someone", Duration::from_secs(5)).await.unwrap();
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("x-ai-wait-events", "1")
        .body(Body::from(body.to_string()))
        .unwrap();
    let app = env.app.clone();
    let running = tokio::spawn(async move {
        let response = app.oneshot(request).await.unwrap();
        String::from_utf8(axum::body::to_bytes(response.into_body(), 1 << 24).await.unwrap().to_vec()).unwrap()
    });
    let started = std::time::Instant::now();
    while env.state.serving.slots.waiting(&row) == 0 || searched(&searxng) == 0 {
        assert!(started.elapsed() < Duration::from_secs(10), "the request did not search and wait");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(held);
    let text = running.await.unwrap();
    let names: Vec<String> = events_of(&text).into_iter().map(|(name, data)| if name == "content_block_start" { data["content_block"]["type"].as_str().unwrap().to_string() } else { name }).collect();
    let first_wait = names.iter().position(|name| name == "ai_router_wait").expect("told of the wait");
    let result = names.iter().position(|name| name == "web_search_tool_result").expect("the result");
    let words = names.iter().position(|name| name == "text").expect("the words");
    let last_wait = names.iter().rposition(|name| name == "ai_router_wait").unwrap();
    assert!(first_wait < result && last_wait < result && result < words, "{names:?}");
    assert_eq!(message_of_stream(&text)["content"][0]["type"], "web_search_tool_result");
}
