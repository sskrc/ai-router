//! The headers that extend the compatible API
//! (chat-product-split-2026-11-07.md R1 to R3): the end user's turn within the
//! token's and the wait told in the stream; and what a bundle keeps from the
//! caller (bundle-is-one-model-2026-11-16.md): the row of a turn is neither told
//! nor asked for. A request without them is served as before, and what they add
//! to a stream is passed over by the families' own SDKs.

use super::*;
use crate::tokens::MAX_END_USER_CHARS;
use tokio::task::JoinHandle;

/// The row `id` of the table, as the slots know it.
fn model_of(env: &Env, id: &str) -> LlmModel {
    let table = crate::endpoints::load(&env.state.db).unwrap();
    ai_router_core::config::llm_models(&table).into_iter().find(|row| row.id == id).unwrap()
}

/// A request sent in a task of its own.
struct Ask {
    token: String,
    path: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Value,
}

impl Ask {
    fn new(token: &str, path: &'static str, headers: &[(&'static str, &str)], body: Value) -> Self {
        Self { token: token.to_string(), path, headers: headers.iter().map(|(name, value)| (*name, value.to_string())).collect(), body }
    }

    fn spawn(self, app: &Router) -> JoinHandle<(StatusCode, HeaderMap, String)> {
        let app = app.clone();
        tokio::spawn(async move {
            let headers: Vec<(&str, &str)> = self.headers.iter().map(|(name, value)| (*name, value.as_str())).collect();
            call(&app, &self.token, self.path, &headers, self.body).await
        })
    }
}

async fn until(mut done: impl FnMut() -> bool) {
    let started = std::time::Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(10), "waited too long");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// `first` takes the row's only slot; `queued` are sent one after another,
/// each once the one before it waits. What the row's server was sent, in the
/// order it was sent: the text of each request's message.
async fn served_in_order(env: &Env, fake: &Fake, model: &LlmModel, first: Ask, queued: Vec<Ask>) -> Vec<String> {
    let mut running = vec![first.spawn(&env.app)];
    until(|| !fake.requests().is_empty()).await;
    for (waiting, ask) in queued.into_iter().enumerate() {
        running.push(ask.spawn(&env.app));
        until(|| env.state.serving.slots.waiting(model) > waiting).await;
    }
    for call in running {
        let (status, _, body) = call.await.unwrap();
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    fake.requests().iter().map(|body| body["messages"][0]["content"].as_str().unwrap().to_string()).collect()
}

fn say(text: &str) -> Value {
    json!({"model": "oa", "messages": [{"role": "user", "content": text}]})
}

// ------------------------------------------------------------- R1: end users

/// Two users of one token on a row of one slot take turns, whichever of the
/// three ways names them (`X-AI-End-User`, OpenAI's `user`, Anthropic's
/// `metadata.user_id`).
#[tokio::test]
async fn the_end_users_of_a_token_take_turns() {
    let fake = Fake::slow(300);
    let env = env(json!([row("openai", &openai_upstream(fake.clone()).await, "oa", "g1", json!({}))]), json!([]), WIDE);
    let model = model_of(&env, "oa");
    let token = env.token.clone();
    let alice = |text: &str| Ask::new(&token, "/v1/chat/completions", &[("x-ai-end-user", "alice")], say(text));
    let mut by_user = say("b1");
    by_user["user"] = json!("bob");
    let by_metadata = json!({"model": "oa", "max_tokens": 10, "metadata": {"user_id": "bob"}, "messages": [{"role": "user", "content": "b2"}]});
    let order = served_in_order(
        &env,
        &fake,
        &model,
        alice("a1"),
        vec![alice("a2"), alice("a3"), Ask::new(&token, "/v1/chat/completions", &[], by_user), Ask::new(&token, "/v1/messages", &[], by_metadata)],
    )
    .await;
    assert_eq!(order, ["a1", "b1", "a2", "b2", "a3"], "bob's first goes before alice's second though it came after");
}

/// A token that names three users takes no more of the row than one that
/// names none: the tokens take turns, and the users only divide a token's own.
#[tokio::test]
async fn naming_users_divides_a_tokens_share_and_takes_nothing_from_another() {
    let fake = Fake::slow(300);
    let env = env(json!([row("openai", &openai_upstream(fake.clone()).await, "oa", "g1", json!({}))]), json!([]), WIDE);
    let other = tokens::create(&env.state.db, "other", Policy::parse(WIDE).unwrap()).unwrap().1.expose().to_string();
    let model = model_of(&env, "oa");
    let many = |user: &str, text: &str| Ask::new(&env.token, "/v1/chat/completions", &[("x-ai-end-user", user)], say(text));
    let plain = |text: &str| Ask::new(&other, "/v1/chat/completions", &[], say(text));
    let order = served_in_order(&env, &fake, &model, plain("h"), vec![many("u1", "x1"), many("u2", "x2"), many("u3", "x3"), plain("y1"), plain("y2")]).await;
    assert_eq!(order, ["h", "x1", "y1", "x2", "y2", "x3"]);
}

/// A request: its path, its headers, its body.
type Case<'a> = (&'a str, Vec<(&'a str, &'a str)>, Value);

