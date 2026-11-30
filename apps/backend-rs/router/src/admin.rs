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
//! | `PUT /admin/tokens/{id}/disabled` | `{disabled}` turns a live token off for a time, or on again (its secret stays) |
//! | `GET /admin/endpoints` | the table with its keys taken out, and what the liveness round found |
//! | `PUT /admin/endpoints` | `{rows}` replaces the table |
//! | `GET`/`PUT /admin/bundles` | the bundles |
//! | `POST /admin/models/discover` | `{service?, url, api_key?, row_id?}`: the models a server lists (`service` left out: the kinds are tried in turn and the answer says which) |
//! | `POST /admin/models/check` | `{row_id, part}`: tries the row's model by calling it (its thinking, an image, its window once loaded) and keeps what was found (`model_checks`) |
//! | `POST /admin/endpoints/unload` | `{row_id}`: asks the row's server to let go of its model |
//! | `POST /admin/endpoints/rename` | `{from, to}`: gives a row another id (its name in the API), and the bundles, policies and results that name it |
//! | `POST`/`GET`/`DELETE /admin/benchmarks` | starts a measurement of the rows, reads the latest results, stops the run (`benchmark`) |
//! | `GET /admin/docs` | the documents, as Markdown, that the screen shows (`admin_docs`) |
//! | `GET /admin/activity` | the latest calls: who, which route, which row and model, how it ended, how long (`activity`) |
//! | `GET /admin/gpus` | each GPU group: its memory, and the models loaded on it with their time and use |
//! | `GET`/`PUT /admin/disabled` | the GPU groups, rows and bundles turned off for a time; `{kind, name, disabled}` turns one off or on (`disabled`) |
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
//! sent back the same way it keeps its key (below). The key of a discovery
//! (`api_key` of the body, or the saved key of `row_id`) goes to the URL asked and
//! is in no answer and no log line (admin-models-discover-unload-2026-11-16.md).

use crate::api::{ApiError, AppState, Principal};
use crate::benchmark::StartError;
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
use ai_router_core::config::{redacted, row_reach, AiEndpoint};
use ai_router_core::llm_bundles::ModelBundle;
use llm_wire::http::{ListFailure, MODEL_LIST_MAX_MODELS};
use llm_wire::llm::{LlmProvider, LlmServer, Release};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

/// The routes, to be merged into the router behind the token layer.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/tokens", get(list_tokens).post(create_token))
        .route("/admin/tokens/:id", delete(revoke_token))
        .route("/admin/tokens/:id/policy", put(set_policy))
        .route("/admin/tokens/:id/disabled", put(set_token_disabled))
        .route("/admin/endpoints", get(show_endpoints).put(replace_endpoints))
        .route("/admin/bundles", get(show_bundles).put(replace_bundles))
        .route("/admin/models/discover", post(discover_models))
        .route("/admin/models/check", post(check_model))
        .route("/admin/endpoints/unload", post(unload_endpoint))
        .route("/admin/endpoints/rename", post(rename_endpoint))
        .route("/admin/benchmarks", get(show_benchmarks).post(start_benchmark).delete(stop_benchmark))
        .route("/admin/docs", get(crate::admin_docs::show))
        .route("/admin/activity", get(show_activity))
        .route("/admin/gpus", get(show_gpus))
        .route("/admin/disabled", get(show_disabled).put(set_disabled))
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
fn token_json(record: &TokenRecord, last_used_at: Option<i64>) -> Value {
    json!({"id": record.id, "name": record.name, "created_at": record.created_at, "revoked_at": record.revoked_at, "disabled_at": record.disabled_at, "policy": record.policy, "last_used_at": last_used_at})
}

/// A policy as the admin wrote it: the token layer's own reading, so
/// `max_class` without `default_class` means the same here as in a file.
fn read_policy(policy: &Value) -> Result<Policy, ApiError> {
    Policy::parse(&policy.to_string()).map_err(|error| failed(error, "invalid_policy"))
}

async fn list_tokens(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let tokens = state.db.run(tokens::list).await.map_err(|error| failed(error, "invalid_token_request"))?;
    Ok(Json(json!({"tokens": tokens.iter().map(|record| token_json(record, state.activity.last_used(&record.id))).collect::<Vec<_>>()})))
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
    Ok((StatusCode::CREATED, Json(json!({"token": token_json(&record, None), "secret": secret.expose()}))).into_response())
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
    Ok(Json(json!({"token": token_json(&record, state.activity.last_used(&record.id))})))
}

