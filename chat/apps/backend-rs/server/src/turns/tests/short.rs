//! The turns of a short token (C5): whose they are (its end user's, whatever the
//! request names), what they are offered (what the short token kept of its
//! token's tools), how they are counted (among its token's), and that one
//! revoked ends its turn.

use super::*;

/// A short token of `token`'s for `user`, narrowed by `narrow`, and its id.
pub(super) async fn short(env: &Env, token: &str, user: &str, narrow: Value) -> (String, String) {
    let answer = env.post_json(token, "/v1/session-tokens", &[], json!({"end_user": user, "narrow": narrow})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let made = answer.json();
    (made["token"].as_str().unwrap().to_string(), made["id"].as_str().unwrap().to_string())
}

/// A short token's turn is its end user's: AI-Router is told so, a request that
/// names the same user is taken and one that names another is refused before
/// anything is asked; the turn and its card are followed, stopped and answered
/// by that user's short tokens alone (not another user's, not the app's).
#[tokio::test]
async fn a_short_tokens_turn_is_its_users() {
    let (base, fake) = router(vec![said("a"), said("b"), call_of("c1", "write_note", json!({"text": "x"})), said("書きました")]).await;
    let env = Env::with_router(&base);
    let app = env.bound_token("app", POLICY, BOUND).await;
    let (alice, _) = short(&env, &app, "alice", json!({})).await;
    let (again, _) = short(&env, &app, "alice", json!({})).await;
    let (bob, _) = short(&env, &app, "bob", json!({})).await;

    let (status, events, turn_id) = follow(&env, &alice, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    assert_eq!((status, end_of(&events)["status"].as_str()), (StatusCode::OK, Some("done")));
    assert_eq!(fake.seen.lock()[0]["metadata"]["user_id"], "alice", "AI-Router is told the short token's user");
    let (status, _, _) = follow(&env, &alice, "/v1/turns", json!({"model": "row", "end_user": " alice ", "input": {"text": "x"}}), no_reply()).await;
    assert_eq!(status, StatusCode::OK, "the same user named");
    let asked = fake.seen.lock().len();
    let refused = env.post_json(&alice, "/v1/turns", &[], json!({"model": "row", "end_user": "bob", "input": {"text": "x"}})).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "end_user_mismatch"));
    assert_eq!(fake.seen.lock().len(), asked, "nothing was asked of AI-Router");

    let stream = format!("/v1/turns/{turn_id}/stream");
    assert_eq!(env.get(&again, &stream).await.status, StatusCode::OK, "another short token of the same user");
    for (who, token) in [("another user", &bob), ("the app", &app)] {
        assert_eq!(env.get(token, &stream).await.code(), "turn_not_found", "{who}");
        assert_eq!(env.post_json(token, &format!("/v1/turns/{turn_id}/stop"), &[], json!({})).await.code(), "turn_not_found", "{who}");
        assert_eq!(env.post_json(token, &format!("/v1/turns/{turn_id}/host-results"), &[], json!({"call_id": "c", "outcome": {"status": "done", "content": "x"}})).await.code(), "turn_not_found", "{who}");
    }

    // A card of the user's turn: another user's short token does not get it; the user's does.
    let preview = json!({"status": "preview", "card": {"title": "書く", "summary": "書きます"}});
    let (_, events, turn_id) = follow(&env, &alice, "/v1/turns", json!({"model": "row", "tools": [write_tool()], "input": {"text": "書いて"}}), answering("write_note", preview)).await;
    let operation_id = events.iter().find(|event| event["type"] == "approval_required").expect("a card")["operation_id"].as_str().unwrap().to_string();
    let decide = json!({"model": "row", "tools": [write_tool()], "decision": {"operation_id": operation_id, "outcome": "approved"}});
    let path = format!("/v1/turns/{turn_id}/decisions");
    assert_eq!(env.post_json(&bob, &path, &[], decide.clone()).await.code(), "operation_not_found");
    let mut as_bob = decide.clone();
    as_bob["end_user"] = json!("bob");
    assert_eq!(env.post_json(&alice, &path, &[], as_bob).await.code(), "end_user_mismatch");
    let (status, events, _) = follow(&env, &again, &path, decide, answering("write_note", json!({"status": "done", "content": "書いた"}))).await;
    assert_eq!((status, end_of(&events)["status"].as_str()), (StatusCode::OK, Some("done")), "the user's other short token answers the user's card");
}

