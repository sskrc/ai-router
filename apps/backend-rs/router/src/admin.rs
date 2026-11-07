//! The admin API: what the admin screen (`apps/ai-router-admin`) and anything
//! else of the admin's reads and changes under `/admin/...`
//! (ai-router-admin-2026-11-01.md, ai-router-2026-11-01.md sections 5 and 6).
//!
//! | Path | |
//! | --- | --- |
//! | `GET /admin/tokens` | every token, revoked ones too, with its policy |
//! | `POST /admin/tokens` | `{name, policy}` makes one; the answer carries the secret, once |
//! | `PUT /admin/tokens/{id}/policy` | `{policy}` replaces a live token's policy |
//! | `DELETE /admin/tokens/{id}` | revokes it |
//! | `GET /admin/endpoints` | the table with its keys taken out, and what the liveness round found |
//! | `PUT /admin/endpoints` | `{rows}` replaces the table |
//! | `GET`/`PUT /admin/bundles` | the bundles |
//!
//! (`GET /admin/arbiter` is the arbiter's, `window_api`.)
//!
//! Only a token whose policy has `admin` gets in (`admin_only`). Each change
//! is the function the admin CLI calls (`tokens`, `endpoints`, `bundles`): the
//! two ways in share one reading and one set of checks, and a change either
//! makes is seen by the next request of the other.
//!
//! A secret leaves the router in one place: the answer that makes a token. A
//! row's key is never in an answer: a row that has one shows `api_key: ""`, and
//! sent back the same way it keeps its key (below).

use crate::api::{ApiError, AppState, Principal};
use crate::bundles;
use crate::db::Db;
use crate::endpoints;
use crate::error::Error;
use crate::liveness::Reach;
use crate::policy::Policy;
use crate::tokens::{self, TokenRecord};
use axum::body::Bytes;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};
use ai_router_core::config::{row_reach, AiEndpoint};
use ai_router_core::llm_bundles::ModelBundle;
use ai_router_core::settings::SettingValue;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

/// The routes, to be merged into the router behind the token layer.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/tokens", get(list_tokens).post(create_token))
        .route("/admin/tokens/:id", delete(revoke_token))
        .route("/admin/tokens/:id/policy", put(set_policy))
        .route("/admin/session-key/rotate", post(rotate_session_key))
        .route("/admin/endpoints", get(show_endpoints).put(replace_endpoints))
        .route("/admin/bundles", get(show_bundles).put(replace_bundles))
        .layer(middleware::from_fn(admin_only))
}

/// Whether the token may read and change what the router holds.
pub fn require_admin(token: &TokenRecord) -> Result<(), ApiError> {
    if token.policy.admin {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::FORBIDDEN, "admin_required"))
    }
}

/// Runs inside the token layer, which has put the token in the request.
async fn admin_only(request: Request, next: Next) -> Response {
    match request.extensions().get::<Principal>().map(|principal| require_admin(&principal.0)) {
        Some(Ok(())) => next.run(request).await,
        Some(Err(refused)) => refused.into_response(),
        None => ApiError::new(StatusCode::UNAUTHORIZED, "invalid_token").into_response(),
    }
}

/// What a store function failed with, as an answer: what the admin gave that
/// is not usable (`code`, with the store's reasons as `detail`), what they
/// named that is not there, or the router's own trouble (logged, not said).
fn failed(error: Error, code: &'static str) -> ApiError {
    match error {
        Error::Invalid(reasons) => ApiError::new(StatusCode::BAD_REQUEST, code).detail(reasons),
        Error::NotFound(_) => ApiError::new(StatusCode::NOT_FOUND, "not_found"),
        other => {
            tracing::error!(error = %other, "the admin API could not read or write the database");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    }
}

fn read_body<T: DeserializeOwned>(body: &Bytes) -> Result<T, ApiError> {
    serde_json::from_slice(body).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "invalid_json"))
}

/// A token as the admin sees it: never the secret or its hash.
fn token_json(record: &TokenRecord) -> Value {
    json!({"id": record.id, "name": record.name, "created_at": record.created_at, "revoked_at": record.revoked_at, "policy": record.policy})
}

