//! The Ollama native API, with one owner (architecture-review-ollama-2026-10-18.md
//! AR-54): chat, show, pull, ps, version and the unload, the reading of what
//! it answers, and whether a model takes images.
//!
//! The OpenAI-compatible side had its owner (`openai_compat`); the native one
//! had seven callers that each built their URL, their JSON and their reading
//! of the answer, and they had drifted: the chat took a 404 or "not found /
//! pull it" in the body for a missing model, an index only the 404; the
//! vision check, the context length and the `/api/show` cache were copies
//! down to their doc comments, and an index pulled with `stream: false` past
//! the chat's progress table. Who pulls a missing model is the caller's
//! ([`PullModel`]).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long to wait for the next progress line of a pull. Ollama prints
/// progress many times a second while downloading; the only quiet stretch is
/// the sha256 verification of a finished blob, which takes well under this.
/// There is no cap on the whole pull: a slow link that keeps making progress
/// is allowed to finish.
const PULL_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Ollama answers `200` and starts streaming before it has resolved the
/// manifest, so the headers arrive quickly or the server is unreachable.
const PULL_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// The longest progress line taken before the pull is given up: a status, a
/// digest and two counters are a few hundred bytes (SE-61).
const PULL_LINE_MAX_BYTES: usize = 64 * 1024;
/// How long an `/api/show` answer is used again (efficiency-fixes-2026-09-19.md
/// 段 6): a chat asks it on every agent step, a caption once per image.
const SHOW_TTL: Duration = Duration::from_secs(60);

/// Why an Ollama call did not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OllamaError {
    /// The model is not on that server: a pull makes it.
    Missing,
    /// The server answered with this status, not a success: what it said.
    Refused(reqwest::StatusCode, String),
    Failed(String),
}

impl std::fmt::Display for OllamaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OllamaError::Missing => write!(f, "the model is not on the Ollama server"),
            OllamaError::Refused(status, message) => write!(f, "HTTP {status}: {message}"),
            OllamaError::Failed(message) => write!(f, "{message}"),
        }
    }
}

/// The latest progress line of a pull. `total` / `completed` are the bytes
/// of the blob (layer) being fetched, as `ollama pull` itself shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct PullProgress {
    pub status: String,
    pub digest: Option<String>,
    pub total: Option<u64>,
    pub completed: Option<u64>,
}

/// The Ollama at `base_url`, asked through `client` (the caller's, which
/// follows no redirect), with the row's key as a bearer when it has one: an
/// Ollama itself asks for none, a node's gateway in front of it does. Its
/// `Debug` leaves the key out, as [`crate::llm::LlmRow`]'s does.
#[derive(Clone)]
pub struct Ollama {
    client: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
}

impl std::fmt::Debug for Ollama {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ollama").field("base_url", &self.base_url).field("api_key", &crate::llm::redacted(&self.api_key)).finish()
    }
}

impl Ollama {
    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self {
            client,
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: api_key.map(str::trim).filter(|key| !key.is_empty()).map(str::to_string),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// A request to `path` of the server, with the row's key.
    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        crate::http::with_api_key(self.client.request(method, crate::http::join_url(&self.base_url, path)), self.api_key.as_deref())
    }

