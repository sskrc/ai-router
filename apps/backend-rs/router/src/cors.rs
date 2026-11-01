//! CORS: a page of another origin calling the router directly with a short token
//! (docs/ai-router.md, "組み込み" 2; ai-router-security-review-2026-11-01.md, CORS).
//!
//! The origins that may are the token's own, listed in its policy (`cors_origins`:
//! `https://host[:port]`, no path, never `*`), and a short token has its parent's
//! unless it was narrowed to fewer. None listed (the default) is no header at all:
//! the router answers a page of another origin as it always did, and the browser
//! does not let the page read it.
//!
//! - A request that carries an `Origin` the token does not list is refused (403
//!   `origin_not_allowed`) after its token was read, so nothing is run for a page
//!   the token's owner did not name. A request with no `Origin` (a server's) is as
//!   before.
//! - A listed origin is answered with exactly that origin in
//!   `Access-Control-Allow-Origin` (never `*`) and `Vary: Origin`. The token is in
//!   `Authorization`, which the page must name in the preflight; no cookie is
//!   involved, so `Access-Control-Allow-Credentials` is never sent.
//! - The preflight (`OPTIONS` with `Access-Control-Request-Method`) carries no token
//!   by the browser's rule. It is answered for an origin that any live token lists,
//!   and refused for the others; what the answer allows (the methods and headers the
//!   router uses) is the same for all.

use crate::api::AppState;
use crate::error::Result;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};

/// The methods the router has.
const METHODS: &str = "GET, POST, PUT, PATCH, DELETE, OPTIONS";
/// The request headers a page may send: the token, the body's type and what the compatible APIs and the stream's
/// resumption read.
const HEADERS: &[&str] = &["authorization", "content-type", "x-api-key", "anthropic-version", "last-event-id", "idempotency-key"];
/// The response headers a page may read, besides the safe ones.
const EXPOSED: &str = "x-turn-id, retry-after, content-disposition";
const MAX_AGE: &str = "600";

/// The `Origin` of a request, if it has a usable one.
pub fn origin_of(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::ORIGIN).and_then(|value| value.to_str().ok())
}

/// Whether `origin` is one of `listed` (exactly: scheme, host and port).
pub fn lists(listed: &[String], origin: &str) -> bool {
    listed.iter().any(|entry| entry.eq_ignore_ascii_case(origin))
}

/// Whether `origin` is the router's own: the page of the origin it is asked at (`Host`), as the admin screen it
/// serves is. A browser sends `Origin` on a same-origin write too, so without this the admin screen's writes were
/// refused. Another site's page never has the router's own `Host` as its origin.
pub fn is_own_origin(headers: &HeaderMap, origin: &str) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let authority = origin.strip_prefix("https://").or_else(|| origin.strip_prefix("http://"));
    authority.is_some_and(|authority| !host.is_empty() && authority.eq_ignore_ascii_case(host))
}

/// A preflight, which carries no token: answered here, or `None` for a request that is not one.
pub async fn preflight(state: &AppState, method: &Method, headers: &HeaderMap) -> Option<Response> {
    if method != Method::OPTIONS {
        return None;
    }
    let origin = origin_of(headers)?.to_string();
    headers.get(header::ACCESS_CONTROL_REQUEST_METHOD)?;
    let wanted: Vec<String> = headers
        .get(header::ACCESS_CONTROL_REQUEST_HEADERS)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(',').map(|name| name.trim().to_ascii_lowercase()).filter(|name| !name.is_empty()).collect())
        .unwrap_or_default();
    let allowed = {
        let origin = origin.clone();
        state.db.run(move |db| any_token_lists(db, &origin)).await.unwrap_or(false)
    };
    let mut response = if allowed && wanted.iter().all(|name| HEADERS.contains(&name.as_str())) {
        let mut ok = StatusCode::NO_CONTENT.into_response();
        let headers = ok.headers_mut();
        if let Ok(value) = HeaderValue::from_str(&origin) {
            headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
        }
        headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static(METHODS));
        headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_str(&HEADERS.join(", ")).unwrap_or_else(|_| HeaderValue::from_static("authorization")));
        headers.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static(MAX_AGE));
        ok
    } else {
        crate::api::ApiError::new(StatusCode::FORBIDDEN, "origin_not_allowed").into_response()
    };
    response.headers_mut().insert(header::VARY, HeaderValue::from_static("Origin, Access-Control-Request-Headers"));
    Some(response)
}

