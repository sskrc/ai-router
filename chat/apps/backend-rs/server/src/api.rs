//! The HTTP side: `GET /healthz` without a token, and everything else behind
//! the token layer: the turn API (`turns::api`), the chat's files (`file_api`),
//! the short tokens (`session_tokens`) and the places the later steps fill, which
//! answer `501 not_yet` until they do.
//!
//! The URLs, the bodies, the events and the codes of the turn API are AI-Router's
//! (`router/src/turns` until A1), so the SDK and the screen's parts keep working
//! when they are pointed at the chat server (P2). The token is the chat's
//! (`Authorization: Bearer aic_…`, or a short one `aics_…` a page was given),
//! never an AI-Router token. The token layer is the one place a token is read:
//! a short token's signature, its end and the token it stands on are checked
//! there (`session_tokens::verify`), and a handler is given what it stands for.

use crate::db::Db;
use crate::limits::Limits;
use crate::tokens::{self, TokenRecord};
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub limits: Arc<Limits>,
    /// The turns (`turns`).
    pub turns: Arc<crate::turns::Turns>,
    /// The chat's files (`files`).
    pub files: crate::files::Files,
}

/// The token a request carried, found by the token layer: what a handler asks
/// for with `Extension<Principal>`. A short token is the token it stands on,
/// narrowed, with its end user (`TokenRecord::short`).
#[derive(Clone)]
pub struct Principal(pub TokenRecord);

/// An error answer: a status and a code. The message is the code, not a
/// sentence: a caller decides by it, and a screen words it.
///
/// The body is AI-Router's, `{"type": "error", "error": {"type", "code", "message"}}`,
/// so a caller reads the chat server's errors as it reads AI-Router's.
#[derive(Clone)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    retry_after: Option<u64>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str) -> Self {
        Self { status, code, retry_after: None }
    }

    /// Tell the caller to try again in `seconds` (`Retry-After`).
    pub fn retry_after(mut self, seconds: u64) -> Self {
        self.retry_after = Some(seconds);
        self
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// The kind of error the SDKs name by the status.
    fn kind(&self) -> &'static str {
        match self.status.as_u16() {
            400 | 413 | 422 => "invalid_request_error",
            401 => "authentication_error",
            403 => "permission_error",
            404 => "not_found_error",
            429 => "rate_limit_error",
            503 | 529 => "overloaded_error",
            _ => "api_error",
        }
    }
}

/// A short token's request that named another end user than the token's.
impl From<tokens::NotItsUser> for ApiError {
    fn from(_: tokens::NotItsUser) -> Self {
        ApiError::new(StatusCode::FORBIDDEN, "end_user_mismatch")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({"type": "error", "error": {"type": self.kind(), "code": self.code, "message": self.code}});
        let mut response = (self.status, Json(body)).into_response();
        if self.status == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        if let Some(seconds) = self.retry_after {
            response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

/// A place of the API a later step of chat-product-split-2026-11-07.md fills:
/// the capabilities and the models (C6). It is there, behind the token layer, so a caller pointed at the
/// chat server is told what is not there yet rather than a 404 it would take
/// for a wrong URL.
async fn not_yet() -> ApiError {
    ApiError::new(StatusCode::NOT_IMPLEMENTED, "not_yet")
}

pub fn router(state: AppState) -> Router {
    use crate::turns::api as turns;
    let protected = Router::new()
        .route("/v1/turns", post(turns::create).layer(DefaultBodyLimit::max(turns::MAX_BODY_BYTES)))
        .route("/v1/turns/:id/stream", get(turns::stream))
        .route("/v1/turns/:id/stop", post(turns::stop))
        .route("/v1/turns/:id/host-results", post(turns::host_results).layer(DefaultBodyLimit::max(turns::MAX_BODY_BYTES)))
        .route("/v1/turns/:id/decisions", post(turns::decisions).layer(DefaultBodyLimit::max(turns::MAX_BODY_BYTES)))
        .route("/v1/capabilities", get(not_yet))
        .route("/v1/models", get(not_yet))
        .route("/v1/session-tokens", post(crate::session_tokens::create).delete(crate::session_tokens::revoke_users).layer(DefaultBodyLimit::max(1 << 16)))
        .route("/v1/session-tokens/:id", delete(crate::session_tokens::revoke))
        // The body of an upload is read as it comes, to one file's limit and a little
        // for the parts around it (`files::Spool` counts the bytes themselves).
        .route("/v1/files", post(crate::file_api::upload).layer(DefaultBodyLimit::max(usize::try_from(state.files.config().max_file_bytes().saturating_add(1 << 20)).unwrap_or(usize::MAX))).get(crate::file_api::list))
        .route("/v1/files/:id", get(crate::file_api::show).delete(crate::file_api::delete))
        .route("/v1/files/:id/content", get(crate::file_api::content))
        // A path that is not the server's answers 401 to a caller without a
        // token too, so the paths are not found out by asking.
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "not_found") })
        .layer(middleware::from_fn_with_state(state.clone(), authenticate));
    Router::new().route("/healthz", get(healthz)).merge(protected).with_state(state)
}