/// The header's name is 1 to 256 characters with no control character, else
/// it is refused by code and never said back. The body's fields, which
/// clients fill their own way, are passed over when they hold no such name:
/// the request is served as it always was.
#[tokio::test]
async fn an_end_user_is_named_within_limits() {
    let env = env(json!([row("openai", &openai_upstream(Fake::new()).await, "oa", "g1", json!({}))]), json!([]), WIDE);
    let longest = "x".repeat(MAX_END_USER_CHARS);
    let too_long = "y".repeat(MAX_END_USER_CHARS + 1);
    let with = |field: &str, value: Value| {
        let mut body = say("hi");
        body[field] = value;
        body
    };
    let anthropic = |user_id: Value| json!({"model": "oa", "max_tokens": 10, "metadata": {"user_id": user_id}, "messages": [{"role": "user", "content": "hi"}]});
    let refused: Vec<Case> = vec![
        ("/v1/chat/completions", vec![("x-ai-end-user", too_long.as_str())], say("hi")),
        ("/v1/chat/completions", vec![("x-ai-end-user", "a\tb")], say("hi")),
        ("/v1/messages", vec![("x-ai-end-user", " ")], anthropic(Value::Null)),
    ];
    for (path, headers, body) in refused {
        let (status, _, answer) = call(&env.app, &env.token, path, &headers, body.clone()).await;
        assert_eq!((status, json_of(&answer)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_end_user")), "{path} {headers:?} {body}");
        assert!(!answer.contains(&too_long), "the name is not said back");
    }
    let taken: Vec<Case> = vec![
        ("/v1/chat/completions", vec![("x-ai-end-user", longest.as_str())], say("hi")),
        ("/v1/chat/completions", vec![("x-ai-end-user", "team/alice")], say("hi")),
        ("/v1/chat/completions", vec![], with("user", json!("利用者 1"))),
        ("/v1/chat/completions", vec![], with("user", Value::Null)),
        ("/v1/chat/completions", vec![], with("user", json!(too_long))),
        ("/v1/chat/completions", vec![], with("user", json!(5))),
        ("/v1/messages", vec![], anthropic(json!(""))),
        ("/v1/messages", vec![], anthropic(json!("a\u{0}b"))),
        ("/v1/messages", vec![], anthropic(Value::Null)),
        ("/v1/messages", vec![], json!({"model": "oa", "max_tokens": 10, "metadata": {}, "messages": [{"role": "user", "content": "hi"}]})),
    ];
    for (path, headers, body) in taken {
        let (status, _, answer) = call(&env.app, &env.token, path, &headers, body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{path} {body}: {answer}");
    }
}

/// What the body's fields name, in the one form every place keeps a name in;
/// what is no name is none.
#[test]
fn the_bodys_fields_name_an_end_user_or_none() {
    let openai = |user: Value| crate::openai_wire::parse(&json!({"model": "m", "messages": [{"role": "user", "content": "x"}], "user": user})).ok().expect("read").end_user;
    let anthropic = |user_id: Value| crate::anthropic_wire::parse(&json!({"model": "m", "messages": [{"role": "user", "content": "x"}], "metadata": {"user_id": user_id}})).ok().expect("read").end_user;
    assert_eq!(openai(json!(" bob ")).as_deref(), Some("bob"));
    assert_eq!(anthropic(json!("team/carol")).as_deref(), Some("team/carol"));
    for nothing in [json!(""), json!(" "), json!(5), json!({"id": 1}), json!("y".repeat(MAX_END_USER_CHARS + 1)), json!("a\u{7}b")] {
        assert_eq!(openai(nothing.clone()), None, "{nothing}");
        assert_eq!(anthropic(nothing.clone()), None, "{nothing}");
    }
}

/// The header goes before the body.
#[test]
fn the_end_user_is_the_headers_or_the_bodys() {
    let mut headers = HeaderMap::new();
    headers.insert("x-ai-end-user", HeaderValue::from_static(" bob "));
    let mut request = ChatRequest::new("m".into());
    request.end_user = Some("carol".into());
    let named = |headers: &HeaderMap, request: &ChatRequest| end_user_of(headers, request).ok().expect("a name it takes");
    assert_eq!(named(&headers, &request).as_deref(), Some("bob"), "the header, trimmed");
    assert_eq!(named(&HeaderMap::new(), &request).as_deref(), Some("carol"));
    assert_eq!(named(&HeaderMap::new(), &ChatRequest::new("m".into())), None);
}

// --------------------------------------------------------- R2: the row named

/// Rows of a bundle that sign their thoughts, and a hosted row in it the
/// token may not use (it has no `external_providers`).
async fn claude_bundle() -> (Env, Fake, Fake, String) {
    let (first, second) = (Fake::signing("SIG-1"), Fake::signing("SIG-2"));
    let second_url = anthropic_upstream(second.clone()).await;
    let rows = json!([
        row("anthropic", &anthropic_upstream(first.clone()).await, "an1", "g1", json!({})),
        row("anthropic", &second_url, "an2", "g2", json!({})),
        row("anthropic", "https://api.anthropic.example.com", "hosted", "cloud", json!({})),
    ]);
    let env = env(rows, json!([{"id": "claude", "members": ["an1", "an2", "hosted"]}]), WIDE);
    (env, first, second, second_url)
}

fn thinking_request(model: &str, signature: &str) -> Value {
    let mut body = request_in(Dialect::Anthropic, model, false);
    body["thinking"] = json!({"type": "adaptive"});
    body["messages"] = json!([
        {"role": "user", "content": "hi"},
        {"role": "assistant", "content": [{"type": "thinking", "thinking": "hm", "signature": signature}, {"type": "text", "text": "hello"}]},
        {"role": "user", "content": "go on"}
    ]);
    body
}

/// Whether the last request the row's server had carried a thought back.
fn got_a_thought(fake: &Fake) -> bool {
    fake.requests().last().unwrap()["messages"][1]["content"].as_array().unwrap().iter().any(|block| block["type"] == "thinking")
}

/// Which of the two servers took what was sent since `before` (their counts of
/// requests then). The caller is not told; the servers are.
fn took(first: &Fake, second: &Fake, before: (usize, usize)) -> &'static str {
    match (first.requests().len() - before.0, second.requests().len() - before.1) {
        (1, 0) => "an1",
        (0, 1) => "an2",
        other => panic!("not one request to one row: {other:?}"),
    }
}

fn counts(first: &Fake, second: &Fake) -> (usize, usize) {
    (first.requests().len(), second.requests().len())
}

/// A bundle is one model to its caller: a reply says nothing of the row that
/// made it, and the row cannot be asked for (the header is no extension: it is
/// passed over). The bundle keeps its conversation on its own, and a thought
/// goes back only to the row that made it.
#[tokio::test]
async fn a_bundle_does_not_tell_its_row_nor_take_one_asked_for() {
    let (env, first, second, second_url) = claude_bundle().await;
    let before = counts(&first, &second);
    let (status, headers, body) = call(&env.app, &env.token, "/v1/messages", &[("x-ai-prefer-row", "an2")], thinking_request("claude", "SIG-2")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(took(&first, &second, before), "an1", "the bundle chooses; a name asked for is not one it knows");
    assert!(headers.get("x-ai-row").is_none() && headers.get("x-ai-prefer-row").is_none(), "{headers:?}");
    for hidden in ["an1", "an2", "hosted"] {
        assert!(!format!("{headers:?} {body}").contains(hidden), "{hidden} is said: {headers:?} {body}");
    }
    assert!(second.requests().is_empty());

    // The row of the bundle that made a thought answers it: the conversation stays on its row.
    let held = env.state.serving.slots.acquire(&model_of(&env, "an1"), "someone", Duration::from_secs(1)).await.unwrap();
    let before = counts(&first, &second);
    let (_, _, body) = call(&env.app, &env.token, "/v1/messages", &[], thinking_request("claude", "SIG-2")).await;
    assert_eq!(took(&first, &second, before), "an2", "its slot is held: {body}");
    assert!(!got_a_thought(&second), "the row that answered before was an1: the thought is left out");
    drop(held);
    let before = counts(&first, &second);
    let (_, _, _) = call(&env.app, &env.token, "/v1/messages", &[], thinking_request("claude", "SIG-2")).await;
    assert_eq!(took(&first, &second, before), "an2", "the row that answered last, while it is free");
    assert!(got_a_thought(&second), "the row that made the thought gets it back");

    env.state.liveness.found("anthropic", &second_url, Reach::Down);
    let before = counts(&first, &second);
    let (_, _, _) = call(&env.app, &env.token, "/v1/messages", &[], thinking_request("claude", "SIG-2")).await;
    assert_eq!(took(&first, &second, before), "an1", "it is down");
    assert!(!got_a_thought(&first));
}

/// A row a bundle holds is the bundle's: asked for by name it is as no row at
/// all, so nothing says the bundle has more than one.
#[tokio::test]
async fn a_row_a_bundle_holds_is_not_a_name() {
    let (env, first, second, _) = claude_bundle().await;
    for named in ["an1", "an2", "hosted", "nobody"] {
        let (status, _, body) = call(&env.app, &env.token, "/v1/messages", &[], request_in(Dialect::Anthropic, named, false)).await;
        assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("model_not_found")), "{named}: {body}");
    }
    assert!(first.requests().is_empty() && second.requests().is_empty());
}

/// Each end user's conversation keeps to its own row.
#[tokio::test]
async fn each_end_users_row_is_remembered_apart() {
    let (env, first, second, _) = claude_bundle().await;
    let ask = |user: &'static str| {
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { call(&app, &token, "/v1/messages", &[("x-ai-end-user", user)], request_in(Dialect::Anthropic, "claude", false)).await }
    };
    let served = |before: (usize, usize)| took(&first, &second, before);
    // Alice's first turn lands on an2 because an1 is busy; the bundle keeps her there.
    let held = env.state.serving.slots.acquire(&model_of(&env, "an1"), "someone", Duration::from_secs(1)).await.unwrap();
    let before = counts(&first, &second);
    ask("alice").await;
    assert_eq!(served(before), "an2");
    drop(held);
    let before = counts(&first, &second);
    ask("bob").await;
    assert_eq!(served(before), "an1", "the bundle's first");
    let before = counts(&first, &second);
    ask("alice").await;
    assert_eq!(served(before), "an2", "alice's row, not the last the token used");
    let before = counts(&first, &second);
    ask("bob").await;
    assert_eq!(served(before), "an1");
}

