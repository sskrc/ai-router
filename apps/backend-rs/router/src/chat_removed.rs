//! What AI-Router no longer is: the chat's host (chat-product-split-2026-11-07.md
//! A1). The turn API, the short tokens, the chat's `[turns]` and `[harness]`, the
//! chat's fields of a token's policy and the `tools` of the capabilities left with the
//! chat, which is the app's own since 2026-11-20 (the chat server that first took
//! them is retired); AI-Router is the compatible API, the windows, the
//! jobs, the embeddings, the AI services and the GPU's order.
//!
//! Each test says that one of them is gone, and that its absence is an answer and
//! not a silence: a request for it is `404`, and a file or a token that still names
//! it is refused, never read past (nothing here carries an old name along).

use crate::config::Config;
use crate::policy::Policy;
use crate::testing::Env;
use axum::http::StatusCode;
use serde_json::json;

const APP: &str = r#"{"models": ["*"], "services": ["llm"]}"#;
const ADMIN: &str = r#"{"admin": true}"#;

fn env() -> Env {
    Env::new(json!([{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}]))
}

/// The turn API's five routes answer as a path the router does not have: `404
/// not_found`, for a token that is the app's own.
#[tokio::test]
async fn the_turn_api_is_not_there() {
    let env = env();
    let token = env.token("app", APP);
    for (method, path) in [("POST", "/v1/turns"), ("GET", "/v1/turns/turn_1/stream"), ("POST", "/v1/turns/turn_1/stop"), ("POST", "/v1/turns/turn_1/host-results"), ("POST", "/v1/turns/turn_1/decisions")] {
        let answer = env.send(&token, method, path, &[], Some("application/json"), b"{}".to_vec()).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::NOT_FOUND, "not_found"), "{method} {path}");
    }
}

/// A short token is not made, and the key that signed them is not rotated: both
/// routes are as a path the router does not have.
#[tokio::test]
async fn short_tokens_are_not_made() {
    let env = env();
    let app = env.token("app", APP);
    let admin = env.token("admin", ADMIN);
    let made = env.post_json(&app, "/v1/session-tokens", &[], json!({"end_user": "alice"})).await;
    assert_eq!((made.status, made.code().as_str()), (StatusCode::NOT_FOUND, "not_found"));
    let rotated = env.post_json(&admin, "/admin/session-key/rotate", &[], json!({})).await;
    assert_eq!((rotated.status, rotated.code().as_str()), (StatusCode::NOT_FOUND, "not_found"));
}

/// A token that starts with `airs_` is looked for among the tokens of the table like
/// any other, and is not one: the router has no second kind of token, and no key that
/// signs a claim of one.
#[tokio::test]
async fn a_token_that_starts_with_the_short_prefix_is_no_token() {
    let env = env();
    let app = env.token("app", APP);
    // What a short token was made of: `airs_<claims>.<signature>`, here with the
    // claims of a live token's id and an end date far off. Nothing signs it now.
    let claims = base64_url(&json!({"t": "0123456789ab", "u": "alice", "e": 4_000_000_000_i64, "n": {}, "g": 0}).to_string());
    for forged in [format!("airs_{claims}.AAAA"), "airs_".to_string(), format!("airs_{app}")] {
        let answer = env.get(&forged, "/v1/capabilities").await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::UNAUTHORIZED, "invalid_token"), "{forged}");
    }
}

fn base64_url(text: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text)
}

/// The tables of the chat's host are not read as a table with no use: a file that
/// has one stops the server (the key is not known), the operator is told which. The
/// words do not go quiet for a file that was written for the version that had them.
#[test]
fn the_configuration_refuses_the_chats_tables() {
    let head = "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n";
    for (table, key) in [
        ("[turns]\ncode_sandbox = true\n", "turns"),
        ("[turns]\n", "turns"),
        ("[harness]\nweb_search = false\n", "harness"),
        ("[harness]\nsearxng_url = \"http://127.0.0.1:8080\"\n", "harness"),
        ("[harness.sandbox]\nimage = \"x:1\"\n", "harness"),
        ("[harness.trace]\nenabled = true\n", "harness"),
        ("[harness.mcp_servers.docs]\ncommand = \"/usr/bin/docs-mcp\"\n", "harness"),
    ] {
        let error = Config::parse(&format!("{head}{table}")).expect_err(table).to_string();
        assert!(error.contains(&format!("unknown field `{key}`")), "{table}: {error}");
        assert!(error.contains("the chat is the app's own") && !error.contains("ai-chat"), "the file is told where the chat is: {error}");
    }
    let typo = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[tunrs]\n").expect_err("a typo").to_string();
    assert!(typo.contains("unknown field") && !typo.contains("the chat is"), "a misspelt table is not said to have moved: {typo}");
    // The web search the router answers (`POST /v1/search`) is its own table, as it was.
    assert!(Config::parse(&format!("{head}[search]\nsearxng_url = \"http://127.0.0.1:8080\"\n")).is_ok());
}