/// A short token's turn is offered what the short token kept of its token's
/// built-in tools, cut again by the request; it never skips a click unless it
/// was made to, and then only on a token that may.
#[tokio::test]
async fn a_short_token_offers_only_what_it_kept() {
    let (base, fake) = router((0..6).map(|_| said("x")).collect()).await;
    let env = Env::with_router(&base);
    let app = env.bound_token("app", r#"{"connections": ["router"], "skip_confirmation": true, "tools": {"providers": {"builtin:agent": true}}}"#, BOUND).await;
    let turn = |token: String, extra: Value| {
        let env = &env;
        async move {
            let mut body = json!({"model": "row", "tools": [notes_tool()], "input": {"text": "x"}});
            body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            follow(env, &token, "/v1/turns", body, no_reply()).await
        }
    };
    let (inherits, _) = short(&env, &app, "a", json!({})).await;
    turn(inherits, json!({})).await;
    assert!(offered_at(&fake, 0).contains(&"todo_write".to_string()) && offered_at(&fake, 0).contains(&"ask_user".to_string()), "{:?}", offered_at(&fake, 0));

    let (none, _) = short(&env, &app, "b", json!({"tools": {}, "mcp_servers": [], "skip_confirmation": false})).await;
    turn(none.clone(), json!({"builtin": ["builtin:agent", "todo_write"]})).await;
    assert_eq!(offered_at(&fake, 1), ["find_note"], "nothing built in, whatever the request names; the app's tools are the app's");

    let (some, _) = short(&env, &app, "c", json!({"tools": {"providers": {"builtin:agent": true}, "tools": {"ask_user": false}}})).await;
    turn(some.clone(), json!({})).await;
    assert!(offered_at(&fake, 2).contains(&"todo_write".to_string()) && !offered_at(&fake, 2).contains(&"ask_user".to_string()), "{:?}", offered_at(&fake, 2));
    turn(some.clone(), json!({"builtin": ["ask_user", "todo_write"]})).await;
    let mut cut = offered_at(&fake, 3);
    cut.sort();
    assert_eq!(cut, ["find_note", "todo_write"], "the request narrows what is left, and never gives back what the short token left out");

    let refused = env.post_json(&none, "/v1/turns", &[], json!({"model": "row", "approval_mode": "full", "input": {"text": "x"}})).await;
    assert_eq!(refused.code(), "approval_mode_not_allowed", "a short token does not skip a click unless it was made to");
    let refused = env.post_json(&inherits_again(&env, &app).await, "/v1/turns", &[], json!({"model": "row", "always_allow": ["host:app:write_note"], "input": {"text": "x"}})).await;
    assert_eq!(refused.code(), "approval_mode_not_allowed", "not by inheriting it either");
    let (trusted, _) = short(&env, &app, "e", json!({"skip_confirmation": true})).await;
    let (status, _, _) = turn(trusted, json!({"approval_mode": "full"})).await;
    assert_eq!(status, StatusCode::OK, "made to, on a token that may");
}

async fn inherits_again(env: &Env, app: &str) -> String {
    short(env, app, "d", json!({})).await.0
}

/// A short token's turns are its token's: counted among the token's running
/// turns (its `concurrency`) and in the token's minute (`rate_per_minute`),
/// whichever of its end users runs them.
#[tokio::test]
async fn a_short_tokens_turns_are_counted_among_its_tokens() {
    let (base, _) = router_slow(vec![said("a"), said("b")], Duration::from_millis(1500)).await;
    let env = Env::with_router(&base);
    let app = env.bound_token("app", r#"{"connections": ["router"], "concurrency": 1, "rate_per_minute": 1000}"#, BOUND).await;
    let (alice, _) = short(&env, &app, "alice", json!({})).await;
    let (bob, _) = short(&env, &app, "bob", json!({})).await;
    let request = Request::builder().method("POST").uri("/v1/turns").header("authorization", format!("Bearer {alice}")).header("content-type", "application/json").body(Body::from(json!({"model": "row", "input": {"text": "x"}}).to_string())).unwrap();
    let first = env.app.clone().oneshot(request).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    for (who, token) in [("another user's short token", &bob), ("the app", &app), ("the same user's", &alice)] {
        assert_eq!(env.post_json(token, "/v1/turns", &[], json!({"model": "row", "input": {"text": "y"}})).await.code(), "too_many_running", "{who}");
    }
    let text = String::from_utf8_lossy(&axum::body::to_bytes(first.into_body(), 1 << 20).await.unwrap()).to_string();
    assert_eq!(end_of(&events_of(&text))["status"], "done");

    let (base, _) = router(vec![said("a"), said("b"), said("c")]).await;
    let env = Env::with_router(&base);
    let app = env.bound_token("app", r#"{"connections": ["router"], "rate_per_minute": 2}"#, BOUND).await;
    let (alice, _) = short(&env, &app, "alice", json!({})).await;
    let (bob, _) = short(&env, &app, "bob", json!({})).await;
    assert_eq!(follow(&env, &alice, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await.0, StatusCode::OK);
    assert_eq!(follow(&env, &bob, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await.0, StatusCode::OK);
    assert_eq!(env.post_json(&app, "/v1/turns", &[], json!({"model": "row", "input": {"text": "x"}})).await.code(), "rate_limited", "the token's minute, whoever ran its turns");
}

/// A short token revoked while its turn runs ends the turn before its next step
/// (or tool): the app that shuts a user out stops what the user's page started.
#[tokio::test]
async fn a_revoked_short_token_ends_its_turn() {
    let (base, fake) = router_slow(vec![call_of("c1", "find_note", json!({})), said("次")], Duration::from_millis(800)).await;
    let env = Env::with_router(&base);
    let app = env.bound_token("app", POLICY, BOUND).await;
    let (alice, id) = short(&env, &app, "alice", json!({})).await;
    let revoking = {
        let (app_router, app, id) = (env.app.clone(), app.clone(), id.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let request = Request::builder().method("DELETE").uri(format!("/v1/session-tokens/{id}")).header("authorization", format!("Bearer {app}")).body(Body::empty()).unwrap();
            app_router.oneshot(request).await.unwrap().status()
        })
    };
    let (status, events, _) = tokio::time::timeout(Duration::from_secs(20), follow(&env, &alice, "/v1/turns", json!({"model": "row", "tools": [notes_tool()], "input": {"text": "探して"}}), no_reply())).await.expect("the turn ends");
    assert_eq!(revoking.await.unwrap(), StatusCode::OK);
    assert_eq!((status, end_of(&events)["status"].as_str()), (StatusCode::OK, Some("stopped")), "{events:?}");
    assert!(!events.iter().any(|event| event["type"] == "host_tool_call"), "the tool after the step is not asked");
    assert_eq!(fake.seen.lock().len(), 1, "no step after it");
}

/// One end user runs no more of the token's turns at once than the policy lets
/// one (`concurrency_per_user`, 2 when not written): a short token's and the
/// app's that name the user are the user's; another user, and the app's own
/// turn, are not held back by them. A short token may ask for fewer.
#[tokio::test]
async fn an_end_user_runs_no_more_turns_than_the_policy_lets_one() {
    let (base, _) = router_slow((0..8).map(|_| said("x")).collect(), Duration::from_millis(1500)).await;
    let env = Env::with_router(&base);
    let app = env.bound_token("app", r#"{"connections": ["router"], "concurrency": 4, "concurrency_per_user": 1, "rate_per_minute": 1000}"#, BOUND).await;
    let (alice, _) = short(&env, &app, "alice", json!({})).await;
    let (bob, _) = short(&env, &app, "bob", json!({})).await;
    let start = |token: &str, body: Value| {
        let request = Request::builder().method("POST").uri("/v1/turns").header("authorization", format!("Bearer {token}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
        env.app.clone().oneshot(request)
    };
    let first = start(&alice, json!({"model": "row", "input": {"text": "x"}})).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let again = env.post_json(&alice, "/v1/turns", &[], json!({"model": "row", "input": {"text": "y"}})).await;
    assert_eq!((again.status, again.code().as_str(), again.header("retry-after").as_deref()), (StatusCode::TOO_MANY_REQUESTS, "too_many_running", Some("1")), "the user's second");
    assert_eq!(env.post_json(&app, "/v1/turns", &[], json!({"model": "row", "end_user": "alice", "input": {"text": "y"}})).await.code(), "too_many_running", "the app's turn for the same user");
    let others = [start(&bob, json!({"model": "row", "input": {"text": "z"}})).await.unwrap(), start(&app, json!({"model": "row", "input": {"text": "z"}})).await.unwrap()];
    assert!(others.iter().all(|answer| answer.status() == StatusCode::OK), "another user's, and the app's own");
    let text = String::from_utf8_lossy(&axum::body::to_bytes(first.into_body(), 1 << 20).await.unwrap()).to_string();
    assert_eq!(end_of(&events_of(&text))["status"], "done");

    let refused = env.post_json(&app, "/v1/session-tokens", &[], json!({"end_user": "carol", "narrow": {"concurrency_per_user": 2}})).await;
    assert_eq!(refused.code(), "narrowing_widens", "no more than the token lets one user");
}

/// A short token revoked after its end still ends the turn it began (its row is
/// kept for it); one that only ran out does not. The turns' second step comes
/// after the tokens' end, past a tool the server runs itself.
#[tokio::test]
async fn a_short_token_revoked_after_its_end_ends_its_turn() {
    // A list with nothing left to do: the loop does not send the model back to it.
    let todo = json!({"todos": [{"content": "探す", "status": "completed"}]});
    let (base, fake) = router_slow(vec![call_of("c1", "todo_write", todo.clone()), said("次"), call_of("c2", "todo_write", todo), said("終わり")], Duration::from_millis(1500)).await;
    let env = Env::with_router(&base);
    let app = env.bound_token("app", POLICY, BOUND).await;
    let short_for = |user: &'static str| {
        let (env, app) = (&env, app.clone());
        async move {
            let made = env.post_json(&app, "/v1/session-tokens", &[], json!({"end_user": user, "ttl_seconds": 1})).await;
            assert_eq!(made.status, StatusCode::OK, "{}", made.text());
            made.json()["token"].as_str().unwrap().to_string()
        }
    };

    // Only ran out: the turn goes on to its end.
    let alice = short_for("alice").await;
    let (status, events, _) = tokio::time::timeout(Duration::from_secs(20), follow(&env, &alice, "/v1/turns", json!({"model": "row", "input": {"text": "探して"}}), no_reply())).await.expect("the turn ends");
    assert_eq!((status, end_of(&events)["status"].as_str(), end_of(&events)["answer"].as_str()), (StatusCode::OK, Some("done"), Some("次")), "{events:?}");
    assert_eq!(fake.seen.lock().len(), 2, "both steps, the second after the token's end");

    // Revoked with its user's after its end: the turn ends before its next step.
    let bob = short_for("bob").await;
    let revoking = {
        let (app_router, app) = (env.app.clone(), app.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let request = Request::builder().method("DELETE").uri("/v1/session-tokens?end_user=bob").header("authorization", format!("Bearer {app}")).body(Body::empty()).unwrap();
            let answer = app_router.oneshot(request).await.unwrap();
            serde_json::from_slice::<Value>(&axum::body::to_bytes(answer.into_body(), 1 << 16).await.unwrap()).unwrap()
        })
    };
    let (status, events, _) = tokio::time::timeout(Duration::from_secs(20), follow(&env, &bob, "/v1/turns", json!({"model": "row", "input": {"text": "探して"}}), no_reply())).await.expect("the turn ends");
    assert_eq!(revoking.await.unwrap()["revoked"], 1, "the row of the one that ran out was there to revoke");
    assert_eq!((status, end_of(&events)["status"].as_str()), (StatusCode::OK, Some("stopped")), "{events:?}");
    assert_eq!(fake.seen.lock().len(), 3, "no step after the revocation");
}