/// The row is remembered once it has answered: a request refused before the
/// call (here a field the row's family cannot take) leaves the memory as it
/// was.
#[tokio::test]
async fn a_request_refused_before_the_call_is_not_remembered() {
    let (env, first, second, _) = claude_bundle().await;
    let ask = |body: Value, path: &'static str| {
        let (app, token) = (env.app.clone(), env.token.clone());
        async move { call(&app, &token, path, &[("x-ai-end-user", "alice")], body).await }
    };
    let held = env.state.serving.slots.acquire(&model_of(&env, "an1"), "someone", Duration::from_secs(1)).await.unwrap();
    let before = counts(&first, &second);
    let (status, ..) = ask(request_in(Dialect::Anthropic, "claude", false), "/v1/messages").await;
    assert_eq!((status, took(&first, &second, before)), (StatusCode::OK, "an2"));
    drop(held);

    // an2 is busy, so the request is given to an1 and refused there.
    let busy = env.state.serving.slots.acquire(&model_of(&env, "an2"), "someone", Duration::from_secs(1)).await.unwrap();
    let mut cannot = request_in(Dialect::OpenAi, "claude", false);
    cannot["response_format"] = json!({"type": "json_object"});
    let (status, _, body) = ask(cannot, "/v1/chat/completions").await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("response_format_not_supported")));
    drop(busy);
    let before = counts(&first, &second);
    ask(request_in(Dialect::Anthropic, "claude", false), "/v1/messages").await;
    assert_eq!(took(&first, &second, before), "an2", "the refused request to an1 was not remembered");
}

