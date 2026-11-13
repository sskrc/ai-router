//! `GET /v1/capabilities`: what the calling token can use (ai-router-2026-11-01.md
//! section 5). The router builds the answer (`ai_router::capabilities::build`)
//! and the app reads it, both by these types: the one place the answer's
//! spellings are written.
//!
//! The answer is cut to the token's policy, so what an app finds in it is what
//! it may use; a kind of service that is not in `services` is not the token's.
//! It never carries a URL, a group or a key.

use ai_contract::lease::LeaseClass;
use ai_contract::ai_services::{deserialize_known_kinds, ServiceKind};
use ai_contract::thinking::{ThinkingLevel, ThinkingSupport};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What the last round of the router's liveness found of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Not asked yet: the first round after a start, or a row just imported.
    Unknown,
    Up,
    Down,
}

/// What a kind of service, or a bundle, is doing as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    /// At least one row answers.
    Up,
    /// Every row is down.
    Down,
    /// None answers and some are not asked yet.
    Unknown,
    /// The token may use no row of it (none in the table, or none its policy
    /// reaches).
    Unavailable,
}

impl Availability {
    /// Whether work may be given to it: a row answers, or none was asked yet
    /// (the same reading as the app's own liveness: not found down).
    pub fn answers(self) -> bool {
        matches!(self, Availability::Up | Availability::Unknown)
    }
}

/// How many calls of each class a token may have running at once.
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    pub router: RouterInfo,
    pub token: TokenInfo,
    /// A kind this build does not know is left out when the answer is read
    /// (`deserialize_known_kinds`): a router newer than the caller still
    /// answers it, and `services`/`rows` hold what the caller knows.
    #[serde(default, deserialize_with = "deserialize_known_kinds")]
    pub services: Vec<ServiceInfo>,
    #[serde(default, deserialize_with = "deserialize_known_kinds")]
    pub rows: Vec<RowInfo>,
    #[serde(default)]
    pub bundles: Vec<BundleInfo>,
    pub tools: ToolsInfo,
    #[serde(default)]
    pub mcp_servers: Vec<String>,
}

impl Capabilities {
    /// What the token has of `kind`: none when its policy does not list the kind.
    pub fn service(&self, kind: ServiceKind) -> Option<&ServiceInfo> {
        self.services.iter().find(|service| service.kind == kind)
    }

    /// Whether the token may use a row of `kind` (the kind is listed and has one).
    pub fn offers(&self, kind: ServiceKind) -> bool {
        self.service(kind).is_some_and(|service| service.state != Availability::Unavailable)
    }

    /// Whether `kind` may be given work now: offered, and not every row of it is found down.
    pub fn answers(&self, kind: ServiceKind) -> bool {
        self.service(kind).is_some_and(|service| service.state.answers())
    }