    /// `GET /api/version`.
    pub async fn version(&self, timeout: Duration) -> Result<Value, String> {
        let response = self.request(reqwest::Method::GET, "api/version").timeout(timeout).send().await.map_err(|error| error.to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("HTTP {status}"));
        }
        crate::http::read_json_capped(response, crate::http::AI_STATUS_MAX_BYTES).await
    }

    /// `GET /api/version` for a liveness probe: what it answered, and how
    /// long it took.
    pub(crate) async fn probe(&self, timeout: Duration) -> crate::http::StatusProbe {
        crate::http::probe_status(self.request(reqwest::Method::GET, "api/version").timeout(timeout)).await
    }

    /// Whether it answers at all.
    pub async fn reachable(&self, timeout: Duration) -> bool {
        self.request(reqwest::Method::GET, "api/version").timeout(timeout).send().await.is_ok()
    }

    /// `POST /api/show`: the model's details, or [`OllamaError::Missing`].
    pub async fn show(&self, model: &str, timeout: Duration) -> Result<Value, OllamaError> {
        let model = model.trim();
        if self.base_url().is_empty() {
            return Err(OllamaError::Failed("Ollama base URL is empty".to_string()));
        }
        if model.is_empty() {
            return Err(OllamaError::Failed("Ollama model name is empty".to_string()));
        }
        let response = self
            .request(reqwest::Method::POST, "api/show")
            .json(&json!({ "model": model, "verbose": false }))
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| OllamaError::Failed(error.to_string()))?;
        Self::reply(response).await.map_err(|error| match error {
            OllamaError::Missing => OllamaError::Missing,
            other => OllamaError::Failed(format!("ollama show failed for {model}: {other}")),
        })
    }

    /// `POST /api/chat` with `stream: false` in `body`: the whole answer.
    pub async fn chat(&self, body: &Value, timeout: Duration) -> Result<Value, OllamaError> {
        let response = self.post_chat(body, Some(timeout)).await?;
        Self::reply(response).await
    }

    /// `POST /api/chat` with `stream: true` in `body`: the response, its
    /// status checked, for the caller to read line by line. `timeout`: how long
    /// the whole call may take, `None` for none (a stream is given up when it
    /// goes silent, by its reader: `http::INFERENCE_STREAM_IDLE`).
    pub async fn chat_stream(&self, body: &Value, timeout: Option<Duration>) -> Result<reqwest::Response, OllamaError> {
        let response = self.post_chat(body, timeout).await?;
        if response.status().is_success() {
            return Ok(response);
        }
        Err(Self::refusal(response).await)
    }

    async fn post_chat(&self, body: &Value, timeout: Option<Duration>) -> Result<reqwest::Response, OllamaError> {
        let request = self.request(reqwest::Method::POST, "api/chat").json(body);
        match timeout {
            Some(timeout) => request.timeout(timeout),
            None => request,
        }
            .send()
            .await
            .map_err(|error| OllamaError::Failed(error.to_string()))
    }

    /// The models resident now (`GET /api/ps`).
    pub async fn ps(&self, timeout: Duration) -> Result<Vec<String>, String> {
        Ok(self.loaded(timeout).await?.into_iter().map(|model| model.name).collect())
    }

    /// The models resident now, with what each takes on the device
    /// (`GET /api/ps`: `size_vram`, the part of it that is in video memory).
    pub async fn loaded(&self, timeout: Duration) -> Result<Vec<LoadedModel>, String> {
        let response = self.request(reqwest::Method::GET, "api/ps").timeout(timeout).send().await.map_err(|error| error.to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("HTTP {status}"));
        }
        let payload = crate::http::read_json_capped(response, crate::http::AI_STATUS_MAX_BYTES).await?;
        Ok(loaded_models(&payload))
    }

    /// The models the server has (`GET /api/tags`, `models[].name`), each with
    /// whether it is in memory now when `GET /api/ps` says (it is asked once;
    /// an answer that does not come leaves it unsaid).
    pub async fn list_models(&self) -> Result<Vec<crate::llm::ListedModel>, crate::http::ListFailure> {
        let payload = crate::http::get_model_list(self.request(reqwest::Method::GET, "api/tags")).await?;
        let resident = self.ps(Duration::from_secs(5)).await.ok();
        Ok(listed_models(&payload, resident.as_deref()))
    }

    pub async fn unload(&self, model: &str, timeout: Duration) -> Result<(), String> {
        let body = json!({ "model": model, "messages": [], "keep_alive": 0, "stream": false });
        let response = self.post_chat(&body, Some(timeout)).await.map_err(|error| error.to_string())?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("HTTP {}", response.status()))
        }
    }

    /// Unload `model` and wait until `/api/ps` no longer lists it, so what
    /// is loaded next does not share the VRAM with it. Bounded, so a wedged
    /// Ollama cannot stall the caller.
    ///
    /// `true` when `/api/ps` no longer lists it (or never did); the caller
    /// tells it when it is `false` (`LlmServer::release_model`).
    pub async fn unload_and_wait(&self, model: &str) -> bool {
        for _ in 0..30 {
            let loaded = self.ps(Duration::from_secs(10)).await.unwrap_or_default();
            if !loaded.iter().any(|name| same_model(name, model)) {
                return true;
            }
            let _ = self.unload(model, Duration::from_secs(60)).await;
            tokio::time::sleep(Duration::from_millis(1000)).await;
        }
        false
    }

    /// `POST /api/pull` with `stream: true`, handing each progress line to
    /// `progress`. `Ok` once Ollama reports `success`. Whether a call pulls
    /// is the caller's ([`PullModel`]).
    pub async fn pull(&self, model: &str, mut progress: impl FnMut(PullProgress)) -> Result<(), String> {
        use futures::StreamExt;
        let failed = |detail: String| format!("ollama pull failed for {model}: {detail}");
        let request = self.request(reqwest::Method::POST, "api/pull").json(&json!({ "model": model, "stream": true })).send();
        let response = match tokio::time::timeout(PULL_CONNECT_TIMEOUT, request).await {
            Err(_) => return Err(failed(format!("no answer from {} within {}s", self.base_url(), PULL_CONNECT_TIMEOUT.as_secs()))),
            Ok(Err(error)) => return Err(failed(error.to_string())),
            Ok(Ok(response)) => response,
        };
        let status = response.status();
        if !status.is_success() {
            let detail = error_text(&crate::http::read_error_body(response).await);
            return Err(failed(if detail.is_empty() { format!("HTTP {status}") } else { format!("HTTP {status}: {detail}") }));
        }
        let mut body = response.bytes_stream();
        let mut buffer = ai_contract::byte_lines::ByteLineBuffer::with_max_line(PULL_LINE_MAX_BYTES);
        let mut apply = |line: &str| -> Result<bool, String> {
            match parse_pull_line(line.trim()) {
                PullLine::Error(message) => Err(failed(message)),
                PullLine::Success => Ok(true),
                PullLine::Progress(line) => {
                    progress(line);
                    Ok(false)
                }
                PullLine::Other => Ok(false),
            }
        };
        loop {
            let chunk = match tokio::time::timeout(PULL_IDLE_TIMEOUT, body.next()).await {
                Err(_) => return Err(failed(format!("no progress for {}s", PULL_IDLE_TIMEOUT.as_secs()))),
                Ok(None) => break,
                Ok(Some(Err(error))) => return Err(failed(error.to_string())),
                Ok(Some(Ok(bytes))) => bytes,
            };
            for line in buffer.push(&chunk).map_err(|error| failed(error.to_string()))? {
                if apply(&line)? {
                    return Ok(());
                }
            }
        }
        if let Some(line) = buffer.finish() {
            if apply(&line)? {
                return Ok(());
            }
        }
        Err(failed("Ollama closed the stream before reporting success".to_string()))
    }

    /// The JSON of a 2xx answer, or why not.
    async fn reply(response: reqwest::Response) -> Result<Value, OllamaError> {
        if !response.status().is_success() {
            return Err(Self::refusal(response).await);
        }
        crate::http::read_json_capped(response, crate::http::AI_RESPONSE_MAX_BYTES).await.map_err(OllamaError::Failed)
    }

    async fn refusal(response: reqwest::Response) -> OllamaError {
        let status = response.status();
        let body = crate::http::read_error_body(response).await;
        if is_missing_model(status, &body) {
            OllamaError::Missing
        } else {
            OllamaError::Refused(status, error_text(&body))
        }
    }
}