async fn healthz() -> Json<serde_json::Value> {
    Json(json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")}))
}

/// The token of a request: `Authorization: Bearer <token>`, and nowhere else (not
/// a query, not a cookie: a token is never part of a URL). A short token carries
/// its claims, so it may be longer than an admin's.
fn presented_token(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty() && token.len() <= crate::session_tokens::MAX_CHARS).then(|| token.to_string())
}

/// Who a request is from, for counting the tokens the server refuses: the address that connected,
/// and, when that is this machine (the proxy in front, which puts the client it saw last in
/// `X-Forwarded-For`), that client. A request with no known peer (a test) has none.
fn client_address(request: &Request) -> Option<std::net::IpAddr> {
    let peer = request.extensions().get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()?.0.ip();
    if !peer.is_loopback() {
        return Some(peer);
    }
    let forwarded = request.headers().get("x-forwarded-for").and_then(|value| value.to_str().ok()).and_then(|value| value.rsplit(',').next()).and_then(|last| last.trim().parse::<std::net::IpAddr>().ok());
    Some(forwarded.unwrap_or(peer))
}

async fn authenticate(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    // A preflight carries no token (the browser does not send one): answered before the token is asked for.
    if let Some(answer) = crate::cors::preflight(&state, request.method(), request.headers()).await {
        return answer;
    }
    let address = client_address(&request);
    // An address that has had its tokens refused too often is not looked at for the rest of the minute (RS-13).
    if let Some(wait) = address.and_then(|address| state.limits.auth_blocked(address)) {
        return ApiError::new(StatusCode::TOO_MANY_REQUESTS, "auth_throttled").retry_after(wait).into_response();
    }
    let refused = |reason: &'static str| {
        if let Some(address) = address {
            let count = state.limits.auth_failed(address);
            // The address, the time (the log's) and the kind of refusal: never the token, the headers or a body. The first
            // ones of a minute, and the one that starts the throttle, not every one of a flood.
            if count <= 5 || count == crate::limits::AUTH_FAILURES_PER_MINUTE {
                tracing::warn!(%address, reason, count, "a request was refused for its token");
            }
        }
        ApiError::new(StatusCode::UNAUTHORIZED, "invalid_token").into_response()
    };
    let Some(token) = presented_token(request.headers()) else {
        return refused("no_token");
    };
    // A short token is checked here and nowhere else: its signature, its end, its row and the token it stands on.
    let found = state.db.run(move |db| if token.starts_with(crate::session_tokens::PREFIX) { crate::session_tokens::verify(db, &token) } else { tokens::authenticate(db, &token) }).await;
    match found {
        // One answer for a token that is not one, one revoked, one run out and
        // one mistyped: what is wrong with it is the admin's to look up.
        Ok(None) => refused("refused_token"),
        Ok(Some(record)) => {
            // A page of another origin is served only if the token lists it (cors_origins); a request with no Origin is a server's.
            let origin = crate::cors::origin_of(request.headers()).map(str::to_string);
            let listed = origin.as_deref().map(|origin| crate::cors::lists(&record.policy.cors_origins, origin));
            if listed == Some(false) {
                let mut refused = ApiError::new(StatusCode::FORBIDDEN, "origin_not_allowed").into_response();
                refused.headers_mut().insert(header::VARY, HeaderValue::from_static("Origin"));
                return refused;
            }
            request.extensions_mut().insert(Principal(record));
            let mut response = next.run(request).await;
            response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            if let Some(origin) = origin.filter(|_| listed == Some(true)) {
                crate::cors::allow(response.headers_mut(), &origin);
            }
            response.headers_mut().append(header::VARY, HeaderValue::from_static("Origin"));
            response
        }
        Err(error) => {
            tracing::error!(%error, "the token table could not be read");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal").into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Env;
    use axum::body::Body;
    use tower::ServiceExt;

    #[tokio::test]
    async fn healthz_needs_no_token() {
        let env = Env::alone();
        let response = env.app.clone().oneshot(Request::builder().uri("/healthz").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 1 << 16).await.unwrap()).unwrap();
        assert_eq!((body["status"].as_str(), body["version"].as_str()), (Some("ok"), Some(env!("CARGO_PKG_VERSION"))));
    }

    /// No token, a wrong one, a revoked one and an AI-Router one are the same 401;
    /// a path the server does not have is a 401 too without one.
    #[tokio::test]
    async fn everything_else_wants_a_live_chat_token() {
        let env = Env::alone();
        let token = env.token("app", "{}");
        let path = "/v1/turns/turn_nothing/stream";
        let bare = env.send_raw("GET", path, &[]).await;
        assert_eq!((bare.status, bare.code().as_str()), (StatusCode::UNAUTHORIZED, "invalid_token"));
        assert_eq!(bare.header("www-authenticate").as_deref(), Some("Bearer"));
        for header in ["Bearer aic_nope", "Bearer air_an-ai-router-token", "Basic abc", token.as_str()] {
            assert_eq!(env.send_raw("GET", path, &[("authorization", header)]).await.status, StatusCode::UNAUTHORIZED, "{header}");
        }
        assert_eq!(env.send_raw("GET", path, &[("x-api-key", &token)]).await.status, StatusCode::UNAUTHORIZED, "the chat takes the bearer only");
        assert_eq!(env.send_raw("GET", "/v1/nothing", &[]).await.status, StatusCode::UNAUTHORIZED);

        let found = env.get(&token, path).await;
        assert_eq!((found.status, found.code().as_str()), (StatusCode::NOT_FOUND, "turn_not_found"), "past the token layer");
        assert_eq!(found.header("cache-control").as_deref(), Some("no-store"));
        assert_eq!(env.get(&token.to_uppercase(), path).await.status, StatusCode::UNAUTHORIZED, "a token is case-sensitive");
        assert_eq!(env.get(&token, "/v1/nothing").await.code(), "not_found");

        crate::tokens::revoke(&env.db, "app").unwrap();
        let revoked = env.get(&token, path).await;
        assert_eq!((revoked.status, revoked.code().as_str()), (StatusCode::UNAUTHORIZED, "invalid_token"), "a revoked token is refused at once, with the same answer");
    }

    /// What the later steps fill is there behind the token, and says it is not
    /// there yet.
    #[tokio::test]
    async fn the_places_of_the_later_steps_say_not_yet() {
        let env = Env::alone();
        let token = env.token("app", "{}");
        for (method, path) in [("GET", "/v1/capabilities"), ("GET", "/v1/models")] {
            assert_eq!(env.send_raw(method, path, &[]).await.status, StatusCode::UNAUTHORIZED, "{method} {path} without a token");
            let answer = env.send(&token, method, path, &[], None, Vec::new()).await;
            assert_eq!((answer.status, answer.code().as_str()), (StatusCode::NOT_IMPLEMENTED, "not_yet"), "{method} {path}");
        }
    }

    /// An address whose tokens are refused over and over is not looked at for the rest of the minute
    /// (429 before the token table is read); another address is not held back (RS-13).
    #[tokio::test]
    async fn an_address_that_is_refused_over_and_over_is_throttled() {
        let env = Env::alone();
        let token = env.token("app", "{}");
        let bearer = format!("Bearer {token}");
        let from = |peer: &str, headers: &[(&str, &str)]| {
            let mut request = Request::builder().uri("/v1/capabilities").extension(axum::extract::ConnectInfo(format!("{peer}:5000").parse::<std::net::SocketAddr>().unwrap()));
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            let app = env.app.clone();
            async move { app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap().status() }
        };
        for _ in 0..crate::limits::AUTH_FAILURES_PER_MINUTE {
            assert_eq!(from("203.0.113.9", &[("authorization", "Bearer aic_nope")]).await, StatusCode::UNAUTHORIZED);
        }
        assert_eq!(from("203.0.113.9", &[("authorization", &bearer)]).await, StatusCode::TOO_MANY_REQUESTS, "the server does not look");
        assert_eq!(from("203.0.113.10", &[("authorization", &bearer)]).await, StatusCode::NOT_IMPLEMENTED, "another address is as it was");
        assert_eq!(from("127.0.0.1", &[("authorization", &bearer), ("x-forwarded-for", "1.2.3.4, 203.0.113.9")]).await, StatusCode::TOO_MANY_REQUESTS, "the throttled client, seen through the proxy");
        assert_eq!(from("203.0.113.11", &[("authorization", &bearer), ("x-forwarded-for", "203.0.113.9")]).await, StatusCode::NOT_IMPLEMENTED, "a peer that is not this machine is not believed");
    }
}