async fn revoke_token(State(state): State<AppState>, Extension(Principal(caller)): Extension<Principal>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    if id == caller.id {
        return Err(own_token());
    }
    let record = state.db.run(move |db| tokens::revoke_id(db, &id)).await.map_err(|error| failed(error, "invalid_token_request"))?;
    Ok(Json(json!({"token": token_json(&record, state.activity.last_used(&record.id))})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetDisabled {
    disabled: bool,
}

/// `PUT /admin/tokens/{id}/disabled`: the token is refused from its next request
/// while it is off, and works again, with the same secret, once it is on. The
/// calling token is not turned off through itself (`409 own_token`), as it is
/// not revoked.
async fn set_token_disabled(State(state): State<AppState>, Extension(Principal(caller)): Extension<Principal>, Path(id): Path<String>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: SetDisabled = read_body(&body)?;
    if id == caller.id && request.disabled {
        return Err(own_token());
    }
    let record = state.db.run(move |db| tokens::set_disabled(db, &id, request.disabled)).await.map_err(|error| failed(error, "invalid_token_request"))?;
    tracing::info!(token = record.id.as_str(), disabled = request.disabled, "the admin turned a token off or on");
    Ok(Json(json!({"token": token_json(&record, state.activity.last_used(&record.id))})))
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

/// Why a row that is down is down, as a code the screen turns into a sentence and a next step
/// (admin-ui-usability-2026-11-20.md J5): `refused` (nothing listens), `timeout`, `dns`, `tls`,
/// `unauthorized` (the key is refused), `http_status` (another error status), `bad_response` (it answered what is
/// not what was expected), `model_missing` (the server does not have the model). Read from what the round said.
fn problem_code(error: &str) -> &'static str {
    let text = error.to_ascii_lowercase();
    let status = text.split("http ").nth(1).and_then(|rest| rest.split(|ch: char| !ch.is_ascii_digit()).next()).and_then(|digits| digits.parse::<u16>().ok());
    if text.contains("model") && ["not found", "not installed", "no such model", "try pulling", "missing"].iter().any(|said| text.contains(said)) {
        return "model_missing";
    }
    match status {
        Some(401 | 403) => return "unauthorized",
        Some(_) => return "http_status",
        None => {}
    }
    if text.contains("unauthorized") || text.contains("forbidden") || text.contains("invalid api key") {
        "unauthorized"
    } else if text.contains("refused") {
        "refused"
    } else if text.contains("timed out") || text.contains("timeout") || text.contains("deadline") || text.contains("did not answer") {
        "timeout"
    } else if text.contains("dns") || text.contains("lookup") || text.contains("name or service not known") || text.contains("failed to resolve") || text.contains("resolve") {
        "dns"
    } else if text.contains("certificate") || text.contains("tls") || text.contains("ssl") || text.contains("handshake") {
        "tls"
    } else {
        "bad_response"
    }
}

/// What the last liveness round found of each row, in the table's order.
/// An LLM row's `server` is what its server said of the model (the window,
/// images, thinking, tools) as the row would read it with those fields left
/// empty; `null` until a round hears it (model-facts-from-backend-2026-11-22.md).
/// Its `checked` is what was found when the admin tried the model
/// (`model_checks`): kept, and read before what the server said.
fn status_json(state: &AppState, rows: &[AiEndpoint]) -> Value {
    let heard = crate::row_facts::Heard::of(state);
    let llm: std::collections::HashMap<String, ai_router_core::config::LlmModel> = ai_router_core::config::llm_models(rows).into_iter().map(|row| (row.id.clone(), row)).collect();
    Value::Array(
        rows.iter()
            .map(|row| {
                let health = state.liveness.health_of(&row.service, &row.url);
                let server = row.id.as_deref().and_then(|id| llm.get(id)).and_then(|model| {
                    let said = heard.from_server(model)?;
                    // The depths the server lists, and the ones it reads as another (sskrc/ai-router#20).
                    let aliases: serde_json::Map<String, Value> = heard
                        .listed_efforts(model)
                        .map(|efforts| efforts.taken().into_iter().filter(|(level, read)| level != read).map(|(level, read)| (level.as_str().to_string(), json!(read))).collect())
                        .unwrap_or_default();
                    Some(json!({"context_length": said.window, "images": said.images, "thinking": said.thinking, "tools": said.tools, "thinking_levels": said.thinking_levels, "thinking_aliases": aliases}))
                });
                let checked = row.id.as_deref().and_then(|id| llm.get(id)).and_then(|row| heard.checked(row)).map(crate::model_checks::checked_json);
                json!({
                    "server": server,
                    "checked": checked,
                    "id": row.id,
                    "service": row.service,
                    "reach": row_reach(&row.url),
                    "liveness": health.as_ref().map_or(Reach::Unknown, |health| health.state),
                    "latency_ms": health.as_ref().and_then(|health| health.latency_ms),
                    "error": health.as_ref().and_then(|health| health.error.as_deref()).map(|error| status_error(error, row)),
                    "busy": health.as_ref().and_then(|health| health.busy),
                    "loaded": health.as_ref().and_then(|health| health.loaded),
                    "problem": health.as_ref().filter(|health| health.state == Reach::Down).and_then(|health| health.error.as_deref()).map(|error| json!({"code": problem_code(error), "detail": status_error(error, row)})),
                })
            })
            .collect(),
    )
}

async fn show_endpoints(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = state.db.run(endpoints::load).await.map_err(|error| failed(error, "invalid_endpoints"))?;
    let status = status_json(&state, &rows);
    Ok(Json(json!({"rows": redacted(&rows), "status": status, "checked_at": state.liveness.snapshot().checked_at})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplaceEndpoints {
    rows: Vec<Value>,
}

/// The rows to keep: `rows` as read from the body (`raw` is what the body said
/// of each, before it was read), with the keys of the rows that were sent back
/// as they were shown (`api_key: ""`). A key belongs to its server (a kind at an
/// address) and goes to the URL it was given for:
///
/// - the row of that id in `current`, still at the same URL, keeps its key;
/// - else a row new to the server (a model added to it) takes the key the
///   server's saved rows have (`current` rows of the same service at the same
///   URL), when they have one key between them. The admin is not asked to type
///   it again for each model (key-follows-server-2026-11-25.md).
///
/// A row sent back with no key to keep (moved to another address, or a server
/// whose rows have different keys) refuses the table, naming the rows: the key
/// is typed again rather than lost without a word. A key left out of the row
/// is removed; a key written is the new key.
fn keep_keys(mut rows: Vec<AiEndpoint>, raw: &[Value], current: &[AiEndpoint]) -> Result<Vec<AiEndpoint>, Error> {
    let mut lost: Vec<String> = Vec::new();
    for (index, (row, raw)) in rows.iter_mut().zip(raw).enumerate() {
        let sent_back = raw.get("api_key").and_then(Value::as_str).is_some_and(|key| key.trim().is_empty());
        if !sent_back {
            continue;
        }
        let own = current
            .iter()
            .find(|before| before.id.is_some() && before.id == row.id && same_url(&before.url, &row.url))
            .and_then(|before| before.api_key.clone());
        match own.or_else(|| server_key(current, row)) {
            Some(key) => row.api_key = Some(key),
            None => lost.push(format!("row {index} ({})", row.id.as_deref().unwrap_or("-"))),
        }
    }
    if lost.is_empty() {
        Ok(rows)
    } else {
        Err(Error::Invalid(format!(
            "{} sent api_key \"\" (keep the saved key), but no saved row of the same kind at that URL has one key to give: give the key",
            lost.join(", ")
        )))
    }
}

/// The key of the server `row` is on: the one key the saved rows of the same
/// service at the same URL have. None for no key there, or more than one.
fn server_key(current: &[AiEndpoint], row: &AiEndpoint) -> Option<String> {
    let mut keys = current
        .iter()
        .filter(|before| before.service == row.service && same_url(&before.url, &row.url))
        .filter_map(|before| before.api_key.as_deref())
        .filter(|key| !key.trim().is_empty());
    let first = keys.next()?;
    keys.all(|key| key == first).then(|| first.to_string())
}

async fn replace_endpoints(State(state): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: ReplaceEndpoints = read_body(&body)?;
    let text = Value::Array(request.rows.clone()).to_string();
    let (imported, lost, rows) = state
        .db
        .run(move |db: &Db| {
            let current = endpoints::load(db)?;
            let rows = keep_keys(endpoints::parse(&text)?, &request.rows, &current)?;
            let imported = endpoints::replace(db, &rows)?;
            let lost = bundles::lost_members(&bundles::load(db)?, &rows);
            Ok((imported, lost, rows))
        })
        .await
        .map_err(|error| failed(error, "invalid_endpoints"))?;
    Ok(Json(json!({
        "rows": redacted(&rows),
        "status": status_json(&state, &rows),
        "imported": {"rows": imported.rows, "per_service": imported.per_service},
        "bundles_losing_rows": lost.into_iter().map(|(bundle, missing)| json!({"bundle": bundle, "missing": missing})).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameEndpoint {
    from: String,
    to: String,
}

/// `POST /admin/endpoints/rename`: the row `from` takes the id `to`, which is its
/// name in the API (`GET /v1/models`, a request's `model`), and the bundles, the
/// tokens' policies and the benchmark result that name it follow, in one write
/// (readable-row-ids-2026-11-24.md). A rename in a whole table (`PUT`) would be a
/// row taken out and another put in: the key and the bundles would not follow.
/// The answer is the table, as `GET /admin/endpoints` gives it. `400 invalid_id`
/// (not 1 to 64 of `[A-Za-z0-9._:-]`), `404 not_found`, `409 id_taken` (a row or a
/// bundle has it). A caller that kept the old name has to be given the new one.
async fn rename_endpoint(State(state): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: RenameEndpoint = read_body(&body)?;
    let (from, to) = (request.from.trim().to_string(), request.to.trim().to_string());
    let renamed = {
        let (from, to) = (from.clone(), to.clone());
        state.db.run(move |db: &Db| endpoints::rename(db, &from, &to)).await.map_err(|error| failed(error, "invalid_endpoints"))?
    };
    let rows = match renamed {
        Ok(rows) => rows,
        Err(endpoints::RenameRefusal::InvalidId) => return Err(ApiError::new(StatusCode::BAD_REQUEST, "invalid_id")),
        Err(endpoints::RenameRefusal::NotFound) => return Err(ApiError::new(StatusCode::NOT_FOUND, "not_found")),
        Err(endpoints::RenameRefusal::Taken) => return Err(ApiError::new(StatusCode::CONFLICT, "id_taken")),
    };
    tracing::info!(from = from.as_str(), to = to.as_str(), "the admin renamed a row");
    Ok(Json(json!({"rows": redacted(&rows), "status": status_json(&state, &rows), "checked_at": state.liveness.snapshot().checked_at})))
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

// ------------------------------------------------------- turned off for a time

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetTargetDisabled {
    kind: crate::disabled::Kind,
    name: String,
    disabled: bool,
}

/// `GET /admin/disabled`: the GPU groups, rows and bundles turned off for a
/// time, as `{groups, rows, bundles}` (names, sorted).
async fn show_disabled(State(state): State<AppState>) -> Result<Json<crate::disabled::Disabled>, ApiError> {
    Ok(Json(state.db.run(crate::disabled::load).await.map_err(|error| failed(error, "invalid_disabled"))?))
}

/// `PUT /admin/disabled`: `{kind: "group" | "row" | "bundle", name, disabled}`.
/// What is off is not given new work from the next request; a call already
/// running goes on (disable-switches-2026-11-25.md). The answer is what is off
/// after it, as `GET` says it. Turning off a name that is not there is
/// `404 not_found`; turning one on never is.
async fn set_disabled(State(state): State<AppState>, body: Bytes) -> Result<Json<crate::disabled::Disabled>, ApiError> {
    let request: SetTargetDisabled = read_body(&body)?;
    let (kind, name, off) = (request.kind, request.name.trim().to_string(), request.disabled);
    let logged = name.clone();
    let disabled = state.db.run(move |db| crate::disabled::set(db, kind, &name, off)).await.map_err(|error| failed(error, "invalid_disabled"))?;
    tracing::info!(?kind, name = logged.as_str(), disabled = off, "the admin turned a group, row or bundle off or on");
    Ok(Json(disabled))
}

// ------------------------------------------------------- discover and unload

/// How long a discovery may take in all: one answer is waited for 10 seconds
/// (`llm_wire::http::MODEL_LIST_TIMEOUT`), and a family asks twice (a list and
/// what says it is loaded, or a router) or in pages.
const DISCOVER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscoverRequest {
    /// The kind of server. Left out, the kinds are tried in turn (`DISCOVER_ORDER`) and the answer says which one answered.
    #[serde(default)]
    service: Option<String>,
    url: String,
    /// The key to ask with. Wins over `row_id`'s.
    #[serde(default)]
    api_key: Option<String>,
    /// A saved row whose key is used when the body gives none (and `url` is the
    /// row's own: a key goes to the URL it was given for, as in `keep_keys`).
    #[serde(default)]
    row_id: Option<String>,
}

fn invalid_url(detail: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, "invalid_url").detail(detail.to_string())
}

/// What a URL may be for the router to send a `GET` to it on the admin's word,
/// or why not: `http` or `https`, a host, no user or password (the key has its
/// own place, and a URL with one is logged and echoed in errors by the
/// clients), no query or fragment (the families add theirs), and not a literal
/// link-local address (`169.254.0.0/16`, `fe80::/10`: where a cloud host keeps
/// its credentials). A name that resolves to such an address is not seen: the
/// router resolves nothing itself, and the clients follow no redirect and
/// read no proxy (`Clients`), so what comes back is only what the server at
/// that address answers to `GET /models`, `/props`, `/v1/models` or
/// `/api/tags`, and only ids and the window and images the list says
/// (admin-models-discover-unload-2026-11-16.md).
fn check_discover_url(url: &str) -> Result<(), ApiError> {
    let url = url.trim();
    if url.is_empty() || url.len() > 2048 {
        return Err(invalid_url("URL を入力してください (2048 文字まで)"));
    }
    let parsed = url::Url::parse(url).map_err(|_| invalid_url("URL として読めません (http:// か https:// で始めてください)"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(invalid_url("http:// か https:// の URL だけ使えます"));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(invalid_url("URL にユーザー名やパスワードは書けません (鍵は API キーの欄に入れてください)"));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(invalid_url("URL に ? や # は付けられません"));
    }
    let link_local = match parsed.host() {
        None => return Err(invalid_url("URL にホスト名がありません")),
        Some(url::Host::Ipv4(ip)) => ip.is_link_local(),
        // An IPv4 address written as IPv6 (`[::ffff:169.254.169.254]`) goes out as that IPv4
        // address, so it is looked at as one (issue-audit-fixes-2026-11-24.md).
        Some(url::Host::Ipv6(ip)) => (ip.segments()[0] & 0xffc0) == 0xfe80 || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_link_local()),
        Some(url::Host::Domain(_)) => false,
    };
    if link_local {
        return Err(invalid_url("リンクローカルのアドレス (169.254.x.x など) には問い合わせません"));
    }
    Ok(())
}

fn same_url(a: &str, b: &str) -> bool {
    a.trim().trim_end_matches('/') == b.trim().trim_end_matches('/')
}

/// The key a discovery asks a server with: the body's `api_key`, else the saved key of `row_id` when the kind
/// asked and the URL are that row's, else none. A key never goes to a URL it
/// was not given for, and the environment's fallback key (`OPENAI_API_KEY`) is
/// the saved row's only.
struct AskKey {
    written: Option<String>,
    saved: Option<AiEndpoint>,
    url: String,
}

impl AskKey {
    /// `404 not_found`: `row_id` names no saved row.
    async fn of(state: &AppState, api_key: Option<&str>, row_id: Option<&str>, url: &str) -> Result<Self, ApiError> {
        let written = api_key.map(str::trim).filter(|key| !key.is_empty()).map(str::to_string);
        let saved = match (&written, row_id) {
            (None, Some(row_id)) => {
                let rows = state.db.run(endpoints::load).await.map_err(|error| failed(error, "invalid_endpoints"))?;
                Some(rows.into_iter().find(|row| row.id.as_deref() == Some(row_id)).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found"))?)
            }
            _ => None,
        };
        Ok(Self { written, saved, url: url.to_string() })
    }

    /// The key for a server of `provider`'s kind at the URL asked.
    fn for_kind(&self, provider: LlmProvider) -> Option<String> {
        match (&self.written, &self.saved) {
            (Some(key), _) => Some(key.clone()),
            (None, Some(row)) if row.service.trim() == provider.as_str() && same_url(&row.url, &self.url) => row.api_key_to_send(),
            _ => None,
        }
    }
}

/// What a discovery says of a failure to read a list: the code, and the part of
/// what happened that holds no key (`ListFailure`).
fn discover_failed(failure: ListFailure) -> ApiError {
    let (code, detail) = match failure {
        ListFailure::Unreachable(error) => ("discover_unreachable", error),
        ListFailure::Refused { line, .. } => ("discover_refused", line),
        ListFailure::Unreadable(error) => ("discover_unreadable", error),
    };
    ApiError::new(StatusCode::BAD_GATEWAY, code).detail(detail)
}

/// `POST /admin/models/discover`: the models the server at `url` lists, for the
/// screen to tick through (one row per ticked model). The key is the body's
/// `api_key`, else the saved key of `row_id` when `service` and `url` are
/// that row's, else none: a key never goes to a URL it was not given for, and
/// the environment's fallback key (`OPENAI_API_KEY`) is the saved row's only.
/// The kinds a discovery without `service` tries, in this order: the ones that list models the most commonly first.
const DISCOVER_ORDER: [&str; 4] = ["openai", "ollama", "anthropic", "strata"];

async fn discover_models(State(state): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: DiscoverRequest = read_body(&body)?;
    check_discover_url(&request.url)?;
    let named = match request.service.as_deref() {
        Some(service) => Some(LlmProvider::of(service).ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "invalid_service"))?),
        None => None,
    };
    let keys = AskKey::of(&state, request.api_key.as_deref(), request.row_id.as_deref(), &request.url).await?;
    let providers: Vec<LlmProvider> = match named {
        Some(provider) => vec![provider],
        None => DISCOVER_ORDER.iter().filter_map(|service| LlmProvider::of(service)).collect(),
    };
    let started = std::time::Instant::now();
    let mut failure: Option<ListFailure> = None;
    let mut found = None;
    for provider in providers {
        let server = LlmServer::new(provider, &request.url, keys.for_kind(provider), &state.serving.http);
        let left = DISCOVER_TIMEOUT.saturating_sub(started.elapsed());
        match tokio::time::timeout(left, server.list_models()).await {
            Err(_) => return Err(ApiError::new(StatusCode::GATEWAY_TIMEOUT, "discover_timeout")),
            Ok(Ok(list)) => {
                found = Some((provider, list));
                break;
            }
            // A server that answered (a wrong key, an error status) says more than one that did not: keep that.
            Ok(Err(error)) => {
                if failure.is_none() || matches!(error, ListFailure::Refused { .. }) && !matches!(failure, Some(ListFailure::Refused { .. })) {
                    failure = Some(error);
                }
            }
        }
    }
    let Some((provider, list)) = found else {
        return Err(discover_failed(failure.expect("a discovery that found nothing has a failure")));
    };
    tracing::debug!(service = provider.as_str(), url = request.url.trim(), models = list.models.len(), router_mode = ?list.router_mode, "a server's models were listed for the admin");
    let note = if list.models.is_empty() {
        Some("サーバーはモデルを 1 つも返しませんでした。".to_string())
    } else if list.models.len() >= MODEL_LIST_MAX_MODELS {
        Some(format!("モデルが多いため、先頭の {MODEL_LIST_MAX_MODELS} 件だけ表示しています。"))
    } else {
        None
    };
    // What the list says of each model's window and images, for the admin screen to show
    // as the first values of the rows it adds; nothing more is asked of the server here
    // (model-facts-from-backend-2026-11-22.md).
    let models: Vec<Value> = list
        .models
        .iter()
        .map(|model| {
            let mut entry = json!({"id": model.id, "loaded": model.loaded});
            if let Some(tokens) = model.facts.window.or(model.facts.window_from_args) {
                entry["context_length"] = json!(tokens);
            }
            if let Some(images) = model.facts.images {
                entry["images"] = json!(images);
            }
            entry
        })
        .collect();
    let mut answer = json!({"models": models, "router_mode": list.router_mode});
    if request.service.is_none() {
        answer["service"] = json!(provider.as_str());
    }
    if let Some(note) = note {
        answer["note"] = json!(note);
    }
    Ok(Json(answer))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckRequest {
    row_id: String,
    part: crate::model_checks::trial::Part,
}

/// `POST /admin/models/check`: try the saved row `row_id`'s model by calling it (model-checks-2026-11-25.md):
/// `thinking` (each way of telling it, on and off), `effort` (each depth, and how much it thinks), `images` (a
/// red and a blue image, asked their colors) or `context` (the window its server runs it in once loaded). The model is loaded for it, in the row's turn, and let go after
/// when the trial loaded it. What was found is kept by the model's kind, URL and name (`model_checks`) and read
/// from then on wherever the row leaves the field empty. The answer: what this trial found, and all that is
/// kept of the model.
async fn check_model(State(state): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    use crate::model_checks::{self, trial, Key};
    let request: CheckRequest = read_body(&body)?;
    let rows = state.db.run(endpoints::load).await.map_err(|error| failed(error, "invalid_endpoints"))?;
    let row = rows.into_iter().find(|row| row.id.as_deref() == Some(request.row_id.as_str())).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found"))?;
    let model = ai_router_core::config::llm_models(std::slice::from_ref(&row)).into_iter().next().ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "not_llm"))?;
    let found = trial::run(&state, &row, request.part).await?;
    let key = Key::of(&model.wire());
    let checks = state
        .db
        .run(move |db| {
            match &found {
                trial::Found::Thinking(check) => model_checks::save_thinking(db, &key, check)?,
                trial::Found::Images(check) => model_checks::save_images(db, &key, check)?,
                trial::Found::Context(check) => model_checks::save_context(db, &key, check)?,
                trial::Found::Effort(check) => model_checks::save_effort(db, &key, check)?,
            }
            Ok((found, model_checks::load(db)?))
        })
        .await
        .map_err(|error| failed(error, "invalid_endpoints"))?;
    let (found, checks) = checks;
    let checked = checks.of(&model.wire()).map(model_checks::checked_json);
    state.liveness.set_checks(checks);
    tracing::info!(row = request.row_id.as_str(), part = ?request.part, found = %trial::found_json(&found), "the admin tried a model");
    Ok(Json(json!({"found": trial::found_json(&found), "checked": checked})))
}

// ---------------------------------------------------------- activity and the GPUs

/// `GET /admin/activity?limit=<n>&failed=<bool>&row_id=&token=`: the latest calls, newest first, from the router's memory
/// (a restart empties it): who asked (the token's name), which route, the row and model that served it, how it ended, how
/// long it took (to the answer's head) and how long it waited for its row. Never the body of a call.
async fn show_activity(State(state): State<AppState>, axum::extract::Query(asked): axum::extract::Query<std::collections::HashMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let limit = match asked.get("limit") {
        None => 100,
        Some(text) => text.parse::<usize>().map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "invalid_limit"))?,
    };
    let failed = match asked.get("failed").map(String::as_str) {
        None | Some("false") | Some("0") | Some("") => false,
        Some("true") | Some("1") => true,
        Some(_) => return Err(ApiError::new(StatusCode::BAD_REQUEST, "invalid_failed")),
    };
    let query = crate::activity::Query { limit, failed, row_id: asked.get("row_id").filter(|row| !row.is_empty()).cloned(), token: asked.get("token").filter(|token| !token.is_empty()).cloned() };
    Ok(Json(json!({"entries": state.activity.entries(&query)})))
}

/// `GET /admin/gpus`: each GPU group the table knows: its name (the file's `label`, else the group's), its memory
/// and what the loaded models take of it, and the models loaded, each with the row that is it, since when, whether a
/// call uses it now and what it takes. A value the router does not know is `null`, never 0.
async fn show_gpus(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = state.db.run(endpoints::load).await.map_err(|error| failed(error, "invalid_endpoints"))?;
    let (loaded, totals) = (state.serving.gpu.loaded_models(), state.serving.gpu.device_totals());
    let now = crate::util::now_ms();
    let mut groups: std::collections::BTreeSet<String> = rows.iter().filter(|row| ai_router_core::gpu_group::row_takes_gpu(row)).map(|row| row.group.clone()).collect();
    groups.extend(loaded.iter().map(|model| model.group.clone()));
    groups.extend(totals.keys().cloned());
    let gpus: Vec<Value> = groups
        .into_iter()
        .map(|group| {
            let models: Vec<&ai_router_core::arbiter::models::LoadedModel> = loaded.iter().filter(|model| model.group == group).collect();
            let total = totals.get(&group).copied();
            // What is used is known when every loaded model says what it takes (and nothing loaded takes nothing, where the memory is known).
            let used = match models.iter().map(|model| model.size).collect::<Option<Vec<u64>>>() {
                Some(sizes) if !models.is_empty() => Some(sizes.iter().sum::<u64>()),
                Some(_) => total.map(|_| 0),
                None => None,
            };
            let listed: Vec<Value> = models
                .iter()
                .map(|model| {
                    let key = ai_router_core::arbiter::models::ModelKey::new(&group, &model.service, &model.model);
                    // A service's row is its group's and service's (TRELLIS.2's models are its pipelines, which no row names).
                    let row = rows.iter().find(|row| ai_router_core::gpu_group::endpoint_key(row) == key).or_else(|| rows.iter().find(|row| !row.is_llm() && row.group == group && row.service.trim() == model.service));
                    let row_id = row.and_then(|row| row.id.clone()).unwrap_or_else(|| model.service.clone());
                    // Whether `POST /admin/endpoints/unload` has a way for it (the upscaler has no row; YuE2-Turbo, no way).
                    let unloadable = row.is_some_and(|row| row.id.is_some() && row_unloads(row));
                    json!({"row_id": row_id, "model": model.model, "since": now - (model.loaded_seconds as i64) * 1000, "in_use": model.users > 0, "vram": model.size, "unloadable": unloadable})
                })
                .collect();
            json!({"id": group, "name": state.serving.group_labels.get(&group).cloned().unwrap_or_else(|| group.clone()), "vram_total": total, "vram_used": used, "loaded": listed})
        })
        .collect();
    Ok(Json(json!({"gpus": gpus})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnloadRequest {
    row_id: String,
}

fn not_released(detail: impl Into<String>) -> Json<Value> {
    Json(json!({"released": false, "detail": detail.into()}))
}

/// `POST /admin/endpoints/unload`: asks the server of a saved row to let go of
/// the row's model, as the arbiter does for the model that makes room for another
/// (`gpu_group::evict_model`: an Ollama's `keep_alive: 0`, a llama-server in router
/// mode's `POST /models/unload`, both through `LlmServer::release`, waiting until
/// the server says it has gone). 200 with `released: true` when it has, and with
/// `released: false` and the reason (in Japanese, for the screen) when it
/// has not or could not be asked: the row has no way to let go, the model is in
/// use, the server refused or still holds it. An id that is no row is a 404.
///
/// A model the arbiter says is in use (a call holds it) is not unloaded, as the
/// arbiter never unloads one; the check and the unload are not one step, so a call
/// that begins between them finds the model gone and has the server load it
/// again. The arbiter's table is told once it has gone (`forget_unloaded`).
async fn unload_endpoint(State(state): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let request: UnloadRequest = read_body(&body)?;
    let rows = state.db.run(endpoints::load).await.map_err(|error| failed(error, "invalid_endpoints"))?;
    let row = rows.iter().find(|row| row.id.as_deref() == Some(request.row_id.as_str())).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found"))?;
    if !row.is_llm() {
        return Ok(unload_service_row(&state, &rows, row).await);
    }
    let model = row.model.as_deref().map(str::trim).unwrap_or_default();
    let Some(provider) = LlmProvider::of(&row.service).filter(|_| !model.is_empty()) else {
        return Ok(not_released("この行はモデルを持つ LLM の行ではないため、アンロードの対象ではありません。"));
    };
    match provider {
        LlmProvider::Anthropic => return Ok(not_released("Anthropic の API には、モデルをアンロードする仕組みがありません。")),
        LlmProvider::OpenAi if row.router_mode != Some(true) => {
            return Ok(not_released("この行は llama-server のルーターモードではないため、アンロードできません。ルーターモードの llama-server なら、行の「ルーターモード」をオンにしてください。"));
        }
        _ => {}
    }
    let key = ai_router_core::gpu_group::endpoint_key(row);
    let users = state.serving.gpu.snapshot().into_iter().filter(|group| group.group == key.group).flat_map(|group| group.models).find(|held| held.service == key.service && held.model == key.model).map_or(0, |held| held.users);
    if users > 0 {
        return Ok(not_released(format!("このモデルは今 {users} 件の処理が使っているため、アンロードしませんでした。終わってからもう一度試してください。")));
    }
    let Some(server) = row.llm_server(&state.serving.http) else {
        return Ok(not_released("この行はモデルを持つ LLM の行ではないため、アンロードの対象ではありません。"));
    };
    let read_at = tokio::time::Instant::now();
    let outcome = server.release(model).await;
    tracing::info!(row = request.row_id.as_str(), model, ?outcome, "the admin asked a server to let go of a model");
    Ok(match outcome {
        Release::Gone => {
            state.serving.gpu.forget_unloaded(&key, read_at);
            Json(json!({"released": true}))
        }
        Release::NoWay => not_released("このサーバーにはモデルを手放させる方法がありません。"),
        Release::NotARouter => not_released("行はルーターモードになっていますが、サーバーがモデルの状態 (status) を返しません。単体の llama-server のようです。"),
        Release::Unlisted => not_released("サーバーのモデル一覧を読めませんでした。サーバーが止まっているか、鍵が違うかもしれません。"),
        Release::Refused(status) if status == StatusCode::CONFLICT => not_released("サーバーが処理中のため、アンロードを断りました (HTTP 409)。終わってからもう一度試してください。"),
        Release::Refused(status) => not_released(format!("サーバーがアンロードを断りました (HTTP {})。", status.as_u16())),
        Release::StillLoaded => not_released("アンロードを頼みましたが、まだ読み込まれたままです。しばらくしてから確かめてください。"),
    })
}

/// The unload of a row that is not an LLM's (unload-every-model-2026-11-30.md): an AI service's
/// `POST /api/ai/unload`, or an engine of its own API in its own words (haru-server's `POST /unload`,
/// TripoSR's, TRELLIS.2's, HyperFlow's, the TTS wrapper's), as the arbiter asks it for another model
/// (`gpu_group::evict_model`: every row of the same group and service, once per URL, since they are one
/// model to the table). The model is not unloaded while a call uses it (TRELLIS.2's pipelines are its
/// models: any of them in use counts). Once asked, the engine's state is read again, and the table forgets
/// the model unless the engine says it still holds it. YuE2-Turbo has no way to let go.
async fn unload_service_row(state: &AppState, rows: &[AiEndpoint], row: &AiEndpoint) -> Json<Value> {
    use ai_router_core::gpu_group::{unload_service_reporting, ServiceUnload};
    let unloads = ai_router_core::ai_backends::traits(&row.service).is_some_and(|traits| traits.unloads(row));
    if row.is_hosted_api() {
        return not_released("この行はホストされた API で、こちらの GPU にモデルを持たないため、アンロードの対象ではありません。");
    }
    if !unloads {
        return not_released("このエンジンにはモデルを手放させる仕組みがありません (YuE2-Turbo は重みを載せたままにします)。");
    }
    let (group, service) = (row.group.as_str(), row.service.trim());
    let held: Vec<_> = state.serving.gpu.loaded_models().into_iter().filter(|model| model.group == group && model.service == service).collect();
    let users: usize = held.iter().map(|model| model.users).sum();
    if users > 0 {
        return not_released(format!("このモデルは今 {users} 件の処理が使っているため、アンロードしませんでした。終わってからもう一度試してください。"));
    }
    let read_at = tokio::time::Instant::now();
    let client = &state.serving.http.ai;
    let mut asked: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for one in rows.iter().filter(|one| one.group == row.group && one.service.trim() == service) {
        if !asked.insert(one.url.as_str()) {
            continue;
        }
        let outcome = unload_service_reporting(client, one).await;
        tracing::info!(row = one.id.as_deref().unwrap_or_default(), service, ok = outcome.is_ok(), "the admin asked a service to let go of its model");
        if let Err(ServiceUnload::Failed(error)) = outcome {
            tracing::warn!(row = one.id.as_deref().unwrap_or_default(), error = %error.chars().take(200).collect::<String>(), "a service refused the admin's unload");
            return not_released("サーバーがアンロードを断ったか、応えませんでした。処理中なら、終わってからもう一度試してください。");
        }
    }
    // What it says now: one that says it still holds the model keeps its place in the table.
    let loaded = match ai_router_core::ai_service_client::own_api::state_of(client, row, std::time::Duration::from_secs(10)).await {
        Some(state) => state.ok().and_then(|state| state.loaded),
        None => ai_router_core::ai_service_client::AiService::for_row(client.clone(), row).status(false, None, std::time::Duration::from_secs(10)).await.ok().and_then(|status| status.get("loaded").and_then(Value::as_bool)),
    };
    if loaded == Some(true) {
        return not_released("アンロードを頼みましたが、まだ読み込まれたままです。しばらくしてから確かめてください。");
    }
    let mut keys: Vec<ai_router_core::arbiter::models::ModelKey> = held.iter().map(|model| ai_router_core::arbiter::models::ModelKey::new(&model.group, &model.service, &model.model)).collect();
    keys.push(ai_router_core::gpu_group::endpoint_key(row));
    for key in keys {
        state.serving.gpu.forget_unloaded(&key, read_at);
    }
    Json(json!({"released": true}))
}

/// Whether the admin's unload has a way for the model of `row` (`POST /admin/endpoints/unload`): an LLM row
/// whose server lets go of one model, a service that lets go of its own; never a hosted API or YuE2-Turbo.
fn row_unloads(row: &AiEndpoint) -> bool {
    !row.is_hosted_api() && ai_router_core::ai_backends::traits(&row.service).is_some_and(|traits| traits.unloads(row)) && (!row.is_llm() || row.model.as_deref().is_some_and(|model| !model.trim().is_empty()))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct BenchmarkRequest {
    #[serde(default)]
    row_ids: Option<Vec<String>>,
}

/// `POST /admin/benchmarks`: starts a run over the named rows, or over the rows that are measured when none
/// are named (`benchmark::select`), and answers at once with the run's id; the run is in the background
/// (`GET` says how far it is). An empty body is the same as `{}`. 409 `benchmark_running` while a run runs;
/// 400 `unknown_row` for a row id the table has not, `no_rows` when there is nothing to measure.
async fn start_benchmark(State(state): State<AppState>, body: Bytes) -> Result<Response, ApiError> {
    let request: BenchmarkRequest = if body.iter().all(u8::is_ascii_whitespace) { BenchmarkRequest::default() } else { read_body(&body)? };
    match crate::benchmark::start(&state, request.row_ids).await {
        Ok(run_id) => Ok((StatusCode::ACCEPTED, Json(json!({"run_id": run_id}))).into_response()),
        Err(StartError::Running) => Err(ApiError::new(StatusCode::CONFLICT, "benchmark_running")),
        Err(StartError::UnknownRows(ids)) => Err(ApiError::new(StatusCode::BAD_REQUEST, "unknown_row").detail(format!("テーブルにない行の id です: {}", ids.join(", ")))),
        Err(StartError::NothingToMeasure) => Err(ApiError::new(StatusCode::BAD_REQUEST, "no_rows").detail("測る行がありません。行を名指しするか、公開の API でも重い生成系でもない行を足してください。".to_string())),
        Err(StartError::Store) => Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")),
    }
}

/// `GET /admin/benchmarks`: whether a run runs and how far it is, and the latest result of each row of the table
/// that has one.
async fn show_benchmarks(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let report = crate::benchmark::report(&state).await.map_err(|error| failed(error, "invalid_endpoints"))?;
    let mut answer = json!({"running": report.running, "results": report.results});
    if let Some(progress) = report.progress {
        answer["progress"] = json!(progress);
    }
    Ok(Json(answer))
}

/// `DELETE /admin/benchmarks`: stops the run that runs; the row it is measuring is dropped (nothing of it is kept)
/// and the rows it had not reached are left as they were. `cancelled` is whether there was a run.
async fn stop_benchmark(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"cancelled": state.benchmarks.cancel()}))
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
        for (method, path) in [("GET", "/admin/tokens"), ("POST", "/admin/tokens"), ("DELETE", "/admin/tokens/x"), ("PUT", "/admin/tokens/x/policy"), ("GET", "/admin/endpoints"), ("PUT", "/admin/endpoints"), ("GET", "/admin/bundles"), ("PUT", "/admin/bundles"), ("POST", "/admin/models/discover"), ("POST", "/admin/models/check"), ("POST", "/admin/endpoints/unload"), ("POST", "/admin/endpoints/rename"), ("POST", "/admin/benchmarks"), ("GET", "/admin/benchmarks"), ("DELETE", "/admin/benchmarks"), ("GET", "/admin/docs"), ("GET", "/admin/activity"), ("GET", "/admin/gpus"), ("GET", "/admin/disabled"), ("PUT", "/admin/disabled"), ("PUT", "/admin/tokens/x/disabled")] {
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
    /// A rename is the row's name in the API at once: `/v1/models` lists it, a
    /// request names it, the old name is gone, and the key stays with the row.
    #[tokio::test]
    async fn a_renamed_row_is_called_by_its_new_name() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let app = env.token("app", r#"{"services": ["llm"], "models": ["local"]}"#);
        let renamed = env.post_json(&admin, "/admin/endpoints/rename", &[], json!({"from": "local", "to": "gemma4"})).await;
        assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.text());
        let rows = renamed.json()["rows"].clone();
        assert_eq!(rows[0]["id"], "gemma4");
        assert_eq!(rows[0]["api_key"], "", "the key stays, shown as kept");
        assert!(!renamed.text().contains("UPSTREAM-KEY"));
        let models = env.get(&app, "/v1/models").await.json();
        let ids: Vec<&str> = models["data"].as_array().unwrap().iter().map(|entry| entry["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["gemma4"], "the token that named the row names it by its new name");
        assert_eq!(env.get(&app, "/v1/models/gemma4").await.status, StatusCode::OK);
        assert_eq!(env.get(&app, "/v1/models/local").await.status, StatusCode::NOT_FOUND);

        let refused = |from: &'static str, to: &'static str| {
            let env = &env;
            let admin = admin.clone();
            async move { let answer = env.post_json(&admin, "/admin/endpoints/rename", &[], json!({"from": from, "to": to})).await; (answer.status, answer.code()) }
        };
        assert_eq!(refused("gemma4", "cloud").await, (StatusCode::CONFLICT, "id_taken".to_string()));
        assert_eq!(refused("gemma4", "a/b").await, (StatusCode::BAD_REQUEST, "invalid_id".to_string()));
        assert_eq!(refused("local", "x").await, (StatusCode::NOT_FOUND, "not_found".to_string()));
        assert_eq!(env.post_json(&admin, "/admin/endpoints/rename", &[], json!({"from": "gemma4"})).await.code(), "invalid_json");
    }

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

    /// A token is turned off and on again with its secret; the calling token is
    /// not turned off through itself. A group, a row or a bundle is turned off
    /// and on; one that is not there is not turned off; a table saved without it
    /// drops it (disable-switches-2026-11-25.md).
    #[tokio::test]
    async fn tokens_groups_rows_and_bundles_are_turned_off_and_on() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let app = env.token("app", r#"{"services": ["llm", "ocr"], "models": ["*"]}"#);
        let app_id = crate::tokens::authenticate(&env.db, &app).unwrap().unwrap().id;
        let admin_id = crate::tokens::authenticate(&env.db, &admin).unwrap().unwrap().id;

        let off = put(&env, &admin, &format!("/admin/tokens/{app_id}/disabled"), json!({"disabled": true})).await;
        assert_eq!(off.status, StatusCode::OK, "{}", off.text());
        assert!(off.json()["token"]["disabled_at"].is_i64());
        assert_eq!(env.get(&app, "/v1/capabilities").await.status, StatusCode::UNAUTHORIZED);
        let listed = env.get(&admin, "/admin/tokens").await.json();
        assert!(listed["tokens"].as_array().unwrap().iter().any(|token| token["id"] == app_id.as_str() && token["disabled_at"].is_i64()));
        assert!(put(&env, &admin, &format!("/admin/tokens/{app_id}/disabled"), json!({"disabled": false})).await.json()["token"]["disabled_at"].is_null());
        assert_eq!(env.get(&app, "/v1/capabilities").await.status, StatusCode::OK, "the same secret works again");
        let own = put(&env, &admin, &format!("/admin/tokens/{admin_id}/disabled"), json!({"disabled": true})).await;
        assert_eq!((own.status, own.code().as_str()), (StatusCode::CONFLICT, "own_token"));
        assert_eq!(put(&env, &admin, "/admin/tokens/nobody/disabled", json!({"disabled": true})).await.status, StatusCode::NOT_FOUND);
        assert_eq!(put(&env, &admin, &format!("/admin/tokens/{app_id}/disabled"), json!({"off": true})).await.code(), "invalid_json");

        let turned = put(&env, &admin, "/admin/disabled", json!({"kind": "group", "name": "gpu1", "disabled": true})).await;
        assert_eq!(turned.status, StatusCode::OK, "{}", turned.text());
        assert_eq!(turned.json(), json!({"groups": ["gpu1"], "rows": [], "bundles": []}));
        assert_eq!(env.get(&app, "/v1/capabilities").await.json()["rows"].as_array().unwrap().iter().find(|row| row["id"] == "ocr").unwrap()["state"], "down", "the group's OCR row");
        assert_eq!(env.get(&admin, "/admin/disabled").await.json()["groups"], json!(["gpu1"]));

        let missing = put(&env, &admin, "/admin/disabled", json!({"kind": "row", "name": "nobody", "disabled": true})).await;
        assert_eq!((missing.status, missing.code().as_str()), (StatusCode::NOT_FOUND, "not_found"));
        assert_eq!(put(&env, &admin, "/admin/disabled", json!({"kind": "server", "name": "x", "disabled": true})).await.code(), "invalid_json");
        put(&env, &admin, "/admin/disabled", json!({"kind": "row", "name": "local", "disabled": true})).await;
        let unload = env.post_json(&admin, "/admin/endpoints/unload", &[], json!({"row_id": "local"})).await;
        assert!(unload.status != StatusCode::SERVICE_UNAVAILABLE && unload.code() != "model_disabled", "the admin's own operations work on a row that is off: {}", unload.text());
        put(&env, &admin, "/admin/disabled", json!({"kind": "group", "name": "gpu1", "disabled": false})).await;
        assert_eq!(env.get(&admin, "/admin/disabled").await.json(), json!({"groups": [], "rows": ["local"], "bundles": []}));

        // A table saved without the row drops it.
        let without: Vec<Value> = table().as_array().unwrap().iter().filter(|row| row["id"] != "local").cloned().collect();
        assert_eq!(put(&env, &admin, "/admin/endpoints", json!({"rows": without})).await.status, StatusCode::OK);
        assert_eq!(env.get(&admin, "/admin/disabled").await.json()["rows"], json!([]));
    }

    #[tokio::test]
    async fn what_is_not_usable_is_refused_with_its_reasons_and_changes_nothing() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let refused = env.post_json(&admin, "/admin/tokens", &[], json!({"name": "x", "policy": {"rate_per_minute": 0, "models": [""]}})).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_policy"));
        let detail = refused.json()["error"]["detail"].as_str().unwrap().to_string();
        assert!(detail.contains("rate_per_minute") && detail.contains("models"), "{detail}");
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
        assert!(body["status"][0]["problem"].is_null(), "a row that is up has no problem");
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

        // The first row moves to another URL and is sent back with its blank key: the key does not follow, and
        // the table is refused rather than saved without it.
        let mut rows = env.get(&admin, "/admin/endpoints").await.json()["rows"].clone();
        rows[0]["url"] = json!("http://10.0.0.9:11434");
        let refused = put(&env, &admin, "/admin/endpoints", json!({"rows": rows})).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_endpoints"), "{}", refused.text());
        assert!(refused.json()["error"]["detail"].as_str().unwrap().contains("row 0 (local)"));
        assert!(!refused.text().contains("NEW-KEY"));
        assert_eq!(crate::endpoints::load(&env.db).unwrap()[0].api_key.as_deref(), Some("NEW-KEY"), "nothing changed");
        // A trailing slash is the same address.
        let mut rows = env.get(&admin, "/admin/endpoints").await.json()["rows"].clone();
        rows[0]["url"] = json!("http://127.0.0.1:11434/");
        assert_eq!(put(&env, &admin, "/admin/endpoints", json!({"rows": rows})).await.status, StatusCode::OK);
        assert_eq!(crate::endpoints::load(&env.db).unwrap()[0].api_key.as_deref(), Some("NEW-KEY"));
    }

    /// A model added to a server whose key is saved takes the server's key: the
    /// admin does not type it for each model (key-follows-server-2026-11-25.md).
    /// Not across kinds or addresses, and not when the server's rows have
    /// different keys (then the table is refused, naming the row).
    #[tokio::test]
    async fn a_model_added_to_a_server_takes_its_saved_key() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let mut rows = env.get(&admin, "/admin/endpoints").await.json()["rows"].as_array().unwrap().clone();
        rows.push(json!({"service": "ollama", "url": "http://127.0.0.1:11434/", "model": "qwen3", "id": "qwen", "group": "gpu1", "api_key": ""}));
        let saved = put(&env, &admin, "/admin/endpoints", json!({"rows": rows})).await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.text());
        assert!(!saved.text().contains("UPSTREAM-KEY"));
        let stored = crate::endpoints::load(&env.db).unwrap();
        assert_eq!(stored.iter().find(|row| row.id.as_deref() == Some("qwen")).unwrap().api_key.as_deref(), Some("UPSTREAM-KEY"));

        let refused = |rows: Vec<Value>| {
            let (env, admin) = (&env, admin.clone());
            async move { put(env, &admin, "/admin/endpoints", json!({"rows": rows})).await }
        };
        let mut other_kind = rows.clone();
        other_kind.push(json!({"service": "openai", "url": "http://127.0.0.1:11434", "model": "x", "id": "x", "group": "gpu1", "api_key": ""}));
        assert_eq!(refused(other_kind).await.code(), "invalid_endpoints", "another kind at the address is another server");

        // Two keys at one address (two accounts): which one is not guessed.
        let mut two = env.get(&admin, "/admin/endpoints").await.json()["rows"].as_array().unwrap().clone();
        two.push(json!({"service": "openai", "url": "https://x.example.com/v1", "model": "gemma4-b", "id": "cloud-b", "group": "cloud", "api_key": "OTHER-KEY"}));
        assert_eq!(put(&env, &admin, "/admin/endpoints", json!({"rows": two.clone()})).await.status, StatusCode::OK);
        two.push(json!({"service": "openai", "url": "https://x.example.com/v1", "model": "gemma4-c", "id": "cloud-c", "group": "cloud", "api_key": ""}));
        let answer = refused(two).await;
        assert_eq!(answer.code(), "invalid_endpoints");
        assert!(answer.json()["error"]["detail"].as_str().unwrap().contains("(cloud-c)"));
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

    // ------------------------------------------------- discover and unload

    use ai_router_core::ai_service_client::mock_llama_router::MockLlamaRouter;

    fn row_at(url: &str, key: Option<&str>, router_mode: Option<bool>, model: &str) -> Value {
        let mut row = json!({"service": "openai", "url": url, "model": model, "id": format!("row-{model}"), "group": "gpu1"});
        if let Some(key) = key {
            row["api_key"] = json!(key);
        }
        if let Some(router_mode) = router_mode {
            row["router_mode"] = json!(router_mode);
        }
        row
    }

    async fn discover(env: &Env, token: &str, body: Value) -> Answer {
        env.post_json(token, "/admin/models/discover", &[], body).await
    }

    /// The saved key of `row_id` is used for a server at the row's own URL, a
    /// typed key wins, and neither is in the answer or the log; a key is not
    /// carried to another URL, and a refusal says the status line only.
    #[tokio::test]
    async fn a_discovery_asks_with_the_saved_or_the_typed_key_and_never_says_it() {
        let logs = crate::testing::Logs::capture();
        let mock = MockLlamaRouter::start(&[("qwen", "loaded"), ("gemma", "unloaded")], "SAVED-KEY-7f3a").await;
        let env = Env::new(json!([row_at(&mock.url, Some("SAVED-KEY-7f3a"), Some(true), "qwen")]));
        let admin = env.token("admin", ADMIN);

        let found = discover(&env, &admin, json!({"service": "openai", "url": mock.url, "row_id": "row-qwen"})).await;
        assert_eq!(found.status, StatusCode::OK, "{}", found.text());
        assert_eq!(found.json(), json!({"models": [{"id": "qwen", "loaded": true}, {"id": "gemma", "loaded": false}], "router_mode": true}));
        assert!(!found.text().contains("SAVED-KEY"));
        assert_eq!(mock.seen().last().unwrap().authorization.as_deref(), Some("Bearer SAVED-KEY-7f3a"));

        // The URL as the row has it, with a slash more, is the row's.
        let slash = discover(&env, &admin, json!({"service": "openai", "url": format!("{}/", mock.url), "row_id": "row-qwen"})).await;
        assert_eq!(slash.status, StatusCode::OK);

        // A typed key wins over the saved one.
        let typed = MockLlamaRouter::start(&[("m", "loaded")], "TYPED-KEY-7f3a").await;
        let found = discover(&env, &admin, json!({"service": "openai", "url": typed.url, "api_key": "TYPED-KEY-7f3a", "row_id": "row-qwen"})).await;
        assert_eq!(found.status, StatusCode::OK, "{}", found.text());
        assert_eq!(typed.seen().last().unwrap().authorization.as_deref(), Some("Bearer TYPED-KEY-7f3a"));

        // The saved key does not go to another URL, nor to another service's row; a wrong key is a refusal.
        let other = MockLlamaRouter::start(&[("m", "loaded")], "OTHER-KEY").await;
        let refused = discover(&env, &admin, json!({"service": "openai", "url": other.url, "row_id": "row-qwen"})).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_GATEWAY, "discover_refused"));
        assert_eq!(refused.json()["error"]["detail"], "HTTP 401 Unauthorized");
        assert_eq!(other.seen().last().unwrap().authorization, None, "no key went to a URL it was not given for");
        let wrong = discover(&env, &admin, json!({"service": "openai", "url": other.url, "api_key": "WRONG-KEY-7f3a"})).await;
        assert_eq!(wrong.code(), "discover_refused");
        assert!(!wrong.text().contains("WRONG-KEY"));
        assert!(!logs.text().contains("-7f3a"), "no key in the log: {}", logs.text());
    }

    /// What is not asked: a URL that is not http(s), one with a user, a query, a
    /// link-local address or no host; a service that is not an LLM's; an unknown
    /// row; a body that is not one.
    #[tokio::test]
    async fn a_discovery_refuses_a_url_the_router_should_not_get() {
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        for url in ["file:///etc/passwd", "ftp://127.0.0.1/", "http://user:pass@127.0.0.1:8080/v1", "http://127.0.0.1:8080/v1?x=1", "http://169.254.169.254/latest/meta-data", "http://[fe80::1]/", "http://[::ffff:169.254.169.254]/", "http://", "gopher://x", "", "not a url"] {
            let refused = discover(&env, &admin, json!({"service": "openai", "url": url})).await;
            assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_url"), "{url}: {}", refused.text());
        }
        assert_eq!(discover(&env, &admin, json!({"service": "whisper", "url": "http://127.0.0.1:1"})).await.code(), "invalid_service");
        assert_eq!(discover(&env, &admin, json!({"service": "openai", "url": "http://127.0.0.1:1", "row_id": "nobody"})).await.status, StatusCode::NOT_FOUND);
        assert_eq!(discover(&env, &admin, json!({"service": "openai"})).await.code(), "invalid_json");
        assert_eq!(discover(&env, &admin, json!({"service": "openai", "url": "http://127.0.0.1:1", "extra": 1})).await.code(), "invalid_json");
        let closed = discover(&env, &admin, json!({"service": "openai", "url": "http://127.0.0.1:1/v1"})).await;
        assert_eq!((closed.status, closed.code().as_str()), (StatusCode::BAD_GATEWAY, "discover_unreachable"));
    }

    /// An Ollama and an Anthropic server are listed through the same route.
    #[tokio::test]
    async fn a_discovery_lists_the_other_two_families_too() {
        use axum::routing::get;
        let app = axum::Router::new()
            .route("/api/tags", get(|| async { axum::Json(json!({"models": [{"name": "gemma4:e4b"}]})) }))
            .route("/api/ps", get(|| async { axum::Json(json!({"models": [{"name": "gemma4:e4b"}]})) }))
            .route("/v1/models", get(|| async { axum::Json(json!({"data": [{"id": "claude-sonnet-4-6"}], "has_more": false, "last_id": "claude-sonnet-4-6"})) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let ollama = discover(&env, &admin, json!({"service": "ollama", "url": url})).await;
        assert_eq!(ollama.json(), json!({"models": [{"id": "gemma4:e4b", "loaded": true}], "router_mode": null}), "{}", ollama.text());
        let anthropic = discover(&env, &admin, json!({"service": "anthropic", "url": url, "api_key": "sk-ant-x"})).await;
        assert_eq!(anthropic.json(), json!({"models": [{"id": "claude-sonnet-4-6", "loaded": null}], "router_mode": null}), "{}", anthropic.text());
    }

    /// What a server's list says of each model's window and images comes with
    /// it, in the servers' own names (model-facts-from-backend-2026-11-22.md):
    /// a patched router's `meta.n_ctx`, an unpatched one's launch arguments,
    /// vLLM's `max_model_len`, Strata's `meta.n_ctx`; never the trained length
    /// alone. Nothing else is asked for it.
    #[tokio::test]
    async fn a_discovery_says_the_window_and_images_the_list_says() {
        use axum::routing::get;
        let list = json!({"data": [
            {"id": "gemma4-12b", "context_length": 262144, "meta": {"n_ctx": 32768}, "architecture": {"input_modalities": ["text", "image", "audio"]}, "status": {"value": "unloaded", "args": []}},
            {"id": "plain-router", "context_length": 262144, "architecture": {"input_modalities": ["text"]}, "status": {"value": "unloaded", "args": ["--ctx-size", "65536", "--parallel", "4"]}},
            {"id": "vllm-model", "max_model_len": 8192},
            {"id": "trained-only", "context_length": 262144}
        ]});
        let app = axum::Router::new().route("/v1/models", get(move || { let list = list.clone(); async move { axum::Json(list) } }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let found = discover(&env, &admin, json!({"service": "openai", "url": url})).await;
        assert_eq!(found.json()["models"], json!([
            {"id": "gemma4-12b", "loaded": false, "context_length": 32768, "images": true},
            {"id": "plain-router", "loaded": false, "context_length": 16384, "images": false},
            {"id": "vllm-model", "loaded": null, "context_length": 8192},
            {"id": "trained-only", "loaded": null}
        ]), "{}", found.text());

        let strata = axum::Router::new().route("/v1/models", get(|| async {
            axum::Json(json!({"data": [{"id": "qwen3.8-flash-next-sync-xs", "type": "model", "meta": {"n_ctx": 262144}, "architecture": {"input_modalities": ["text", "image"]}}], "has_more": false}))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let strata_url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, strata).await.unwrap() });
        let found = discover(&env, &admin, json!({"service": "strata", "url": strata_url})).await;
        assert_eq!(found.json()["models"], json!([{"id": "qwen3.8-flash-next-sync-xs", "loaded": null, "context_length": 262144, "images": true}]), "{}", found.text());
    }

    /// Without `service` the kinds are tried in turn and the answer says which answered; a server that answers to none is
    /// the failure of the one that said the most (a wrong key over a closed port).
    #[tokio::test]
    async fn a_discovery_without_a_kind_finds_it_and_says_which() {
        use axum::routing::get;
        let ollama = axum::Router::new().route("/api/tags", get(|| async { axum::Json(json!({"models": [{"name": "gemma4:e4b"}]})) })).route("/api/ps", get(|| async { axum::Json(json!({"models": []})) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ollama_url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, ollama).await.unwrap() });
        let mock = MockLlamaRouter::start(&[("qwen", "loaded")], "KEY-7f3a").await;
        let env = Env::new(table());
        let admin = env.token("admin", ADMIN);
        let found = discover(&env, &admin, json!({"url": ollama_url})).await;
        assert_eq!(found.status, StatusCode::OK, "{}", found.text());
        assert_eq!((found.json()["service"].as_str(), found.json()["models"][0]["id"].as_str()), (Some("ollama"), Some("gemma4:e4b")));
        let openai = discover(&env, &admin, json!({"url": mock.url, "api_key": "KEY-7f3a"})).await;
        assert_eq!((openai.status, openai.json()["service"].as_str()), (StatusCode::OK, Some("openai")), "{}", openai.text());
        // With a kind named, the answer does not say it again.
        let named = discover(&env, &admin, json!({"service": "ollama", "url": ollama_url})).await;
        assert!(named.json().get("service").is_none());
        // A server that refuses the key is a refusal, not "unreachable"; a closed port is unreachable.
        let wrong = discover(&env, &admin, json!({"url": mock.url, "api_key": "WRONG-KEY"})).await;
        assert_eq!((wrong.status, wrong.code().as_str()), (StatusCode::BAD_GATEWAY, "discover_refused"), "{}", wrong.text());
        let closed = discover(&env, &admin, json!({"url": "http://127.0.0.1:1/v1"})).await;
        assert_eq!(closed.code(), "discover_unreachable");
    }

    /// A row that is down says why, as a code (admin-ui-usability-2026-11-20.md J5).
    #[test]
    fn what_went_wrong_with_a_row_is_a_code() {
        for (said, code) in [
            ("error sending request for url (http://127.0.0.1:8604/): client error (Connect): tcp connect error: Connection refused (os error 111)", "refused"),
            ("operation timed out", "timeout"),
            ("error trying to connect: dns error: failed to lookup address information: Name or service not known", "dns"),
            ("error trying to connect: invalid peer certificate: UnknownIssuer", "tls"),
            ("HTTP 401 Unauthorized", "unauthorized"),
            ("HTTP 403", "unauthorized"),
            ("HTTP 503 Service Unavailable", "http_status"),
            ("HTTP 404: model 'gemma4' not found, try pulling it first", "model_missing"),
            ("not an embedding row", "bad_response"),
        ] {
            assert_eq!(problem_code(said), code, "{said}");
        }
    }

    /// The latest calls are kept in the router's memory, newest first, with who asked and how it ended, and the admin
    /// reads them filtered; a call to the admin's own API is not one of them, and no body is kept.
    #[tokio::test]
    async fn the_latest_calls_are_listed_with_their_filters() {
        use ai_router_core::ai_service_client::mock::{Behavior, MockEngine};
        let engine = MockEngine::start().await;
        engine.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
        let env = Env::new(json!([{"service": "kokoro", "url": engine.url, "id": "voice", "group": "g1"}]));
        let admin = env.token("admin", r#"{"admin": true, "services": ["tts"], "models": ["*"]}"#);
        let app = env.token("app", r#"{"services": ["tts"], "models": ["*"]}"#);
        let ok = env.post_json(&app, "/v1/audio/speech", &[], json!({"model": "voice", "input": "こんにちは SECRET-WORDS"})).await;
        assert_eq!(ok.status, StatusCode::OK, "{}", ok.text());
        let missing = env.post_json(&app, "/v1/audio/speech", &[], json!({"model": "nowhere", "input": "x"})).await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
        let all = env.get(&admin, "/admin/activity").await;
        assert_eq!(all.status, StatusCode::OK, "{}", all.text());
        assert!(!all.text().contains("SECRET-WORDS"), "no body is kept");
        let entries = all.json()["entries"].as_array().unwrap().clone();
        assert_eq!(entries.len(), 2, "the admin's own call is not one: {entries:?}");
        assert_eq!((entries[0]["status"].as_u64(), entries[0]["error"]["code"].as_str(), entries[0]["row_id"].is_null()), (Some(404), Some("model_not_found"), true), "newest first");
        assert_eq!((entries[1]["status"].as_u64(), entries[1]["row_id"].as_str(), entries[1]["token_name"].as_str(), entries[1]["route"].as_str()), (Some(200), Some("voice"), Some("app"), Some("/v1/audio/speech")));
        assert!(entries[1]["error"].is_null() && entries[1]["took_ms"].as_u64().is_some() && entries[1]["at"].as_i64().unwrap() > 0);
        let failed = env.get(&admin, "/admin/activity?failed=true").await.json();
        assert_eq!(failed["entries"].as_array().unwrap().len(), 1);
        let by_row = env.get(&admin, "/admin/activity?row_id=voice&limit=5").await.json();
        assert_eq!(by_row["entries"].as_array().unwrap().len(), 1);
        assert_eq!(env.get(&admin, "/admin/activity?token=nobody").await.json()["entries"], json!([]));
        assert_eq!(env.get(&admin, "/admin/activity?limit=x").await.code(), "invalid_limit");
        assert_eq!(env.get(&admin, "/admin/activity?failed=maybe").await.code(), "invalid_failed");
        // A token that last called is told by the tokens' list; one that never has is not.
        let tokens = env.get(&admin, "/admin/tokens").await.json();
        let last = |name: &str| tokens["tokens"].as_array().unwrap().iter().find(|token| token["name"] == name).unwrap()["last_used_at"].clone();
        assert!(last("app").as_i64().unwrap() > 0 && last("admin").as_i64().is_some(), "the admin's own calls count too");
        let other = env.post_json(&admin, "/admin/tokens", &[], json!({"name": "idle"})).await.json();
        assert!(other["token"]["last_used_at"].is_null());
    }

    /// Each GPU group, its memory, and the models loaded on it: since when, in use, how large; what is not known is null.
    #[tokio::test]
    async fn the_gpus_list_their_loaded_models_and_say_null_for_what_is_not_known() {
        use ai_router_core::arbiter::gpu::LeaseClass;
        let env = Env::configured(
            json!([
                {"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"},
                {"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"},
                {"service": "ollama", "url": "http://127.0.0.1:11435", "model": "qwen", "id": "other", "group": "gpu2"}
            ]),
            |serving| {
                serving.group_labels.insert("gpu1".to_string(), "Tesla P40".to_string());
            },
        );
        let admin = env.token("admin", ADMIN);
        let rows = crate::endpoints::load(&env.db).unwrap();
        let gpu = env.state.serving.gpu;
        let key = ai_router_core::gpu_group::endpoint_key(&rows[0]);
        let used = gpu.use_model(&key, LeaseClass::Interactive, std::time::Duration::from_secs(1)).await.unwrap();
        let gpus = env.get(&admin, "/admin/gpus").await.json();
        let listed = gpus["gpus"].as_array().unwrap();
        assert_eq!(listed.iter().map(|gpu| gpu["id"].as_str().unwrap()).collect::<Vec<_>>(), ["gpu1", "gpu2"]);
        let first = &listed[0];
        assert_eq!((first["name"].as_str(), first["vram_total"].is_null(), first["vram_used"].is_null()), (Some("Tesla P40"), true, true), "no memory said, no size said: null and not 0");
        assert_eq!(first["loaded"].as_array().unwrap().len(), 1);
        let model = &first["loaded"][0];
        assert_eq!((model["row_id"].as_str(), model["model"].as_str(), model["in_use"].as_bool(), model["vram"].is_null()), (Some("local"), Some("gemma4"), Some(true), true));
        assert!(model["since"].as_i64().unwrap() > 0);
        assert_eq!((listed[1]["name"].as_str(), listed[1]["loaded"].as_array().unwrap().len(), listed[1]["vram_used"].is_null()), (Some("gpu2"), 0, true), "nothing loaded and no memory said: not known to be 0");
        // With the memory said and the size seen, what is used is known.
        gpu.set_budget("gpu1", Some(24 << 30), 512 << 20);
        gpu.observe_size(&key, 6 << 30);
        drop(used);
        let again = env.get(&admin, "/admin/gpus").await.json();
        let first = &again["gpus"][0];
        assert_eq!((first["vram_total"].as_u64(), first["vram_used"].as_u64(), first["loaded"][0]["vram"].as_u64(), first["loaded"][0]["in_use"].as_bool()), (Some(24 << 30), Some(6 << 30), Some(6 << 30), Some(false)));
        assert!(again["gpus"][1]["vram_used"].is_null());
    }

    async fn unload(env: &Env, token: &str, row_id: &str) -> Answer {
        env.post_json(token, "/admin/endpoints/unload", &[], json!({"row_id": row_id})).await
    }

    /// A router-mode row is unloaded through its own URL and key, once, and the
    /// answer says so; one the arbiter says is in use is not touched; a row that
    /// has no way to let go says why, in a 200; an id that is no row is a 404.
    #[tokio::test]
    async fn an_unload_is_asked_of_a_router_row_and_refused_for_a_model_in_use_or_without_a_way() {
        use ai_router_core::arbiter::gpu::LeaseClass;
        let mock = MockLlamaRouter::start(&[("qwen", "loaded"), ("gemma", "loaded")], "UP-KEY").await;
        let env = Env::new(json!([
            row_at(&mock.url, Some("UP-KEY"), Some(true), "qwen"),
            row_at(&mock.url, Some("UP-KEY"), Some(true), "gemma"),
            {"service": "openai", "url": "http://127.0.0.1:1/v1", "model": "plain", "id": "row-plain", "group": "solo"},
            {"service": "anthropic", "url": "https://api.anthropic.com", "model": "claude", "id": "row-claude", "group": "cloud"},
            {"service": "yomitoku", "url": "http://127.0.0.1:9", "id": "ocr", "group": "gpu1"}
        ]));
        let admin = env.token("admin", ADMIN);

        // In use: not unloaded.
        let key = ai_router_core::gpu_group::endpoint_key(&crate::endpoints::load(&env.db).unwrap()[1]);
        let used = env.state.serving.gpu.use_model(&key, LeaseClass::Batch, std::time::Duration::from_secs(1)).await.unwrap();
        let busy = unload(&env, &admin, "row-gemma").await;
        assert_eq!(busy.status, StatusCode::OK);
        assert_eq!(busy.json()["released"], false);
        assert!(busy.json()["detail"].as_str().unwrap().contains("1 件"), "{}", busy.text());
        assert_eq!(mock.unloads(), 0);
        drop(used);

        let done = unload(&env, &admin, "row-qwen").await;
        assert_eq!((done.status, done.json()), (StatusCode::OK, json!({"released": true})), "{}", done.text());
        assert_eq!(mock.status("qwen").as_deref(), Some("unloaded"));
        assert_eq!(mock.status("gemma").as_deref(), Some("loaded"), "only the row's model");
        assert!(mock.seen().iter().all(|request| request.authorization.as_deref() == Some("Bearer UP-KEY")));
        assert!(!done.text().contains("UP-KEY"));
        let again = unload(&env, &admin, "row-qwen").await;
        assert_eq!(again.json()["released"], true, "a model already gone is gone");
        assert_eq!(mock.unloads(), 1);

        for (id, said) in [("row-plain", "ルーターモード"), ("row-claude", "Anthropic"), ("ocr", "応えませんでした")] {
            let refused = unload(&env, &admin, id).await;
            assert_eq!(refused.status, StatusCode::OK, "{id}");
            assert_eq!(refused.json()["released"], false, "{id}");
            assert!(refused.json()["detail"].as_str().unwrap().contains(said), "{id}: {}", refused.text());
        }
        assert_eq!(unload(&env, &admin, "nobody").await.status, StatusCode::NOT_FOUND);
        assert_eq!(env.post_json(&admin, "/admin/endpoints/unload", &[], json!({})).await.code(), "invalid_json");

        // A server that is not a router, a list that does not answer, a model that stays.
        let single = MockLlamaRouter::start(&[("m", "loaded")], "").await;
        single.set(ai_router_core::ai_service_client::mock_llama_router::LlamaBehavior { single_model: true, ..Default::default() });
        let env = Env::new(json!([row_at(&single.url, None, Some(true), "m")]));
        let admin = env.token("admin", ADMIN);
        let not_router = unload(&env, &admin, "row-m").await.json();
        assert_eq!(not_router["released"], false);
        assert!(not_router["detail"].as_str().unwrap().contains("status"));
        single.set(ai_router_core::ai_service_client::mock_llama_router::LlamaBehavior { list_fails: true, ..Default::default() });
        assert_eq!(unload(&env, &admin, "row-m").await.json()["released"], false);
        single.set(ai_router_core::ai_service_client::mock_llama_router::LlamaBehavior { refuse_unload: Some(403), ..Default::default() });
        let refused = unload(&env, &admin, "row-m").await.json();
        assert_eq!(refused["released"], false);
        assert!(refused["detail"].as_str().unwrap().contains("HTTP 403"), "{refused}");
    }
    /// A row that is not an LLM's is unloaded too (unload-every-model-2026-11-30.md): haru-server through
    /// its `POST /unload` (with its key as `X-API-Key`), an AI service (YuE2-V100's `music-gen`) through
    /// `POST /api/ai/unload`; the table forgets the model once the engine says it let go. One in use is not
    /// touched, a refusal and a model that stays are said, YuE2-Turbo has no way, and `/admin/gpus` says
    /// which loaded model the screen may offer to unload.
    #[tokio::test]
    async fn a_service_row_is_unloaded_in_its_own_words_and_the_table_follows() {
        use ai_router_core::arbiter::gpu::LeaseClass;
        use axum::routing::{get, post};
        use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};
        use std::sync::Arc;
        let serve = |app: axum::Router| async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await });
            url
        };
        // haru-server: `ready` until it is told to unload; `refuse` answers the unload with that status instead.
        let (ready, refuse, unloads) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicU16::new(0)), Arc::new(AtomicU32::new(0)));
        let (r1, r2, f, u) = (ready.clone(), ready.clone(), refuse.clone(), unloads.clone());
        let haru = serve(
            axum::Router::new()
                .route("/health", get(move || { let ready = r1.clone(); async move { Json(json!({"ready": ready.load(Ordering::SeqCst), "busy": false, "sessions": 0, "max_sessions": 1, "vram_bytes": null, "model": "m", "voices": [], "default_voice": null})) } }))
                .route("/unload", post(move |headers: axum::http::HeaderMap| {
                    let (ready, refuse, unloads) = (r2.clone(), f.clone(), u.clone());
                    async move {
                        assert_eq!(headers.get("x-api-key").and_then(|value| value.to_str().ok()), Some("HARU-KEY"));
                        unloads.fetch_add(1, Ordering::SeqCst);
                        match refuse.load(Ordering::SeqCst) {
                            0 => {
                                ready.store(false, Ordering::SeqCst);
                                (StatusCode::OK, Json(json!({"ok": true})))
                            }
                            // Answers yes and keeps it.
                            200 => (StatusCode::OK, Json(json!({"ok": true}))),
                            status => (StatusCode::from_u16(status).unwrap(), Json(json!({"error": {"code": "busy", "message": "a session runs"}}))),
                        }
                    }
                })),
        )
        .await;
        let music_loaded = Arc::new(AtomicBool::new(true));
        let (m1, m2) = (music_loaded.clone(), music_loaded.clone());
        let music = serve(
            axum::Router::new()
                .route("/api/ai/status", get(move || { let loaded = m1.clone(); async move { Json(json!({"status": "ok", "loaded": loaded.load(Ordering::SeqCst), "busy": false})) } }))
                .route("/api/ai/unload", post(move || { let loaded = m2.clone(); async move { loaded.store(false, Ordering::SeqCst); Json(json!({"status": "ok"})) } })),
        )
        .await;
        let env = Env::new(json!([
            {"service": "haru-server", "url": haru, "id": "haru", "group": "V100", "api_key": "HARU-KEY"},
            {"service": "music-gen", "url": music, "id": "music", "group": "V100"},
            {"service": "yue2-turbo", "url": "http://127.0.0.1:9", "id": "turbo", "group": "turbo"}
        ]));
        let admin = env.token("admin", ADMIN);
        let rows = crate::endpoints::load(&env.db).unwrap();
        let gpu = env.state.serving.gpu;
        let (haru_key, music_key, turbo_key) = (ai_router_core::gpu_group::endpoint_key(&rows[0]), ai_router_core::gpu_group::endpoint_key(&rows[1]), ai_router_core::gpu_group::endpoint_key(&rows[2]));

        // In use (a dialogue): not touched.
        let used = gpu.use_model(&haru_key, LeaseClass::Interactive, std::time::Duration::from_secs(1)).await.unwrap();
        let listed = env.get(&admin, "/admin/gpus").await.json();
        let haru_line = listed["gpus"].as_array().unwrap().iter().find(|gpu| gpu["id"] == "V100").unwrap()["loaded"][0].clone();
        assert_eq!((haru_line["row_id"].as_str(), haru_line["unloadable"].as_bool()), (Some("haru"), Some(true)));
        let busy = unload(&env, &admin, "haru").await.json();
        assert_eq!(busy["released"], false);
        assert!(busy["detail"].as_str().unwrap().contains("1 件"), "{busy}");
        assert_eq!(unloads.load(Ordering::SeqCst), 0);
        drop(used);

        // Refused (409), then said yes but kept: the table keeps it both times.
        refuse.store(409, Ordering::SeqCst);
        assert_eq!(unload(&env, &admin, "haru").await.json()["released"], false);
        refuse.store(200, Ordering::SeqCst);
        let kept = unload(&env, &admin, "haru").await.json();
        assert_eq!(kept["released"], false);
        assert!(kept["detail"].as_str().unwrap().contains("まだ読み込まれたまま"), "{kept}");
        assert!(gpu.is_loaded(&haru_key));

        refuse.store(0, Ordering::SeqCst);
        let done = unload(&env, &admin, "haru").await;
        assert_eq!(done.json(), json!({"released": true}), "{}", done.text());
        assert!(!ready.load(Ordering::SeqCst) && !gpu.is_loaded(&haru_key), "the table forgot it");
        assert_eq!(unloads.load(Ordering::SeqCst), 3);
        assert!(!done.text().contains("HARU-KEY"));

        // The music engine of the protocols.
        drop(gpu.use_model(&music_key, LeaseClass::Interactive, std::time::Duration::from_secs(1)).await.unwrap());
        assert_eq!(unload(&env, &admin, "music").await.json(), json!({"released": true}));
        assert!(!music_loaded.load(Ordering::SeqCst) && !gpu.is_loaded(&music_key));

        // YuE2-Turbo keeps its weights: no way, and the screen is not offered one.
        drop(gpu.use_model(&turbo_key, LeaseClass::Interactive, std::time::Duration::from_secs(1)).await.unwrap());
        let turbo = unload(&env, &admin, "turbo").await.json();
        assert_eq!(turbo["released"], false);
        assert!(turbo["detail"].as_str().unwrap().contains("YuE2-Turbo"), "{turbo}");
        let listed = env.get(&admin, "/admin/gpus").await.json();
        let turbo_line = listed["gpus"].as_array().unwrap().iter().find(|gpu| gpu["id"] == "turbo").unwrap()["loaded"][0].clone();
        assert_eq!(turbo_line["unloadable"], false);
    }

    /// A `strata` row is unloaded through Strata's own `POST /v1/unload` (with its
    /// key as a bearer) and the screen is told when the model is gone, when Strata is
    /// busy (`409`), and when it is already unloaded (nothing is sent).
    #[tokio::test]
    async fn a_strata_row_is_unloaded_through_its_own_command() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::Arc;
        let (loaded, busy, unloads) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(true)), Arc::new(AtomicU32::new(0)));
        let (l1, l2, b, u) = (loaded.clone(), loaded.clone(), busy.clone(), unloads.clone());
        let app = axum::Router::new()
            .route("/health", axum::routing::get(move || { let loaded = l1.clone(); async move { axum::Json(json!({"service": "strata", "loaded": loaded.load(Ordering::SeqCst)})) } }))
            .route("/v1/unload", axum::routing::post(move |headers: axum::http::HeaderMap| {
                let (loaded, busy, unloads) = (l2.clone(), b.clone(), u.clone());
                async move {
                    assert_eq!(headers.get("authorization").and_then(|value| value.to_str().ok()), Some("Bearer STRATA-KEY"));
                    unloads.fetch_add(1, Ordering::SeqCst);
                    if busy.load(Ordering::SeqCst) {
                        return (StatusCode::CONFLICT, axum::Json(json!({"error": {"message": "busy"}})));
                    }
                    loaded.store(false, Ordering::SeqCst);
                    (StatusCode::OK, axum::Json(json!({"unloaded": true})))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let env = Env::new(json!([{"service": "strata", "url": url, "model": "qwen", "id": "row-strata", "group": "remote1", "api_key": "STRATA-KEY"}]));
        let admin = env.token("admin", ADMIN);

        let refused = unload(&env, &admin, "row-strata").await.json();
        assert_eq!(refused["released"], false);
        assert!(refused["detail"].as_str().unwrap().contains("409"), "{refused}");
        busy.store(false, Ordering::SeqCst);
        assert_eq!(unload(&env, &admin, "row-strata").await.json(), json!({"released": true}));
        assert_eq!(unload(&env, &admin, "row-strata").await.json(), json!({"released": true}), "already gone");
        assert_eq!(unloads.load(Ordering::SeqCst), 2, "the second ask sent nothing");
    }

    /// A `strata` row whose URL is a llama-swap (strata-llama-swap-2026-11-28.md,
    /// #21) is unloaded through its `POST /api/models/unload/<model>`: that row's
    /// model alone, the other row's stays.
    #[tokio::test]
    async fn a_strata_row_behind_llama_swap_is_unloaded_by_its_model() {
        use std::sync::{Arc, Mutex};
        let running = Arc::new(Mutex::new(vec!["inkling".to_string(), "qwen".to_string()]));
        let (r1, r2) = (running.clone(), running.clone());
        let app = axum::Router::new()
            .route("/health", axum::routing::get(|| async { "OK" }))
            .route("/running", axum::routing::get(move || { let running = r1.clone(); async move { axum::Json(json!({"running": running.lock().unwrap().iter().map(|model| json!({"model": model, "state": "ready"})).collect::<Vec<_>>()})) } }))
            .route("/api/models/unload/*model", axum::routing::post(move |axum::extract::Path(model): axum::extract::Path<String>| { let running = r2.clone(); async move { running.lock().unwrap().retain(|name| *name != model); "OK" } }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let env = Env::new(json!([
            {"service": "strata", "url": url, "model": "inkling", "id": "row-inkling", "group": "V100", "api_key": "SWAP-KEY"},
            {"service": "strata", "url": url, "model": "qwen", "id": "row-qwen", "group": "V100", "api_key": "SWAP-KEY"}
        ]));
        let admin = env.token("admin", ADMIN);
        assert_eq!(unload(&env, &admin, "row-inkling").await.json(), json!({"released": true}));
        assert_eq!(*running.lock().unwrap(), ["qwen"]);
    }
}
