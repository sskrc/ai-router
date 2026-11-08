//! `GET /v1/capabilities` and the round it reads (C6): the built-in tools the
//! four steps leave (what a turn of the token is offered), the models of the
//! token's connections, its limits, and what was heard of AI-Router and of the
//! external APIs; the round that hears them, which no request does in its place;
//! and what one token's answer never carries.

use super::media::{media_capabilities, media_env, named_at, MEDIA};
use super::short::short;
use super::*;

/// The answer to `token`.
async fn asked(env: &Env, token: &str) -> Value {
    let answer = env.get(token, "/v1/capabilities").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    answer.json()
}

fn names(answer: &Value) -> Vec<String> {
    answer["tools"]["names"].as_array().unwrap().iter().map(|name| name.as_str().unwrap().to_string()).collect()
}

fn ids(answer: &Value) -> Vec<String> {
    answer["rows"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap().to_string()).collect()
}

fn service<'a>(answer: &'a Value, kind: &str) -> &'a Value {
    answer["services"].as_array().unwrap().iter().find(|service| service["kind"] == kind).unwrap_or_else(|| panic!("{kind}: {answer}"))
}

/// The tools of AI-Router's services among the server's own and the harness's.
const ROUTER_TOOLS: [&str; 8] = ["media_transcript", "image_upscale", "separate_audio", "generate_image", "generate_music", "generate_music_turbo", "cover_music", "web_search"];

/// How many times AI-Router was asked what a binding may use.
fn heard_count(fake: &FakeRouter) -> usize {
    fake.keys.lock().iter().filter(|(path, _)| path == "/v1/capabilities").count()
}

// ------------------------------------------------------------------ the tools