/// A policy as the admin wrote it: the token layer's own reading, so
/// `max_class` without `default_class` means the same here as in a file.
fn read_policy(policy: &Value) -> Result<Policy, ApiError> {
    Policy::parse(&policy.to_string()).map_err(|error| failed(error, "invalid_policy"))
}

async fn list_tokens(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let tokens = state.db.run(tokens::list).await.map_err(|error| failed(error, "invalid_token_request"))?;
    Ok(Json(json!({"tokens": tokens.iter().map(token_json).collect::<Vec<_>>()})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateToken {
    name: String,
    #[serde(default)]
    policy: Value,
}

async fn create_token(State(state): State<AppState>, body: Bytes) -> Result<Response, ApiError> {
    let request: CreateToken = read_body(&body)?;
    let policy = read_policy(&if request.policy.is_null() { json!({}) } else { request.policy })?;
    let (record, secret) = state.db.run(move |db| tokens::create(db, &request.name, policy)).await.map_err(|error| failed(error, "invalid_token_request"))?;
    Ok((StatusCode::CREATED, Json(json!({"token": token_json(&record), "secret": secret.expose()}))).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetPolicy {
    policy: Value,
}

/// The token a request carries cannot be revoked, or lose `admin`, through
/// itself: the router would be left with no way to say so but the CLI.
fn own_token() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "own_token")
}

async fn set_policy(State(state): State<AppState>, Extension(Principal(caller)): Extension<Principal>, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: SetPolicy = read_body(&body)?;
    let policy = read_policy(&request.policy)?;
    if id == caller.id && !policy.admin {
        return Err(own_token());
    }
    let record = state.db.run(move |db| tokens::set_policy(db, &id, policy)).await.map_err(|error| failed(error, "invalid_policy"))?;
    Ok(Json(json!({"token": token_json(&record)})))
}

/// `POST /admin/session-key/rotate`: a new key for the short tokens. Every short token made before is
/// refused from the next request (the way to end all of them at once; one at a time is the revoking of
/// the token they stand on).
async fn rotate_session_key(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let generation = state.db.run(|db| db.rotate_session_key()).await.map_err(|error| failed(error, "invalid_token_request"))?;
    Ok(Json(json!({"generation": generation})))
}

async fn revoke_token(State(state): State<AppState>, Extension(Principal(caller)): Extension<Principal>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    if id == caller.id {
        return Err(own_token());
    }
    let record = state.db.run(move |db| tokens::revoke_id(db, &id)).await.map_err(|error| failed(error, "invalid_token_request"))?;
    Ok(Json(json!({"token": token_json(&record)})))
}

/// What a round said went wrong with a row, as the admin reads it. A server
/// that is sent a bad key may name the key in its answer (OpenAI's error
/// shows it, partly masked): on a row that has one, only what comes before the
/// first `": "` is said (`HTTP 401 Unauthorized`), which is the part that
/// tells what is wrong. The text is cut at 300 characters.
fn status_error(error: &str, row: &AiEndpoint) -> String {
    let said = if row.api_key.is_some() { error.split(": ").next().unwrap_or_default() } else { error };
    said.chars().take(300).collect()
}

/// What the last liveness round found of each row, in the table's order.
fn status_json(state: &AppState, rows: &[AiEndpoint]) -> Value {
    Value::Array(
        rows.iter()
            .map(|row| {
                let health = state.liveness.health_of(&row.service, &row.url);
                json!({
                    "id": row.id,
                    "service": row.service,
                    "reach": row_reach(&row.url),
                    "liveness": health.as_ref().map_or(Reach::Unknown, |health| health.state),
                    "latency_ms": health.as_ref().and_then(|health| health.latency_ms),
                    "error": health.as_ref().and_then(|health| health.error.as_deref()).map(|error| status_error(error, row)),
                    "busy": health.as_ref().and_then(|health| health.busy),
                    "loaded": health.as_ref().and_then(|health| health.loaded),
                })
            })
            .collect(),
    )
}

async fn show_endpoints(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = state.db.run(endpoints::load).await.map_err(|error| failed(error, "invalid_endpoints"))?;
    let status = status_json(&state, &rows);
    Ok(Json(json!({"rows": rows.redacted(), "status": status, "checked_at": state.liveness.snapshot().checked_at})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplaceEndpoints {
    rows: Vec<Value>,
}

/// The rows to keep: `rows` as read from the body (`raw` is what the body said
/// of each, before it was read), with the keys of the rows that were sent back
/// as they were shown. A row's key is kept when the body gives `api_key: ""`
/// and the row of that id in `current` is still at the same URL (a key goes to
/// the URL it was given for: a row moved to another one has to be given its key
/// again). A key left out of the row is removed; a key written is the new key.
fn keep_keys(mut rows: Vec<AiEndpoint>, raw: &[Value], current: &[AiEndpoint]) -> Vec<AiEndpoint> {
    for (row, raw) in rows.iter_mut().zip(raw) {
        let sent_back = raw.get("api_key").and_then(Value::as_str).is_some_and(|key| key.trim().is_empty());
        if !sent_back {
            continue;
        }
        let before = current.iter().find(|before| before.id.is_some() && before.id == row.id);
        if let Some(before) = before.filter(|before| before.url == row.url) {
            row.api_key = before.api_key.clone();
        }
    }
    rows
}

async fn replace_endpoints(State(state): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: ReplaceEndpoints = read_body(&body)?;
    let text = Value::Array(request.rows.clone()).to_string();
    let (imported, lost, rows) = state
        .db
        .run(move |db: &Db| {
            let current = endpoints::load(db)?;
            let rows = keep_keys(endpoints::parse(&text)?, &request.rows, &current);
            let imported = endpoints::replace(db, &rows)?;
            let lost = bundles::lost_members(&bundles::load(db)?, &rows);
            Ok((imported, lost, rows))
        })
        .await
        .map_err(|error| failed(error, "invalid_endpoints"))?;
    Ok(Json(json!({
        "rows": rows.redacted(),
        "status": status_json(&state, &rows),
        "imported": {"rows": imported.rows, "per_service": imported.per_service},
        "bundles_losing_rows": lost.into_iter().map(|(bundle, missing)| json!({"bundle": bundle, "missing": missing})).collect::<Vec<_>>(),
    })))
}

fn bundle_json(bundle: &ModelBundle) -> Value {
    json!({"id": bundle.id, "label": bundle.label, "members": bundle.members})
}

async fn show_bundles(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let bundles = state.db.run(bundles::load).await.map_err(|error| failed(error, "invalid_bundles"))?;
    Ok(Json(json!({"bundles": bundles.iter().map(bundle_json).collect::<Vec<_>>()})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplaceBundles {
    bundles: Vec<Value>,
}

async fn replace_bundles(State(state): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: ReplaceBundles = read_body(&body)?;
    let text = Value::Array(request.bundles).to_string();
    let saved = state
        .db
        .run(move |db| {
            let parsed = bundles::parse(&text, &endpoints::load(db)?)?;
            bundles::replace(db, &parsed)?;
            Ok(parsed)
        })
        .await
        .map_err(|error| failed(error, "invalid_bundles"))?;
    Ok(Json(json!({"bundles": saved.iter().map(bundle_json).collect::<Vec<_>>()})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Answer, Env};
    use serde_json::json;

    const ADMIN: &str = r#"{"admin": true, "services": ["llm"], "models": ["*"]}"#;
    const APP: &str = r#"{"services": ["llm"], "models": ["*"]}"#;

    fn table() -> Value {
        json!([
            {"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1", "api_key": "UPSTREAM-KEY"},
            {"service": "openai", "url": "https://x.example.com/v1", "model": "gemma4", "id": "cloud", "group": "cloud", "api_key": "CLOUD-KEY"},
            {"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"}
        ])
    }

    async fn put(env: &Env, token: &str, path: &str, body: Value) -> Answer {
        env.send(token, "PUT", path, &[], Some("application/json"), body.to_string().into_bytes()).await
    }

    #[tokio::test]
    async fn only_an_admin_token_gets_in() {
        let env = Env::new(table());
        let app = env.token("app", APP);
        for (method, path) in [("GET", "/admin/tokens"), ("POST", "/admin/tokens"), ("DELETE", "/admin/tokens/x"), ("PUT", "/admin/tokens/x/policy"), ("GET", "/admin/endpoints"), ("PUT", "/admin/endpoints"), ("GET", "/admin/bundles"), ("PUT", "/admin/bundles")] {
            let answer = env.send(&app, method, path, &[], Some("application/json"), b"{}".to_vec()).await;
            assert_eq!((answer.status, answer.code().as_str()), (StatusCode::FORBIDDEN, "admin_required"), "{method} {path}");
        }
        assert_eq!(env.get("air_wrong", "/admin/tokens").await.status, StatusCode::UNAUTHORIZED);
        let admin = env.token("admin", ADMIN);
        assert_eq!(env.get(&admin, "/admin/tokens").await.status, StatusCode::OK);
        assert_eq!(env.get(&app, "/admin/arbiter").await.status, StatusCode::FORBIDDEN, "the arbiter's route asks the same");
        assert_eq!(env.get(&admin, "/admin/arbiter").await.status, StatusCode::OK);
    }

    /// The secret is in the answer that makes the token and nowhere else; the
    /// token works at once; a revoked one stops at once.
    #[tokio::test]
    async fn a_token_is_made_listed_changed_and_revoked() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let made = env.post_json(&admin, "/admin/tokens", &[], json!({"name": "chat", "policy": {"models": ["*"], "services": ["llm"], "max_class": "user_job"}})).await;
        assert_eq!(made.status, StatusCode::CREATED);
        let secret = made.json()["secret"].as_str().unwrap().to_string();
        let id = made.json()["token"]["id"].as_str().unwrap().to_string();
        assert!(secret.starts_with("air_"));
        assert_eq!(made.json()["token"]["policy"]["default_class"], "user_job", "the policy is read as a file's is");
        assert!(!made.json()["token"].to_string().contains(&secret));
        let before = env.get(&secret, "/v1/capabilities").await;
        assert_eq!(before.status, StatusCode::OK);
        assert_eq!(before.json()["rows"].as_array().unwrap().len(), 1, "the cloud row is not for a token that may not use hosted APIs");

        let listed = env.get(&admin, "/admin/tokens").await;
        assert!(!listed.text().contains(&secret), "the list never carries a secret");
        assert!(!listed.text().contains("hash"));
        let names: Vec<_> = listed.json()["tokens"].as_array().unwrap().iter().map(|token| token["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["admin", "chat"]);

        let changed = put(&env, &admin, &format!("/admin/tokens/{id}/policy"), json!({"policy": {"models": ["local", "cloud"], "services": ["llm"], "external_providers": true}})).await;
        assert_eq!(changed.status, StatusCode::OK, "{}", changed.text());
        let caps = env.get(&secret, "/v1/capabilities").await.json();
        assert_eq!(caps["rows"].as_array().unwrap().len(), 2, "the next request has the new policy, and with it the cloud row");
        assert_eq!(caps["token"]["external_providers"], true);
        assert!(!changed.text().contains(&secret));

        let revoked = env.delete(&admin, &format!("/admin/tokens/{id}")).await;
        assert_eq!(revoked.status, StatusCode::OK);
        assert!(revoked.json()["token"]["revoked_at"].is_i64());
        assert_eq!(env.get(&secret, "/v1/capabilities").await.status, StatusCode::UNAUTHORIZED);
        assert_eq!(env.delete(&admin, &format!("/admin/tokens/{id}")).await.status, StatusCode::NOT_FOUND, "nothing to revoke twice");
        assert_eq!(put(&env, &admin, &format!("/admin/tokens/{id}/policy"), json!({"policy": {}})).await.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn what_is_not_usable_is_refused_with_its_reasons_and_changes_nothing() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let refused = env.post_json(&admin, "/admin/tokens", &[], json!({"name": "x", "policy": {"rate_per_minute": 0, "cors_origins": ["https://a.example/path"]}})).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_policy"));
        let detail = refused.json()["error"]["detail"].as_str().unwrap().to_string();
        assert!(detail.contains("rate_per_minute") && detail.contains("cors_origins"), "{detail}");
        assert_eq!(env.post_json(&admin, "/admin/tokens", &[], json!({"name": "x", "policy": {"typo": 1}})).await.code(), "invalid_policy");
        assert_eq!(env.post_json(&admin, "/admin/tokens", &[], json!({"policy": {}})).await.code(), "invalid_json", "a body that is not one");
        assert_eq!(env.post_json(&admin, "/admin/tokens", &[], json!({"name": "  "})).await.code(), "invalid_token_request");
        env.post_json(&admin, "/admin/tokens", &[], json!({"name": "dup"})).await;
        let twice = env.post_json(&admin, "/admin/tokens", &[], json!({"name": "dup"})).await;
        assert_eq!((twice.status, twice.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_token_request"));
        let listed = env.get(&admin, "/admin/tokens").await.json();
        assert_eq!(listed["tokens"].as_array().unwrap().len(), 2, "only the admin and dup");
        let sent = env.send(&admin, "POST", "/admin/tokens", &[], Some("application/json"), b"not json".to_vec()).await;
        assert_eq!(sent.code(), "invalid_json");
    }

    /// The admin cannot lock the router out through the token it is using.
    #[tokio::test]
    async fn the_calling_token_is_not_revoked_or_stripped_of_admin_by_itself() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let me = env.get(&admin, "/admin/tokens").await.json()["tokens"][0]["id"].as_str().unwrap().to_string();
        let revoked = env.delete(&admin, &format!("/admin/tokens/{me}")).await;
        assert_eq!((revoked.status, revoked.code().as_str()), (StatusCode::CONFLICT, "own_token"));
        let stripped = put(&env, &admin, &format!("/admin/tokens/{me}/policy"), json!({"policy": {"models": ["*"]}})).await;
        assert_eq!((stripped.status, stripped.code().as_str()), (StatusCode::CONFLICT, "own_token"));
        let kept = put(&env, &admin, &format!("/admin/tokens/{me}/policy"), json!({"policy": {"admin": true, "models": ["*"]}})).await;
        assert_eq!(kept.status, StatusCode::OK, "its other fields are its own to change");
        assert_eq!(env.get(&admin, "/admin/tokens").await.status, StatusCode::OK);
    }

    #[tokio::test]
    async fn the_table_is_shown_without_keys_and_a_row_sent_back_keeps_its_key() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        env.found("ollama", "http://127.0.0.1:11434", Reach::Up);
        let shown = env.get(&admin, "/admin/endpoints").await;
        assert!(!shown.text().contains("UPSTREAM-KEY") && !shown.text().contains("CLOUD-KEY"), "no key in an answer");
        let body = shown.json();
        assert_eq!(body["rows"][0]["api_key"], "", "a row that has a key shows an empty one");
        assert!(body["rows"][2].get("api_key").is_none(), "a row without one shows none");
        assert_eq!(body["status"][0]["liveness"], "up");
        assert_eq!(body["status"][1]["reach"], "hosted_api");
        assert_eq!(body["status"][2]["liveness"], "unknown");

        // Sent back as it was shown (an edit of the model of the first row).
        let mut rows = body["rows"].clone();
        rows[0]["model"] = json!("gemma4:e4b");
        let saved = put(&env, &admin, "/admin/endpoints", json!({"rows": rows})).await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.text());
        assert!(!saved.text().contains("UPSTREAM-KEY"));
        let stored = crate::endpoints::load(&env.db).unwrap();
        assert_eq!(stored[0].model.as_deref(), Some("gemma4:e4b"));
        assert_eq!(stored[0].api_key.as_deref(), Some("UPSTREAM-KEY"), "the key stays");
        assert_eq!(stored[1].api_key.as_deref(), Some("CLOUD-KEY"));
        assert_eq!(saved.json()["imported"]["rows"], 3);
    }

    /// A server's answer to a bad key may name the key (OpenAI's does, masked):
    /// the screen is told what is wrong, not what the server echoed of the key.
    #[test]
    fn what_a_server_said_of_a_key_is_not_passed_on() {
        let keyed = AiEndpoint { api_key: Some("sk-DEMO-SECRET-KEY-123".to_string()), ..AiEndpoint::new("openai", "https://x.example.com/v1", "cloud") };
        let bare = AiEndpoint::new("ollama", "http://127.0.0.1:11434", "gpu1");
        let said = "HTTP 401 Unauthorized: Incorrect API key provided: sk-DEMO-**********-123. You can find your API key at ...";
        assert_eq!(status_error(said, &keyed), "HTTP 401 Unauthorized");
        assert_eq!(status_error(said, &bare), said, "a row with no key has nothing to hide");
        assert_eq!(status_error("error sending request for url (https://x.example.com/v1)", &keyed), "error sending request for url (https://x.example.com/v1)");
        assert_eq!(status_error(&"x".repeat(1000), &bare).len(), 300);
    }

    #[tokio::test]
    async fn a_key_is_replaced_removed_or_not_carried_to_another_url() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let mut rows = env.get(&admin, "/admin/endpoints").await.json()["rows"].clone();
        rows[0]["api_key"] = json!("NEW-KEY");
        rows[1].as_object_mut().unwrap().remove("api_key");
        let saved = put(&env, &admin, "/admin/endpoints", json!({"rows": rows})).await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.text());
        let stored = crate::endpoints::load(&env.db).unwrap();
        assert_eq!(stored[0].api_key.as_deref(), Some("NEW-KEY"), "a key written is the new key");
        assert_eq!(stored[1].api_key, None, "a key left out is removed");

        // The first row moves to another URL and is sent back with its blank key: the key does not follow.
        let mut rows = env.get(&admin, "/admin/endpoints").await.json()["rows"].clone();
        rows[0]["url"] = json!("http://10.0.0.9:11434");
        let saved = put(&env, &admin, "/admin/endpoints", json!({"rows": rows})).await;
        assert_eq!(saved.status, StatusCode::OK);
        assert_eq!(crate::endpoints::load(&env.db).unwrap()[0].api_key, None);
    }

    #[tokio::test]
    async fn a_table_that_is_not_usable_is_refused_whole_and_a_lost_row_is_said() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let bundled = put(&env, &admin, "/admin/bundles", json!({"bundles": [{"id": "gemma", "label": "Gemma", "members": ["local", "cloud"]}]})).await;
        assert_eq!(bundled.status, StatusCode::OK, "{}", bundled.text());
        for bad in [json!({"rows": []}), json!({"rows": [{"service": "weather", "url": "http://x"}]}), json!({"rows": "x"}), json!({"rows": [{"service": "ollama", "url": ""}]})] {
            let refused = put(&env, &admin, "/admin/endpoints", bad.clone()).await;
            assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{bad}");
            assert!(refused.code() == "invalid_endpoints" || refused.code() == "invalid_json", "{}", refused.text());
        }
        assert_eq!(crate::endpoints::load(&env.db).unwrap().len(), 3, "a refused table changes nothing");
        let smaller = put(&env, &admin, "/admin/endpoints", json!({"rows": [{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}]})).await;
        assert_eq!(smaller.status, StatusCode::OK);
        assert_eq!(smaller.json()["bundles_losing_rows"], json!([{"bundle": "gemma", "missing": ["cloud"]}]));
    }

    #[tokio::test]
    async fn bundles_are_read_and_replaced_by_the_cli_checks() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        assert_eq!(env.get(&admin, "/admin/bundles").await.json()["bundles"], json!([]));
        let saved = put(&env, &admin, "/admin/bundles", json!({"bundles": [{"id": "gemma", "members": ["local", "cloud", "cloud"]}]})).await;
        assert_eq!(saved.json()["bundles"], json!([{"id": "gemma", "label": null, "members": ["local", "cloud"]}]));
        assert_eq!(env.get(&admin, "/admin/bundles").await.json()["bundles"][0]["id"], "gemma");
        for bad in [json!({"bundles": [{"id": "x", "members": ["nobody"]}]}), json!({"bundles": [{"id": "local", "members": ["cloud"]}]}), json!({"bundles": [{"id": "x", "members": ["ocr"]}]})] {
            let refused = put(&env, &admin, "/admin/bundles", bad.clone()).await;
            assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_bundles"), "{bad}");
        }
        assert_eq!(env.get(&admin, "/admin/bundles").await.json()["bundles"].as_array().unwrap().len(), 1, "a refused list changes nothing");
        let none = put(&env, &admin, "/admin/bundles", json!({"bundles": []})).await;
        assert_eq!(none.json()["bundles"], json!([]), "a list may be emptied");
    }
}
