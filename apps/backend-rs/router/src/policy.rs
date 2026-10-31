//! What a token may do (ai-router-2026-11-01.md section 5).
//!
//! Every field of the table is here, the ones nothing reads yet included: the
//! router's later steps (the compatible API, the windows, the turns, the file
//! store) read the policy, they do not add to it. A policy file may leave
//! fields out; what is left out is what the token is not given (nothing
//! listed, no files, no hosted APIs), except the numbers, which have a plain
//! default.

use crate::error::{Error, Result};
use rag_core::arbiter::gpu::LeaseClass;
use rag_core::config::{row_reach, AiEndpoint, RowReach};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The kinds of service a policy lists (`Policy::services`). The endpoint
/// table names a service by its engine (`yomitoku`, `face`, `kokoro`);
/// a token is given a kind of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceKind {
    Llm,
    Embedding,
    Whisper,
    Ocr,
    Faces,
    Clip,
    Tts,
    Separation,
    Upscale,
    ImageGen,
    Music,
}

impl ServiceKind {
    pub const ALL: [ServiceKind; 11] = [
        ServiceKind::Llm,
        ServiceKind::Embedding,
        ServiceKind::Whisper,
        ServiceKind::Ocr,
        ServiceKind::Faces,
        ServiceKind::Clip,
        ServiceKind::Tts,
        ServiceKind::Separation,
        ServiceKind::Upscale,
        ServiceKind::ImageGen,
        ServiceKind::Music,
    ];

    /// The kind of work an endpoint table's service does. `None` for a name
    /// this build does not know (`rag_core::ai_services`).
    ///
    /// There is no row for `Upscale` yet: the upscaler is a program of the machine, not a service of the table (the jobs of kind `upscale` are not served: ai-router-services-api-2026-11-01.md).
    pub fn of_service(service: &str) -> Option<Self> {
        Some(match service {
            "ollama" | "openai" | "anthropic" => ServiceKind::Llm,
            "embedding" => ServiceKind::Embedding,
            "whisper" => ServiceKind::Whisper,
            "yomitoku" => ServiceKind::Ocr,
            "face" => ServiceKind::Faces,
            "clip" => ServiceKind::Clip,
            "kokoro" => ServiceKind::Tts,
            "separator" => ServiceKind::Separation,
            "image-gen" => ServiceKind::ImageGen,
            "music-gen" | "yue2-turbo" => ServiceKind::Music,
            _ => return None,
        })
    }

    /// The name a policy and an answer give it.
    pub fn as_str(self) -> &'static str {
        match self {
            ServiceKind::Llm => "llm",
            ServiceKind::Embedding => "embedding",
            ServiceKind::Whisper => "whisper",
            ServiceKind::Ocr => "ocr",
            ServiceKind::Faces => "faces",
            ServiceKind::Clip => "clip",
            ServiceKind::Tts => "tts",
            ServiceKind::Separation => "separation",
            ServiceKind::Upscale => "upscale",
            ServiceKind::ImageGen => "image-gen",
            ServiceKind::Music => "music",
        }
    }
}

/// How many calls of each class the token may have running at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Concurrency {
    #[serde(default = "Concurrency::default_interactive")]
    pub interactive: u32,
    #[serde(default = "Concurrency::default_user_job")]
    pub user_job: u32,
    #[serde(default = "Concurrency::default_batch")]
    pub batch: u32,
}

impl Concurrency {
    fn default_interactive() -> u32 {
        4
    }
    fn default_user_job() -> u32 {
        2
    }
    fn default_batch() -> u32 {
        2
    }

    pub fn of(&self, class: LeaseClass) -> u32 {
        match class {
            LeaseClass::Interactive => self.interactive,
            LeaseClass::UserJob => self.user_job,
            LeaseClass::Batch => self.batch,
        }
    }
}

impl Default for Concurrency {
    fn default() -> Self {
        Self { interactive: Self::default_interactive(), user_job: Self::default_user_job(), batch: Self::default_batch() }
    }
}

/// The built-in tools' providers (`builtin:<name>`), as the plan names them
/// (section 7). An external MCP server is `mcp:<server>`.
pub const BUILTIN_PROVIDERS: [&str; 7] = ["files", "photos", "media", "web", "generate", "code", "agent"];

/// Which tools a token may call, in two steps: a provider is on or off, and a
/// tool of an enabled provider can then be switched off. A provider the policy
/// does not name is off; a tool it does not name follows its provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolPolicy {
    /// `builtin:web`, `mcp:<server>`: on or off.
    #[serde(default)]
    pub providers: BTreeMap<String, bool>,
    /// A tool's name: `false` switches it off under an enabled provider. A
    /// `true` does not switch a tool on under a provider that is off.
    #[serde(default)]
    pub tools: BTreeMap<String, bool>,
}

