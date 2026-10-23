use serde::{Deserialize, Serialize};

/// Default resource group for AI endpoints. Groups are admin-defined labels
/// (gpu1, remote1, ...); endpoints sharing a group never run concurrently.
pub const DEFAULT_AI_ENDPOINT_GROUP: &str = "gpu1";
/// Group an `openai` or `anthropic` row gets when the operator leaves it blank
/// (`LlmProvider::default_group`).
pub const DEFAULT_OPENAI_ENDPOINT_GROUP: &str = "cloud";
/// The most calls a row may be set to take at once (`AiEndpoint::max_parallel`).
pub const MAX_PARALLEL_CALLS: u32 = 64;
/// `temperature` sent for an LLM row unless the operator blanks the setting
/// (some reasoning models reject the field).
pub const DEFAULT_LLM_TEMPERATURE: &str = "0.2";

pub use crate::llm::LlmProvider;
pub use crate::thinking::{ThinkingLevel, ThinkingSupport, ThinkingWire};

/// One AI service endpoint: which model service it is, where it listens,
/// and which physical resource (group) it occupies while working.
///
/// LLM rows (`ollama` / `openai` / `anthropic`) are **one row = one model**: the same URL
/// appears once per model it should serve, each row carrying its own
/// `model`, an `id` the chat switcher refers to, the `caption` checkbox for
/// RAG indexing and the `chat_default` radio (llm-model-rows-2026-09-20.md).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(optional_fields))]
pub struct AiEndpoint {
    pub service: String,
    pub url: String,
    pub group: String,
    /// Credential for `openai` rows (cloud APIs, or a llama-server started
    /// with `--api-key`) and `anthropic` rows (Anthropic's `x-api-key`). Never
    /// attached to any other service, and the internal token is never
    /// attached to those rows: the two
    /// credentials must not cross (openai-compatible-chat-provider-2026-09-19.md §5,
    /// `LlmProvider::takes_api_key`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// LLM rows: the one model this row serves (Ollama model name, or the
    /// id an OpenAI-compatible server lists at `GET /models`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// LLM rows: stable identifier for the chat switcher and the browser's
    /// saved choice. The UI generates one on add; rows without one (TOML)
    /// get a deterministic id from service, url and model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// LLM rows: display name. Empty = `model @ group` (the group names the
    /// backend the row runs on: gpu1, remote1, cloud, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// LLM rows: use this model for RAG index captions (several may be
    /// checked; the batch picks one whose group is free).
    #[serde(default)]
    pub caption: bool,
    /// LLM rows: the chat model unless the user switches. At most one row.
    #[serde(default)]
    pub chat_default: bool,
    /// LLM rows: sampling temperature as text. Absent = the default
    /// (`DEFAULT_LLM_TEMPERATURE`); empty string = do not send the field
    /// (reasoning models that reject it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<String>,
    /// LLM rows: the context window in tokens. An Ollama is asked for this
    /// window (`num_ctx`); absent, for the model's own inside
    /// `AI_OLLAMA_NUM_CTX_MIN`..`MAX`. A hosted API has nowhere to ask for it,
    /// so this is the window its gauge counts against (llama-server's
    /// `/props` still wins when it answers); absent, the chat hides its ring
    /// rather than guess a share of an unknown window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    /// LLM rows: whether the model takes images, for a server that cannot be
    /// asked (a hosted API). Absent = what the server says; a server that
    /// says nothing takes images on a row checked for captions only
    /// (`LlmClient::image_capability`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    /// LLM rows: whether what the chat's read tools return waits for the
    /// user's click before it goes to this row's model
    /// (security-review-fixes-2026-10-06.md SR-25). Absent = on for a row on
    /// another node (`RowReach::OtherNode`), off otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_reads: Option<bool>,
    /// LLM rows: how the model thinks (chat-features-2026-10-22.md T).
    /// Absent (`auto`) = what its server says. A value this build does not
    /// know costs the field, not the row (`parse_ai_endpoints`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSupport>,
    /// LLM rows: how deeply a thinking model thinks. Absent = the server's
    /// default. The admin's, never the user's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<ThinkingLevel>,
    /// LLM rows of a family with more than one way to say it
    /// (`LlmProvider::thinking_wires`); one of another family is dropped.
    /// Absent = what the server shows, else the family's first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_wire: Option<ThinkingWire>,
    /// LLM rows: how many calls the row takes at once (chat-features-2026-10-22.md
    /// L). Absent = 1 for every family and group: the admin raises it for a
    /// server known to take more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_parallel: Option<u32>,
}

/// Services whose rows are LLM model rows.
pub fn is_llm_service(service: &str) -> bool {
    LlmProvider::of(service).is_some()
}

/// Deterministic id for an LLM row that has none: the first 12 hex digits of
/// `sha256(service|url|model)`. Stable across boots and parses, so a row
/// written in TOML keeps its identity without anyone storing one.
pub fn derive_llm_row_id(service: &str, url: &str, model: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(service.trim().to_ascii_lowercase().as_bytes());
    hasher.update(b"|");
    hasher.update(url.trim().trim_end_matches('/').as_bytes());
    hasher.update(b"|");
    hasher.update(model.trim().as_bytes());
    let digest = hasher.finalize();
    digest.iter().take(6).map(|byte| format!("{byte:02x}")).collect()
}