/// What one token names for its end users fills its own memory of rows, never
/// another token's; within a token, the conversation used longest ago is
/// forgotten first.
#[tokio::test]
async fn a_tokens_memory_of_rows_is_its_own_and_forgets_the_oldest() {
    let env = env(json!([row("openai", "http://127.0.0.1:1/v1", "oa", "g1", json!({}))]), json!([]), WIDE);
    let serving = &env.state.serving;
    let has = |token: &str, user: &str| serving.previous_row(token, Some(user), "claude");
    serving.remember("A", Some("alice"), "claude", "an2");
    for n in 0..5 * REMEMBERED_PER_TOKEN {
        serving.remember("B", Some(&format!("user {n}")), "claude", "an1");
    }
    assert_eq!(has("A", "alice").as_deref(), Some("an2"), "B's names do not reach A");
    assert_eq!(has("B", "user 0"), None, "B forgot its own oldest");
    assert_eq!(has("B", &format!("user {}", 5 * REMEMBERED_PER_TOKEN - 1)).as_deref(), Some("an1"));

    serving.remember("A", Some("bob"), "claude", "an1");
    for n in 0..REMEMBERED_PER_TOKEN - 2 {
        serving.remember("A", Some(&format!("u{n}")), "claude", "an1");
    }
    assert!(has("A", "alice").is_some(), "full, and alice is read: used now");
    serving.remember("A", Some("one more"), "claude", "an1");
    assert_eq!(has("A", "bob"), None, "bob was used longest ago");
    assert!(has("A", "alice").is_some() && has("A", "one more").is_some() && has("A", "u0").is_some());
}