/// The models of an `/api/tags` answer (`models[].name`, else `model`), each
/// in memory or not by `resident` (the names `/api/ps` lists; `None`: not said).
pub fn listed_models(payload: &Value, resident: Option<&[String]>) -> Vec<crate::llm::ListedModel> {
    let mut seen = std::collections::HashSet::new();
    payload
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = ["name", "model"].iter().find_map(|key| entry.get(*key).and_then(Value::as_str)).map(str::trim).filter(|name| !name.is_empty())?;
            let loaded = resident.map(|resident| resident.iter().any(|loaded| same_model(loaded, name)));
            seen.insert(name.to_string()).then(|| crate::llm::ListedModel { id: name.to_string(), loaded, ..Default::default() })
        })
        .take(crate::http::MODEL_LIST_MAX_MODELS)
        .collect()
}

/// A model `GET /api/ps` lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedModel {
    pub name: String,
    /// Bytes of it in video memory; `None` when the server does not say.
    pub size_vram: Option<u64>,
}

/// The models of an `/api/ps` answer.
pub fn loaded_models(payload: &Value) -> Vec<LoadedModel> {
    payload
        .get("models")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter_map(|model| {
                    let name = model.get("name").and_then(Value::as_str)?.to_string();
                    Some(LoadedModel { name, size_vram: model.get("size_vram").and_then(Value::as_u64) })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The message of an Ollama error body (`{"error": "..."}`), or the body.
/// Whether two names are one Ollama model (an untagged name is `:latest`).
pub fn same_model(a: &str, b: &str) -> bool {
    let normalize = |name: &str| name.trim().trim_end_matches(":latest").to_string();
    normalize(a) == normalize(b)
}

pub fn error_text(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|payload| payload.get("error").and_then(Value::as_str).map(|error| error.trim().to_string()))
        .unwrap_or_else(|| body.trim().to_string())
}

/// Whether an answer says the model is not on the server: a 404, or the
/// body's "model ... not found / does not exist / pull it".
fn is_missing_model(status: reqwest::StatusCode, body: &str) -> bool {
    if status == reqwest::StatusCode::NOT_FOUND {
        return true;
    }
    let text = error_text(body).to_ascii_lowercase();
    text.contains("model")
        && ["not found", "does not exist", "pull it", "try pulling"].iter().any(|phrase| text.contains(phrase))
}

fn includes_vision(values: Option<&Value>) -> bool {
    match values {
        Some(Value::Array(items)) => items.iter().any(|value| value.as_str().is_some_and(|text| text.trim().eq_ignore_ascii_case("vision"))),
        Some(Value::String(text)) => text.trim().eq_ignore_ascii_case("vision"),
        _ => false,
    }
}

/// Whether an `/api/show` answer is of a model that takes images: a
/// projector, the `vision` capability, or a vision part in `model_info`.
pub fn supports_images(show: &Value) -> bool {
    let Some(obj) = show.as_object() else {
        return false;
    };
    let has_projector = |map: &serde_json::Map<String, Value>| {
        map.get("projector_info").and_then(Value::as_object).is_some_and(|projector| !projector.is_empty())
    };
    if has_projector(obj) || includes_vision(obj.get("capabilities")) {
        return true;
    }
    if let Some(details) = obj.get("details").and_then(Value::as_object) {
        if has_projector(details) || includes_vision(details.get("capabilities")) {
            return true;
        }
    }
    obj.get("model_info").and_then(Value::as_object).is_some_and(|info| {
        info.iter().any(|(key, value)| {
            let key = key.to_ascii_lowercase();
            key.contains("projector")
                || key.contains("vision")
                || value.as_str().is_some_and(|text| text.to_ascii_lowercase().contains("vision"))
        })
    })
}

/// Say in `body` whether the model thinks (chat-features-2026-10-22.md T,
/// decision 7): Ollama's top-level `think`, `false` for off, the depth as
/// its name or `true` without one.
pub fn apply_thinking(body: &mut Value, mode: ai_contract::thinking::ThinkingMode) {
    use ai_contract::thinking::ThinkingMode;
    match mode {
        ThinkingMode::Unsent => {}
        ThinkingMode::Off => body["think"] = json!(false),
        ThinkingMode::On(None) => body["think"] = json!(true),
        ThinkingMode::On(Some(level)) => body["think"] = json!(level.as_str()),
    }
}

/// Whether an `/api/show` answer is of a model that thinks: the `thinking`
/// capability (chat-thinking-control-2026-10-16.md 3).
pub fn supports_thinking(show: &Value) -> bool {
    show.get("capabilities")
        .and_then(Value::as_array)
        .is_some_and(|capabilities| capabilities.iter().any(|value| value.as_str().is_some_and(|text| text.trim().eq_ignore_ascii_case("thinking"))))
}

/// Whether an `/api/show` answer is of a model that calls tools: the `tools`
/// capability (an Ollama refuses a chat that carries tools to a model
/// without it). `None`: the answer lists no capabilities, so it says nothing.
pub fn supports_tools(show: &Value) -> Option<bool> {
    let capabilities = show.get("capabilities")?.as_array()?;
    Some(capabilities.iter().any(|value| value.as_str().is_some_and(|text| text.trim().eq_ignore_ascii_case("tools"))))
}

/// The model's own context length from an `/api/show` answer: Ollama
/// reports it under an architecture-prefixed key (`qwen2.context_length`).
pub fn context_length(show: &Value) -> Option<usize> {
    let info = show
        .get("model_info")
        .or_else(|| show.get("details").and_then(|details| details.get("model_info")))
        .and_then(Value::as_object)?;
    info.iter()
        .filter(|(key, _)| key.ends_with(".context_length") || *key == "context_length")
        .filter_map(|(_, value)| value.as_u64())
        .max()
        .map(|value| value as usize)
}

#[derive(Debug, PartialEq)]
enum PullLine {
    Progress(PullProgress),
    Success,
    Error(String),
    /// Not JSON, or JSON with neither `status` nor `error`.
    Other,
}

/// Ollama's `/api/pull` stream: `{"status":"pulling manifest"}`,
/// `{"status":"pulling sha256:…","digest":"…","total":N,"completed":M}`,
/// `{"status":"success"}`; or `{"error":"…"}` at any point (also mid-stream
/// with HTTP 200, since the headers went out first).
fn parse_pull_line(line: &str) -> PullLine {
    let Ok(payload) = serde_json::from_str::<Value>(line) else {
        return PullLine::Other;
    };
    if let Some(error) = payload.get("error").and_then(Value::as_str) {
        let error = error.trim();
        return PullLine::Error(if error.is_empty() { "Ollama reported an error".to_string() } else { error.to_string() });
    }
    let Some(status) = payload.get("status").and_then(Value::as_str) else {
        return PullLine::Other;
    };
    if status.trim().eq_ignore_ascii_case("success") {
        return PullLine::Success;
    }
    PullLine::Progress(PullProgress {
        status: status.trim().to_string(),
        digest: payload.get("digest").and_then(Value::as_str).map(str::to_string),
        total: payload.get("total").and_then(Value::as_u64),
        completed: payload.get("completed").and_then(Value::as_u64),
    })
}

/// The answers of `/api/show` of the last minute, by (Ollama, model). Each
/// catalog has its own (`llm::ModelCatalog`).
#[derive(Default)]
pub struct ShowCache {
    entries: std::sync::Mutex<HashMap<(String, String), (Instant, Value)>>,
}

impl ShowCache {
    fn key(base_url: &str, model: &str) -> (String, String) {
        (base_url.trim().trim_end_matches('/').to_string(), model.trim().to_string())
    }

    fn get(&self, base_url: &str, model: &str) -> Option<Value> {
        let entries = self.entries.lock().ok()?;
        entries.get(&Self::key(base_url, model)).filter(|(at, _)| at.elapsed() < SHOW_TTL).map(|(_, show)| show.clone())
    }

    /// Drop the answer kept for the model: it was removed from the server
    /// since, and the next [`ensure_model`] pulls it again.
    pub fn forget(&self, base_url: &str, model: &str) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(&Self::key(base_url, model));
        }
    }

    fn put(&self, base_url: &str, model: &str, show: &Value) {
        if let Ok(mut entries) = self.entries.lock() {
            if entries.len() > 64 {
                entries.retain(|_, (at, _)| at.elapsed() < SHOW_TTL);
            }
            entries.insert(Self::key(base_url, model), (Instant::now(), show.clone()));
        }
    }
}

