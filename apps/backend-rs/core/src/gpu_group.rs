//! What a GPU group's models are, and how a tool takes a use of one.
//!
//! Endpoints that share a group share a device. A tool used to empty the
//! whole group before it ran, whoever was still using what it unloaded. Now
//! the arbiter keeps the table of the group's models (`arbiter::models`,
//! ai-router-2026-11-01.md section 3) and a tool asks for a use of its model
//! first: a model in use is never unloaded, a different one waits its turn,
//! and unloading is [`EndpointEvictor`]'s alone.
//!
//! It is here, in `ai-router-core`, for both of its users: the backend, and the
//! AI-Router (ai-router-2026-11-01.md section 3), whose rows are the same
//! endpoint table.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use crate::arbiter::gpu::{GpuGroups, LeaseClass};
use crate::arbiter::models::{Evictor, ModelKey, ModelUse, ModelWait};
use crate::config::{AiEndpoint, LlmModel, RowReach};
use llm_wire::llm::LlmHttp;

/// The model's place in its group's table was not granted in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelBusy;

impl std::fmt::Display for ModelBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the GPU is busy with another model; try again in a moment")
    }
}

/// A use of a model, until dropped (a panic included). Nothing for a row that
/// holds no local GPU (a hosted API): it has no model to keep loaded.
pub struct ModelHeld {
    _use: Option<ModelUse<'static>>,
    /// The model was not loaded when the use was granted: its server loads it for this call.
    fresh: bool,
}

impl ModelHeld {
    /// Whether the model is loaded for this use (it was not in its group's table before).
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// Ends when a request of `by` or a more urgent class waits for another
    /// model of the group (`GpuGroups::asked_to_yield`); never for a hosted
    /// row, which holds no device, or once the use is given back.
    pub async fn asked_to_yield(&self, by: LeaseClass) {
        if let Some(used) = &self._use {
            if used.asked_to_yield(by).await {
                return;
            }
        }
        std::future::pending::<()>().await
    }
}

/// Whether a row's calls take a device of ours (or of an AI node of ours):
/// a hosted API does not.
pub fn takes_gpu(url: &str) -> bool {
    crate::config::row_reach(url) != RowReach::HostedApi
}

/// Whether a row's calls take a device of ours (or of an AI node of ours):
/// [`takes_gpu`] for its URL, except that an embedding row at a name the URL
/// cannot place is ours unless it has a key ([`AiEndpoint::is_hosted_api`]).
pub fn row_takes_gpu(row: &AiEndpoint) -> bool {
    !row.is_hosted_api()
}

/// The model an endpoint row is. An LLM row is its model of its server; a
/// service row has the one its process serves, so it has no model name.
pub fn endpoint_key(endpoint: &AiEndpoint) -> ModelKey {
    let model = if endpoint.is_llm() { endpoint.model.as_deref().map(str::trim).unwrap_or_default() } else { "" };
    ModelKey::new(&endpoint.group, endpoint.service.trim(), model)
}

/// The model an LLM row is ([`endpoint_key`] of the row it was made from).
pub fn llm_key(row: &LlmModel) -> ModelKey {
    ModelKey::new(&row.group, row.provider.as_str(), row.model.trim())
}

/// A use of `key` in the groups `groups` (the process's own,
/// [`crate::arbiter::arbiter`], or a set a test makes), waiting up to `wait` in
/// the group's queue ([`crate::arbiter::gpu::GpuGroups::use_model`]).
pub async fn use_key_in(groups: &'static GpuGroups, key: &ModelKey, class: LeaseClass, wait: Duration) -> Result<ModelHeld, ModelBusy> {
    use_key_noting(groups, key, class, wait, |_| {}).await
}

/// [`use_key_in`] that says how it waits (`GpuGroups::use_model_noting`).
pub async fn use_key_noting(groups: &'static GpuGroups, key: &ModelKey, class: LeaseClass, wait: Duration, on_wait: impl FnMut(ModelWait) + Send) -> Result<ModelHeld, ModelBusy> {
    groups.use_model_noting(key, class, wait, on_wait).await.map(|(used, fresh)| ModelHeld { _use: Some(used), fresh }).ok_or(ModelBusy)
}