impl AiEndpoint {
    /// A row with only the three original fields.
    pub fn new(service: &str, url: &str, group: &str) -> Self {
        Self {
            service: service.to_string(),
            url: url.to_string(),
            group: group.to_string(),
            api_key: None,
            model: None,
            id: None,
            label: None,
            caption: false,
            chat_default: false,
            temperature: None,
            context_length: None,
            images: None,
            confirm_reads: None,
            thinking: None,
            thinking_level: None,
            thinking_wire: None,
            max_parallel: None,
        }
    }

    pub fn is_llm(&self) -> bool {
        is_llm_service(&self.service)
    }

    /// The key to send to an `openai` or `anthropic` row: the row's own, else
    /// the family's environment fallback (`LlmProvider::api_key_env`) for
    /// env-only deployments. Note the fallback applies to every row of the
    /// family without a key of its own.
    pub fn bearer_token(&self) -> Option<String> {
        if !LlmProvider::of(&self.service).is_some_and(LlmProvider::takes_api_key) {
            return None;
        }
        let fallback = LlmProvider::of(&self.service)?.api_key_env()?;
        self.api_key.clone().or_else(|| crate::env::env_optional_string(fallback))
    }
}

/// Whether a row can be used: a service this build knows, and a URL.
fn row_is_usable(endpoint: &AiEndpoint) -> bool {
    !endpoint.url.trim().is_empty() && crate::ai_services::names().contains(&endpoint.service.trim().to_lowercase().as_str())
}

/// Each row as the rest of the backend reads it: trimmed, the group and the
/// id filled in, the fields its service does not take cleared, and one chat
/// default (the first row that claims it, and only a row with a model).
pub fn normalize_ai_endpoints(rows: Vec<AiEndpoint>) -> Vec<AiEndpoint> {
    let trimmed = |value: Option<String>| value.map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    let mut seen_default = false;
    rows.into_iter()
        .map(|mut endpoint| {
            endpoint.service = endpoint.service.trim().to_lowercase();
            endpoint.url = endpoint.url.trim().trim_end_matches('/').to_string();
            endpoint.group = endpoint.group.trim().to_string();
            endpoint.api_key = trimmed(endpoint.api_key);
            let provider = LlmProvider::of(&endpoint.service);
            if !provider.is_some_and(LlmProvider::takes_api_key) {
                endpoint.api_key = None;
            }
            if endpoint.group.is_empty() {
                endpoint.group = provider.map_or(DEFAULT_AI_ENDPOINT_GROUP, LlmProvider::default_group).to_string();
            }
            endpoint.model = trimmed(endpoint.model);
            endpoint.label = trimmed(endpoint.label);
            endpoint.id = trimmed(endpoint.id);
            endpoint.temperature = endpoint.temperature.map(|text| text.trim().to_string());
            if endpoint.is_llm() {
                if endpoint.id.is_none() {
                    if let Some(model) = endpoint.model.as_deref() {
                        endpoint.id = Some(derive_llm_row_id(&endpoint.service, &endpoint.url, model));
                    }
                }
            } else {
                // Model fields mean nothing on a whisper / OCR / face / clip row.
                endpoint.model = None;
                endpoint.id = None;
                endpoint.label = None;
                endpoint.caption = false;
                endpoint.chat_default = false;
                endpoint.temperature = None;
                endpoint.context_length = None;
                endpoint.images = None;
                endpoint.confirm_reads = None;
                endpoint.thinking = None;
                endpoint.thinking_level = None;
                endpoint.max_parallel = None;
            }
            endpoint.max_parallel = endpoint.max_parallel.filter(|limit| *limit > 1).map(|limit| limit.min(MAX_PARALLEL_CALLS));
            if !provider.is_some_and(|provider| endpoint.thinking_wire.is_some_and(|wire| provider.thinking_wires().contains(&wire))) {
                endpoint.thinking_wire = None;
            }
            if endpoint.chat_default {
                if seen_default || endpoint.model.is_none() {
                    endpoint.chat_default = false;
                } else {
                    seen_default = true;
                }
            }
            endpoint
        })
        .collect()
}

/// The rows of a table from the environment or the settings database, row
/// by row: one with a wrong type (a number where a string goes) costs that
/// row, not the table (PA-115), and so does one naming no service this
/// build knows or no URL. Each dropped row is said.
pub fn parse_ai_endpoints(spec: &str) -> Vec<AiEndpoint> {
    let rows = match serde_json::from_str::<Vec<serde_json::Value>>(spec) {
        Ok(rows) => rows,
        Err(error) => {
            if !spec.trim().is_empty() {
                tracing::warn!(%error, "the AI endpoint table is not a JSON array; ignored");
            }
            Vec::new()
        }
    };
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(index, mut row)| {
            drop_unknown_choices(&mut row);
            (index, row)
        })
        .filter_map(|(index, row)| match serde_json::from_value::<AiEndpoint>(row) {
            Ok(endpoint) if row_is_usable(&endpoint) => Some(endpoint),
            Ok(_) => {
                tracing::warn!(row = index, "an AI endpoint row names no known service or no URL; that row is ignored");
                None
            }
            Err(error) => {
                tracing::warn!(row = index, %error, "an AI endpoint row is malformed; that row is ignored");
                None
            }
        })
        .collect();
    normalize_ai_endpoints(rows)
}

