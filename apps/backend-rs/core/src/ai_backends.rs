//! What each service of the endpoint table is to the settings screen, and
//! what each row is used for (chat-features-2026-10-22.md W).
//!
//! The screen used to decide by the service's name which fields a row shows
//! (a key for `openai`, a model for the three LLM families), and the backend
//! decided the same things again in its own places (which fields a row keeps,
//! which rows are measured). [`traits`] is the one table: the screen draws a
//! row from it, [`crate::config::normalize_ai_endpoints`] keeps the fields it
//! names, and the benchmark asks it what a row is measured by default. A
//! field added to the rows is a [`RowField`] and a line in the family's list
//! ([`llm_row_fields`] for the LLM families).
//!
//! What an LLM row is for (the chat's default, the captions, the subtitles'
//! translation) is not a flag on the row but [`AiAssignments`], one setting:
//! a row is where a service runs, an assignment is what it is used for. The
//! other services are not assigned: every row of their family is used, and
//! the backend picks among them (`row_choice`,
//! ai-purpose-assignments-2026-10-26.md).

use crate::ai_services::{self, Family};
use crate::config::{row_reach, AiEndpoint, RowReach, DEFAULT_AI_ENDPOINT_GROUP};
use llm_wire::llm::LlmProvider;
use serde::{Deserialize, Serialize};

/// A field an endpoint row may carry besides its service, URL, group, key
/// and id, which every row has: the key the server at the URL asks for
/// (`AiEndpoint::api_key`) is one whatever the service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RowField {
    Model,
    Label,
    Temperature,
    ContextLength,
    /// The images switch: only where the server cannot be asked.
    Images,
    ConfirmReads,
    /// How the model thinks (T): `auto`, `toggle`, `always`, `none`.
    Thinking,
    ThinkingLevel,
    /// The depths the user may choose from (a subset of the family's
    /// [`ServiceTraits::thinking_levels`]).
    ThinkingLevels,
    /// Only for a family with more than one way ([`ServiceTraits::thinking_wires`]).
    ThinkingWire,
    /// How many calls the row takes at once (L).
    MaxParallel,
    /// Whether the dashboard measures the row (X).
    Benchmark,
    /// `image-gen`: images per request, and the longest side (N).
    MaxImages,
    MaxImageSide,
    /// `music-gen` and `hyperflow`: the longest piece or clip (R).
    MaxDuration,
    /// The engine's version and licence, in the admin's words
    /// (`image-gen`, `music-gen`, `yue2-turbo`, `tts-wrapper`, `triposr`, `hyperflow`).
    LicenseNote,
    /// `separation`: the models of the engine users may ask for (U).
    AllowedModels,
    /// `openai`: the server is a `llama-server` in router mode, which the
    /// router can ask to unload a model (`AiEndpoint::router_mode`).
    RouterMode,
}

/// What an LLM row can be assigned to. A row serves a use when its
/// service's [`ServiceTraits::purposes`] lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Chat,
    Caption,
    SubtitleTranslation,
}

impl Purpose {
    pub const ALL: [Purpose; 3] = [Purpose::Chat, Purpose::Caption, Purpose::SubtitleTranslation];
}

/// One service as the settings screen draws its rows. The table is static
/// (the setup page needs it too, before any server can be asked), so the web
/// app gets it as a generated constant (`AI_SERVICE_TRAITS` in
/// aiSettings.generated.ts of apps/ai-types), not from a request.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
// Every `Option` here is left out when it is none.
#[cfg_attr(any(test, feature = "test-support"), ts(optional_fields))]
pub struct ServiceTraits {
    pub service: String,
    pub family: Family,
    /// The fields a row of it takes; the others are dropped when a row is
    /// read.
    pub fields: Vec<RowField>,
    /// The backend pulls a model the server does not have (Ollama).
    pub can_pull: bool,
    /// Switching its GPU group lets go of its model (`/api/ai/unload`, or
    /// Ollama's `keep_alive: 0`). A line of the family: whether a row of it
    /// does is [`Self::unloads`], which an `openai` row's `router_mode` changes
    /// (new-backends-l1-2026-11-15.md).
    pub can_unload: bool,
    /// Measured unless the admin turns it off (a row on a hosted API is not,
    /// whatever this says: it would be billed).
    pub benchmark_by_default: bool,
    /// What its rows can be assigned to.
    pub purposes: Vec<Purpose>,
    /// The group of a row whose admin left it blank.
    pub default_group: String,
    /// The ways a row may say whether its model thinks, the default first;
    /// empty for a family with one way.
    pub thinking_wires: Vec<crate::thinking::ThinkingWire>,
    /// The depths its API takes, shallow to deep (`LlmProvider::thinking_levels`);
    /// empty for a service that does not think.
    pub thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    /// What a new row's URL looks like (empty for an engine hosted
    /// elsewhere, which has no port of the list).
    pub url_example: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_example: Option<String>,
}

impl ServiceTraits {
    /// Whether its group must hold nothing else: a service that cannot let
    /// its model go keeps the device to itself, since nothing else would ever
    /// be granted it. The embedding service lets its model go like the others
    /// (embedding-not-resident-2026-11-15.md), so it shares its group.
    pub fn needs_group_alone(&self, row: &AiEndpoint) -> bool {
        !self.unloads(row)
    }