// -------------------------------------------------- R3: the wait in the stream

/// The events of an event stream as a reader that follows the standard gives
/// them: `(event name, data)` for each block that has data. A comment line
/// (`:`) is passed over.
fn sse_read(text: &str) -> Vec<(Option<String>, String)> {
    let mut out = Vec::new();
    let (mut name, mut data): (Option<String>, Vec<String>) = (None, Vec::new());
    for line in text.split('\n') {
        if line.is_empty() {
            if !data.is_empty() {
                out.push((name.take(), data.join("\n")));
            }
            name = None;
            data.clear();
            continue;
        }
        if line.starts_with(':') {
            continue;
        }
        let (field, value) = line.split_once(':').map_or((line, ""), |(field, value)| (field, value.strip_prefix(' ').unwrap_or(value)));
        match field {
            "event" => name = Some(value.to_string()),
            "data" => data.push(value.to_string()),
            _ => {}
        }
    }
    out
}

/// What OpenAI's SDKs hand their caller of a chat stream, up to `[DONE]`. They
/// take every event as a chunk: one with a name, or a `data:` of another shape,
/// would reach the caller as a broken chunk, so neither may be there.
fn as_openai_sdks_read(text: &str) -> Vec<Value> {
    let mut chunks = Vec::new();
    for (name, data) in sse_read(text) {
        if data.starts_with("[DONE]") {
            break;
        }
        assert!(name.is_none(), "a named event: {name:?} in {text}");
        let chunk = json_of(&data);
        assert!(chunk["object"] == "chat.completion.chunk" || chunk.get("error").is_some(), "not a chunk: {data}");
        chunks.push(chunk);
    }
    chunks
}

/// What Anthropic's SDKs hand their caller: the events whose names they know
/// (the API may add others, and they pass those over).
fn as_anthropic_sdks_read(text: &str) -> Vec<(String, Value)> {
    const KNOWN: [&str; 7] = ["message_start", "message_delta", "message_stop", "content_block_start", "content_block_delta", "content_block_stop", "error"];
    sse_read(text).into_iter().filter_map(|(name, data)| name.filter(|name| KNOWN.contains(&name.as_str())).map(|name| (name, json_of(&data)))).collect()
}

/// What a family's SDK makes of a stream, without what differs from one reply
/// to the next (ids, times).
fn as_the_sdks_read(dialect: Dialect, text: &str) -> Vec<Value> {
    match dialect {
        Dialect::OpenAi => as_openai_sdks_read(text).into_iter().map(|chunk| json!([chunk["choices"], chunk["usage"], chunk["error"]])).collect(),
        Dialect::Anthropic => as_anthropic_sdks_read(text)
            .into_iter()
            .map(|(name, mut data)| {
                if let Some(message) = data.get_mut("message").and_then(Value::as_object_mut) {
                    message.remove("id");
                }
                json!([name, data])
            })
            .collect(),
    }
}

/// The notices of the wait, as a caller that asked for them reads them:
/// OpenAI's in comment lines, Anthropic's as events.
fn wait_notices(dialect: Dialect, text: &str) -> Vec<Value> {
    match dialect {
        Dialect::OpenAi => text.lines().filter_map(|line| line.strip_prefix(": ai_router_wait ")).map(json_of).collect(),
        Dialect::Anthropic => sse_read(text).into_iter().filter(|(name, _)| name.as_deref() == Some("ai_router_wait")).map(|(_, data)| json_of(&data)).collect(),
    }
}

/// Where in a stream the reply begins.
fn reply_starts_at(dialect: Dialect, text: &str) -> usize {
    match dialect {
        Dialect::OpenAi => text.find("chat.completion.chunk"),
        Dialect::Anthropic => text.find("event: message_start"),
    }
    .unwrap_or_else(|| panic!("no reply: {text}"))
}

