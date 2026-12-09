//! One LLM row, ready to call, whichever API family serves it
//! (architecture-review-llm-client-2026-10-18.md AR-58).
//!
//! An LLM row is served by one of three families: Ollama's native API
//! (`ollama`), an OpenAI-compatible `/chat/completions` (`openai_compat`:
//! llama-server, OpenAI, the compatibility layer of Gemini) and Anthropic's
//! Messages API (`anthropic_compat`, anthropic-llm-provider-2026-10-22.md).
//! This file is the one place that asks which. A chat's steps, the description
//! of an image, what a model takes (images, its window), a loading line, a
//! liveness probe and letting go of a model call [`LlmClient`] (a
//! row) or [`LlmServer`] (a server), whose family is private. A fourth family
//! is a variant here and nowhere else; a test of the workspace that takes this
//! crate (ai-router-core's `llm_wire_callers.rs`) fails when a family is told
//! apart outside this file.
//!
//! Which row a call goes to, whose turn a row's slots are and which model a
//! device holds are the caller's: a row comes in as an [`LlmRow`], and the
//! wire knows nothing of the queue in front of it.
//!
//! Messages are built in the shape the agent loop has always used (Ollama's:
//! `images: [b64]` on a message, tool-call arguments as an object); the
//! OpenAI and Anthropic sides convert them when they send
//! (`openai_compat::convert_messages`, `anthropic_compat::convert_messages`).

use crate::anthropic_compat as ant;
use crate::chat_error::{failure_of_status, ChatError, ChatFailure};
use crate::http::{within_idle, INFERENCE_REQUEST_TIMEOUT, INFERENCE_STREAM_IDLE};
use crate::llm_call::{self, CallCheck, CallField, CallOptions, FinishReason};
use crate::ollama::{Ollama, OllamaError, PullModel, ShowCache};
use crate::openai_compat as oai;
use crate::tool_draft::Drafted;
use ai_contract::thinking::{refusal_names_thinking, ThinkingAsk, ThinkingFacts, ThinkingLevel, ThinkingMode, ThinkingSupport, ThinkingWire};
use base64::Engine as _;
use futures::StreamExt;
use reqwest::StatusCode;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::time::{Duration, Instant};

/// The API family of an LLM row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmProvider {
    /// Ollama's native API.
    Ollama,
    /// An OpenAI-compatible `/chat/completions` server.
    OpenAi,
    /// Anthropic's Messages API (`POST /v1/messages`).
    Anthropic,
    /// Strata, a model server of another machine that speaks Anthropic's
    /// Messages API as `Anthropic` does (the same wire, the same fields) and has
    /// a command of its own that lets go of its model (`POST /v1/unload`,
    /// [`crate::strata`]).
    Strata,
}

impl LlmProvider {
    /// The family of an endpoint row's `service`; `None` for a row that is
    /// not an LLM (whisper, OCR, faces, CLIP).
    pub fn of(service: &str) -> Option<Self> {
        match service.trim() {
            "ollama" => Some(Self::Ollama),
            "openai" => Some(Self::OpenAi),
            "anthropic" => Some(Self::Anthropic),
            "strata" => Some(Self::Strata),
            _ => None,
        }
    }

    /// The row's `service`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Strata => "strata",
        }
    }

    /// Whether the family's server is spoken to in Anthropic's Messages API
    /// (`anthropic_compat`): Anthropic's, and Strata's, which copies it.
    pub fn speaks_anthropic(self) -> bool {
        matches!(self, Self::Anthropic | Self::Strata)
    }

    /// Whether a row of the family is, unless its operator says otherwise, a
    /// hosted API, which holds no device of the caller's: an OpenAI-compatible
    /// or an Anthropic server may be a cloud's, Strata is on a machine of its
    /// own, an Ollama is the caller's own. A local llama-server that does sit on
    /// a GPU is the operator's to say.
    pub fn hosted_by_default(self) -> bool {
        matches!(self, Self::OpenAi | Self::Anthropic | Self::Strata)
    }

    /// Whether a row of the family may be a `llama-server` in router mode, which
    /// can be asked to unload a model (`AiEndpoint::router_mode`,
    /// new-backends-2026-11-15.md section 1 (a)): the OpenAI-compatible family.
    pub fn has_router_mode(self) -> bool {
        matches!(self, Self::OpenAi)
    }

    /// The ways a row of the family may say whether its model thinks
    /// ([`LlmRow::thinking_wire`]), the default first; empty for a family
    /// that has one way (Ollama's `think`).
    pub fn thinking_wires(self) -> &'static [ThinkingWire] {
        match self {
            Self::Ollama => &[],
            Self::OpenAi => &[ThinkingWire::ReasoningEffort, ThinkingWire::ChatTemplateKwargs, ThinkingWire::ChatTemplateEffort, ThinkingWire::ReasoningBudget],
            Self::Anthropic => &[ThinkingWire::Disabled, ThinkingWire::BetweenTools, ThinkingWire::BudgetTokens],
            // Off is always `disabled`; on is the depth alone, or a budget in the depth's band.
            Self::Strata => &[ThinkingWire::Disabled, ThinkingWire::BudgetTokens],
        }
    }

    /// The depths the family's API takes, shallow to deep
    /// (thinking-levels-all-2026-10-24.md): Ollama's `think` low to high;
    /// OpenAI's `reasoning_effort` minimal to xhigh (its off, `none`, is not
    /// a depth); Anthropic's `output_config.effort` low to max; Strata's low to
    /// high. Which of
    /// them a model takes is the admin's choice on its row.
    pub fn thinking_levels(self) -> &'static [ThinkingLevel] {
        use ThinkingLevel::*;
        match self {
            Self::Ollama => &[Low, Medium, High],
            Self::OpenAi => &[Minimal, Low, Medium, High, Xhigh],
            Self::Anthropic => &[Low, Medium, High, Xhigh, Max],
            // Strata's levels are none, low, medium and high (none is off, not a depth).
            Self::Strata => &[Low, Medium, High],
        }
    }

    /// The depths a call can carry on `wire`: none where the way of saying
    /// it has no depth (`chat_template_kwargs`).
    pub fn levels_on(self, wire: Option<ThinkingWire>) -> &'static [ThinkingLevel] {
        if wire.is_some_and(|wire| !wire.carries_depth()) {
            return &[];
        }
        self.thinking_levels()
    }

    /// Whether the family's server always says whether its model takes
    /// images (Ollama's `/api/show`), so a row has nothing to say of it
    /// ([`LlmRow::images`]).
    pub fn server_says_images(self) -> bool {
        matches!(self, Self::Ollama)
    }

    /// Whether the family's models take the sampling fields (`temperature`,
    /// `top_p`): Anthropic's current models refuse them with a 400
    /// (chat-features-2026-10-22.md T, decision 9), so a row of it has no
    /// temperature and a call's are left out ([`Self::check_call`]).
    pub fn takes_sampling(self) -> bool {
        !self.speaks_anthropic()
    }

    /// What a call's options (`CallOptions`) mean to the family: the fields
    /// it cannot take as asked, which refuse the call, and the ones its models
    /// refuse, which are left out. The names of the fields in each family are
    /// the table in `llm_call.rs`.
    pub fn check_call(self, options: &CallOptions) -> CallCheck {
        let mut check = CallCheck::default();
        for field in options.fields_set() {
            match (self, field) {
                (_, CallField::Temperature | CallField::TopP) if !self.takes_sampling() => check.ignored.push(field),
                // Ollama has no way to force a tool.
                (Self::Ollama, CallField::ToolChoice) => check.unsupported.push(field),
                // Anthropic takes a schema, not "any JSON object".
                (Self::Anthropic | Self::Strata, CallField::ResponseFormat) if !matches!(options.response_format, Some(llm_call::ResponseFormat::JsonSchema { .. })) => {
                    check.unsupported.push(field)
                }
                _ => {}
            }
        }
        check
    }

    /// What a new row's URL looks like (a settings screen's example): `port`
    /// on this host for a family a host runs itself.
    pub fn url_example(self, port: Option<u16>) -> String {
        match self {
            Self::Ollama => format!("http://127.0.0.1:{}", port.unwrap_or(11434)),
            Self::OpenAi => "http://127.0.0.1:8080/v1".to_string(),
            Self::Anthropic => "https://api.anthropic.com".to_string(),
            Self::Strata => "http://127.0.0.1:8080".to_string(),
        }
    }

    /// A model name of the family, for the settings screen's example.
    pub fn model_example(self) -> &'static str {
        match self {
            Self::Ollama => "gemma4:e4b",
            Self::OpenAi => "gpt-5-mini / qwen3-vl-2b",
            Self::Anthropic => "claude-sonnet-4-6",
            Self::Strata => "qwen3.8-flash-next-gsq-rco-iq3_xxs",
        }
    }

    /// Whether a model the server lacks is pulled (`ollama::ensure_model`).
    pub fn pulls_models(self) -> bool {
        matches!(self, Self::Ollama)
    }

    /// Whether the server lets go of a model when told ([`LlmServer::release`]):
    /// Ollama's `keep_alive: 0`, Strata's `POST /v1/unload` (or, behind a
    /// llama-swap, its `POST /api/models/unload/<model>`).
    pub fn unloads(self) -> bool {
        matches!(self, Self::Ollama | Self::Strata)
    }

    /// The environment variable the family's own SDKs take a key from, which
    /// a caller may take a row's key from when the row has none; `None` for a
    /// family whose rows have no fallback (an Ollama's and a Strata's key is its
    /// row's only).
    /// The wire itself reads no environment.
    pub fn api_key_env(self) -> Option<&'static str> {
        match self {
            Self::Ollama | Self::Strata => None,
            Self::OpenAi => Some("OPENAI_API_KEY"),
            Self::Anthropic => Some("ANTHROPIC_API_KEY"),
        }
    }
}

/// The clients a row is called through, the caller's: `ai` for an Ollama,
/// on the caller's host or behind a node's gateway of its own, and
/// `external` for an OpenAI-compatible or an Anthropic server, which may be a
/// third party. Neither may follow a redirect or carry a credential: each
/// request carries its row's key ([`LlmRow::api_key`]), to the row's URL only.
#[derive(Clone)]
pub struct LlmHttp {
    pub ai: reqwest::Client,
    pub external: reqwest::Client,
}

// ----------------------------------------------------------------- servers

/// One LLM server: an endpoint row, whatever model it serves.
#[derive(Debug, Clone)]
pub struct LlmServer {
    wire: Wire,
    /// The server is a llama-server in router mode, which is asked to unload
    /// a model ([`Self::with_router_mode`]); an OpenAI-compatible row's word.
    router_mode: bool,
    /// The server is Strata: Anthropic's wire, and a way to let go of its model
    /// ([`crate::strata`]).
    strata: bool,
}

#[derive(Debug, Clone)]
enum Wire {
    Ollama(Ollama),
    OpenAi { http: reqwest::Client, endpoint: oai::Endpoint },
    Anthropic { http: reqwest::Client, endpoint: oai::Endpoint },
}

/// What a liveness probe saw.
#[derive(Debug, Clone)]
pub struct ServerProbe {
    pub latency_ms: u64,
    pub state: ServerState,
}

#[derive(Debug, Clone)]
pub enum ServerState {
    /// It answered: Ollama's version and the models it holds in memory
    /// (`/api/ps`; `None` for a server that does not say), or how many
    /// models an OpenAI-compatible server lists.
    Up { version: Option<String>, models_listed: Option<usize>, resident: Option<Vec<String>> },
    /// It answered with an error status (a wrong key is a 401, not "down").
    Refused { status: StatusCode, message: String },
    Down(String),
}

impl LlmServer {
    /// The server of the `provider` family at `url` (the SDK's `base_url`),
    /// asked with `api_key`.
    pub fn new(provider: LlmProvider, url: &str, api_key: Option<String>, http: &LlmHttp) -> Self {
        let wire = match provider {
            LlmProvider::Ollama => Wire::Ollama(Ollama::new(http.ai.clone(), url, api_key.as_deref())),
            LlmProvider::OpenAi => Wire::OpenAi {
                http: http.external.clone(),
                endpoint: oai::Endpoint { base_url: url.trim().trim_end_matches('/').to_string(), api_key },
            },
            LlmProvider::Anthropic | LlmProvider::Strata => Wire::Anthropic {
                http: http.external.clone(),
                endpoint: oai::Endpoint { base_url: url.trim().trim_end_matches('/').to_string(), api_key },
            },
        };
        Self { wire, router_mode: false, strata: provider == LlmProvider::Strata }
    }

    /// Say the server is a llama-server in router mode (the row's
    /// `router_mode`): [`Self::release_model`] then unloads through its
    /// `POST /models/unload`. Only an OpenAI-compatible server takes it; for
    /// any other family it changes nothing, and a server not told stays one
    /// that is sent no unload.
    pub fn with_router_mode(mut self, router_mode: bool) -> Self {
        self.router_mode = router_mode && matches!(self.wire, Wire::OpenAi { .. });
        self
    }

    pub fn base_url(&self) -> &str {
        match &self.wire {
            Wire::Ollama(ollama) => ollama.base_url(),
            Wire::OpenAi { endpoint, .. } | Wire::Anthropic { endpoint, .. } => &endpoint.base_url,
        }
    }

    /// Ollama's `/api/version` and `/api/ps`; an OpenAI-compatible or
    /// Anthropic server's `GET /models` with the row's key.
    pub async fn probe(&self, timeout: Duration) -> ServerProbe {
        use crate::http::ProbeOutcome;
        match &self.wire {
            Wire::Ollama(ollama) => {
                let probe = ollama.probe(timeout).await;
                let state = match probe.outcome {
                    ProbeOutcome::Answered(payload) => ServerState::Up {
                        version: payload
                            .get("version")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|version| !version.is_empty())
                            .map(str::to_string),
                        models_listed: None,
                        resident: ollama.ps(timeout).await.ok(),
                    },
                    ProbeOutcome::Unreadable => ServerState::Up { version: None, models_listed: None, resident: None },
                    ProbeOutcome::Refused(status, body) => {
                        ServerState::Refused { status, message: crate::ollama::error_text(&body) }
                    }
                    ProbeOutcome::Down(error) => ServerState::Down(error),
                };
                ServerProbe { latency_ms: probe.latency_ms, state }
            }
            Wire::OpenAi { .. } | Wire::Anthropic { .. } => {
                let started = Instant::now();
                let response = match self.models_request() {
                    Some(builder) => builder.timeout(timeout).send().await,
                    None => unreachable!("a hosted family lists its models"),
                };
                let state = match response {
                    Ok(response) if response.status().is_success() => {
                        let listed = crate::http::read_json_capped(response, crate::http::AI_STATUS_MAX_BYTES)
                            .await
                            .ok()
                            .and_then(|payload| payload.get("data").and_then(Value::as_array).map(Vec::len));
                        ServerState::Up { version: None, models_listed: listed, resident: None }
                    }
                    Ok(response) => {
                        let status = response.status();
                        let body = crate::http::read_error_body(response).await;
                        ServerState::Refused { status, message: oai::error_message(&body) }
                    }
                    Err(error) => ServerState::Down(error.to_string()),
                };
                ServerProbe { latency_ms: started.elapsed().as_millis() as u64, state }
            }
        }
    }

    /// Whether the server answers at all: any HTTP answer, a hosted API's
    /// 401 included, means it is up.
    pub async fn reachable(&self, timeout: Duration) -> bool {
        match &self.wire {
            Wire::Ollama(ollama) => ollama.reachable(timeout).await,
            Wire::OpenAi { .. } | Wire::Anthropic { .. } => match self.models_request() {
                Some(builder) => builder.timeout(timeout).send().await.is_ok(),
                None => false,
            },
        }
    }

    /// `GET /models` of a hosted family, with the row's key as that family
    /// sends it; `None` for Ollama.
    fn models_request(&self) -> Option<reqwest::RequestBuilder> {
        match &self.wire {
            Wire::Ollama(_) => None,
            Wire::OpenAi { http, endpoint } => Some(oai::request(http, reqwest::Method::GET, endpoint, "models")),
            Wire::Anthropic { http, endpoint } => Some(ant::request(http, reqwest::Method::GET, endpoint, "models")),
        }
    }

    /// The models the server says it serves, for the admin's screen to tick
    /// through (admin-models-discover-unload-2026-11-16.md): an OpenAI-compatible
    /// server's `GET /models`, Anthropic's `GET /v1/models` in pages, Ollama's
    /// `GET /api/tags`. Each carries whether it is loaded only where the server
    /// says (a llama-server in router mode, an Ollama's `/api/ps`); the
    /// OpenAI-compatible list also says whether the server is a router
    /// ([`ModelList::router_mode`]). With the server's key, to its URL only; no
    /// failure of it holds the key ([`crate::http::ListFailure`]).
    pub async fn list_models(&self) -> Result<ModelList, crate::http::ListFailure> {
        match &self.wire {
            Wire::Ollama(ollama) => Ok(ModelList { models: ollama.list_models().await?, router_mode: None }),
            Wire::OpenAi { http, endpoint } => {
                let payload = crate::http::get_model_list(oai::request(http, reqwest::Method::GET, endpoint, "models")).await?;
                let models = oai::listed_models(&payload);
                // A `status` on a model is the router's own word; a list without one asks
                // the server's `/props` (the router says `role: "router"`, a plain
                // llama-server does not, a cloud API has no such route).
                let router_mode = if models.iter().any(|model| model.loaded.is_some()) { Some(true) } else { oai::router_role(http, endpoint).await };
                Ok(ModelList { models, router_mode })
            }
            Wire::Anthropic { http, endpoint } => Ok(ModelList { models: ant::list_models(http, endpoint).await?, router_mode: None }),
        }
    }

    /// The models the server holds in memory, for the arbiter's table to follow
    /// (`GET /health` of Strata, `GET /running` of a llama-swap in front of it;
    /// `GET /models` of a llama-server in router mode, the
    /// `status` of each model). The servers that do not say, say [`Resident::NoSay`];
    /// so does a Strata that says it holds no model, which it says while it starts.
    pub async fn resident(&self, timeout: Duration) -> Resident {
        match &self.wire {
            Wire::Anthropic { http, endpoint } if self.strata => match crate::strata::holds(http, endpoint, timeout).await {
                Err(()) => Resident::Unreachable,
                // `loaded: false` is no word on it: Strata says so while its engine starts, and
                // the engine takes the VRAM all the same. Only an unload's answer takes its model
                // out of the table (model-switch-unload-refused-2026-12-02.md).
                Ok(crate::strata::Holds::Strata(health)) => match health.loaded {
                    Some(true) => Resident::Models { loaded: health.model.into_iter().collect(), single: true },
                    Some(false) | None => Resident::NoSay,
                },
                // A llama-swap names its models as the rows do (strata-llama-swap-2026-11-28.md).
                Ok(crate::strata::Holds::Swap(running)) => Resident::Models { loaded: running, single: false },
            },
            Wire::OpenAi { http, endpoint } if self.router_mode => {
                let root = oai::Endpoint { base_url: endpoint.server_root(), api_key: endpoint.api_key.clone() };
                let listed = match oai::request(http, reqwest::Method::GET, &root, "models").timeout(timeout).send().await {
                    Ok(response) if response.status().is_success() => crate::http::read_json_capped(response, crate::http::AI_STATUS_MAX_BYTES).await.ok(),
                    _ => None,
                };
                let Some(listed) = listed else { return Resident::Unreachable };
                let ids: Vec<&str> = listed.get("data").and_then(Value::as_array).into_iter().flatten().filter_map(|entry| entry.get("id").and_then(Value::as_str)).collect();
                let mut loaded = Vec::new();
                for id in &ids {
                    match oai::router_model_held(&listed, id) {
                        // No `status`: a single-model server, which has no word on it.
                        None => return Resident::NoSay,
                        Some(true) => loaded.push(id.to_string()),
                        Some(false) => {}
                    }
                }
                if ids.is_empty() {
                    Resident::NoSay
                } else {
                    Resident::Models { loaded, single: false }
                }
            }
            _ => Resident::NoSay,
        }
    }

    /// Unload one model of the server for another model of its GPU, and wait
    /// until it has gone (Ollama, `keep_alive: 0`; a llama-server in router
    /// mode, `POST /models/unload` and `GET /models`; a Strata,
    /// `POST /v1/unload?wait=`, sent whatever its `/health` says,
    /// [`crate::strata::unload_for_room`]); any other OpenAI-compatible server
    /// keeps its model, and is sent nothing. What the arbiter asks.
    ///
    /// Whether the device may be taken: `false` when the server said it holds
    /// the model and will let go later (a refusal for being busy: `408`, `409`,
    /// `429`, a `5xx`), or still held it after every check. The arbiter then
    /// loads nothing else beside it (model-switch-unload-refused-2026-12-02.md).
    /// What waiting does not change (no way to unload, a wrong key or a model
    /// the server does not know, a server that does not answer) is told in the
    /// log and taken as room, as before: it would hold the whole group.
    pub async fn release_model(&self, model: &str) -> bool {
        let outcome = match &self.wire {
            Wire::Anthropic { http, endpoint } if self.strata => crate::strata::unload_for_room(http, endpoint, model, STRATA_ROOM_WAIT, crate::strata::Checks::STRATA, crate::strata::Checks::SWAP).await,
            _ => self.release(model).await,
        };
        match outcome {
            Release::Gone | Release::NoWay => true,
            Release::NotARouter => {
                tracing::warn!(base_url = self.base_url(), model, "the row says router mode but the server lists no model status; nothing was sent");
                true
            }
            Release::Refused(status) if !held_for_now(status) => {
                tracing::warn!(base_url = self.base_url(), model, %status, "the server refused to let go of the model, and waiting will not change it; continuing");
                true
            }
            Release::Unlisted => {
                tracing::warn!(base_url = self.base_url(), model, "the server did not answer the unload; continuing");
                true
            }
            outcome @ (Release::Refused(_) | Release::StillLoaded) => {
                tracing::warn!(base_url = self.base_url(), model, ?outcome, "the server did not let go of the model yet; nothing else is loaded beside it");
                false
            }
        }
    }

    /// [`release_model`](Self::release_model), and what it came to, for a
    /// caller that tells it (the admin's unload): nothing is logged here.
    pub async fn release(&self, model: &str) -> Release {
        use oai::RouterUnload;
        match &self.wire {
            Wire::Ollama(ollama) => {
                if ollama.unload_and_wait(model).await {
                    Release::Gone
                } else {
                    Release::StillLoaded
                }
            }
            Wire::OpenAi { http, endpoint } if self.router_mode => {
                match oai::unload_router_model(http, endpoint, model, oai::ROUTER_UNLOAD_CHECKS, oai::ROUTER_UNLOAD_PAUSE).await {
                    RouterUnload::Gone => Release::Gone,
                    RouterUnload::NotARouter => Release::NotARouter,
                    RouterUnload::Unlisted => Release::Unlisted,
                    RouterUnload::Refused(status) => Release::Refused(status),
                    RouterUnload::StillLoaded => Release::StillLoaded,
                }
            }
            Wire::Anthropic { http, endpoint } if self.strata => crate::strata::unload(http, endpoint, model, crate::strata::Checks::STRATA, crate::strata::Checks::SWAP).await,
            Wire::OpenAi { .. } | Wire::Anthropic { .. } => Release::NoWay,
        }
    }
}

/// How long a Strata is asked to wait for its turn in hand before it lets go
/// for another model ([`LlmServer::release_model`]). A stopped call's turn ends
/// at once; an engine that is starting takes about half a minute on the V100
/// (model-switch-unload-refused-2026-12-02.md). The arbiter asks again after
/// it, within the caller's wait for the model.
pub const STRATA_ROOM_WAIT: Duration = Duration::from_secs(60);

/// A refusal of an unload that says the model is held for now: the server is
/// busy (`408`, `409`, `429`) or failing (`5xx`), which may pass.
fn held_for_now(status: StatusCode) -> bool {
    status.is_server_error() || matches!(status.as_u16(), 408 | 409 | 429)
}

