use serde::{Deserialize, Serialize};

/// Default resource group for AI endpoints. Groups are admin-defined labels
/// (gpu1, remote1, ...); endpoints sharing a group never run concurrently.
pub const DEFAULT_AI_ENDPOINT_GROUP: &str = "gpu1";
/// Group an `openai` or `anthropic` row gets when the operator leaves it blank
/// ([`default_llm_group`]).
pub const DEFAULT_OPENAI_ENDPOINT_GROUP: &str = "cloud";
/// The most calls a row may be set to take at once (`AiEndpoint::max_parallel`).
pub const MAX_PARALLEL_CALLS: u32 = 64;
/// `temperature` sent for an LLM row unless the operator blanks the setting
/// (some reasoning models reject the field).
pub const DEFAULT_LLM_TEMPERATURE: &str = "0.2";

pub use crate::thinking::{ThinkingLevel, ThinkingSupport, ThinkingWire};
use llm_wire::llm::{LlmHttp, LlmProvider, LlmRow, LlmServer, OllamaWindow};
use std::net::IpAddr;

/// The group of an LLM row whose operator left it blank. A hosted API
/// (`LlmProvider::hosted_by_default`) occupies no local GPU, so it must not
/// share `gpu1` with the local models: every chat turn would evict the batch
/// models for nothing. A local llama-server that does sit on the GPU is put in
/// `gpu1` explicitly.
pub fn default_llm_group(provider: LlmProvider) -> &'static str {
    if provider.hosted_by_default() {
        DEFAULT_OPENAI_ENDPOINT_GROUP
    } else {
        DEFAULT_AI_ENDPOINT_GROUP
    }
}

/// The window an Ollama is asked for when its row states none
/// (`llm_wire::llm::OllamaWindow`): the model's own inside
/// `AI_OLLAMA_NUM_CTX_MIN`..`AI_OLLAMA_NUM_CTX_MAX`, the wire's bounds where
/// either is unset. Every catalog of the process takes this one, so every call
/// of a row asks for the same window.
pub fn ollama_window() -> OllamaWindow {
    let default = OllamaWindow::default();
    let bound = |name: &str| crate::env::env_optional_usize(name).map(|tokens| tokens as u64);
    OllamaWindow::new(bound("AI_OLLAMA_NUM_CTX_MIN").unwrap_or(default.min()), bound("AI_OLLAMA_NUM_CTX_MAX").unwrap_or(default.max()))
}

/// One AI service endpoint: which model service it is, where it listens,
/// and which physical resource (group) it occupies while working.
///
/// LLM rows (`ollama` / `openai` / `anthropic`) are **one row = one model**: the same URL
/// appears once per model it should serve, each row carrying its own
/// `model` and an `id` (llm-model-rows-2026-09-20.md). Which fields a row of
/// a service takes is `ai_backends::traits`; what a row is used for (the
/// chat's default, the captions) is `ai_backends::AiAssignments`, a setting
/// of its own that names rows by `id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(optional_fields))]
pub struct AiEndpoint {
    pub service: String,
    pub url: String,
    pub group: String,
    /// The key the server at `url` asks for, on a row of any service:
    /// Anthropic's `x-api-key` on an `anthropic` row, `Authorization: Bearer`
    /// on every other (a cloud API, a llama-server started with `--api-key`,
    /// an AI node's gateway). None: the calls carry no key. It goes to this
    /// row's URL only ([`Self::api_key_to_send`], ai-backend-api-keys-2026-10-28.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// LLM rows: the one model this row serves (Ollama model name, or the
    /// id an OpenAI-compatible server lists at `GET /models`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Stable identifier: what the assignments, the chat switcher and the
    /// browser's saved choice name. The UI generates one on add; rows without
    /// one (TOML) get a deterministic id from service, url and model
    /// (`derive_row_id`). Every row has one once read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// LLM rows: display name. Empty = `model @ group` (the group names the
    /// backend the row runs on: gpu1, remote1, cloud, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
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
    /// (`LlmModel::wire`, `LlmClient::image_capability`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    /// LLM rows: whether what the chat's read tools return waits for the
    /// user's click before it goes to this row's model
    /// (security-review-fixes-2026-10-06.md SR-25). Absent = on for a row on
    /// another node (`RowReach::OtherNode`), off otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_reads: Option<bool>,
    /// LLM rows: how the model thinks (chat-features-2026-10-22.md T).
    /// Absent (`auto`) = what its server says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSupport>,
    /// LLM rows: how deeply a thinking model thinks when the user has not
    /// chosen. Absent = the server's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<ThinkingLevel>,
    /// LLM rows: the depths the admin lets the user choose from
    /// (chat-features-2026-10-22.md T, 10-24). Absent or empty = the user
    /// does not choose and `thinking_level` is used. Kept shallow to deep
    /// without repeats (`thinking::offered_levels`), and only the family's
    /// (`LlmProvider::thinking_levels`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_levels: Option<Vec<ThinkingLevel>>,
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
    /// Whether the dashboard measures the row. Absent =
    /// `ai_backends::benchmark_by_default` (off on a hosted API, which bills
    /// each call).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub benchmark: Option<bool>,
    /// `image-gen` rows: the most images one request may ask for. Absent =
    /// [`DEFAULT_MAX_IMAGES`]. The admin's: the machine behind the row is
    /// theirs to know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_images: Option<u32>,
    /// `image-gen` rows: the longest side, in pixels, of an image a request
    /// may ask for and an engine may send back. Absent =
    /// [`DEFAULT_MAX_IMAGE_SIDE`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_image_side: Option<u32>,
    /// `music-gen` and `hyperflow` rows: the longest piece or clip, in seconds,
    /// a request may ask for. Absent = [`DEFAULT_MAX_MUSIC_SECONDS`] for music,
    /// [`DEFAULT_MAX_VIDEO_SECONDS`] for video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duration: Option<u32>,
    /// `image-gen` and `music-gen` rows: which engine, version and licence
    /// the row's server runs, in the admin's words (FLUX.2 [klein] 4B,
    /// Apache-2.0). Shown beside the row and to the admin who assigns it;
    /// the licences of these engines differ in what may be done with their
    /// output, and the backend cannot ask the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_note: Option<String>,
    /// `separation` rows: the models of the engine a user may ask for, by
    /// their ids (`GET /api/ai/models`). Absent = the engine's first-listed
    /// (its default) only. The admin's: the models differ much in what they
    /// take of the GPU and the time, and the engine lists what it has, not
    /// what it is meant to be asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_models: Option<Vec<String>>,
    /// `openai` rows: the server is llama.cpp's `llama-server` in router mode
    /// (started without a model: `POST /models/unload` and `GET /models`
    /// exist), so the router can ask it to let a model go. Absent = false, as
    /// today: nothing is sent, since a row of the family may as well be a
    /// cloud API, which must never be sent an unload. The admin's word, not a
    /// guess from the server (new-backends-2026-11-15.md section 1 (a)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router_mode: Option<bool>,
}

/// The most models a row may allow, and the longest id of one.
pub const ALLOWED_MODELS_MAX: usize = 32;
pub const ALLOWED_MODEL_MAX_CHARS: usize = 128;