/// Whether a live token lists `origin`.
fn any_token_lists(db: &crate::db::Db, origin: &str) -> Result<bool> {
    Ok(crate::tokens::list(db)?.iter().any(|token| token.revoked_at.is_none() && lists(&token.policy.cors_origins, origin)))
}

/// The headers of an answer to a request of `origin` that its token lists.
pub fn allow(headers: &mut HeaderMap, origin: &str) {
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(header::ACCESS_CONTROL_EXPOSE_HEADERS, HeaderValue::from_static(EXPOSED));
}

#[cfg(test)]
mod tests {
    use crate::testing::Env;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use serde_json::json;
    use tower::ServiceExt;

    const APP: &str = "https://app.example.com";
    const POLICY: &str = r#"{"models": ["*"], "services": ["llm"], "cors_origins": ["https://app.example.com"]}"#;

    fn rows() -> serde_json::Value {
        json!([{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}])
    }

    /// A preflight as a browser sends it: no token.
    async fn preflight(env: &Env, origin: &str, headers: &str) -> axum::http::Response<Body> {
        let request = Request::builder()
            .method("OPTIONS")
            .uri("/v1/turns")
            .header("origin", origin)
            .header("access-control-request-method", "POST")
            .header("access-control-request-headers", headers)
            .body(Body::empty())
            .unwrap();
        env.app.clone().oneshot(request).await.unwrap()
    }

