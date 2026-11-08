//! CORS: a page of another origin calling the chat server directly (with a
//! short token, C5). The rules are AI-Router's (its `cors.rs`,
//! ai-router-security-review-2026-11-01.md, CORS).
//!
//! The origins that may are the token's own, listed in its policy (`cors_origins`:
//! `https://host[:port]`, no path, never `*`). None listed (the default) is no
//! header at all: the browser does not let a page of another origin read the
//! answer.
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
//!   server uses) is the same for all.
//! - A short token's origins are its token's, or the part of them its narrowing
//!   kept (`narrow.cors_origins`): the real request is held to those. A page names
//!   no end user (`X-AI-End-User` is not a header it may send): a short token is
//!   its own user's.

use crate::api::AppState;
use crate::error::Result;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};

/// The methods the server has.
const METHODS: &str = "GET, POST, DELETE, OPTIONS";
/// The request headers a page may send: the token, the body's type and the stream's resumption.
const HEADERS: &[&str] = &["authorization", "content-type", "last-event-id", "idempotency-key"];
/// The response headers a page may read, besides the safe ones: a file's part is
/// told by its `Content-Range`.
const EXPOSED: &str = "x-turn-id, retry-after, content-disposition, content-range";
const MAX_AGE: &str = "600";

/// The `Origin` of a request, if it has a usable one.
pub fn origin_of(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::ORIGIN).and_then(|value| value.to_str().ok())
}

/// Whether `origin` is one of `listed` (exactly: scheme, host and port).
pub fn lists(listed: &[String], origin: &str) -> bool {
    listed.iter().any(|entry| entry.eq_ignore_ascii_case(origin))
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
    use tower::ServiceExt;

    const APP: &str = "https://app.example.com";
    const POLICY: &str = r#"{"cors_origins": ["https://app.example.com"]}"#;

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
        let env = Env::alone();
        let token = env.token("app", POLICY);
        let answered = preflight(&env, APP, "authorization, content-type").await;
        assert_eq!(answered.status(), StatusCode::NO_CONTENT);
        let header = |name: &str| answered.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
        assert_eq!(header("access-control-allow-origin").as_deref(), Some(APP), "the origin itself, not *");
        assert!(header("access-control-allow-methods").unwrap().contains("POST") && header("access-control-allow-headers").unwrap().contains("authorization"));
        assert!(header("vary").unwrap().contains("Origin"));
        assert!(header("access-control-allow-credentials").is_none(), "no cookie is involved: never");
        for (origin, headers) in [("https://evil.example", "authorization"), ("null", "authorization"), (APP, "authorization, x-evil"), ("https://app.example.com.evil.example", "authorization"), ("http://app.example.com", "authorization")] {
            let refused = preflight(&env, origin, headers).await;
            assert_eq!(refused.status(), StatusCode::FORBIDDEN, "{origin} {headers}");
            assert!(refused.headers().get("access-control-allow-origin").is_none(), "{origin}");
        }

        // The request itself: a listed origin gets its header and the answer; another is refused after the token is read.
        let ok = env.send(&token, "GET", "/v1/turns/turn_nothing/stream", &[("origin", APP)], None, Vec::new()).await;
        assert_eq!((ok.status, ok.header("access-control-allow-origin").as_deref()), (StatusCode::NOT_FOUND, Some(APP)), "the answer, readable by the page");
        assert!(ok.header("vary").unwrap().contains("Origin") && ok.header("access-control-allow-credentials").is_none());
        let other = env.send(&token, "GET", "/v1/turns/turn_nothing/stream", &[("origin", "https://evil.example")], None, Vec::new()).await;
        assert_eq!((other.status, other.code().as_str()), (StatusCode::FORBIDDEN, "origin_not_allowed"));
        assert!(other.header("access-control-allow-origin").is_none());
        // A server's request has no Origin: as it was.
        assert_eq!(env.get(&token, "/v1/turns/turn_nothing/stream").await.header("access-control-allow-origin"), None);

        // A token with no list lists none; the preflight of an origin no live token lists is refused, one of a revoked
        // token's too.
        let plain = env.token("plain", "{}");
        assert_eq!(env.send(&plain, "GET", "/v1/turns/turn_nothing/stream", &[("origin", APP)], None, Vec::new()).await.status, StatusCode::FORBIDDEN);
        crate::tokens::revoke(&env.db, "app").unwrap();
        assert_eq!(preflight(&env, APP, "authorization").await.status(), StatusCode::FORBIDDEN, "no live token lists it");
    }
}