/// A row's choices of how its model thinks that this build does not know
/// (a typo, a value of a later version, `auto`) are taken out, so they cost
/// the field and not the row.
fn drop_unknown_choices(row: &mut serde_json::Value) {
    fn known<T: serde::de::DeserializeOwned>(value: &serde_json::Value) -> bool {
        serde_json::from_value::<T>(value.clone()).is_ok()
    }
    let Some(object) = row.as_object_mut() else {
        return;
    };
    let mut drop_unless = |key: &str, is_known: fn(&serde_json::Value) -> bool| {
        if object.get(key).is_some_and(|value| !is_known(value)) {
            object.remove(key);
        }
    };
    drop_unless("thinking", known::<ThinkingSupport>);
    drop_unless("thinking_level", known::<ThinkingLevel>);
    drop_unless("thinking_wire", known::<ThinkingWire>);
}

/// What is wrong with the rows of a table sent to be saved: each needs a
/// service this build knows and a URL (that there is a row at all is the
/// setting's own check).
pub fn check_ai_endpoints(rows: &[AiEndpoint], errors: &mut Vec<crate::settings::SettingError>) {
    use crate::settings::{Invalid, SettingError};
    for (index, row) in rows.iter().enumerate() {
        if !crate::ai_services::names().contains(&row.service.as_str()) {
            errors.push(SettingError::new(format!("ai_endpoints.{index}.service"), Invalid::Malformed));
        }
        if row.url.trim().is_empty() {
            errors.push(SettingError::new(format!("ai_endpoints.{index}.url"), Invalid::Required));
        }
    }
}

/// An LLM row as the chat and caption code use it: the row's own model,
/// resolved id and label, and the parsed temperature. It is called through
/// `common::llm::LlmClient`.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmModel {
    pub id: String,
    pub provider: LlmProvider,
    pub url: String,
    pub group: String,
    pub api_key: Option<String>,
    pub model: String,
    pub label: String,
    pub caption: bool,
    pub chat_default: bool,
    /// `None` = do not send `temperature`.
    pub temperature: Option<f64>,
    /// See [`AiEndpoint::context_length`].
    pub context_length: Option<u64>,
    /// See [`AiEndpoint::images`].
    pub images: Option<bool>,
    /// See [`AiEndpoint::confirm_reads`], with the default applied.
    pub confirm_reads: bool,
    /// See [`AiEndpoint::thinking`]; `None` = what the server says.
    pub thinking: Option<ThinkingSupport>,
    /// See [`AiEndpoint::thinking_level`].
    pub thinking_level: Option<ThinkingLevel>,
    /// See [`AiEndpoint::thinking_wire`]; `None` = what the server shows.
    pub thinking_wire: Option<ThinkingWire>,
    /// See [`AiEndpoint::max_parallel`], with the default applied.
    pub max_parallel: usize,
}

impl LlmModel {
    fn from_endpoint(endpoint: &AiEndpoint) -> Option<Self> {
        if !endpoint.is_llm() {
            return None;
        }
        let model = endpoint.model.as_deref()?.trim().to_string();
        if model.is_empty() {
            return None;
        }
        let provider = LlmProvider::of(&endpoint.service)?;
        let temperature = match endpoint.temperature.as_deref() {
            None => DEFAULT_LLM_TEMPERATURE.parse::<f64>().ok(),
            Some(text) if text.trim().is_empty() => None,
            Some(text) => text.trim().parse::<f64>().ok(),
        };
        Some(Self {
            id: endpoint
                .id
                .clone()
                .unwrap_or_else(|| derive_llm_row_id(&endpoint.service, &endpoint.url, &model)),
            provider,
            url: endpoint.url.clone(),
            group: endpoint.group.clone(),
            api_key: endpoint.bearer_token(),
            label: endpoint
                .label
                .clone()
                .unwrap_or_else(|| format!("{model} @ {}", endpoint.group)),
            model,
            caption: endpoint.caption,
            chat_default: endpoint.chat_default,
            temperature,
            context_length: endpoint.context_length.filter(|tokens| *tokens > 0),
            images: endpoint.images,
            confirm_reads: endpoint
                .confirm_reads
                .unwrap_or_else(|| row_reach(&endpoint.url) == RowReach::OtherNode),
            thinking: endpoint.thinking,
            thinking_level: endpoint.thinking_level,
            thinking_wire: endpoint.thinking_wire.filter(|wire| provider.thinking_wires().contains(wire)),
            max_parallel: endpoint.max_parallel.map_or(1, |limit| limit.clamp(1, MAX_PARALLEL_CALLS) as usize),
        })
    }