/// How a missing model is pulled: by the caller itself (with a progress
/// table, one pull per model at a time: [`Pulls`]), by asking another process
/// that pulls, or not at all.
pub trait PullModel {
    fn pull(&self, ollama: &Ollama, model: &str) -> impl std::future::Future<Output = Result<(), String>> + Send;
}

/// The model's `/api/show` answer, pulling it first when the server does
/// not have it; an answer of the last minute is used again.
pub async fn ensure_model<P: PullModel>(ollama: &Ollama, shows: &ShowCache, puller: &P, model: &str) -> Result<Value, String> {
    if let Some(show) = shows.get(ollama.base_url(), model) {
        return Ok(show);
    }
    let show = match ollama.show(model, Duration::from_secs(20)).await {
        Ok(show) => show,
        Err(OllamaError::Missing) => {
            tracing::info!(model, base_url = ollama.base_url(), "Ollama model is missing; pulling it");
            puller.pull(ollama, model).await?;
            tracing::info!(model, "Ollama model is ready");
            ollama.show(model, Duration::from_secs(20)).await.map_err(|error| match error {
                OllamaError::Missing => format!("Ollama model was pulled but is still unavailable: {}", model.trim()),
                other => other.to_string(),
            })?
        }
        Err(other) => return Err(other.to_string()),
    };
    shows.put(ollama.base_url(), model, &show);
    Ok(show)
}