/// A router whose request is told of its wait after 50 ms.
async fn waiting_env(slot_wait: Duration) -> (Env, LlmModel) {
    let rows = json!([row("openai", &openai_upstream(Fake::new()).await, "oa", "g1", json!({}))]);
    let env = env_with(rows, json!([]), WIDE, |serving| {
        serving.slot_notice = Duration::from_millis(50);
        serving.slot_wait = slot_wait;
    });
    let model = model_of(&env, "oa");
    (env, model)
}

/// A streamed request that waits for a slot is told how many are ahead, and
/// that the wait is over, before the reply: only if it asked, in both
/// families. What the families' SDKs read of the stream is the same either
/// way, and a request that did not wait is told nothing.
#[tokio::test]
async fn a_wait_is_told_in_the_stream_only_to_a_caller_that_asks() {
    let (env, model) = waiting_env(Duration::from_secs(30)).await;
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        let mut read = Vec::new();
        for asks in [false, true] {
            let headers: &[(&str, &str)] = if asks { &[("x-ai-wait-events", "1")] } else { &[] };
            let held = env.state.serving.slots.acquire(&model, "someone", Duration::from_secs(5)).await.unwrap();
            let running = Ask::new(&env.token, path_of(dialect), headers, request_in(dialect, "oa", true)).spawn(&env.app);
            until(|| env.state.serving.slots.waiting(&model) == 1).await;
            tokio::time::sleep(Duration::from_millis(300)).await;
            drop(held);
            let (status, headers, body) = running.await.unwrap();
            assert_eq!((status, headers.get("x-ai-class").is_some()), (StatusCode::OK, true), "{dialect:?}: the class is said before the first byte");
            let notices = wait_notices(dialect, &body);
            if asks {
                assert_eq!(notices.first(), Some(&json!({"type": "ai_router_wait", "stage": "slot", "ahead": 0, "done": false})), "{dialect:?}: {body}");
                assert_eq!(notices.last(), Some(&json!({"type": "ai_router_wait", "stage": "slot", "ahead": 0, "done": true})), "{dialect:?}: {body}");
                assert!(body.rfind("ai_router_wait").unwrap() < reply_starts_at(dialect, &body), "{dialect:?}: told before the reply: {body}");
            } else {
                assert!(!body.contains("ai_router_wait"), "{dialect:?}: told without asking: {body}");
            }
            assert_eq!(answer_of(dialect, true, &body), ("hello".to_string(), vec![("look".to_string(), json!({"x": 1}))]), "{dialect:?}");
            read.push(as_the_sdks_read(dialect, &body));
        }
        assert_eq!(read[0], read[1], "{dialect:?}: an SDK reads the same stream whether the wait was told or not");

        // Asked, but no wait and the model loaded: nothing to tell.
        let (status, _, body) = call(&env.app, &env.token, path_of(dialect), &[("x-ai-wait-events", "1")], request_in(dialect, "oa", true)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.contains("ai_router_wait"), "{dialect:?}: {body}");
    }

    // A reply given whole has no stream: the header changes nothing. A value that is not 0 or 1 is refused.
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-wait-events", "1")], request_in(Dialect::OpenAi, "oa", false)).await;
    assert_eq!((status, json_of(&body)["object"].as_str()), (StatusCode::OK, Some("chat.completion")));
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-wait-events", "0")], request_in(Dialect::OpenAi, "oa", true)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, body) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-wait-events", "yes")], request_in(Dialect::OpenAi, "oa", true)).await;
    assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_wait_events")));
}