    /// Whether switching the GPU group lets go of the model of `row`: the
    /// family's [`Self::can_unload`], or, for the one family that takes the
    /// field, a row that says `router_mode` (a llama-server in router mode,
    /// sent `POST /models/unload`; a single-model server or a cloud API is
    /// sent nothing, so its group stays its own,
    /// new-backends-l1-2026-11-15.md). The one place a row's word changes
    /// what the family does.
    pub fn unloads(&self, row: &AiEndpoint) -> bool {
        self.can_unload || (self.takes(RowField::RouterMode) && row.router_mode == Some(true))
    }

    pub fn takes(&self, field: RowField) -> bool {
        self.fields.contains(&field)
    }

    pub fn serves(&self, purpose: Purpose) -> bool {
        self.purposes.contains(&purpose)
    }
}

/// The table's line for `service`; `None` for a name the list does not have.
pub fn traits(service: &str) -> Option<ServiceTraits> {
    let spec = ai_services::get(service.trim())?;
    let traits = match spec.family {
        Family::Llm => {
            let provider = LlmProvider::of(&spec.name)?;
            ServiceTraits {
                service: spec.name.clone(),
                family: spec.family,
                fields: llm_row_fields(provider),
                can_pull: provider.pulls_models(),
                can_unload: provider.unloads(),
                benchmark_by_default: true,
                purposes: vec![Purpose::Chat, Purpose::Caption, Purpose::SubtitleTranslation],
                default_group: crate::config::default_llm_group(provider).to_string(),
                thinking_wires: provider.thinking_wires().to_vec(),
                thinking_levels: provider.thinking_levels().to_vec(),
                url_example: provider.url_example(spec.port),
                model_example: Some(spec.model.clone().unwrap_or_else(|| provider.model_example().to_string())),
            }
        }
        // A service of the AI services' protocols (docs/ai-service-protocols.md):
        // one model, loaded on use and let go of by `/api/ai/unload`. Not
        // assigned: every row of it is used. The generators are heavy and
        // measured only when the admin says.
        family => {
            let benchmark_by_default = !matches!(
                family,
                Family::ImageGen | Family::MusicGen | Family::Yue2Turbo | Family::Embedding | Family::TtsWrapper | Family::Triposr | Family::Hyperflow
            );
            ServiceTraits {
                service: spec.name.clone(),
                family,
                fields: match family {
                    Family::ImageGen => vec![RowField::Benchmark, RowField::MaxImages, RowField::MaxImageSide, RowField::LicenseNote],
                    // The longest piece holds for an engine that makes the
                    // length it is asked (`length: "duration"`); YuE2's
                    // follows its lyrics and is not cut.
                    Family::MusicGen => vec![RowField::Benchmark, RowField::MaxDuration, RowField::LicenseNote],
                    Family::Yue2Turbo => vec![RowField::Benchmark, RowField::LicenseNote],
                    // The three engines of new-backends-2026-11-15.md. The wrapper is
                    // measured when the admin says (it starts its engines on demand);
                    // TripoSR and HyperFlow are not measured at all, and a call of
                    // either is one at a time whatever the admin says (the engine's
                    // lock, the one job at a time).
                    Family::TtsWrapper => vec![RowField::Benchmark, RowField::LicenseNote],
                    Family::Triposr => vec![RowField::LicenseNote],
                    Family::Hyperflow => vec![RowField::LicenseNote, RowField::MaxDuration],
                    Family::Separation => vec![RowField::Benchmark, RowField::AllowedModels],
                    // The model it serves, in the admin's words (what a reply says it
                    // was made by), and how many calls its server takes at once
                    // (`--parallel`). Not measured by the dashboard.
                    Family::Embedding => vec![RowField::Model, RowField::MaxParallel],
                    _ => vec![RowField::Benchmark],
                },
                can_pull: false,
                // YuE2-Turbo keeps its weights on the device and has no way
                // to let them go (yue2-music-backends-2026-10-29.md). The
                // embedding service does, as the others of the protocols do
                // (`POST /api/ai/unload`).
                can_unload: !matches!(family, Family::Yue2Turbo),
                benchmark_by_default,
                purposes: Vec::new(),
                default_group: DEFAULT_AI_ENDPOINT_GROUP.to_string(),
                thinking_wires: Vec::new(),
                thinking_levels: Vec::new(),
                url_example: spec.port.map(|port| format!("http://127.0.0.1:{port}")).unwrap_or_default(),
                model_example: None,
            }
        }
    };
    Some(traits)
}

/// The fields a row of an LLM family takes, from what the wire says of the
/// family: the images switch where the server cannot be asked
/// (`LlmProvider::server_says_images`: Ollama's `/api/show` answers it); no
/// temperature where the models refuse the sampling fields
/// (`LlmProvider::takes_sampling`: Anthropic's, with a 400); the way of saying
/// it thinks where there is more than one (`LlmProvider::thinking_wires`).
fn llm_row_fields(provider: LlmProvider) -> Vec<RowField> {
    use RowField::*;
    let mut fields = vec![Model, Label];
    if provider.takes_sampling() {
        fields.push(Temperature);
    }
    fields.push(ContextLength);
    if !provider.server_says_images() {
        fields.push(Images);
    }
    fields.extend([ConfirmReads, Thinking, ThinkingLevel, ThinkingLevels]);
    if !provider.thinking_wires().is_empty() {
        fields.push(ThinkingWire);
    }
    // Only an OpenAI-compatible server may be a llama-server in router mode.
    if provider.has_router_mode() {
        fields.push(RouterMode);
    }
    fields.extend([MaxParallel, Benchmark]);
    fields
}

