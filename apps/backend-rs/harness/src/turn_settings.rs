//! What the loop reads of its settings: the table of the model rows and the
//! bundles, how a token's turns may use the tools (the policy, the sandbox, the
//! HTTP request), and how many calls run at once. The harness's own type
//! (ai-router-split-2026-11-02.md 1-h): the router makes it from its file and the
//! token's policy (`router::turns::settings`), a test makes it in memory
//! (`testing::MemorySettings`). The backend's settings (`ai_router_core::settings`)
//! have none of these rows.

use ai_router_core::ai_backends::AiAssignments;
use ai_router_core::config::{AiEndpoint, LlmModel};
use ai_router_core::llm_bundles::ModelBundle;
use ai_router_core::tool_policy::ToolPolicy;

/// The settings of one turn.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnSettings {
    /// The model rows the turn may use.
    pub ai_endpoints: Vec<AiEndpoint>,
    /// Rows declared to be one model.
    pub ai_model_bundles: Vec<ModelBundle>,
    /// Which row each use takes by default (the chat's default among them).
    pub ai_assignments: AiAssignments,
    /// Which tools the token's policy leaves.
    pub ai_tool_policy: ToolPolicy,
    /// Whether a turn may be asked to run its cards without a click.
    pub ai_chat_full_access_enabled: bool,
    pub code_sandbox_enabled: bool,
    pub ai_chat_http_request_enabled: bool,
    /// The hosts a request may be redirected to (host or host:port, a line or a comma apart).
    pub ai_chat_http_allow_hosts: String,
    /// The most seconds a step waits for its row's slot.
    pub ai_llm_slot_wait_seconds: u64,
    pub ai_chat_max_parallel_reads: u64,
    pub ai_chat_max_parallel_subagents: u64,
}

impl Default for TurnSettings {
    fn default() -> Self {
        Self {
            ai_endpoints: Vec::new(),
            ai_model_bundles: Vec::new(),
            ai_assignments: AiAssignments::default(),
            ai_tool_policy: ToolPolicy::default(),
            ai_chat_full_access_enabled: true,
            code_sandbox_enabled: false,
            ai_chat_http_request_enabled: false,
            ai_chat_http_allow_hosts: String::new(),
            ai_llm_slot_wait_seconds: 600,
            ai_chat_max_parallel_reads: 4,
            ai_chat_max_parallel_subagents: 4,
        }
    }
}

impl TurnSettings {
    /// The LLM rows, with what the assignments use each for. When the chat's
    /// default is a bundle (`chat_default_bundle`), no row is the default.
    pub fn llm_models(&self) -> Vec<LlmModel> {
        let mut models = ai_router_core::config::llm_models(&self.ai_endpoints, &self.ai_assignments);
        if self.chat_default_bundle().is_some() {
            for model in &mut models {
                model.chat_default = false;
            }
        }
        models
    }

    /// The bundle the chat opens on, when the assignments' chat names one: an
    /// id no row has, of a bundle that still has a row.
    pub fn chat_default_bundle(&self) -> Option<&ModelBundle> {
        let id = self.ai_assignments.chat.as_deref()?;
        if self.ai_endpoints.iter().any(|row| row.id.as_deref() == Some(id)) {
            return None;
        }
        let models = ai_router_core::config::llm_models(&self.ai_endpoints, &self.ai_assignments);
        self.ai_model_bundles.iter().find(|bundle| bundle.id == id && !bundle.rows(&models).is_empty())
    }

    /// The rows of `family`, in the table's order.
    pub fn family_rows(&self, family: ai_router_core::ai_services::Family) -> Vec<AiEndpoint> {
        ai_router_core::config::endpoints_for_family(&self.ai_endpoints, family)
    }

    /// What is wrong with these, as the router's file and the admin's saving
    /// say it: each row, and the bundles together with the rows.
    pub fn validate(&self) -> Vec<ai_router_core::settings::SettingError> {
        let mut errors = Vec::new();
        ai_router_core::config::check_ai_endpoints(&self.ai_endpoints, &mut errors);
        ai_router_core::llm_bundles::check_model_bundles(&self.ai_model_bundles, &self.ai_endpoints, &mut errors);
        ai_router_core::tool_policy::check_tool_policy(&self.ai_tool_policy, "ai_tool_policy", &mut errors);
        errors
    }
}

/// What a test (or a caller that saves) says of the settings, field by field:
/// what is left out is the default.
#[derive(Debug, Clone, Default)]
pub struct TurnSettingsLayer {
    pub ai_endpoints: Option<Vec<AiEndpoint>>,
    pub ai_model_bundles: Option<Vec<ModelBundle>>,
    pub ai_assignments: Option<AiAssignments>,
    pub ai_tool_policy: Option<ToolPolicy>,
    pub ai_chat_full_access_enabled: Option<bool>,
    pub code_sandbox_enabled: Option<bool>,
    pub ai_chat_http_request_enabled: Option<bool>,
    pub ai_chat_http_allow_hosts: Option<String>,
    pub ai_llm_slot_wait_seconds: Option<u64>,
    pub ai_chat_max_parallel_reads: Option<u64>,
    pub ai_chat_max_parallel_subagents: Option<u64>,
}