impl ToolPolicy {
    pub fn provider_allowed(&self, provider: &str) -> bool {
        self.providers.get(provider).copied().unwrap_or(false)
    }

    pub fn tool_allowed(&self, provider: &str, tool: &str) -> bool {
        self.provider_allowed(provider) && self.tools.get(tool).copied().unwrap_or(true)
    }

    /// Every built-in provider with whether it is on: what the token sees of
    /// its tools.
    pub fn builtin_providers(&self) -> BTreeMap<String, bool> {
        BUILTIN_PROVIDERS.iter().map(|name| (format!("builtin:{name}"), self.provider_allowed(&format!("builtin:{name}")))).collect()
    }
}

/// A token's policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// The rows and the bundles the token may use, by id and by name; `*`
    /// is all of them. A row of any service is named by its id; a bundle
    /// (LLM rows the admin declared to be one model) by its name.
    #[serde(default)]
    pub models: Vec<String>,
    /// The kinds of service the token may call.
    #[serde(default)]
    pub services: Vec<ServiceKind>,
    /// Whether a row on a hosted API (OpenAI, Anthropic, a public host) may be
    /// used for the token: what is sent to it leaves the operator's network.
    #[serde(default)]
    pub external_providers: bool,
    /// The class of a request that does not say.
    #[serde(default = "Policy::default_class")]
    pub default_class: LeaseClass,
    /// The most urgent class the token may ask for: a request for a more urgent
    /// one is served as this. `interactive` is the most urgent, `batch` the
    /// least.
    #[serde(default = "Policy::default_class")]
    pub max_class: LeaseClass,
    #[serde(default)]
    pub concurrency: Concurrency,
    #[serde(default)]
    pub tools: ToolPolicy,
    /// The external MCP servers the token may use.
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// How much the token may keep in the file store, in bytes; 0 is none.
    #[serde(default)]
    pub files_bytes: u64,
    /// How long a file is kept.
    #[serde(default = "Policy::default_files_ttl")]
    pub files_ttl_seconds: u64,
    #[serde(default = "Policy::default_rate")]
    pub rate_per_minute: u32,
    /// The origins (`https://app.example.com`) a page may call from; none by
    /// default.
    #[serde(default)]
    pub cors_origins: Vec<String>,
    /// Whether the token may read the router's own state (`/admin/...`): what
    /// the arbiter holds, for the dashboard. Not for an app.
    #[serde(default)]
    pub admin: bool,
}

impl Default for Policy {
    fn default() -> Self {
        serde_json::from_str("{}").expect("every field has a default")
    }
}

/// The longest id, name or origin a policy may list.
const MAX_NAME_CHARS: usize = 128;
/// The most entries one list of a policy may have.
const MAX_LIST: usize = 256;

impl Policy {
    fn default_class() -> LeaseClass {
        LeaseClass::Interactive
    }
    fn default_files_ttl() -> u64 {
        3600
    }
    fn default_rate() -> u32 {
        600
    }

    /// A policy as an admin wrote it, checked. A file that gives `max_class`
    /// and no `default_class` means the class it caps at: the default of a
    /// token that may not be `interactive` is not `interactive`.
    pub fn parse(text: &str) -> Result<Self> {
        let not_a_policy = |error: serde_json::Error| Error::Invalid(format!("the policy is not a policy: {error}"));
        let mut written: serde_json::Value = serde_json::from_str(text).map_err(not_a_policy)?;
        if let Some(fields) = written.as_object_mut() {
            if let Some(max_class) = fields.get("max_class").cloned() {
                fields.entry("default_class").or_insert(max_class);
            }
        }
        let policy: Policy = serde_json::from_value(written).map_err(not_a_policy)?;
        policy.validate()?;
        Ok(policy)
    }

