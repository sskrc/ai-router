//! The HTTP side: `GET /healthz` without a token, and everything else behind
//! the token layer: `GET /v1/capabilities`, the compatible API
//! (`completion`), the embeddings (`embeddings`), the windows
//! (`window_api`), the AI services, the web search (`search`) and the jobs
//! (ai-router-2026-11-01.md section 6).

use crate::completion;
use crate::db::Db;
use crate::liveness::Liveness;
use crate::tokens::{self, TokenRecord};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub liveness: Arc<Liveness>,
    pub public_url: Option<String>,
    pub serving: Arc<crate::completion::Serving>,
    /// The files kept for the tokens (`files`).
    pub files: crate::files::FileStore,
    /// The jobs running in this process (`jobs`).
    pub jobs: Arc<crate::jobs::Jobs>,
    /// The benchmark run that runs (`benchmark`).
    pub benchmarks: Arc<crate::benchmark::Benchmarks>,
    /// The latest calls and when each token last called (`activity`).
    pub activity: Arc<crate::activity::Activity>,
}

impl AppState {
    /// A state for a test: the files go in a directory of its own under the
    /// system's temporary one, which is made when a file is first kept.
    #[cfg(test)]
    pub fn testing(db: Db, liveness: Arc<Liveness>, serving: Arc<crate::completion::Serving>) -> Self {
        let root = std::env::temp_dir().join(format!("ai-router-files-{}", uuid::Uuid::new_v4()));
        let files = crate::files::FileStore::new(db.clone(), root, Default::default());
        Self { db, liveness, public_url: None, serving, files, jobs: Default::default(), benchmarks: Default::default(), activity: Default::default() }
    }
}

/// The token a request carried, found by the token layer: what a handler asks
/// for with `Extension<Principal>`.
#[derive(Clone)]
pub struct Principal(pub TokenRecord);

