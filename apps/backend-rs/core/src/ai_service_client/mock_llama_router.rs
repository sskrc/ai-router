//! A server that speaks `llama-server`'s router mode (`GET /models`,
//! `POST /models/unload`), for the tests only: the backend's side of an
//! `openai` row that says `router_mode` is tried against it
//! (`LlmServer::release_model`, `gpu_group::evict_model`).
//!
//! It keeps the shapes the backend reads (`data[].id`, `data[].status.value`,
//! `{"success": true}`, an error as `{"error": {"message"}}`) and the
//! Bearer key. A test turns its misbehaviours on with [`MockLlamaRouter::set`],
//! and reads what reached it with [`MockLlamaRouter::seen`], each request with
//! the `Authorization` it came with.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::sync::Arc;

/// What the server does wrong.
#[derive(Debug, Clone, Default)]
pub struct LlamaBehavior {
    /// The list has no `status` (a single-model server, not a router).
    pub single_model: bool,
    /// The unload is refused with this status.
    pub refuse_unload: Option<u16>,
    /// The unload is accepted and the model never goes.
    pub never_unloads: bool,
    /// The first this many unloads answer `503` before one is accepted.
    pub busy_unloads: u32,
    /// `GET /models` answers `500`.
    pub list_fails: bool,
}

/// One request that reached the server.
#[derive(Debug, Clone, PartialEq)]
pub struct LlamaRequest {
    pub method: &'static str,
    pub path: String,
    /// The `Authorization` header as it came.
    pub authorization: Option<String>,
    pub body: Value,
}

#[derive(Default)]
struct Server {
    /// The key the server asks for (`--api-key`); empty: none.
    key: String,
    /// `(id, status)`.
    models: Mutex<Vec<(String, String)>>,
    behavior: Mutex<LlamaBehavior>,
    seen: Mutex<Vec<LlamaRequest>>,
}

/// A running mock of a llama-server in router mode.
pub struct MockLlamaRouter {
    /// Its server root (a row's `url` is this, or this with `/v1`).
    pub url: String,
    server: Arc<Server>,
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": { "message": message, "code": status.as_u16() } }))).into_response()
}

fn record(server: &Server, method: &'static str, path: &str, headers: &HeaderMap, body: Value) -> Option<Response> {
    let authorization = headers.get("authorization").and_then(|value| value.to_str().ok()).map(str::to_string);
    server.seen.lock().push(LlamaRequest { method, path: path.to_string(), authorization: authorization.clone(), body });
    if !server.key.is_empty() && authorization.as_deref() != Some(format!("Bearer {}", server.key).as_str()) {
        return Some(refuse(StatusCode::UNAUTHORIZED, "Invalid API Key"));
    }
    None
}

async fn list(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if let Some(answer) = record(&server, "GET", "/models", &headers, Value::Null) {
        return answer;
    }
    let behavior = server.behavior.lock().clone();
    if behavior.list_fails {
        return refuse(StatusCode::INTERNAL_SERVER_ERROR, "no list");
    }
    let data: Vec<Value> = server
        .models
        .lock()
        .iter()
        .map(|(id, status)| if behavior.single_model { json!({ "id": id, "object": "model" }) } else { json!({ "id": id, "object": "model", "status": { "value": status } }) })
        .collect();
    Json(json!({ "object": "list", "data": data })).into_response()
}

async fn unload(State(server): State<Arc<Server>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Some(answer) = record(&server, "POST", "/models/unload", &headers, body.clone()) {
        return answer;
    }
    let mut behavior = server.behavior.lock();
    if let Some(status) = behavior.refuse_unload {
        return refuse(StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST), "refused");
    }
    if behavior.busy_unloads > 0 {
        behavior.busy_unloads -= 1;
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "busy");
    }
    let never = behavior.never_unloads;
    drop(behavior);
    let id = body.get("model").and_then(Value::as_str).unwrap_or_default();
    let mut models = server.models.lock();
    let Some(model) = models.iter_mut().find(|(name, _)| name == id) else { return refuse(StatusCode::NOT_FOUND, "model not found") };
    if !never {
        model.1 = "unloaded".to_string();
    }
    Json(json!({ "success": true })).into_response()
}