/// A use of the model of an LLM row in the groups `groups`, for the length of
/// one call.
pub async fn use_llm_in(groups: &'static GpuGroups, row: &LlmModel, class: LeaseClass, wait: Duration) -> Result<ModelHeld, ModelBusy> {
    use_llm_noting(groups, row, class, wait, |_| {}).await
}

/// [`use_llm_in`] that says how it waits.
pub async fn use_llm_noting(groups: &'static GpuGroups, row: &LlmModel, class: LeaseClass, wait: Duration, on_wait: impl FnMut(ModelWait) + Send) -> Result<ModelHeld, ModelBusy> {
    if !takes_gpu(&row.url) {
        return Ok(ModelHeld { _use: None, fresh: false });
    }
    use_key_noting(groups, &llm_key(row), class, wait, on_wait).await
}

/// Ask one service endpoint (whisper, yomitoku, ...) to drop its model,
/// through the AI client (`Clients::ai`) with the row's key. A service that
/// cannot let its model go (YuE2-Turbo keeps its weights resident and has
/// no such API) is not asked: its group is its own (`check_ai_endpoints`).
/// An engine of its own API (`tts-wrapper`, `triposr`, `hyperflow`) is asked in
/// its own words (`ai_service_client::own_api`), by the row's family.
pub async fn unload_service(client: &reqwest::Client, row: &AiEndpoint) {
    // The arbiter has asked, and goes on; a refusal is in the log with the row. The model
    // leaves the table all the same, and the next round of `vram` puts it back if its
    // engine still says it is loaded, for the next model to unload it again
    // (unload-every-model-2026-11-30.md).
    if let Err(ServiceUnload::Failed(error)) = unload_service_reporting(client, row).await {
        tracing::warn!(row = row.id.as_deref().unwrap_or_default(), service = row.service.trim(), error = %error.chars().take(200).collect::<String>(), "a service did not let its model go");
    }
}

/// Why [`unload_service_reporting`] did not unload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceUnload {
    /// The row has no way to let its model go (YuE2-Turbo, a hosted API).
    NoWay,
    /// It was asked and refused, or did not answer.
    Failed(String),
}

/// [`unload_service`], saying how it went: the admin's unload of one row
/// (`POST /admin/endpoints/unload`) reads it.
pub async fn unload_service_reporting(client: &reqwest::Client, row: &AiEndpoint) -> Result<(), ServiceUnload> {
    if !crate::ai_backends::traits(&row.service).is_none_or(|traits| traits.unloads(row)) {
        return Err(ServiceUnload::NoWay);
    }
    // A hosted API (an embedding row with a key at a public name) has no model of ours to
    // unload, and its key stays with it.
    if row.is_hosted_api() {
        return Err(ServiceUnload::NoWay);
    }
    let done = match crate::ai_service_client::own_api::unload(client, row, crate::ai_service_client::own_api::UNLOAD_TIMEOUT).await {
        Some(done) => done,
        None => crate::ai_service_client::AiService::for_row(client.clone(), row).unload(Duration::from_secs(120)).await,
    };
    done.map_err(ServiceUnload::Failed)
}

/// Unload one model of the arbiter's table from the endpoints of its group
/// (ai-router-2026-11-01.md section 3): an LLM server lets go of that model
/// (Ollama, `keep_alive: 0`, the others of its server stay); a service
/// process drops its own through its unload API. Whether the device may be
/// taken: `false` when an LLM server still holds the model
/// (`LlmServer::release_model`, model-switch-unload-refused-2026-12-02.md).
/// A service's refusal is in the log and taken as room, as before
/// (unload-every-model-2026-11-30.md): its answer does not tell "busy" from
/// "not there".
pub async fn evict_model(http: &LlmHttp, endpoints: &[AiEndpoint], key: &ModelKey) -> bool {
    let mut seen: HashSet<String> = HashSet::new();
    let mut room = true;
    for endpoint in endpoints.iter().filter(|endpoint| endpoint.group == key.group && endpoint.service.trim() == key.service) {
        match endpoint.llm_server(http) {
            Some(server) => {
                if endpoint.model.as_deref().map(str::trim) == Some(key.model.as_str()) && seen.insert(endpoint.url.clone()) {
                    room &= server.release_model(&key.model).await;
                }
            }
            None => {
                if seen.insert(endpoint.url.clone()) {
                    unload_service(&http.ai, endpoint).await;
                }
            }
        }
    }
    room
}

