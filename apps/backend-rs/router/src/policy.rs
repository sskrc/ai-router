//! What a token may do (ai-router-2026-11-01.md section 5).
//!
//! Every field of the table is here, the ones nothing reads yet included: the
//! router's later steps (the compatible API, the windows, the jobs) read the policy, they do not add to it. A policy file may leave
//! fields out; what is left out is what the token is not given (nothing
//! listed, no jobs, no memo, no hosted APIs), except the numbers, which have a plain
//! default.

use crate::error::{Error, Result};
use ai_router_client::extensions::class_name;
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::config::{row_reach, AiEndpoint, RowReach};
use serde::{Deserialize, Serialize};

/// The kinds of service a policy lists (`Policy::services`): `ai_router_core`'s, which
/// the client and the app read too.
pub use ai_router_core::ai_services::ServiceKind;

/// How many calls of each class the token may have running at once: the client's
/// type, which the capabilities answer carries.
pub use ai_router_client::Concurrency;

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
    /// Whether the token may ask for jobs (`POST /v1/jobs`: a separation, a song, a picture enlarged...).
    /// A job lives in one request and the router keeps nothing of it, but it is long and takes a GPU.
    #[serde(default)]
    pub jobs: bool,
    /// Whether the router remembers what it made of this token's recordings and pictures (a transcript, an
    /// OCR), by the content's hash, so the same one is not worked on twice. It is the result's text, not
    /// the file.
    #[serde(default)]
    pub memo: bool,
    #[serde(default = "Policy::default_rate")]
    pub rate_per_minute: u32,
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

/// The longest id or name a policy may list.
const MAX_NAME_CHARS: usize = 128;
/// The most entries one list of a policy may have.
const MAX_LIST: usize = 256;

impl Policy {
    fn default_class() -> LeaseClass {
        LeaseClass::Interactive
    }
    fn default_rate() -> u32 {
        600
    }

    /// A policy as an admin wrote it, checked. A file that gives `max_class`
    /// and no `default_class` means the class it caps at: the default of a
    /// token that may not be `interactive` is not `interactive`.
    pub fn parse(text: &str) -> Result<Self> {
        let not_a_policy = |error: serde_json::Error| Error::Invalid(crate::util::say_where_it_went(format!("the policy is not a policy: {error}")));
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
        if self.default_class < self.max_class {
            problems.push(format!(
                "default_class: {} is more urgent than max_class {}",
                class_name(self.default_class),
                class_name(self.max_class)
            ));
        }
        if self.rate_per_minute == 0 {
            problems.push("rate_per_minute: 0 would refuse every request".to_string());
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
        for name in ai_router_core::ai_services::names() {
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
        assert!(!policy.jobs && !policy.memo, "no jobs and no memo unless it is said");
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
                "models": [""]}"#,
        )
        .unwrap_err()
        .to_string();
        for part in ["default_class", "rate_per_minute", "models"] {
            assert!(error.contains(part), "{part} missing from: {error}");
        }
        assert!(Policy::parse(r#"{"modles": []}"#).is_err(), "a field it does not know is refused");
        assert!(Policy::parse(r#"{"services": ["llm", "weather"]}"#).is_err());
    }
}