/// Section 3: the tools are what the steps above a turn leave, and what a turn of
/// the token is offered: a token just made has none; with every provider, what
/// the machine and AI-Router have, no more; a provider or a tool the token takes
/// out goes; a short token's narrowing is its own; a service of AI-Router's that
/// is down, or that AI-Router has not asked yet, takes its tools until AI-Router
/// says it is up.
#[tokio::test]
async fn the_tools_are_what_the_four_steps_leave() {
    let (base, fake) = router(vec![said("a")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");

    let fresh = env.bound_token("fresh", r#"{"connections": ["router"]}"#, BOUND).await;
    let answer = asked(&env, &fresh).await;
    assert!(names(&answer).is_empty(), "a token just made has no built-in tool: {answer}");
    let providers = answer["tools"]["providers"].as_object().unwrap();
    assert_eq!(providers.len(), 5, "the built-in providers: {providers:?}");
    assert!(providers.values().all(|on| on == false));
    assert_eq!(answer["services"], json!([]), "no tool of it calls AI-Router");

    let app = env.bound_token("app", MEDIA, BOUND).await;
    let answer = asked(&env, &app).await;
    let offered = names(&answer);
    for name in ["media_transcript", "video_frames", "ffmpeg_convert", "image_upscale", "separate_audio", "generate_image", "generate_music", "generate_music_turbo", "cover_music", "create_simulation", "web_search", "todo_write", "ask_user", "task", "tool_search"] {
        assert!(offered.contains(&name.to_string()), "{name}: {offered:?}");
    }
    for name in ["run_code", "http_request", "view_image", "yt_dlp_info", "yt_dlp_download"] {
        assert!(!offered.contains(&name.to_string()), "the machine has not got {name}: {offered:?}");
    }
    assert_eq!(service(&answer, "image-gen")["state"], "up");
    // What a turn of the token is offered, and nothing else.
    let (status, _, _) = follow(&env, &app, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    assert_eq!(status, StatusCode::OK);
    let loaded = offered_at(&fake, 0);
    for name in &offered {
        assert!(loaded.contains(name) || named_at(&fake, 0, name), "{name} is in the capabilities and a turn was not offered it: {loaded:?}");
    }
    for name in &loaded {
        assert!(offered.contains(name), "a turn was offered {name}, which the capabilities do not say");
    }

    let no_media = env.bound_token("no-media", &MEDIA.replace(r#""builtin:media": true"#, r#""builtin:media": false"#).replace(r#""builtin:agent": true}"#, r#""builtin:agent": true}, "tools": {"generate_image": false}"#), BOUND).await;
    let answer = asked(&env, &no_media).await;
    let offered = names(&answer);
    for name in ["media_transcript", "video_frames", "ffmpeg_convert", "image_upscale", "separate_audio", "generate_image"] {
        assert!(!offered.contains(&name.to_string()), "the token took {name} out: {offered:?}");
    }
    assert!(offered.contains(&"generate_music".to_string()) && offered.contains(&"todo_write".to_string()), "{offered:?}");
    assert_eq!((answer["tools"]["providers"]["builtin:media"].as_bool(), answer["tools"]["off"].clone()), (Some(false), json!(["generate_image"])));
    assert!(answer["services"].as_array().unwrap().iter().all(|service| !["whisper", "upscale", "separation"].contains(&service["kind"].as_str().unwrap())), "the services its tools call alone: {answer}");

    // Step 3: a short token of the app's that kept the songs and the pictures.
    let (alices, _) = short(&env, &app, "alice", json!({"tools": {"providers": {"builtin:generate": true}}})).await;
    let answer = asked(&env, &alices).await;
    let mut offered = names(&answer);
    offered.sort();
    assert_eq!(offered, ["cover_music", "create_simulation", "generate_image", "generate_music", "generate_music_turbo", "tool_search"], "what the short token kept");
    assert_eq!(answer["tools"]["providers"]["builtin:web"], false);

    // A service AI-Router finds down takes its tools; up again, they come back.
    let mut caps = media_capabilities();
    caps["services"][4]["state"] = json!("down");
    fake.set_capabilities(caps);
    env.hear().await;
    let answer = asked(&env, &app).await;
    assert!(!names(&answer).contains(&"generate_image".to_string()) && names(&answer).contains(&"generate_music".to_string()), "{:?}", names(&answer));
    assert_eq!(service(&answer, "image-gen")["state"], "down");
    fake.set_capabilities(media_capabilities());
    env.hear().await;
    assert!(names(&asked(&env, &app).await).contains(&"generate_image".to_string()));

    // One AI-Router has not asked yet is not offered (not known is not offered), an engine as much.
    let mut caps = media_capabilities();
    caps["services"][1]["state"] = json!("unknown");
    caps["rows"].as_array_mut().unwrap().iter_mut().filter(|row| row["service"] == "yue2-turbo").for_each(|row| row["state"] = json!("unknown"));
    fake.set_capabilities(caps);
    env.hear().await;
    let answer = asked(&env, &app).await;
    let offered = names(&answer);
    for name in ["media_transcript", "generate_music_turbo", "cover_music"] {
        assert!(!offered.contains(&name.to_string()), "{name}: {offered:?}");
    }
    assert!(offered.contains(&"generate_music".to_string()));
    assert_eq!(service(&answer, "whisper")["state"], "unknown");
}

// ------------------------------------------------------------------ the rows

/// The rows are the models of the token's connections in its order: AI-Router's
/// LLM rows that have a model and its bundles as AI-Router said (not an OCR row,
/// not a row without a model, not a bundle the token may not use), an external
/// API's as the file names them, each by `<connection>/<name>`, labelled by its
/// label or its name (never the upstream's name of the model), with what it
/// offers and whether it answers.
#[tokio::test]
async fn the_rows_are_the_models_of_the_tokens_connections() {
    let (base, fake) = router(vec![]).await;
    let mut caps = capabilities();
    caps["rows"] = json!([
        {"id": "gemma", "service": "ollama", "kind": "llm", "state": "up", "external": false, "model": "upstream-gemma-zz", "label": "Gemma", "context_length": 8192, "images": true, "thinking": "toggle", "thinking_levels": ["low", "high"], "tools": true},
        {"id": "plain", "service": "openai", "kind": "llm", "state": "unknown", "external": false, "model": "upstream-plain-zz"},
        {"id": "nomodel", "service": "ollama", "kind": "llm", "state": "up", "external": false},
        {"id": "ocr", "service": "yomitoku", "kind": "ocr", "state": "up", "external": false}
    ]);
    caps["bundles"] = json!([
        {"name": "pair", "label": "Pair", "state": "down", "rows": 1, "up": 0, "external": true, "context_length": 4096},
        {"name": "gone", "label": "gone", "state": "unavailable", "rows": 0, "up": 0, "external": false}
    ]);
    fake.set_capabilities(caps);
    let (api_base, api) = external_api(vec![]).await;
    let dir = crate::db::test_dir();
    let env = Env::configured(&format!("{}{}", Env::router_config(&base), cloud_config(&dir, &api_base)));
    let token = env.bound_token("app", r#"{"connections": ["cloud", "router"], "rate_per_minute": 100000}"#, BOUND).await;
    let answer = asked(&env, &token).await;

    assert_eq!(ids(&answer), ["cloud/gpt", "router/gemma", "router/plain", "router/pair"]);
    let connections = answer["connections"].as_array().unwrap();
    assert_eq!(connections.iter().map(|connection| (connection["name"].as_str().unwrap(), connection["kind"].as_str().unwrap(), connection["state"].as_str().unwrap())).collect::<Vec<_>>(), [("cloud", "openai", "up"), ("router", "ai_router", "up")]);
    assert!(connections.iter().all(|connection| connection["checked_at"].is_i64()));
    let rows = answer["rows"].as_array().unwrap();
    assert_eq!(rows[0], json!({"id": "cloud/gpt", "name": "gpt", "connection": "cloud", "label": "gpt", "kind": "row", "state": "up", "external": true}), "the file says nothing of it but its name");
    assert_eq!(
        rows[1],
        json!({"id": "router/gemma", "name": "gemma", "connection": "router", "label": "Gemma", "kind": "row", "state": "up", "external": false, "context_length": 8192, "images": true, "thinking": "toggle", "thinking_levels": ["low", "high"], "tools": true})
    );
    assert_eq!((rows[2]["label"].as_str(), rows[2]["state"].as_str(), rows[2].get("context_length")), (Some("plain"), Some("unknown"), None), "its name, never the upstream's");
    assert_eq!((rows[3]["kind"].as_str(), rows[3]["state"].as_str(), rows[3]["external"].as_bool(), rows[3]["context_length"].as_u64()), (Some("bundle"), Some("down"), Some(true), Some(4096)));
    let text = answer.to_string();
    for upstream in ["upstream-gemma-zz", "upstream-plain-zz", "gpt-x", "nomodel", "\"ocr\""] {
        assert!(!text.contains(upstream), "{upstream} is in the answer: {text}");
    }
    assert!(api.lock().contains(&("/v1/models".to_string(), "sk-external-key".to_string())), "the round asked the external API with its own key: {:?}", api.lock());
    // What was heard of the external API is believed for `stale_seconds`, then not known.
    env.state.turns.liveness.age(Duration::from_secs(45));
    let answer = asked(&env, &token).await;
    assert_eq!((answer["connections"][0]["state"].as_str(), answer["rows"][0]["state"].as_str()), (Some("unknown"), Some("unknown")), "{answer}");
    assert!(answer["connections"][0].get("checked_at").is_none());

    // An external API that does not answer is down, and so are its models.
    let away = Env::configured(&format!("{}{}", Env::router_config(&base), cloud_config(&dir, "http://127.0.0.1:9/v1")));
    let token = away.bound_token("app", r#"{"connections": ["cloud"], "rate_per_minute": 100000}"#, BOUND).await;
    let answer = asked(&away, &token).await;
    assert_eq!((answer["connections"][0]["state"].as_str(), answer["rows"][0]["state"].as_str()), (Some("down"), Some("down")));
    assert!(answer.get("router").is_none(), "a token that cannot use AI-Router is told nothing of it: {answer}");
    let _ = std::fs::remove_dir_all(dir);
}

// ------------------------------------------------------------------ the limits

/// The token's limits are its policy's and the machine's; a short token's are its
/// narrowing's, with whom it is for and when it ends, and nothing of the token it
/// stands on (its id, its name) nor of its signature.
#[tokio::test]
async fn the_limits_are_the_tokens_and_a_short_tokens_its_own() {
    let (base, _fake) = router(vec![]).await;
    let env = Env::with_router(&base);
    let policy = r#"{"connections": ["router"], "concurrency": 6, "concurrency_per_user": 3, "rate_per_minute": 120, "files_bytes": 1000, "files_bytes_per_user": 400, "files_ttl_seconds": 600, "session_tokens_per_user": 5, "skip_confirmation": true}"#;
    let app = env.bound_token("limits-app", policy, BOUND).await;
    let answer = asked(&env, &app).await;
    let record = crate::tokens::list(&env.db).unwrap().into_iter().find(|token| token.name == "limits-app").unwrap();
    assert_eq!(
        answer["token"],
        json!({"id": record.id, "name": "limits-app", "rate_per_minute": 120, "concurrency": 6, "concurrency_per_user": 3, "files_bytes": 1000, "files_bytes_per_user": 400, "files_ttl_seconds": 600, "max_file_bytes": 512u64 << 20, "session_tokens_per_user": 5, "skip_confirmation": true})
    );
    assert_eq!(answer["server"], json!({"name": "ai-chat", "version": env!("CARGO_PKG_VERSION")}));
    assert!(answer.get("short").is_none());

    let made = env.post_json(&app, "/v1/session-tokens", &[], json!({"end_user": "さくら", "narrow": {"files_bytes": 100, "concurrency_per_user": 1}})).await.json();
    let short_token = made["token"].as_str().unwrap();
    let answer = asked(&env, short_token).await;
    assert_eq!(answer["short"], json!({"end_user": "さくら", "expires_at": made["expires_at"]}));
    assert_eq!(
        answer["token"],
        json!({"rate_per_minute": 120, "concurrency": 6, "concurrency_per_user": 1, "files_bytes": 1000, "files_bytes_per_user": 100, "files_ttl_seconds": 600, "max_file_bytes": 512u64 << 20, "skip_confirmation": false}),
        "the narrowing's, and nothing of the token it stands on"
    );
    let text = answer.to_string();
    for secret in [record.id.as_str(), "limits-app", "aics_", made["id"].as_str().unwrap(), short_token.split('.').nth(2).unwrap()] {
        assert!(!text.contains(secret), "{secret} is in a short token's answer: {text}");
    }
    // A short token answers for its own end user alone.
    let other = env.send(short_token, "GET", "/v1/capabilities", &[("x-ai-end-user", "bob")], None, Vec::new()).await;
    assert_eq!((other.status, other.code().as_str()), (StatusCode::FORBIDDEN, "end_user_mismatch"));
}

// ------------------------------------------------------------------ the round

/// What a turn and the capabilities read of AI-Router is what the round heard,
/// and neither asks it: before the round, AI-Router is not known (no tool of its
/// services, no row of it, a turn on it refused for now once it waited); once
/// heard, they read it however often they are asked; when AI-Router goes silent,
/// what it said is believed for `stale_seconds`, and then AI-Router is not known
/// again. A binding no request has read is not asked at all.
#[tokio::test]
async fn a_request_reads_what_the_round_heard_and_asks_nothing() {
    let (base, fake) = router(vec![said("a"), said("b")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    let token = env.unheard_token("app", MEDIA, BOUND);
    env.unheard_token("unused", MEDIA, OTHER_BOUND);

    let answer = asked(&env, &token).await;
    assert_eq!(answer["router"], json!({"state": "unknown"}));
    assert_eq!(answer["connections"][0]["state"], "unknown");
    assert!(ids(&answer).is_empty(), "no row of an AI-Router not heard: {answer}");
    assert!(answer["services"].as_array().unwrap().iter().all(|service| service["state"] == "unknown"), "{answer}");
    let offered = names(&answer);
    assert!(ROUTER_TOOLS.iter().all(|name| !offered.contains(&name.to_string())), "not heard, not offered: {offered:?}");
    assert!(offered.contains(&"ffmpeg_convert".to_string()), "the machine's own are: {offered:?}");
    let refused = env.post_json(&token, "/v1/turns", &[], json!({"model": "row", "input": {"text": "x"}})).await;
    assert_eq!((refused.status, refused.code().as_str(), refused.header("retry-after").as_deref()), (StatusCode::SERVICE_UNAVAILABLE, "router_unavailable", Some("1")), "no round ran: the wait was in vain");
    assert!(fake.keys.lock().is_empty(), "no request asked AI-Router: {:?}", fake.keys.lock());

    env.hear().await;
    assert_eq!(fake.keys.lock().clone(), [("/v1/capabilities".to_string(), BOUND.to_string())], "the binding a request read, and not the one nobody uses");
    let answer = asked(&env, &token).await;
    assert_eq!(answer["router"]["state"], "up");
    let heard_at = answer["router"]["checked_at"].as_i64().expect("when it was heard");
    assert!(ROUTER_TOOLS.iter().all(|name| names(&answer).contains(&name.to_string())), "{:?}", names(&answer));
    for _ in 0..3 {
        asked(&env, &token).await;
    }
    let (status, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    assert_eq!((status, end_of(&events)["status"].as_str()), (StatusCode::OK, Some("done")));
    assert_eq!(heard_count(&fake), 1, "the capabilities and the turn read what was heard: {:?}", fake.keys.lock());

    // Silent: what it said holds for a while, then AI-Router is not known.
    fake.silent.store(true, Ordering::SeqCst);
    env.hear().await;
    assert_eq!(asked(&env, &token).await["router"]["state"], "up", "one round unanswered takes nothing away");
    env.state.turns.liveness.age(Duration::from_secs(45));
    let answer = asked(&env, &token).await;
    assert_eq!(answer["router"], json!({"state": "unknown", "checked_at": heard_at}), "stale: it last answered then");
    assert!(ids(&answer).is_empty() && ROUTER_TOOLS.iter().all(|name| !names(&answer).contains(&name.to_string())), "{answer}");
    let stale = env.post_json(&token, "/v1/turns", &[], json!({"model": "row", "input": {"text": "x"}})).await;
    assert_eq!((stale.code().as_str(), stale.header("retry-after").as_deref()), ("router_unavailable", Some("5")));
    fake.silent.store(false, Ordering::SeqCst);
    env.hear().await;
    assert_eq!(asked(&env, &token).await["router"]["state"], "up", "heard again");
}

/// A binding AI-Router refused is left out of the rounds, and asked again only
/// when a request reads it after its wait, which doubles at each refusal; a
/// binding no live token has any more is not asked.
#[tokio::test]
async fn a_refused_binding_is_asked_again_only_when_read_after_its_wait() {
    let (base, fake) = router(vec![]).await;
    let env = Env::with_router(&base);
    let refused = env.bound_token("refused", POLICY, "air_revoked").await;
    let asked_with = |key: &str| fake.keys.lock().iter().filter(|(_, sent)| sent == key).count();
    assert_eq!(asked(&env, &refused).await["router"], json!({"state": "refused"}));
    env.hear().await;
    assert_eq!(asked_with("air_revoked"), 1, "left out of the round meanwhile, though read");
    env.state.turns.liveness.age(crate::liveness::REFUSED_BINDING_REMEMBERED);
    env.hear().await;
    assert_eq!(asked_with("air_revoked"), 1, "after its wait, not asked until a request reads it");
    asked(&env, &refused).await;
    env.hear().await;
    assert_eq!(asked_with("air_revoked"), 2, "read after its wait: asked again");
    env.state.turns.liveness.age(crate::liveness::REFUSED_BINDING_REMEMBERED);
    asked(&env, &refused).await;
    env.hear().await;
    assert_eq!(asked_with("air_revoked"), 2, "refused twice: its wait doubled");
    env.state.turns.liveness.age(crate::liveness::REFUSED_BINDING_REMEMBERED);
    asked(&env, &refused).await;
    env.hear().await;
    assert_eq!(asked_with("air_revoked"), 3);

    let app = env.bound_token("app", POLICY, BOUND).await;
    assert_eq!(asked_with(BOUND), 1);
    crate::tokens::revoke(&env.db, "app").unwrap();
    env.hear().await;
    assert_eq!(asked_with(BOUND), 1, "no live token is bound to it");
    assert_eq!(env.get(&app, "/v1/capabilities").await.status, StatusCode::UNAUTHORIZED);
}

/// An AI-Router that stops answering an address past 30 refused tokens in a
/// minute (`limits::AUTH_FAILURES_PER_MINUTE` of its router, RS-13), and what it
/// answered, by key: refused (401), throttled (429) or heard (200).
async fn throttling_router() -> (String, Arc<Mutex<Vec<(String, u16)>>>) {
    let log: Arc<Mutex<Vec<(String, u16)>>> = Arc::default();
    let refused = Arc::new(AtomicUsize::new(0));
    let kept = log.clone();
    let app = axum::Router::new().route(
        "/v1/capabilities",
        axum::routing::get(move |headers: HeaderMap| {
            let (kept, refused) = (kept.clone(), refused.clone());
            async move {
                let key = key_of(&headers);
                if refused.load(Ordering::SeqCst) >= 30 {
                    kept.lock().push((key, 429));
                    return (StatusCode::TOO_MANY_REQUESTS, axum::Json(json!({"type": "error", "error": {"type": "rate_limit_error", "code": "auth_throttled", "message": "auth_throttled"}}))).into_response();
                }
                if key != BOUND {
                    refused.fetch_add(1, Ordering::SeqCst);
                    kept.lock().push((key, 401));
                    return FakeRouter::refused();
                }
                kept.lock().push((key, 200));
                axum::Json(capabilities()).into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}"), log)
}

/// One app's refused AI-Router token does not stop the others' (RS-13): with 40
/// refused bindings that their apps keep using, the rounds draw no more than
/// `REFUSALS_PER_MINUTE` refusals in any minute, the binding that answers is heard
/// at every round, and one bound again to a token AI-Router takes is heard again.
#[tokio::test]
async fn refused_bindings_stay_far_below_ai_routers_throttle() {
    let (base, log) = throttling_router().await;
    let env = Env::with_router(&base);
    let good = env.bound_token("good", POLICY, BOUND).await;
    let dead: Vec<String> = (0..40).map(|at| env.unheard_token(&format!("dead-{at}"), POLICY, &format!("air_dead-{at}"))).collect();
    let refusals = || log.lock().iter().filter(|(_, status)| *status == 401).count();
    let mut minute_started = 0;
    // Four rounds a minute (15 s each, the default), for three minutes.
    for round in 0..12 {
        for token in &dead {
            asked(&env, token).await;
        }
        env.hear().await;
        assert_eq!(asked(&env, &good).await["router"]["state"], "up", "round {round}: the binding that answers is heard");
        if round % 4 == 3 {
            let in_the_minute = refusals() - minute_started;
            assert!(in_the_minute <= crate::liveness::REFUSALS_PER_MINUTE, "round {round}: {in_the_minute} refusals in a minute");
            minute_started = refusals();
        }
        env.state.turns.liveness.age(Duration::from_secs(15));
    }
    assert!(!log.lock().iter().any(|(_, status)| *status == 429), "AI-Router never stopped answering the chat server");
    assert!(refusals() >= 6, "the refused ones are asked again, a few at a time: {}", refusals());

    crate::tokens::set_router_token(&env.db, "dead-7", crate::tokens::RouterToken::parse(BOUND).unwrap()).unwrap();
    assert_eq!(asked(&env, &dead[7]).await["router"]["state"], "up", "bound again to one AI-Router takes, it reads that one");
}

/// A round asks each binding in its turn: no more than `MAX_BINDINGS`, the
/// longest unasked first, so every one is heard by the next rounds; a few at once;
/// none for a token whose turns cannot use AI-Router; and no question that would
/// end past half of `stale_seconds` (the rest wait for the next round).
#[tokio::test]
async fn a_round_takes_every_binding_in_its_turn_and_keeps_to_its_time() {
    let (base, fake) = router(vec![]).await;
    let env = Env::with_router(&base);
    let keys: Vec<String> = (0..crate::liveness::MAX_BINDINGS + 1).map(|at| format!("air_ok-{at}")).collect();
    for (at, key) in keys.iter().enumerate() {
        env.unheard_token(&format!("app-{at}"), POLICY, key);
        env.state.turns.liveness.router(&crate::tokens::RouterToken::parse(key).unwrap());
    }
    let external = env.unheard_token("external-only", r#"{"tools": {"providers": {"builtin:agent": true}}}"#, "air_never-asked");
    asked(&env, &external).await;
    env.hear().await;
    assert_eq!(heard_count(&fake), crate::liveness::MAX_BINDINGS, "so many at most");
    env.hear().await;
    let heard = |key: &str| matches!(env.state.turns.liveness.router(&crate::tokens::RouterToken::parse(key).unwrap()), crate::liveness::RouterNow::Heard { .. });
    assert!(keys.iter().all(|key| heard(key)), "the one left out is asked first by the next round");
    assert!(!fake.keys.lock().iter().any(|(_, key)| key == "air_never-asked"), "its turns cannot use AI-Router");
    let most = fake.capabilities_most.load(Ordering::SeqCst);
    assert!((2..=crate::liveness::REFUSALS_PER_MINUTE).contains(&most), "a few at once, no more than the refusals they may draw: {most}");

    // A slow AI-Router: half of `stale_seconds` (3 s) bounds a round.
    let (base, fake) = router(vec![]).await;
    *fake.capabilities_delay.lock() = Duration::from_millis(1000);
    let env = Env::configured(&format!("[router]\nurl = \"{base}\"\npoll_seconds = 1\nstale_seconds = 6\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n"));
    let keys: Vec<String> = (0..9).map(|at| format!("air_ok-{at}")).collect();
    for (at, key) in keys.iter().enumerate() {
        env.unheard_token(&format!("app-{at}"), POLICY, key);
        env.state.turns.liveness.router(&crate::tokens::RouterToken::parse(key).unwrap());
    }
    for _ in 0..6 {
        let started = std::time::Instant::now();
        env.hear().await;
        assert!(started.elapsed() < Duration::from_millis(3500), "a round took {:?}", started.elapsed());
    }
    let heard = |key: &str| matches!(env.state.turns.liveness.router(&crate::tokens::RouterToken::parse(key).unwrap()), crate::liveness::RouterNow::Heard { .. });
    assert!(keys.iter().all(|key| heard(key)), "every one in its turn");
}

/// A turn of a binding no round has asked yet waits for the round it woke, a
/// moment at most and before it takes a place among the running turns; one that
/// waited in vain is refused for now and not counted in its token's minute; a
/// request given up while it waits starts nothing.
#[tokio::test]
async fn a_turn_waits_a_moment_for_a_binding_no_round_has_asked() {
    let (base, fake) = router(vec![said("待ちました"), said("二つ目")]).await;
    *fake.capabilities_delay.lock() = Duration::from_millis(300);
    let env = Env::configured(&format!("[router]\nurl = \"{base}\"\npoll_seconds = 3600\nstale_seconds = 7200\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n"));
    let round = tokio::spawn(crate::liveness::Liveness::run(env.state.turns.clone(), env.db.clone()));
    tokio::time::sleep(Duration::from_millis(200)).await;
    let turn = json!({"model": "row", "input": {"text": "x"}});
    let one_a_minute = r#"{"connections": ["router"], "rate_per_minute": 1}"#;

    let token = env.unheard_token("app", one_a_minute, BOUND);
    let started = std::time::Instant::now();
    let (status, events, _) = follow(&env, &token, "/v1/turns", turn.clone(), no_reply()).await;
    assert_eq!((status, end_of(&events)["answer"].as_str()), (StatusCode::OK, Some("待ちました")), "it waited for the round it woke");
    assert!(started.elapsed() < crate::liveness::FIRST_ANSWER_WAIT + Duration::from_millis(500), "{:?}", started.elapsed());

    // AI-Router slower than the wait: refused for now, before any place is taken.
    *fake.capabilities_delay.lock() = Duration::from_millis(2600);
    let slow = env.unheard_token("slow", one_a_minute, OTHER_BOUND);
    let (app, body) = (env.app.clone(), turn.to_string());
    let request = Request::builder().method("POST").uri("/v1/turns").header("authorization", format!("Bearer {slow}")).header("content-type", "application/json").body(Body::from(body)).unwrap();
    let started = std::time::Instant::now();
    let waiting = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(env.state.turns.running(), 0, "it waits before it takes a place");
    let answer = waiting.await.unwrap();
    let waited = started.elapsed();
    assert_eq!((answer.status(), answer.headers().get("retry-after").and_then(|value| value.to_str().ok())), (StatusCode::SERVICE_UNAVAILABLE, Some("1")));
    assert!(waited >= Duration::from_millis(1900) && waited < Duration::from_millis(2600), "it waited the moment and no more: {waited:?}");
    while asked(&env, &slow).await["router"]["state"] != "up" {
        assert!(started.elapsed() < Duration::from_secs(10), "the round heard it");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (status, _, _) = follow(&env, &slow, "/v1/turns", turn.clone(), no_reply()).await;
    assert_eq!(status, StatusCode::OK, "the refusal was not counted in its minute of one");

    // A request given up while it waits starts nothing.
    let gone = env.unheard_token("gone", one_a_minute, "air_ok-gone");
    let asked_before = fake.seen.lock().len();
    let (app, body) = (env.app.clone(), turn.to_string());
    let request = Request::builder().method("POST").uri("/v1/turns").header("authorization", format!("Bearer {gone}")).header("content-type", "application/json").body(Body::from(body)).unwrap();
    let waiting = tokio::spawn(async move { app.oneshot(request).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(400)).await;
    waiting.abort();
    let started = std::time::Instant::now();
    while asked(&env, &gone).await["router"]["state"] != "up" {
        assert!(started.elapsed() < Duration::from_secs(10), "the round heard it");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!((env.state.turns.running(), fake.seen.lock().len()), (0, asked_before), "no turn started");
    round.abort();
}

/// What the server logs, kept for the tests that read it.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Kept {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The rounds say in the log, once and again only when it changes, that bindings
/// they ask have not been heard for a minute since they were first asked (an
/// AI-Router down from the start shows nothing else); and nothing of a token, an
/// address or a fingerprint.
#[tokio::test(flavor = "current_thread")]
async fn the_rounds_say_what_changed_and_nothing_of_a_token() {
    let kept = Kept::default();
    let writer = kept.clone();
    let subscriber = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(move || writer.clone()).finish();
    let _logging = tracing::subscriber::set_default(subscriber);
    let env = Env::with_router("http://127.0.0.1:9");
    env.bound_token("app", POLICY, "air_away-key").await;
    env.hear().await;
    let said = || String::from_utf8_lossy(&kept.0.lock()).matches("has not answered the rounds").count();
    assert_eq!(said(), 0, "not a minute yet");
    env.state.turns.liveness.age(Duration::from_secs(61));
    for _ in 0..3 {
        env.hear().await;
    }
    assert_eq!(said(), 1, "said once, when it changed");
    // The server's own lines (the HTTP client's tracing says where it connects).
    let log: String = String::from_utf8_lossy(&kept.0.lock()).lines().filter(|line| line.contains(" ai_chat_server::")).collect::<Vec<_>>().join("\n");
    assert!(log.contains("did not answer the round"), "the failures were logged: {log}");
    let print = crate::liveness::fingerprint(&crate::tokens::RouterToken::parse("air_away-key").unwrap());
    for secret in ["air_away-key", "127.0.0.1", print.as_str()] {
        assert!(!log.contains(secret), "the log holds {secret:?}:\n{log}");
    }
}

/// The round runs by itself, and a request that finds a binding it never heard
/// wakes it: the binding is heard within a moment, not at the next round.
#[tokio::test]
async fn a_binding_never_heard_wakes_the_round() {
    let (base, fake) = router(vec![]).await;
    let env = Env::configured(&format!("[router]\nurl = \"{base}\"\npoll_seconds = 3600\nstale_seconds = 7200\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n"));
    let round = tokio::spawn(crate::liveness::Liveness::run(env.state.turns.clone(), env.db.clone()));
    tokio::time::sleep(Duration::from_millis(200)).await;
    let token = env.unheard_token("app", POLICY, BOUND);
    assert_eq!(asked(&env, &token).await["router"]["state"], "unknown");
    let started = std::time::Instant::now();
    while asked(&env, &token).await["router"]["state"] != "up" {
        assert!(started.elapsed() < Duration::from_secs(10), "the round was not woken");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(heard_count(&fake) >= 1);
    round.abort();
}

/// An external API whose models' route answers and whose route of a model's
/// facts hangs (`/v1/models/{id}` of Anthropic's form): what the server says
/// of each model is never heard, each within its time.
async fn hanging_external() -> String {
    let app = axum::Router::new().route("/v1/models", axum::routing::get(|| async { axum::Json(json!({"data": [{"id": "m0"}]})) })).fallback(|| async {
        tokio::time::sleep(Duration::from_secs(60)).await;
        StatusCode::NOT_FOUND
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

/// A slow external API holds up neither AI-Router's round (its own, apart: what
/// AI-Router said stays fresh) nor itself past its time (its models are asked at
/// once).
#[tokio::test]
async fn a_slow_external_api_does_not_hold_ai_router_back() {
    use std::os::unix::fs::PermissionsExt;
    let (base, _fake) = router(vec![]).await;
    let api = hanging_external().await;
    let dir = crate::db::test_dir();
    let key = dir.join("cloud.key");
    std::fs::write(&key, "sk-external-key\n").unwrap();
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mut cloud = format!("[[connections]]\nname = \"cloud\"\nkind = \"anthropic\"\nurl = \"{api}\"\napi_key_file = \"{}\"\n", key.display());
    for at in 0..3 {
        cloud.push_str(&format!("[[connections.models]]\nid = \"m{at}\"\nmodel = \"m{at}\"\n"));
    }
    let config = format!("[router]\nurl = \"{base}\"\npoll_seconds = 1\nstale_seconds = 3\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n{cloud}");
    let policy = r#"{"connections": ["router", "cloud"], "rate_per_minute": 100000}"#;

    // The server's rounds: what AI-Router said stays fresh while the external API's
    // round waits on the facts of its models (5 s each; a second they are remembered).
    let env = Env::configured(&config);
    let token = env.unheard_token("app", policy, BOUND);
    let round = tokio::spawn(crate::liveness::Liveness::run(env.state.turns.clone(), env.db.clone()));
    let started = std::time::Instant::now();
    while asked(&env, &token).await["router"]["state"] != "up" {
        assert!(started.elapsed() < Duration::from_secs(5), "heard");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(7) {
        assert_eq!(asked(&env, &token).await["router"]["state"], "up", "at {:?}, while the external API's round waits", started.elapsed());
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    round.abort();

    // The external API's round alone, on a machine that has not asked it yet: its
    // models at once, within the connection's time.
    let env = Env::configured(&config);
    env.unheard_token("app", policy, BOUND);
    let started = std::time::Instant::now();
    env.state.turns.liveness.round_externals(&env.state.turns, &env.db).await;
    assert!(started.elapsed() < Duration::from_millis(8500), "the models at once, within the connection's time: {:?}", started.elapsed());
    assert_eq!(env.state.turns.liveness.external("cloud").map(|heard| heard.state), Some(crate::liveness::ExternalState::Up));
    let _ = std::fs::remove_dir_all(dir);
}

// ------------------------------------------------------------------ one token's

/// What the round heard is the binding's: two chat tokens bound to two AI-Router
/// tokens see each what its own may use, two bound to one share it. An answer
/// carries nothing of the machine (AI-Router's address, an external API's, the
/// keys, the fingerprint the round keeps a binding by) nor of another token.
#[tokio::test]
async fn one_tokens_answer_is_its_own_and_says_no_address_or_key() {
    let (base, fake) = router(vec![]).await;
    fake.set_capabilities(media_capabilities());
    let mut others = media_capabilities();
    others["services"][4]["state"] = json!("unavailable");
    others["rows"].as_array_mut().unwrap().push(json!({"id": "their-own", "service": "ollama", "kind": "llm", "state": "up", "external": false, "model": "x"}));
    fake.capabilities_of.lock().insert(OTHER_BOUND.to_string(), others);
    let (api_base, _) = external_api(vec![]).await;
    let dir = crate::db::test_dir();
    let env = Env::configured(&format!("{}{}", Env::router_config(&base), cloud_config(&dir, &api_base)));
    let policy = MEDIA.replace(r#"["router"]"#, r#"["router", "cloud"]"#);
    let first = env.bound_token("first", &policy, BOUND).await;
    let second = env.bound_token("second", &policy, OTHER_BOUND).await;
    let third = env.bound_token("third", &policy, BOUND).await;

    let (one, two, three) = (asked(&env, &first).await, asked(&env, &second).await, asked(&env, &third).await);
    assert!(names(&one).contains(&"generate_image".to_string()) && !names(&two).contains(&"generate_image".to_string()), "each binding's own");
    assert_eq!(service(&two, "image-gen")["state"], "unavailable");
    assert!(ids(&two).contains(&"router/their-own".to_string()) && !ids(&one).contains(&"router/their-own".to_string()));
    assert_eq!((names(&one), ids(&one)), (names(&three), ids(&three)), "one AI-Router token, one answer");
    let before = heard_count(&fake);
    env.hear().await;
    assert_eq!(heard_count(&fake) - before, 2, "a round asks a binding once, whoever shares it");

    let print = crate::liveness::fingerprint(&crate::tokens::RouterToken::parse(BOUND).unwrap());
    for answer in [&one, &two] {
        let text = answer.to_string();
        for leak in [base.as_str(), api_base.as_str(), "127.0.0.1", "http://", BOUND, OTHER_BOUND, "sk-external-key", print.as_str(), "url", "api_key", "\"second\"", "\"third\""] {
            if leak == "\"second\"" && answer == &two {
                continue;
            }
            assert!(!text.contains(leak), "{leak} is in the answer: {text}");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}