    /// The kinds the token may use a row of.
    pub fn offered(&self) -> impl Iterator<Item = ServiceKind> + '_ {
        self.services.iter().filter(|service| service.state != Availability::Unavailable).map(|service| service.kind)
    }

    /// The rows of `kind` the token may use.
    pub fn rows_of(&self, kind: ServiceKind) -> impl Iterator<Item = &RowInfo> {
        self.rows.iter().filter(move |row| row.kind == kind)
    }

    /// Whether a row of the engine `service` (`music-gen`, `yue2-turbo`, ... as
    /// the endpoint table names it) may be given work: some row of it is not found down.
    pub fn engine_answers(&self, service: &str) -> bool {
        self.rows.iter().any(|row| row.service == service && row.state != Reach::Down)
    }

    /// Whether the token has any row of the engine `service`.
    pub fn has_engine(&self, service: &str) -> bool {
        self.rows.iter().any(|row| row.service == service)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouterInfo {
    /// The router's version. An owned string: the router writes it from its
    /// own crate's, the client reads whatever it says.
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_url: Option<String>,
    /// When the last liveness round ended (ms since the epoch); none before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenInfo {
    pub id: String,
    pub name: String,
    pub default_class: LeaseClass,
    pub max_class: LeaseClass,
    /// The classes it may ask for, most urgent first.
    pub classes: Vec<LeaseClass>,
    pub concurrency: Concurrency,
    pub rate_per_minute: u32,
    pub external_providers: bool,
    pub files_bytes: u64,
    pub files_ttl_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceInfo {
    pub kind: ServiceKind,
    pub state: Availability,
    /// The rows of the kind the token may use, and how many answer.
    pub rows: usize,
    pub up: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowInfo {
    pub id: String,
    pub service: String,
    pub kind: ServiceKind,
    pub state: Reach,
    /// On a hosted API: what is sent to it leaves the operator's network.
    pub external: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
    /// An LLM row: its model, name and abilities. The abilities are what its
    /// calls go by, the same as its entry of `/v1/models`: what its server said
    /// of its model in the last liveness round, with what the admin set on the
    /// row (`row_facts`); the row's alone when the round did not hear the
    /// server. Absent: not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSupport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_levels: Option<Vec<ThinkingLevel>>,
    /// Whether the model calls tools, as its server says (no row says it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    /// An LLM row: whether the compatible API runs the server tool
    /// `web_search` a request declares for it (the token may search, the
    /// machine has a SearXNG, and its model calls tools or is not known not
    /// to): the same as its entry of `/v1/models`
    /// (`capabilities.server_tools.web_search.supported`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_parallel: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleInfo {
    pub name: String,
    /// What a menu shows: the bundle's label, else its name.
    pub label: String,
    pub state: Availability,
    /// The rows of the bundle the token may use, and how many answer.
    pub rows: usize,
    pub up: usize,
    /// One of those rows is on a hosted API: what is sent to the bundle may
    /// leave the operator's network (a caller that hands a task on chooses by
    /// it, as by a row's `external`).
    pub external: bool,
    /// What the bundle offers: the least of its usable rows' (`models::bundle_abilities`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSupport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_levels: Option<Vec<ThinkingLevel>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    /// Whether the compatible API runs the server tool `web_search` for the
    /// bundle, as for a row ([`RowInfo::web_search`]), by what the bundle offers.
    #[serde(default)]
    pub web_search: bool,
}

/// The token's tool policy as it stands: which providers the token may use,
/// and which tools it has switched off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolsInfo {
    pub providers: BTreeMap<String, bool>,
    #[serde(default)]
    pub off: Vec<String>,
    /// The built-in tools a turn of this token is offered now (the harness's
    /// and the router's own, by `[turns]`, `[harness]`, the policy and the
    /// services): what a turn would refuse is not here.
    #[serde(default)]
    pub names: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answer reads back as the router writes it, an optional field left out.
    #[test]
    fn an_answer_is_read_with_its_optional_fields_left_out() {
        let text = r#"{
            "router": {"version": "0.1.0"},
            "token": {"id": "t", "name": "app", "default_class": "interactive", "max_class": "batch",
                      "classes": ["interactive", "user_job", "batch"], "concurrency": {"interactive": 4, "user_job": 2, "batch": 2},
                      "rate_per_minute": 600, "external_providers": false, "files_bytes": 1, "files_ttl_seconds": 3600},
            "services": [{"kind": "ocr", "state": "up", "rows": 1, "up": 1}, {"kind": "image-gen", "state": "unavailable", "rows": 0, "up": 0},
                         {"kind": "music", "state": "down", "rows": 1, "up": 0}],
            "rows": [{"id": "ocr", "service": "yomitoku", "kind": "ocr", "state": "up", "external": false},
                     {"id": "yue", "service": "music-gen", "kind": "music", "state": "down", "external": false}],
            "bundles": [],
            "tools": {"providers": {"builtin:web": true}, "off": []}
        }"#;
        let answer: Capabilities = serde_json::from_str(text).unwrap();
        assert!(answer.offers(ServiceKind::Ocr) && answer.answers(ServiceKind::Ocr));
        assert!(!answer.offers(ServiceKind::ImageGen), "unavailable is not offered");
        assert!(answer.offers(ServiceKind::Music) && !answer.answers(ServiceKind::Music), "offered, and found down");
        assert!(!answer.offers(ServiceKind::Tts), "a kind the policy does not list is not the token's");
        assert_eq!(answer.offered().collect::<Vec<_>>(), [ServiceKind::Ocr, ServiceKind::Music]);
        assert!(answer.has_engine("music-gen") && !answer.engine_answers("music-gen") && !answer.has_engine("yue2-turbo"));
        assert_eq!(answer.rows_of(ServiceKind::Ocr).count(), 1);
    }

    /// The answer of a router newer than the caller: a kind added since, in
    /// `services` and in `rows`. The caller reads the rest, and the kind it
    /// does not know is as if the token did not have it
    /// (ai-router-service-kind-unknown-2026-11-13.md).
    #[test]
    fn a_kind_this_build_does_not_know_is_left_out_not_an_error() {
        let text = r#"{
            "router": {"version": "9.0.0"},
            "token": {"id": "t", "name": "app", "default_class": "interactive", "max_class": "batch",
                      "classes": ["interactive"], "concurrency": {"interactive": 4, "user_job": 2, "batch": 2},
                      "rate_per_minute": 600, "external_providers": false, "files_bytes": 1, "files_ttl_seconds": 3600},
            "services": [{"kind": "ocr", "state": "up", "rows": 1, "up": 1},
                         {"kind": "hologram", "state": "up", "rows": 1, "up": 1, "a_field_of_its_own": true},
                         {"kind": "music", "state": "down", "rows": 1, "up": 0}],
            "rows": [{"id": "holo", "service": "projector", "kind": "hologram", "state": "up", "external": false},
                     {"id": "ocr", "service": "yomitoku", "kind": "ocr", "state": "up", "external": false}],
            "bundles": [],
            "tools": {"providers": {}, "off": []}
        }"#;
        let answer: Capabilities = serde_json::from_str(text).unwrap();
        assert_eq!(answer.offered().collect::<Vec<_>>(), [ServiceKind::Ocr, ServiceKind::Music]);
        assert_eq!(answer.services.len(), 2);
        assert_eq!(answer.rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["ocr"]);
        assert!(!answer.has_engine("projector"));
    }

    /// Only an unknown name is let through: a known kind with a broken entry,
    /// and a `kind` that is not a name, are still read as errors, so that a
    /// wrong answer is not taken for a router newer than the caller.
    #[test]
    fn only_an_unknown_name_is_let_through() {
        let answer = |services: &str| format!(
            r#"{{"router": {{"version": "1"}}, "token": {{"id": "t", "name": "n", "default_class": "batch", "max_class": "batch", "classes": [],
                "concurrency": {{}}, "rate_per_minute": 1, "external_providers": false, "files_bytes": 1, "files_ttl_seconds": 1}},
                "services": {services}, "tools": {{"providers": {{}}}}}}"#
        );
        for broken in [
            r#"[{"kind": "ocr", "state": "up", "rows": "one", "up": 1}]"#,
            r#"[{"kind": 7, "state": "up", "rows": 1, "up": 1}]"#,
            r#"[{"state": "up", "rows": 1, "up": 1}]"#,
            r#"[{"kind": "hologram", "state": "up", "rows": 1, "up": 1}, 3]"#,
        ] {
            assert!(serde_json::from_str::<Capabilities>(&answer(broken)).is_err(), "{broken}");
        }
        assert!(serde_json::from_str::<Capabilities>(&answer(r#"[{"kind": "hologram", "state": "up", "rows": 1, "up": 1}]"#)).is_ok());
    }

    /// What the router writes reads back whole: every kind it names survives
    /// (a kind the contract lists is never skipped by this reading).
    #[test]
    fn every_listed_kind_survives_the_round_trip() {
        let services: Vec<ServiceInfo> = ServiceKind::ALL.into_iter().map(|kind| ServiceInfo { kind, state: Availability::Up, rows: 1, up: 1 }).collect();
        let text = serde_json::json!({
            "router": {"version": "1"},
            "token": {"id": "t", "name": "n", "default_class": "batch", "max_class": "batch", "classes": [],
                      "concurrency": {}, "rate_per_minute": 1, "external_providers": false, "files_bytes": 1, "files_ttl_seconds": 1},
            "services": services,
            "tools": {"providers": {}}
        });
        let answer: Capabilities = serde_json::from_value(text).unwrap();
        assert_eq!(answer.services, services);
    }
}