    /// The row as an endpoint again (for code that still takes `AiEndpoint`).
    pub fn to_endpoint(&self) -> AiEndpoint {
        let mut endpoint = AiEndpoint::new(self.provider.as_str(), &self.url, &self.group);
        endpoint.api_key = self.api_key.clone();
        endpoint.model = Some(self.model.clone());
        endpoint.id = Some(self.id.clone());
        endpoint.label = Some(self.label.clone());
        endpoint.caption = self.caption;
        endpoint.chat_default = self.chat_default;
        endpoint.temperature = Some(self.temperature.map(|value| value.to_string()).unwrap_or_default());
        endpoint.context_length = self.context_length;
        endpoint.images = self.images;
        endpoint.confirm_reads = Some(self.confirm_reads);
        endpoint.thinking = self.thinking;
        endpoint.thinking_level = self.thinking_level;
        endpoint.thinking_wire = self.thinking_wire;
        endpoint.max_parallel = (self.max_parallel > 1).then_some(self.max_parallel as u32);
        endpoint
    }

    /// Where the row's server is (`row_reach`).
    pub fn reach(&self) -> RowReach {
        row_reach(&self.url)
    }

    /// Whether `other` is served from the same scheme, host and port.
    pub fn same_origin(&self, other: &LlmModel) -> bool {
        match (url::Url::parse(self.url.trim()), url::Url::parse(other.url.trim())) {
            (Ok(mine), Ok(theirs)) => mine.origin() == theirs.origin(),
            _ => false,
        }
    }
}

/// Where a model row's server is, as far as its URL tells
/// (security-review-fixes-2026-10-06.md SR-25, SR-45). What a row is given (the
/// user's files, when the chat reads them) goes there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowReach {
    /// A loopback host: this machine.
    ThisMachine,
    /// A private address, or a name on the local network: another node of
    /// this deployment (an AI node behind its gateway, a GPU box).
    OtherNode,
    /// A public address, or a dotted name outside the private suffixes: a
    /// hosted API.
    HostedApi,
}

/// Name endings that stay on a private network (mDNS, home and Tailscale
/// names, the reserved `.internal`).
const PRIVATE_NAME_SUFFIXES: &[&str] = &[".local", ".lan", ".internal", ".home.arpa", ".localdomain", ".ts.net"];

/// `RowReach` from a row's URL. A guess from the URL alone (no lookup): a
/// dotted name it cannot place counts as a hosted API, the side that sends
/// less, and an admin who runs a node under a public name sees that node
/// treated as one.
pub fn row_reach(url: &str) -> RowReach {
    use std::net::IpAddr;
    let ip_reach = |ip: IpAddr| {
        let loopback = match ip {
            IpAddr::V4(v4) => v4.is_loopback(),
            IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
        };
        if loopback {
            RowReach::ThisMachine
        } else if crate::egress_proxy::is_public_address(ip) {
            RowReach::HostedApi
        } else {
            RowReach::OtherNode
        }
    };
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return RowReach::HostedApi;
    };
    match parsed.host() {
        Some(url::Host::Ipv4(ip)) => ip_reach(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => ip_reach(IpAddr::V6(ip)),
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            if name == "localhost" || name.ends_with(".localhost") {
                RowReach::ThisMachine
            } else if !name.contains('.') || PRIVATE_NAME_SUFFIXES.iter().any(|suffix| name.ends_with(suffix)) {
                RowReach::OtherNode
            } else {
                RowReach::HostedApi
            }
        }
        None => RowReach::HostedApi,
    }
}

/// Every LLM row with a model, in table order.
pub fn llm_models(endpoints: &[AiEndpoint]) -> Vec<LlmModel> {
    endpoints.iter().filter_map(LlmModel::from_endpoint).collect()
}

/// The chat model when the user has not switched: the `chat_default` row,
/// else the first LLM row.
pub fn default_chat_model(models: &[LlmModel]) -> Option<&LlmModel> {
    models
        .iter()
        .find(|model| model.chat_default)
        .or_else(|| models.first())
}

/// Rows checked for RAG index captions, in table order.
pub fn caption_models(models: &[LlmModel]) -> Vec<&LlmModel> {
    models.iter().filter(|model| model.caption).collect()
}

/// Group of the default chat row, or the default group when the table has
/// no LLM row (what the batch workers then assume as well).
pub fn default_chat_group(endpoints: &[AiEndpoint]) -> String {
    let models = llm_models(endpoints);
    default_chat_model(&models)
        .map(|row| row.group.clone())
        .unwrap_or_else(|| DEFAULT_AI_ENDPOINT_GROUP.to_string())
}

pub fn find_llm_model<'a>(models: &'a [LlmModel], id: &str) -> Option<&'a LlmModel> {
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    models.iter().find(|model| model.id == id)
}


