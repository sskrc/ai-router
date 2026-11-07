use super::*;
use crate::testing::Env;
use serde_json::json;

const PARENT: &str = r#"{"models": ["*"], "services": ["llm", "ocr", "whisper"], "max_class": "interactive", "files_bytes": 1048576, "rate_per_minute": 1000, "mcp_servers": ["docs"], "tools": {"providers": {"builtin:web": true, "builtin:agent": true}}}"#;

fn rows() -> serde_json::Value {
    json!([{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}, {"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"}])
}

async fn mint(env: &Env, token: &str, body: serde_json::Value) -> (axum::http::StatusCode, serde_json::Value) {
    let answer = env.post_json(token, "/v1/session-tokens", &[], body).await;
    (answer.status, answer.json())
}

/// A short token is for one user, is as narrow as it was made, and what the
/// token has is its ceiling.
#[tokio::test]
async fn a_short_token_is_narrower_than_the_token_and_never_wider() {
    let env = Env::new(rows());
    let token = env.token("app", PARENT);
    let (status, made) = mint(&env, &token, json!({"end_user": "alice", "ttl_seconds": 600, "narrow": {"models": ["local"], "services": ["llm"], "tools": ["builtin:agent"], "files_bytes": 1024, "rate_per_minute": 5}})).await;
    assert_eq!(status, axum::http::StatusCode::OK, "{made}");
    let short = made["token"].as_str().unwrap();
    assert!(short.starts_with("airs_"));

    let caps = env.get(short, "/v1/capabilities").await.json();
    assert_eq!(caps["rows"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>(), ["local"], "{caps}");
    assert_eq!(caps["tools"]["providers"]["builtin:agent"], true);
    assert_eq!(caps["tools"]["providers"]["builtin:web"], false, "narrowed out");
    assert_eq!(caps["mcp_servers"], json!(["docs"]), "what it did not narrow is the token's");

    // The token cannot be made to give more than it has.
    for (field, narrow) in [
        ("services", json!({"services": ["music"]})),
        ("files_bytes", json!({"files_bytes": 2000000})),
        ("tools", json!({"tools": ["builtin:code"]})),
        ("mcp_servers", json!({"mcp_servers": ["other"]})),
        ("rate", json!({"rate_per_minute": 100000})),
    ] {
        let (status, body) = mint(&env, &token, json!({"end_user": "alice", "narrow": narrow})).await;
        assert_eq!((status.as_u16(), body["error"]["code"].as_str()), (400, Some("narrowing_widens")), "{field}: {body}");
    }
    // A token that may not be more urgent than `user_job` cannot give more.
    let slow = env.token("slow", r#"{"models": ["*"], "services": ["llm"], "max_class": "user_job"}"#);
    assert_eq!(mint(&env, &slow, json!({"end_user": "a", "narrow": {"max_class": "interactive"}})).await.0.as_u16(), 400);
    assert_eq!(mint(&env, &slow, json!({"end_user": "a", "narrow": {"max_class": "batch"}})).await.0.as_u16(), 200, "less urgent is narrower");
    // A token with a model list cannot be given models outside it.
    let listed = env.token("listed", r#"{"models": ["local"], "services": ["llm"]}"#);
    assert_eq!(mint(&env, &listed, json!({"end_user": "a", "narrow": {"models": ["ocr"]}})).await.0.as_u16(), 400);
}

/// A short token is not another token's, not a made-up one's, not an old one's,
/// and it falls with the token it stands on.
#[tokio::test]
async fn a_short_token_is_checked_every_time() {
    let env = Env::new(rows());
    let token = env.token("app", PARENT);
    let (_, made) = mint(&env, &token, json!({"end_user": "alice"})).await;
    let short = made["token"].as_str().unwrap().to_string();
    assert_eq!(env.get(&short, "/v1/capabilities").await.status.as_u16(), 200);

    // A signature that is not the router's: changed claims, changed signature, a
    // key of another router.
    let (payload, signature) = short.strip_prefix("airs_").unwrap().split_once('.').unwrap();
    let forged = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json!({"t": "x", "u": "mallory", "e": 9999999999i64})).unwrap());
    assert_eq!(env.get(&format!("airs_{forged}.{signature}"), "/v1/capabilities").await.status.as_u16(), 401);
    assert_eq!(env.get(&format!("airs_{payload}.{}A", signature), "/v1/capabilities").await.status.as_u16(), 401);
    let other = Env::new(rows());
    assert_eq!(other.get(&short, "/v1/capabilities").await.status.as_u16(), 401, "signed by another router's key");

    // Out of time.
    let key = env.db.session_key().unwrap();
    let old = issue(&key, &Claims { t: tokens::list(&env.db).unwrap()[0].id.clone(), u: "alice".into(), e: 1, n: Narrowing::default(), g: 0 });
    assert_eq!(env.get(&old, "/v1/capabilities").await.status.as_u16(), 401);

    // A short token does not make a short token, and the token's own answer is
    // not asked of it.
    let (status, body) = mint(&env, &short, json!({"end_user": "bob"})).await;
    assert_eq!((status.as_u16(), body["error"]["code"].as_str()), (403, Some("session_token_not_allowed")));

    // It falls with the token.
    tokens::revoke(&env.db, "app").unwrap();
    assert_eq!(env.get(&short, "/v1/capabilities").await.status.as_u16(), 401);
}

/// A new key ends every short token at once (RS-9): the one made before the rotation is refused, one made
/// after it works, the token the old one stood on is untouched, and the answer of the admin's way carries
/// the generation. Only an admin token may rotate.
#[tokio::test]
async fn a_new_key_ends_every_short_token_made_before() {
    let env = Env::new(rows());
    let token = env.token("app", PARENT);
    let admin = env.token("admin", r#"{"admin": true}"#);
    let before = mint(&env, &token, json!({"end_user": "alice"})).await.1["token"].as_str().unwrap().to_string();
    assert_eq!(env.get(&before, "/v1/capabilities").await.status.as_u16(), 200);
    assert_eq!(env.post_json(&token, "/admin/session-key/rotate", &[], json!({})).await.status.as_u16(), 403, "an app's token cannot rotate it");
    let rotated = env.post_json(&admin, "/admin/session-key/rotate", &[], json!({})).await;
    assert_eq!((rotated.status.as_u16(), rotated.json()["generation"].as_u64()), (200, Some(1)));
    assert_eq!(env.get(&before, "/v1/capabilities").await.status.as_u16(), 401, "made under the key that was replaced");
    assert_eq!(env.get(&token, "/v1/capabilities").await.status.as_u16(), 200, "the token it stood on is as it was");
    let after = mint(&env, &token, json!({"end_user": "alice"})).await.1["token"].as_str().unwrap().to_string();
    assert_eq!(env.get(&after, "/v1/capabilities").await.status.as_u16(), 200);
    // The key alone is not what is checked: the generation in the claims is too (the same key with the old generation).
    let (generation, key) = env.db.session_signing().unwrap();
    assert_eq!(generation, 1);
    let stale = issue(&key, &Claims { t: tokens::list(&env.db).unwrap().iter().find(|t| t.name == "app").unwrap().id.clone(), u: "alice".into(), e: 9_999_999_999, n: Narrowing::default(), g: 0 });
    assert_eq!(env.get(&stale, "/v1/capabilities").await.status.as_u16(), 401);
    assert_eq!(env.db.rotate_session_key().unwrap(), 2);
}

/// One end user cannot have more short tokens that have not ended than the token's policy says, and
/// another user is not held back by it (RS-9).
#[tokio::test]
async fn one_user_cannot_hold_more_short_tokens_than_the_policy_says() {
    let env = Env::new(rows());
    let token = env.token("app", &PARENT.replace("\"files_bytes\"", "\"session_tokens_per_user\": 2, \"files_bytes\""));
    for _ in 0..2 {
        assert_eq!(mint(&env, &token, json!({"end_user": "alice"})).await.0.as_u16(), 200);
    }
    let (status, body) = mint(&env, &token, json!({"end_user": "alice"})).await;
    assert_eq!((status.as_u16(), body["error"]["code"].as_str()), (429, Some("too_many_session_tokens")));
    assert_eq!(mint(&env, &token, json!({"end_user": "bob"})).await.0.as_u16(), 200, "another user");
    // The default is room to spare.
    assert_eq!(crate::policy::Policy::default().session_tokens_per_user, 32);
    assert!(crate::policy::Policy::parse(r#"{"session_tokens_per_user": 0}"#).is_err());
}

/// What is asked for is checked: who it is for, how long, and its shape.
#[tokio::test]
async fn what_is_asked_for_is_checked() {
    let env = Env::new(rows());
    let token = env.token("app", PARENT);
    for (body, code) in [
        (json!({"end_user": ""}), "invalid_end_user"),
        (json!({"end_user": "a\u{0}b"}), "invalid_end_user"),
        (json!({"end_user": "x".repeat(crate::tokens::MAX_END_USER_CHARS + 1)}), "invalid_end_user"),
        (json!({"end_user": "alice", "ttl_seconds": 0}), "invalid_ttl"),
        (json!({"end_user": "alice", "ttl_seconds": 999999}), "invalid_ttl"),
        (json!({"end_user": "alice", "extra": 1}), "invalid_session_token_request"),
        (json!({"ttl_seconds": 60}), "invalid_session_token_request"),
    ] {
        let (status, answer) = mint(&env, &token, body.clone()).await;
        assert_eq!((status.as_u16(), answer["error"]["code"].as_str()), (400, Some(code)), "{body}");
    }
    // The one rule of a name (`tokens::end_user_name`): trimmed, and a `/` is taken.
    let (status, answer) = mint(&env, &token, json!({"end_user": " team/alice "})).await;
    assert_eq!((status.as_u16(), answer["end_user"].as_str()), (200, Some("team/alice")));
}

/// Two users of one app do not read each other's files, nor the app's own.
#[tokio::test]
async fn the_files_of_a_short_token_are_its_users() {
    let env = Env::new(rows());
    let token = env.token("app", &PARENT.replace("\"files_bytes\": 1048576", "\"files_bytes\": 1048576, \"files_ttl_seconds\": 3600"));
    let alice = mint(&env, &token, json!({"end_user": "alice"})).await.1["token"].as_str().unwrap().to_string();
    let bob = mint(&env, &token, json!({"end_user": "bob"})).await.1["token"].as_str().unwrap().to_string();
    let png: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
    let id = env.upload(&alice, "a.png", png).await;
    assert_eq!(env.get(&alice, &format!("/v1/files/{id}")).await.status.as_u16(), 200);
    assert_eq!(env.get(&bob, &format!("/v1/files/{id}")).await.status.as_u16(), 404, "another user of the same app");
    assert_eq!(env.get(&token, &format!("/v1/files/{id}")).await.status.as_u16(), 404, "the app's own are not its users'");
}