/// What a server says is in its memory ([`LlmServer::resident`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resident {
    /// The server does not say (an Anthropic or OpenAI-compatible server that is not a
    /// router, Ollama, whose `/api/ps` is read elsewhere): nothing is learned of it.
    NoSay,
    /// It did not answer, or answered in a way that is no word on it.
    Unreachable,
    /// The models in memory, by the server's names. `single`: the server serves
    /// one model and names it as it knows it (Strata), which a row may have named
    /// otherwise; a router names every model it lists.
    Models { loaded: Vec<String>, single: bool },
}

/// One model a server lists ([`LlmServer::list_models`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListedModel {
    /// What a row's `model` is set to.
    pub id: String,
    /// In memory now, when the server says; `None`: it does not.
    pub loaded: Option<bool>,
    /// What the list says of the model's window and images
    /// ([`crate::model_list`]); nothing for an Ollama, whose list does not say.
    pub facts: crate::model_list::ListedFacts,
}

/// What [`LlmServer::list_models`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelList {
    pub models: Vec<ListedModel>,
    /// Whether the server is a llama-server in router mode, as far as its answers
    /// say (a `status` on its models, or `role: "router"` of its `/props`):
    /// `Some(false)` for a llama-server that is not one, `None` when they do not
    /// say (a cloud API, Ollama, Anthropic).
    pub router_mode: Option<bool>,
}

/// What asking a server to let go of a model came to ([`LlmServer::release`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Release {
    /// The server no longer holds the model (it went, or was never in).
    Gone,
    /// The server has no way to let go of a model: an OpenAI-compatible one that
    /// is not told it is a router, or Anthropic's. Nothing was sent.
    NoWay,
    /// The row says router mode but the server lists no model status.
    NotARouter,
    /// The server's list of models did not answer.
    Unlisted,
    /// The server refused the unload with this status (a router's, or Strata's
    /// `409` while it is busy).
    Refused(StatusCode),
    /// The model was still held after every check.
    StillLoaded,
}

// ------------------------------------------------------------------ models

/// How long a server's answer about its model is used again: the chat asks
/// on every agent step (efficiency-fixes-2026-09-19.md 段 6).
const FACTS_TTL: Duration = Duration::from_secs(60);

/// The window an Ollama is asked for (`num_ctx`) when its row states none:
/// the model's own length inside `min..=max`, and `max` when the model does
/// not say. A small model is not asked for a window it does not have. The
/// caller's to set, once for its process ([`ModelCatalog::with_ollama_window`]):
/// every call of a row asks for the same window, so a call of another kind
/// after a chat step (a caption) does not make Ollama load the model again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OllamaWindow {
    min: u64,
    max: u64,
}

impl OllamaWindow {
    /// `max` below `min` is taken as `min`.
    pub fn new(min: u64, max: u64) -> Self {
        Self { min, max: max.max(min) }
    }

    pub fn min(self) -> u64 {
        self.min
    }

    pub fn max(self) -> u64 {
        self.max
    }
}

impl Default for OllamaWindow {
    fn default() -> Self {
        Self::new(8192, 32768)
    }
}

/// What a process learned of its LLM servers in the last minute (Ollama's
/// `/api/show`, llama-server's `/props`, Anthropic's `/v1/models/{model}`),
/// who pulls a missing Ollama model (`P`: one that pulls with a progress
/// table, `ollama::Pulls`, or one that refuses), and the window an Ollama is
/// asked for.
pub struct ModelCatalog<P> {
    shows: ShowCache,
    props: std::sync::Mutex<HashMap<String, (Instant, Option<Value>)>>,
    puller: P,
    ollama_window: OllamaWindow,
    /// The rows whose server refused the thinking field once: they are sent
    /// none for the rest of this process (chat-features-2026-10-22.md T,
    /// decision 10).
    refused_thinking: std::sync::Mutex<HashSet<String>>,
    /// The depths a row's server refused: that row is not sent them again in
    /// this process (thinking-levels-all-2026-10-24.md 5).
    refused_levels: std::sync::Mutex<HashSet<(String, ThinkingLevel)>>,
}

impl<P: PullModel> ModelCatalog<P> {
    pub fn new(puller: P) -> Self {
        Self {
            shows: ShowCache::default(),
            props: Default::default(),
            puller,
            ollama_window: OllamaWindow::default(),
            refused_thinking: Default::default(),
            refused_levels: Default::default(),
        }
    }

    /// The catalog, asking an Ollama for `window` where its row states none.
    pub fn with_ollama_window(mut self, window: OllamaWindow) -> Self {
        self.ollama_window = window;
        self
    }

    /// Whether the row's server refused the thinking field in this process.
    pub fn refuses_thinking(&self, row_id: &str) -> bool {
        self.refused_thinking.lock().is_ok_and(|refused| refused.contains(row_id))
    }

    /// Note that the row's server refused it; `true` the first time.
    fn refuse_thinking(&self, row_id: &str) -> bool {
        self.refused_thinking.lock().is_ok_and(|mut refused| refused.insert(row_id.to_string()))
    }

    /// The depths the row's server refused in this process.
    pub fn refused_levels(&self, row_id: &str) -> Vec<ThinkingLevel> {
        let Ok(refused) = self.refused_levels.lock() else {
            return Vec::new();
        };
        ThinkingLevel::ALL.into_iter().filter(|level| refused.contains(&(row_id.to_string(), *level))).collect()
    }

    /// Note that the row's server refused `level`; `true` the first time.
    fn refuse_level(&self, row_id: &str, level: ThinkingLevel) -> bool {
        self.refused_levels.lock().is_ok_and(|mut refused| refused.insert((row_id.to_string(), level)))
    }

    pub fn puller(&self) -> &P {
        &self.puller
    }

    /// llama-server's `/props`, kept a minute; `None` for anything else. A
    /// llama-server in router mode answers `/props` of no model with its own
    /// (`role: "router"`, no chat template, no window, no modalities), so a
    /// server that says it is a router is asked again of `model`
    /// (`?model=`), and that answer is kept per model: the models of one router
    /// have each their own template and window. The router's own is what is
    /// left when the model's is not heard. A router is never asked to load the
    /// model to say of it (`autoload=false`: a model that is
    /// not loaded is refused; asking without it loaded one, 9.5 GB of VRAM,
    /// model-facts-from-backend-2026-11-22.md). The miss of the liveness round
    /// is kept the minute; a call (`call`) keeps only an answer, so the model
    /// it loads is heard of by the next call and not a minute later.
    async fn props(&self, http: &reqwest::Client, endpoint: &oai::Endpoint, model: &str, call: bool) -> Option<Value> {
        let root = self.remembered(endpoint.base_url.clone(), oai::llama_server_props(http, endpoint, Duration::from_secs(5))).await?;
        if !oai::props_is_router(&root) {
            return Some(root);
        }
        let key = format!("router {} {model}", endpoint.base_url);
        let ask = oai::llama_router_model_props(http, endpoint, model, Duration::from_secs(5));
        let of_model = if call { self.remembered_answer(key, ask).await } else { self.remembered(key, ask).await };
        of_model.or(Some(root))
    }

    /// What a server's model list (`GET /v1/models`, its first page) says of
    /// `model` without loading it ([`crate::model_list`]); the list is kept a
    /// minute under `key`, for all the models of the server.
    async fn listed(&self, key: String, request: reqwest::RequestBuilder, model: &str) -> crate::model_list::ListedFacts {
        let fetch = async move {
            let response = request.timeout(Duration::from_secs(5)).send().await.ok()?;
            if !response.status().is_success() {
                return None;
            }
            crate::http::read_json_capped(response, crate::http::AI_MODEL_LIST_MAX_BYTES).await.ok()
        };
        let payload = self.remembered(format!("list {key}"), fetch).await;
        payload.as_ref().and_then(|payload| crate::model_list::entry_of(payload, model)).map(crate::model_list::facts_of).unwrap_or_default()
    }

    /// Anthropic's `GET /v1/models/{model}`, kept a minute.
    async fn anthropic_info(&self, http: &reqwest::Client, endpoint: &oai::Endpoint, model: &str) -> Option<Value> {
        let key = format!("anthropic {} {model}", endpoint.base_url);
        self.remembered(key, ant::model_info(http, endpoint, model, Duration::from_secs(5))).await
    }

    /// What `fetch` finds, kept a minute under `key` like [`remembered`]
    /// (Self::remembered), but a miss is not kept, nor is a kept miss taken:
    /// it asks again.
    async fn remembered_answer(&self, key: String, fetch: impl Future<Output = Option<Value>>) -> Option<Value> {
        if let Ok(cache) = self.props.lock() {
            if let Some((at, Some(found))) = cache.get(&key) {
                if at.elapsed() < FACTS_TTL {
                    return Some(found.clone());
                }
            }
        }
        let found = fetch.await?;
        if let Ok(mut cache) = self.props.lock() {
            if cache.len() > 64 {
                cache.retain(|_, (at, _)| at.elapsed() < FACTS_TTL);
            }
            cache.insert(key, (Instant::now(), Some(found.clone())));
        }
        Some(found)
    }

    /// What `fetch` finds, kept a minute under `key` (a miss too).
    async fn remembered(&self, key: String, fetch: impl Future<Output = Option<Value>>) -> Option<Value> {
        if let Ok(cache) = self.props.lock() {
            if let Some((at, found)) = cache.get(&key) {
                if at.elapsed() < FACTS_TTL {
                    return found.clone();
                }
            }
        }
        let found = fetch.await;
        if let Ok(mut cache) = self.props.lock() {
            if cache.len() > 64 {
                cache.retain(|_, (at, _)| at.elapsed() < FACTS_TTL);
            }
            cache.insert(key, (Instant::now(), found.clone()));
        }
        found
    }
}

impl<P: PullModel + Default> Default for ModelCatalog<P> {
    fn default() -> Self {
        Self::new(P::default())
    }
}

/// What a server says of a model. `None`: it does not say (a hosted API).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ModelFacts {
    pub images: Option<bool>,
    /// The model's own window (Ollama), or the window the server runs in
    /// (llama-server).
    pub context_length: Option<u64>,
    /// Whether the model thinks, and how its server is told
    /// (chat-features-2026-10-22.md T, decision 3): Ollama's `thinking`
    /// capability, llama-server's template taking `enable_thinking`, and
    /// always for Anthropic's models. Nothing from another hosted API.
    pub thinking: ThinkingFacts,
    /// Whether the model calls tools: Ollama's `tools` capability,
    /// llama-server's template (`openai_compat::props_tool_calls`). Nothing
    /// from a hosted API, Anthropic's included: its models route says
    /// nothing of it.
    pub tools: Option<bool>,
    /// The depths the server lists for the model, before it is loaded (a
    /// patched llama-server's `reasoning_efforts`, sskrc/ai-router#20): what a
    /// row that offers none of its own offers.
    pub efforts: Option<crate::model_list::ListedEfforts>,
}

/// What a row offers a caller, field by field as its calls take it
/// ([`LlmClient::abilities_of`]): what a caller that names the row (a chat
/// server choosing a row for a task, the menu of a chat) reads before it
/// calls. `None` is not known: neither the server nor the row says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Abilities {
    /// The window a step's usage is counted against ([`LlmClient::window`]).
    pub window: Option<u64>,
    /// Whether the model takes images.
    pub images: Option<bool>,
    /// How the model thinks.
    pub thinking: Option<ThinkingSupport>,
    /// The depths a call may choose from, shallow to deep; empty = the
    /// caller does not choose.
    pub thinking_levels: Vec<ThinkingLevel>,
    /// Whether the model calls tools.
    pub tools: Option<bool>,
}

pub use ai_contract::call::ContextUsage;

pub use oai::ToolCall;

/// A model's answer to one step.
#[derive(Debug, Clone, Default)]
pub struct AssistantReply {
    pub content: String,
    pub thinking: String,
    pub tool_calls: Vec<ToolCall>,
    /// How many chunks the reply came in (the chunks are not kept).
    pub raw_chunk_count: usize,
    /// How the server said the reply ended; `None` when it said nothing (a
    /// reply the caller stopped, or a stream that broke off). Read it through
    /// [`finish_reason`](Self::finish_reason).
    pub finish: Option<FinishReason>,
    /// How full the window was for this step, when the server says.
    pub usage: Option<ContextUsage>,
    /// What a family needs back, as it came, when the reply is sent again in
    /// the same turn: an Anthropic reply's content blocks when it thought
    /// (the thinking blocks and their signatures; chat-features-2026-10-22.md
    /// T, decision 8), with the mark of the tools it was made under and of
    /// the row that made it (`anthropic_compat::bind_blocks`). The agent loop puts it on the
    /// assistant message under [`WIRE_BLOCKS`]; only the Anthropic side reads
    /// it, and it is never stored.
    pub wire_blocks: Option<Value>,
}

impl AssistantReply {
    /// A reply of the OpenAI-compatible or the Anthropic wire as the agent loop
    /// reads it, what it read counted against `context_length`.
    pub fn from_wire(reply: oai::ChatReply, context_length: Option<u64>) -> Self {
        let usage = reply.usage.as_ref().and_then(|usage| usage.get("prompt_tokens")).and_then(Value::as_u64).map(|prompt_tokens| {
            ContextUsage { prompt_tokens, completion_tokens: reply.completion_tokens().unwrap_or(0), context_length }
        });
        Self {
            content: reply.content,
            thinking: reply.reasoning,
            tool_calls: reply.tool_calls,
            raw_chunk_count: reply.raw_chunk_count,
            finish: reply.finish_reason.as_deref().and_then(FinishReason::from_wire),
            usage,
            wire_blocks: reply.wire_blocks,
        }
    }

    /// Why the reply ended: what the server said when that was a cut or a
    /// refusal or a stop sequence, else tool calls when the reply has some,
    /// else a plain stop.
    pub fn finish_reason(&self) -> FinishReason {
        match self.finish {
            Some(reason @ (FinishReason::Length | FinishReason::Refusal | FinishReason::StopSequence)) => reason,
            _ if !self.tool_calls.is_empty() => FinishReason::ToolCalls,
            _ => FinishReason::Stop,
        }
    }
}

/// The key of an assistant message that carries its reply's
/// [`AssistantReply::wire_blocks`].
pub const WIRE_BLOCKS: &str = "wire_blocks";

/// Where a streamed reply's pieces go as they arrive (the chat's
/// `draft_token` and `thinking` events). `()` drops them.
pub trait ReplySink: Send {
    fn content(&mut self, text: &str) -> impl Future<Output = ()> + Send;
    fn thinking(&mut self, text: &str) -> impl Future<Output = ()> + Send;
    /// A file-writing call whose arguments are still being written. Most
    /// sinks have no card to draw it on.
    fn tool_draft(&mut self, _draft: &crate::tool_draft::ToolDraft) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// What the step read, when the server says it before the reply
    /// (`StreamEvent::PromptRead`); the reply carries it again at the end.
    fn prompt_read(&mut self, _usage: ContextUsage) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// An event of an Anthropic stream that the wire does not read (a
    /// server's own, as an extension of the API), as its JSON, in its place
    /// among the pieces (`anthropic_compat::send_message`). Most sinks have
    /// nothing to do with one.
    fn other_event(&mut self, _event: &Value) -> impl Future<Output = ()> + Send {
        async {}
    }
}

impl ReplySink for () {
    async fn content(&mut self, _: &str) {}
    async fn thinking(&mut self, _: &str) {}
}

/// Whether the model is in memory yet, for the chat's status line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Residency {
    Loaded,
    Loading,
}

/// One LLM row as a call needs it: where its server is and in which family,
/// the model, and what its operator said of it. Which row a call goes to, and
/// when, is the caller's. Its `Debug` leaves the key out (`[redacted]`): a
/// row is logged, and the crate is other apps' as well.
#[derive(Clone, PartialEq)]
pub struct LlmRow {
    /// The row's id. A thought goes back only to the row that made it
    /// (`anthropic_compat::bind_blocks`), and what a server refused is not
    /// sent to the row again ([`ModelCatalog`]).
    pub id: String,
    pub provider: LlmProvider,
    /// The SDK's `base_url` (an OpenAI-compatible one with its `/v1`).
    pub url: String,
    /// The key the row's requests carry, to its URL only.
    pub api_key: Option<String>,
    pub model: String,
    /// `None`: no `temperature` is sent.
    pub temperature: Option<f64>,
    /// The window in tokens: what an Ollama is asked for, and what a call's
    /// usage is counted against, over what the server says
    /// (model-facts-from-backend-2026-11-22.md). `None`: what the server says
    /// (an Ollama's model's own inside [`OllamaWindow`]).
    pub context_length: Option<u64>,
    /// Whether the model takes images, over what the server says. `None`:
    /// what the server says, and no when it says nothing.
    pub images: Option<bool>,
    /// How the model thinks; `None` = what its server says.
    pub thinking: Option<ThinkingSupport>,
    /// How deeply it thinks when the user has not chosen; `None` = the
    /// server's default. A depth the family does not take is not sent.
    pub thinking_level: Option<ThinkingLevel>,
    /// The depths the user may choose from, shallow to deep
    /// (`thinking::offered_levels`); empty = the user does not choose.
    pub thinking_levels: Vec<ThinkingLevel>,
    /// How the family is told (`LlmProvider::thinking_wires`); `None` = what
    /// the server shows, else the family's first.
    pub thinking_wire: Option<ThinkingWire>,
}

impl LlmRow {
    /// Whether what a server says of this row ([`LlmClient::facts`]) holds
    /// for `other` too: the same family, server, key and model. A caller that
    /// keeps a server's answer reads it for a row as the row now stands only
    /// while this holds; the row's other fields (its window, images, how it
    /// thinks) are read afresh over it ([`LlmClient::abilities_of`]).
    pub fn same_facts_as(&self, other: &LlmRow) -> bool {
        self.provider == other.provider && self.url == other.url && self.api_key == other.api_key && self.model == other.model
    }

    /// Whether the row takes the system messages of a conversation in their
    /// place (`anthropic_compat::takes_system_messages`): an Anthropic row on
    /// the Claude API itself, of a model that has them. The other families
    /// are sent them in their place whatever this says; another Anthropic row
    /// has them joined to its `system`.
    pub fn takes_system_messages(&self) -> bool {
        self.provider == LlmProvider::Anthropic && ant::takes_system_messages(&self.url, &self.model)
    }
}

impl std::fmt::Debug for LlmRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { id, provider, url, api_key, model, temperature, context_length, images, thinking, thinking_level, thinking_levels, thinking_wire } = self;
        f.debug_struct("LlmRow")
            .field("id", id)
            .field("provider", provider)
            .field("url", url)
            .field("api_key", &redacted(api_key))
            .field("model", model)
            .field("temperature", temperature)
            .field("context_length", context_length)
            .field("images", images)
            .field("thinking", thinking)
            .field("thinking_level", thinking_level)
            .field("thinking_levels", thinking_levels)
            .field("thinking_wire", thinking_wire)
            .finish()
    }
}

/// A key as a `Debug` shows it: whether there is one, never what it is.
pub(crate) fn redacted(key: &Option<String>) -> Option<&'static str> {
    key.as_ref().map(|_| "[redacted]")
}

/// One LLM row, ready to call.
#[derive(Debug, Clone)]
pub struct LlmClient {
    server: LlmServer,
    row: LlmRow,
    /// What the caller asks of the model's thinking.
    ask: ThinkingAsk,
    /// The depth the user chose; used only when the row offers it.
    level: Option<ThinkingLevel>,
    /// What the caller asks of each chat call besides its messages
    /// ([`with_options`](Self::with_options)); none for the chat's own loop.
    options: CallOptions,
    /// The tools whose calls get a draft as their arguments stream in
    /// ([`with_drafted`](Self::with_drafted)).
    drafted: Drafted,
    /// How an Anthropic row is sent the system messages among the
    /// conversation ([`with_system_messages`](Self::with_system_messages)).
    system_messages: ant::SystemMessages,
    /// How long a streamed call may go without a byte
    /// ([`with_stream_idle`](Self::with_stream_idle)).
    stream_idle: Duration,
}

/// One chat call as it is sent (twice when the thinking field is refused).
struct ChatCall<'a> {
    facts: &'a ModelFacts,
    messages: &'a [Value],
    tools: Option<&'a [Value]>,
    stream: bool,
    thinking: ThinkingMode,
    wire: Option<ThinkingWire>,
}

impl LlmClient {
    pub fn new(row: &LlmRow, http: &LlmHttp) -> Self {
        Self {
            server: LlmServer::new(row.provider, &row.url, row.api_key.clone(), http),
            row: row.clone(),
            ask: ThinkingAsk::default(),
            level: None,
            options: CallOptions::default(),
            drafted: Drafted::default(),
            system_messages: ant::SystemMessages::Joined,
            stream_idle: INFERENCE_STREAM_IDLE,
        }
    }

    /// The same row, its streamed [`chat`](Self::chat) calls given up after
    /// `idle` without a byte from the model's server (before the head, between
    /// the pieces); [`INFERENCE_STREAM_IDLE`] unless it is told. There is no
    /// time for a whole stream (stream-whole-timeout-2026-12-09.md).
    pub fn with_stream_idle(mut self, idle: Duration) -> Self {
        self.stream_idle = idle;
        self
    }

    /// The same row, its [`chat`](Self::chat) calls sending an Anthropic row
    /// the system messages among the conversation as `place` says. Joined to
    /// the row's `system` unless the caller says so: every server of the
    /// family takes that. `InPlace` is for a row that takes them
    /// ([`LlmRow::takes_system_messages`]); another refuses the request. The
    /// other families are sent them in their place either way.
    pub fn with_system_messages(mut self, place: ant::SystemMessages) -> Self {
        self.system_messages = place;
        self
    }

    /// The same row, its [`chat`](Self::chat) calls drafting the tools
    /// `drafted` names (`tool_draft`); none unless it is told.
    pub fn with_drafted(mut self, drafted: Drafted) -> Self {
        self.drafted = drafted;
        self
    }

    /// The same row, with `options` on every [`chat`](Self::chat) call
    /// (llm-call-options-2026-11-01.md). The image description
    /// and the probes do not read them. The fields the family cannot take
    /// (`LlmProvider::check_call`) fail the call; the caller asks first.
    pub fn with_options(mut self, options: CallOptions) -> Self {
        self.options = options;
        self
    }

    /// The same row, asking `ask` of the model's thinking: the user's switch
    /// (`ThinkingAsk::from_switch`), or `Least` for a call that needs no
    /// thought.
    pub fn with_thinking(mut self, ask: ThinkingAsk) -> Self {
        self.ask = ask;
        self
    }

    /// The depth the user chose for the call. It counts only if the row
    /// offers it ([`LlmRow::thinking_levels`], `thinking::pick_level`).
    pub fn with_thinking_level(mut self, level: Option<ThinkingLevel>) -> Self {
        self.level = level;
        self
    }

    /// The depth the user chose, for a client made for a task's child.
    pub fn thinking_level_chosen(&self) -> Option<ThinkingLevel> {
        self.level
    }

    /// What the caller asks of the model's thinking.
    pub fn thinking_ask(&self) -> ThinkingAsk {
        self.ask
    }

    /// What a call with `ask` sends of thinking, and the row's way of
    /// saying it (chat-features-2026-10-22.md T, decision 6): the row's own
    /// setting, else what its server says, and nothing for a model not known
    /// to think or a server that refused the field in this process.
    ///
    /// A depth goes only where the call can carry it (`levels_on`) and the
    /// server has not refused it: the user's, if offered, else the row's own.
    fn thinking<P: PullModel>(&self, catalog: &ModelCatalog<P>, facts: &ModelFacts, ask: ThinkingAsk) -> (ThinkingMode, Option<ThinkingWire>) {
        let wire = self.thinking_wire(Some(facts));
        let mode = if catalog.refuses_thinking(&self.row.id) {
            ThinkingMode::Unsent
        } else {
            let refused = catalog.refused_levels(&self.row.id);
            let sendable = self.row.provider.levels_on(wire);
            let offered = self.abilities_of(Some(facts), catalog).thinking_levels;
            let own = self.row.thinking_level.filter(|level| sendable.contains(level) && !refused.contains(level));
            let level = ai_contract::thinking::pick_level(self.level, &offered, own);
            ai_contract::thinking::resolve(self.row.thinking, facts.thinking.support, level, ask)
        };
        (mode, wire)
    }