    /// Every problem of the policy, in one message.
    pub fn validate(&self) -> Result<()> {
        let mut problems: Vec<String> = Vec::new();
        check_names("models", &self.models, &mut problems);
        check_names("mcp_servers", &self.mcp_servers, &mut problems);
        if self.default_class < self.max_class {
            problems.push(format!(
                "default_class: {} is more urgent than max_class {}",
                class_name(self.default_class),
                class_name(self.max_class)
            ));
        }
        for (field, provider) in self.tools.providers.keys().map(|key| ("tools.providers", key)).chain(self.tools.tools.keys().map(|key| ("tools.tools", key))) {
            if field == "tools.providers" && !is_provider_name(provider) {
                problems.push(format!("{field}: {provider:?} is neither builtin:<one of {}> nor mcp:<server>", BUILTIN_PROVIDERS.join(", ")));
            } else if provider.trim().is_empty() || provider.chars().count() > MAX_NAME_CHARS || provider.chars().any(char::is_control) {
                problems.push(format!("{field}: {provider:?} is not a name"));
            }
        }
        if self.files_bytes > 0 && self.files_ttl_seconds == 0 {
            problems.push("files_ttl_seconds: a file store without a time to keep files".to_string());
        }
        if self.rate_per_minute == 0 {
            problems.push("rate_per_minute: 0 would refuse every request".to_string());
        }
        if self.cors_origins.len() > MAX_LIST {
            problems.push(format!("cors_origins: more than {MAX_LIST} entries"));
        }
        for origin in &self.cors_origins {
            if !is_origin(origin) {
                problems.push(format!("cors_origins: {origin:?} is not an origin (https://host[:port], no path)"));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(Error::Invalid(format!("the policy is not usable: {}", problems.join("; "))))
        }
    }

    /// The class a request is served in: what it asked for (or the token's
    /// default), brought down to the most urgent the token may have.
    pub fn class_for(&self, requested: Option<LeaseClass>) -> LeaseClass {
        requested.unwrap_or(self.default_class).max(self.max_class)
    }

    /// The classes the token may ask for, most urgent first.
    pub fn classes(&self) -> Vec<LeaseClass> {
        [LeaseClass::Interactive, LeaseClass::UserJob, LeaseClass::Batch].into_iter().filter(|class| *class >= self.max_class).collect()
    }

    pub fn allows_service(&self, kind: ServiceKind) -> bool {
        self.services.contains(&kind)
    }

    /// Whether `name` (a row's id, or a bundle's name) is listed.
    pub fn lists(&self, name: &str) -> bool {
        self.models.iter().any(|listed| listed == "*" || listed == name)
    }

    /// Whether the token may use a row: its kind of service and its id are
    /// allowed, and a row on a hosted API only when the token may reach one.
    pub fn allows_row(&self, row: &AiEndpoint) -> bool {
        let Some(kind) = ServiceKind::of_service(&row.service) else {
            return false;
        };
        self.allows_service(kind) && row.id.as_deref().is_some_and(|id| self.lists(id)) && self.allows_reach(row)
    }

    /// The hosted-API rule alone: a row a bundle holds is checked by it, and
    /// by the bundle's name instead of its own id.
    pub fn allows_reach(&self, row: &AiEndpoint) -> bool {
        self.allows_url(&row.url)
    }

    /// [`Self::allows_reach`] for a row known by its URL (an `LlmModel`).
    pub fn allows_url(&self, url: &str) -> bool {
        self.external_providers || row_reach(url) != RowReach::HostedApi
    }
}

fn check_names(field: &str, entries: &[String], problems: &mut Vec<String>) {
    if entries.len() > MAX_LIST {
        problems.push(format!("{field}: more than {MAX_LIST} entries"));
    }
    for entry in entries {
        if entry.trim().is_empty() || entry.chars().count() > MAX_NAME_CHARS || entry.chars().any(char::is_control) {
            problems.push(format!("{field}: {entry:?} is not a name"));
        }
    }
}

fn class_name(class: LeaseClass) -> &'static str {
    match class {
        LeaseClass::Interactive => "interactive",
        LeaseClass::UserJob => "user_job",
        LeaseClass::Batch => "batch",
    }
}

fn is_provider_name(name: &str) -> bool {
    match name.split_once(':') {
        Some(("builtin", provider)) => BUILTIN_PROVIDERS.contains(&provider),
        Some(("mcp", server)) => !server.trim().is_empty() && server.chars().count() <= MAX_NAME_CHARS && !server.chars().any(char::is_control),
        _ => false,
    }
}