/// Default endpoint table: every service the setup can install, on this
/// host at its port of `deploy/ai-services.json`, sharing one group. An LLM
/// row serves the list's model for chat and captions (Ollama pulls it on
/// first use). Another host or model is a row of `AI_ENDPOINTS`, the one
/// place endpoints are configured.
pub fn default_ai_endpoints() -> Vec<AiEndpoint> {
    crate::ai_services::services()
        .iter()
        .filter(|service| service.install.is_some())
        .filter_map(|service| {
            let url = format!("http://127.0.0.1:{}", service.port?);
            let mut row = AiEndpoint::new(&service.name, &url, DEFAULT_AI_ENDPOINT_GROUP);
            if let Some(model) = service.model.as_deref() {
                row.id = Some(derive_llm_row_id(&service.name, &url, model));
                row.model = Some(model.to_string());
                row.chat_default = true;
                row.caption = true;
            }
            Some(row)
        })
        .collect()
}

/// The query of a call to the OCR worker (`/api/ai/ocr`, `/api/ai/load`,
/// `/api/ai/status?ensure_loaded=true`): the device setting (`ai_ocr_device`),
/// which the worker loads the OCR on. It goes with each call, so the admin
/// screen's choice reaches a worker on another node too
/// (architecture-review-ai-node-settings-2026-10-17.md).
pub fn ocr_device_query(device: &str) -> String {
    format!("device={}", url::form_urlencoded::byte_serialize(device.trim().as_bytes()).collect::<String>())
}

pub fn endpoints_for_service(endpoints: &[AiEndpoint], service: &str) -> Vec<AiEndpoint> {
    endpoints
        .iter()
        .filter(|endpoint| endpoint.service == service)
        .cloned()
        .collect()
}

/// The rows of every service that speaks `family`'s protocol, in table
/// order: what a caller of a heavy AI service (speech, stems, generation)
/// picks from, by the protocol and never by the engine's name
/// (chat-features-2026-10-22.md S).
pub fn endpoints_for_family(endpoints: &[AiEndpoint], family: crate::ai_services::Family) -> Vec<AiEndpoint> {
    endpoints
        .iter()
        .filter(|endpoint| crate::ai_services::family_of(&endpoint.service) == Some(family))
        .cloned()
        .collect()
}

/// What a backend is: the native store, a host folder, a Google Drive folder.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum BackendType {
    Object,
    Fs,
    Gdrive,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(optional_fields = nullable))]
pub struct BackendConfig {
    pub name: String,
    pub backend_type: BackendType,
    /// The host folder (`fs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The pools (`object`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_pools: Option<Vec<StoragePool>>,
    /// The OAuth client (`gdrive`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_client_id: Option<String>,
    /// The OAuth client's secret (`gdrive`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_client_secret: Option<String>,
    /// The refresh token of the sign-in (`gdrive`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_refresh_token: Option<String>,
    /// The folder mounted (`gdrive`); `root` when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_root_folder_id: Option<String>,
    /// A shared drive to mount from (`gdrive`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_shared_drive_id: Option<String>,
    /// Where the downloaded copies are kept (`gdrive`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_cache_dir: Option<String>,
    /// For "gdrive": how many GiB the downloaded copies may take (10 when
    /// unset); the least recently read go first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_cache_max_gb: Option<u64>,
    /// For "fs" and "gdrive", which keep no owner or ACL per entry: the owner
    /// every entry has (default root, uid 0) and its group (default the
    /// owner's uid).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_uid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_gid: Option<u32>,
    /// For "fs" and "gdrive": the ACL every entry carries, uid (or "*") to
    /// permissions. Unset, nobody but the owner and admins may see the
    /// backend (`storage::backend_access`, security-review-2026-10-06.md
    /// SR-17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acl: Option<std::collections::HashMap<String, Vec<crate::inode::Permission>>>,
}

impl BackendConfig {
    /// The native store at `/`, with one pool at `path`.
    pub fn native(path: &str) -> Self {
        Self {
            name: String::new(),
            backend_type: BackendType::Object,
            path: None,
            storage_pools: Some(vec![StoragePool { path: path.to_string(), group: "default".to_string() }]),
            google_client_id: None,
            google_client_secret: None,
            google_refresh_token: None,
            google_root_folder_id: None,
            google_shared_drive_id: None,
            google_cache_dir: None,
            google_cache_max_gb: None,
            owner_uid: None,
            owner_gid: None,
            acl: None,
        }
    }