    /// What to send after the server refused `level`: the row's own depth
    /// when that is another one it has not refused, else no depth.
    fn after_refused_level<P: PullModel>(&self, catalog: &ModelCatalog<P>, level: ThinkingLevel, wire: Option<ThinkingWire>) -> ThinkingMode {
        let refused = catalog.refused_levels(&self.row.id);
        let own = self.row.thinking_level.filter(|own| *own != level && !refused.contains(own) && self.row.provider.levels_on(wire).contains(own));
        ThinkingMode::On(own)
    }

    pub fn row(&self) -> &LlmRow {
        &self.row
    }

    pub fn server(&self) -> &LlmServer {
        &self.server
    }

    fn model(&self) -> Result<&str, String> {
        let model = self.row.model.trim();
        if model.is_empty() {
            return Err(format!("the {} row has no model", self.row.provider.as_str()));
        }
        Ok(model)
    }

    /// What the server says of the model. Ollama answers from `/api/show`,
    /// pulling a missing model first (`catalog`'s puller), and `Err` means it
    /// could not be asked or the pull failed. llama-server answers from
    /// `/props` (images, and the window it runs in); Anthropic's from
    /// `/v1/models/{model}` (images, and the model's window); another hosted
    /// API says nothing but the window its row states.
    pub async fn facts<P: PullModel>(&self, catalog: &ModelCatalog<P>) -> Result<ModelFacts, String> {
        self.read_facts(catalog, true).await
    }

    /// [`facts`](Self::facts) without pulling a missing Ollama model: the
    /// liveness round asks every row and must not start a download; `Err`
    /// for a model the server does not have.
    pub async fn facts_without_pull<P: PullModel>(&self, catalog: &ModelCatalog<P>) -> Result<ModelFacts, String> {
        self.read_facts(catalog, false).await
    }

    async fn read_facts<P: PullModel>(&self, catalog: &ModelCatalog<P>, pull: bool) -> Result<ModelFacts, String> {
        let model = self.model()?;
        match &self.server.wire {
            Wire::Ollama(ollama) => {
                let show = if pull {
                    crate::ollama::ensure_model(ollama, &catalog.shows, &catalog.puller, model).await?
                } else {
                    crate::ollama::show_without_pull(ollama, &catalog.shows, model).await?
                };
                let thinks = crate::ollama::supports_thinking(&show);
                Ok(ModelFacts {
                    images: Some(crate::ollama::supports_images(&show)),
                    context_length: crate::ollama::context_length(&show).map(|tokens| tokens as u64),
                    thinking: ThinkingFacts {
                        support: Some(if thinks { ThinkingSupport::Toggle } else { ThinkingSupport::Unsupported }),
                        wire: None,
                    },
                    tools: crate::ollama::supports_tools(&show),
                    efforts: None,
                })
            }
            Wire::OpenAi { http, endpoint } => {
                // Neither the round nor a call loads the model to hear of it (`autoload=false`).
                // The list says the window and the images of a model whether it is loaded or
                // not: first (model-facts-from-backend-2026-11-22.md). A router's launch
                // arguments come last, for a llama.cpp that says no window of a resting model.
                // Both are asked side by side, within the round's time for a row.
                let (props, listed) = tokio::join!(
                    catalog.props(http, endpoint, model, pull),
                    catalog.listed(endpoint.base_url.clone(), oai::request(http, reqwest::Method::GET, endpoint, "models"), model),
                );
                Ok(ModelFacts {
                    images: listed.images.or_else(|| props.as_ref().and_then(oai::props_supports_vision)),
                    context_length: listed.window.or_else(|| props.as_ref().and_then(oai::props_context_length)).or(listed.window_from_args),
                    // A server that answers `/props` is a llama-server: told by its template
                    // (`reasoning_effort` does not stop it; chat-thinking-control-2026-10-16.md 5).
                    // One that lists the depths it takes says it first: `none` among them turns the
                    // thinking off, and the depths reach it as `reasoning_effort` (sskrc/ai-router#20).
                    thinking: match (listed.efforts, props.as_ref()) {
                        (Some(efforts), props) => ThinkingFacts {
                            support: if efforts.off {
                                Some(ThinkingSupport::Toggle)
                            } else {
                                props.and_then(oai::props_thinking_switch).map(|switch| if switch { ThinkingSupport::Toggle } else { ThinkingSupport::Unsupported })
                            },
                            wire: Some(ThinkingWire::ReasoningEffort),
                        },
                        (None, Some(props)) => ThinkingFacts {
                            support: oai::props_thinking_switch(props)
                                .map(|switch| if switch { ThinkingSupport::Toggle } else { ThinkingSupport::Unsupported }),
                            wire: Some(ThinkingWire::ChatTemplateKwargs),
                        },
                        (None, None) => ThinkingFacts::default(),
                    },
                    tools: props.as_ref().and_then(oai::props_tool_calls),
                    efforts: listed.efforts,
                })
            }
            Wire::Anthropic { http, endpoint } => {
                // Strata says its model's window and images in its list, in llama.cpp's names
                // (`meta.n_ctx`, `architecture.input_modalities`): first, before what its models
                // route says (model-facts-from-backend-2026-11-22.md). Anthropic's own API says
                // them in its models route alone.
                let listed = async {
                    if !self.server.strata {
                        return crate::model_list::ListedFacts::default();
                    }
                    let request = ant::request(http, reqwest::Method::GET, endpoint, "models").query(&[("limit", "1000")]);
                    catalog.listed(format!("anthropic {}", endpoint.base_url), request, model).await
                };
                let (info, listed) = tokio::join!(catalog.anthropic_info(http, endpoint, model), listed);
                Ok(ModelFacts {
                    images: listed.images.or_else(|| info.as_ref().and_then(ant::info_supports_images)),
                    context_length: listed.window.or_else(|| info.as_ref().and_then(ant::info_context_length)),
                    // Today's models think by default; one that can stop is the admin's `toggle`.
                    // Strata's can all stop (`thinking: disabled`), and think at its `high` unasked.
                    thinking: ThinkingFacts { support: Some(if self.server.strata { ThinkingSupport::Toggle } else { ThinkingSupport::Always }), wire: None },
                    tools: None,
                    efforts: None,
                })
            }
        }
    }

    /// The window the server runs the model in now, from what it says of the
    /// loaded model itself: a llama-server's `/props` (in router mode, the
    /// model's own, `autoload=false`: a model that is not loaded says
    /// nothing). `None` for a server that does not say so (an Ollama, a
    /// hosted API): [`facts`](Self::facts) has what it does say. Asked
    /// afresh, past the catalog (model-checks-2026-11-25.md).
    pub async fn loaded_window(&self) -> Option<u64> {
        let model = self.model().ok()?;
        let Wire::OpenAi { http, endpoint } = &self.server.wire else { return None };
        let root = oai::llama_server_props(http, endpoint, Duration::from_secs(5)).await?;
        let props = if oai::props_is_router(&root) { oai::llama_router_model_props(http, endpoint, model, Duration::from_secs(5)).await? } else { root };
        oai::props_context_length(&props)
    }

    /// Whether the model takes images: what its server says (Ollama's
    /// `/api/show`, llama-server's `/props`); for a server that says nothing
    /// (a hosted API), what the row says ([`LlmRow::images`]), and no
    /// without that. A model that turns out to refuse images fails its call,
    /// which says so. `Err`: the server could not be asked (an Ollama that is
    /// down, or a pull that failed).
    pub async fn image_capability<P: PullModel>(&self, catalog: &ModelCatalog<P>) -> Result<bool, String> {
        let facts = self.facts(catalog).await?;
        Ok(self.abilities_of(Some(&facts), catalog).images.unwrap_or(false))
    }

    /// The window a step's usage names ([`ContextUsage::context_length`]):
    /// Ollama's `num_ctx`, which it runs the model in, else what the server
    /// or the row says. Nothing is pulled to find out.
    pub async fn window<P: PullModel>(&self, catalog: &ModelCatalog<P>) -> Option<u64> {
        let facts = self.facts_without_pull(catalog).await.ok()?;
        self.abilities_of(Some(&facts), catalog).window
    }

    /// What the row offers a caller ([`abilities_of`](Self::abilities_of)),
    /// its server asked as the liveness round asks it: no model is pulled,
    /// and none is loaded (Ollama's `/api/show`, llama-server's `/props`,
    /// Anthropic's models route). `Err`: the server could not be asked, or
    /// an Ollama does not have the model.
    pub async fn abilities<P: PullModel>(&self, catalog: &ModelCatalog<P>) -> Result<Abilities, String> {
        let facts = self.facts_without_pull(catalog).await?;
        Ok(self.abilities_of(Some(&facts), catalog))
    }

    /// What the row offers, from what its server said (`facts`; `None`: it
    /// was not heard) and the row: the one rule each field is read by, which
    /// the calls follow too ([`image_capability`](Self::image_capability),
    /// [`window`](Self::window), the thinking a call sends). It asks nothing.
    ///
    /// What the admin wrote in the row wins over what the server says
    /// (model-facts-from-backend-2026-11-22.md):
    ///
    /// - The window: the row's; else an Ollama's `num_ctx` (the model's own
    ///   inside the catalog's bounds), or what the other servers say
    ///   ([`facts`](Self::facts): the model list, `/props`, the launch
    ///   arguments; Anthropic's models route).
    /// - Images: the row's (`LlmRow::images`), else what the server says.
    /// - Thinking: the row's own setting, else what the server says (the
    ///   order `thinking::resolve` takes them in).
    /// - The depths: those the row offers that a call can carry and the
    ///   server has not refused (`thinking::choosable_levels`); none once the
    ///   server refused the thinking field in this process.
    /// - Tools: what the server says. A row has nothing to say of it.
    pub fn abilities_of<P: PullModel>(&self, facts: Option<&ModelFacts>, catalog: &ModelCatalog<P>) -> Abilities {
        let thinking = self.row.thinking.or(facts.and_then(|facts| facts.thinking.support));
        let thinking_levels = if catalog.refuses_thinking(&self.row.id) {
            Vec::new()
        } else {
            let sendable = self.row.provider.levels_on(self.thinking_wire(facts));
            // The row's depths, else those its server lists (sskrc/ai-router#20).
            let listed: Vec<ThinkingLevel> = if self.row.thinking_levels.is_empty() { facts.and_then(|facts| facts.efforts).map(|efforts| efforts.distinct()).unwrap_or_default() } else { Vec::new() };
            let offered = if self.row.thinking_levels.is_empty() { &listed } else { &self.row.thinking_levels };
            ai_contract::thinking::choosable_levels(thinking, sendable, offered, &catalog.refused_levels(&self.row.id))
        };
        Abilities {
            window: match (facts, &self.server.wire) {
                (None, _) => self.row.context_length,
                (Some(facts), Wire::Ollama(_)) => Some(self.ollama_num_ctx(catalog.ollama_window, facts)),
                (Some(facts), Wire::OpenAi { .. } | Wire::Anthropic { .. }) => self.stated_window(facts),
            },
            images: self.row.images.or(facts.and_then(|facts| facts.images)),
            thinking,
            thinking_levels,
            tools: facts.and_then(|facts| facts.tools),
        }
    }

    /// The window of an OpenAI-compatible or Anthropic row: the row's, else
    /// what its server says (model-facts-from-backend-2026-11-22.md: what the
    /// admin wrote wins).
    fn stated_window(&self, facts: &ModelFacts) -> Option<u64> {
        self.row.context_length.or(facts.context_length)
    }

    /// How a call says whether to think: the row's way, else the one its
    /// server shows, else the family's first.
    fn thinking_wire(&self, facts: Option<&ModelFacts>) -> Option<ThinkingWire> {
        self.row.thinking_wire.or(facts.and_then(|facts| facts.thinking.wire)).or_else(|| self.row.provider.thinking_wires().first().copied())
    }

    /// Whether the server says what a step read before it answers
    /// (Anthropic's `message_start`); the others say it with the reply.
    pub fn says_prompt_first(&self) -> bool {
        matches!(self.server.wire, Wire::Anthropic { .. })
    }

    /// The window an Ollama is asked for (`num_ctx`): the row's
    /// `context_length` when it states one, else the model's own inside
    /// `window` ([`OllamaWindow`]).
    fn ollama_num_ctx(&self, window: OllamaWindow, facts: &ModelFacts) -> u64 {
        if let Some(tokens) = self.row.context_length {
            return tokens;
        }
        facts.context_length.map_or(window.max, |tokens| tokens.clamp(window.min, window.max))
    }

    /// `options` of an Ollama chat: the row's temperature and the window.
    fn ollama_options(&self, window: OllamaWindow, facts: &ModelFacts) -> Value {
        let mut options = json!({ "num_ctx": self.ollama_num_ctx(window, facts) });
        if let Some(temperature) = self.row.temperature {
            options["temperature"] = json!(temperature);
        }
        options
    }

    /// One model step: `messages` (and `tools`) in, the reply out. While
    /// streaming, the pieces go to `sink` as they arrive, and `stop` ends the
    /// reply where it is: closing the stream makes the server stop
    /// generating (PA-194).
    pub async fn chat<P: PullModel>(
        &self,
        catalog: &ModelCatalog<P>,
        messages: Vec<Value>,
        tools: Option<Vec<Value>>,
        stream: bool,
        sink: &mut impl ReplySink,
        stop: impl Future<Output = ()>,
    ) -> Result<AssistantReply, ChatError> {
        tokio::pin!(stop);
        if let Some(field) = self.row.provider.check_call(&self.options).unsupported.first() {
            return Err(ChatError::refused(format!("the {} row cannot take {}", self.row.provider.as_str(), field.as_str())));
        }
        // The server's facts, and the pull of a model it lacks, are under the
        // turn's stop as the reply is: a stopped turn does not wait out a
        // download (open-research-priority-fixes-2026-10-26.md).
        let facts = tokio::select! {
            facts = self.facts(catalog) => facts?,
            _ = &mut stop => return Ok(AssistantReply::default()),
        };
        let (thinking, wire) = self.thinking(catalog, &facts, self.ask);
        let mut call = ChatCall { facts: &facts, messages: &messages, tools: tools.as_deref(), stream, thinking, wire };
        loop {
            let error = match self.send_chat(catalog, &call, sink, &mut stop).await {
                Err(error) if call.thinking != ThinkingMode::Unsent && refusal_names_thinking(&error) => error,
                other => return other,
            };
            call.thinking = match call.thinking {
                // A depth the model does not take: not again on this row, and
                // the row's own or none instead (thinking-levels-all-2026-10-24.md 5).
                ThinkingMode::On(Some(level)) => {
                    if catalog.refuse_level(&self.row.id, level) {
                        tracing::warn!(model = self.row.model, level = level.as_str(), %error, "the model's server refused the thinking depth; it is not sent to this row again");
                    }
                    self.after_refused_level(catalog, level, call.wire)
                }
                // A server that does not take the field: once more without it, and
                // none for this row from now on (chat-features-2026-10-22.md T, decision 10).
                _ => {
                    if catalog.refuse_thinking(&self.row.id) {
                        tracing::warn!(model = self.row.model, %error, "the model's server refused the thinking field; it is not sent to this row again");
                    }
                    ThinkingMode::Unsent
                }
            };
        }
    }

    async fn send_chat<P: PullModel>(
        &self,
        catalog: &ModelCatalog<P>,
        call: &ChatCall<'_>,
        sink: &mut impl ReplySink,
        stop: impl Future<Output = ()>,
    ) -> Result<AssistantReply, ChatError> {
        let model = self.model().map_err(ChatError::refused)?;
        let ChatCall { facts, messages, tools, stream, thinking, wire } = *call;
        tokio::pin!(stop);
        match &self.server.wire {
            Wire::Ollama(ollama) => {
                let num_ctx = self.ollama_num_ctx(catalog.ollama_window, facts);
                // What only the Anthropic side reads stays here.
                let messages: Vec<Value> = messages
                    .iter()
                    .map(|message| {
                        let mut message = message.clone();
                        if let Some(object) = message.as_object_mut() {
                            object.remove(WIRE_BLOCKS);
                        }
                        message
                    })
                    .collect();
                let mut body = json!({
                    "model": model,
                    "messages": messages,
                    "stream": stream,
                    "options": self.ollama_options(catalog.ollama_window, facts),
                });
                if let Some(tools) = tools {
                    body["tools"] = Value::Array(tools.to_vec());
                }
                llm_call::apply_ollama(&self.options, &mut body);
                crate::ollama::apply_thinking(&mut body, thinking);
                let mut retried_missing_model = false;
                let response = loop {
                    // A stream is given up when it goes silent, not at a time for
                    // the whole of it (stream-whole-timeout-2026-12-09.md).
                    let asked = match stream {
                        true => within_idle(self.stream_idle, ollama.chat_stream(&body, None)).await,
                        false => Some(ollama.chat_stream(&body, Some(INFERENCE_REQUEST_TIMEOUT)).await),
                    };
                    let Some(asked) = asked else {
                        return Err(silent_stream("ollama chat failed", self.stream_idle));
                    };
                    match asked {
                        Ok(response) => break response,
                        // A model removed since the `/api/show` above: pulled once more.
                        Err(OllamaError::Missing) if !retried_missing_model => {
                            retried_missing_model = true;
                            catalog.shows.forget(ollama.base_url(), model);
                            tokio::select! {
                                ensured = crate::ollama::ensure_model(ollama, &catalog.shows, &catalog.puller, model) => { ensured?; }
                                _ = &mut stop => return Ok(AssistantReply::default()),
                            }
                        }
                        Err(OllamaError::Refused(status, message)) => return Err(ChatError::of_status(status, format!("ollama chat failed: HTTP {status}: {message}"))),
                        Err(error) => return Err(ChatError::broken(format!("ollama chat failed: {error}"))),
                    }
                };
                read_ollama_reply(response, stream, num_ctx, self.stream_idle, sink, &mut stop).await
            }
            Wire::OpenAi { http, endpoint } => {
                let mut body = oai::build_chat_body(&oai::ChatBody {
                    model,
                    messages,
                    tools,
                    temperature: self.row.temperature,
                    max_tokens: None,
                    stream,
                });
                llm_call::apply_openai(&self.options, &mut body, tools.is_some_and(|tools| !tools.is_empty()));
                oai::apply_thinking(&mut body, thinking, wire);
                let reply = if stream {
                    stream_openai_reply(http, endpoint, model, &body, self.stated_window(facts), &self.drafted, self.stream_idle, sink, &mut stop).await?
                } else {
                    oai::chat_completion(http, endpoint, &body, INFERENCE_REQUEST_TIMEOUT).await?
                };
                Ok(AssistantReply::from_wire(reply, self.stated_window(facts)))
            }
            Wire::Anthropic { http, endpoint } => {
                let mut body = ant::build_chat_body_as(&ant::ChatBody { model, row: &self.row.id, messages, tools, max_tokens: None, stream }, &self.drafted, self.system_messages);
                if self.server.strata {
                    ant::apply_thinking_strata(&mut body, thinking, wire);
                } else {
                    ant::apply_thinking(&mut body, thinking, wire);
                }
                llm_call::apply_anthropic(&self.options, &mut body, tools.is_some_and(|tools| !tools.is_empty()));
                let mut call = ant::MessageCall {
                    // Silence ends a stream, the time of the whole call one that
                    // is not streamed (stream-whole-timeout-2026-12-09.md).
                    idle: stream.then_some(self.stream_idle),
                    timeout: (!stream).then_some(INFERENCE_REQUEST_TIMEOUT),
                    window: self.stated_window(facts),
                    drafted: self.drafted.clone(),
                    ..Default::default()
                };
                if let Some(beta) = ant::beta_of(&body) {
                    call.headers.insert("anthropic-beta", reqwest::header::HeaderValue::from_static(beta));
                }
                let mut reply = ant::send_message(http, endpoint, &body, &call, sink, &mut stop).await.map_err(|error| anthropic_failure(&error, model))?.reply;
                ant::bind_blocks(&mut reply, &body, &self.row.id);
                Ok(AssistantReply::from_wire(reply, self.stated_window(facts)))
            }
        }
    }

    /// One image and a prompt, the model's text back (a chat's image
    /// description, a caption). `mime` `None`: read off the bytes.
    /// A thinking model that left its answer empty gives its thoughts.
    pub async fn describe_image<P: PullModel>(
        &self,
        catalog: &ModelCatalog<P>,
        prompt: &str,
        bytes: &[u8],
        mime: Option<&str>,
        timeout: Duration,
    ) -> Result<String, String> {
        let model = self.model()?;
        let image_b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        match &self.server.wire {
            Wire::Ollama(ollama) => {
                let facts = self.facts(catalog).await?;
                let body = json!({
                    "model": model,
                    "messages": [{ "role": "user", "content": prompt, "images": [image_b64] }],
                    "stream": false,
                    "options": self.ollama_options(catalog.ollama_window, &facts),
                });
                let payload =
                    ollama.chat(&body, timeout).await.map_err(|error| format!("ollama vision request failed: {error}"))?;
                let message = payload.get("message");
                let text = |key: &str| message.and_then(|message| message.get(key)).and_then(Value::as_str).unwrap_or("").trim().to_string();
                let (content, thinking) = (text("content"), text("thinking"));
                if !content.is_empty() {
                    return Ok(content);
                }
                if !thinking.is_empty() {
                    return Ok(thinking);
                }
                Err("ollama vision response contained no caption text".to_string())
            }
            Wire::OpenAi { http, endpoint } => {
                let mime = mime.unwrap_or_else(|| oai::guess_image_mime(&image_b64));
                oai::caption_image(http, endpoint, model, self.row.temperature, prompt, mime, &image_b64, timeout).await
            }
            Wire::Anthropic { http, endpoint } => {
                ant::caption_image(http, endpoint, model, prompt, &image_b64, timeout).await
            }
        }
    }

    /// Ollama: whether `/api/ps` lists the model. llama-server answers
    /// `/health` with 503 while its model loads; a hosted API has no such
    /// route and is taken as loaded, so it is never polled in a loop
    /// (openai-compatible-chat-provider-2026-09-19.md §10-2).
    pub async fn residency(&self) -> Residency {
        let loaded = match &self.server.wire {
            Wire::Ollama(ollama) => {
                ollama
                    .ps(Duration::from_secs(5))
                    .await
                    .is_ok_and(|models| models.iter().any(|name| crate::ollama::same_model(name, &self.row.model)))
            }
            Wire::OpenAi { http, endpoint } => {
                oai::llama_server_health(http, endpoint, Duration::from_secs(3)).await != Some(StatusCode::SERVICE_UNAVAILABLE)
            }
            Wire::Anthropic { .. } => true,
        };
        if loaded {
            Residency::Loaded
        } else {
            Residency::Loading
        }
    }

    /// Let go of the model's memory now (Ollama, `keep_alive: 0`); an
    /// OpenAI-compatible server keeps its model.
    pub async fn unload(&self) {
        match &self.server.wire {
            Wire::Ollama(ollama) => {
                let _ = ollama.unload(&self.row.model, Duration::from_secs(30)).await;
            }
            Wire::OpenAi { .. } | Wire::Anthropic { .. } => {}
        }
    }
}