/// A policy that names a field of the chat's token is refused: those fields are the
/// chat server's token's (`tools`, `mcp_servers`, `skip_confirmation`,
/// `session_tokens_per_user`, `cors_origins`), and a token of AI-Router has none.
#[test]
fn the_policy_refuses_the_chats_fields() {
    for (field, value) in [
        ("tools", r#"{"providers": {"builtin:web": true}}"#),
        ("mcp_servers", r#"["docs"]"#),
        ("skip_confirmation", "true"),
        ("session_tokens_per_user", "8"),
        ("cors_origins", r#"["https://app.example.com"]"#),
    ] {
        let error = Policy::parse(&format!(r#"{{"models": ["*"], "services": ["llm"], "{field}": {value}}}"#)).expect_err(field).to_string();
        assert!(error.contains(&format!("unknown field `{field}`")), "{field}: {error}");
        assert!(error.contains("the chat is the app's own") && !error.contains("ai-chat"), "the policy is told where the chat is: {field}: {error}");
    }
    let typo = Policy::parse(r#"{"modles": []}"#).expect_err("a typo").to_string();
    assert!(typo.contains("unknown field") && !typo.contains("the chat is"), "a misspelt field is not said to have moved: {typo}");
    // What stays is what a token of the router is: the models, the services, the classes, the numbers.
    assert!(Policy::parse(r#"{"models": ["*"], "services": ["llm"], "external_providers": true, "max_class": "batch", "jobs": true, "rate_per_minute": 5, "admin": false}"#).is_ok());
}

/// The answer of `GET /v1/capabilities` says what the token may use of the router,
/// and has no word of tools or MCP servers.
#[tokio::test]
async fn the_capabilities_have_no_tools_and_no_mcp_servers() {
    let env = env();
    let token = env.token("app", APP);
    let answer = env.get(&token, "/v1/capabilities").await;
    assert_eq!(answer.status, StatusCode::OK);
    let body = answer.json();
    let keys: Vec<&str> = body.as_object().unwrap().keys().map(String::as_str).collect();
    for gone in ["tools", "mcp_servers"] {
        assert!(!keys.contains(&gone), "{gone} is still in the answer: {keys:?}");
    }
    assert!(keys.contains(&"token") && keys.contains(&"rows") && keys.contains(&"services"), "{keys:?}");
}

/// A page of another origin is never served, whatever it names: no token lists an
/// origin (`cors_origins` is gone), so a request that carries an `Origin` other
/// than the router's own is `403 origin_not_allowed`, a preflight is refused, and
/// no header of CORS goes out. The router's own pages (the admin screen) are let in.
#[tokio::test]
async fn a_page_of_another_origin_is_never_served() {
    let env = env();
    let token = env.token("app", APP);
    for origin in ["https://app.example.com", "https://evil.example", "null"] {
        let other = env.send(&token, "GET", "/v1/capabilities", &[("origin", origin)], None, Vec::new()).await;
        assert_eq!((other.status, other.code().as_str()), (StatusCode::FORBIDDEN, "origin_not_allowed"), "{origin}");
        assert!(other.header("access-control-allow-origin").is_none(), "{origin}");
    }
    let own = env.send(&token, "GET", "/v1/capabilities", &[("host", "router.example:8700"), ("origin", "https://router.example:8700")], None, Vec::new()).await;
    assert_eq!((own.status, own.header("access-control-allow-origin")), (StatusCode::OK, None), "its own origin: let in, no header");
    let plain_http = env.send(&token, "GET", "/v1/capabilities", &[("host", "127.0.0.1:8700"), ("origin", "http://127.0.0.1:8700")], None, Vec::new()).await;
    assert_eq!(plain_http.status, StatusCode::OK, "the scheme is not looked at");
    // Only the whole of `Host` is the router's own origin: a longer, a shorter and a differently ported one is another's.
    for origin in ["https://evil.example", "https://router.example.evil.example", "https://evil.router.example:8700", "https://router.example:8701", "https://router.example", "http://router.example:8700.evil.example", "https://router.example:8700/", "null", ""] {
        let other = env.send(&token, "GET", "/v1/capabilities", &[("host", "router.example:8700"), ("origin", origin)], None, Vec::new()).await;
        assert_eq!((other.status, other.code().as_str()), (StatusCode::FORBIDDEN, "origin_not_allowed"), "{origin:?} beside the router's own Host");
    }
    assert_eq!(own.header("vary").as_deref(), Some("Origin"), "an answer to a request that went through the token's check says it varies by Origin");
    let refused = env.send(&token, "GET", "/v1/capabilities", &[("origin", "https://evil.example")], None, Vec::new()).await;
    assert_eq!(refused.header("vary").as_deref(), Some("Origin"));
    // A server's request has no `Origin`: as it was.
    assert_eq!(env.get(&token, "/v1/capabilities").await.status, StatusCode::OK);

    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;
    let preflight = Request::builder()
        .method("OPTIONS")
        .uri("/v1/chat/completions")
        .header("origin", "https://app.example.com")
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", "authorization, content-type")
        .body(Body::empty())
        .unwrap();
    let answered = env.app.clone().oneshot(preflight).await.unwrap();
    assert_eq!(answered.status(), StatusCode::FORBIDDEN);
    assert!(answered.headers().get("access-control-allow-origin").is_none());
    // A preflight is refused whoever asks, the router's own origin and an empty `Origin` included (a browser sends none of the
    // first, and what is not an origin is not the router's); an `OPTIONS` that asks for no method is no preflight, and
    // has no token, so it is the token layer's 401 and not a refusal of an origin.
    let preflight_of = |origin: &str, host: Option<&str>, method: bool| {
        let mut request = Request::builder().method("OPTIONS").uri("/v1/capabilities").header("origin", origin);
        if let Some(host) = host {
            request = request.header("host", host);
        }
        if method {
            request = request.header("access-control-request-method", "GET");
        }
        request.body(Body::empty()).unwrap()
    };
    for (origin, host) in [("https://router.example:8700", Some("router.example:8700")), ("", None), ("", Some("router.example:8700"))] {
        let answered = env.app.clone().oneshot(preflight_of(origin, host, true)).await.unwrap();
        assert_eq!(answered.status(), StatusCode::FORBIDDEN, "a preflight of {origin:?}");
        assert!(answered.headers().get("access-control-allow-origin").is_none());
    }
    let not_a_preflight = env.app.clone().oneshot(preflight_of("https://app.example.com", None, false)).await.unwrap();
    assert_eq!(not_a_preflight.status(), StatusCode::UNAUTHORIZED);
    // No token, no `Vary`: the answer of a request that was not let through the token's check does not carry it (as before).
    let unauthorized = env.app.clone().oneshot(Request::builder().uri("/v1/capabilities").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
    assert!(unauthorized.headers().get("vary").is_none());
}

/// The admin CLI has no command for the short tokens' key.
#[test]
fn the_admin_cli_has_no_command_for_a_short_tokens_key() {
    let args: Vec<String> = ["token", "rotate-session-key"].iter().map(|word| word.to_string()).collect();
    assert!(crate::cli::parse(&args).is_err());
}

/// The database holds no card (a turn's card waiting for a click): its schema has
/// none, so a file made by a build that had them is `SchemaMismatch`, and the
/// operator deletes it, as for every change of the schema.
#[test]
fn the_database_has_no_cards() {
    let db = crate::db::Db::open_in_memory();
    let tables: Vec<String> = db.with(|conn| Ok(conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?)).unwrap();
    assert!(!tables.iter().any(|name| name == "cards"), "{tables:?}");
    assert!(tables.iter().any(|name| name == "tokens") && tables.iter().any(|name| name == "memos") && !tables.iter().any(|name| name == "files" || name == "blobs" || name == "jobs"), "{tables:?}");
}