/// `model`'s `/api/show`, from `shows` when it is there, without pulling a
/// missing model: `Err` for one the server does not have.
pub async fn show_without_pull(ollama: &Ollama, shows: &ShowCache, model: &str) -> Result<Value, String> {
    if let Some(show) = shows.get(ollama.base_url(), model) {
        return Ok(show);
    }
    let show = ollama.show(model, Duration::from_secs(20)).await.map_err(|error| error.to_string())?;
    shows.put(ollama.base_url(), model, &show);
    Ok(show)
}

/// The pulls running now, by (Ollama, model).
pub type PullRegistry = std::sync::Mutex<HashMap<(String, String), PullProgress>>;

fn pull_key(base_url: &str, model: &str) -> (String, String) {
    (
        base_url.trim().trim_end_matches('/').to_string(),
        model.trim().to_string(),
    )
}

/// The pull of `model` on `base_url` that is running right now, if any.
pub fn active_pull(pulls: &PullRegistry, base_url: &str, model: &str) -> Option<PullProgress> {
    pulls
        .lock()
        .ok()
        .and_then(|pulls| pulls.get(&pull_key(base_url, model)).cloned())
}

/// Registry entry for one pull; removed when dropped, so a cancelled request
/// (future dropped) or an error leaves nothing behind.
struct PullRegistration<'a> {
    pulls: &'a PullRegistry,
    key: (String, String),
}