/// What an `image-gen` row allows when its admin said nothing: a few
/// pictures of about a megapixel.
pub const DEFAULT_MAX_IMAGES: u32 = 4;
pub const DEFAULT_MAX_IMAGE_SIDE: u32 = 1024;
/// The protocol's own bounds (docs/ai-service-protocols.md).
pub const MAX_IMAGES_BOUND: u32 = 8;
pub const MIN_IMAGE_SIDE: u32 = 64;
pub const MAX_IMAGE_SIDE_BOUND: u32 = 4096;
/// What a `music-gen` row allows when its admin said nothing: two minutes.
pub const DEFAULT_MAX_MUSIC_SECONDS: u32 = 120;
/// What a `hyperflow` row allows when its admin said nothing: more than the
/// engine's longest clip (124 frames at 24 per second), so no length is cut.
/// The admin screen shows the same 6 as the empty field's default
/// (`VIDEO_MAX_DURATION` in `LimitFields.tsx`): change the two together.
pub const DEFAULT_MAX_VIDEO_SECONDS: u32 = 6;
pub const MIN_MUSIC_SECONDS: u32 = 5;
pub const MAX_MUSIC_SECONDS_BOUND: u32 = 600;
/// The longest `license_note`, in characters.
pub const LICENSE_NOTE_MAX_CHARS: usize = 200;

/// A list of model ids as a row keeps it: each trimmed, those that are not an
/// id (empty, too long, other than letters, digits and `_-.`) dropped, no id
/// twice, no more than [`ALLOWED_MODELS_MAX`].
fn clean_model_ids(ids: Vec<String>) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for id in ids {
        let id = id.trim().to_string();
        let fits = !id.is_empty() && id.chars().count() <= ALLOWED_MODEL_MAX_CHARS && id.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'));
        if fits && !clean.contains(&id) && clean.len() < ALLOWED_MODELS_MAX {
            clean.push(id);
        }
    }
    clean
}

impl AiEndpoint {
    /// Of the models an engine lists, those a user may ask this row for: the
    /// ones the admin allowed (in the engine's order), or the engine's
    /// first-listed alone when the admin said nothing. A model the admin
    /// allowed that the engine does not list is not one the row can serve.
    pub fn permitted_models<'a, T>(&self, listed: &'a [T], id_of: impl Fn(&T) -> &str) -> Vec<&'a T> {
        match &self.allowed_models {
            None => listed.first().into_iter().collect(),
            Some(allowed) => listed.iter().filter(|model| allowed.iter().any(|id| id == id_of(model))).collect(),
        }
    }

    /// The most images one request to this row may make.
    pub fn image_count_limit(&self) -> u32 {
        self.max_images.unwrap_or(DEFAULT_MAX_IMAGES).clamp(1, MAX_IMAGES_BOUND)
    }

    /// The longest side of an image this row makes, a multiple of 16 the
    /// protocol takes.
    pub fn image_side_limit(&self) -> u32 {
        let side = self.max_image_side.unwrap_or(DEFAULT_MAX_IMAGE_SIDE).clamp(MIN_IMAGE_SIDE, MAX_IMAGE_SIDE_BOUND);
        side - side % 16
    }

    /// The longest piece of music this row makes, in seconds.
    pub fn music_seconds_limit(&self) -> u32 {
        self.max_duration.unwrap_or(DEFAULT_MAX_MUSIC_SECONDS).clamp(MIN_MUSIC_SECONDS, MAX_MUSIC_SECONDS_BOUND)
    }

    /// The longest video clip this row makes, in seconds (a `hyperflow` row's
    /// `max_duration`; the field's bounds are the music's).
    pub fn video_seconds_limit(&self) -> u32 {
        self.max_duration.unwrap_or(DEFAULT_MAX_VIDEO_SECONDS).clamp(MIN_MUSIC_SECONDS, MAX_MUSIC_SECONDS_BOUND)
    }
}

/// Services whose rows are LLM model rows.
pub fn is_llm_service(service: &str) -> bool {
    LlmProvider::of(service).is_some()
}

/// Deterministic id for a row that has none: the first 12 hex digits of
/// `sha256(service|url|model)` (the model empty for a service without one).
/// Stable across boots and parses, so a row written in TOML keeps its
/// identity without anyone storing one.
pub fn derive_row_id(service: &str, url: &str, model: &str) -> String {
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
            temperature: None,
            context_length: None,
            images: None,
            confirm_reads: None,
            thinking: None,
            thinking_level: None,
            thinking_levels: None,
            thinking_wire: None,
            max_parallel: None,
            benchmark: None,
            max_images: None,
            max_image_side: None,
            max_duration: None,
            license_note: None,
            allowed_models: None,
            router_mode: None,
        }
    }

    pub fn is_llm(&self) -> bool {
        is_llm_service(&self.service)
    }

    /// Whether the row is a hosted API (OpenAI's own endpoint), not a server of
    /// ours. By its URL ([`row_reach`]), except for an embedding row, which is
    /// the embedding service of this AI-Router unless it says otherwise: a
    /// hosted API asks for a key and the embedding service takes none, so an
    /// embedding row at a name the URL cannot place (a dotted name outside the
    /// private suffixes) is a hosted API only when it has a key.
    pub fn is_hosted_api(&self) -> bool {
        let by_url = row_reach(&self.url) == RowReach::HostedApi;
        if crate::ai_services::family_of(&self.service) == Some(crate::ai_services::Family::Embedding) {
            return by_url && self.api_key_to_send().is_some();
        }
        by_url
    }

    /// The key this row's calls carry: the row's own, else, on an `openai` or
    /// `anthropic` row, the family's environment fallback
    /// (`LlmProvider::api_key_env`) for env-only deployments. Note the
    /// fallback applies to every row of the family without a key of its own.
    /// None: the calls carry no key.
    pub fn api_key_to_send(&self) -> Option<String> {
        let own = self.api_key.as_deref().map(str::trim).filter(|key| !key.is_empty()).map(str::to_string);
        own.or_else(|| LlmProvider::of(&self.service)?.api_key_env().and_then(crate::env::env_optional_string))
    }

    /// The LLM server of the row, asked with the row's key; `None` when the
    /// row is not an LLM (whisper, OCR, faces, CLIP).
    pub fn llm_server(&self, http: &LlmHttp) -> Option<LlmServer> {
        let provider = LlmProvider::of(&self.service)?;
        Some(LlmServer::new(provider, &self.url, self.api_key_to_send(), http).with_router_mode(self.router_mode == Some(true)))
    }
}

/// Whether a row can be used: a service this build knows, and a URL.
fn row_is_usable(endpoint: &AiEndpoint) -> bool {
    !endpoint.url.trim().is_empty() && crate::ai_services::names().contains(&endpoint.service.trim().to_lowercase().as_str())
}

