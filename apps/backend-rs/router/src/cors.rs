//! CORS: AI-Router serves no page of another origin (docs/ai-router.md, "CORS").
//!
//! No token lists an origin: a page that called AI-Router directly with a short token
//! was the chat's way in (`cors_origins` of a token's policy, gone with A1 of
//! chat-product-split-2026-11-07.md); the chat is the app's own now, and the app's
//! server calls AI-Router, not a page. The only page of a browser that calls AI-Router is its own admin screen, which
//! it serves under `/ui/` from its own origin.
//!
//! - A request that carries an `Origin` other than the router's own is refused (403
//!   `origin_not_allowed`) after its token was read, so nothing is run for a page. A
//!   request with no `Origin` (a server's) is as it was.
//! - A preflight (`OPTIONS` with `Access-Control-Request-Method`) carries no token by
//!   the browser's rule, and is refused without one: nothing is allowed to any origin.
//! - No answer carries `Access-Control-Allow-Origin`, and none `...-Credentials`.

use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};

/// The `Origin` of a request, if it has a usable one.
fn origin_of(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::ORIGIN).and_then(|value| value.to_str().ok())
}

/// Whether `origin` is the router's own: the page of the origin it is asked at (`Host`), as the admin screen it
/// serves is. A browser sends `Origin` on a same-origin write too, so without this the admin screen's writes were
/// refused. Another site's page never has the router's own `Host` as its origin.
fn is_own_origin(headers: &HeaderMap, origin: &str) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let authority = origin.strip_prefix("https://").or_else(|| origin.strip_prefix("http://"));
    authority.is_some_and(|authority| !host.is_empty() && authority.eq_ignore_ascii_case(host))
}

fn refused() -> Response {
    let mut response = crate::api::ApiError::new(StatusCode::FORBIDDEN, "origin_not_allowed").into_response();
    response.headers_mut().insert(header::VARY, HeaderValue::from_static("Origin"));
    response
}

/// A preflight, which carries no token: refused here, or `None` for a request that is not one.
pub fn preflight(method: &Method, headers: &HeaderMap) -> Option<Response> {
    if method != Method::OPTIONS {
        return None;
    }
    origin_of(headers)?;
    headers.get(header::ACCESS_CONTROL_REQUEST_METHOD)?;
    Some(refused())
}

/// The refusal of a request that carries an `Origin` that is not the router's own, or `None`.
pub fn refuse_other_origin(headers: &HeaderMap) -> Option<Response> {
    let origin = origin_of(headers)?;
    (!is_own_origin(headers, origin)).then(refused)
}