    /// The origin a token lists is answered with itself, never `*`, with `Vary: Origin` and no credentials; one it does not is
    /// not answered; no token with a list, no header (the default).
    #[tokio::test]
    async fn only_the_origins_a_token_lists_are_answered() {
        let env = Env::new(rows());
        let token = env.token("app", POLICY);
        let answered = preflight(&env, APP, "authorization, content-type").await;
        assert_eq!(answered.status(), StatusCode::NO_CONTENT);
        let header = |name: &str| answered.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
        assert_eq!(header("access-control-allow-origin").as_deref(), Some(APP), "the origin itself, not *");
        assert!(header("access-control-allow-methods").unwrap().contains("POST") && header("access-control-allow-headers").unwrap().contains("authorization"));
        assert!(header("vary").unwrap().contains("Origin"));
        assert!(header("access-control-allow-credentials").is_none(), "no cookie is involved: never");
        // Another origin, `null` (a sandboxed frame), a header the router does not read: refused.
        for (origin, headers) in [("https://evil.example", "authorization"), ("null", "authorization"), (APP, "authorization, x-evil"), ("https://app.example.com.evil.example", "authorization"), ("http://app.example.com", "authorization")] {
            let refused = preflight(&env, origin, headers).await;
            assert_eq!(refused.status(), StatusCode::FORBIDDEN, "{origin} {headers}");
            assert!(refused.headers().get("access-control-allow-origin").is_none(), "{origin}");
        }

        // The request itself: a listed origin gets its header and the answer; another is refused after the token is read.
        let ok = env.send(&token, "GET", "/v1/capabilities", &[("origin", APP)], None, Vec::new()).await;
        assert_eq!((ok.status, ok.header("access-control-allow-origin").as_deref()), (StatusCode::OK, Some(APP)));
        assert!(ok.header("vary").unwrap().contains("Origin") && ok.header("access-control-allow-credentials").is_none());
        let other = env.send(&token, "GET", "/v1/capabilities", &[("origin", "https://evil.example")], None, Vec::new()).await;
        assert_eq!((other.status, other.code().as_str()), (StatusCode::FORBIDDEN, "origin_not_allowed"));
        assert!(other.header("access-control-allow-origin").is_none());
        // A server's request has no Origin: as it was.
        assert_eq!(env.get(&token, "/v1/capabilities").await.header("access-control-allow-origin"), None);

        // A token with no list (the default) lists none: its page of another origin gets nothing; and the preflight of an origin no
        // live token lists is refused, one of a revoked token's too.
        let plain = env.token("plain", r#"{"models": ["*"], "services": ["llm"]}"#);
        let none = env.send(&plain, "GET", "/v1/capabilities", &[("origin", APP)], None, Vec::new()).await;
        assert_eq!(none.status, StatusCode::FORBIDDEN);
        crate::tokens::revoke(&env.db, "app").unwrap();
        assert_eq!(preflight(&env, APP, "authorization").await.status(), StatusCode::FORBIDDEN, "no live token lists it");
    }

    /// The router's own pages (the admin screen it serves) call it from its own origin, and a browser sends `Origin` on a
    /// same-origin write: that is not another origin, whatever the token lists, and gets no CORS header. A page of another
    /// origin is still refused, with the router's own `Host` on the request (ai-router-finishing-2026-11-01.md).
    #[tokio::test]
    async fn the_routers_own_origin_is_not_another_origin() {
        let env = Env::new(rows());
        let plain = env.token("plain", r#"{"models": ["*"], "services": ["llm"]}"#);
        let own = env.send(&plain, "GET", "/v1/capabilities", &[("host", "router.example:8700"), ("origin", "https://router.example:8700")], None, Vec::new()).await;
        assert_eq!((own.status, own.header("access-control-allow-origin")), (StatusCode::OK, None), "its own origin: let in, no header");
        let plain_http = env.send(&plain, "GET", "/v1/capabilities", &[("host", "127.0.0.1:8700"), ("origin", "http://127.0.0.1:8700")], None, Vec::new()).await;
        assert_eq!(plain_http.status, StatusCode::OK);
        for origin in ["https://evil.example", "https://router.example.evil.example", "null"] {
            let other = env.send(&plain, "GET", "/v1/capabilities", &[("host", "router.example:8700"), ("origin", origin)], None, Vec::new()).await;
            assert_eq!((other.status, other.code().as_str()), (StatusCode::FORBIDDEN, "origin_not_allowed"), "{origin}");
        }
    }

    /// A short token of a token that lists an origin has it, unless it is narrowed to fewer, and cannot name one the token lacks.
    #[tokio::test]
    async fn a_short_token_has_its_tokens_origins_or_fewer() {
        let env = Env::new(rows());
        let policy = r#"{"models": ["*"], "services": ["llm"], "cors_origins": ["https://app.example.com", "https://other.example.com"]}"#;
        let token = env.token("app", policy);
        let make = |narrow: serde_json::Value| {
            let (env, token) = (&env, token.clone());
            async move { env.post_json(&token, "/v1/session-tokens", &[], json!({"end_user": "u", "narrow": narrow})).await }
        };
        let inherited = make(json!({})).await.json()["token"].as_str().unwrap().to_string();
        let fewer = make(json!({"cors_origins": ["https://other.example.com"]})).await.json()["token"].as_str().unwrap().to_string();
        let none = make(json!({"cors_origins": []})).await.json()["token"].as_str().unwrap().to_string();
        let from = |token: String, origin: &'static str| {
            let env = &env;
            async move { env.send(&token, "GET", "/v1/capabilities", &[("origin", origin)], None, Vec::new()).await.status }
        };
        assert_eq!(from(inherited.clone(), APP).await, StatusCode::OK);
        assert_eq!(from(fewer.clone(), "https://other.example.com").await, StatusCode::OK);
        assert_eq!(from(fewer, APP).await, StatusCode::FORBIDDEN, "narrowed to fewer");
        assert_eq!(from(none, APP).await, StatusCode::FORBIDDEN, "narrowed to none");
        assert_eq!(make(json!({"cors_origins": ["https://evil.example"]})).await.status, StatusCode::BAD_REQUEST, "an origin the token lacks");
        let _ = inherited;
    }
}