    /// How many of `backends` are mounted at `/` (a name that is empty or
    /// only slashes): more than one is a configuration not to start with.
    pub fn root_mounts(backends: &[BackendConfig]) -> usize {
        backends.iter().filter(|b| b.name.trim().trim_matches('/').is_empty()).count()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct StoragePool {
    pub path: String,
    pub group: String,
}

#[cfg(test)]
mod ai_endpoint_tests {
    use super::*;

    #[test]
    fn openai_rows_keep_their_key_and_default_to_the_cloud_group() {
        let rows = parse_ai_endpoints(
            r#"[
                {"service":"ollama","url":"http://127.0.0.1:11434/","group":"gpu1","api_key":"leak"},
                {"service":"OpenAI","url":"https://api.openai.com/v1/","group":"","api_key":" sk-test "},
                {"service":"openai","url":"http://127.0.0.1:8080/v1","group":"gpu1"}
            ]"#,
        );
        assert_eq!(rows.len(), 3);
        // A key on a non-openai row is dropped: the internal token is that
        // row's credential and the two must not cross.
        assert_eq!(rows[0].api_key, None);
        assert_eq!(rows[1].service, "openai");
        assert_eq!(rows[1].url, "https://api.openai.com/v1");
        assert_eq!(rows[1].group, DEFAULT_OPENAI_ENDPOINT_GROUP);
        assert_eq!(rows[1].api_key.as_deref(), Some("sk-test"));
        // An explicit group (a local llama-server on the GPU) is kept.
        assert_eq!(rows[2].group, "gpu1");
        assert_eq!(rows[2].api_key, None);
        // Round trip: the key survives re-serialization, and rows without a
        // key do not grow an `api_key: null`.
        let json = serde_json::to_string(&rows).unwrap();
        assert!(json.contains("\"api_key\":\"sk-test\""));
        assert_eq!(json.matches("api_key").count(), 1);
    }

    /// PA-115: a malformed row costs that row, not the table.
    #[test]
    fn one_malformed_row_does_not_drop_the_others() {
        let rows = parse_ai_endpoints(
            r#"[
                {"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1"},
                {"service":"openai","url":"https://api.openai.com/v1","group":"cloud","caption":"yes"},
                {"service":"yomitoku","url":"http://127.0.0.1:8601","group":"gpu1"}
            ]"#,
        );
        let services: Vec<&str> = rows.iter().map(|row| row.service.as_str()).collect();
        assert_eq!(services, ["ollama", "yomitoku"]);
        assert!(parse_ai_endpoints("not json").is_empty());
    }