/// Whether the engine of `service` speaks an API of its own (`tts-wrapper`,
/// `triposr`, `hyperflow`), so that a row of it is to be at a loopback or
/// private address, key or no key ([`crate::config::check_ai_endpoints`],
/// `Invalid::NeedsPrivateAddress`). By the family, never by the engine's name.
pub fn speaks_own_api(service: &str) -> bool {
    ai_services::family_of(service.trim()).is_some_and(Family::is_own_api_engine)
}

/// Every service's line, in the list's order.
pub fn all_traits() -> Vec<ServiceTraits> {
    ai_services::names().iter().filter_map(|name| traits(name)).collect()
}

/// Whether the dashboard measures `row` when its admin did not say: what its
/// service says, and never a row on a hosted API, which bills each call and
/// whose timings say more of the network than of the model.
pub fn benchmark_by_default(row: &AiEndpoint) -> bool {
    traits(&row.service).is_some_and(|traits| traits.takes(RowField::Benchmark) && traits.benchmark_by_default)
        && row_reach(&row.url) != RowReach::HostedApi
}

/// Whether the dashboard measures `row`: the admin's switch, else
/// [`benchmark_by_default`]. The one place that decides (X1).
pub fn benchmarks(row: &AiEndpoint) -> bool {
    traits(&row.service).is_some_and(|traits| traits.takes(RowField::Benchmark)) && row.benchmark.unwrap_or_else(|| benchmark_by_default(row))
}

/// What each use goes to, by row id: the chat's one default row, and the
/// rows the captions and the subtitles' translation may run on (the backend
/// picks one of them for each piece of work, `row_choice`). Unset
/// is the default, one row: the first LLM row for the chat, and the chat's
/// row for the captions and the subtitles' translation. The captions' default leaves out a row on a hosted API: the
/// index sends every image and video frame, and an API bills each (none is
/// sent there unless the admin assigns it). The subtitles' default keeps only
/// a row on this machine: a transcript is sent to another node or a hosted
/// API only where the admin assigned that row to it. An id that names no row of the
/// table, or a row that cannot serve the use, is passed over.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(optional_fields))]
#[serde(default, deny_unknown_fields)]
pub struct AiAssignments {
    /// The chat's model unless the user switches: one row, the model the
    /// chat opens on (ai-chat-default-single-2026-10-26.md).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// The rows the index captions with (the batch picks one whose group is
    /// free). Empty: no captions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<Vec<String>>,
    /// Empty reads as unset: the chat's row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_translation: Option<Vec<String>>,
}

/// Whether `row` can serve `purpose`: its service serves it, and an LLM row
/// has a model.
fn serves(row: &AiEndpoint, purpose: Purpose) -> bool {
    traits(&row.service).is_some_and(|traits| traits.serves(purpose)) && (!row.is_llm() || row.model.is_some())
}

impl AiAssignments {
    /// The ids the setting holds for `purpose`.
    pub fn assigned(&self, purpose: Purpose) -> Option<Vec<String>> {
        match purpose {
            Purpose::Chat => self.chat.clone().map(|id| vec![id]),
            Purpose::Caption => self.caption.clone(),
            Purpose::SubtitleTranslation => self.subtitle_translation.clone(),
        }
    }

    /// The rows `purpose` goes to, by id, in the table's order (the chat's,
    /// one at most). Empty when no row serves it, or the captions were
    /// assigned none.
    pub fn rows_for(&self, purpose: Purpose, rows: &[AiEndpoint]) -> Vec<String> {
        let serving = |id: &str| rows.iter().any(|row| row.id.as_deref() == Some(id) && serves(row, purpose));
        if let Some(ids) = self.assigned(purpose) {
            if ids.is_empty() {
                return Vec::new();
            }
            let valid: Vec<String> = rows
                .iter()
                .filter_map(|row| row.id.clone())
                .filter(|id| ids.contains(id) && serving(id))
                .collect();
            if !valid.is_empty() {
                return valid;
            }
        }
        match purpose {
            Purpose::Caption => self
                .rows_for(Purpose::Chat, rows)
                .into_iter()
                .filter(|id| rows.iter().any(|row| row.id.as_deref() == Some(id.as_str()) && row_reach(&row.url) != RowReach::HostedApi))
                .collect(),
            // The chat's row, if it is on this machine: the transcript goes to
            // the model unasked, so a row on another node or a hosted API only
            // takes it when the admin assigned it (open-research-priority-fixes-2026-10-26.md).
            Purpose::SubtitleTranslation => self
                .rows_for(Purpose::Chat, rows)
                .into_iter()
                .filter(|id| rows.iter().any(|row| row.id.as_deref() == Some(id.as_str()) && row_reach(&row.url) == RowReach::ThisMachine))
                .collect(),
            Purpose::Chat => rows.iter().find(|row| serves(row, purpose)).and_then(|row| row.id.clone()).into_iter().collect(),
        }
    }

