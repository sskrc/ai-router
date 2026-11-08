//! The turn against AI-Router's compatible API as AI-Router writes it, past what
//! the harness's own `FakeRouter` shows of one step (C2a's notes to C7): the
//! children of `task` among the calls of the bound AI-Router token, the place of
//! a call given back however its step ends, a stream that fails in its middle,
//! and an AI-Router that does not say the row that answered.

use super::*;

/// A server whose AI-Router connection does not confirm reads (a `task` is not a
/// card first, SC-59), and an AI-Router that lets the bound token have `places`
/// calls at once.
async fn one_place(replies: Vec<Value>, places: u64) -> (FakeRouter, Env) {
    let (base, fake) = router(replies).await;
    let mut caps = capabilities();
    caps["token"]["concurrency"]["interactive"] = json!(places);
    fake.set_capabilities(caps);
    let env = Env::configured(&format!("[router]\nurl = \"{base}\"\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\nconfirm_reads = false\n"));
    (fake, env)
}

/// The children of `task` take their places among the calls of the turn's bound
/// AI-Router token, with the other turns of chat tokens bound to it: one at a time
/// when AI-Router lets the token have one, each waiting for its place rather than
/// being refused, and every one of them ends.
#[tokio::test]
async fn the_children_of_a_task_wait_for_their_places_with_the_other_calls() {
    let task = |what: &str| json!({"description": what, "prompt": "調べて報告して", "agent": "explore", "model_id": "row2"});
    let tasks = json!({"tasks": [task("一つ目"), task("二つ目"), task("三つ目")]});
    let slow = |reply: Value| {
        let mut reply = reply;
        reply["delay_ms"] = json!(300);
        reply
    };
    let (fake, env) = one_place(vec![slow(call_of("c0", "tool_search", json!({"query": "task"}))), slow(call_of("c1", "task", tasks)), slow(said("まとめました"))], 1).await;
    // The children and the other turn are on `row2`, whose replies are its own.
    fake.replies_of("row2", vec![slow(said("子の報告")); 4]);
    let parent = env.bound_token("parent", POLICY, BOUND).await;
    let other = env.bound_token("other", POLICY, BOUND).await;

    let parents = follow(&env, &parent, "/v1/turns", json!({"model": "row", "input": {"text": "三つ調べて"}}), no_reply());
    let others = async {
        // While the parent's steps run, and then among its children.
        tokio::time::sleep(Duration::from_millis(450)).await;
        follow(&env, &other, "/v1/turns", json!({"model": "row2", "input": {"text": "x"}}), no_reply()).await
    };
    let ((status, events, _), (other_status, other_events, _)) = tokio::time::timeout(Duration::from_secs(30), async { tokio::join!(parents, others) }).await.expect("every call had its place in time");

    assert_eq!((status, end_of(&events)["status"].as_str(), end_of(&events)["answer"].as_str()), (StatusCode::OK, Some("done"), Some("まとめました")), "{:?}", types(&events));
    let children: Vec<&Value> = events.iter().filter(|event| event["type"] == "subagent_done").collect();
    assert_eq!(children.len(), 3, "{:?}", types(&events));
    assert!(events.iter().filter(|event| event["type"] == "subagent_start").all(|start| start["model_id"] == "row2"));
    assert_eq!((other_status, end_of(&other_events)["status"].as_str()), (StatusCode::OK, Some("done")), "the other turn waited, and was not refused");
    assert_eq!(fake.seen.lock().len(), 7, "the parent's three steps, the three children's and the other turn's");
    assert_eq!(fake.most.load(Ordering::SeqCst), 1, "AI-Router had one call of the token at a time");
}