/// Each row as the rest of the backend reads it: trimmed, the group and the
/// id filled in, and the fields its service does not take
/// (`ai_backends::traits`) cleared.
pub fn normalize_ai_endpoints(rows: Vec<AiEndpoint>) -> Vec<AiEndpoint> {
    use crate::ai_backends::RowField;
    let trimmed = |value: Option<String>| value.map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    rows.into_iter()
        .map(|mut endpoint| {
            endpoint.service = endpoint.service.trim().to_lowercase();
            endpoint.url = endpoint.url.trim().trim_end_matches('/').to_string();
            endpoint.group = endpoint.group.trim().to_string();
            let traits = crate::ai_backends::traits(&endpoint.service);
            let takes = |field: RowField| traits.as_ref().is_some_and(|traits| traits.takes(field));
            if endpoint.group.is_empty() {
                endpoint.group = traits.as_ref().map_or(DEFAULT_AI_ENDPOINT_GROUP, |traits| traits.default_group.as_str()).to_string();
            }
            // The embedding service is guarded by the loopback owner check, not a key
            // (embedding-not-resident-2026-11-15.md): a row of it at an address of ours has
            // none. Only a hosted API's row (OpenAI's own endpoint) carries a key.
            endpoint.api_key = trimmed(endpoint.api_key)
                .filter(|_| crate::ai_services::family_of(&endpoint.service) != Some(crate::ai_services::Family::Embedding) || row_reach(&endpoint.url) == RowReach::HostedApi);
            endpoint.model = trimmed(endpoint.model).filter(|_| takes(RowField::Model));
            endpoint.label = trimmed(endpoint.label).filter(|_| takes(RowField::Label));
            endpoint.temperature = endpoint.temperature.map(|text| text.trim().to_string()).filter(|_| takes(RowField::Temperature));
            endpoint.context_length = endpoint.context_length.filter(|_| takes(RowField::ContextLength));
            endpoint.images = endpoint.images.filter(|_| takes(RowField::Images));
            endpoint.confirm_reads = endpoint.confirm_reads.filter(|_| takes(RowField::ConfirmReads));
            endpoint.benchmark = endpoint.benchmark.filter(|_| takes(RowField::Benchmark));
            endpoint.max_images = endpoint.max_images.filter(|_| takes(RowField::MaxImages)).map(|_| endpoint.image_count_limit());
            endpoint.max_image_side = endpoint.max_image_side.filter(|_| takes(RowField::MaxImageSide)).map(|_| endpoint.image_side_limit());
            endpoint.max_duration = endpoint.max_duration.filter(|_| takes(RowField::MaxDuration)).map(|_| endpoint.music_seconds_limit());
            endpoint.license_note = trimmed(endpoint.license_note)
                .filter(|_| takes(RowField::LicenseNote))
                .map(|note| note.chars().filter(|ch| !ch.is_control()).take(LICENSE_NOTE_MAX_CHARS).collect());
            endpoint.allowed_models = endpoint.allowed_models.filter(|_| takes(RowField::AllowedModels)).map(clean_model_ids);
            endpoint.router_mode = endpoint.router_mode.filter(|_| takes(RowField::RouterMode));
            endpoint.id = trimmed(endpoint.id);
            endpoint.max_parallel = endpoint
                .max_parallel
                .filter(|limit| takes(RowField::MaxParallel) && *limit > 1)
                .map(|limit| limit.min(MAX_PARALLEL_CALLS));
            endpoint.thinking = endpoint.thinking.filter(|_| takes(RowField::Thinking));
            // A depth the row's family cannot send is dropped (thinking-levels-all-2026-10-24.md 3).
            let family_levels = LlmProvider::of(&endpoint.service).map(LlmProvider::thinking_levels).unwrap_or_default();
            endpoint.thinking_level = endpoint.thinking_level.filter(|level| takes(RowField::ThinkingLevel) && family_levels.contains(level));
            endpoint.thinking_levels = endpoint
                .thinking_levels
                .filter(|_| takes(RowField::ThinkingLevels))
                .map(|levels| crate::thinking::offered_levels(levels).into_iter().filter(|level| family_levels.contains(level)).collect::<Vec<_>>())
                .filter(|levels| !levels.is_empty());
            // A way of saying it that the row's family does not have is dropped.
            let wires = LlmProvider::of(&endpoint.service).map(LlmProvider::thinking_wires).unwrap_or_default();
            endpoint.thinking_wire = endpoint.thinking_wire.filter(|wire| takes(RowField::ThinkingWire) && wires.contains(wire));
            if endpoint.id.is_none() {
                endpoint.id = Some(derive_row_id(&endpoint.service, &endpoint.url, endpoint.model.as_deref().unwrap_or_default()));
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
        // An engine of its own API is not at a public address, whether its row has a
        // key or not (new-backends-2026-11-15.md): a public URL is a hosted API to the
        // router, which keeps the call out of the GPU's queue, the key would go to a
        // public host (in the clear on `http://`), and the engines' one key is made for
        // a trusted network. A key does not change it: the admin's PUT reads the rows
        // before it gives the keys back to the rows it was sent blank for, so a rule
        // that asks for a key would refuse every save of a keyed row. A URL that cannot
        // be read counts as public (`row_reach`). A blank URL is `Required`, said above.
        if !row.url.trim().is_empty() && crate::ai_backends::speaks_own_api(&row.service) && row_reach(&row.url) == RowReach::HostedApi {
            errors.push(SettingError::new(format!("ai_endpoints.{index}.url"), Invalid::NeedsPrivateAddress));
        }
        // A service that cannot let its model go has its group to itself:
        // nothing else would ever be granted the device
        // (yue2-music-backends-2026-10-29.md).
        let alone = crate::ai_backends::traits(&row.service).is_some_and(|traits| traits.needs_group_alone(row));
        if alone && rows.iter().any(|other| other.group == row.group && other.service != row.service) {
            errors.push(SettingError::new(format!("ai_endpoints.{index}.group"), Invalid::GroupOfItsOwn));
        }
    }
}

/// An LLM row as the chat and caption code use it: the row's own model,
/// resolved id and label, and the parsed temperature. It is called through
/// `llm_wire::llm::LlmClient`, as what of it a call reads ([`Self::wire`]);
/// the rest (its group, its slots, what it is assigned to) is the queue's
/// here, which the wire does not know.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmModel {
    pub id: String,
    pub provider: LlmProvider,
    pub url: String,
    pub group: String,
    pub api_key: Option<String>,
    pub model: String,
    pub label: String,
    /// The captions are assigned to the row (`AiAssignments`).
    pub caption: bool,
    /// The chat's default row (`AiAssignments`).
    pub chat_default: bool,
    /// `None` = do not send `temperature` (blanked by the admin, or a family
    /// that takes none).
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
    /// See [`AiEndpoint::thinking_levels`]; empty = the user does not choose.
    pub thinking_levels: Vec<ThinkingLevel>,
    /// See [`AiEndpoint::thinking_wire`]; `None` = what the server shows.
    pub thinking_wire: Option<ThinkingWire>,
    /// See [`AiEndpoint::max_parallel`], with the default applied.
    pub max_parallel: usize,
    /// See [`AiEndpoint::benchmark`], with the default applied.
    pub benchmark: bool,
}

impl LlmModel {
    fn from_endpoint(endpoint: &AiEndpoint, uses: &RowUses) -> Option<Self> {
        if !endpoint.is_llm() {
            return None;
        }
        let model = endpoint.model.as_deref()?.trim().to_string();
        if model.is_empty() {
            return None;
        }
        let provider = LlmProvider::of(&endpoint.service)?;
        let takes_temperature =
            crate::ai_backends::traits(&endpoint.service).is_some_and(|traits| traits.takes(crate::ai_backends::RowField::Temperature));
        let temperature = match endpoint.temperature.as_deref() {
            _ if !takes_temperature => None,
            None => DEFAULT_LLM_TEMPERATURE.parse::<f64>().ok(),
            Some(text) if text.trim().is_empty() => None,
            Some(text) => text.trim().parse::<f64>().ok(),
        };
        let id = endpoint.id.clone().unwrap_or_else(|| derive_row_id(&endpoint.service, &endpoint.url, &model));
        Some(Self {
            caption: uses.caption.contains(&id),
            chat_default: uses.chat.as_deref() == Some(id.as_str()),
            benchmark: crate::ai_backends::benchmarks(endpoint),
            id,
            provider,
            url: endpoint.url.clone(),
            group: endpoint.group.clone(),
            api_key: endpoint.api_key_to_send(),
            label: endpoint
                .label
                .clone()
                .unwrap_or_else(|| format!("{model} @ {}", endpoint.group)),
            model,
            temperature,
            context_length: endpoint.context_length.filter(|tokens| *tokens > 0),
            images: endpoint.images,
            confirm_reads: endpoint
                .confirm_reads
                .unwrap_or_else(|| row_reach(&endpoint.url) == RowReach::OtherNode),
            thinking: endpoint.thinking,
            thinking_level: endpoint.thinking_level,
            thinking_levels: crate::thinking::offered_levels(endpoint.thinking_levels.clone().unwrap_or_default()),
            thinking_wire: endpoint.thinking_wire.filter(|wire| provider.thinking_wires().contains(wire)),
            max_parallel: endpoint.max_parallel.map_or(1, |limit| limit.clamp(1, MAX_PARALLEL_CALLS) as usize),
        })
    }

    /// What a call of the row reads (`llm_wire::llm::LlmClient::new`). A row
    /// the captions are assigned to is taken to see images when neither its
    /// server nor its `images` says: the admin chose it for pictures.
    pub fn wire(&self) -> LlmRow {
        LlmRow {
            id: self.id.clone(),
            provider: self.provider,
            url: self.url.clone(),
            api_key: self.api_key.clone(),
            model: self.model.clone(),
            temperature: self.temperature,
            context_length: self.context_length,
            images: self.images.or(self.caption.then_some(true)),
            thinking: self.thinking,
            thinking_level: self.thinking_level,
            thinking_levels: self.thinking_levels.clone(),
            thinking_wire: self.thinking_wire,
        }
    }

    /// The row as an endpoint again (for code that still takes `AiEndpoint`).
    pub fn to_endpoint(&self) -> AiEndpoint {
        let mut endpoint = AiEndpoint::new(self.provider.as_str(), &self.url, &self.group);
        endpoint.api_key = self.api_key.clone();
        endpoint.model = Some(self.model.clone());
        endpoint.id = Some(self.id.clone());
        endpoint.label = Some(self.label.clone());
        endpoint.temperature = Some(self.temperature.map(|value| value.to_string()).unwrap_or_default());
        endpoint.context_length = self.context_length;
        endpoint.images = self.images;
        endpoint.confirm_reads = Some(self.confirm_reads);
        endpoint.thinking = self.thinking;
        endpoint.thinking_level = self.thinking_level;
        endpoint.thinking_levels = (!self.thinking_levels.is_empty()).then(|| self.thinking_levels.clone());
        endpoint.thinking_wire = self.thinking_wire;
        endpoint.max_parallel = (self.max_parallel > 1).then_some(self.max_parallel as u32);
        endpoint.benchmark = Some(self.benchmark);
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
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

/// Whether `ip` is an address on the public internet. Loopback, private,
/// link-local, CGNAT, multicast, documentation and the other special-purpose
/// ranges are not; neither is an IPv6 address that carries one of those
/// IPv4 addresses, in any of the forms that carry one (`::ffff:127.0.0.1`,
/// the translated `::ffff:0:127.0.0.1`, NAT64, 6to4, Teredo).
///
/// It decides only where a row's URL is a guess to, for [`row_reach`] (the
/// side that sends less is the hosted API's). The proxy that used to share it
/// went with yt-dlp (chat-product-split-a3-2026-11-15.md).
fn is_public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _d] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || a == 0
                || a >= 224
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 192 && b == 0 && c == 0)
                || (a == 192 && b == 0 && c == 2)
                || (a == 198 && matches!(b, 18 | 19))
                || (a == 198 && b == 51 && c == 100)
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return is_public_address(IpAddr::V4(v4));
            }
            let segments = ip.segments();
            // IPv4-translated (::ffff:0:a.b.c.d, RFC 2765): the same address as the
            // one in its last 32 bits, which a host with a translator for it reaches.
            if segments[..4].iter().all(|segment| *segment == 0) && segments[4] == 0xffff && segments[5] == 0 {
                let [a, b] = segments[6].to_be_bytes();
                let [c, d] = segments[7].to_be_bytes();
                return is_public_address(IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d)));
            }
            !(ip.is_loopback()
                || ip.is_multicast()
                || ip.is_unspecified()
                // IPv4-compatible (::a.b.c.d, deprecated) and the NAT64
                // prefix 64:ff9b::/96 both carry an IPv4 address.
                || segments[..6].iter().all(|segment| *segment == 0)
                || (segments[0] == 0x0064 && segments[1] == 0xff9b && segments[2..6].iter().all(|s| *s == 0))
                // The other prefixes that carry an IPv4 address through a translation: the
                // local-use NAT64 prefix 64:ff9b:1::/48, 6to4 (2002::/16) and Teredo
                // (2001::/32). A host with a route for one of them reaches a private IPv4
                // address through it (ai-router-security-review-2026-11-01.md RS-19).
                || (segments[0] == 0x0064 && segments[1] == 0xff9b && segments[2] == 0x0001)
                || segments[0] == 0x2002
                || (segments[0] == 0x2001 && segments[1] == 0x0000)
                || (segments[0] & 0xfe00) == 0xfc00
                || (segments[0] & 0xffc0) == 0xfe80
                || (segments[0] & 0xffc0) == 0xfec0
                || (segments[0] == 0x2001 && segments[1] == 0x0db8))
        }
    }
}