impl<'a> PullRegistration<'a> {
    fn start(registry: &'a PullRegistry, base_url: &str, model: &str) -> Self {
        let key = pull_key(base_url, model);
        if let Ok(mut pulls) = registry.lock() {
            pulls.insert(
                key.clone(),
                PullProgress {
                    status: "connecting".to_string(),
                    digest: None,
                    total: None,
                    completed: None,
                },
            );
        }
        Self { pulls: registry, key }
    }

    fn update(&self, progress: PullProgress) {
        if let Ok(mut pulls) = self.pulls.lock() {
            pulls.insert(self.key.clone(), progress);
        }
    }
}

impl Drop for PullRegistration<'_> {
    fn drop(&mut self) {
        if let Ok(mut pulls) = self.pulls.lock() {
            pulls.remove(&self.key);
        }
    }
}

/// A process's pulls of Ollama models: the progress table, which a chat's
/// status poller reads (`model_downloading` with the bytes, not "loading" for
/// the whole pull; ollama-pull-progress-in-chat-2026-09-20.md), and the turn
/// of each (Ollama, model), so a second asker waits for the first pull
/// instead of starting another. Every caller of the process pulls through
/// the one table, in its model catalog (`llm::ModelCatalog`).
#[derive(Default)]
pub struct Pulls {
    pub progress: PullRegistry,
    turns: crate::keyed_locks::KeyedLocks<(String, String)>,
}

impl PullModel for Pulls {
    async fn pull(&self, ollama: &Ollama, model: &str) -> Result<(), String> {
        let key = pull_key(ollama.base_url(), model);
        let _turn = match self.turns.try_lock(key.clone()) {
            Some(turn) => turn,
            None => {
                // Another asker is pulling it: wait for that pull, and pull
                // only if it did not leave the model there.
                let turn = self.turns.lock(key).await;
                if ollama.show(model, Duration::from_secs(20)).await.is_ok() {
                    return Ok(());
                }
                turn
            }
        };
        let registration = PullRegistration::start(&self.progress, ollama.base_url(), model);
        ollama.pull(model, |progress| registration.update(progress)).await
    }
}

#[cfg(test)]
mod pull_tests {
    use super::*;

    #[test]
    fn registration_publishes_progress_and_clears_on_drop() {
        let pulls = PullRegistry::default();
        let base_url = "http://registry-test:11434/";
        let model = "unit:test";
        assert_eq!(active_pull(&pulls, base_url, model), None);
        {
            let registration = PullRegistration::start(&pulls, base_url, model);
            assert_eq!(
                active_pull(&pulls, "http://registry-test:11434", " unit:test ").map(|p| p.status),
                Some("connecting".to_string())
            );
            let progress = PullProgress { status: "pulling abc".to_string(), digest: Some("sha256:abc".to_string()), total: Some(10), completed: Some(3) };
            registration.update(progress.clone());
            assert_eq!(active_pull(&pulls, base_url, model), Some(progress));
        }
        assert_eq!(active_pull(&pulls, base_url, model), None, "dropped registrations vanish");
    }