/// A turn started and read until its events so far satisfy `until`: its id, what
/// was read, and the rest of its stream.
async fn read_until(env: &Env, token: &str, body: Value, until: impl Fn(&[Value]) -> bool) -> (String, String, axum::body::BodyDataStream) {
    let request = Request::builder().method("POST").uri("/v1/turns").header("authorization", format!("Bearer {token}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
    let response = env.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let turn_id = response.headers().get("x-turn-id").unwrap().to_str().unwrap().to_string();
    let mut stream = response.into_body().into_data_stream();
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !until(&events_of(&text)) {
            text.push_str(&String::from_utf8_lossy(&stream.next().await.expect("the stream goes on").unwrap()));
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the turn came to it: {text}"));
    (turn_id, text, stream)
}

/// A turn started, once AI-Router streams its step: `streams` answers in all.
async fn streaming(env: &Env, token: &str, body: Value, fake: &FakeRouter, streams: usize) -> (String, String, axum::body::BodyDataStream) {
    let started = read_until(env, token, body, |events| !events.is_empty()).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while fake.streaming() < streams {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("AI-Router is asked");
    started
}

/// The turn `turn_id` stopped, and the rest of its stream read: its end.
async fn stopped(env: &Env, token: &str, turn_id: &str, mut text: String, mut stream: axum::body::BodyDataStream) -> Value {
    let answer = env.post_json(token, &format!("/v1/turns/{turn_id}/stop"), &[], json!({})).await;
    assert_eq!(answer.status, StatusCode::OK);
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(10), stream.next()).await.expect("the stream ends after the stop") {
        text.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
    }
    end_of(&events_of(&text)).clone()
}

/// The place of a call among the bound token's goes back however its step ends:
/// a step AI-Router fails in its middle, a turn stopped while AI-Router streams
/// its step, and a turn stopped while it waits for the place, which asks
/// AI-Router nothing. After each, the next turn of the token has the one place.
#[tokio::test]
async fn the_place_of_a_call_goes_back_however_its_step_ends() {
    let long = json!({"text": "ゆっくり", "delay_ms": 30_000});
    let (fake, env) = one_place(vec![json!({"text": "途中まで", "fail": "rows_busy"}), said("一つ目の後"), long.clone(), said("二つ目の後"), long, said("三つ目の後")], 1).await;
    let token = env.bound_token("app", POLICY, BOUND).await;
    let turn = |text: &str| json!({"model": "row", "input": {"text": text}});
    let next = |answer: &'static str| {
        let (env, token) = (&env, token.clone());
        async move {
            let (status, events, _) = tokio::time::timeout(Duration::from_secs(10), follow(env, &token, "/v1/turns", turn("次"), no_reply())).await.expect("the place was given back");
            assert_eq!((status, end_of(&events)["answer"].as_str()), (StatusCode::OK, Some(answer)));
        }
    };

    // Failed in its middle.
    let (_, events, _) = follow(&env, &token, "/v1/turns", turn("一つ目"), no_reply()).await;
    assert_eq!(end_of(&events)["status"], "failed", "{events:?}");
    next("一つ目の後").await;

    // Stopped while AI-Router streams.
    let (turn_id, text, stream) = streaming(&env, &token, turn("二つ目"), &fake, 1).await;
    assert_eq!(stopped(&env, &token, &turn_id, text, stream).await["status"], "stopped");
    next("二つ目の後").await;

    // Stopped while it waits for the place another turn of the token holds.
    let (holder, held_text, held_stream) = streaming(&env, &token, turn("持つ"), &fake, 1).await;
    let asked = fake.seen.lock().len();
    let (waiter, text, stream) = read_until(&env, &token, turn("待つ"), |events| events.iter().any(|event| event["type"] == "status" && event["stage"] == "slot_wait")).await;
    assert_eq!(stopped(&env, &token, &waiter, text, stream).await["status"], "stopped");
    assert_eq!(fake.seen.lock().len(), asked, "the turn stopped while it waited asked AI-Router nothing");
    assert_eq!(stopped(&env, &token, &holder, held_text, held_stream).await["status"], "stopped");
    next("三つ目の後").await;
}

/// A step AI-Router fails in the middle of its stream (`event: error`) fails the
/// turn with AI-Router's code alone: not its message, which may name an address.
#[tokio::test]
async fn a_stream_that_fails_in_its_middle_fails_the_turn_with_its_code() {
    let (base, _) = router(vec![json!({"text": "途中まで書いて", "fail": "rows_busy"})]).await;
    let env = Env::with_router(&base);
    let token = env.bound_token("app", POLICY, BOUND).await;
    let (status, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    assert_eq!(status, StatusCode::OK);
    let error = events.iter().find(|event| event["type"] == "error").expect("the turn failed");
    assert_eq!((error["code"].as_str(), end_of(&events)["status"].as_str()), (Some("turn_failed"), Some("failed")));
    assert!(error["message"].as_str().unwrap().contains("rows_busy"), "{error}");
    let all = serde_json::to_string(&events).unwrap();
    assert!(!all.contains("what AI-Router said") && !all.contains("127.0.0.1") && !all.contains("http://") && !all.contains("secret"), "{all}");
}

/// An AI-Router that does not say the row that answered (no `X-AI-Row`): the
/// turn's row is the one it named, a bundle on the operator's network stays the
/// bundle, nothing is asked for again (`X-AI-Prefer-Row`), and on a bundle that
/// may reach a hosted API, where no row a card may name is known, a read is
/// refused at once and nothing read goes to the bundle (SE-33).
#[tokio::test]
async fn an_ai_router_that_says_no_row_leaves_the_turn_on_what_it_named() {
    let (base, fake) = router(vec![call_of("c1", "find_note", json!({})), said("一つ目"), call_of("c2", "find_note", json!({})), said("二つ目"), call_of("c3", "read_note", json!({"path": "/a"})), said("三つ目")]).await;
    fake.unsaid.store(true, Ordering::SeqCst);
    let mut caps = capabilities();
    caps["bundles"] = json!([{"name": "duo", "label": "Duo", "state": "up", "rows": 2, "up": 2, "external": false}, {"name": "mixed", "label": "Mixed", "state": "up", "rows": 2, "up": 2, "external": true}]);
    caps["rows"].as_array_mut().unwrap().push(json!({"id": "cloud-a", "service": "anthropic", "kind": "llm", "state": "up", "external": true, "model": "claude"}));
    fake.set_capabilities(caps);
    fake.member("duo", "duo-b");
    fake.member("mixed", "cloud-a");
    let env = Env::with_router(&base);
    let token = env.bound_token("app", POLICY, BOUND).await;
    let found = || answering("find_note", json!({"status": "done", "content": "メモ"}));

    for (at, model) in [(0, "row"), (2, "duo")] {
        let (status, events, _) = follow(&env, &token, "/v1/turns", json!({"model": model, "tools": [notes_tool()], "input": {"text": "探して"}}), found()).await;
        assert_eq!(status, StatusCode::OK);
        let end = end_of(&events);
        assert_eq!((events[0]["row"].as_str(), end["status"].as_str(), end["row"].as_str()), (Some(model), Some("done"), Some(model)), "{model}: {events:?}");
        assert_eq!((fake.head(at, "x-ai-prefer-row"), fake.head(at + 1, "x-ai-prefer-row")), (None, None), "{model}: no row is asked for again");
        assert_eq!(fake.seen.lock()[at + 1]["model"], model, "{model}: not held to a row");
    }

    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "mixed", "tools": [reading_tool()], "input": {"text": "読んで"}}), answering("read_note", json!({"status": "done", "content": "SECRET-NOTE"}))).await;
    assert!(events.iter().all(|event| event["type"] != "approval_required" && event["type"] != "host_tool_call"), "no card, nothing read: {:?}", types(&events));
    let refused = events.iter().find(|event| event["type"] == "tool_end" && event["tool"] == "read_note").expect("the read ended");
    assert_eq!(refused["error"].as_str(), Some(ai_harness::UNHELD_READ));
    assert_eq!(end_of(&events)["row"], "mixed");
    let sent = fake.seen.lock()[5].clone();
    assert_eq!((sent["model"].as_str(), fake.head(5, "x-ai-prefer-row")), (Some("mixed"), None));
    assert!(!sent["messages"].to_string().contains("SECRET-NOTE"), "{sent}");
}