/// The number ahead is the calls the slot will go to first, and it is told
/// again as it changes.
#[tokio::test]
async fn a_waiting_request_is_told_how_many_are_ahead() {
    let (env, model) = waiting_env(Duration::from_secs(30)).await;
    let held = env.state.serving.slots.acquire(&model, "someone", Duration::from_secs(5)).await.unwrap();
    let ahead = tokio::spawn({
        let (state, model) = (env.state.clone(), model.clone());
        async move {
            let slot = state.serving.slots.acquire(&model, "first", Duration::from_secs(30)).await.unwrap();
            tokio::time::sleep(Duration::from_millis(700)).await;
            drop(slot);
        }
    });
    until(|| env.state.serving.slots.waiting(&model) == 1).await;
    let running = Ask::new(&env.token, "/v1/messages", &[("x-ai-wait-events", "1")], request_in(Dialect::Anthropic, "oa", true)).spawn(&env.app);
    until(|| env.state.serving.slots.waiting(&model) == 2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(held);
    let (status, _, body) = running.await.unwrap();
    ahead.await.unwrap();
    assert_eq!(status, StatusCode::OK);
    let told: Vec<(u64, bool)> = wait_notices(Dialect::Anthropic, &body).iter().filter(|notice| notice["stage"] == "slot").map(|notice| (notice["ahead"].as_u64().unwrap(), notice["done"].as_bool().unwrap())).collect();
    assert_eq!(told, [(1, false), (0, false), (0, true)], "{body}");
}

/// A wait the caller was told of that ends without a slot is an error event
/// of the family's stream; untold, it is the HTTP error it always was.
#[tokio::test]
async fn a_told_wait_that_ends_unserved_is_an_event() {
    let (env, model) = waiting_env(Duration::from_millis(400)).await;
    let held = env.state.serving.slots.acquire(&model, "someone", Duration::from_secs(5)).await.unwrap();
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        let (status, _, body) = call(&env.app, &env.token, path_of(dialect), &[("x-ai-wait-events", "1")], request_in(dialect, "oa", true)).await;
        assert_eq!(status, StatusCode::OK, "{dialect:?}");
        assert!(!wait_notices(dialect, &body).is_empty(), "{dialect:?}: {body}");
        let error = match dialect {
            Dialect::OpenAi => {
                assert!(body.ends_with("data: [DONE]\n\n"));
                as_openai_sdks_read(&body).pop().unwrap()
            }
            Dialect::Anthropic => {
                let (name, error) = as_anthropic_sdks_read(&body).pop().unwrap();
                assert_eq!(name, "error");
                error
            }
        };
        assert_eq!(error["error"]["code"], "rows_busy", "{dialect:?}: {body}");

        let (status, headers, body) = call(&env.app, &env.token, path_of(dialect), &[], request_in(dialect, "oa", true)).await;
        assert_eq!((status, json_of(&body)["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("rows_busy")), "{dialect:?}");
        assert!(headers.get("retry-after").is_some());
    }
    drop(held);
    assert_eq!(env.state.serving.slots.waiting(&model), 0);
}

/// A streamed request whose caller goes away while it waits for a slot leaves
/// the queue and gives back its place among the token's running requests,
/// told of the wait or not.
#[tokio::test]
async fn a_caller_that_goes_away_while_it_waits_leaves_the_queue() {
    let (env, model) = waiting_env(Duration::from_secs(30)).await;
    let token_id = tokens::list(&env.state.db).unwrap()[0].id.clone();
    let held = env.state.serving.slots.acquire(&model, "someone", Duration::from_secs(5)).await.unwrap();
    for headers in [&[][..], &[("x-ai-wait-events", "1")][..]] {
        let running = Ask::new(&env.token, "/v1/chat/completions", headers, request_in(Dialect::OpenAi, "oa", true)).spawn(&env.app);
        until(|| env.state.serving.slots.waiting(&model) == 1).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        running.abort();
        let _ = running.await;
        until(|| env.state.serving.slots.waiting(&model) == 0 && env.state.serving.limits.running_of(&token_id, LeaseClass::Interactive) == 0).await;
    }
    drop(held);
}

/// What the families' SDKs send, with none of the headers: served as before,
/// whole and streamed, and a stream they read as they always did.
#[tokio::test]
async fn a_request_without_the_headers_is_served_as_before() {
    let fake = Fake::new();
    let env = env(json!([row("openai", &openai_upstream(fake.clone()).await, "oa", "g1", json!({}))]), json!([]), WIDE);
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        for stream in [false, true] {
            let (status, headers, body) = call(&env.app, &env.token, path_of(dialect), &[], request_in(dialect, "oa", stream)).await;
            assert_eq!((status, headers.get("x-ai-class").is_some()), (StatusCode::OK, true), "{dialect:?} {stream}: {body}");
            assert_eq!(answer_of(dialect, stream, &body).0, "hello");
            assert!(!body.contains("ai_router_wait") && !body.lines().any(|line| line.starts_with(':')), "{body}");
            if stream {
                assert!(!as_the_sdks_read(dialect, &body).is_empty());
            }
        }
    }
    // The name decides whose turn it is here, and goes no further.
    let mut named = request_in(Dialect::OpenAi, "oa", false);
    named["user"] = json!("alice");
    let (status, _, _) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-end-user", "carol")], named).await;
    assert_eq!(status, StatusCode::OK);
    let sent = fake.requests().last().unwrap().to_string();
    assert!(!sent.contains("alice") && !sent.contains("carol"), "the end user is not sent to the row's server: {sent}");
}

/// The wait for the GPU group (`queue`) and for the model to be loaded (`loading`) are told to a caller that
/// asks, in both families, before the reply and each ended when it is over; a caller that does not ask is
/// told nothing, and what an SDK reads of the stream is the same either way
/// (router-holds-no-files-2026-11-20.md W1).
#[tokio::test]
async fn the_gpu_queue_and_the_loading_are_told_only_to_a_caller_that_asks() {
    let upstream = openai_upstream(Fake::new()).await;
    let rows = json!([row("openai", &upstream, "oa", "g1", json!({})), row("openai", &upstream, "ob", "g1", json!({"model": "qwen"}))]);
    let env = env(rows, json!([]), WIDE);
    let other = model_of(&env, "ob");
    for dialect in [Dialect::OpenAi, Dialect::Anthropic] {
        let mut read = Vec::new();
        for asks in [false, true] {
            // Another model of the group is in use: the request waits for the device, and then loads its own.
            let held = ai_router_core::gpu_group::use_llm_in(env.state.serving.gpu, &other, LeaseClass::Interactive, Duration::from_secs(5)).await.unwrap();
            let headers: &[(&str, &str)] = if asks { &[("x-ai-wait-events", "1")] } else { &[] };
            let running = Ask::new(&env.token, path_of(dialect), headers, request_in(dialect, "oa", true)).spawn(&env.app);
            until(|| env.state.serving.gpu.snapshot().iter().any(|group| group.model_waiting == 1)).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            drop(held);
            let (status, _, body) = running.await.unwrap();
            assert_eq!(status, StatusCode::OK, "{dialect:?}: {body}");
            let notices = wait_notices(dialect, &body);
            if asks {
                let said = |stage: &str, done: bool, ahead: Option<u64>| {
                    let mut data = json!({"type": "ai_router_wait", "stage": stage, "done": done});
                    if let Some(ahead) = ahead {
                        data["ahead"] = json!(ahead);
                    }
                    data
                };
                assert_eq!(notices, [said("queue", false, Some(0)), said("queue", true, None), said("loading", false, None), said("loading", true, None)], "{dialect:?}: {body}");
                assert!(body.rfind("ai_router_wait").unwrap() < reply_starts_at(dialect, &body), "{dialect:?}: told before the reply");
            } else {
                assert!(!body.contains("ai_router_wait"), "{dialect:?}: told without asking: {body}");
            }
            assert_eq!(answer_of(dialect, true, &body), ("hello".to_string(), vec![("look".to_string(), json!({"x": 1}))]), "{dialect:?}");
            read.push(as_the_sdks_read(dialect, &body));
        }
        assert_eq!(read[0], read[1], "{dialect:?}: an SDK reads the same stream whether the wait was told or not");
    }
}

/// A model that is not loaded is told as `loading` even when nothing is ahead of it; one that is loaded, nothing.
#[tokio::test]
async fn a_model_that_is_not_loaded_is_told_as_loading() {
    let env = env(json!([row("openai", &openai_upstream(Fake::new()).await, "oa", "g1", json!({}))]), json!([]), WIDE);
    let (status, _, cold) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-wait-events", "1")], request_in(Dialect::OpenAi, "oa", true)).await;
    assert_eq!(status, StatusCode::OK, "{cold}");
    let notices = wait_notices(Dialect::OpenAi, &cold);
    assert_eq!(notices, [json!({"type": "ai_router_wait", "stage": "loading", "done": false}), json!({"type": "ai_router_wait", "stage": "loading", "done": true})], "{cold}");
    assert!(cold.rfind("ai_router_wait").unwrap() < reply_starts_at(Dialect::OpenAi, &cold), "told before the reply");
    let (_, _, warm) = call(&env.app, &env.token, "/v1/chat/completions", &[("x-ai-wait-events", "1")], request_in(Dialect::OpenAi, "oa", true)).await;
    assert!(!warm.contains("ai_router_wait"), "{warm}");
    // The same stream without the header: no word of it.
    let fresh = self::env(json!([row("openai", &openai_upstream(Fake::new()).await, "oa", "g1", json!({}))]), json!([]), WIDE);
    let (_, _, plain) = call(&fresh.app, &fresh.token, "/v1/chat/completions", &[], request_in(Dialect::OpenAi, "oa", true)).await;
    assert!(!plain.contains("ai_router_wait"), "{plain}");
    assert_eq!(as_the_sdks_read(Dialect::OpenAi, &plain), as_the_sdks_read(Dialect::OpenAi, &cold), "an SDK reads the same stream with the loading told or not");
}