impl TurnSettingsLayer {
    /// The settings this layer says over the defaults.
    pub fn resolve(&self) -> TurnSettings {
        let base = TurnSettings::default();
        TurnSettings {
            ai_endpoints: self.ai_endpoints.clone().unwrap_or(base.ai_endpoints),
            ai_model_bundles: self.ai_model_bundles.clone().unwrap_or(base.ai_model_bundles),
            ai_assignments: self.ai_assignments.clone().unwrap_or(base.ai_assignments),
            ai_tool_policy: self.ai_tool_policy.clone().unwrap_or(base.ai_tool_policy),
            ai_chat_full_access_enabled: self.ai_chat_full_access_enabled.unwrap_or(base.ai_chat_full_access_enabled),
            code_sandbox_enabled: self.code_sandbox_enabled.unwrap_or(base.code_sandbox_enabled),
            ai_chat_http_request_enabled: self.ai_chat_http_request_enabled.unwrap_or(base.ai_chat_http_request_enabled),
            ai_chat_http_allow_hosts: self.ai_chat_http_allow_hosts.clone().unwrap_or(base.ai_chat_http_allow_hosts),
            ai_llm_slot_wait_seconds: self.ai_llm_slot_wait_seconds.unwrap_or(base.ai_llm_slot_wait_seconds),
            ai_chat_max_parallel_reads: self.ai_chat_max_parallel_reads.unwrap_or(base.ai_chat_max_parallel_reads),
            ai_chat_max_parallel_subagents: self.ai_chat_max_parallel_subagents.unwrap_or(base.ai_chat_max_parallel_subagents),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_router_core::settings::{Invalid, SettingValue};
    use std::collections::BTreeMap;

    /// The bundles are a setting of their own: read from JSON, checked against
    /// the table, and a chat default that names one leaves every row without
    /// the default flag.
    #[test]
    fn bundles_are_a_setting_the_chat_default_may_name() {
        let row = |id: &str| AiEndpoint { id: Some(id.to_string()), model: Some("gemma".to_string()), ..AiEndpoint::new("ollama", &format!("http://127.0.0.1:{}", 11000 + id.len()), "gpu1") };
        let bundle = |id: &str, members: &[&str]| ModelBundle { id: id.to_string(), label: None, members: members.iter().map(|member| member.to_string()).collect() };
        let settings = TurnSettings { ai_endpoints: vec![row("a"), row("bb")], ai_model_bundles: vec![bundle("gemma", &["a", "bb"])], ..TurnSettings::default() };
        assert_eq!(settings.validate(), []);
        assert!(settings.chat_default_bundle().is_none(), "the assignments name none");
        assert!(settings.llm_models().iter().any(|model| model.chat_default));

        let named = TurnSettings { ai_assignments: AiAssignments { chat: Some("gemma".to_string()), ..Default::default() }, ..settings.clone() };
        assert_eq!(named.chat_default_bundle().map(|bundle| bundle.id.as_str()), Some("gemma"));
        assert!(named.llm_models().iter().all(|model| !model.chat_default), "the default is the bundle, not a row");
        let row_named = TurnSettings { ai_assignments: AiAssignments { chat: Some("bb".to_string()), ..Default::default() }, ..settings.clone() };
        assert!(row_named.chat_default_bundle().is_none());
        assert_eq!(row_named.llm_models().iter().filter(|model| model.chat_default).count(), 1);
        let gone = TurnSettings { ai_model_bundles: vec![bundle("gemma", &["lost"])], ..named.clone() };
        assert!(gone.chat_default_bundle().is_none(), "a bundle with no row left is not a default");

        let wrong = TurnSettings { ai_model_bundles: vec![bundle("a", &["bb"]), bundle("empty", &[])], ..settings };
        let errors: BTreeMap<String, Invalid> = wrong.validate().into_iter().map(|error| (error.field, error.invalid)).collect();
        assert_eq!(errors["ai_model_bundles.0.id"], Invalid::IdTaken);
        assert_eq!(errors["ai_model_bundles.1.members"], Invalid::Required);

        assert_eq!(Vec::<ModelBundle>::from_env_text(r#"[{"id": " g ", "members": ["a", "a"]}]"#).map(SettingValue::normalized), Ok(vec![bundle("g", &["a"])]));
        assert!(Vec::<ModelBundle>::from_env_text("gemma").is_err());
    }

    /// What a layer leaves out is the default.
    #[test]
    fn a_layer_over_the_defaults() {
        let defaults = TurnSettings::default();
        assert_eq!((defaults.ai_chat_max_parallel_reads, defaults.ai_chat_max_parallel_subagents, defaults.ai_llm_slot_wait_seconds), (4, 4, 600));
        assert!(!defaults.code_sandbox_enabled && !defaults.ai_chat_http_request_enabled);
        assert_eq!(TurnSettingsLayer::default().resolve(), defaults);
        let layer = TurnSettingsLayer { code_sandbox_enabled: Some(true), ai_chat_max_parallel_reads: Some(1), ..Default::default() };
        let settings = layer.resolve();
        assert!(settings.code_sandbox_enabled && settings.ai_chat_max_parallel_reads == 1 && settings.ai_chat_max_parallel_subagents == 4);
    }
}