    #[test]
    fn unknown_services_are_still_dropped() {
        let rows = parse_ai_endpoints(r#"[{"service":"mistral","url":"https://x","group":"cloud"}]"#);
        assert!(rows.is_empty());
    }


    #[test]
    fn llm_rows_get_ids_and_one_default_and_non_llm_rows_lose_model_fields() {
        let rows = parse_ai_endpoints(
            r#"[
                {"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1","model":" gemma4:e4b ","chat_default":true},
                {"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1","model":"llava:7b","caption":true,"chat_default":true},
                {"service":"openai","url":"http://127.0.0.1:8081/v1/","group":"gpu1","model":"qwen3-vl-2b","id":"my-row","label":" local vl ","temperature":" "},
                {"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1","chat_default":true},
                {"service":"whisper","url":"http://127.0.0.1:8604","group":"gpu1","model":"junk","caption":true,"chat_default":true,"id":"x"}
            ]"#,
        );
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].model.as_deref(), Some("gemma4:e4b"));
        assert_eq!(
            rows[0].id.as_deref(),
            Some(derive_llm_row_id("ollama", "http://127.0.0.1:11434", "gemma4:e4b").as_str())
        );
        assert!(rows[0].chat_default);
        // The radio: the second claimant loses.
        assert!(!rows[1].chat_default);
        assert!(rows[1].caption);
        assert_ne!(rows[0].id, rows[1].id, "different models on one url are different rows");
        // A given id is kept; label trimmed; blank temperature kept as "" (= do not send).
        assert_eq!(rows[2].id.as_deref(), Some("my-row"));
        assert_eq!(rows[2].label.as_deref(), Some("local vl"));
        assert_eq!(rows[2].temperature.as_deref(), Some(""));
        // A model-less LLM row cannot be the default and gets no id.
        assert!(!rows[3].chat_default);
        assert_eq!(rows[3].id, None);
        // Non-LLM rows carry none of it.
        assert_eq!(rows[4].model, None);
        assert_eq!(rows[4].id, None);
        assert!(!rows[4].caption && !rows[4].chat_default);

        let models = llm_models(&rows);
        assert_eq!(models.len(), 3, "the model-less ollama row is not a model");
        assert_eq!(default_chat_model(&models).unwrap().model, "gemma4:e4b");
        assert_eq!(
            caption_models(&models)
                .iter()
                .map(|m| m.model.as_str())
                .collect::<Vec<_>>(),
            vec!["llava:7b"]
        );
        assert_eq!(models[0].label, "gemma4:e4b @ gpu1");
        assert_eq!(models[2].label, "local vl");
        assert_eq!(models[2].temperature, None, "blank = do not send");
        assert_eq!(models[0].temperature, Some(0.2));
        assert_eq!(find_llm_model(&models, "my-row").unwrap().model, "qwen3-vl-2b");
        assert!(find_llm_model(&models, "").is_none());
        // Every row says both flags, so the web app reads booleans.
        let json = serde_json::to_string(&rows).unwrap();
        assert_eq!(json.matches("\"caption\":true").count(), 1);
        assert_eq!(json.matches("\"chat_default\":").count(), rows.len());
    }

    #[test]
    fn derived_ids_are_stable_and_ignore_trailing_slashes() {
        let a = derive_llm_row_id("ollama", "http://h:11434/", "m");
        let b = derive_llm_row_id("Ollama", "http://h:11434", " m ");
        assert_eq!(a, b);
        assert_eq!(a.len(), 12);
        assert_ne!(a, derive_llm_row_id("ollama", "http://h:11434", "n"));
    }

    /// With no endpoint table set, the Ollama row is a model row of its own:
    /// chat and captions have a model without any other setting (the
    /// per-provider model settings that used to supply it are gone).
    #[test]
    fn the_default_table_serves_one_ollama_model_for_chat_and_captions() {
        let rows = default_ai_endpoints();
        let ollama = rows.iter().find(|row| row.service == "ollama").expect("an ollama row");
        assert_eq!(ollama.model, crate::ai_services::get("ollama").unwrap().model);
        assert!(ollama.model.is_some());
        assert!(ollama.chat_default && ollama.caption);
        assert!(ollama.id.is_some());
        assert_eq!(rows.iter().filter(|row| row.is_llm()).count(), 1);
    }

    /// A hosted API cannot be asked for its window, so the row says it; a
    /// row without one (or with 0) leaves the chat's ring hidden.
    #[test]
    fn an_llm_row_carries_its_stated_context_length() {
        let rows: Vec<AiEndpoint> = serde_json::from_str(
            r#"[{"service":"openai","url":"https://x/v1","group":"cloud","model":"m","context_length":128000},
                {"service":"openai","url":"https://y/v1","group":"cloud","model":"n","context_length":0},
                {"service":"openai","url":"https://z/v1","group":"cloud","model":"o"}]"#,
        )
        .unwrap();
        let models = llm_models(&rows);
        assert_eq!(models[0].context_length, Some(128000));
        assert_eq!(models[1].context_length, None);
        assert_eq!(models[2].context_length, None);
        assert_eq!(models[0].to_endpoint().context_length, Some(128000));
        let saved = serde_json::to_value(&rows[2]).unwrap();
        assert!(saved.get("context_length").is_none(), "an unset window is not written back");
    }

    /// Every family's row has its temperature and its window (AR-58): an
    /// Ollama row keeps both through the parse, and a row that is not an LLM
    /// has neither.
    #[test]
    fn every_llm_row_keeps_its_temperature_and_window() {
        let rows = parse_ai_endpoints(
            r#"[{"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1","model":"m","temperature":"0.6","context_length":16384,"images":false},
                {"service":"whisper","url":"http://127.0.0.1:8604","group":"gpu1","temperature":"0.6","context_length":16384,"images":true}]"#,
        );
        assert_eq!(rows[0].temperature.as_deref(), Some("0.6"));
        assert_eq!(rows[0].context_length, Some(16384));
        assert_eq!((rows[1].temperature.as_deref(), rows[1].context_length, rows[1].images), (None, None, None));
        let models = llm_models(&rows);
        assert_eq!(models[0].temperature, Some(0.6));
        assert_eq!(models[0].context_length, Some(16384));
        assert_eq!(models[0].images, Some(false));
    }

    /// A row says how its model thinks (chat-features-2026-10-22.md T1):
    /// the values come back through the parse and `to_endpoint`, a value
    /// this build does not know is dropped (not the row), a way of saying it
    /// that belongs to another family is dropped, and a row that is not an
    /// LLM has none.
    #[test]
    fn a_row_keeps_how_its_model_thinks() {
        let rows = parse_ai_endpoints(
            r#"[{"group":"","service":"openai","url":"http://127.0.0.1:8080/v1","model":"q","thinking":"toggle","thinking_level":"high","thinking_wire":"chat_template_kwargs"},
                {"group":"","service":"anthropic","url":"https://api.anthropic.com","model":"c","thinking":"always","thinking_level":"xhigh","thinking_wire":"reasoning_effort"},
                {"group":"","service":"ollama","url":"http://127.0.0.1:11434","model":"m","thinking":"auto","thinking_wire":"disabled"},
                {"group":"","service":"anthropic","url":"https://api.anthropic.com","model":"d","thinking":"none","thinking_wire":"between_tools"},
                {"group":"","service":"whisper","url":"http://127.0.0.1:8604","thinking":"toggle","thinking_level":"low","thinking_wire":"disabled"}]"#,
        );
        assert_eq!(rows.len(), 5, "an unknown value costs the field, not the row");
        assert_eq!((rows[0].thinking, rows[0].thinking_level, rows[0].thinking_wire), (Some(ThinkingSupport::Toggle), Some(ThinkingLevel::High), Some(ThinkingWire::ChatTemplateKwargs)));
        assert_eq!((rows[1].thinking, rows[1].thinking_level, rows[1].thinking_wire), (Some(ThinkingSupport::Always), None, None));
        assert_eq!((rows[2].thinking, rows[2].thinking_wire), (None, None));
        assert_eq!((rows[3].thinking, rows[3].thinking_wire), (Some(ThinkingSupport::Unsupported), Some(ThinkingWire::BetweenTools)));
        assert_eq!((rows[4].thinking, rows[4].thinking_level, rows[4].thinking_wire), (None, None, None));
        let models = llm_models(&rows);
        assert_eq!(models[0].to_endpoint().thinking_wire, Some(ThinkingWire::ChatTemplateKwargs));
        let back = models[0].to_endpoint();
        assert_eq!((back.thinking, back.thinking_level), (Some(ThinkingSupport::Toggle), Some(ThinkingLevel::High)));
        let saved = serde_json::to_value(&rows[3]).unwrap();
        assert_eq!((saved["thinking"].as_str(), saved["thinking_wire"].as_str()), (Some("none"), Some("between_tools")));
        assert!(serde_json::to_value(&rows[2]).unwrap().get("thinking").is_none(), "auto is not written back");
    }

    /// A row takes one call at a time unless the admin says more; a value
    /// past the ceiling is the ceiling, and a row that is not an LLM has none.
    #[test]
    fn a_row_takes_one_call_at_a_time_unless_raised() {
        let rows = parse_ai_endpoints(
            r#"[{"group":"","service":"ollama","url":"http://127.0.0.1:11434","model":"a"},
                {"group":"","service":"openai","url":"http://127.0.0.1:8080/v1","model":"b","max_parallel":4},
                {"group":"","service":"openai","url":"http://127.0.0.1:8080/v1","model":"c","max_parallel":1000},
                {"group":"","service":"ollama","url":"http://127.0.0.1:11434","model":"d","max_parallel":0},
                {"group":"","service":"whisper","url":"http://127.0.0.1:8604","max_parallel":3}]"#,
        );
        let limits: Vec<Option<u32>> = rows.iter().map(|row| row.max_parallel).collect();
        assert_eq!(limits, [None, Some(4), Some(MAX_PARALLEL_CALLS), None, None]);
        let models = llm_models(&rows);
        assert_eq!(models.iter().map(|row| row.max_parallel).collect::<Vec<_>>(), [1, 4, MAX_PARALLEL_CALLS as usize, 1]);
        assert_eq!(models[1].to_endpoint().max_parallel, Some(4));
        assert_eq!(models[0].to_endpoint().max_parallel, None);
    }

    #[test]
    fn bearer_token_is_only_ever_for_openai_rows() {
        crate::env::set_for_test("OPENAI_API_KEY", Some("env-key"));
        let with_key = AiEndpoint {
            api_key: Some("row-key".to_string()),
            ..AiEndpoint::new("openai", "https://x/v1", "cloud")
        };
        assert_eq!(with_key.bearer_token().as_deref(), Some("row-key"));
        let without_key = AiEndpoint {
            api_key: None,
            ..with_key.clone()
        };
        assert_eq!(without_key.bearer_token().as_deref(), Some("env-key"));
        let ollama = AiEndpoint {
            service: "ollama".to_string(),
            ..with_key.clone()
        };
        assert_eq!(ollama.bearer_token(), None);
        crate::env::set_for_test("OPENAI_API_KEY", None);
        assert_eq!(without_key.bearer_token(), None);
    }

    /// An `anthropic` row keeps its own key and falls back to its own
    /// environment variable, never to the OpenAI one; it lands in `cloud`.
    #[test]
    fn an_anthropic_row_has_its_own_key_and_group() {
        crate::env::set_for_test("OPENAI_API_KEY", Some("openai-env"));
        crate::env::set_for_test("ANTHROPIC_API_KEY", Some("anthropic-env"));
        let rows = parse_ai_endpoints(
            r#"[{"service":"anthropic","url":"https://api.anthropic.com","group":"","model":"claude-x","api_key":" row "},
                {"service":"anthropic","url":"https://api.anthropic.com","group":"","model":"claude-y"}]"#,
        );
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.is_llm() && row.group == DEFAULT_OPENAI_ENDPOINT_GROUP));
        assert_eq!(rows[0].bearer_token().as_deref(), Some("row"));
        assert_eq!(rows[1].bearer_token().as_deref(), Some("anthropic-env"));
        let models = llm_models(&rows);
        assert_eq!(models.len(), 2);
        assert_eq!(models[1].api_key.as_deref(), Some("anthropic-env"));
        crate::env::set_for_test("OPENAI_API_KEY", None);
        crate::env::set_for_test("ANTHROPIC_API_KEY", None);
    }
}

#[cfg(test)]
mod row_reach_tests {
    use super::*;

    /// security-review-fixes-2026-10-06.md SR-25 / SR-45: where a row sends what
    /// the chat gives it.
    #[test]
    fn a_rows_url_says_where_it_is() {
        for (url, reach) in [
            ("http://127.0.0.1:11434", RowReach::ThisMachine),
            ("http://localhost:8080/v1", RowReach::ThisMachine),
            ("http://[::1]:11434", RowReach::ThisMachine),
            ("http://100.119.12.1:11434", RowReach::OtherNode),
            ("http://192.168.5.4:28090/ollama", RowReach::OtherNode),
            ("http://gpu-box:11434", RowReach::OtherNode),
            ("http://gpu.tail1234.ts.net:28090/ollama", RowReach::OtherNode),
            ("http://ai.lan:11434", RowReach::OtherNode),
            ("https://api.openai.com/v1", RowReach::HostedApi),
            ("https://8.8.8.8/v1", RowReach::HostedApi),
            ("not a url", RowReach::HostedApi),
        ] {
            assert_eq!(row_reach(url), reach, "{url}");
        }
    }
}
