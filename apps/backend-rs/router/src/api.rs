//! The HTTP side: `GET /healthz` without a token, and everything else behind
//! the token layer. The compatible API, the windows and the turns come in the
//! steps after this one (ai-router-2026-11-01.md section 6).

use crate::db::Db;
use crate::liveness::Liveness;
use crate::tokens::{self, TokenRecord, MAX_TOKEN_CHARS};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Json, Router};
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub liveness: Arc<Liveness>,
    pub public_url: Option<String>,
}

/// The token a request carried, found by the token layer: what a handler asks
/// for with `Extension<Principal>`.
#[derive(Clone)]
pub struct Principal(pub TokenRecord);

/// An error answer: a status and a code. The message is the code, not a
/// sentence: a caller decides by it, and a screen words it.
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str) -> Self {
        Self { status, code }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = (self.status, Json(json!({"error": {"code": self.code}}))).into_response();
        if self.status == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/v1/capabilities", get(capabilities))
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
    token.filter(|token| !token.is_empty() && token.len() <= MAX_TOKEN_CHARS)
}

async fn authenticate(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    let Some(token) = presented_token(request.headers()) else {
        return ApiError::new(StatusCode::UNAUTHORIZED, "invalid_token").into_response();
    };
    match state.db.run(move |db| tokens::authenticate(db, &token)).await {
        // One answer for a token that is not one, one revoked and one
        // mistyped: what is wrong with it is the admin's to look up.
        Ok(None) => ApiError::new(StatusCode::UNAUTHORIZED, "invalid_token").into_response(),
        Ok(Some(record)) => {
            request.extensions_mut().insert(Principal(record));
            let mut response = next.run(request).await;
            response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }
        Err(error) => {
            tracing::error!(%error, "the token table could not be read");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal").into_response()
        }
    }
}

async fn capabilities(State(state): State<AppState>, Extension(Principal(token)): Extension<Principal>) -> Result<Json<crate::capabilities::Capabilities>, ApiError> {
    let tables = state
        .db
        .run(|db| Ok((crate::endpoints::load(db)?, crate::bundles::load(db)?)))
        .await
        .map_err(|error| {
            tracing::error!(%error, "the endpoint table could not be read");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        })?;
    let (rows, bundles) = tables;
    Ok(Json(crate::capabilities::build(&token, &rows, &bundles, &state.liveness.snapshot(), state.public_url.as_deref())))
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
        let app = router(AppState { db: db.clone(), liveness: liveness.clone(), public_url: None });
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