/// An error answer: a status and a code. The message is the code, not a
/// sentence: a caller decides by it, and a screen words it.
///
/// The body is `{"type": "error", "error": {"type", "code", "message"}}`: the
/// fields the OpenAI SDKs and the Anthropic SDKs read an error by are both
/// there, so either finds its own.
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    retry_after: Option<u64>,
    detail: Option<String>,
    problems: Option<Value>,
    /// The row (or the model the call named) the failed call was for, for the
    /// record of calls: a failure is recorded with it as an answer is
    /// (`activity::Served`, failed-call-row-in-activity-2026-12-09.md).
    served: Option<Box<crate::activity::Served>>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str) -> Self {
        Self { status, code, retry_after: None, detail: None, problems: None, served: None }
    }

    /// Say which row (or which model the call named) the failed call was for,
    /// in the record of calls. Not sent.
    pub fn served(mut self, served: crate::activity::Served) -> Self {
        self.served = Some(Box::new(served));
        self
    }

    /// Say where, as a list a screen marks (`error.problems`): the places of a kana notation that
    /// does not read (`invalid_kana`). `error.detail` stays a text for people.
    pub fn problems(mut self, problems: Value) -> Self {
        self.problems = Some(problems);
        self
    }

    /// Say why, for the admin API: the reasons a policy, a table or a bundle
    /// list was not usable, as a text for the admin to read. The code is still
    /// what a caller decides by.
    pub fn detail(mut self, reasons: String) -> Self {
        self.detail = Some(reasons);
        self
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

    /// The kind of error the two families' SDKs name by the status.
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

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = json!({"type": "error", "error": {"type": self.kind(), "code": self.code, "message": self.code}});
        let note = crate::activity::Failed { code: self.code.to_string(), message: self.detail.clone().unwrap_or_else(|| self.code.to_string()) };
        if let Some(detail) = self.detail {
            body["error"]["detail"] = json!(detail);
        }
        if let Some(problems) = self.problems {
            body["error"]["problems"] = problems;
        }
        let mut response = (self.status, Json(body)).into_response();
        response.extensions_mut().insert(note);
        if let Some(served) = self.served {
            response.extensions_mut().insert(*served);
        }
        if self.status == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        if let Some(seconds) = self.retry_after {
            response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/v1/capabilities", get(capabilities))
        .route("/v1/engines", get(crate::engine_info::engines))
        .route("/v1/models", get(completion::list_models))
        .route("/v1/models/:id", get(completion::model))
        .route("/v1/chat/completions", post(completion::chat_completions).layer(DefaultBodyLimit::max(completion::MAX_BODY_BYTES)))
        .route("/v1/messages", post(completion::messages).layer(DefaultBodyLimit::max(completion::MAX_BODY_BYTES)))
        .route("/v1/embeddings", post(crate::embeddings::embeddings).layer(DefaultBodyLimit::max(crate::embeddings::MAX_BODY_BYTES)))
        .route("/v1/audio/transcriptions", post(crate::audio_api::transcriptions).layer(DefaultBodyLimit::max(crate::audio_api::transcription_body_limit(&state))))
        .route("/v1/audio/speech", post(crate::audio_api::speech))
        .route("/v1/audio/accent-phrases", post(crate::audio_api::accent_phrases))
        .route("/v1/audio/voices/:id/icon", get(crate::audio_api::voice_icon))
        .route("/v1/audio/voices/:id/portrait", get(crate::audio_api::voice_portrait))
        .route("/v1/audio/voices/:id/policy", get(crate::audio_api::voice_policy))
        .route("/v1/images/generations", post(crate::image_api::generations))
        .route("/v1/images/edits", post(crate::image_api::edits).layer(DefaultBodyLimit::max(crate::image_api::PICTURE_MAX_BYTES as usize + (1 << 20))))
        .route("/v1/images/background-removal", post(crate::background_removal::remove).layer(DefaultBodyLimit::max(crate::background_removal::IMAGE_MAX_BYTES as usize + (1 << 20))))
        .route("/v1/ocr", post(crate::vision_api::ocr).layer(DefaultBodyLimit::max(crate::vision_api::IMAGE_MAX_BYTES as usize + (1 << 20))))
        .route("/v1/faces", post(crate::vision_api::faces).layer(DefaultBodyLimit::max(crate::vision_api::BATCH_MAX_BYTES as usize + (1 << 20))))
        .route("/v1/clip/image", post(crate::vision_api::clip_image).layer(DefaultBodyLimit::max(crate::vision_api::BATCH_MAX_BYTES as usize + (1 << 20))))
        .route("/v1/clip/text", post(crate::vision_api::clip_text).layer(DefaultBodyLimit::max(crate::vision_api::TEXT_BODY_MAX_BYTES)))
        .route("/v1/dialogue", get(crate::dialogue::dialogue))
        .route("/v1/search", post(crate::search::search).layer(DefaultBodyLimit::max(crate::search::MAX_BODY_BYTES)))
        .route("/v1/jobs", post(crate::job_api::create).layer(DefaultBodyLimit::max(state.files.config().max_file_bytes() as usize + (1 << 20))))
        .route("/v1/windows", post(crate::window_api::open))
        .route("/v1/windows/:id/renew", post(crate::window_api::renew))
        .route("/v1/windows/:id", delete(crate::window_api::close))
        .route("/admin/arbiter", get(crate::window_api::arbiter))
        .merge(crate::admin::routes())
        // A path that is not the router's answers 401 to a caller without a
        // token too, so the paths are not found out by asking.
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "not_found") })
        .layer(middleware::from_fn_with_state(state.clone(), authenticate));
    Router::new().route("/healthz", get(healthz)).merge(protected).with_state(state)
}

async fn healthz() -> Json<serde_json::Value> {
    Json(json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")}))
}

/// The token of a request: `Authorization: Bearer <token>`, or `x-api-key`
/// (what Anthropic's SDKs send). `Authorization` wins when both are there.
fn presented_token(headers: &HeaderMap) -> Option<String> {
    let bearer = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()).and_then(|value| {
        let (scheme, token) = value.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then(|| token.trim().to_string())
    });
    let token = match headers.get(header::AUTHORIZATION) {
        Some(_) => bearer,
        None => headers.get("x-api-key").and_then(|value| value.to_str().ok()).map(|value| value.trim().to_string()),
    };
    token.filter(|token| !token.is_empty() && token.len() <= tokens::MAX_TOKEN_CHARS)
}