/// `RowReach` from a row's URL. A guess from the URL alone (no lookup): a
/// dotted name it cannot place counts as a hosted API, the side that sends
/// less, and an admin who runs a node under a public name sees that node
/// treated as one.
pub fn row_reach(url: &str) -> RowReach {
    let ip_reach = |ip: IpAddr| {
        let loopback = match ip {
            IpAddr::V4(v4) => v4.is_loopback(),
            IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
        };
        if loopback {
            RowReach::ThisMachine
        } else if is_public_address(ip) {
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

/// The rows the chat's default and the captions are assigned to.
struct RowUses {
    chat: Option<String>,
    caption: Vec<String>,
}

/// Every LLM row with a model, in table order, with what `assignments` uses
/// it for (`Settings::llm_models` gives the settings' own).
pub fn llm_models(endpoints: &[AiEndpoint], assignments: &crate::ai_backends::AiAssignments) -> Vec<LlmModel> {
    use crate::ai_backends::Purpose;
    let uses = RowUses {
        chat: assignments.rows_for(Purpose::Chat, endpoints).into_iter().next(),
        caption: assignments.rows_for(Purpose::Caption, endpoints),
    };
    endpoints.iter().filter_map(|endpoint| LlmModel::from_endpoint(endpoint, &uses)).collect()
}

/// The chat model when the user has not switched: the assigned row, else
/// the first LLM row.
pub fn default_chat_model(models: &[LlmModel]) -> Option<&LlmModel> {
    models
        .iter()
        .find(|model| model.chat_default)
        .or_else(|| models.first())
}

/// Rows the RAG index captions are assigned to, in table order.
pub fn caption_models(models: &[LlmModel]) -> Vec<&LlmModel> {
    models.iter().filter(|model| model.caption).collect()
}

pub fn find_llm_model<'a>(models: &'a [LlmModel], id: &str) -> Option<&'a LlmModel> {
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    models.iter().find(|model| model.id == id)
}


/// The table AI-Router's first one is held to: every service the setup
/// installed (`AI_INSTALLED_SERVICES`; unset, every service it can install),
/// on this host at its port of `deploy/ai-services.json`, sharing one group.
/// The setup writes that table itself (`ai_router_default_endpoints`, in
/// shell); this is what its test checks it against. Nothing runs it.
#[cfg(test)]
pub fn default_ai_endpoints() -> Vec<AiEndpoint> {
    installed_ai_endpoints(crate::env::env_optional_string("AI_INSTALLED_SERVICES").as_deref())
}

/// Where a service the setup installs on this host listens, its list's `port`
/// given: Ollama's bind is the setup's `OLLAMA_HOST` (an address of all
/// interfaces is reached on the loopback).
#[cfg(test)]
fn local_url(service: &str, port: u16) -> String {
    let bind = (service == "ollama").then(|| crate::env::env_optional_string("OLLAMA_HOST")).flatten();
    let host_port = bind
        .map(|bind| bind.trim().trim_start_matches("http://").trim_start_matches("https://").trim_end_matches('/').to_string())
        .filter(|bind| !bind.is_empty())
        .map(|bind| match bind.strip_prefix("0.0.0.0:") {
            Some(port) => format!("127.0.0.1:{port}"),
            None => bind,
        })
        .unwrap_or_else(|| format!("127.0.0.1:{port}"));
    format!("http://{host_port}")
}

/// [`default_ai_endpoints`] for the services `installed` names (space
/// separated); `None` = every service the list installs.
#[cfg(test)]
fn installed_ai_endpoints(installed: Option<&str>) -> Vec<AiEndpoint> {
    let installed = |name: &str| installed.is_none_or(|names| names.split_whitespace().any(|installed| installed == name));
    let rows = crate::ai_services::services()
        .iter()
        .filter(|service| service.install.is_some() && installed(&service.name))
        .filter_map(|service| {
            let port = service.port?;
            let url = local_url(&service.name, port);
            let mut row = AiEndpoint::new(&service.name, &url, DEFAULT_AI_ENDPOINT_GROUP);
            row.model = service.model.clone();
            Some(row)
        })
        .collect();
    normalize_ai_endpoints(rows)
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
    fn every_row_keeps_its_key_and_openai_defaults_to_the_cloud_group() {
        let rows = parse_ai_endpoints(
            r#"[
                {"service":"ollama","url":"http://127.0.0.1:11434/","group":"gpu1","api_key":" node-key "},
                {"service":"OpenAI","url":"https://api.openai.com/v1/","group":"","api_key":" sk-test "},
                {"service":"openai","url":"http://127.0.0.1:8080/v1","group":"gpu1"},
                {"service":"whisper","url":"http://10.0.0.5:28090/whisper","group":"remote1","api_key":"  "}
            ]"#,
        );
        assert_eq!(rows.len(), 4);
        // A row of any service keeps its key: an AI node's gateway asks for
        // one (ai-backend-api-keys-2026-10-28.md). A blank one is none.
        assert_eq!(rows[0].api_key.as_deref(), Some("node-key"));
        assert_eq!(rows[3].api_key, None);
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
        assert_eq!(json.matches("api_key").count(), 2);
    }

    /// PA-115: a malformed row costs that row, not the table.
    #[test]
    fn one_malformed_row_does_not_drop_the_others() {
        let rows = parse_ai_endpoints(
            r#"[
                {"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1"},
                {"service":"openai","url":"https://api.openai.com/v1","group":"cloud","benchmark":"yes"},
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


    /// Every row gets an id (an LLM row once it has a model), and a row
    /// keeps only the fields its service takes; what a row is used for is
    /// the assignments', so the table carries no flags of it.
    #[test]
    fn rows_get_ids_and_keep_only_the_fields_their_service_takes() {
        use crate::ai_backends::AiAssignments;
        let rows = parse_ai_endpoints(
            r#"[
                {"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1","model":" gemma4:e4b "},
                {"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1","model":"llava:7b","images":true},
                {"service":"openai","url":"http://127.0.0.1:8081/v1/","group":"gpu1","model":"qwen3-vl-2b","id":"my-row","label":" local vl ","temperature":" "},
                {"service":"ollama","url":"http://127.0.0.1:11434","group":"gpu1"},
                {"service":"whisper","url":"http://127.0.0.1:8604","group":"gpu1","model":"junk","label":"x","temperature":"1","benchmark":false},
                {"service":"anthropic","url":"https://api.anthropic.com","group":"","model":"c","temperature":"0.5"}
            ]"#,
        );
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].model.as_deref(), Some("gemma4:e4b"));
        assert_eq!(rows[0].id.as_deref(), Some(derive_row_id("ollama", "http://127.0.0.1:11434", "gemma4:e4b").as_str()));
        assert_ne!(rows[0].id, rows[1].id, "different models on one url are different rows");
        assert_eq!(rows[1].images, None, "Ollama answers whether a model takes images");
        // A given id is kept; label trimmed; blank temperature kept as "" (= do not send).
        assert_eq!(rows[2].id.as_deref(), Some("my-row"));
        assert_eq!(rows[2].label.as_deref(), Some("local vl"));
        assert_eq!(rows[2].temperature.as_deref(), Some(""));
        // Every row has an id, a model-less LLM row too (the assignments
        // pass it over until it has a model).
        assert_eq!(rows[3].id.as_deref(), Some(derive_row_id("ollama", "http://127.0.0.1:11434", "").as_str()));
        // A whisper row has an id and its benchmark switch, and nothing of a model.
        assert_eq!(rows[4].id.as_deref(), Some(derive_row_id("whisper", "http://127.0.0.1:8604", "").as_str()));
        assert_eq!((rows[4].model.as_deref(), rows[4].label.as_deref(), rows[4].temperature.as_deref()), (None, None, None));
        assert_eq!(rows[4].benchmark, Some(false));
        // Anthropic takes no temperature: none is kept, and none is sent.
        assert_eq!(rows[5].temperature, None);

        let models = llm_models(&rows, &AiAssignments::default());
        assert_eq!(models.len(), 4, "the model-less ollama row is not a model");
        assert_eq!(default_chat_model(&models).unwrap().model, "gemma4:e4b");
        let captions = |models: &[LlmModel]| caption_models(models).iter().map(|m| m.model.clone()).collect::<Vec<_>>();
        assert_eq!(captions(&models), ["gemma4:e4b"], "unassigned, the captions follow the chat");
        assert_eq!(models[0].label, "gemma4:e4b @ gpu1");
        assert_eq!(models[2].label, "local vl");
        assert_eq!(models[2].temperature, None, "blank = do not send");
        assert_eq!(models[0].temperature, Some(0.2));
        assert_eq!(models[3].temperature, None, "anthropic");
        assert_eq!(find_llm_model(&models, "my-row").unwrap().model, "qwen3-vl-2b");
        assert!(find_llm_model(&models, "").is_none());

        let assigned = AiAssignments {
            chat: Some("my-row".into()),
            caption: Some(vec![rows[1].id.clone().unwrap(), "my-row".into()]),
            ..Default::default()
        };
        let models = llm_models(&rows, &assigned);
        assert_eq!(default_chat_model(&models).unwrap().id, "my-row");
        assert_eq!(models.iter().filter(|row| row.chat_default).count(), 1);
        assert_eq!(captions(&models), ["llava:7b", "qwen3-vl-2b"]);

    }

    #[test]
    fn derived_ids_are_stable_and_ignore_trailing_slashes() {
        let a = derive_row_id("ollama", "http://h:11434/", "m");
        let b = derive_row_id("Ollama", "http://h:11434", " m ");
        assert_eq!(a, b);
        assert_eq!(a.len(), 12);
        assert_ne!(a, derive_row_id("ollama", "http://h:11434", "n"));
    }

    /// With no endpoint table set, the Ollama row is a model row of its own:
    /// chat and captions have a model without any other setting (the
    /// per-provider model settings that used to supply it are gone).
    #[test]
    fn the_default_table_serves_one_ollama_model_for_chat_and_captions() {
        let rows = installed_ai_endpoints(None);
        let ollama = rows.iter().find(|row| row.service == "ollama").expect("an ollama row");
        assert_eq!(ollama.model, crate::ai_services::get("ollama").unwrap().model);
        assert!(ollama.model.is_some());
        assert!(ollama.id.is_some());
        assert_eq!(rows.iter().filter(|row| row.is_llm()).count(), 1);
        let models = llm_models(&rows, &crate::ai_backends::AiAssignments::default());
        assert!(models[0].chat_default && models[0].caption);
    }

    /// AR-40: the default table is the services the setup installed
    /// (`AI_INSTALLED_SERVICES`), every one it can install when it did not
    /// say; Ollama at the setup's `OLLAMA_HOST`.
    #[test]
    fn the_default_table_is_what_the_setup_installed() {
        let services = |installed: Option<&str>| installed_ai_endpoints(installed).into_iter().map(|row| row.service).collect::<Vec<_>>();
        assert_eq!(services(None), ["ollama", "whisper", "yomitoku", "face", "clip", "kokoro", "separator"]);
        assert_eq!(services(Some("whisper yomitoku clip")), ["whisper", "yomitoku", "clip"]);
        assert!(services(Some("")).is_empty());
        assert_eq!(installed_ai_endpoints(Some("whisper"))[0].url, "http://127.0.0.1:8604");
        assert_eq!(local_url("ollama", 11434), "http://127.0.0.1:11434");
        crate::env::set_for_test("OLLAMA_HOST", Some("0.0.0.0:11500"));
        assert_eq!(local_url("ollama", 11434), "http://127.0.0.1:11500");
        assert_eq!(local_url("whisper", 8604), "http://127.0.0.1:8604", "the bind is Ollama's alone");
        crate::env::set_for_test("OLLAMA_HOST", Some("http://10.0.0.3:11434"));
        assert_eq!(local_url("ollama", 11434), "http://10.0.0.3:11434");
        crate::env::set_for_test("OLLAMA_HOST", None);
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
        let models = llm_models(&rows, &Default::default());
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
        let models = llm_models(&rows, &Default::default());
        assert_eq!(models[0].temperature, Some(0.6));
        assert_eq!(models[0].context_length, Some(16384));
        assert_eq!(models[0].images, None, "Ollama answers whether a model takes images; the row does not say");
    }

    /// The depths a row lets the user choose from (T, 10-24): kept in the
    /// order shallow to deep without repeats, a value this build does not
    /// cannot send costs the value (not the list), an empty list is none,
    /// a value this build does not know costs the row, and a row that is not
    /// an LLM has none.
    #[test]
    fn a_row_keeps_the_depths_the_user_may_choose() {
        let rows = parse_ai_endpoints(
            r#"[{"group":"","service":"openai","url":"http://x/v1","model":"a","thinking_levels":["high","low","high","max"]},
                {"group":"","service":"openai","url":"http://x/v1","model":"b","thinking_levels":[]},
                {"group":"","service":"openai","url":"http://x/v1","model":"c","thinking_levels":["high","ultra"]},
                {"group":"","service":"whisper","url":"http://127.0.0.1:8604","thinking_levels":["low"]}]"#,
        );
        assert_eq!(rows.len(), 3, "a value this build does not know costs the row");
        assert_eq!(rows[0].thinking_levels, Some(vec![ThinkingLevel::Low, ThinkingLevel::High]));
        assert_eq!(rows[1].thinking_levels, None);
        assert_eq!(rows[2].thinking_levels, None);
        let models = llm_models(&rows, &Default::default());
        assert_eq!(models[0].thinking_levels, vec![ThinkingLevel::Low, ThinkingLevel::High]);
        assert_eq!(models[0].to_endpoint().thinking_levels, Some(vec![ThinkingLevel::Low, ThinkingLevel::High]));
        assert!(serde_json::to_value(&rows[1]).unwrap().get("thinking_levels").is_none(), "none is not written back");
    }

    /// A row says how its model thinks (chat-features-2026-10-22.md T1):
    /// the values come back through the parse and `to_endpoint`, a way of
    /// saying it that belongs to another family is dropped, a value this
    /// build does not know costs the row, and a row that is not an LLM has
    /// none.
    #[test]
    fn a_row_keeps_how_its_model_thinks() {
        let rows = parse_ai_endpoints(
            r#"[{"group":"","service":"openai","url":"http://127.0.0.1:8080/v1","model":"q","thinking":"toggle","thinking_level":"high","thinking_wire":"chat_template_kwargs"},
                {"group":"","service":"anthropic","url":"https://api.anthropic.com","model":"c","thinking":"always","thinking_wire":"reasoning_effort"},
                {"group":"","service":"ollama","url":"http://127.0.0.1:11434","model":"m","thinking_wire":"disabled"},
                {"group":"","service":"anthropic","url":"https://api.anthropic.com","model":"d","thinking":"none","thinking_wire":"between_tools"},
                {"group":"","service":"whisper","url":"http://127.0.0.1:8604","thinking":"toggle","thinking_level":"low","thinking_wire":"disabled"},
                {"group":"","service":"openai","url":"http://127.0.0.1:8080/v1","model":"u","thinking":"auto"},
                {"group":"","service":"openai","url":"http://127.0.0.1:8080/v1","model":"v","thinking_level":"ultra"}]"#,
        );
        assert_eq!(rows.len(), 5, "a value this build does not know costs the row");
        assert_eq!((rows[0].thinking, rows[0].thinking_level, rows[0].thinking_wire), (Some(ThinkingSupport::Toggle), Some(ThinkingLevel::High), Some(ThinkingWire::ChatTemplateKwargs)));
        assert_eq!((rows[1].thinking, rows[1].thinking_level, rows[1].thinking_wire), (Some(ThinkingSupport::Always), None, None));
        assert_eq!((rows[2].thinking, rows[2].thinking_wire), (None, None));
        assert_eq!((rows[3].thinking, rows[3].thinking_wire), (Some(ThinkingSupport::Unsupported), Some(ThinkingWire::BetweenTools)));
        assert_eq!((rows[4].thinking, rows[4].thinking_level, rows[4].thinking_wire), (None, None, None));
        let models = llm_models(&rows, &Default::default());
        assert_eq!(models[0].to_endpoint().thinking_wire, Some(ThinkingWire::ChatTemplateKwargs));
        let back = models[0].to_endpoint();
        assert_eq!((back.thinking, back.thinking_level), (Some(ThinkingSupport::Toggle), Some(ThinkingLevel::High)));
        let saved = serde_json::to_value(&rows[3]).unwrap();
        assert_eq!((saved["thinking"].as_str(), saved["thinking_wire"].as_str()), (Some("none"), Some("between_tools")));
        assert!(serde_json::to_value(&rows[2]).unwrap().get("thinking").is_none(), "auto is not written back");
    }

    /// A row keeps only the depths its family sends (thinking-levels-all-2026-10-24.md):
    /// what the user may choose and the row's own depth alike.
    #[test]
    fn a_row_keeps_only_the_depths_its_family_sends() {
        use ThinkingLevel::*;
        let all = r#"["minimal","low","medium","high","xhigh","max"]"#;
        let rows = parse_ai_endpoints(&format!(
            r#"[{{"group":"","service":"openai","url":"http://x/v1","model":"g","thinking_level":"max","thinking_levels":{all}}},
                {{"group":"","service":"anthropic","url":"https://api.anthropic.com","model":"c","thinking_level":"minimal","thinking_levels":{all}}},
                {{"group":"","service":"ollama","url":"http://127.0.0.1:11434","model":"m","thinking_level":"high","thinking_levels":{all}}}]"#
        ));
        let models = llm_models(&rows, &Default::default());
        let depths = |row: &LlmModel| (row.thinking_level, row.thinking_levels.clone());
        assert_eq!(depths(&models[0]), (None, vec![Minimal, Low, Medium, High, Xhigh]), "max is not OpenAI's");
        assert_eq!(depths(&models[1]), (None, vec![Low, Medium, High, Xhigh, Max]), "minimal is not Anthropic's");
        assert_eq!(depths(&models[2]), (Some(High), vec![Low, Medium, High]));
    }

    /// What a call of a row reads is the row's (`LlmModel::wire`), and a row
    /// the captions are assigned to sees images unless its `images` says no.
    #[test]
    fn a_call_reads_the_rows_own_and_a_caption_row_sees_images() {
        use crate::ai_backends::AiAssignments;
        let rows = parse_ai_endpoints(
            r#"[{"group":"","service":"openai","url":"https://x/v1","model":"a","id":"a","api_key":"k","temperature":"0.4","context_length":9000,"thinking":"toggle","thinking_level":"low","thinking_levels":["high","low"],"thinking_wire":"chat_template_kwargs"},
                {"group":"","service":"openai","url":"https://x/v1","model":"b","id":"b","images":false},
                {"group":"","service":"openai","url":"https://x/v1","model":"c","id":"c"}]"#,
        );
        let wire = |caption: &[&str]| {
            let assignments = AiAssignments { caption: Some(caption.iter().map(|id| id.to_string()).collect()), ..Default::default() };
            llm_models(&rows, &assignments).iter().map(LlmModel::wire).collect::<Vec<_>>()
        };
        let plain = wire(&[]);
        let a = &plain[0];
        assert_eq!((a.id.as_str(), a.provider, a.url.as_str(), a.api_key.as_deref(), a.model.as_str()), ("a", LlmProvider::OpenAi, "https://x/v1", Some("k"), "a"));
        assert_eq!((a.temperature, a.context_length, a.thinking, a.thinking_level), (Some(0.4), Some(9000), Some(ThinkingSupport::Toggle), Some(ThinkingLevel::Low)));
        assert_eq!((a.thinking_levels.clone(), a.thinking_wire), (vec![ThinkingLevel::Low, ThinkingLevel::High], Some(ThinkingWire::ChatTemplateKwargs)));
        assert_eq!(plain.iter().map(|row| row.images).collect::<Vec<_>>(), [None, Some(false), None]);
        let captioned = wire(&["a", "b", "c"]);
        assert_eq!(captioned.iter().map(|row| row.images).collect::<Vec<_>>(), [Some(true), Some(false), Some(true)], "the row's own no stands");
    }

    /// Only an LLM row has an LLM server, asked with the row's key.
    #[test]
    fn only_an_llm_row_has_an_llm_server() {
        let http = crate::http::Clients::new(None).unwrap().llm();
        assert!(AiEndpoint::new("yomitoku", "http://127.0.0.1:8601", "gpu1").llm_server(&http).is_none());
        let ollama = AiEndpoint::new("ollama", "http://127.0.0.1:11434/", "gpu1").llm_server(&http).unwrap();
        assert_eq!(ollama.base_url(), "http://127.0.0.1:11434");
        assert!(AiEndpoint::new("anthropic", "https://api.anthropic.com", "cloud").llm_server(&http).is_some());
    }

    /// The window an Ollama is asked for is the environment's where it says
    /// one, the wire's bounds where it does not.
    #[test]
    fn the_ollama_window_is_the_environments() {
        let window = |min: Option<&str>, max: Option<&str>| {
            crate::env::set_for_test("AI_OLLAMA_NUM_CTX_MIN", min);
            crate::env::set_for_test("AI_OLLAMA_NUM_CTX_MAX", max);
            let window = ollama_window();
            crate::env::set_for_test("AI_OLLAMA_NUM_CTX_MIN", None);
            crate::env::set_for_test("AI_OLLAMA_NUM_CTX_MAX", None);
            (window.min(), window.max())
        };
        assert_eq!(window(None, None), (8192, 32768));
        assert_eq!(window(Some("4096"), None), (4096, 32768));
        assert_eq!(window(None, Some("65536")), (8192, 65536));
        assert_eq!(window(Some("16384"), Some("4096")), (16384, 16384), "a ceiling below the floor is the floor");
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
        let models = llm_models(&rows, &Default::default());
        assert_eq!(models.iter().map(|row| row.max_parallel).collect::<Vec<_>>(), [1, 4, MAX_PARALLEL_CALLS as usize, 1]);
        assert_eq!(models[1].to_endpoint().max_parallel, Some(4));
        assert_eq!(models[0].to_endpoint().max_parallel, None);
    }

    /// The tests that set the families' key variables hold this one at a time: they
    /// write the same process-wide variables, and one's `None` would land in the
    /// middle of the other's assertions.
    static FAMILY_KEY_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A row sends its own key; only an `openai` or `anthropic` row falls
    /// back to its family's environment variable.
    #[test]
    fn a_row_sends_its_own_key_and_only_the_hosted_families_fall_back_to_the_env() {
        let _one_at_a_time = FAMILY_KEY_ENV.lock().unwrap_or_else(|error| error.into_inner());
        crate::env::set_for_test("OPENAI_API_KEY", Some("env-key"));
        let with_key = AiEndpoint {
            api_key: Some("row-key".to_string()),
            ..AiEndpoint::new("openai", "https://x/v1", "cloud")
        };
        assert_eq!(with_key.api_key_to_send().as_deref(), Some("row-key"));
        let without_key = AiEndpoint {
            api_key: None,
            ..with_key.clone()
        };
        assert_eq!(without_key.api_key_to_send().as_deref(), Some("env-key"));
        let ollama = AiEndpoint { service: "ollama".to_string(), ..with_key.clone() };
        assert_eq!(ollama.api_key_to_send().as_deref(), Some("row-key"));
        let whisper = AiEndpoint { service: "whisper".to_string(), ..without_key.clone() };
        assert_eq!(whisper.api_key_to_send(), None, "no env fallback outside the hosted families");
        crate::env::set_for_test("OPENAI_API_KEY", None);
        assert_eq!(without_key.api_key_to_send(), None);
    }

    /// An embedding row is the embedding service of this AI-Router unless it is
    /// OpenAI's own endpoint: a name the URL cannot place (a dotted name outside the
    /// private suffixes) is a hosted API only with a key, as the rest of the rows
    /// are by their URL.
    #[test]
    fn an_embedding_row_is_ours_unless_it_has_a_key_at_a_public_name() {
        let embedding = |url: &str, key: Option<&str>| AiEndpoint { api_key: key.map(str::to_string), ..AiEndpoint::new("embedding", url, "gpu1") };
        assert!(!embedding("http://127.0.0.1:6900", None).is_hosted_api());
        assert!(!embedding("http://embed.example.net:6900", None).is_hosted_api(), "our node under a public name: no key, not a hosted API");
        assert!(embedding("https://api.openai.com/v1", Some("sk")).is_hosted_api());
        assert!(!embedding("https://api.openai.com/v1", None).is_hosted_api(), "OpenAI without a key is not usable as one");
        assert!(AiEndpoint::new("whisper", "https://x.example.net", "gpu1").is_hosted_api(), "the other services are by their URL");
        assert!(crate::gpu_group::row_takes_gpu(&embedding("http://embed.example.net:6900", None)));
        assert!(!crate::gpu_group::row_takes_gpu(&embedding("https://api.openai.com/v1", Some("sk"))));
    }

    /// The embedding service is guarded by the loopback owner check, so a row of
    /// it at an address of ours drops the key it was given; a hosted API's row
    /// (OpenAI's own endpoint) keeps it.
    #[test]
    fn an_embedding_row_of_ours_has_no_key() {
        let rows = parse_ai_endpoints(
            r#"[{"service":"embedding","url":"http://127.0.0.1:6900","group":"gpu1","model":"bge-m3","api_key":"old"},
                {"service":"embedding","url":"http://100.64.0.9:6900","group":"gpu2","model":"bge-m3","api_key":"old"},
                {"service":"embedding","url":"https://api.openai.com/v1","group":"cloud","model":"text-embedding-3-small","api_key":"sk"},
                {"service":"whisper","url":"http://127.0.0.1:8604","group":"gpu1","api_key":"kept"}]"#,
        );
        assert_eq!(rows.iter().map(|row| row.api_key.as_deref()).collect::<Vec<_>>(), [None, None, Some("sk"), Some("kept")]);
    }

    /// An `anthropic` row keeps its own key and falls back to its own
    /// environment variable, never to the OpenAI one; it lands in `cloud`.
    #[test]
    fn an_anthropic_row_has_its_own_key_and_group() {
        let _one_at_a_time = FAMILY_KEY_ENV.lock().unwrap_or_else(|error| error.into_inner());
        crate::env::set_for_test("OPENAI_API_KEY", Some("openai-env"));
        crate::env::set_for_test("ANTHROPIC_API_KEY", Some("anthropic-env"));
        let rows = parse_ai_endpoints(
            r#"[{"service":"anthropic","url":"https://api.anthropic.com","group":"","model":"claude-x","api_key":" row "},
                {"service":"anthropic","url":"https://api.anthropic.com","group":"","model":"claude-y"}]"#,
        );
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.is_llm() && row.group == DEFAULT_OPENAI_ENDPOINT_GROUP));
        assert_eq!(rows[0].api_key_to_send().as_deref(), Some("row"));
        assert_eq!(rows[1].api_key_to_send().as_deref(), Some("anthropic-env"));
        let models = llm_models(&rows, &Default::default());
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

    /// Only an address on the public internet is one: the loopback, the private and special
    /// ranges are not, whatever form carries them. The IPv4-translated form
    /// (`::ffff:0:a.b.c.d`) went through as public until the proxy this was shared with was
    /// taken out (chat-product-split-a3-2026-11-15.md).
    #[test]
    fn only_public_addresses_are_public() {
        for blocked in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1",
            "0.0.0.0", "224.0.0.1", "::1", "::", "fd00::1", "fe80::1", "::ffff:127.0.0.1",
            "::ffff:10.0.0.1", "::127.0.0.1", "64:ff9b::7f00:1", "2001:db8::1",
            // Translation prefixes that carry a private IPv4 address (RS-19).
            "2002:7f00:1::1", "2002:a00:1::1", "2002:c0a8:101::", "2001:0:4136:e378:8000:63bf:3fff:fdd2", "64:ff9b:1::a00:1", "64:ff9b:1:ffff::1",
            // IPv4-translated (RFC 2765): `::ffff:0:0/96`.
            "::ffff:0:7f00:1", "::ffff:0:a00:1", "::ffff:0:c0a8:101", "::ffff:0:a9fe:a9fe", "0:0:0:0:ffff:0:0:0",
        ] {
            assert!(!is_public_address(blocked.parse().unwrap()), "{blocked}");
        }
        for public in ["93.184.216.34", "1.1.1.1", "2606:4700:4700::1111", "::ffff:93.184.216.34", "::ffff:0:5db8:d822", "2001:4860:4860::8888", "2a00:1450:4001::1"] {
            assert!(is_public_address(public.parse().unwrap()), "{public}");
        }
        // The guess follows: a translated loopback is not a hosted API's address.
        assert_eq!(row_reach("http://[::ffff:0:7f00:1]:8080"), RowReach::OtherNode);
        assert_eq!(row_reach("http://[::ffff:0:5db8:d822]/v1"), RowReach::HostedApi);
    }
}