/// Token accounting from a `/api/chat` reply: the `done` chunk carries
/// `prompt_eval_count` (everything the model read) and `eval_count` (what it
/// wrote). `num_ctx` is the window asked for on this very request, so it is
/// the honest denominator even when the model could hold more.
fn ollama_usage(chunk: &Value, num_ctx: u64) -> Option<ContextUsage> {
    let prompt_tokens = chunk.get("prompt_eval_count").and_then(Value::as_u64)?;
    Some(ContextUsage {
        prompt_tokens,
        completion_tokens: chunk.get("eval_count").and_then(Value::as_u64).unwrap_or(0),
        context_length: Some(num_ctx),
    })
}

/// How an Ollama reply ended: `done_reason` of the whole answer or of the
/// `done` chunk.
fn ollama_finish(payload: &Value) -> Option<FinishReason> {
    payload.get("done_reason").and_then(Value::as_str).and_then(FinishReason::from_wire)
}

/// A tool call of an Ollama message (arguments as an object, or a string of
/// one).
fn ollama_tool_call(value: &Value) -> Option<ToolCall> {
    let object = value.as_object()?;
    let function = object.get("function").and_then(Value::as_object)?;
    let name = function.get("name").and_then(Value::as_str)?.to_string();
    let arguments = match function.get("arguments") {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(Value::String(text)) => serde_json::from_str::<Value>(text).unwrap_or_else(|_| json!({})),
        Some(other) => other.clone(),
        None => json!({}),
    };
    Some(ToolCall {
        id: object
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()),
        name,
        arguments,
    })
}

/// An Ollama `/api/chat` answer, whole or as NDJSON lines, read up to the
/// limits (SD-23).
async fn read_ollama_reply(
    response: reqwest::Response,
    stream: bool,
    num_ctx: u64,
    idle: Duration,
    sink: &mut impl ReplySink,
    stop: impl Future<Output = ()>,
) -> Result<AssistantReply, ChatError> {
    let failed = |error: String| format!("ollama chat failed: {error}");
    let tool_calls_of = |message: Option<&serde_json::Map<String, Value>>| -> Vec<ToolCall> {
        message
            .and_then(|message| message.get("tool_calls"))
            .and_then(Value::as_array)
            .map(|calls| calls.iter().filter_map(ollama_tool_call).collect())
            .unwrap_or_default()
    };
    if !stream {
        let payload = crate::http::read_json_capped(response, crate::http::AI_RESPONSE_MAX_BYTES).await.map_err(failed)?;
        let message = payload.get("message").and_then(Value::as_object);
        let text = |key: &str| message.and_then(|message| message.get(key)).and_then(Value::as_str).unwrap_or("").to_string();
        return Ok(AssistantReply {
            content: text("content"),
            thinking: text("thinking"),
            tool_calls: tool_calls_of(message),
            raw_chunk_count: 1,
            finish: ollama_finish(&payload),
            usage: ollama_usage(&payload, num_ctx),
            wire_blocks: None,
        });
    }
    let mut body = response.bytes_stream();
    let mut buffer = ai_contract::byte_lines::ByteLineBuffer::with_max_line(crate::http::AI_STREAM_LINE_MAX_BYTES);
    let mut received = 0usize;
    let mut reply = AssistantReply::default();
    // Only the count and the last chunk are used; keeping every chunk made a
    // flood of small ones the biggest thing in memory (SD-23).
    let mut last_chunk: Option<Value> = None;
    tokio::pin!(stop);
    while let Some(item) = tokio::select! {
        item = within_idle(idle, body.next()) => item.ok_or_else(|| silent_stream("ollama chat failed", idle))?,
        _ = &mut stop => None,
    } {
        let bytes = item.map_err(|error| error.to_string())?;
        received = received.saturating_add(bytes.len());
        if received > crate::http::AI_STREAM_MAX_BYTES {
            return Err(failed(format!("the stream is longer than {} bytes", crate::http::AI_STREAM_MAX_BYTES)).into());
        }
        for line in buffer.push(&bytes).map_err(|error| failed(error.to_string()))? {
            let Ok(parsed) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            reply.raw_chunk_count += 1;
            let message = parsed.get("message").and_then(Value::as_object);
            if let Some(chunk) = message.and_then(|message| message.get("thinking")).and_then(Value::as_str).filter(|chunk| !chunk.is_empty()) {
                reply.thinking.push_str(chunk);
                sink.thinking(chunk).await;
            }
            if let Some(chunk) = message.and_then(|message| message.get("content")).and_then(Value::as_str).filter(|chunk| !chunk.is_empty()) {
                reply.content.push_str(chunk);
                sink.content(chunk).await;
            }
            reply.tool_calls.extend(tool_calls_of(message));
            if parsed.get("done").and_then(Value::as_bool).unwrap_or(false) {
                reply.usage = ollama_usage(&parsed, num_ctx);
                reply.finish = ollama_finish(&parsed);
                return Ok(reply);
            }
            last_chunk = Some(parsed);
        }
    }
    reply.usage = last_chunk.as_ref().and_then(|last| ollama_usage(last, num_ctx));
    Ok(reply)
}

/// A stream that went `idle` without a byte.
fn silent_stream(what: &str, idle: Duration) -> ChatError {
    let span = match idle < Duration::from_secs(1) {
        true => format!("{} ms", idle.as_millis()),
        false => format!("{} s", idle.as_secs()),
    };
    ChatError::silent(format!("{what}: nothing came for {span}"))
}

/// An Anthropic call's failure, of its kind: a refusal by its status, the
/// silence as silence, the rest broken.
fn anthropic_failure(error: &ant::MessageError, model: &str) -> ChatError {
    let failure = match error {
        ant::MessageError::Refused { status, .. } => failure_of_status(*status),
        ant::MessageError::Silent(_) => ChatFailure::Silent,
        _ => ChatFailure::Broken,
    };
    ChatError { said: error.text(model), failure }
}