/// Who a request is from, for counting the tokens the router refuses: the address that connected,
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
    // A preflight carries no token (the browser does not send one): refused before the token is asked for.
    if let Some(answer) = crate::cors::preflight(request.method(), request.headers()) {
        return answer;
    }
    let address = client_address(&request);
    // An address that has had its tokens refused too often is not looked at for the rest of the minute.
    if let Some(wait) = address.and_then(|address| state.serving.limits.auth_blocked(address)) {
        return ApiError::new(StatusCode::TOO_MANY_REQUESTS, "auth_throttled").retry_after(wait).into_response();
    }
    let refused = |reason: &'static str| {
        if let Some(address) = address {
            let count = state.serving.limits.auth_failed(address);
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
    let found = state.db.run(move |db| tokens::authenticate(db, &token)).await;
    match found {
        // One answer for a token that is not one, one revoked and one
        // mistyped: what is wrong with it is the admin's to look up.
        Ok(None) => refused("refused_token"),
        Ok(Some(record)) => {
            // A page of another origin is not served: no token lists an origin, so a request that carries an
            // `Origin` other than the router's own is refused (a request with no `Origin` is a server's).
            if let Some(refused) = crate::cors::refuse_other_origin(request.headers()) {
                return refused;
            }
            let (route, method) = (request.uri().path().to_string(), request.method().clone());
            let (token_id, token_name) = (record.id.clone(), record.name.clone());
            state.activity.touch(&token_id, crate::util::now_ms());
            request.extensions_mut().insert(Principal(record));
            let started = std::time::Instant::now();
            let mut response = next.run(request).await;
            if crate::activity::is_recorded(&method, &route) {
                let served = response.extensions().get::<crate::activity::Served>().cloned();
                let error = response.extensions().get::<crate::activity::Failed>().map(|failed| crate::activity::ErrorNote { code: failed.code.clone(), message: failed.message.clone() }).or_else(|| crate::activity::status_note(response.status()));
                state.activity.record(crate::activity::Entry {
                    at: crate::util::now_ms(),
                    token_name: Some(token_name),
                    route,
                    row_id: served.as_ref().map(|served| served.row_id.clone()).filter(|row| !row.is_empty()),
                    model: served.as_ref().and_then(|served| served.model.clone()),
                    status: response.status().as_u16(),
                    took_ms: started.elapsed().as_millis() as u64,
                    waited_ms: served.and_then(|served| served.waited_ms),
                    error,
                });
            }
            response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response.headers_mut().append(header::VARY, HeaderValue::from_static("Origin"));
            response
        }
        Err(error) => {
            tracing::error!(%error, "the token table could not be read");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal").into_response()
        }
    }
}