    /// Two askers of the same missing model make one pull: the second waits
    /// for the first, then finds the model there.
    #[tokio::test]
    async fn a_second_asker_waits_for_the_first_pull() {
        use axum::routing::post;
        let pulls_made = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let made = pulls_made.clone();
        let present = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (present_show, present_pull) = (present.clone(), present.clone());
        let app = axum::Router::new()
            .route(
                "/api/show",
                post(move || {
                    let present = present_show.clone();
                    async move {
                        if present.load(std::sync::atomic::Ordering::SeqCst) {
                            (axum::http::StatusCode::OK, "{}")
                        } else {
                            (axum::http::StatusCode::NOT_FOUND, "{\"error\":\"model not found\"}")
                        }
                    }
                }),
            )
            .route(
                "/api/pull",
                post(move || {
                    let (made, present) = (made.clone(), present_pull.clone());
                    async move {
                        made.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        present.store(true, std::sync::atomic::Ordering::SeqCst);
                        "{\"status\":\"success\"}\n"
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let ollama = Ollama::new(reqwest::Client::new(), &format!("http://{address}"), None);
        let pulls = Pulls::default();
        let (first, second) = tokio::join!(pulls.pull(&ollama, "m"), pulls.pull(&ollama, "m"));
        assert_eq!((first, second), (Ok(()), Ok(())));
        assert_eq!(pulls_made.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{get, post};

    #[test]
    fn a_missing_model_is_one_answer() {
        assert!(is_missing_model(reqwest::StatusCode::NOT_FOUND, ""));
        assert!(is_missing_model(reqwest::StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"model 'x' not found, try pulling it first"}"#));
        assert!(!is_missing_model(reqwest::StatusCode::INTERNAL_SERVER_ERROR, r#"{"error":"out of memory"}"#));
        assert_eq!(error_text(r#"{"error":" boom "}"#), "boom");
        assert_eq!(error_text("plain"), "plain");
    }

    /// `/api/ps` says what each model takes in video memory.
    #[test]
    fn the_models_resident_are_listed_with_what_they_take_of_the_device() {
        let payload = serde_json::json!({"models": [
            {"name": "gemma4:latest", "size": 9_000_000_000u64, "size_vram": 7_500_000_000u64},
            {"name": "qwen:latest", "size": 1},
            {"size_vram": 5}
        ]});
        assert_eq!(
            loaded_models(&payload),
            [
                LoadedModel { name: "gemma4:latest".to_string(), size_vram: Some(7_500_000_000) },
                LoadedModel { name: "qwen:latest".to_string(), size_vram: None },
            ],
            "a row without a name is left out"
        );
        assert!(loaded_models(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn parses_ollama_pull_lines() {
        let progress = |status: &str, digest: Option<&str>, total, completed| PullProgress {
            status: status.to_string(),
            digest: digest.map(str::to_string),
            total,
            completed,
        };
        assert_eq!(parse_pull_line(r#"{"status":"pulling manifest"}"#), PullLine::Progress(progress("pulling manifest", None, None, None)));
        assert_eq!(
            parse_pull_line(r#"{"status":"pulling abc","digest":"sha256:abc","total":100,"completed":40}"#),
            PullLine::Progress(progress("pulling abc", Some("sha256:abc"), Some(100), Some(40)))
        );
        assert_eq!(parse_pull_line(r#"{"status":"success"}"#), PullLine::Success);
        assert_eq!(parse_pull_line(r#"{"error":"file does not exist"}"#), PullLine::Error("file does not exist".to_string()));
        assert_eq!(parse_pull_line("not json"), PullLine::Other);
        assert_eq!(parse_pull_line(r#"{"digest":"x"}"#), PullLine::Other);
    }

    #[test]
    fn vision_and_context_are_read_from_show() {
        assert!(supports_images(&json!({"capabilities": ["completion", "vision"]})));
        assert!(supports_images(&json!({"projector_info": {"clip.has_vision_encoder": true}})));
        assert!(supports_images(&json!({"model_info": {"mllama.vision.block_count": 32}})));
        assert!(!supports_images(&json!({"capabilities": ["completion"], "model_info": {"qwen2.block_count": 28}})));
        assert_eq!(context_length(&json!({"model_info": {"qwen2.context_length": 32768}})), Some(32768));
        assert_eq!(context_length(&json!({})), None);
    }

    /// The `tools` capability says a model calls tools; an answer with no
    /// capabilities says nothing either way.
    #[test]
    fn tool_calling_is_read_from_show() {
        assert_eq!(supports_tools(&json!({"capabilities": ["completion", "tools", "thinking"]})), Some(true));
        assert_eq!(supports_tools(&json!({"capabilities": ["completion", "vision"]})), Some(false));
        assert_eq!(supports_tools(&json!({"model_info": {"qwen2.block_count": 28}})), None);
        assert_eq!(supports_tools(&json!({"capabilities": "tools"})), None, "not a list");
    }

    struct CountingPull(std::sync::atomic::AtomicUsize);

    impl PullModel for CountingPull {
        async fn pull(&self, ollama: &Ollama, model: &str) -> Result<(), String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            ollama.pull(model, |_| {}).await
        }
    }

    /// A model the server lacks is pulled (streaming, to `success`) and
    /// shown again; the answer is kept a minute, so a second ask asks
    /// nothing.
    #[tokio::test]
    async fn a_missing_model_is_pulled_and_its_show_kept() {
        let pulled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let shows = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (pulled_by_server, show_count) = (pulled.clone(), shows.clone());
        let pulled_by_pull = pulled.clone();
        let app = axum::Router::new()
            .route(
                "/api/show",
                post(move || {
                    let (pulled, shows) = (pulled_by_server.clone(), show_count.clone());
                    async move {
                        shows.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if pulled.load(std::sync::atomic::Ordering::SeqCst) {
                            (axum::http::StatusCode::OK, r#"{"capabilities":["vision"]}"#.to_string())
                        } else {
                            (axum::http::StatusCode::NOT_FOUND, r#"{"error":"model 'm' not found"}"#.to_string())
                        }
                    }
                }),
            )
            .route(
                "/api/pull",
                post(move || {
                    let pulled = pulled_by_pull.clone();
                    async move {
                        pulled.store(true, std::sync::atomic::Ordering::SeqCst);
                        "{\"status\":\"pulling manifest\"}\n{\"status\":\"success\"}\n"
                    }
                }),
            )
            .route("/api/version", get(|| async { axum::Json(json!({"version": "0.12.0"})) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let ollama = Ollama::new(reqwest::Client::new(), &format!("http://{address}/"), None);
        let cache = ShowCache::default();
        let puller = CountingPull(Default::default());
        let show = ensure_model(&ollama, &cache, &puller, "m").await.unwrap();
        assert!(supports_images(&show));
        assert!(pulled.load(std::sync::atomic::Ordering::SeqCst));
        ensure_model(&ollama, &cache, &puller, "m").await.unwrap();
        assert_eq!(puller.0.load(std::sync::atomic::Ordering::SeqCst), 1, "pulled once");
        assert_eq!(shows.load(std::sync::atomic::Ordering::SeqCst), 2, "the second ask was the cache's");
        assert_eq!(ollama.version(Duration::from_secs(5)).await.unwrap()["version"], "0.12.0");
    }

    /// A stand-in Ollama whose `/api/pull` answers 200 with `body` (finite).
    async fn pull_server(body: Vec<u8>) -> String {
        let app = axum::Router::new().route(
            "/api/pull",
            post(move || {
                let body = body.clone();
                async move { axum::response::Response::builder().header("content-type", "application/x-ndjson").body(axum::body::Body::from(body)).unwrap() }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}")
    }

    /// SE-61: a pull whose progress line never ends is cut off at the line
    /// limit, instead of piling the line up until the process runs out of
    /// memory.
    #[tokio::test]
    async fn an_endless_progress_line_is_cut_off_with_an_error() {
        use crate::http::endless_server;
        let server = endless_server::serve().await;
        let ollama = Ollama::new(reqwest::Client::new(), &server.url, None);
        let error = endless_server::within(ollama.pull("endless:test", |_| {})).await.unwrap_err();
        assert!(error.contains("longer than"), "{error}");
        server.assert_read_at_most(PULL_LINE_MAX_BYTES);
    }

    /// A finite line past the limit is refused too, even when a `success`
    /// line follows it; what Ollama really sends (lines of a few hundred
    /// bytes, `\r\n`, an unterminated last line, a line of exactly the
    /// limit) finishes, and each progress line was handed on.
    #[tokio::test]
    async fn progress_lines_are_read_up_to_the_limit() {
        let mut body = b"{\"status\":\"pulling manifest\"}\n".to_vec();
        body.extend(std::iter::repeat_n(b'x', PULL_LINE_MAX_BYTES + 1));
        body.extend_from_slice(b"\n{\"status\":\"success\"}\n");
        let error = Ollama::new(reqwest::Client::new(), &pull_server(body).await, None).pull("long:test", |_| {}).await.unwrap_err();
        assert!(error.contains("longer than"), "{error}");

        let mut body = Vec::new();
        for completed in 0..50u64 {
            body.extend_from_slice(format!("{{\"status\":\"pulling abc\",\"digest\":\"sha256:abc\",\"total\":50,\"completed\":{completed}}}\r\n").as_bytes());
        }
        let padding = PULL_LINE_MAX_BYTES - br#"{"pad":""}"#.len();
        body.extend_from_slice(format!("{{\"pad\":\"{}\"}}\n", "p".repeat(padding)).as_bytes());
        body.extend_from_slice(br#"{"status":"success"}"#);
        let mut seen = 0;
        let pulled = Ollama::new(reqwest::Client::new(), &pull_server(body).await, None).pull("ok:test", |_| seen += 1).await;
        assert_eq!(pulled, Ok(()));
        assert_eq!(seen, 50);
    }

    /// SE-60: `/api/ps` is read up to the status limit.
    #[tokio::test]
    async fn an_endless_ps_reply_is_cut_at_the_limit() {
        use crate::http::{endless_server, AI_STATUS_MAX_BYTES};
        let server = endless_server::serve().await;
        let ollama = Ollama::new(reqwest::Client::new(), &server.url, None);
        assert!(endless_server::within(ollama.ps(Duration::from_secs(10))).await.is_err());
        server.assert_read_at_most(AI_STATUS_MAX_BYTES);
    }
}