impl MockLlamaRouter {
    /// A router that holds `models` as `(id, status)`, asking for `key` as a
    /// Bearer key when it is not empty.
    pub async fn start(models: &[(&str, &str)], key: &str) -> Self {
        let server = Arc::new(Server {
            key: key.to_string(),
            models: Mutex::new(models.iter().map(|(id, status)| (id.to_string(), status.to_string())).collect()),
            ..Default::default()
        });
        let app = axum::Router::new().route("/models", get(list)).route("/models/unload", post(unload)).with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock");
        let address = listener.local_addr().expect("the mock's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url: format!("http://{address}"), server }
    }

    pub fn set(&self, behavior: LlamaBehavior) {
        *self.server.behavior.lock() = behavior;
    }

    /// The status of `id` now.
    pub fn status(&self, id: &str) -> Option<String> {
        self.server.models.lock().iter().find(|(name, _)| name == id).map(|(_, status)| status.clone())
    }

    /// Every request that reached the server, in order.
    pub fn seen(&self) -> Vec<LlamaRequest> {
        self.server.seen.lock().clone()
    }

    /// How many `POST /models/unload` reached it.
    pub fn unloads(&self) -> usize {
        self.seen().iter().filter(|request| request.path == "/models/unload").count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mock lists with the router's `status`, unloads the model it is told
    /// to, and asks for its key.
    #[tokio::test]
    async fn it_lists_unloads_and_asks_for_the_key() {
        let mock = MockLlamaRouter::start(&[("a", "loaded"), ("b", "unloaded")], "k").await;
        let client = reqwest::Client::new();
        let denied = client.get(format!("{}/models", mock.url)).send().await.unwrap();
        assert_eq!(denied.status(), 401);
        let listed: Value = client.get(format!("{}/models", mock.url)).bearer_auth("k").send().await.unwrap().json().await.unwrap();
        assert_eq!(listed["data"][0]["status"]["value"], "loaded");
        let done = client.post(format!("{}/models/unload", mock.url)).bearer_auth("k").json(&json!({ "model": "a" })).send().await.unwrap();
        assert_eq!(done.status(), 200);
        assert_eq!(mock.status("a").as_deref(), Some("unloaded"));
        let missing = client.post(format!("{}/models/unload", mock.url)).bearer_auth("k").json(&json!({ "model": "zz" })).send().await.unwrap();
        assert_eq!(missing.status(), 404);
    }

    fn endpoint(mock: &MockLlamaRouter, key: Option<&str>) -> llm_wire::openai_compat::Endpoint {
        // The row's URL ends in `/v1`; the router's commands are at the root.
        llm_wire::openai_compat::Endpoint { base_url: format!("{}/v1", mock.url), api_key: key.map(str::to_string) }
    }

    async fn unload(mock: &MockLlamaRouter, key: Option<&str>, model: &str) -> llm_wire::openai_compat::RouterUnload {
        llm_wire::openai_compat::unload_router_model(&reqwest::Client::new(), &endpoint(mock, key), model, 4, Duration::from_millis(5)).await
    }

    use llm_wire::openai_compat::RouterUnload;
    use std::time::Duration;

    /// A loaded model is looked up, sent one unload at the root with the row's
    /// key, and read again until it is gone; one that is not loaded is sent
    /// nothing.
    #[tokio::test]
    async fn a_loaded_model_is_unloaded_once_and_a_resting_one_is_not_touched() {
        let mock = MockLlamaRouter::start(&[("a", "loaded"), ("b", "sleeping"), ("c", "unloaded")], "k").await;
        assert_eq!(unload(&mock, Some("k"), "a").await, RouterUnload::Gone);
        assert_eq!(mock.status("a").as_deref(), Some("unloaded"));
        let seen = mock.seen();
        assert_eq!(seen.iter().map(|request| (request.method, request.path.as_str())).collect::<Vec<_>>(), [("GET", "/models"), ("POST", "/models/unload"), ("GET", "/models")]);
        assert_eq!(seen[1].body, json!({ "model": "a" }));
        assert!(seen.iter().all(|request| request.authorization.as_deref() == Some("Bearer k")));

        for model in ["b", "c", "nobody"] {
            assert_eq!(unload(&mock, Some("k"), model).await, RouterUnload::Gone, "{model}");
        }
        assert_eq!(mock.unloads(), 1, "a model that is not loaded, or not listed, is sent no unload");
    }

    /// A single-model server lists no `status`: it is asked nothing but the
    /// list. A list that does not answer ends it as well.
    #[tokio::test]
    async fn a_server_that_is_not_a_router_is_sent_no_unload() {
        let mock = MockLlamaRouter::start(&[("a", "loaded")], "").await;
        mock.set(LlamaBehavior { single_model: true, ..Default::default() });
        assert_eq!(unload(&mock, None, "a").await, RouterUnload::NotARouter);
        mock.set(LlamaBehavior { list_fails: true, ..Default::default() });
        assert_eq!(unload(&mock, None, "a").await, RouterUnload::Unlisted);
        assert_eq!(mock.unloads(), 0);
    }

    /// A refusal that asking again does not change ends it at the first
    /// answer (a wrong key, an unknown route); a busy server is asked again
    /// until it accepts; a model that never goes ends after the checks.
    #[tokio::test]
    async fn a_refusal_ends_it_a_busy_server_is_asked_again_and_a_stuck_model_gives_up() {
        let mock = MockLlamaRouter::start(&[("a", "loaded")], "k").await;
        assert_eq!(unload(&mock, Some("wrong"), "a").await, RouterUnload::Unlisted, "the list itself is behind the key");
        assert_eq!(mock.unloads(), 0);

        mock.set(LlamaBehavior { refuse_unload: Some(403), ..Default::default() });
        assert_eq!(unload(&mock, Some("k"), "a").await, RouterUnload::Refused(reqwest::StatusCode::FORBIDDEN));
        assert_eq!(mock.unloads(), 1, "one refusal, not one per check");

        mock.set(LlamaBehavior { busy_unloads: 2, ..Default::default() });
        assert_eq!(unload(&mock, Some("k"), "a").await, RouterUnload::Gone);
        assert_eq!(mock.unloads(), 1 + 3, "two 503s and then the one that was taken");

        let stuck = MockLlamaRouter::start(&[("a", "loaded")], "").await;
        stuck.set(LlamaBehavior { never_unloads: true, ..Default::default() });
        assert_eq!(unload(&stuck, None, "a").await, RouterUnload::StillLoaded);
        assert_eq!(stuck.unloads(), 1, "an accepted unload is waited for, not sent again");
    }

    /// `loading` is held (it fills the device); only the router's own word
    /// counts, so an entry with no `status` is not a router's.
    #[test]
    fn the_status_of_a_listed_model() {
        let held = |value: Value, model: &str| llm_wire::openai_compat::router_model_held(&value, model);
        let entry = |status: &str| json!({ "data": [{ "id": "m", "status": { "value": status } }] });
        for (status, expected) in [("loaded", true), ("loading", true), ("unloaded", false), ("sleeping", false), ("downloading", false), ("incomplete", false)] {
            assert_eq!(held(entry(status), "m"), Some(expected), "{status}");
        }
        assert_eq!(held(entry("loaded"), "other"), Some(false), "a model it does not list is not held");
        assert_eq!(held(json!({ "data": [{ "id": "m" }] }), "m"), None);
        assert_eq!(held(json!({ "data": [{ "id": "m", "status": "loaded" }] }), "m"), None, "a status that is not an object is not the router's");
        assert_eq!(held(json!({ "models": [] }), "m"), None);
    }
}