async fn capabilities(State(state): State<AppState>, Extension(Principal(token)): Extension<Principal>) -> Result<Json<crate::capabilities::Capabilities>, ApiError> {
    let (rows, bundles, disabled) = crate::completion::load_tables(&state).await?;
    let search = state.serving.search.as_ref().map(|_| state.liveness.search_reach());
    let heard = crate::row_facts::Heard::of(&state);
    Ok(Json(crate::capabilities::build(&token, &rows, &bundles, &disabled, &state.liveness.snapshot(), &heard, state.public_url.as_deref(), state.serving.upscale.offered(), search)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::liveness::Reach;
    use crate::policy::Policy;
    use axum::body::Body;
    use tower::ServiceExt;

    struct Fixture {
        app: Router,
        db: Db,
        liveness: Arc<Liveness>,
    }

    fn fixture() -> Fixture {
        let db = Db::open_in_memory();
        crate::endpoints::replace(
            &db,
            &crate::endpoints::parse(
                r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "api_key": "UPSTREAM-KEY", "group": "gpu1"},
                    {"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"}]"#,
            )
            .unwrap(),
        )
        .unwrap();
        let liveness = Arc::new(Liveness::default());
        liveness.found("ollama", "http://127.0.0.1:11434", Reach::Up);
        let serving = Arc::new(completion::Serving::new(ai_router_core::http::Clients::new().unwrap().llm(), crate::windows::test_groups(), Default::default()));
        let app = router(AppState::testing(db.clone(), liveness.clone(), serving));
        Fixture { app, db, liveness }
    }

    async fn call(app: &Router, path: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, serde_json::Value) {
        let mut request = Request::builder().uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = app.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
        (parts.status, parts.headers, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    #[tokio::test]
    async fn healthz_needs_no_token() {
        let f = fixture();
        let (status, _, body) = call(&f.app, "/healthz", &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
    }

    /// No token, a wrong one and a revoked one are the same 401; a path the
    /// router does not have is a 401 too without one.
    #[tokio::test]
    async fn everything_else_wants_a_live_token() {
        let f = fixture();
        let (_, secret) = tokens::create(&f.db, "app", Policy::parse(r#"{"models": ["*"], "services": ["llm"]}"#).unwrap()).unwrap();
        let bearer = format!("Bearer {}", secret.expose());

        let (status, headers, body) = call(&f.app, "/v1/capabilities", &[]).await;
        assert_eq!((status, body["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("invalid_token")));
        assert_eq!(headers.get(header::WWW_AUTHENTICATE).unwrap(), "Bearer");
        assert_eq!(call(&f.app, "/v1/capabilities", &[("authorization", "Bearer air_nope")]).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&f.app, "/v1/capabilities", &[("authorization", secret.expose())]).await.0, StatusCode::UNAUTHORIZED, "no scheme");
        assert_eq!(call(&f.app, "/v1/capabilities", &[("authorization", "Basic abc")]).await.0, StatusCode::UNAUTHORIZED);
        // Only the `Bearer` scheme carries a token: a live token under another scheme is no token.
        for scheme in ["Basic", "Token", "Digest", "Bearer:", "Bear"] {
            let under = format!("{scheme} {}", secret.expose());
            assert_eq!(call(&f.app, "/v1/capabilities", &[("authorization", &under)]).await.0, StatusCode::UNAUTHORIZED, "{scheme}");
        }
        assert_eq!(call(&f.app, "/v1/capabilities", &[("authorization", &format!("bearer {}", secret.expose()))]).await.0, StatusCode::OK, "the scheme's case is not looked at");
        assert_eq!(call(&f.app, "/v1/nothing", &[]).await.0, StatusCode::UNAUTHORIZED);

        let (status, headers, _) = call(&f.app, "/v1/capabilities", &[("authorization", &bearer)]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
        assert_eq!(call(&f.app, "/v1/capabilities", &[("authorization", &bearer.to_uppercase())]).await.0, StatusCode::UNAUTHORIZED, "a token is case-sensitive");
        assert_eq!(call(&f.app, "/v1/capabilities", &[("x-api-key", secret.expose())]).await.0, StatusCode::OK, "Anthropic's header");
        assert_eq!(call(&f.app, "/v1/capabilities", &[("authorization", "Bearer air_nope"), ("x-api-key", secret.expose())]).await.0, StatusCode::UNAUTHORIZED, "Authorization wins");
        assert_eq!(call(&f.app, "/v1/nothing", &[("authorization", &bearer)]).await.1.get(header::CONTENT_TYPE).unwrap(), "application/json");
        assert_eq!(call(&f.app, "/v1/nothing", &[("authorization", &bearer)]).await.0, StatusCode::NOT_FOUND);

        tokens::revoke(&f.db, "app").unwrap();
        let (status, _, body) = call(&f.app, "/v1/capabilities", &[("authorization", &bearer)]).await;
        assert_eq!((status, body["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("invalid_token")), "a revoked token is refused at once, with the same answer");
    }

    /// An address whose tokens are refused over and over is not looked at for the rest of the minute
    /// (429 before the token table is read); another address, and a good token from a quiet one, are
    /// not held back (RS-13). The address is the peer's, or the client the proxy in front names when
    /// the peer is this machine.
    #[tokio::test]
    async fn an_address_that_is_refused_over_and_over_is_throttled() {
        let f = fixture();
        let (_, secret) = tokens::create(&f.db, "app", Policy::parse(r#"{"models": ["*"], "services": ["llm"]}"#).unwrap()).unwrap();
        let bearer = format!("Bearer {}", secret.expose());
        let from = |peer: &str, headers: &[(&str, &str)]| {
            let mut request = Request::builder().uri("/v1/capabilities").extension(axum::extract::ConnectInfo(format!("{peer}:5000").parse::<std::net::SocketAddr>().unwrap()));
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            let app = f.app.clone();
            async move { app.oneshot(request.body(Body::empty()).unwrap()).await.unwrap().status() }
        };
        for _ in 0..crate::limits::AUTH_FAILURES_PER_MINUTE {
            assert_eq!(from("203.0.113.9", &[("authorization", "Bearer air_nope")]).await, StatusCode::UNAUTHORIZED);
        }
        // The next one is told to wait, even with a token that would have been taken: the router does not look.
        assert_eq!(from("203.0.113.9", &[("authorization", &bearer)]).await, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(from("203.0.113.9", &[]).await, StatusCode::TOO_MANY_REQUESTS);
        // Another address is as it was.
        assert_eq!(from("203.0.113.10", &[("authorization", &bearer)]).await, StatusCode::OK);
        // Behind the proxy on this machine, the client is the one the proxy names (the last it added), not the proxy.
        assert_eq!(from("127.0.0.1", &[("authorization", &bearer), ("x-forwarded-for", "1.2.3.4, 203.0.113.9")]).await, StatusCode::TOO_MANY_REQUESTS, "the throttled client, seen through the proxy");
        assert_eq!(from("127.0.0.1", &[("authorization", &bearer), ("x-forwarded-for", "203.0.113.9, 198.51.100.7")]).await, StatusCode::OK, "a client of its own (a forged first entry is not read)");
        // A peer that is not this machine is not believed about its forwarding.
        assert_eq!(from("203.0.113.11", &[("authorization", &bearer), ("x-forwarded-for", "203.0.113.9")]).await, StatusCode::OK);
        // A request with no known peer (a test) is not counted.
        for _ in 0..40 {
            assert_eq!(call(&f.app, "/v1/capabilities", &[]).await.0, StatusCode::UNAUTHORIZED);
        }
    }

    /// The same table gives two tokens two answers, by their policies; and
    /// the answer is what the liveness round found.
    #[tokio::test]
    async fn capabilities_are_cut_to_the_tokens_policy() {
        let f = fixture();
        let (_, wide) = tokens::create(&f.db, "wide", Policy::parse(r#"{"models": ["*"], "services": ["llm", "ocr"]}"#).unwrap()).unwrap();
        let (_, narrow) = tokens::create(&f.db, "narrow", Policy::parse(r#"{"models": ["ocr"], "services": ["ocr"]}"#).unwrap()).unwrap();
        let ids = |body: &serde_json::Value| body["rows"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let get = |secret: &tokens::Secret| {
            let header = format!("Bearer {}", secret.expose());
            let app = f.app.clone();
            async move { call(&app, "/v1/capabilities", &[("authorization", &header)]).await }
        };
        let (_, _, wide_body) = get(&wide).await;
        let (_, _, narrow_body) = get(&narrow).await;
        assert_eq!(ids(&wide_body), ["local", "ocr"]);
        assert_eq!(ids(&narrow_body), ["ocr"]);
        assert_eq!(wide_body["rows"][0]["state"], "up");
        assert_eq!(wide_body["rows"][1]["state"], "unknown");
        assert_eq!(narrow_body["token"]["name"], "narrow");
        assert!(!wide_body.to_string().contains("UPSTREAM-KEY"));

        // The table changes while the server runs (the admin CLI): the next
        // answer is the new table, and the round's later finding is shown.
        crate::endpoints::replace(&f.db, &crate::endpoints::parse(r#"[{"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"}]"#).unwrap()).unwrap();
        f.liveness.found("yomitoku", "http://127.0.0.1:8601", Reach::Down);
        let (_, _, again) = get(&wide).await;
        assert_eq!(ids(&again), ["ocr"]);
        assert_eq!(again["rows"][0]["state"], "down");
    }
}