/// A streamed `POST /chat/completions`, its deltas to `sink` as they arrive,
/// with drafts of the calls of the tools `drafted` names.
async fn stream_openai_reply(
    http: &reqwest::Client,
    endpoint: &oai::Endpoint,
    model: &str,
    body: &Value,
    context_length: Option<u64>,
    drafted: &Drafted,
    idle: Duration,
    sink: &mut impl ReplySink,
    stop: impl Future<Output = ()>,
) -> Result<oai::ChatReply, ChatError> {
    // No time for the whole call: it cut an answer that was still coming
    // (stream-whole-timeout-2026-12-09.md). Silence ends it, before the head
    // and between the pieces.
    let sent = oai::request(http, reqwest::Method::POST, endpoint, "chat/completions").json(body).send();
    let response = within_idle(idle, sent)
        .await
        .ok_or_else(|| silent_stream(&format!("openai-compatible chat request failed for {model}"), idle))?
        .map_err(|error| format!("openai-compatible chat request failed for {model}: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        let text = within_idle(idle, crate::http::read_error_body(response)).await.unwrap_or_default();
        return Err(ChatError::of_status(status, oai::error_text(status, &text, model)));
    }
    let mut accumulator = oai::StreamAccumulator::drafting(drafted.clone());
    let mut bytes = response.bytes_stream();
    let mut sent_content_len = 0usize;
    tokio::pin!(stop);
    while let Some(item) = tokio::select! {
        item = within_idle(idle, bytes.next()) => item.ok_or_else(|| silent_stream(&format!("openai-compatible chat failed for {model}"), idle))?,
        _ = &mut stop => None,
    } {
        let chunk = item.map_err(|error| format!("openai-compatible chat failed for {model}: {error}"))?;
        for event in accumulator.push(&chunk) {
            match event {
                oai::StreamEvent::Content(text) => {
                    sent_content_len += text.len();
                    sink.content(&text).await;
                }
                oai::StreamEvent::Reasoning(text) => sink.thinking(&text).await,
                oai::StreamEvent::ToolDraft(draft) => sink.tool_draft(&draft).await,
                oai::StreamEvent::PromptRead(prompt_tokens) => {
                    sink.prompt_read(ContextUsage { prompt_tokens, completion_tokens: 0, context_length }).await
                }
                oai::StreamEvent::Done => {}
            }
        }
        if accumulator.is_done() {
            break;
        }
    }
    let reply = accumulator.finish();
    if let Some(error) = reply.error.as_deref() {
        return Err(ChatError::broken(format!("openai-compatible chat failed for {model}: {error}")));
    }
    // `finish` applies a last line the server cut off before its newline
    // without handing the delta back; the streamed answer is the only copy on
    // screen, so it must not lose that tail.
    if let Some(tail) = reply.content.get(sent_content_len..).filter(|tail| !tail.is_empty()) {
        sink.content(tail).await;
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pulls nothing: the stand-in servers have every model.
    struct NoPull;

    impl PullModel for NoPull {
        async fn pull(&self, _: &Ollama, model: &str) -> Result<(), String> {
            Err(format!("{model} would be pulled"))
        }
    }

    fn http() -> LlmHttp {
        LlmHttp { ai: reqwest::Client::new(), external: reqwest::Client::new() }
    }

    /// A row as a caller makes it, from the fields an endpoint row writes:
    /// what `spec` does not say is left unsaid (no temperature, no window),
    /// and the depths offered are kept shallow to deep, as a caller keeps them.
    fn row(spec: Value) -> LlmRow {
        let text = |key: &str| spec.get(key).and_then(Value::as_str).map(str::to_string);
        let parsed = |key: &str| spec.get(key).cloned();
        let (url, model) = (text("url").unwrap(), text("model").unwrap());
        LlmRow {
            id: text("id").unwrap_or_else(|| format!("{url} {model}")),
            provider: LlmProvider::of(&text("service").unwrap()).unwrap(),
            api_key: text("api_key"),
            temperature: text("temperature").and_then(|value| value.trim().parse().ok()),
            context_length: spec.get("context_length").and_then(Value::as_u64),
            images: spec.get("images").and_then(Value::as_bool),
            thinking: parsed("thinking").map(|value| serde_json::from_value(value).unwrap()),
            thinking_level: parsed("thinking_level").map(|value| serde_json::from_value(value).unwrap()),
            thinking_levels: ai_contract::thinking::offered_levels(parsed("thinking_levels").map(|value| serde_json::from_value(value).unwrap()).unwrap_or_default()),
            thinking_wire: parsed("thinking_wire").map(|value| serde_json::from_value(value).unwrap()),
            url,
            model,
        }
    }

    async fn serve(app: axum::Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}")
    }

    /// A stand-in Ollama that keeps the last chat body it was sent.
    async fn ollama_keeping_bodies(show: Value, answer: Value) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
        use axum::routing::post;
        let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = bodies.clone();
        let app = axum::Router::new()
            .route("/api/show", post(move || { let show = show.clone(); async move { axum::Json(show) } }))
            .route(
                "/api/chat",
                post(move |axum::Json(body): axum::Json<Value>| {
                    let (kept, answer) = (kept.clone(), answer.clone());
                    async move {
                        kept.lock().unwrap().push(body);
                        axum::Json(answer)
                    }
                }),
            );
        (serve(app).await, bodies)
    }

    /// Every family's row has its temperature and its window: an Ollama row
    /// sends both, its `context_length` as `num_ctx`; without one, the
    /// model's own length inside the bounds.
    #[tokio::test]
    async fn an_ollama_row_sends_its_temperature_and_window() {
        let show = json!({"model_info": {"llama.context_length": 16384}, "capabilities": ["vision"]});
        let answer = json!({"message": {"content": "hi"}, "done": true, "prompt_eval_count": 10, "eval_count": 2});
        let (url, bodies) = ollama_keeping_bodies(show, answer).await;
        let catalog = ModelCatalog::new(NoPull);

        let stated = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "temperature": "0.7", "context_length": 12000})), &http());
        let reply = stated.chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.content, "hi");
        assert_eq!(reply.usage.unwrap().context_length, Some(12000));
        let body = bodies.lock().unwrap().pop().unwrap();
        assert_eq!(body["options"]["temperature"], json!(0.7));
        assert_eq!(body["options"]["num_ctx"], json!(12000));

        let auto = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "temperature": ""})), &http());
        auto.describe_image(&catalog, "what is it", b"png", None, Duration::from_secs(5)).await.unwrap();
        let body = bodies.lock().unwrap().pop().unwrap();
        assert!(body["options"].get("temperature").is_none(), "{body}");
        assert_eq!(body["options"]["num_ctx"], json!(16384));
        assert_eq!(body["messages"][0]["images"].as_array().map(Vec::len), Some(1));

        let facts = auto.facts(&catalog).await.unwrap();
        assert_eq!(facts, ModelFacts { images: Some(true), context_length: Some(16384), thinking: ThinkingFacts { support: Some(ThinkingSupport::Unsupported), wire: None }, tools: Some(false), efforts: None });
    }

    /// A row's temperature goes to an OpenAI-compatible server the same way,
    /// and a server with no `/props` takes the window its row states.
    #[tokio::test]
    async fn an_openai_row_sends_its_temperature_and_states_its_window() {
        use axum::routing::post;
        let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let kept = bodies.clone();
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            post(move |axum::Json(body): axum::Json<Value>| {
                let kept = kept.clone();
                async move {
                    kept.lock().unwrap().push(body);
                    axum::Json(json!({
                        "choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 7, "completion_tokens": 1},
                    }))
                }
            }),
        );
        let url = format!("{}/v1", serve(app).await);
        let client = LlmClient::new(&row(json!({"service": "openai", "url": url, "model": "m", "temperature": "0.5", "context_length": 128000})), &http());
        let reply = client.chat(&ModelCatalog::new(NoPull), vec![json!({"role": "user", "content": "hi"})], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.content, "ok");
        assert_eq!(reply.usage, Some(ContextUsage { prompt_tokens: 7, completion_tokens: 1, context_length: Some(128000) }));
        assert_eq!(bodies.lock().unwrap()[0]["temperature"], json!(0.5));
    }

    /// An `anthropic` row talks Messages: the key as `x-api-key`, the system
    /// text apart, `max_tokens` set, and the window and the images from the
    /// models route unless the row states its own.
    #[tokio::test]
    async fn an_anthropic_row_speaks_messages() {
        use axum::http::HeaderMap;
        use axum::routing::{get, post};
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(Value, String)>::new()));
        let kept = seen.clone();
        let app = axum::Router::new()
            .route(
                "/v1/messages",
                post(move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
                    let kept = kept.clone();
                    async move {
                        let key = headers.get("x-api-key").and_then(|key| key.to_str().ok()).unwrap_or("").to_string();
                        kept.lock().unwrap().push((body, key));
                        axum::Json(json!({
                            "type": "message", "stop_reason": "end_turn",
                            "content": [{"type": "text", "text": "hello"}],
                            "usage": {"input_tokens": 12, "output_tokens": 3},
                        }))
                    }
                }),
            )
            .route(
                "/v1/models/claude-x",
                get(|| async { axum::Json(json!({"id": "claude-x", "max_input_tokens": 200000, "capabilities": {"image_input": {"supported": true}}})) }),
            );
        let url = serve(app).await;
        let client = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "claude-x", "api_key": "sk-1", "temperature": "0.5"})), &http());
        let catalog = ModelCatalog::new(NoPull);
        let messages = vec![json!({"role": "system", "content": "be brief"}), json!({"role": "user", "content": "hi"})];
        let reply = client.chat(&catalog, messages, None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.content, "hello");
        assert_eq!(reply.usage, Some(ContextUsage { prompt_tokens: 12, completion_tokens: 3, context_length: Some(200000) }));
        let (body, key) = seen.lock().unwrap().pop().unwrap();
        assert_eq!(key, "sk-1");
        assert_eq!(body["system"], "be brief");
        assert_eq!(body["messages"], json!([{"role": "user", "content": [{"type": "text", "text": "hi"}]}]));
        assert!(body.get("temperature").is_none(), "an anthropic row sends no temperature: {body}");
        assert!(body["max_tokens"].as_u64().is_some_and(|tokens| tokens > 0));
        assert_eq!(
            client.facts(&catalog).await,
            Ok(ModelFacts { images: Some(true), context_length: Some(200000), thinking: ThinkingFacts { support: Some(ThinkingSupport::Always), wire: None }, tools: None, efforts: None })
        );
        assert_eq!(client.image_capability(&catalog).await, Ok(true));
        assert_eq!(client.residency().await, Residency::Loaded);
    }

    /// An Anthropic row is sent the system messages joined to its `system`
    /// unless its caller says to send them in their place
    /// (`with_system_messages`): then each goes where it stands, and a
    /// turn-scoped one goes under its beta. Which rows take them is the
    /// row's: the Claude API, of a model that has them, and no other family.
    #[tokio::test]
    async fn an_anthropic_row_is_sent_the_system_messages_as_its_caller_says() {
        use axum::http::HeaderMap;
        use axum::routing::post;
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(Value, Option<String>)>::new()));
        let kept = seen.clone();
        let app = axum::Router::new().route(
            "/v1/messages",
            post(move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
                let kept = kept.clone();
                async move {
                    let beta = headers.get("anthropic-beta").and_then(|beta| beta.to_str().ok()).map(str::to_string);
                    kept.lock().unwrap().push((body, beta));
                    axum::Json(json!({"type": "message", "stop_reason": "end_turn", "content": [{"type": "text", "text": "ok"}], "usage": {"input_tokens": 1, "output_tokens": 1}}))
                }
            }),
        );
        let url = serve(app).await;
        let catalog = ModelCatalog::new(NoPull);
        let row = row(json!({"service": "anthropic", "url": url, "model": "claude-x", "context_length": 1000}));
        let messages = vec![
            json!({"role": "system", "content": "top"}),
            json!({"role": "user", "content": "q"}),
            json!({"role": "system", "content": "now"}),
            json!({"role": "system", "content": "this turn", "clear_at": ant::CLEARED_AT_NEXT_USER}),
        ];
        let send = |client: LlmClient| {
            let (messages, catalog, seen) = (messages.clone(), &catalog, seen.clone());
            async move {
                client.chat(catalog, messages, None, false, &mut (), std::future::pending()).await.unwrap();
                seen.lock().unwrap().pop().unwrap()
            }
        };

        let (body, beta) = send(LlmClient::new(&row, &http())).await;
        assert_eq!((body["system"].as_str(), beta), (Some("top\n\nnow\n\nthis turn"), None));
        assert_eq!(body["messages"], json!([{"role": "user", "content": [{"type": "text", "text": "q"}]}]));

        let (body, beta) = send(LlmClient::new(&row, &http()).with_system_messages(ant::SystemMessages::InPlace)).await;
        assert_eq!((body["system"].as_str(), beta.as_deref()), (Some("top"), Some(ant::CLEAR_AT_BETA)));
        assert_eq!(
            body["messages"],
            json!([
                {"role": "user", "content": [{"type": "text", "text": "q"}]},
                {"role": "system", "content": "now"},
                {"role": "system", "content": "this turn", "clear_at": "next_user_message"},
            ])
        );

        assert!(!row.takes_system_messages(), "a server of its own");
        let on_the_api = |service: &str, model: &str| LlmRow { provider: LlmProvider::of(service).unwrap(), url: "https://api.anthropic.com".into(), model: model.into(), ..row.clone() };
        assert!(on_the_api("anthropic", "claude-opus-5-5").takes_system_messages());
        assert!(!on_the_api("anthropic", "claude-sonnet-5").takes_system_messages());
        assert!(!on_the_api("openai", "claude-opus-5-5").takes_system_messages());
    }

    /// The pieces of a streamed Messages reply reach the sink as they come,
    /// and a refusal is the one line the chat shows.
    #[tokio::test]
    async fn an_anthropic_stream_reaches_the_sink_and_a_refusal_is_one_line() {
        use axum::routing::post;
        let sse = concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"a\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"b\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
        let app = axum::Router::new().route("/v1/messages", post(move || async move { sse }));
        let url = serve(app).await;
        struct Pieces(Vec<String>);
        impl ReplySink for Pieces {
            async fn content(&mut self, text: &str) {
                self.0.push(text.to_string());
            }
            async fn thinking(&mut self, _: &str) {}
            async fn prompt_read(&mut self, usage: ContextUsage) {
                self.0.push(format!("read {} of {:?}", usage.prompt_tokens, usage.context_length));
            }
        }
        let mut pieces = Pieces(Vec::new());
        let client = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "m", "context_length": 1000})), &http());
        assert!(client.says_prompt_first());
        let reply = client.chat(&ModelCatalog::new(NoPull), vec![json!({"role": "user", "content": "x"})], None, true, &mut pieces, std::future::pending()).await.unwrap();
        // What was read reaches the gauge before the answer does
        // (chat-ui-feedback-2026-10-29.md U2).
        assert_eq!(pieces.0, ["read 5 of Some(1000)", "a", "b"]);
        assert_eq!(reply.usage, Some(ContextUsage { prompt_tokens: 5, completion_tokens: 2, context_length: Some(1000) }));

        let refusing = axum::Router::new().route(
            "/v1/messages",
            post(|| async { (axum::http::StatusCode::UNAUTHORIZED, r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#) }),
        );
        let client = LlmClient::new(&row(json!({"service": "anthropic", "url": serve(refusing).await, "model": "m"})), &http());
        let error = client.chat(&ModelCatalog::new(NoPull), vec![json!({"role": "user", "content": "x"})], None, true, &mut (), std::future::pending()).await.unwrap_err();
        assert!(error.contains("HTTP 401") && error.contains("invalid x-api-key"), "{error}");
    }

    /// A client drafts the tools its caller names, on both families that
    /// stream a call's arguments (and asks Anthropic's to stream them); one
    /// that names none drafts none, whatever its tools are called.
    #[tokio::test]
    async fn a_client_drafts_the_tools_its_caller_names() {
        use axum::routing::post;
        struct Drafts(Vec<String>);
        impl ReplySink for Drafts {
            async fn content(&mut self, _: &str) {}
            async fn thinking(&mut self, _: &str) {}
            async fn tool_draft(&mut self, draft: &crate::tool_draft::ToolDraft) {
                self.0.push(draft.tool.clone());
            }
        }
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let kept = sent.clone();
        let call = |index: u64, name: &str| {
            format!(
                "data: {}\n\ndata: {}\n\n",
                json!({"type": "content_block_start", "index": index, "content_block": {"type": "tool_use", "id": format!("t{index}"), "name": name}}),
                json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": "{\"content\":\"a\"}"}})
            )
        };
        let anthropic = format!("{}{}data: {{\"type\":\"message_stop\"}}\n\n", call(0, "save_note"), call(1, "write_file"));
        let openai = ["save_note", "write_file"]
            .iter()
            .enumerate()
            .map(|(index, name)| format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": {"tool_calls": [{"index": index, "id": format!("c{index}"), "function": {"name": name, "arguments": "{\"content\":\"a\"}"}}]}}]})))
            .collect::<String>()
            + "data: [DONE]\n\n";
        let app = axum::Router::new()
            .route(
                "/v1/messages",
                post(move |axum::Json(body): axum::Json<Value>| {
                    let (kept, anthropic) = (kept.clone(), anthropic.clone());
                    async move {
                        kept.lock().unwrap().push(body);
                        anthropic
                    }
                }),
            )
            .route("/v1/chat/completions", post(move || { let openai = openai.clone(); async move { openai } }));
        let url = serve(app).await;
        let tools = || Some(vec![json!({"type": "function", "function": {"name": "save_note", "parameters": {"type": "object"}}}), json!({"type": "function", "function": {"name": "write_file", "parameters": {"type": "object"}}})]);
        let catalog = ModelCatalog::new(NoPull);
        for spec in [json!({"service": "anthropic", "url": url, "model": "m", "context_length": 1000}), json!({"service": "openai", "url": format!("{url}/v1"), "model": "m", "context_length": 1000})] {
            let family = spec["service"].clone();
            let drafts = |client: LlmClient| {
                let (catalog, tools) = (&catalog, tools());
                async move {
                    let mut drafts = Drafts(Vec::new());
                    client.chat(catalog, vec![json!({"role": "user", "content": "x"})], tools, true, &mut drafts, std::future::pending()).await.unwrap();
                    drafts.0
                }
            };
            let named = LlmClient::new(&row(spec.clone()), &http()).with_drafted(Drafted::of(["save_note"]));
            assert_eq!(drafts(named).await, ["save_note"], "{family}");
            assert!(drafts(LlmClient::new(&row(spec), &http())).await.is_empty(), "{family}: no set, no draft");
        }
        let bodies = sent.lock().unwrap();
        let eager = |body: &Value| body["tools"].as_array().unwrap().iter().filter(|tool| tool.get("eager_input_streaming").is_some()).map(|tool| tool["name"].clone()).collect::<Vec<_>>();
        assert_eq!((eager(&bodies[0]), eager(&bodies[1])), (vec![json!("save_note")], Vec::<Value>::new()), "the named set is asked to stream, the unnamed client's none");
    }

    /// What each server says of a model's thinking (chat-features-2026-10-22.md
    /// T, decision 3): Ollama's `thinking` capability, a llama-server's
    /// template taking `enable_thinking` (then told through the template),
    /// nothing from a server with no `/props`; and the round's read does not
    /// pull a missing model.
    #[tokio::test]
    async fn the_servers_say_whether_a_model_thinks() {
        use axum::routing::{get, post};
        let catalog = ModelCatalog::new(NoPull);
        let (url, _) = ollama_keeping_bodies(json!({"capabilities": ["completion", "thinking"]}), json!({})).await;
        let ollama = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m"})), &http());
        assert_eq!(ollama.facts(&catalog).await.unwrap().thinking, ThinkingFacts { support: Some(ThinkingSupport::Toggle), wire: None });

        let template = |text: &'static str| axum::Router::new().route("/props", get(move || async move { axum::Json(json!({"chat_template": text, "default_generation_settings": {}})) }));
        let llama = format!("{}/v1", serve(template("{%- set enable_thinking = enable_thinking | default(false) -%}")).await);
        let llama = LlmClient::new(&row(json!({"service": "openai", "url": llama, "model": "q"})), &http());
        assert_eq!(llama.facts(&catalog).await.unwrap().thinking, ThinkingFacts { support: Some(ThinkingSupport::Toggle), wire: Some(ThinkingWire::ChatTemplateKwargs) });
        let plain = format!("{}/v1", serve(template("{{ messages }}")).await);
        let plain = LlmClient::new(&row(json!({"service": "openai", "url": plain, "model": "q"})), &http());
        assert_eq!(plain.facts(&catalog).await.unwrap().thinking.support, Some(ThinkingSupport::Unsupported));
        let hosted = LlmClient::new(&row(json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "gpt-x"})), &http());
        assert_eq!(hosted.facts(&catalog).await.unwrap().thinking, ThinkingFacts::default());

        let missing = axum::Router::new().route("/api/show", post(|| async { (axum::http::StatusCode::NOT_FOUND, r#"{"error":"model 'm' not found"}"#) }));
        let missing = LlmClient::new(&row(json!({"service": "ollama", "url": serve(missing).await, "model": "m"})), &http());
        assert!(missing.facts_without_pull(&catalog).await.is_err());
        let error = missing.facts(&catalog).await.unwrap_err();
        assert!(error.contains("would be pulled"), "{error}");
    }

    /// What the admin wrote in the row's `images` wins; a row that says
    /// nothing leaves it to the server, and no when neither says
    /// (model-facts-from-backend-2026-11-22.md).
    #[tokio::test]
    async fn whether_a_model_takes_images_is_the_row_then_the_server() {
        let (url, _) = ollama_keeping_bodies(json!({"capabilities": ["completion"]}), json!({})).await;
        let catalog = ModelCatalog::new(NoPull);
        let told = |spec: Value| LlmClient::new(&row(spec), &http());
        // Ollama says text only: the row's word wins, and the server's stands without it.
        let ollama = told(json!({"service": "ollama", "url": url, "model": "m", "images": true}));
        assert_eq!(ollama.image_capability(&catalog).await, Ok(true));
        let unstated = told(json!({"service": "ollama", "url": url, "model": "m", "id": "unstated"}));
        assert_eq!(unstated.image_capability(&catalog).await, Ok(false));
        // A server with no `/props` (nothing listens there): the row decides.
        let hosted = |images: Option<bool>| {
            let row = LlmRow { images, ..row(json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "gpt-x", "id": "r"})) };
            LlmClient::new(&row, &http())
        };
        assert_eq!(hosted(Some(true)).image_capability(&catalog).await, Ok(true));
        assert_eq!(hosted(Some(false)).image_capability(&catalog).await, Ok(false));
        assert_eq!(hosted(None).image_capability(&catalog).await, Ok(false));
    }

    /// What a row offers is read field by field by one rule
    /// (chat-product-split-2026-11-07.md R5): images, thinking and the window
    /// the row's before the server's (model-facts-from-backend-2026-11-22.md),
    /// tools the server's alone, and the depths those a call can carry. A
    /// server not heard leaves each to the row.
    #[test]
    fn what_a_row_offers_is_read_field_by_field() {
        use ThinkingLevel::{High, Low};
        use ThinkingSupport::{Toggle, Unsupported};
        let catalog = ModelCatalog::new(NoPull);
        let client = |spec: Value| LlmClient::new(&row(spec), &http());
        let said = |images: Option<bool>, tokens: Option<u64>, support: Option<ThinkingSupport>, wire: Option<ThinkingWire>, tools: Option<bool>| ModelFacts {
            images,
            context_length: tokens,
            thinking: ThinkingFacts { support, wire },
            tools,
            efforts: None,
        };
        let nothing = said(None, None, None, None, None);

        // Images: the row's, then the server's.
        let ollama = client(json!({"service": "ollama", "url": "http://127.0.0.1:9", "model": "m", "images": true}));
        assert_eq!(ollama.abilities_of(Some(&said(Some(false), None, None, None, None)), &catalog).images, Some(true));
        let unstated = client(json!({"service": "ollama", "url": "http://127.0.0.1:9", "model": "m", "id": "unstated"}));
        assert_eq!(unstated.abilities_of(Some(&said(Some(false), None, None, None, None)), &catalog).images, Some(false));
        assert_eq!(ollama.abilities_of(Some(&nothing), &catalog).images, Some(true));
        assert_eq!(ollama.abilities_of(None, &catalog).images, Some(true), "not heard: the row's");
        let silent = client(json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "gpt-x"}));
        assert_eq!(silent.abilities_of(Some(&nothing), &catalog), Abilities::default(), "neither says: nothing is known");

        // Thinking: the row's, then the server's.
        let plain = client(json!({"service": "ollama", "url": "http://127.0.0.1:9", "model": "m", "thinking": "none"}));
        assert_eq!(plain.abilities_of(Some(&said(None, None, Some(Toggle), None, None)), &catalog).thinking, Some(Unsupported));
        assert_eq!(ollama.abilities_of(Some(&said(None, None, Some(Toggle), None, None)), &catalog).thinking, Some(Toggle));
        assert_eq!(ollama.abilities_of(None, &catalog).thinking, None);

        // The window: an Ollama's num_ctx, the model's own inside the bounds or the row's.
        assert_eq!(ollama.abilities_of(Some(&said(None, Some(16384), None, None, None)), &catalog).window, Some(16384));
        assert_eq!(ollama.abilities_of(Some(&said(None, Some(131072), None, None, None)), &catalog).window, Some(32768));
        assert_eq!(ollama.abilities_of(Some(&nothing), &catalog).window, Some(32768), "the ceiling, as a call asks for it");
        assert_eq!(ollama.abilities_of(None, &catalog).window, None, "not heard, and the row states none");
        let stated = client(json!({"service": "ollama", "url": "http://127.0.0.1:9", "model": "m", "context_length": 4096}));
        assert_eq!(stated.abilities_of(Some(&said(None, Some(131072), None, None, None)), &catalog).window, Some(4096));
        assert_eq!(stated.abilities_of(None, &catalog).window, Some(4096));
        // Another family: the row's, else what its server says.
        let llama = client(json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "q", "context_length": 1000}));
        assert_eq!(llama.abilities_of(Some(&said(None, Some(8192), None, None, None)), &catalog).window, Some(1000));
        assert_eq!(llama.abilities_of(None, &catalog).window, Some(1000));
        let unstated = client(json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "q", "id": "unstated"}));
        assert_eq!(unstated.abilities_of(Some(&said(None, Some(8192), None, None, None)), &catalog).window, Some(8192));

        // Tools: the server's alone.
        assert_eq!(ollama.abilities_of(Some(&said(None, None, None, None, Some(true))), &catalog).tools, Some(true));
        assert_eq!(ollama.abilities_of(Some(&said(None, None, None, None, Some(false))), &catalog).tools, Some(false));
        assert_eq!(ollama.abilities_of(None, &catalog).tools, None);

        // The depths: offered where the model thinks and the call can carry them.
        let offering = |service: &str, url: &str, thinking: Option<&str>| {
            let mut spec = json!({"service": service, "url": url, "model": "m", "id": format!("{service}-{thinking:?}"), "thinking_levels": ["low", "high"]});
            if let Some(thinking) = thinking {
                spec["thinking"] = json!(thinking);
            }
            client(spec)
        };
        let toggled = offering("ollama", "http://127.0.0.1:9", Some("toggle"));
        assert_eq!(toggled.abilities_of(None, &catalog).thinking_levels, [Low, High]);
        let auto = offering("ollama", "http://127.0.0.1:9", None);
        assert!(auto.abilities_of(None, &catalog).thinking_levels.is_empty(), "not known to think");
        assert_eq!(auto.abilities_of(Some(&said(None, None, Some(Toggle), None, None)), &catalog).thinking_levels, [Low, High]);
        assert!(auto.abilities_of(Some(&said(None, None, Some(Unsupported), None, None)), &catalog).thinking_levels.is_empty());
        let llama = offering("openai", "http://127.0.0.1:9/v1", Some("toggle"));
        assert_eq!(llama.abilities_of(Some(&nothing), &catalog).thinking_levels, [Low, High], "reasoning_effort carries a depth");
        let template = said(None, None, Some(Toggle), Some(ThinkingWire::ChatTemplateKwargs), None);
        assert!(llama.abilities_of(Some(&template), &catalog).thinking_levels.is_empty(), "a template's switch carries none");
        catalog.refuse_level(&toggled.row().id, High);
        assert_eq!(toggled.abilities_of(None, &catalog).thinking_levels, [Low], "less what the server refused");
        // A server that lists the depths it takes offers its distinct ones where the row offers none
        // (sskrc/ai-router#20); a row's own win.
        let listed = crate::model_list::facts_of(&json!({"id": "m", "reasoning_efforts": ["none", "minimal", "low", "medium", "high", "xhigh"], "reasoning_effort_aliases": {"minimal": "low", "high": "xhigh"}})).efforts;
        let lists = ModelFacts { thinking: ThinkingFacts { support: Some(Toggle), wire: Some(ThinkingWire::ReasoningEffort) }, efforts: listed, ..nothing };
        let unoffered = client(json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "m", "id": "listed"}));
        assert_eq!(unoffered.abilities_of(Some(&lists), &catalog).thinking_levels, [Low, ThinkingLevel::Medium, ThinkingLevel::Xhigh]);
        assert_eq!(unoffered.abilities_of(Some(&lists), &catalog).thinking, Some(Toggle));
        assert_eq!(llama.abilities_of(Some(&lists), &catalog).thinking_levels, [Low, High], "the row's own win");
        catalog.refuse_thinking(&toggled.row().id);
        assert!(toggled.abilities_of(None, &catalog).thinking_levels.is_empty(), "the field is not sent at all");
        assert_eq!(toggled.abilities_of(None, &catalog).thinking, Some(Toggle), "the model still thinks");
    }

    /// A llama-server in router mode answers `/props` asked of no model with a
    /// window of 0: no window, so the row's stands (it used to be the window,
    /// and a step's usage was counted against 0 tokens).
    #[tokio::test]
    async fn a_zero_window_from_props_is_none() {
        use axum::routing::get;
        let props = json!({"default_generation_settings": {"n_ctx": 0}, "modalities": {"vision": false}});
        let app = axum::Router::new().route("/props", get(move || { let props = props.clone(); async move { axum::Json(props) } }));
        let url = format!("{}/v1", serve(app).await);
        let catalog = ModelCatalog::new(NoPull);
        let stated = LlmClient::new(&row(json!({"service": "openai", "url": url, "model": "q", "context_length": 4096})), &http());
        assert_eq!(stated.window(&catalog).await, Some(4096));
        let unstated = LlmClient::new(&row(json!({"service": "openai", "url": url, "model": "q", "id": "unstated"})), &http());
        assert_eq!(unstated.window(&catalog).await, None);
        assert_eq!(unstated.abilities(&catalog).await.unwrap().window, None);
    }

    /// What a server said of a row holds for the row while its server, key
    /// and model stay; another window, images, temperature or way of thinking
    /// is read afresh over it, and a temperature that is no number does not
    /// stop it holding.
    #[test]
    fn a_servers_word_holds_while_what_it_was_asked_of_stays() {
        let asked = row(json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "q", "id": "r", "context_length": 1000, "api_key": "k"}));
        let unlike = |change: fn(&mut LlmRow)| {
            let mut now = asked.clone();
            change(&mut now);
            !asked.same_facts_as(&now)
        };
        assert!(asked.same_facts_as(&asked.clone()));
        assert!(!unlike(|row| row.temperature = Some(f64::NAN)));
        assert!(!unlike(|row| row.thinking = Some(ThinkingSupport::Toggle)));
        assert!(!unlike(|row| row.images = Some(true)));
        assert!(unlike(|row| row.model = "other".into()));
        assert!(unlike(|row| row.url = "http://127.0.0.1:10/v1".into()));
        assert!(unlike(|row| row.api_key = Some("other".into())));
        assert!(!unlike(|row| row.context_length = Some(2000)));
        assert!(unlike(|row| row.provider = LlmProvider::Anthropic));
    }

    /// Each family's server, asked as the liveness round asks it: what it
    /// says of the window, images, thinking and tools comes back by the
    /// rule, nothing is pulled and no model is loaded, and a model the
    /// Ollama lacks is an error.
    #[tokio::test]
    async fn a_rows_server_says_what_it_offers_without_a_model_loaded() {
        use std::sync::{Arc, Mutex};
        /// A server that answers `answers` by path and notes every request.
        async fn noting(answers: Vec<(&'static str, Value)>) -> (String, Arc<Mutex<Vec<String>>>) {
            let asked = Arc::new(Mutex::new(Vec::new()));
            let noted = asked.clone();
            let app = axum::Router::new().fallback(move |method: axum::http::Method, uri: axum::http::Uri| {
                let (noted, answers) = (noted.clone(), answers.clone());
                async move {
                    noted.lock().unwrap().push(format!("{method} {}", uri.path()));
                    match answers.iter().find(|(path, _)| *path == uri.path()) {
                        Some((_, answer)) => (axum::http::StatusCode::OK, axum::Json(answer.clone())),
                        None => (axum::http::StatusCode::NOT_FOUND, axum::Json(json!({"error": "model 'm' not found"}))),
                    }
                }
            });
            (serve(app).await, asked)
        }
        let catalog = ModelCatalog::new(NoPull);
        let client = |spec: Value| LlmClient::new(&row(spec), &http());

        let show = json!({"model_info": {"llama.context_length": 16384}, "capabilities": ["completion", "tools", "vision"]});
        let (url, asked) = noting(vec![("/api/show", show)]).await;
        let ollama = client(json!({"service": "ollama", "url": url, "model": "m"}));
        let offered = ollama.abilities(&catalog).await.unwrap();
        assert_eq!(offered, Abilities { window: Some(16384), images: Some(true), thinking: Some(ThinkingSupport::Unsupported), thinking_levels: Vec::new(), tools: Some(true) });
        let stated = client(json!({"service": "ollama", "url": url, "model": "m", "id": "stated", "images": false}));
        assert_eq!(stated.abilities(&catalog).await.unwrap().images, Some(false), "the row's word wins");
        let (lacking, lacking_asked) = noting(Vec::new()).await;
        assert!(client(json!({"service": "ollama", "url": lacking, "model": "m"})).abilities(&catalog).await.is_err());
        assert_eq!(*asked.lock().unwrap(), ["POST /api/show"]);
        assert_eq!(*lacking_asked.lock().unwrap(), ["POST /api/show"], "the missing model is not pulled");

        let props = json!({
            "default_generation_settings": {"n_ctx": 8192},
            "modalities": {"vision": false},
            "chat_template": "{%- if enable_thinking -%}",
            "chat_template_caps": {"supports_tools": true, "supports_tool_calls": true},
        });
        let (llama, llama_asked) = noting(vec![("/props", props)]).await;
        let llama_url = format!("{llama}/v1");
        let offered = client(json!({"service": "openai", "url": llama_url, "model": "q"})).abilities(&catalog).await.unwrap();
        assert_eq!(offered, Abilities { window: Some(8192), images: Some(false), thinking: Some(ThinkingSupport::Toggle), thinking_levels: Vec::new(), tools: Some(true) });
        let stated = client(json!({"service": "openai", "url": llama_url, "model": "q", "id": "stated", "context_length": 1000, "images": true})).abilities(&catalog).await.unwrap();
        assert_eq!((stated.window, stated.images), (Some(1000), Some(true)), "the row's word wins");
        let mut llama_asked = llama_asked.lock().unwrap().clone();
        llama_asked.sort();
        assert_eq!(llama_asked, ["GET /props", "GET /v1/models"], "a server with no list is still read by its `/props`");

        let info = json!({"id": "claude-x", "max_input_tokens": 200000, "capabilities": {"image_input": {"supported": true}}});
        let (anthropic, anthropic_asked) = noting(vec![("/v1/models/claude-x", info)]).await;
        let own = client(json!({"service": "anthropic", "url": anthropic, "model": "claude-x"})).abilities(&catalog).await.unwrap();
        assert_eq!(own, Abilities { window: Some(200000), images: Some(true), thinking: Some(ThinkingSupport::Always), thinking_levels: Vec::new(), tools: None });
        let stated = client(json!({"service": "anthropic", "url": anthropic, "model": "claude-x", "id": "stated", "context_length": 1000}));
        assert_eq!(stated.abilities(&catalog).await.unwrap().window, Some(1000), "the row before the model");
        assert!(anthropic_asked.lock().unwrap().iter().all(|asked| asked == "GET /v1/models/claude-x"));

        let hosted = client(json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "gpt-x", "context_length": 4096}));
        assert_eq!(hosted.abilities(&catalog).await.unwrap(), Abilities { window: Some(4096), ..Abilities::default() }, "a server that says nothing");

        // Strata says its model's window and images in its list, as llama.cpp names them, and that comes
        // before what its models route says (sskrc/ai-router#5).
        let list = json!({"data": [{"id": "qwen3.8-flash-next-iq3_xxs", "type": "model", "meta": {"n_ctx": 32768}, "architecture": {"input_modalities": ["text", "image"]}}]});
        let info = json!({"id": "qwen3.8-flash-next-iq3_xxs", "max_input_tokens": 262144, "capabilities": {"image_input": {"supported": false}}});
        let (strata, strata_asked) = noting(vec![("/v1/models", list), ("/v1/models/qwen3.8-flash-next-iq3_xxs", info)]).await;
        let own = client(json!({"service": "strata", "url": strata, "model": "qwen3.8-flash-next-iq3_xxs"})).abilities(&catalog).await.unwrap();
        assert_eq!((own.window, own.images, own.thinking), (Some(32768), Some(true), Some(ThinkingSupport::Toggle)));
        let mut strata_asked = strata_asked.lock().unwrap().clone();
        strata_asked.sort();
        assert_eq!(strata_asked, ["GET /v1/models", "GET /v1/models/qwen3.8-flash-next-iq3_xxs"]);
        // A Strata whose list says nothing of it: its models route.
        let (bare, _) = noting(vec![("/v1/models", json!({"data": [{"id": "m"}]})), ("/v1/models/m", json!({"id": "m", "max_input_tokens": 8192}))]).await;
        let bare = client(json!({"service": "strata", "url": bare, "model": "m"})).abilities(&catalog).await.unwrap();
        assert_eq!(bare.window, Some(8192));
        let anthropic_list = anthropic_asked.lock().unwrap().iter().any(|asked| asked == "GET /v1/models");
        assert!(!anthropic_list, "Anthropic's own models route says it: its list is not read");
    }

    /// The pieces of a streamed Ollama reply reach the sink as they come.
    #[tokio::test]
    async fn a_streamed_reply_reaches_the_sink() {
        use axum::routing::post;
        let lines = concat!(
            "{\"message\":{\"thinking\":\"hm\"},\"done\":false}\n",
            "{\"message\":{\"content\":\"a\"},\"done\":false}\n",
            "{\"message\":{\"content\":\"b\",\"tool_calls\":[{\"function\":{\"name\":\"t\",\"arguments\":{\"x\":1}}}]},\"done\":false}\n",
            "{\"done\":true,\"prompt_eval_count\":5,\"eval_count\":2}\n",
        );
        let app = axum::Router::new()
            .route("/api/show", post(|| async { axum::Json(json!({"model_info": {}})) }))
            .route("/api/chat", post(move || async move { lines }));
        let url = serve(app).await;
        struct Pieces(Vec<String>);
        impl ReplySink for Pieces {
            async fn content(&mut self, text: &str) {
                self.0.push(format!("c:{text}"));
            }
            async fn thinking(&mut self, text: &str) {
                self.0.push(format!("t:{text}"));
            }
        }
        let mut pieces = Pieces(Vec::new());
        let client = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m"})), &http());
        let reply = client.chat(&ModelCatalog::new(NoPull), vec![], None, true, &mut pieces, std::future::pending()).await.unwrap();
        assert_eq!(pieces.0, ["t:hm", "c:a", "c:b"]);
        assert_eq!(reply.content, "ab");
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].arguments, json!({"x": 1}));
        assert_eq!(reply.raw_chunk_count, 4);
        // No context_length on the row: the ceiling, since the model says nothing.
        assert_eq!(reply.usage.unwrap().context_length, Some(32768));
    }

    /// SD-23: an Ollama that never ends a line, never ends the stream, or
    /// never ends a body is cut off with an error at the limit.
    /// A streamed answer that goes on coming is not cut however long it takes
    /// in all; one that goes silent is given up, as silence; a refusal of the
    /// request and a server's failure are told apart. Each family of wire
    /// (stream-whole-timeout-2026-12-09.md: a limit on the whole call cut a
    /// page of HTML at ten minutes).
    #[tokio::test]
    async fn a_stream_is_given_up_by_its_silence_not_by_its_length() {
        use axum::routing::post;
        use futures::StreamExt as _;
        type Piece = Result<bytes::Bytes, std::convert::Infallible>;
        const IDLE: Duration = Duration::from_millis(300);
        // Each family's pieces of "0 1 2 … 11", and its end.
        fn pieces(family: &str) -> (Vec<String>, String) {
            let words: Vec<String> = (0..12).map(|i| format!("{i} ")).collect();
            match family {
                "openai" => (words.iter().map(|word| format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": {"content": word}}]}))).collect(), "data: [DONE]\n\n".to_string()),
                "ollama" => (words.iter().map(|word| format!("{}\n", json!({"message": {"content": word}, "done": false}))).collect(), format!("{}\n", json!({"message": {"content": ""}, "done": true}))),
                _ => (
                    std::iter::once(format!("data: {}\n\n", json!({"type": "message_start", "message": {"usage": {"input_tokens": 1}}})))
                        .chain(words.iter().map(|word| format!("data: {}\n\n", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": word}}))))
                        .collect(),
                    format!("data: {}\n\ndata: {}\n\n", json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 12}}), json!({"type": "message_stop"})),
                ),
            }
        }
        // `mode`: "slow" (a piece every 100 ms, 1.2 s in all, four times the
        // limit), "hung" (the first piece, then nothing), or a status.
        fn answer(family: &'static str, mode: &'static str) -> axum::response::Response {
            let (pieces, end) = pieces(family);
            let body = match mode {
                "slow" => axum::body::Body::from_stream(
                    futures::stream::iter(pieces)
                        .then(|piece| async move {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            Ok::<_, std::convert::Infallible>(bytes::Bytes::from(piece))
                        })
                        .chain(futures::stream::once(async move { Ok(bytes::Bytes::from(end)) })),
                ),
                "hung" => axum::body::Body::from_stream(futures::stream::once(async move { Piece::Ok(bytes::Bytes::from(pieces[0].clone())) }).chain(futures::stream::pending())),
                status => return axum::response::Response::builder().status(status.parse::<u16>().unwrap()).body(axum::body::Body::from("{\"error\": {\"message\": \"no\"}}")).unwrap(),
            };
            axum::response::Response::builder().header("content-type", "text/event-stream").body(body).unwrap()
        }
        async fn chat(family: &'static str, mode: &'static str) -> Result<AssistantReply, ChatError> {
            let app = axum::Router::new()
                .route("/api/show", post(|| async { axum::Json(json!({"model_info": {}})) }))
                .route("/api/chat", post(move || async move { answer("ollama", mode) }))
                .route("/v1/chat/completions", post(move || async move { answer("openai", mode) }))
                .route("/v1/messages", post(move || async move { answer("anthropic", mode) }));
            let url = serve(app).await;
            let url = if family == "openai" { format!("{url}/v1") } else { url };
            let client = LlmClient::new(&row(json!({"service": family, "url": url, "model": "m", "context_length": 1000})), &http()).with_stream_idle(IDLE);
            client.chat(&ModelCatalog::new(NoPull), vec![json!({"role": "user", "content": "x"})], None, true, &mut (), std::future::pending()).await
        }
        for family in ["openai", "ollama", "anthropic"] {
            let started = Instant::now();
            let reply = chat(family, "slow").await.unwrap_or_else(|error| panic!("{family}: {error}"));
            assert_eq!(reply.content.split_whitespace().count(), 12, "{family}: the whole answer, {:?} in all", started.elapsed());
            assert!(started.elapsed() > IDLE * 3, "{family}: longer than the limit in all");

            let error = chat(family, "hung").await.unwrap_err();
            assert_eq!(error.failure, ChatFailure::Silent, "{family}: {error}");
            assert!(error.contains("nothing came for 300 ms"), "{family}: {error}");

            assert_eq!(chat(family, "400").await.unwrap_err().failure, ChatFailure::Refused, "{family}: the request is refused again");
            assert_eq!(chat(family, "500").await.unwrap_err().failure, ChatFailure::Broken, "{family}: may pass asked again");
            assert_eq!(chat(family, "429").await.unwrap_err().failure, ChatFailure::Broken, "{family}: the rate, not the request");
        }
    }

    #[tokio::test]
    async fn an_endless_ollama_reply_is_cut_off_with_an_error() {
        use axum::routing::post;
        async fn endless(status: u16, piece: &'static str) -> String {
            let app = axum::Router::new()
                .route("/api/show", post(|| async { axum::Json(json!({"model_info": {}})) }))
                .route(
                    "/api/chat",
                    post(move || async move {
                        let chunks = futures::stream::repeat_with(move || Ok::<_, std::convert::Infallible>(bytes::Bytes::from(piece.repeat(1024))));
                        axum::response::Response::builder().status(status).body(axum::body::Body::from_stream(chunks)).unwrap()
                    }),
                );
            serve(app).await
        }
        async fn chat(url: String, stream: bool) -> Result<AssistantReply, ChatError> {
            let client = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m"})), &http());
            client.chat(&ModelCatalog::new(NoPull), vec![], None, stream, &mut (), std::future::pending()).await
        }
        let error = chat(endless(200, "x").await, true).await.unwrap_err();
        assert!(error.contains("longer than"), "{error}");
        let lines = "{\"message\":{\"content\":\"a\"},\"done\":false}\n";
        let error = chat(endless(200, lines).await, true).await.unwrap_err();
        assert!(error.contains("longer than"), "{error}");
        let error = chat(endless(200, " ").await, false).await.unwrap_err();
        assert!(error.contains("larger than"), "{error}");
        let error = chat(endless(500, "e").await, true).await.unwrap_err();
        assert!(error.contains("HTTP 500"), "{error}");
        assert!(error.len() < 200_000, "{}", error.len());
    }

    /// A model removed between `/api/show` and the chat is pulled once more,
    /// not answered from the minute-old show.
    #[tokio::test]
    async fn a_model_gone_since_the_show_is_pulled_again() {
        use axum::routing::post;
        let chats = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = chats.clone();
        let app = axum::Router::new()
            .route("/api/show", post(|| async { axum::Json(json!({"model_info": {}})) }))
            .route(
                "/api/chat",
                post(move || {
                    let counted = counted.clone();
                    async move {
                        if counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                            (axum::http::StatusCode::NOT_FOUND, r#"{"error":"model 'm' not found"}"#.to_string())
                        } else {
                            (axum::http::StatusCode::OK, r#"{"message":{"content":"back"},"done":true}"#.to_string())
                        }
                    }
                }),
            );
        let url = serve(app).await;
        let client = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m"})), &http());
        let reply = client.chat(&ModelCatalog::new(NoPull), vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.content, "back");
        assert_eq!(chats.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    /// Without a window on the row, an Ollama is asked for the model's own,
    /// inside the bounds (defaults 8192..32768, or the caller's), and for the
    /// ceiling when the model does not say; a stated window is asked for as
    /// it is.
    #[test]
    fn an_ollama_window_follows_the_row_then_the_model() {
        let auto = LlmClient::new(&row(json!({"service": "ollama", "url": "http://127.0.0.1:9", "model": "m"})), &http());
        let facts = |tokens: Option<u64>| ModelFacts { images: None, context_length: tokens, thinking: ThinkingFacts::default(), tools: None, efforts: None };
        let bounds = OllamaWindow::default();
        assert_eq!(auto.ollama_num_ctx(bounds, &facts(Some(16384))), 16384);
        assert_eq!(auto.ollama_num_ctx(bounds, &facts(Some(4096))), 8192);
        assert_eq!(auto.ollama_num_ctx(bounds, &facts(Some(131072))), 32768);
        assert_eq!(auto.ollama_num_ctx(bounds, &facts(None)), 32768);
        let stated = LlmClient::new(&row(json!({"service": "ollama", "url": "http://127.0.0.1:9", "model": "m", "context_length": 4096})), &http());
        assert_eq!(stated.ollama_num_ctx(bounds, &facts(Some(131072))), 4096);
        // The caller's bounds; a ceiling below the floor is the floor.
        assert_eq!(auto.ollama_num_ctx(OllamaWindow::new(2048, 65536), &facts(Some(4096))), 4096);
        assert_eq!(auto.ollama_num_ctx(OllamaWindow::new(2048, 65536), &facts(None)), 65536);
        assert_eq!(OllamaWindow::new(16384, 4096), OllamaWindow::new(16384, 16384));
    }

    /// The catalog's window is the one every Ollama call of a row asks for.
    #[tokio::test]
    async fn an_ollama_is_asked_for_the_catalogs_window() {
        let (url, bodies) = ollama_keeping_bodies(json!({"model_info": {"llama.context_length": 4096}}), json!({"message": {"content": "hi"}, "done": true})).await;
        let catalog = ModelCatalog::new(NoPull).with_ollama_window(OllamaWindow::new(2048, 65536));
        let client = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m"})), &http());
        client.chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(bodies.lock().unwrap().pop().unwrap()["options"]["num_ctx"], json!(4096));
        assert_eq!(client.window(&catalog).await, Some(4096));
        assert_eq!(client.window(&ModelCatalog::new(NoPull)).await, Some(8192), "the defaults' floor");
    }

    /// A server that reports no usage does not get one invented; one with no
    /// window gets no ring.
    #[test]
    fn openai_usage_needs_prompt_tokens() {
        let mut reply = oai::ChatReply { usage: Some(json!({"prompt_tokens": 900, "completion_tokens": 30})), ..Default::default() };
        assert_eq!(
            AssistantReply::from_wire(reply.clone(), None).usage,
            Some(ContextUsage { prompt_tokens: 900, completion_tokens: 30, context_length: None })
        );
        reply.usage = None;
        assert!(AssistantReply::from_wire(reply, Some(4096)).usage.is_none());
    }

    #[test]
    fn usage_comes_from_the_done_chunk_counters() {
        let usage = ollama_usage(&json!({"done": true, "prompt_eval_count": 4321, "eval_count": 128}), 32768).unwrap();
        assert_eq!(usage, ContextUsage { prompt_tokens: 4321, completion_tokens: 128, context_length: Some(32768) });
        assert!(ollama_usage(&json!({"message": {"content": "hi"}}), 8192).is_none());
        assert_eq!(ollama_usage(&json!({"prompt_eval_count": 10}), 8192).unwrap().completion_tokens, 0);
    }

    /// Only an LLM row has a server; its family is named by `service` alone.
    #[test]
    fn a_family_is_named_by_the_service() {
        assert_eq!(LlmProvider::of("ollama"), Some(LlmProvider::Ollama));
        assert_eq!(LlmProvider::of("openai"), Some(LlmProvider::OpenAi));
        assert_eq!(LlmProvider::of("anthropic"), Some(LlmProvider::Anthropic));
        assert_eq!(LlmProvider::of("strata"), Some(LlmProvider::Strata));
        assert_eq!(LlmProvider::of("whisper"), None);
        for provider in [LlmProvider::Ollama, LlmProvider::OpenAi, LlmProvider::Anthropic, LlmProvider::Strata] {
            assert_eq!(LlmProvider::of(provider.as_str()), Some(provider));
        }
    }

    /// A row's key is not in its `Debug`, nor in its client's (the server's
    /// endpoint), whichever family; that there is one is.
    #[test]
    fn a_rows_key_is_not_in_its_debug() {
        for service in ["ollama", "openai", "anthropic", "strata"] {
            let row = row(json!({"service": service, "url": "http://127.0.0.1:9", "model": "m", "api_key": "sk-secret-1"}));
            for shown in [format!("{row:?}"), format!("{:?}", LlmClient::new(&row, &http()))] {
                assert!(!shown.contains("sk-secret-1") && shown.contains("[redacted]"), "{service}: {shown}");
            }
            let keyless = LlmRow { api_key: None, ..row };
            assert!(format!("{keyless:?}").contains("api_key: None"));
        }
    }

    /// What a caller reads off a family to build its rows: a hosted API by
    /// default, a server that says whether its model takes images, a family
    /// whose models take no sampling fields.
    #[test]
    fn a_family_says_what_its_rows_are() {
        assert!(!LlmProvider::Ollama.hosted_by_default() && LlmProvider::OpenAi.hosted_by_default() && LlmProvider::Anthropic.hosted_by_default());
        assert!(LlmProvider::Ollama.server_says_images() && !LlmProvider::OpenAi.server_says_images() && !LlmProvider::Anthropic.server_says_images());
        assert!(LlmProvider::Ollama.takes_sampling() && LlmProvider::OpenAi.takes_sampling() && !LlmProvider::Anthropic.takes_sampling());
        assert!(LlmProvider::Ollama.thinking_wires().is_empty() && LlmProvider::Anthropic.thinking_wires().len() == 3 && LlmProvider::OpenAi.thinking_wires().len() == 4);
        assert!(LlmProvider::OpenAi.thinking_wires().iter().chain(LlmProvider::Anthropic.thinking_wires()).filter(|wire| !wire.carries_depth()).count() == 1, "only `chat_template_kwargs` has no room for a depth");
    }

    /// A stand-in OpenAI-compatible or Anthropic server that keeps each body
    /// it was sent and answers `answer`; `props` is its `/props` (none: no route).
    async fn hosted_keeping_bodies(path: &'static str, props: Option<Value>, answer: Value) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
        use axum::routing::{get, post};
        let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = bodies.clone();
        let mut app = axum::Router::new().route(
            path,
            post(move |axum::Json(body): axum::Json<Value>| {
                let (kept, answer) = (kept.clone(), answer.clone());
                async move {
                    kept.lock().unwrap().push(body);
                    axum::Json(answer)
                }
            }),
        );
        if let Some(props) = props {
            app = app.route("/props", get(move || { let props = props.clone(); async move { axum::Json(props) } }));
        }
        (serve(app).await, bodies)
    }

    /// What each family is sent of thinking (chat-features-2026-10-22.md T,
    /// decisions 1, 6, 7, 11): nothing to a model not known to think, off
    /// and on with the row's depth to one that can stop, the depth alone to
    /// one that cannot, and the least for a chore.
    #[tokio::test]
    async fn each_family_is_told_whether_to_think() {
        let catalog = ModelCatalog::new(NoPull);
        let sent = |bodies: &std::sync::Arc<std::sync::Mutex<Vec<Value>>>| bodies.lock().unwrap().pop().unwrap();
        let answer = json!({"message": {"content": "ok"}, "done": true});

        // Ollama: the model says it thinks.
        let (url, bodies) = ollama_keeping_bodies(json!({"capabilities": ["completion", "thinking"]}), answer.clone()).await;
        let client = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "thinking_level": "high"})), &http());
        client.chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(sent(&bodies)["think"], json!("high"));
        client.clone().with_thinking(ThinkingAsk::Off).chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(sent(&bodies)["think"], json!(false));
        let always = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "thinking": "always"})), &http());
        always.clone().with_thinking(ThinkingAsk::Off).chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(sent(&bodies)["think"], json!(true), "a model that cannot stop is not told to");
        always.with_thinking(ThinkingAsk::Least).chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(sent(&bodies)["think"], json!("low"));
        // ...and a model that does not think is sent nothing.
        let (url, bodies) = ollama_keeping_bodies(json!({"capabilities": ["completion"]}), answer).await;
        let plain = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "thinking_level": "high"})), &http());
        plain.with_thinking(ThinkingAsk::Off).chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert!(sent(&bodies).get("think").is_none());

        // llama-server: told through its template, which has no depth.
        let completion = json!({"choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}]});
        let props = json!({"chat_template": "{{ enable_thinking }}", "default_generation_settings": {}});
        let (url, bodies) = hosted_keeping_bodies("/v1/chat/completions", Some(props), completion.clone()).await;
        let llama = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "q", "thinking_level": "low"})), &http());
        llama.clone().with_thinking(ThinkingAsk::Off).chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        let body = sent(&bodies);
        assert_eq!(body["chat_template_kwargs"], json!({"enable_thinking": false}));
        assert!(body.get("reasoning_effort").is_none());
        llama.chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(sent(&bodies)["chat_template_kwargs"], json!({"enable_thinking": true}));

        // A hosted API says nothing: nothing unless the admin says it thinks.
        let (url, bodies) = hosted_keeping_bodies("/v1/chat/completions", None, completion).await;
        let unknown = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g", "thinking_level": "low"})), &http());
        unknown.chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        let body = sent(&bodies);
        assert!(body.get("reasoning_effort").is_none() && body.get("chat_template_kwargs").is_none(), "{body}");
        let told = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g", "thinking": "toggle", "thinking_level": "medium"})), &http());
        told.clone().chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(sent(&bodies)["reasoning_effort"], json!("medium"));
        told.with_thinking(ThinkingAsk::Off).chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(sent(&bodies)["reasoning_effort"], json!("none"));

        // Anthropic: adaptive with its summary shown, the depth as the effort, no temperature.
        let message = json!({"type": "message", "content": [{"type": "text", "text": "ok"}], "usage": {"input_tokens": 1, "output_tokens": 1}});
        let (url, bodies) = hosted_keeping_bodies("/v1/messages", None, message).await;
        let claude = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c", "thinking_level": "high", "temperature": "0.5"})), &http());
        claude.clone().with_thinking(ThinkingAsk::Off).chat(&catalog, vec![json!({"role": "user", "content": "x"})], None, false, &mut (), std::future::pending()).await.unwrap();
        let body = sent(&bodies);
        assert_eq!(body["thinking"], json!({"type": "adaptive", "display": "summarized"}));
        assert_eq!(body["output_config"], json!({"effort": "high"}));
        assert!(body.get("temperature").is_none());
        let stops = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "s", "thinking": "toggle", "thinking_wire": "between_tools"})), &http());
        stops.with_thinking(ThinkingAsk::Off).chat(&catalog, vec![json!({"role": "user", "content": "x"})], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(sent(&bodies)["thinking"], json!({"type": "between_tools"}));
    }

    /// The depth the user chose reaches the body only where the admin
    /// offered it (chat-features-2026-10-22.md T, 10-24): else the row's own
    /// depth goes, and a row that offers none ignores the choice.
    #[tokio::test]
    async fn the_users_depth_is_sent_only_where_the_row_offers_it() {
        let sent = |bodies: &std::sync::Arc<std::sync::Mutex<Vec<Value>>>| bodies.lock().unwrap().pop().unwrap();
        let chat = |client: LlmClient| async move { client.chat(&ModelCatalog::new(NoPull), vec![json!({"role": "user", "content": "x"})], None, false, &mut (), std::future::pending()).await.unwrap() };
        let high = Some(ThinkingLevel::High);

        // OpenAI-compatible, reasoning_effort: offered low and high, default medium.
        let completion = json!({"choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}]});
        let (url, bodies) = hosted_keeping_bodies("/v1/chat/completions", None, completion).await;
        let offers = LlmClient::new(
            &row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g", "thinking": "toggle", "thinking_level": "medium", "thinking_levels": ["high", "low", "high"]})),
            &http(),
        );
        chat(offers.clone().with_thinking_level(high)).await;
        assert_eq!(sent(&bodies)["reasoning_effort"], json!("high"));
        chat(offers.clone().with_thinking_level(Some(ThinkingLevel::Medium))).await;
        assert_eq!(sent(&bodies)["reasoning_effort"], json!("medium"), "not offered: the row's own");
        chat(offers.clone()).await;
        assert_eq!(sent(&bodies)["reasoning_effort"], json!("medium"), "not chosen: the row's own");
        chat(offers.clone().with_thinking(ThinkingAsk::Off).with_thinking_level(high)).await;
        assert_eq!(sent(&bodies)["reasoning_effort"], json!("none"), "off stays off whatever the depth");
        let closed = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g", "thinking": "toggle", "thinking_level": "medium"})), &http());
        chat(closed.with_thinking_level(high)).await;
        assert_eq!(sent(&bodies)["reasoning_effort"], json!("medium"), "a row that offers none ignores the choice");

        // Ollama: the string.
        let (url, bodies) = ollama_keeping_bodies(json!({"capabilities": ["completion", "thinking"]}), json!({"message": {"content": "ok"}, "done": true})).await;
        let ollama = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "thinking_levels": ["low", "high"]})), &http());
        chat(ollama.with_thinking_level(Some(ThinkingLevel::Low))).await;
        assert_eq!(sent(&bodies)["think"], json!("low"));

        // Anthropic: the effort.
        let message = json!({"type": "message", "content": [{"type": "text", "text": "ok"}], "usage": {"input_tokens": 1, "output_tokens": 1}});
        let (url, bodies) = hosted_keeping_bodies("/v1/messages", None, message).await;
        let claude = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c", "thinking": "always", "thinking_levels": ["low", "high"]})), &http());
        chat(claude.with_thinking_level(Some(ThinkingLevel::Low))).await;
        assert_eq!(sent(&bodies)["output_config"], json!({"effort": "low"}));
    }

    /// Every depth a family's API takes goes as its own value, and a depth it
    /// does not take is not sent, chosen or the row's own
    /// (thinking-levels-all-2026-10-24.md). (A caller drops such a depth from
    /// its row too: ai-router-core's `normalize_ai_endpoints`.)
    #[tokio::test]
    async fn every_depth_of_a_family_is_sent_and_no_other() {
        use ThinkingLevel::*;
        let sent = |bodies: &std::sync::Arc<std::sync::Mutex<Vec<Value>>>| bodies.lock().unwrap().pop().unwrap();
        let chat = |client: LlmClient| async move { client.chat(&ModelCatalog::new(NoPull), vec![json!({"role": "user", "content": "x"})], None, false, &mut (), std::future::pending()).await.unwrap() };
        let all = json!(["minimal", "low", "medium", "high", "xhigh", "max"]);

        let completion = json!({"choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}]});
        let (url, bodies) = hosted_keeping_bodies("/v1/chat/completions", None, completion).await;
        let openai = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g", "thinking": "toggle", "thinking_level": "max", "thinking_levels": all})), &http());
        for level in [Minimal, Low, Medium, High, Xhigh] {
            chat(openai.clone().with_thinking_level(Some(level))).await;
            assert_eq!(sent(&bodies)["reasoning_effort"], json!(level.as_str()));
        }
        for asked in [None, Some(Max)] {
            chat(openai.clone().with_thinking_level(asked)).await;
            assert!(sent(&bodies).get("reasoning_effort").is_none(), "max is not OpenAI's: {asked:?}");
        }

        let message = json!({"type": "message", "content": [{"type": "text", "text": "ok"}], "usage": {"input_tokens": 1, "output_tokens": 1}});
        let (url, bodies) = hosted_keeping_bodies("/v1/messages", None, message).await;
        let claude = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c", "thinking": "always", "thinking_level": "minimal", "thinking_levels": all})), &http());
        for level in [Low, Medium, High, Xhigh, Max] {
            chat(claude.clone().with_thinking_level(Some(level))).await;
            assert_eq!(sent(&bodies)["output_config"], json!({"effort": level.as_str()}));
        }
        for asked in [None, Some(Minimal)] {
            chat(claude.clone().with_thinking_level(asked)).await;
            assert!(sent(&bodies).get("output_config").is_none(), "minimal is not Anthropic's: {asked:?}");
        }

        let (url, bodies) = ollama_keeping_bodies(json!({"capabilities": ["completion", "thinking"]}), json!({"message": {"content": "ok"}, "done": true})).await;
        let ollama = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "thinking_levels": all})), &http());
        for level in [Low, Medium, High] {
            chat(ollama.clone().with_thinking_level(Some(level))).await;
            assert_eq!(sent(&bodies)["think"], json!(level.as_str()));
        }
    }

    /// A depth the model refuses is not sent to the row again: the call goes
    /// once more with the row's own depth, then with none, and the field
    /// itself is kept (thinking-levels-all-2026-10-24.md 5).
    #[tokio::test]
    async fn a_refused_depth_falls_to_the_rows_own_then_to_none() {
        use axum::routing::post;
        let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let kept = bodies.clone();
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            post(move |axum::Json(body): axum::Json<Value>| {
                let kept = kept.clone();
                async move {
                    let effort = body.get("reasoning_effort").and_then(Value::as_str).map(str::to_string);
                    kept.lock().unwrap().push(body);
                    match effort.as_deref() {
                        Some("xhigh") | Some("minimal") => (
                            axum::http::StatusCode::BAD_REQUEST,
                            r#"{"error":{"message":"Unsupported value: 'reasoning_effort' does not support this value with this model."}}"#.to_string(),
                        ),
                        _ => (axum::http::StatusCode::OK, json!({"choices": [{"message": {"content": "ok"}}]}).to_string()),
                    }
                }
            }),
        );
        let url = format!("{}/v1", serve(app).await);
        let catalog = ModelCatalog::new(NoPull);
        let efforts = |bodies: &std::sync::Arc<std::sync::Mutex<Vec<Value>>>| -> Vec<Option<String>> {
            bodies.lock().unwrap().drain(..).map(|body| body.get("reasoning_effort").and_then(Value::as_str).map(str::to_string)).collect()
        };
        let row = row(json!({"service": "openai", "url": url, "model": "g", "thinking": "toggle", "thinking_level": "medium", "thinking_levels": ["minimal", "medium", "xhigh"], "id": "picky"}));
        let client = LlmClient::new(&row, &http());

        let reply = client.clone().with_thinking_level(Some(ThinkingLevel::Xhigh)).chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.content, "ok");
        assert_eq!(efforts(&bodies), [Some("xhigh".into()), Some("medium".into())], "the row's own after the refusal");
        assert_eq!(catalog.refused_levels("picky"), vec![ThinkingLevel::Xhigh]);
        assert!(!catalog.refuses_thinking("picky"), "the field itself is kept");
        client.clone().with_thinking_level(Some(ThinkingLevel::Xhigh)).chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(efforts(&bodies), [Some("medium".into())], "not sent again");

        // The row's own refused too: no depth.
        let own_refused = LlmClient::new(&LlmRow { thinking_level: Some(ThinkingLevel::Minimal), id: "pickier".into(), ..row.clone() }, &http());
        own_refused.chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(efforts(&bodies), [Some("minimal".into()), None]);
        assert_eq!(catalog.refused_levels("pickier"), vec![ThinkingLevel::Minimal]);
    }

    /// A server that refuses the field gets the call again without it, and
    /// the row is sent none from then on (decision 10); a refusal about
    /// something else is the call's error.
    #[tokio::test]
    async fn a_refused_thinking_field_is_dropped_for_the_row() {
        use axum::routing::post;
        let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let kept = bodies.clone();
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            post(move |axum::Json(body): axum::Json<Value>| {
                let kept = kept.clone();
                async move {
                    let refused = body.get("reasoning_effort").is_some();
                    kept.lock().unwrap().push(body);
                    if refused {
                        (axum::http::StatusCode::BAD_REQUEST, r#"{"error":{"message":"Unrecognized request argument supplied: reasoning_effort"}}"#.to_string())
                    } else {
                        (axum::http::StatusCode::OK, json!({"choices": [{"message": {"content": "ok"}}]}).to_string())
                    }
                }
            }),
        );
        let url = format!("{}/v1", serve(app).await);
        let catalog = ModelCatalog::new(NoPull);
        // Off is `reasoning_effort: none`, which carries no depth to fall back from.
        let client = LlmClient::new(&row(json!({"service": "openai", "url": url, "model": "g", "thinking": "toggle", "id": "refusing"})), &http()).with_thinking(ThinkingAsk::Off);
        let reply = client.chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.content, "ok");
        let sent: Vec<bool> = bodies.lock().unwrap().drain(..).map(|body| body.get("reasoning_effort").is_some()).collect();
        assert_eq!(sent, [true, false]);
        assert!(catalog.refuses_thinking("refusing"));
        client.chat(&catalog, vec![], None, false, &mut (), std::future::pending()).await.unwrap();
        let sent: Vec<bool> = bodies.lock().unwrap().drain(..).map(|body| body.get("reasoning_effort").is_some()).collect();
        assert_eq!(sent, [false], "the row is not sent the field again");
    }

    /// A thinking block's signature refused is the call's error, sent once:
    /// the row keeps its depth and its thinking
    /// (anthropic-thinking-signature-tool-search-2026-10-28.md).
    #[tokio::test]
    async fn a_refused_signature_leaves_the_rows_thinking_alone() {
        use axum::routing::post;
        let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let kept = bodies.clone();
        let app = axum::Router::new().route(
            "/v1/messages",
            post(move |axum::Json(body): axum::Json<Value>| {
                let kept = kept.clone();
                async move {
                    kept.lock().unwrap().push(body);
                    (
                        axum::http::StatusCode::BAD_REQUEST,
                        r#"{"type":"error","error":{"type":"invalid_request_error","message":"messages.1.content.0: Invalid `signature` in `thinking` block. The block is bound to a different conversation. The tools list differs from the one this block was created with."}}"#,
                    )
                }
            }),
        );
        let url = serve(app).await;
        let catalog = ModelCatalog::new(NoPull);
        let claude = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c", "thinking_level": "low", "id": "bound"})), &http());
        let error = claude.chat(&catalog, vec![json!({"role": "user", "content": "x"})], None, false, &mut (), std::future::pending()).await.unwrap_err();
        assert!(error.contains("signature"), "{error}");
        let sent = bodies.lock().unwrap().clone();
        assert_eq!(sent.len(), 1, "not sent again");
        assert_eq!(sent[0]["output_config"], json!({"effort": "low"}), "the depth was sent");
        assert!(catalog.refused_levels("bound").is_empty());
        assert!(!catalog.refuses_thinking("bound"));
    }

    /// An Anthropic reply that thought carries its blocks; an Ollama is not
    /// sent them.
    #[tokio::test]
    async fn the_blocks_of_a_reply_go_back_to_anthropic_only() {
        let message = json!({
            "type": "message", "stop_reason": "tool_use",
            "content": [
                {"type": "thinking", "thinking": "hm", "signature": "sig"},
                {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "/a"}},
            ],
        });
        let (url, sent) = hosted_keeping_bodies("/v1/messages", None, message).await;
        let claude = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c"})), &http());
        let catalog = ModelCatalog::new(NoPull);
        let tool = |name: &str| json!({"type": "function", "function": {"name": name, "parameters": {"type": "object"}}});
        let core = vec![tool("read_file")];
        let reply = claude
            .chat(&catalog, vec![json!({"role": "user", "content": "x"})], Some(core.clone()), false, &mut (), std::future::pending())
            .await
            .unwrap();
        let blocks = reply.wire_blocks.clone().unwrap();
        assert_eq!(blocks["content"][0]["signature"], "sig");

        // Sent back under the tools it was made with, the thought goes; under
        // a set the turn has grown since, it stays out
        // (anthropic-thinking-signature-tool-search-2026-10-28.md).
        let turn = vec![
            json!({"role": "user", "content": "x"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "toolu_1", "function": {"name": "read_file", "arguments": {"path": "/a"}}}], WIRE_BLOCKS: blocks}),
            json!({"role": "tool", "tool_call_id": "toolu_1", "content": "a"}),
        ];
        let first_block = |sent: &std::sync::Arc<std::sync::Mutex<Vec<Value>>>| sent.lock().unwrap().pop().unwrap()["messages"][1]["content"][0]["type"].clone();
        claude.chat(&catalog, turn.clone(), Some(core.clone()), false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(first_block(&sent), "thinking");
        let grown = vec![tool("read_file"), tool("task")];
        claude.chat(&catalog, turn.clone(), Some(grown), false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(first_block(&sent), "tool_use");
        // Under another row, even of the same server, it stays out too: rows
        // a caller takes as one model do not share a thought.
        let other = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c2"})), &http());
        other.chat(&catalog, turn, Some(core.clone()), false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(first_block(&sent), "tool_use");

        let (url, bodies) = ollama_keeping_bodies(json!({}), json!({"message": {"content": "ok"}, "done": true})).await;
        let ollama = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m"})), &http());
        let messages = vec![json!({"role": "assistant", "content": "", WIRE_BLOCKS: blocks})];
        ollama.chat(&catalog, messages, None, false, &mut (), std::future::pending()).await.unwrap();
        let body = bodies.lock().unwrap().pop().unwrap();
        assert!(body["messages"][0].get(WIRE_BLOCKS).is_none(), "{body}");
    }

    fn sample_options() -> CallOptions {
        CallOptions {
            max_tokens: Some(48),
            temperature: Some(0.3),
            top_p: Some(0.8),
            stop: vec!["END".to_string()],
            response_format: Some(llm_call::ResponseFormat::JsonSchema { name: None, schema: json!({"type": "object"}), strict: None }),
            tool_choice: llm_call::ToolChoice::Required,
        }
    }

    fn look_tool() -> Value {
        json!({"type": "function", "function": {"name": "look", "parameters": {"type": "object"}}})
    }

    /// The chat's own call carries none of the call options: each family's
    /// body is what a row's settings alone make, and an Anthropic body keeps
    /// its default `max_tokens` (llm-call-options-2026-11-01.md).
    #[tokio::test]
    async fn a_call_without_options_sends_none_of_them() {
        let catalog = ModelCatalog::new(NoPull);
        let messages = vec![json!({"role": "user", "content": "hi"})];
        let tools = Some(vec![look_tool()]);

        let (url, bodies) = ollama_keeping_bodies(json!({"capabilities": ["completion", "tools"]}), json!({"message": {"content": "ok"}, "done": true})).await;
        let client = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "temperature": "0.7", "context_length": 9000})), &http());
        client.chat(&catalog, messages.clone(), tools.clone(), false, &mut (), std::future::pending()).await.unwrap();
        let body = bodies.lock().unwrap().pop().unwrap();
        assert_eq!(body["options"], json!({"num_ctx": 9000, "temperature": 0.7}));
        assert!(body.get("format").is_none(), "{body}");

        let completion = json!({"choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}]});
        let (url, bodies) = hosted_keeping_bodies("/v1/chat/completions", None, completion).await;
        let client = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g", "temperature": "0.7"})), &http());
        client.chat(&catalog, messages.clone(), tools.clone(), false, &mut (), std::future::pending()).await.unwrap();
        let body = bodies.lock().unwrap().pop().unwrap();
        for key in ["max_tokens", "top_p", "stop", "response_format", "tool_choice"] {
            assert!(body.get(key).is_none(), "{key} in {body}");
        }
        assert_eq!(body["temperature"], json!(0.7));

        let message = json!({"type": "message", "content": [{"type": "text", "text": "ok"}], "usage": {"input_tokens": 1, "output_tokens": 1}});
        let (url, bodies) = hosted_keeping_bodies("/v1/messages", None, message).await;
        let client = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c"})), &http());
        client.chat(&catalog, messages, tools, false, &mut (), std::future::pending()).await.unwrap();
        let body = bodies.lock().unwrap().pop().unwrap();
        assert_eq!(body["max_tokens"], json!(ant::DEFAULT_MAX_TOKENS));
        for key in ["stop_sequences", "tool_choice", "temperature", "top_p"] {
            assert!(body.get(key).is_none(), "{key} in {body}");
        }
        assert!(body.get("output_config").is_none_or(|config| config.get("format").is_none()), "{body}");
    }

    /// Each family is sent the options in its own fields (the table in
    /// `llm_call.rs`), over the row's own temperature; a family that refuses
    /// a field its models do not take is not sent it.
    #[tokio::test]
    async fn the_call_options_reach_each_family_in_its_own_fields() {
        let catalog = ModelCatalog::new(NoPull);
        let messages = vec![json!({"role": "user", "content": "hi"})];
        let tools = Some(vec![look_tool()]);

        // Ollama has no forced tool: the call is refused, not answered differently.
        let (url, bodies) = ollama_keeping_bodies(json!({"capabilities": ["completion", "tools"]}), json!({"message": {"content": "{}"}, "done": true})).await;
        let ollama = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m", "temperature": "0.7", "context_length": 9000})), &http());
        let refused = ollama.clone().with_options(sample_options()).chat(&catalog, messages.clone(), tools.clone(), false, &mut (), std::future::pending()).await;
        assert!(refused.unwrap_err().contains("tool_choice"));
        assert!(bodies.lock().unwrap().is_empty(), "nothing was sent");
        let without_forcing = CallOptions { tool_choice: llm_call::ToolChoice::Auto, ..sample_options() };
        ollama.with_options(without_forcing).chat(&catalog, messages.clone(), tools.clone(), false, &mut (), std::future::pending()).await.unwrap();
        let body = bodies.lock().unwrap().pop().unwrap();
        assert_eq!(body["options"], json!({"num_ctx": 9000, "temperature": 0.3, "num_predict": 48, "top_p": 0.8, "stop": ["END"]}));
        assert_eq!(body["format"], json!({"type": "object"}));

        let completion = json!({"choices": [{"message": {"content": "{}"}, "finish_reason": "stop"}]});
        let (url, bodies) = hosted_keeping_bodies("/v1/chat/completions", None, completion).await;
        let openai = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g", "temperature": "0.7"})), &http());
        openai.with_options(sample_options()).chat(&catalog, messages.clone(), tools.clone(), false, &mut (), std::future::pending()).await.unwrap();
        let body = bodies.lock().unwrap().pop().unwrap();
        assert_eq!((body["max_tokens"].clone(), body["temperature"].clone(), body["top_p"].clone(), body["stop"].clone()), (json!(48), json!(0.3), json!(0.8), json!(["END"])));
        assert_eq!(body["response_format"], json!({"type": "json_schema", "json_schema": {"name": "response", "schema": {"type": "object"}}}));
        assert_eq!(body["tool_choice"], json!("required"));

        let message = json!({"type": "message", "content": [{"type": "text", "text": "{}"}], "usage": {"input_tokens": 1, "output_tokens": 1}});
        let (url, bodies) = hosted_keeping_bodies("/v1/messages", None, message).await;
        let anthropic = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c", "thinking_level": "high"})), &http());
        anthropic.clone().with_options(sample_options()).chat(&catalog, messages.clone(), tools.clone(), false, &mut (), std::future::pending()).await.unwrap();
        let body = bodies.lock().unwrap().pop().unwrap();
        assert_eq!((body["max_tokens"].clone(), body["stop_sequences"].clone()), (json!(48), json!(["END"])));
        assert_eq!(body["tool_choice"], json!({"type": "any"}));
        assert_eq!(body["output_config"]["format"], json!({"type": "json_schema", "schema": {"type": "object"}}));
        assert_eq!(body["output_config"]["effort"], json!("high"), "the format joins the effort");
        assert!(body.get("temperature").is_none() && body.get("top_p").is_none(), "{body}");
        // "any JSON object" has no form in the Messages API.
        let object = CallOptions { response_format: Some(llm_call::ResponseFormat::JsonObject), ..Default::default() };
        let refused = anthropic.with_options(object).chat(&catalog, messages, tools, false, &mut (), std::future::pending()).await;
        assert!(refused.unwrap_err().contains("response_format"));

        assert_eq!(LlmProvider::Anthropic.check_call(&sample_options()), CallCheck { unsupported: vec![], ignored: vec![CallField::Temperature, CallField::TopP] });
        assert_eq!(LlmProvider::Ollama.check_call(&sample_options()).unsupported, vec![CallField::ToolChoice]);
        assert_eq!(LlmProvider::OpenAi.check_call(&sample_options()), CallCheck::default());
    }

    /// A reply cut at its length says so, in each family's word, streamed and whole;
    /// tool calls beat a plain stop but not a cut.
    #[tokio::test]
    async fn a_reply_cut_at_its_length_says_so() {
        use axum::routing::post;
        let catalog = ModelCatalog::new(NoPull);
        let messages = vec![json!({"role": "user", "content": "hi"})];
        let streamed = |content_type: &'static str, text: String| ([(axum::http::header::CONTENT_TYPE, content_type)], text);

        let (url, _) = ollama_keeping_bodies(json!({"capabilities": ["completion"]}), json!({"message": {"content": "ab"}, "done": true, "done_reason": "length"})).await;
        let ollama = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m"})), &http());
        let reply = ollama.chat(&catalog, messages.clone(), None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.finish_reason(), FinishReason::Length);

        let app = axum::Router::new()
            .route("/api/show", post(|| async { axum::Json(json!({"capabilities": ["completion"]})) }))
            .route(
                "/api/chat",
                post(move || async move {
                    streamed(
                        "application/x-ndjson",
                        format!("{}\n{}\n", json!({"message": {"content": "ab"}, "done": false}), json!({"message": {"content": ""}, "done": true, "done_reason": "length"})),
                    )
                }),
            );
        let url = serve(app).await;
        let ollama = LlmClient::new(&row(json!({"service": "ollama", "url": url, "model": "m"})), &http());
        let reply = ollama.chat(&catalog, messages.clone(), None, true, &mut (), std::future::pending()).await.unwrap();
        assert_eq!((reply.content.as_str(), reply.finish_reason()), ("ab", FinishReason::Length));

        let whole = json!({"choices": [{"message": {"content": "ab"}, "finish_reason": "length"}]});
        let (url, _) = hosted_keeping_bodies("/v1/chat/completions", None, whole).await;
        let openai = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g"})), &http());
        let reply = openai.chat(&catalog, messages.clone(), None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.finish_reason(), FinishReason::Length);
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            post(move || async move {
                streamed("text/event-stream", format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n", json!({"choices": [{"delta": {"content": "ab"}}]}), json!({"choices": [{"delta": {}, "finish_reason": "length"}]})))
            }),
        );
        let url = serve(app).await;
        let openai = LlmClient::new(&row(json!({"service": "openai", "url": format!("{url}/v1"), "model": "g"})), &http());
        let reply = openai.chat(&catalog, messages.clone(), None, true, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.finish_reason(), FinishReason::Length);

        let whole = json!({"type": "message", "content": [{"type": "text", "text": "ab"}], "stop_reason": "max_tokens", "usage": {"input_tokens": 1, "output_tokens": 2}});
        let (url, _) = hosted_keeping_bodies("/v1/messages", None, whole).await;
        let anthropic = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c"})), &http());
        let reply = anthropic.chat(&catalog, messages.clone(), None, false, &mut (), std::future::pending()).await.unwrap();
        assert_eq!(reply.finish_reason(), FinishReason::Length);
        let events = [
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "ab"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": "max_tokens"}, "usage": {"output_tokens": 2}}),
            json!({"type": "message_stop"}),
        ];
        let text: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
        let app = axum::Router::new().route("/v1/messages", post(move || { let text = text.clone(); async move { streamed("text/event-stream", text) } }));
        let url = serve(app).await;
        let anthropic = LlmClient::new(&row(json!({"service": "anthropic", "url": url, "model": "c"})), &http());
        let reply = anthropic.chat(&catalog, messages, None, true, &mut (), std::future::pending()).await.unwrap();
        assert_eq!((reply.content.as_str(), reply.finish_reason()), ("ab", FinishReason::Length));

        let call = ToolCall { id: "c".into(), name: "look".into(), arguments: json!({}) };
        let with_call = AssistantReply { tool_calls: vec![call], ..Default::default() };
        assert_eq!(with_call.finish_reason(), FinishReason::ToolCalls);
        assert_eq!(AssistantReply { finish: Some(FinishReason::Length), ..with_call }.finish_reason(), FinishReason::Length);
        assert_eq!(AssistantReply::default().finish_reason(), FinishReason::Stop);
    }

    // ------------------------------------------------------- model lists

    /// What a stand-in server was asked: the path with its query, and the
    /// credentials that came with it.
    type Asked = std::sync::Arc<std::sync::Mutex<Vec<(String, Option<String>, Option<String>)>>>;

    fn noting(asked: &Asked, uri: &axum::http::Uri, headers: &axum::http::HeaderMap) {
        let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
        asked.lock().unwrap().push((uri.to_string(), header("authorization"), header("x-api-key")));
    }

    fn server(provider: LlmProvider, url: &str, key: Option<&str>) -> LlmServer {
        LlmServer::new(provider, url, key.map(str::to_string), &http())
    }

    /// An OpenAI-compatible list is `data[].id`; a llama-server in router mode
    /// adds each model's `status`, which is the only thing that says loaded, and
    /// its `/props` says `role: "router"`. A list without a `status` asks `/props`:
    /// a plain llama-server answers it without the role, a cloud API has no such
    /// route and says nothing.
    #[tokio::test]
    async fn an_openai_list_reads_ids_and_the_routers_own_word() {
        use axum::http::{HeaderMap, Uri};
        use axum::routing::get;
        let asked = Asked::default();
        let (a, b) = (asked.clone(), asked.clone());
        let router = axum::Router::new()
            .route("/v1/models", get(move |uri: Uri, headers: HeaderMap| { let a = a.clone(); async move {
                noting(&a, &uri, &headers);
                axum::Json(json!({"object": "list", "data": [
                    {"id": "qwen", "status": {"value": "loaded"}},
                    {"id": "gemma", "status": {"value": "unloaded"}},
                    {"id": "phi", "status": {"value": "loading"}},
                    {"id": "qwen"}, {"object": "model"}, {"id": "  "},
                ]}))
            }}))
            .route("/props", get(|| async { axum::Json(json!({"role": "router", "default_generation_settings": {"n_ctx": 0}})) }));
        let url = format!("{}/v1", serve(router).await);
        let list = server(LlmProvider::OpenAi, &url, Some("k-1")).list_models().await.unwrap();
        assert_eq!(
            list.models,
            [ListedModel { id: "qwen".into(), loaded: Some(true), ..Default::default() }, ListedModel { id: "gemma".into(), loaded: Some(false), ..Default::default() }, ListedModel { id: "phi".into(), loaded: Some(true), ..Default::default() }],
            "an entry with no id, a blank one and a repeat are left out; `loading` is held"
        );
        assert_eq!(list.router_mode, Some(true));
        let seen = asked.lock().unwrap().clone();
        assert_eq!(seen, [("/v1/models".to_string(), Some("Bearer k-1".to_string()), None)], "the key goes as a bearer, and the status said it is a router, so `/props` is not asked");

        // A plain llama-server: ids only, `/props` without a role.
        let plain = axum::Router::new()
            .route("/v1/models", get(|| async { axum::Json(json!({"data": [{"id": "m.gguf"}]})) }))
            .route("/props", get(|| async { axum::Json(json!({"default_generation_settings": {"n_ctx": 4096}})) }));
        let url = format!("{}/v1", serve(plain).await);
        let list = server(LlmProvider::OpenAi, &url, None).list_models().await.unwrap();
        assert_eq!((list.models, list.router_mode), (vec![ListedModel { id: "m.gguf".into(), loaded: None, ..Default::default() }], Some(false)));

        // A router with no model yet is a router by its `/props`.
        let empty = axum::Router::new()
            .route("/v1/models", get(|| async { axum::Json(json!({"data": []})) }))
            .route("/props", get(|| async { axum::Json(json!({"role": "router", "default_generation_settings": {}})) }));
        let url = format!("{}/v1", serve(empty).await);
        let list = server(LlmProvider::OpenAi, &url, None).list_models().await.unwrap();
        assert_eq!((list.models.len(), list.router_mode), (0, Some(true)));

        // A cloud API: a list and no `/props`.
        let cloud = axum::Router::new().route("/v1/models", get(|| async { axum::Json(json!({"data": [{"id": "gpt-5-mini"}]})) }));
        let url = format!("{}/v1", serve(cloud).await);
        let list = server(LlmProvider::OpenAi, &url, None).list_models().await.unwrap();
        assert_eq!((list.models.len(), list.router_mode), (1, None));
        let _ = b;
    }

    /// Anthropic's list is read a page of 1000 at a time, the next page from
    /// `after_id` the last one's `last_id`, with the key as `x-api-key` and the
    /// API version; a server that says `has_more` for ever, or without a place
    /// to go on from, ends.
    #[tokio::test]
    async fn an_anthropic_list_is_read_page_by_page() {
        use axum::http::{HeaderMap, Uri};
        use axum::routing::get;
        let asked = Asked::default();
        let a = asked.clone();
        let app = axum::Router::new().route("/v1/models", get(move |uri: Uri, headers: HeaderMap| { let a = a.clone(); async move {
            noting(&a, &uri, &headers);
            assert_eq!(headers.get("anthropic-version").and_then(|value| value.to_str().ok()), Some("2023-06-01"));
            let query = uri.query().unwrap_or_default().to_string();
            axum::Json(if query.contains("after_id=claude-b") {
                json!({"data": [{"id": "claude-c", "type": "model"}], "has_more": false, "last_id": "claude-c"})
            } else {
                json!({"data": [{"id": "claude-a"}, {"id": "claude-b"}], "has_more": true, "last_id": "claude-b"})
            })
        }}));
        let url = serve(app).await;
        let list = server(LlmProvider::Anthropic, &url, Some("sk-ant-1")).list_models().await.unwrap();
        assert_eq!(list.models.iter().map(|model| model.id.as_str()).collect::<Vec<_>>(), ["claude-a", "claude-b", "claude-c"]);
        assert!(list.models.iter().all(|model| model.loaded.is_none()) && list.router_mode.is_none());
        let seen = asked.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].0.contains("limit=1000") && !seen[0].0.contains("after_id"), "{seen:?}");
        assert!(seen[1].0.contains("limit=1000") && seen[1].0.contains("after_id=claude-b"), "{seen:?}");
        assert!(seen.iter().all(|(_, bearer, key)| bearer.is_none() && key.as_deref() == Some("sk-ant-1")));

        // `has_more` for ever with the same last id: one page's worth, not a loop.
        let stuck = axum::Router::new().route("/v1/models", get(|| async { axum::Json(json!({"data": [{"id": "x"}], "has_more": true, "last_id": "x"})) }));
        let url = serve(stuck).await;
        let list = server(LlmProvider::Anthropic, &url, None).list_models().await.unwrap();
        assert_eq!(list.models.len(), 1);
        let no_place = axum::Router::new().route("/v1/models", get(|| async { axum::Json(json!({"data": [{"id": "x"}], "has_more": true})) }));
        let url = serve(no_place).await;
        assert_eq!(server(LlmProvider::Anthropic, &url, None).list_models().await.unwrap().models.len(), 1);
    }

    /// A Strata server: Anthropic's wire, and its own `GET /health` (`loaded`) and
    /// `POST /v1/unload` (`{}` as `application/json`, with the row's key as a
    /// bearer, `409` while busy). A model that is not loaded is sent no unload; one
    /// that is, is sent one, and is read again until `/health` says it has gone.
    #[tokio::test]
    async fn a_strata_row_unloads_through_its_own_command() {
        use axum::routing::{get, post};
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::Arc;
        /// An unload the server was sent: its `Authorization`, its `Content-Type` and its body.
        type Unload = (Option<String>, Option<String>, Value);
        #[derive(Clone)]
        struct Strata {
            loaded: Arc<AtomicBool>,
            busy: Arc<AtomicBool>,
            never_goes: Arc<AtomicBool>,
            /// `?wait=` is heard: the turn in hand ends, and the unload goes through.
            waits: Arc<AtomicBool>,
            unloads: Arc<AtomicU32>,
            seen: Arc<std::sync::Mutex<Vec<Unload>>>,
            queries: Arc<std::sync::Mutex<Vec<Option<String>>>>,
        }
        let state = Strata {
            loaded: Arc::new(AtomicBool::new(true)),
            busy: Arc::new(AtomicBool::new(false)),
            never_goes: Arc::new(AtomicBool::new(false)),
            waits: Arc::new(AtomicBool::new(false)),
            unloads: Arc::new(AtomicU32::new(0)),
            seen: Arc::default(),
            queries: Arc::default(),
        };
        let app = axum::Router::new()
            .route("/health", get(|axum::extract::State(strata): axum::extract::State<Strata>| async move { axum::Json(json!({"status": "ok", "service": "strata", "loaded": strata.loaded.load(Ordering::SeqCst)})) }))
            .route(
                "/v1/unload",
                post(|axum::extract::State(strata): axum::extract::State<Strata>, axum::extract::RawQuery(query): axum::extract::RawQuery, headers: axum::http::HeaderMap, body: axum::body::Bytes| async move {
                    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
                    strata.seen.lock().unwrap().push((header("authorization"), header("content-type"), serde_json::from_slice(&body).unwrap_or(Value::Null)));
                    strata.unloads.fetch_add(1, Ordering::SeqCst);
                    let waited = query.as_deref().is_some_and(|query| query.starts_with("wait=")) && strata.waits.load(Ordering::SeqCst);
                    strata.queries.lock().unwrap().push(query);
                    if waited {
                        strata.busy.store(false, Ordering::SeqCst);
                    }
                    if strata.busy.load(Ordering::SeqCst) {
                        return (axum::http::StatusCode::CONFLICT, axum::Json(json!({"error": {"message": "busy"}})));
                    }
                    if !strata.never_goes.load(Ordering::SeqCst) {
                        strata.loaded.store(false, Ordering::SeqCst);
                    }
                    (axum::http::StatusCode::OK, axum::Json(json!({"unloaded": true})))
                }),
            )
            .with_state(state.clone());
        let url = serve(app).await;
        let strata = |url: &str| LlmServer::new(LlmProvider::Strata, url, Some("sk-strata-1".to_string()), &http());
        let wire_of = |server: &LlmServer| match &server.wire {
            Wire::Anthropic { http, endpoint } => (http.clone(), endpoint.clone()),
            _ => unreachable!("Strata is spoken to as Anthropic is"),
        };
        assert!(LlmProvider::Strata.unloads() && LlmProvider::Strata.speaks_anthropic() && LlmProvider::of("strata") == Some(LlmProvider::Strata));
        assert!(!LlmProvider::Anthropic.unloads() && server(LlmProvider::Anthropic, &url, None).release("m").await == Release::NoWay, "an Anthropic row has no way to let go");

        // Busy: refused with the status, and the model stays.
        state.busy.store(true, Ordering::SeqCst);
        assert_eq!(strata(&url).release("m").await, Release::Refused(StatusCode::CONFLICT));
        assert!(state.loaded.load(Ordering::SeqCst));

        // Accepted but never gone: the checks end in `StillLoaded`.
        state.busy.store(false, Ordering::SeqCst);
        state.never_goes.store(true, Ordering::SeqCst);
        let (client, endpoint) = wire_of(&strata(&url));
        let quick = crate::strata::Checks { count: 3, pause: Duration::from_millis(1) };
        assert_eq!(crate::strata::unload(&client, &endpoint, "m", quick, quick).await, Release::StillLoaded);

        // The ordinary case: one unload, `{}` as JSON with the bearer, then gone.
        state.never_goes.store(false, Ordering::SeqCst);
        state.unloads.store(0, Ordering::SeqCst);
        state.seen.lock().unwrap().clear();
        assert_eq!(strata(&url).release("m").await, Release::Gone);
        assert_eq!(state.unloads.load(Ordering::SeqCst), 1);
        let seen = state.seen.lock().unwrap().clone();
        assert_eq!(seen[0].0.as_deref(), Some("Bearer sk-strata-1"));
        assert_eq!(seen[0].1.as_deref(), Some("application/json"));
        assert_eq!(seen[0].2, json!({}));

        // Already gone: nothing is sent. A `/v1` on the row's URL is the same server.
        assert_eq!(strata(&format!("{url}/v1")).release("m").await, Release::Gone);
        assert_eq!(state.unloads.load(Ordering::SeqCst), 1, "a model that is not loaded is sent no unload");

        // A server that does not answer is not "gone".
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = closed.local_addr().unwrap();
        drop(closed);
        assert_eq!(strata(&format!("http://{address}")).release("m").await, Release::Unlisted);

        // The arbiter's unload (model-switch-unload-refused-2026-12-02.md). A Strata whose engine
        // starts says `loaded: false` and is busy: the admin's unload takes the `/health` and sends
        // nothing; the arbiter's is sent, with `?wait=`, whatever `/health` says.
        state.loaded.store(false, Ordering::SeqCst);
        state.busy.store(true, Ordering::SeqCst);
        state.unloads.store(0, Ordering::SeqCst);
        assert_eq!(strata(&url).release("m").await, Release::Gone);
        assert_eq!(state.unloads.load(Ordering::SeqCst), 0);
        // A Strata that does not wait (it answers `409` at once): no room yet.
        assert!(!strata(&url).release_model("m").await);
        assert_eq!(state.unloads.load(Ordering::SeqCst), 1);
        assert_eq!(*state.queries.lock().unwrap().last().unwrap(), Some(format!("wait={}", STRATA_ROOM_WAIT.as_secs())));
        // One that waits for the turn in hand lets go: room.
        state.waits.store(true, Ordering::SeqCst);
        assert!(strata(&url).release_model("m").await);
        assert!(!state.busy.load(Ordering::SeqCst));
        // Nothing loaded nor starting: sent all the same, and room.
        state.waits.store(false, Ordering::SeqCst);
        assert!(strata(&url).release_model("m").await);
        assert_eq!(state.unloads.load(Ordering::SeqCst), 3);
        // A server that does not answer holds nothing the arbiter can wait for: room, as before.
        assert!(strata(&format!("http://{address}")).release_model("m").await);
        // Accepted, and still loaded after every check: no room.
        state.loaded.store(true, Ordering::SeqCst);
        state.never_goes.store(true, Ordering::SeqCst);
        let (client, endpoint) = wire_of(&strata(&url));
        assert_eq!(crate::strata::unload_for_room(&client, &endpoint, "m", Duration::from_secs(1), quick, quick).await, Release::StillLoaded);
    }

    /// A `strata` row whose URL is a llama-swap (strata-llama-swap-2026-11-28.md,
    /// #21): `/health` is a plain `OK`, so `/running` says what is held (by the
    /// config's names; a `stopped` entry is not held), and the row's model alone
    /// is unloaded through `POST /api/models/unload/<model>` with the row's key.
    /// A model it does not run is sent nothing; `/v1/unload` and `GET /unload`
    /// (every model) are never sent.
    #[tokio::test]
    async fn a_strata_row_behind_llama_swap_unloads_its_model_alone() {
        use axum::routing::{get, post};
        use std::sync::{Arc, Mutex};
        /// A request the server was sent: its path and `Authorization`.
        type Sent = (String, Option<String>);
        #[derive(Clone, Default)]
        struct Swap {
            /// (model, state) of `/running`.
            running: Arc<Mutex<Vec<(String, String)>>>,
            /// What was sent to it other than `/health` and `/running`: path, `Authorization`.
            sent: Arc<Mutex<Vec<Sent>>>,
            /// It answers the unload, and keeps the model.
            never_goes: Arc<Mutex<bool>>,
        }
        let state = Swap::default();
        *state.running.lock().unwrap() = vec![("inkling-2-mini".into(), "ready".into()), ("qwen-next".into(), "ready".into()), ("old".into(), "stopped".into())];
        let app = axum::Router::new()
            .route("/health", get(|| async { "OK" }))
            .route(
                "/running",
                get(|axum::extract::State(swap): axum::extract::State<Swap>| async move {
                    let running: Vec<Value> = swap.running.lock().unwrap().iter().map(|(model, state)| json!({"model": model, "state": state, "cmd": "server.py", "ttl": 0})).collect();
                    axum::Json(json!({"running": running}))
                }),
            )
            .route(
                "/api/models/unload/*model",
                post(|axum::extract::State(swap): axum::extract::State<Swap>, axum::extract::Path(model): axum::extract::Path<String>, headers: axum::http::HeaderMap| async move {
                    let bearer = headers.get("authorization").and_then(|value| value.to_str().ok()).map(str::to_string);
                    swap.sent.lock().unwrap().push((format!("/api/models/unload/{model}"), bearer));
                    if !*swap.never_goes.lock().unwrap() {
                        swap.running.lock().unwrap().retain(|(name, _)| *name != model);
                    }
                    "OK"
                }),
            )
            .fallback(|axum::extract::State(swap): axum::extract::State<Swap>, uri: axum::http::Uri| async move {
                swap.sent.lock().unwrap().push((uri.path().to_string(), None));
                (StatusCode::NOT_FOUND, "404 page not found")
            })
            .with_state(state.clone());
        let url = serve(app).await;
        let row = |url: &str| LlmServer::new(LlmProvider::Strata, url, Some("sk-swap".to_string()), &http());

        // What it holds: the running models by name, not the stopped one; each row's own name.
        assert_eq!(row(&url).resident(Duration::from_secs(5)).await, Resident::Models { loaded: vec!["inkling-2-mini".into(), "qwen-next".into()], single: false });

        // The row's model alone goes, with the bearer; the other stays.
        assert_eq!(row(&url).release("inkling-2-mini").await, Release::Gone);
        assert_eq!(*state.sent.lock().unwrap(), [("/api/models/unload/inkling-2-mini".to_string(), Some("Bearer sk-swap".to_string()))]);
        assert_eq!(state.running.lock().unwrap().iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["qwen-next", "old"]);

        // Not running (nor `stopped`): nothing is sent. A `/v1` on the row's URL is the same server.
        assert_eq!(row(&format!("{url}/v1")).release("inkling-2-mini").await, Release::Gone);
        assert_eq!(row(&url).release("old").await, Release::Gone);
        assert_eq!(state.sent.lock().unwrap().len(), 1, "a model that is not running is sent no unload");

        // Accepted but never gone.
        *state.never_goes.lock().unwrap() = true;
        let (client, endpoint) = match &row(&url).wire {
            Wire::Anthropic { http, endpoint } => (http.clone(), endpoint.clone()),
            _ => unreachable!("Strata is spoken to as Anthropic is"),
        };
        let quick = crate::strata::Checks { count: 3, pause: Duration::from_millis(1) };
        assert_eq!(crate::strata::unload(&client, &endpoint, "qwen-next", quick, quick).await, Release::StillLoaded);
        assert!(state.sent.lock().unwrap().iter().all(|(path, _)| path.starts_with("/api/models/unload/")), "no /v1/unload, no GET /unload");

        // A llama-swap that refuses (a wrong key) says so.
        let refusing = axum::Router::new()
            .route("/health", get(|| async { "OK" }))
            .route("/running", get(|| async { axum::Json(json!({"running": [{"model": "m", "state": "ready"}]})) }))
            .route("/api/models/unload/*model", post(|| async { (StatusCode::UNAUTHORIZED, "unauthorized: invalid or missing API key") }));
        assert_eq!(row(&serve(refusing).await).release("m").await, Release::Refused(StatusCode::UNAUTHORIZED));

        // A server whose `/health` is not JSON and has no `/running` says nothing it can be read by.
        let neither = axum::Router::new().route("/health", get(|| async { "OK" }));
        let neither = serve(neither).await;
        assert_eq!(row(&neither).release("m").await, Release::Unlisted);
        assert_eq!(row(&neither).resident(Duration::from_secs(5)).await, Resident::Unreachable);

        // A name that is not a URL's own is escaped, and a `/` is kept.
        let names = Arc::new(Mutex::new(Vec::new()));
        let swap = axum::Router::new()
            .route("/health", get(|| async { "OK" }))
            .route("/running", get(|| async { axum::Json(json!({"running": [{"model": "org/m q4", "state": "starting"}]})) }))
            .route(
                "/api/models/unload/*model",
                post({
                    let names = names.clone();
                    move |uri: axum::http::Uri| async move {
                        names.lock().unwrap().push(uri.path().to_string());
                        "OK"
                    }
                }),
            );
        let swap = serve(swap).await;
        let quick_server = crate::strata::unload(&client, &crate::openai_compat::Endpoint { base_url: swap, api_key: None }, "org/m q4", quick, quick).await;
        assert_eq!(quick_server, Release::StillLoaded, "a `starting` model is held");
        assert_eq!(*names.lock().unwrap(), ["/api/models/unload/org/m%20q4"]);
    }

    /// Ollama's list is `models[].name` of `/api/tags`; which of them are in
    /// memory is `/api/ps`'s (`:latest` and the bare name are one model), and
    /// said only when `/api/ps` answers.
    #[tokio::test]
    async fn an_ollama_list_says_loaded_from_ps() {
        use axum::routing::get;
        let tags = json!({"models": [{"name": "gemma4:e4b", "size": 1}, {"name": "qwen3:latest"}, {"model": "phi4"}]});
        let app = axum::Router::new()
            .route("/api/tags", get({ let tags = tags.clone(); move || { let tags = tags.clone(); async move { axum::Json(tags) } } }))
            .route("/api/ps", get(|| async { axum::Json(json!({"models": [{"name": "qwen3:latest"}]})) }));
        let url = serve(app).await;
        let list = server(LlmProvider::Ollama, &url, None).list_models().await.unwrap();
        assert_eq!(
            list.models,
            [ListedModel { id: "gemma4:e4b".into(), loaded: Some(false), ..Default::default() }, ListedModel { id: "qwen3:latest".into(), loaded: Some(true), ..Default::default() }, ListedModel { id: "phi4".into(), loaded: Some(false), ..Default::default() }]
        );
        assert_eq!(list.router_mode, None);
        let no_ps = axum::Router::new().route("/api/tags", get(move || { let tags = tags.clone(); async move { axum::Json(tags) } }));
        let url = serve(no_ps).await;
        let list = server(LlmProvider::Ollama, &url, None).list_models().await.unwrap();
        assert!(list.models.iter().all(|model| model.loaded.is_none()), "no `/api/ps`, nothing is said");
    }

    /// A refusal says the status line and nothing of what the server wrote (a
    /// wrong key may be echoed there, partly masked); a server that is not up is
    /// told by the client's words, which hold no header; a list that is not
    /// one, or is past its limit, is unreadable and is not cut.
    #[tokio::test]
    async fn a_list_that_fails_says_why_and_never_the_key() {
        use crate::http::ListFailure;
        use axum::routing::get;
        let key = "sk-LEAK-ME-12345";
        let echoing = axum::Router::new().route("/v1/models", get(move || async move {
            (axum::http::StatusCode::UNAUTHORIZED, axum::Json(json!({"error": {"message": format!("Incorrect API key provided: {key}")}})))
        }));
        let url = format!("{}/v1", serve(echoing).await);
        for provider in [LlmProvider::OpenAi, LlmProvider::Anthropic] {
            let url = if provider == LlmProvider::OpenAi { url.clone() } else { url.trim_end_matches("/v1").to_string() };
            let failure = server(provider, &url, Some(key)).list_models().await.unwrap_err();
            assert_eq!(failure, ListFailure::Refused { status: 401, line: "HTTP 401 Unauthorized".to_string() }, "{provider:?}");
            assert!(!format!("{failure:?}{failure}").contains("LEAK"));
        }

        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = closed.local_addr().unwrap();
        drop(closed);
        let failure = server(LlmProvider::OpenAi, &format!("http://{address}/v1"), Some(key)).list_models().await.unwrap_err();
        assert!(matches!(&failure, ListFailure::Unreachable(error) if !error.contains("LEAK")), "{failure:?}");

        let html = axum::Router::new().route("/v1/models", get(|| async { "<html>not a list</html>" }));
        let url = format!("{}/v1", serve(html).await);
        assert!(matches!(server(LlmProvider::OpenAi, &url, None).list_models().await, Err(ListFailure::Unreadable(_))));

        // An endless body is read to the limit and refused, not read for ever.
        let endless = crate::http::endless_server::serve().await;
        let url = format!("{}/v1", endless.url);
        let failure = crate::http::endless_server::within(server(LlmProvider::OpenAi, &url, None).list_models()).await.unwrap_err();
        assert!(matches!(failure, ListFailure::Unreadable(_)), "{failure:?}");
        endless.assert_read_at_most(crate::http::AI_MODEL_LIST_MAX_BYTES);
    }

    /// A llama-server in router mode (model-facts-from-backend-2026-11-22.md):
    /// the window and the images of a model come from its `GET /models`
    /// whether the model is loaded or not (`meta.n_ctx`, then the model's own
    /// `/props`, then the launch arguments), and the thinking switch and the
    /// tools from the model's own `/props`. Nobody loads a model to find out:
    /// every `/props?model=` says `autoload=false`, a call's too. The round
    /// keeps a miss a minute; a call keeps none, so the model a call loaded is
    /// heard of by the next call. The list and the router's own `/props` are
    /// asked once a minute for all its models.
    #[tokio::test]
    async fn a_routers_models_are_heard_one_by_one_and_none_is_loaded() {
        use axum::http::{HeaderMap, Uri};
        use axum::routing::get;
        use std::sync::atomic::{AtomicBool, Ordering};
        let asked = Asked::default();
        let resting_loaded = std::sync::Arc::new(AtomicBool::new(false));
        let (a, b, loaded_now) = (asked.clone(), asked.clone(), resting_loaded.clone());
        let app = axum::Router::new()
            .route("/props", get(move |uri: Uri, headers: HeaderMap| { let (a, loaded_now) = (a.clone(), loaded_now.clone()); async move {
                noting(&a, &uri, &headers);
                let query = uri.query().unwrap_or_default().to_string();
                let (status, body) = if !query.contains("model=") {
                    (200, json!({"role": "router", "default_generation_settings": {"params": {}, "n_ctx": 0}}))
                } else if query.contains("model=loaded") {
                    (200, json!({"default_generation_settings": {"n_ctx": 8192}, "modalities": {"vision": true}, "chat_template": "{% if enable_thinking %}", "chat_template_caps": {"supports_tools": true, "supports_tool_calls": true}}))
                } else if query.contains("model=resting") && loaded_now.load(Ordering::SeqCst) {
                    (200, json!({"default_generation_settings": {"n_ctx": 32768}, "modalities": {"vision": true}, "chat_template": "plain"}))
                } else {
                    (400, json!({"error": {"message": "model is not loaded"}}))
                };
                (axum::http::StatusCode::from_u16(status).unwrap(), axum::Json(body))
            }}))
            .route("/v1/models", get(move |uri: Uri, headers: HeaderMap| { let b = b.clone(); async move {
                noting(&b, &uri, &headers);
                axum::Json(json!({"data": [
                    // Loaded, on a llama.cpp that lists no `meta` for it: its `/props`, before its arguments.
                    {"id": "loaded", "context_length": 131072, "status": {"value": "loaded", "args": ["--ctx-size", "16384", "--parallel", "1"]}},
                    // Not loaded, not patched: its arguments, shared by its slots.
                    {"id": "resting", "context_length": 262144, "architecture": {"input_modalities": ["text", "image"]},
                     "status": {"value": "unloaded", "args": ["--ctx-size", "65536", "--parallel", "2"]}},
                    // Not loaded, patched (Gemma-V100, Bonsai2-V100): its `meta.n_ctx`, before its arguments.
                    {"id": "patched", "context_length": 262144, "meta": {"n_ctx": 16384}, "architecture": {"input_modalities": ["text"]},
                     "status": {"value": "unloaded", "args": ["--ctx-size", "65536", "--parallel", "1"]}}
                ]}))
            }}));
        let url = format!("{}/v1", serve(app).await);
        let catalog = ModelCatalog::new(NoPull);
        let client = |model: &str| LlmClient::new(&row(json!({"service": "openai", "url": url, "model": model, "api_key": "rk"})), &http());

        let loaded = client("loaded").facts_without_pull(&catalog).await.unwrap();
        assert_eq!((loaded.context_length, loaded.images, loaded.tools), (Some(8192), Some(true), Some(true)));
        assert_eq!(loaded.thinking, ThinkingFacts { support: Some(ThinkingSupport::Toggle), wire: Some(ThinkingWire::ChatTemplateKwargs) });

        let patched = client("patched").facts_without_pull(&catalog).await.unwrap();
        assert_eq!((patched.context_length, patched.images, patched.thinking.support), (Some(16384), Some(false), None));

        let resting = client("resting").facts_without_pull(&catalog).await.unwrap();
        assert_eq!((resting.context_length, resting.images, resting.thinking.support), (Some(32768), Some(true), None), "the switch is the template's, unheard");
        assert_eq!(resting.thinking.wire, Some(ThinkingWire::ChatTemplateKwargs), "and the way it was spoken to before");

        // A call does not load it either, and keeps no miss: once loaded, the next call hears it.
        let called = client("resting").facts(&catalog).await.unwrap();
        assert_eq!(called.thinking.support, None);
        resting_loaded.store(true, Ordering::SeqCst);
        let called = client("resting").facts(&catalog).await.unwrap();
        assert_eq!((called.context_length, called.thinking.support), (Some(32768), Some(ThinkingSupport::Unsupported)));

        let asked = asked.lock().unwrap();
        assert!(asked.iter().all(|(uri, _, _)| !uri.starts_with("/props?") || uri.ends_with("&autoload=false")), "nothing is loaded: {asked:?}");
        assert_eq!(asked.iter().filter(|(uri, _, _)| uri == "/props?model=resting&autoload=false").count(), 3, "the round's miss is kept; a call's is not");
        assert!(asked.iter().all(|(_, bearer, _)| bearer.as_deref() == Some("Bearer rk")), "the row's key goes with each");
        assert_eq!(asked.iter().filter(|(uri, _, _)| uri == "/props").count(), 1, "the router's own `/props` is kept a minute for all of them");
        assert_eq!(asked.iter().filter(|(uri, _, _)| uri == "/v1/models").count(), 1, "and its list");
    }

}