/// The arbiter's [`Evictor`], over the endpoint table as it is now (read
/// again for every eviction, so a row edited since is followed).
pub struct EndpointEvictor {
    http: LlmHttp,
    endpoints: Box<dyn Fn() -> Vec<AiEndpoint> + Send + Sync>,
}

impl EndpointEvictor {
    pub fn new(http: LlmHttp, endpoints: impl Fn() -> Vec<AiEndpoint> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { http, endpoints: Box::new(endpoints) })
    }
}

#[async_trait::async_trait]
impl Evictor for EndpointEvictor {
    async fn evict(&self, key: &ModelKey) -> bool {
        evict_model(&self.http, &(self.endpoints)(), key).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arbiter::models::Evictor;
    use axum::extract::State;
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use parking_lot::Mutex;
    use serde_json::{json, Value};

    /// What the servers were asked, and the models the Ollama one holds.
    #[derive(Default)]
    struct Servers {
        loaded: Mutex<Vec<String>>,
        unloads: Mutex<Vec<String>>,
    }

    async fn serve(servers: Arc<Servers>) -> String {
        async fn ps(State(servers): State<Arc<Servers>>) -> Json<Value> {
            let models: Vec<Value> = servers.loaded.lock().iter().map(|name| json!({ "name": name })).collect();
            Json(json!({ "models": models }))
        }
        async fn chat(State(servers): State<Arc<Servers>>, Json(body): Json<Value>) -> Json<Value> {
            let model = body["model"].as_str().unwrap_or_default().to_string();
            servers.loaded.lock().retain(|name| name.trim_end_matches(":latest") != model.trim_end_matches(":latest"));
            servers.unloads.lock().push(format!("ollama:{model}"));
            Json(json!({}))
        }
        async fn unload(State(servers): State<Arc<Servers>>) -> Json<Value> {
            servers.unloads.lock().push("service".to_string());
            Json(json!({ "status": "ok" }))
        }
        let app = Router::new()
            .route("/api/ps", get(ps))
            .route("/api/chat", post(chat))
            .route("/api/ai/unload", post(unload))
            .with_state(servers);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    fn row(service: &str, url: &str, group: &str, model: Option<&str>) -> AiEndpoint {
        AiEndpoint { model: model.map(str::to_string), ..AiEndpoint::new(service, url, group) }
    }

    fn http() -> LlmHttp {
        let client = reqwest::Client::new();
        LlmHttp { ai: client.clone(), external: client }
    }

    /// An Ollama row gives up the one model of the key and keeps the others
    /// of its server; a service row unloads itself; rows of another group
    /// or another service are left alone.
    #[tokio::test]
    async fn the_evictor_unloads_the_model_of_the_key_and_no_other() {
        let servers = Arc::new(Servers::default());
        *servers.loaded.lock() = vec!["gemma4:latest".to_string(), "qwen:latest".to_string()];
        let url = serve(servers.clone()).await;
        let rows = vec![
            row("ollama", &url, "gpu1", Some("gemma4")),
            row("ollama", &url, "gpu1", Some("qwen")),
            row("ollama", &url, "gpu2", Some("gemma4")),
            row("whisper", &url, "gpu1", None),
        ];
        let evictor = EndpointEvictor::new(http(), move || rows.clone());

        evictor.evict(&ModelKey::new("gpu1", "ollama", "gemma4")).await;
        assert_eq!(*servers.unloads.lock(), ["ollama:gemma4"], "the one model, once");
        assert_eq!(*servers.loaded.lock(), ["qwen:latest"], "the other model of the server stays");

        evictor.evict(&ModelKey::new("gpu1", "whisper", "")).await;
        assert_eq!(*servers.unloads.lock(), ["ollama:gemma4", "service"]);

        evictor.evict(&ModelKey::new("gpu3", "ollama", "gemma4")).await;
        assert_eq!(servers.unloads.lock().len(), 2, "a group with no such row asks nothing");
    }

    /// A row of an engine of its own API (`tts-wrapper`, `triposr`, `hyperflow`) is
    /// let go of by its own client, chosen by the row's family: the protocols'
    /// `POST /api/ai/unload` is not sent to it (a skeleton's client is not
    /// written yet, so nothing is sent at all), and a row of the protocols is
    /// asked as before.
    #[tokio::test]
    async fn an_engine_of_its_own_api_is_not_asked_in_the_protocols_words() {
        let servers = Arc::new(Servers::default());
        let url = serve(servers.clone()).await;
        let rows = vec![
            row("tts-wrapper", &url, "gpu1", None),
            row("triposr", &url, "gpu2", None),
            row("hyperflow", &url, "gpu3", None),
            row("whisper", &url, "gpu4", None),
        ];
        let evictor = EndpointEvictor::new(http(), move || rows.clone());
        for (group, service) in [("gpu1", "tts-wrapper"), ("gpu2", "triposr"), ("gpu3", "hyperflow")] {
            evictor.evict(&ModelKey::new(group, service, "")).await;
        }
        assert!(servers.unloads.lock().is_empty(), "the protocols' unload was sent to an engine that does not speak it");
        evictor.evict(&ModelKey::new("gpu4", "whisper", "")).await;
        assert_eq!(*servers.unloads.lock(), ["service"], "a row of the protocols is asked as before");
    }

    fn router_row(url: &str, group: &str, model: &str, key: Option<&str>, router_mode: Option<bool>) -> AiEndpoint {
        AiEndpoint { api_key: key.map(str::to_string), router_mode, ..row("openai", url, group, Some(model)) }
    }

    /// An `openai` row that says `router_mode` has its model unloaded through
    /// the router at the row's URL (with `/v1` taken off), with the row's key and
    /// no other row's; a row that does not say it, or says false, is sent
    /// nothing, and neither is a model the router does not hold. Two rows on
    /// two servers each go to their own URL with their own key.
    #[tokio::test]
    async fn a_router_mode_row_is_unloaded_through_its_own_url_with_its_own_key_and_the_others_are_not() {
        use crate::ai_service_client::mock_llama_router::MockLlamaRouter;
        let a = MockLlamaRouter::start(&[("qwen", "loaded"), ("gemma", "loaded")], "key-a").await;
        let b = MockLlamaRouter::start(&[("qwen", "loaded")], "key-b").await;
        let (plain, off) = (MockLlamaRouter::start(&[("qwen", "loaded")], "").await, MockLlamaRouter::start(&[("qwen", "loaded")], "").await);
        let rows = vec![
            router_row(&format!("{}/v1", a.url), "gpu1", "qwen", Some("key-a"), Some(true)),
            router_row(&format!("{}/v1", b.url), "gpu1", "qwen", Some("key-b"), Some(true)),
            router_row(&format!("{}/v1", plain.url), "gpu2", "qwen", None, None),
            router_row(&format!("{}/v1", off.url), "gpu3", "qwen", None, Some(false)),
        ];
        let evictor = EndpointEvictor::new(http(), move || rows.clone());

        evictor.evict(&ModelKey::new("gpu1", "openai", "qwen")).await;
        assert_eq!((a.status("qwen").as_deref(), a.status("gemma").as_deref()), (Some("unloaded"), Some("loaded")), "the one model of the server");
        assert_eq!(b.status("qwen").as_deref(), Some("unloaded"), "the other row's server, by its own row");
        for (mock, key) in [(&a, "Bearer key-a"), (&b, "Bearer key-b")] {
            assert!(!mock.seen().is_empty() && mock.seen().iter().all(|request| request.authorization.as_deref() == Some(key)), "{key} went to its own server only");
            assert_eq!(mock.unloads(), 1);
        }

        evictor.evict(&ModelKey::new("gpu2", "openai", "qwen")).await;
        evictor.evict(&ModelKey::new("gpu3", "openai", "qwen")).await;
        assert!(plain.seen().is_empty() && off.seen().is_empty(), "a row that does not say router_mode is sent nothing, not even the list");
        assert_eq!((plain.status("qwen").as_deref(), off.status("qwen").as_deref()), (Some("loaded"), Some("loaded")));

        evictor.evict(&ModelKey::new("gpu1", "openai", "qwen")).await;
        assert_eq!((a.unloads(), b.unloads()), (1, 1), "a model that is already gone is not sent an unload again");
    }

    /// A router that cannot be reached is let go of: the evictor returns, as it
    /// does for a refused Ollama, and the arbiter goes on.
    #[tokio::test]
    async fn a_router_that_cannot_be_reached_does_not_stop_the_evictor() {
        let rows = vec![router_row("http://127.0.0.1:1/v1", "gpu1", "qwen", None, Some(true))];
        let evictor = EndpointEvictor::new(http(), move || rows.clone());
        tokio::time::timeout(Duration::from_secs(20), evictor.evict(&ModelKey::new("gpu1", "openai", "qwen"))).await.expect("it returned");
    }

    /// The scene of the plan's section 3: a call of user A is running on a
    /// model while user B's transcription asks for the group. B waits for A's
    /// call to end, then A's model is unloaded for it; A's next step waits
    /// behind B, and B's model is not unloaded while B is in it.
    #[tokio::test]
    async fn a_transcription_waits_for_a_call_and_the_next_call_waits_behind_it() {
        use crate::arbiter::gpu::{GpuGroups, LeaseClass};
        let servers = Arc::new(Servers::default());
        *servers.loaded.lock() = vec!["gemma4:latest".to_string()];
        let url = serve(servers.clone()).await;
        let rows = vec![row("ollama", &url, "gpu1", Some("gemma4")), row("whisper", &url, "gpu1", None)];
        let (gemma, whisper) = (endpoint_key(&rows[0]), endpoint_key(&rows[1]));
        let groups = GpuGroups::default();
        groups.set_evictor(EndpointEvictor::new(http(), move || rows.clone()));
        let wait = Duration::from_secs(30);
        let still = Duration::from_millis(150);

        let call_of_a = groups.use_model(&gemma, LeaseClass::Interactive, wait).await.unwrap();
        let transcription_of_b = groups.use_model(&whisper, LeaseClass::Interactive, wait);
        tokio::pin!(transcription_of_b);
        assert!(tokio::time::timeout(still, &mut transcription_of_b).await.is_err(), "B waits while A's call runs");
        assert!(servers.unloads.lock().is_empty(), "A's model is not unloaded under it");

        drop(call_of_a);
        let transcription_of_b = transcription_of_b.await.unwrap();
        assert_eq!(*servers.unloads.lock(), ["ollama:gemma4"], "A's model went when B had the room");

        let next_call_of_a = groups.use_model(&gemma, LeaseClass::Interactive, wait);
        tokio::pin!(next_call_of_a);
        assert!(tokio::time::timeout(still, &mut next_call_of_a).await.is_err(), "A's next call waits behind B");
        assert_eq!(servers.unloads.lock().len(), 1, "B's model is not unloaded under it");

        drop(transcription_of_b);
        let _next_call_of_a = next_call_of_a.await.unwrap();
        assert_eq!(*servers.unloads.lock(), ["ollama:gemma4", "service"], "B's model went for A's next call");
    }

    /// A row is its model on its server; a service row has no model name; a
    /// hosted API takes no use at all.
    #[tokio::test]
    async fn a_row_is_its_model_and_a_hosted_api_has_none_to_keep() {
        let ollama = row("ollama", "http://127.0.0.1:11434", "gpu1", Some(" gemma4 "));
        assert_eq!(endpoint_key(&ollama), ModelKey::new("gpu1", "ollama", "gemma4"));
        let whisper = row("whisper", "http://127.0.0.1:8604", "gpu1", Some("ignored"));
        assert_eq!(endpoint_key(&whisper), ModelKey::new("gpu1", "whisper", ""));
        let llm = crate::config::llm_models(&[ollama]).remove(0);
        assert_eq!(llm_key(&llm), ModelKey::new("gpu1", "ollama", "gemma4"), "the chat's row names the model as the table's row does");

        let hosted = crate::config::llm_models(&[row("openai", "https://api.example.com/v1", "cloud", Some("gpt"))]).remove(0);
        let groups: &'static GpuGroups = Box::leak(Box::default());
        let held = use_llm_in(groups, &hosted, LeaseClass::Interactive, Duration::from_millis(10)).await.unwrap();
        assert!(held._use.is_none(), "a hosted API holds no device of ours");
    }
}