    /// The setting as the backend reads it: ids trimmed, blanks and
    /// repeats dropped; a blank chat and an empty list of the subtitles are
    /// unset (only the captions can be turned off).
    pub fn normalized(self) -> Self {
        let ids = |ids: Option<Vec<String>>| {
            ids.map(|ids| {
                let mut kept: Vec<String> = Vec::new();
                for id in ids.into_iter().map(|id| id.trim().to_string()).filter(|id| !id.is_empty()) {
                    if !kept.contains(&id) {
                        kept.push(id);
                    }
                }
                kept
            })
        };
        let some = |ids: Option<Vec<String>>| ids.filter(|ids| !ids.is_empty());
        Self {
            chat: self.chat.map(|id| id.trim().to_string()).filter(|id| !id.is_empty()),
            caption: ids(self.caption),
            subtitle_translation: some(ids(self.subtitle_translation)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parse_ai_endpoints;

    fn table(rows: serde_json::Value) -> Vec<AiEndpoint> {
        parse_ai_endpoints(&rows.to_string())
    }

    /// Every service of the list has a line, and the families' differences
    /// are its lines: the images switch for the hosted families,
    /// pulling and the images answer for Ollama, no temperature for
    /// Anthropic, nothing of a model for the AI services.
    #[test]
    fn each_service_has_its_line() {
        assert_eq!(all_traits().len(), ai_services::names().len());
        let line = |service: &str| traits(service).unwrap();
        assert!(line("ollama").can_pull && !line("ollama").takes(RowField::Images));
        assert_eq!(line("ollama").model_example.as_deref(), ai_services::get("ollama").unwrap().model.as_deref());
        assert_eq!(line("whisper").url_example, "http://127.0.0.1:8604");
        assert!(line("openai").takes(RowField::Images) && line("openai").takes(RowField::Temperature));
        assert!(!line("anthropic").takes(RowField::Temperature));
        assert_eq!(line("anthropic").default_group, "cloud");
        assert_eq!(line("whisper").fields, [RowField::Benchmark]);
        assert!(line("image-gen").takes(RowField::MaxImageSide) && line("image-gen").takes(RowField::MaxImages) && !line("image-gen").takes(RowField::MaxDuration));
        assert!(line("music-gen").takes(RowField::MaxDuration) && line("music-gen").takes(RowField::LicenseNote) && !line("music-gen").takes(RowField::MaxImages));
        assert!(line("yomitoku").can_unload && line("yomitoku").purposes.is_empty());
        assert!(line("ollama").serves(Purpose::Chat) && !line("clip").serves(Purpose::Chat));
        assert!(traits("nope").is_none());
        assert!(line("image-gen").purposes.is_empty() && !line("image-gen").benchmark_by_default);
        assert!(line("kokoro").purposes.is_empty() && line("kokoro").benchmark_by_default, "a service of the protocols is used, not assigned");
        assert!(line("openai").takes(RowField::ThinkingWire) && !line("ollama").takes(RowField::ThinkingWire));
        assert_eq!(line("anthropic").thinking_wires.len(), 2);
    }

    /// An LLM family's fields, in the order the screen draws them, are made
    /// from what the wire says of the family (`llm_row_fields`).
    #[test]
    fn the_llm_families_take_their_fields_in_order() {
        use RowField::*;
        let fields = |service: &str| traits(service).unwrap().fields;
        assert_eq!(fields("ollama"), [Model, Label, Temperature, ContextLength, ConfirmReads, Thinking, ThinkingLevel, ThinkingLevels, MaxParallel, Benchmark]);
        assert_eq!(fields("openai"), [Model, Label, Temperature, ContextLength, Images, ConfirmReads, Thinking, ThinkingLevel, ThinkingLevels, ThinkingWire, RouterMode, MaxParallel, Benchmark]);
        assert_eq!(fields("anthropic"), [Model, Label, ContextLength, Images, ConfirmReads, Thinking, ThinkingLevel, ThinkingLevels, ThinkingWire, MaxParallel, Benchmark]);
        assert_eq!((traits("ollama").unwrap().default_group, traits("openai").unwrap().default_group), ("gpu1".to_string(), "cloud".to_string()));
    }

    /// An embedding row names its model and the calls its server takes at
    /// once and nothing else; it is not measured by the dashboard, can be
    /// unloaded (its service is asked, like the others), and shares its group
    /// with other services, unlike a service that has no way to let its model
    /// go. A row on the CPU is a row of a group of its own: the group is the
    /// device, and the budget of the GPU's group does not count it.
    #[test]
    fn an_embedding_row_is_unloaded_like_any_service_and_shares_its_group() {
        let line = traits("embedding").unwrap();
        assert_eq!(line.family, Family::Embedding);
        assert_eq!(line.fields, [RowField::Model, RowField::MaxParallel]);
        let any_row = AiEndpoint::new("embedding", "http://127.0.0.1:6900", "gpu1");
        assert!(line.can_unload && line.unloads(&any_row) && !line.needs_group_alone(&any_row) && !line.benchmark_by_default && line.purposes.is_empty());
        assert_eq!(line.url_example, "http://127.0.0.1:6900");
        assert!(traits("yue2-turbo").unwrap().needs_group_alone(&AiEndpoint::new("yue2-turbo", "http://10.0.0.5:9000", "gpu1")));
        let rows = table(serde_json::json!([
            {"service": "embedding", "url": "http://127.0.0.1:6900/", "group": "gpu1", "model": " bge-m3 ", "max_parallel": 4, "label": "x", "benchmark": true},
            {"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "gemma"},
        ]));
        assert_eq!((rows[0].model.as_deref(), rows[0].max_parallel, rows[0].label.as_deref(), rows[0].benchmark), (Some("bge-m3"), Some(4), None, None));
        assert!(!benchmarks(&rows[0]), "the dashboard does not measure an embedding server");
        let mut errors = Vec::new();
        crate::config::check_ai_endpoints(&rows, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        // One on the CPU is put in a group of its own, beside the GPU's, and a
        // service that lets its model go may share any group.
        let cpu = table(serde_json::json!([
            {"service": "embedding", "url": "http://127.0.0.1:6900", "group": "cpu"},
            {"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "gemma"},
            {"service": "whisper", "url": "http://127.0.0.1:8604", "group": "gpu1"},
        ]));
        let mut errors = Vec::new();
        crate::config::check_ai_endpoints(&cpu, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        let mut errors = Vec::new();
        let turbo = table(serde_json::json!([
            {"service": "yue2-turbo", "url": "http://10.0.0.5:9000", "group": "gpu1"},
            {"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "gemma"},
        ]));
        crate::config::check_ai_endpoints(&turbo, &mut errors);
        assert_eq!(errors.len(), 1, "a service that cannot let go still needs its group alone");
    }

    /// The lines of the three backends of new-backends-2026-11-15.md: each is
    /// hosted elsewhere, lets its model go (so it shares a group), is not
    /// assigned, and takes the fields the plan lists; none is measured unless the
    /// admin says so, and TripoSR's and HyperFlow's have no switch for it.
    #[test]
    fn the_new_backends_have_their_lines() {
        use RowField::*;
        let line = |service: &str| traits(service).unwrap();
        assert_eq!(line("tts-wrapper").fields, [Benchmark, LicenseNote]);
        assert_eq!(line("triposr").fields, [LicenseNote]);
        assert_eq!(line("hyperflow").fields, [LicenseNote, MaxDuration]);
        for (service, family) in [("tts-wrapper", Family::TtsWrapper), ("triposr", Family::Triposr), ("hyperflow", Family::Hyperflow)] {
            let line = line(service);
            let row = AiEndpoint::new(service, "http://10.0.0.5:9000", "gpu1");
            assert_eq!(line.family, family);
            assert!(line.can_unload && line.unloads(&row) && !line.needs_group_alone(&row), "{service} shares its group");
            assert!(!line.benchmark_by_default && line.purposes.is_empty() && !line.can_pull && line.url_example.is_empty(), "{service}");
            assert!(!line.takes(MaxParallel) && !line.takes(Model), "a row of {service} is one call at a time");
            assert!(speaks_own_api(service));
            assert!(!benchmark_by_default(&row), "{service} is not measured unless its admin says");
        }
        assert!(!benchmarks(&AiEndpoint::new("triposr", "http://10.0.0.5:8000", "gpu1")));
        for service in ["kokoro", "image-gen", "music-gen", "yue2-turbo", "openai", "ollama", "embedding", "whisper"] {
            assert!(!speaks_own_api(service), "{service}");
        }
        assert!(!speaks_own_api("nope"));
    }

    /// `router_mode` is the field of an `openai` row alone: another service's
    /// row drops it, an `openai` row keeps what its admin said (true or
    /// false), and it is what makes the row one that is sent an unload
    /// (`ServiceTraits::unloads`).
    #[test]
    fn router_mode_belongs_to_an_openai_row() {
        let rows = table(serde_json::json!([
            {"service": "openai", "url": "http://127.0.0.1:8080/v1", "group": "gpu1", "model": "a", "router_mode": true},
            {"service": "openai", "url": "http://127.0.0.1:8080/v1", "group": "gpu1", "model": "b", "router_mode": false},
            {"service": "openai", "url": "http://127.0.0.1:8080/v1", "group": "gpu1", "model": "c"},
            {"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "d", "router_mode": true},
            {"service": "anthropic", "url": "http://10.0.0.5:8000", "group": "remote1", "model": "e", "router_mode": true},
            {"service": "whisper", "url": "http://127.0.0.1:8604", "group": "gpu1", "router_mode": true},
        ]));
        assert_eq!(rows.iter().map(|row| row.router_mode).collect::<Vec<_>>(), [Some(true), Some(false), None, None, None, None]);
        assert!(traits("openai").unwrap().takes(RowField::RouterMode));
        assert!(!traits("ollama").unwrap().takes(RowField::RouterMode) && !traits("anthropic").unwrap().takes(RowField::RouterMode));
        let line = traits("openai").unwrap();
        assert!(line.unloads(&rows[0]) && !line.needs_group_alone(&rows[0]), "a router-mode row is let go of, so it shares its group");
        assert!(!line.unloads(&rows[1]) && line.needs_group_alone(&rows[1]), "a row that says false keeps its group to itself");
        assert!(!line.unloads(&rows[2]) && line.needs_group_alone(&rows[2]), "a row that says nothing is as it was");
        let ollama = AiEndpoint { router_mode: Some(true), ..AiEndpoint::new("ollama", "http://127.0.0.1:11434", "gpu1") };
        assert!(traits("ollama").unwrap().unloads(&ollama), "Ollama unloads by its family, as before");
        let anthropic = AiEndpoint { router_mode: Some(true), ..AiEndpoint::new("anthropic", "http://10.0.0.5:8000", "remote1") };
        assert!(!traits("anthropic").unwrap().unloads(&anthropic), "a family that does not take the field ignores it");
        let json = serde_json::to_value(&rows[2]).unwrap();
        assert!(json.get("router_mode").is_none(), "an unset field is left out");
    }

    /// The group rule follows the row: an `openai` row that says `router_mode`
    /// can be unloaded, so another service may share its group; one that does
    /// not keeps the group to itself, as it did.
    #[test]
    fn a_router_mode_row_may_share_its_group_and_one_without_it_may_not() {
        let check = |router_mode: serde_json::Value| {
            let rows = table(serde_json::json!([
                {"service": "openai", "url": "http://127.0.0.1:8080/v1", "group": "gpu1", "model": "a", "router_mode": router_mode},
                {"service": "whisper", "url": "http://127.0.0.1:8604", "group": "gpu1"},
            ]));
            let mut errors = Vec::new();
            crate::config::check_ai_endpoints(&rows, &mut errors);
            errors.len()
        };
        assert_eq!(check(serde_json::json!(true)), 0);
        assert_eq!(check(serde_json::json!(false)), 1);
        assert_eq!(check(serde_json::Value::Null), 1);
    }

    /// An engine of its own API is at a loopback or private address only
    /// (`Invalid::NeedsPrivateAddress`), with a key or without: a public
    /// address, a name that is public, and a URL that cannot be read are refused,
    /// at the row's URL; the rows of the other services are not asked this.
    #[test]
    fn an_engine_of_its_own_api_is_refused_a_public_address() {
        use crate::settings::{Invalid, SettingError};
        let check = |service: &str, url: &str| {
            let mut errors = Vec::new();
            crate::config::check_ai_endpoints(&[AiEndpoint::new(service, url, "g")], &mut errors);
            errors
        };
        let refused = || vec![SettingError::new("ai_endpoints.0.url", Invalid::NeedsPrivateAddress)];
        for service in ["tts-wrapper", "triposr", "hyperflow"] {
            for url in [
                "http://1.1.1.1:8000",
                "http://8.8.8.8:8000",
                "http://engine.example.com:8000",
                "https://engine.example.com",
                "http://[2606:4700::1111]:8000",
                "http://[::ffff:8.8.8.8]:8000",
                "http://127.0.0.1@engine.example.com:8000",
                "not a url",
            ] {
                assert_eq!(check(service, url), refused(), "{service} at {url}");
            }
            for url in [
                "http://127.0.0.1:8000",
                "http://localhost:8000",
                "http://[::1]:8000",
                "http://10.0.0.5:8000",
                "http://192.168.5.4:50031/",
                "http://172.16.0.9:7861",
                "http://169.254.1.1:8000",
                "http://[fd00::5]:8000",
                "http://voice-box:50031",
                "http://gpu-box.local:8000",
                "http://[::ffff:10.0.0.5]:8000",
            ] {
                assert_eq!(check(service, url), Vec::new(), "{service} at {url}");
            }
        }
        // A key does not make a public address one it takes (https or not).
        for url in ["http://8.8.8.8:8000", "https://engine.example.com"] {
            let mut keyed = AiEndpoint::new("triposr", url, "g");
            keyed.api_key = Some("a-key".to_string());
            let mut errors = Vec::new();
            crate::config::check_ai_endpoints(&[keyed], &mut errors);
            assert_eq!(errors, refused(), "a keyed row at {url}");
        }
        // The other services are not asked: a hosted API is what an `openai` row is, and a
        // `music-gen` engine at a public name is an admin's choice made before.
        for (service, url) in [("openai", "https://api.openai.com/v1"), ("anthropic", "https://api.anthropic.com"), ("image-gen", "https://engine.example.com"), ("music-gen", "http://8.8.8.8:9000"), ("yue2-turbo", "https://engine.example.com")] {
            assert_eq!(check(service, url), Vec::new(), "{service} at {url}");
        }
        // A blank URL is said once, as before.
        assert_eq!(check("triposr", " "), vec![SettingError::new("ai_endpoints.0.url", Invalid::Required)]);
    }

    /// The limits of a generator row are the admin's, kept to the protocol's
    /// bounds, and only on the family they are for; the licence note is cut.
    #[test]
    fn a_generators_limits_are_kept_to_its_family_and_the_protocols_bounds() {
        let rows = table(serde_json::json!([
            {"service": "image-gen", "url": "http://10.0.0.5:9000", "group": "remote1",
             "max_images": 99, "max_image_side": 1000, "max_duration": 30, "license_note": "  FLUX.2 [klein] 4B, Apache-2.0  "},
            {"service": "image-gen", "url": "http://10.0.0.5:9001", "group": "remote1", "max_images": 0, "max_image_side": 10},
            {"service": "image-gen", "url": "http://10.0.0.5:9002", "group": "remote1"},
            {"service": "music-gen", "url": "http://10.0.0.6:9000", "group": "remote2", "max_duration": 9000, "max_images": 3, "license_note": "YuE2-3B"},
            {"service": "whisper", "url": "http://127.0.0.1:8604", "group": "gpu1", "max_images": 3, "license_note": "x"},
        ]));
        assert_eq!((rows[0].max_images, rows[0].max_image_side, rows[0].max_duration), (Some(8), Some(992), None));
        assert_eq!(rows[0].license_note.as_deref(), Some("FLUX.2 [klein] 4B, Apache-2.0"));
        assert_eq!((rows[1].max_images, rows[1].max_image_side), (Some(1), Some(64)));
        assert_eq!((rows[2].image_count_limit(), rows[2].image_side_limit()), (4, 1024), "the defaults");
        assert_eq!((rows[3].max_duration, rows[3].max_images, rows[3].music_seconds_limit()), (Some(600), None, 600));
        assert_eq!(rows[3].license_note.as_deref(), Some("YuE2-3B"));
        assert!(rows[4].max_images.is_none() && rows[4].license_note.is_none());
        let long = "a".repeat(500);
        let cut = table(serde_json::json!([{"service": "music-gen", "url": "http://10.0.0.6:9000", "group": "r", "license_note": long}]));
        assert_eq!(cut[0].license_note.as_deref().map(|note| note.chars().count()), Some(crate::config::LICENSE_NOTE_MAX_CHARS));
    }

    /// A separation row's allowed models are ids, clean and few; another
    /// service's row has none. Unset, a row serves the engine's first-listed
    /// model only; set, those it lists that the admin allowed.
    #[test]
    fn a_separation_row_serves_the_models_its_admin_allowed() {
        let many: Vec<String> = (0..60).map(|n| format!("m{n}")).collect();
        let rows = table(serde_json::json!([
            {"service": "separator", "url": "http://127.0.0.1:8606", "group": "gpu1"},
            {"service": "separator", "url": "http://127.0.0.1:8606", "group": "gpu1",
             "allowed_models": [" htdemucs ", "htdemucs", "../etc", "", "UVR-MDX-NET-Inst_HQ_3", "a b", "x".repeat(200)]},
            {"service": "separator", "url": "http://127.0.0.1:8606", "group": "gpu1", "allowed_models": []},
            {"service": "separator", "url": "http://127.0.0.1:8606", "group": "gpu1", "allowed_models": many},
            {"service": "kokoro", "url": "http://127.0.0.1:8605", "group": "gpu1", "allowed_models": ["x"]},
        ]));
        assert_eq!(rows[0].allowed_models, None);
        assert_eq!(rows[1].allowed_models.as_deref(), Some(["htdemucs".to_string(), "UVR-MDX-NET-Inst_HQ_3".to_string()].as_slice()));
        assert_eq!(rows[2].allowed_models.as_deref(), Some([].as_slice()), "an empty list allows none");
        assert_eq!(rows[3].allowed_models.as_ref().map(Vec::len), Some(crate::config::ALLOWED_MODELS_MAX));
        assert_eq!(rows[4].allowed_models, None, "a service without models drops the field");

        let listed = ["UVR-MDX-NET-Inst_HQ_3", "htdemucs", "htdemucs_ft"];
        let ids = |row: &AiEndpoint| row.permitted_models(&listed, |id| id).into_iter().copied().collect::<Vec<_>>();
        assert_eq!(ids(&rows[0]), ["UVR-MDX-NET-Inst_HQ_3"], "the default alone");
        assert_eq!(ids(&rows[1]), ["UVR-MDX-NET-Inst_HQ_3", "htdemucs"], "the engine's order, what it lists");
        assert!(ids(&rows[2]).is_empty());
        assert!(AiEndpoint::new("separator", "http://x", "g").permitted_models::<&str>(&[], |id| id).is_empty());
    }

    /// A row is measured by its switch; without one, unless it is on a
    /// hosted API.
    #[test]
    fn a_row_is_measured_by_its_switch_and_a_hosted_api_is_off_by_default() {
        let rows = table(serde_json::json!([
            {"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "m"},
            {"service": "openai", "url": "https://api.openai.com/v1", "group": "cloud", "model": "gpt"},
            {"service": "openai", "url": "https://api.openai.com/v1", "group": "cloud", "model": "gpt2", "benchmark": true},
            {"service": "anthropic", "url": "http://10.0.0.5:8000", "group": "remote1", "model": "c"},
            {"service": "whisper", "url": "http://127.0.0.1:8604", "group": "gpu1", "benchmark": false},
        ]));
        let measured: Vec<bool> = rows.iter().map(benchmarks).collect();
        assert_eq!(measured, [true, false, true, true, false]);
        assert!(!benchmark_by_default(&rows[2]), "the default stays off; the switch turned it on");
    }

    /// Unset, the chat goes to the first LLM row and the captions and the
    /// subtitles to the chat's; an assignment wins where it names a row that
    /// serves the use; an empty caption list is no captions.
    #[test]
    fn a_use_goes_to_its_assignment_or_the_default() {
        let rows = table(serde_json::json!([
            {"service": "whisper", "url": "http://127.0.0.1:8604", "group": "gpu1"},
            {"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "a", "id": "a"},
            {"service": "openai", "url": "http://127.0.0.1:8080/v1", "group": "gpu1", "model": "b", "id": "b"},
            {"service": "openai", "url": "http://127.0.0.1:8080/v1", "group": "gpu1", "id": "no-model"},
        ]));
        let none = AiAssignments::default();
        assert_eq!(none.rows_for(Purpose::Chat, &rows), ["a"]);
        assert_eq!(none.rows_for(Purpose::Caption, &rows), ["a"]);
        assert_eq!(none.rows_for(Purpose::SubtitleTranslation, &rows), ["a"]);

        let set = AiAssignments { chat: Some("b".into()), caption: Some(vec!["gone".into(), "a".into()]), ..Default::default() };
        assert_eq!(set.rows_for(Purpose::Chat, &rows), ["b"]);
        assert_eq!(set.rows_for(Purpose::Caption, &rows), ["a"]);
        assert_eq!(set.rows_for(Purpose::SubtitleTranslation, &rows), ["b"], "the subtitles follow the chat");

        // Several rows of the subtitles, in the table's order whatever the setting's.
        let several = AiAssignments { subtitle_translation: Some(vec!["b".into(), "a".into()]), ..Default::default() };
        assert_eq!(several.rows_for(Purpose::SubtitleTranslation, &rows), ["a", "b"]);
        assert_eq!(several.rows_for(Purpose::Chat, &rows), ["a"], "the chat is one row");

        let whisper = rows[0].id.clone().unwrap();
        let wrong = AiAssignments { chat: Some(whisper), caption: Some(vec!["no-model".into()]), ..Default::default() };
        assert_eq!(wrong.rows_for(Purpose::Chat, &rows), ["a"], "a row that cannot chat is passed over");
        assert_eq!(wrong.rows_for(Purpose::Caption, &rows), ["a"]);

        let off = AiAssignments { caption: Some(Vec::new()), ..Default::default() };
        assert!(off.rows_for(Purpose::Caption, &rows).is_empty());

        // A chat on a hosted API does not take the captions unless assigned them.
        let hosted = table(serde_json::json!([
            {"service": "openai", "url": "https://api.openai.com/v1", "group": "cloud", "model": "gpt", "id": "g"},
        ]));
        assert_eq!(none.rows_for(Purpose::Chat, &hosted), ["g"]);
        assert!(none.rows_for(Purpose::Caption, &hosted).is_empty());
        assert!(none.rows_for(Purpose::SubtitleTranslation, &hosted).is_empty(), "no transcript goes to a hosted API unasked");
        let assigned = AiAssignments { caption: Some(vec!["g".into()]), ..Default::default() };
        assert_eq!(assigned.rows_for(Purpose::Caption, &hosted), ["g"]);
        let translating = AiAssignments { subtitle_translation: Some(vec!["g".into()]), ..Default::default() };
        assert_eq!(translating.rows_for(Purpose::SubtitleTranslation, &hosted), ["g"], "an assigned row is believed");

        // Nor to another node of the deployment.
        let node = table(serde_json::json!([
            {"service": "ollama", "url": "http://gpu-box.local:11434", "group": "gpu2", "model": "n", "id": "n"},
        ]));
        assert_eq!(none.rows_for(Purpose::Chat, &node), ["n"]);
        assert!(none.rows_for(Purpose::SubtitleTranslation, &node).is_empty());
        let translating = AiAssignments { subtitle_translation: Some(vec!["n".into()]), ..Default::default() };
        assert_eq!(translating.rows_for(Purpose::SubtitleTranslation, &node), ["n"]);
    }

    /// The setting takes only the uses it knows, and reads blanks as unset.
    #[test]
    fn the_assignments_read_strictly_and_trim() {
        assert!(serde_json::from_str::<AiAssignments>(r#"{"chatt": ["a"]}"#).is_err());
        assert!(serde_json::from_str::<AiAssignments>(r#"{"speech": ["a"]}"#).is_err(), "the services of the protocols are not assigned");
        assert!(serde_json::from_str::<AiAssignments>(r#"{"chat": ["a", "b"]}"#).is_err(), "the chat is one row");
        let read: AiAssignments = serde_json::from_str(r#"{"chat": " a ", "caption": ["", " b"], "subtitle_translation": [" "]}"#).unwrap();
        let read = read.normalized();
        assert_eq!(read.chat.as_deref(), Some("a"));
        assert_eq!(read.caption, Some(vec!["b".to_string()]));
        assert_eq!(read.subtitle_translation, None, "an empty list of the subtitles is unset");
        let off: AiAssignments = serde_json::from_str(r#"{"caption": [], "chat": " "}"#).unwrap();
        let off = off.normalized();
        assert_eq!((off.caption, off.chat), (Some(Vec::new()), None), "the captions alone can be turned off");
    }
}