/// `scheme://host[:port]`, http or https, nothing after it.
fn is_origin(text: &str) -> bool {
    let Ok(parsed) = url::Url::parse(text) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && parsed.host().is_some()
        && parsed.path() == "/"
        && parsed.query().is_none()
        && parsed.fragment().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && !text.ends_with('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(service: &str, url: &str, id: &str) -> AiEndpoint {
        let mut row = AiEndpoint::new(service, url, "gpu1");
        row.id = Some(id.to_string());
        row
    }

    /// Every service the deploy list names is a kind of work: a service added
    /// to `deploy/ai-services.json` is not left without a place in the policy.
    #[test]
    fn every_service_of_the_list_has_a_kind() {
        for name in rag_core::ai_services::names() {
            assert!(ServiceKind::of_service(name).is_some(), "{name} has no ServiceKind");
        }
        for kind in ServiceKind::ALL {
            let spelled: ServiceKind = serde_json::from_value(serde_json::Value::String(kind.as_str().to_string())).unwrap();
            assert_eq!(spelled, kind, "{} is spelled one way in a policy and another in an answer", kind.as_str());
        }
    }

    #[test]
    fn a_policy_without_fields_is_given_nothing() {
        let policy = Policy::parse("{}").unwrap();
        assert!(policy.models.is_empty() && policy.services.is_empty());
        assert!(!policy.external_providers);
        assert_eq!(policy.files_bytes, 0);
        assert!(!policy.allows_row(&row("ollama", "http://127.0.0.1:11434", "a")));
        assert_eq!(policy, Policy::default());
    }

    #[test]
    fn a_row_is_allowed_by_its_service_its_id_and_its_reach() {
        let policy = Policy::parse(r#"{"models": ["local", "cloud"], "services": ["llm"]}"#).unwrap();
        assert!(policy.allows_row(&row("ollama", "http://127.0.0.1:11434", "local")));
        assert!(!policy.allows_row(&row("ollama", "http://127.0.0.1:11434", "other")), "an id not listed");
        assert!(!policy.allows_row(&row("yomitoku", "http://127.0.0.1:8601", "local")), "a service not allowed");
        assert!(!policy.allows_row(&row("openai", "https://api.openai.com/v1", "cloud")), "a hosted API without external_providers");
        let external = Policy::parse(r#"{"models": ["*"], "services": ["llm"], "external_providers": true}"#).unwrap();
        assert!(external.allows_row(&row("openai", "https://api.openai.com/v1", "cloud")));
        assert!(external.allows_row(&row("ollama", "http://192.168.5.4:11434", "box")));
    }

    #[test]
    fn the_class_is_brought_down_to_the_most_urgent_the_token_may_have() {
        let policy = Policy::parse(r#"{"default_class": "user_job", "max_class": "user_job"}"#).unwrap();
        assert_eq!(policy.class_for(None), LeaseClass::UserJob);
        assert_eq!(policy.class_for(Some(LeaseClass::Interactive)), LeaseClass::UserJob);
        assert_eq!(policy.class_for(Some(LeaseClass::Batch)), LeaseClass::Batch);
        assert_eq!(policy.classes(), vec![LeaseClass::UserJob, LeaseClass::Batch]);
        assert_eq!(Policy::parse(r#"{"max_class": "batch"}"#).unwrap().default_class, LeaseClass::Batch, "the default follows the cap");
        let open = Policy::default();
        assert_eq!(open.class_for(Some(LeaseClass::Batch)), LeaseClass::Batch);
        assert_eq!(open.classes().len(), 3);
    }

    #[test]
    fn a_bad_policy_is_refused_with_every_problem() {
        let error = Policy::parse(
            r#"{"default_class": "interactive", "max_class": "batch", "rate_per_minute": 0,
                "cors_origins": ["https://app.example.com/path", "ftp://x"],
                "tools": {"providers": {"builtin:nope": true, "web": true}},
                "files_bytes": 10, "files_ttl_seconds": 0, "models": [""]}"#,
        )
        .unwrap_err()
        .to_string();
        for part in ["default_class", "rate_per_minute", "cors_origins", "builtin:nope", "\"web\"", "files_ttl_seconds", "models"] {
            assert!(error.contains(part), "{part} missing from: {error}");
        }
        assert!(Policy::parse(r#"{"modles": []}"#).is_err(), "a field it does not know is refused");
        assert!(Policy::parse(r#"{"services": ["llm", "weather"]}"#).is_err());
        assert!(Policy::parse(r#"{"cors_origins": ["https://app.example.com:8443"]}"#).is_ok());
    }

    #[test]
    fn a_tool_follows_its_provider_and_can_be_switched_off_under_it() {
        let policy = Policy::parse(r#"{"tools": {"providers": {"builtin:web": true, "mcp:docs": false}, "tools": {"http_request": false, "run_code": true}}}"#).unwrap();
        assert!(policy.tools.tool_allowed("builtin:web", "web_search"));
        assert!(!policy.tools.tool_allowed("builtin:web", "http_request"));
        assert!(!policy.tools.tool_allowed("builtin:code", "run_code"), "a tool is not switched on under a provider that is off");
        assert!(!policy.tools.provider_allowed("mcp:docs"));
        assert_eq!(policy.tools.builtin_providers().get("builtin:web"), Some(&true));
        assert_eq!(policy.tools.builtin_providers().len(), BUILTIN_PROVIDERS.len());
    }
}
