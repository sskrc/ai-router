//! What the loop reads of its settings: the rows of the turn's connection, how
//! a token's turns may use the tools (the policy, the sandbox, the HTTP
//! request), and how many reads and tasks run at once. The harness's own type
//! (ai-router-split-2026-11-02.md 1-h): the chat server makes it from its file,
//! the connection the turn is on and the token's policy
//! (`server::turns::settings`), a test makes it in memory
//! (`testing::MemorySettings`).

use crate::rows::ModelRow;
use ai_host_contract::tool_policy::ToolPolicy;

/// The settings of one turn.
#[derive(Debug, Clone)]
pub struct TurnSettings {
    /// The rows of the turn's connection: the models the turn and its tasks may
    /// run on (chat-product-split-2026-11-07.md section 2).
    pub llm_rows: Vec<ModelRow>,
    /// Which tools the token's policy leaves.
    pub ai_tool_policy: ToolPolicy,
    /// Whether a turn may be asked to run its cards without a click.
    pub ai_chat_full_access_enabled: bool,
    /// Whether `run_code` is offered: the operator switched it on, and the
    /// sandbox broker says a run can start on this machine (the app's to know).
    pub code_sandbox_enabled: bool,
    pub ai_chat_http_request_enabled: bool,
    /// The hosts a request may be redirected to (host or host:port, a line or a comma apart).
    pub ai_chat_http_allow_hosts: String,
    pub ai_chat_max_parallel_reads: u64,
    pub ai_chat_max_parallel_subagents: u64,
}

impl Default for TurnSettings {
    fn default() -> Self {
        Self {
            llm_rows: Vec::new(),
            ai_tool_policy: ToolPolicy::default(),
            ai_chat_full_access_enabled: true,
            code_sandbox_enabled: false,
            ai_chat_http_request_enabled: false,
            ai_chat_http_allow_hosts: String::new(),
            ai_chat_max_parallel_reads: 4,
            ai_chat_max_parallel_subagents: 4,
        }
    }
}

/// What a test (or a caller that saves) says of the settings, field by field:
/// what is left out is the default.
#[derive(Debug, Clone, Default)]
pub struct TurnSettingsLayer {
    pub llm_rows: Option<Vec<ModelRow>>,
    pub ai_tool_policy: Option<ToolPolicy>,
    pub ai_chat_full_access_enabled: Option<bool>,
    pub code_sandbox_enabled: Option<bool>,
    pub ai_chat_http_request_enabled: Option<bool>,
    pub ai_chat_http_allow_hosts: Option<String>,
    pub ai_chat_max_parallel_reads: Option<u64>,
    pub ai_chat_max_parallel_subagents: Option<u64>,
}

impl TurnSettingsLayer {
    /// The settings this layer says over the defaults.
    pub fn resolve(&self) -> TurnSettings {
        let base = TurnSettings::default();
        TurnSettings {
            llm_rows: self.llm_rows.clone().unwrap_or(base.llm_rows),
            ai_tool_policy: self.ai_tool_policy.clone().unwrap_or(base.ai_tool_policy),
            ai_chat_full_access_enabled: self.ai_chat_full_access_enabled.unwrap_or(base.ai_chat_full_access_enabled),
            code_sandbox_enabled: self.code_sandbox_enabled.unwrap_or(base.code_sandbox_enabled),
            ai_chat_http_request_enabled: self.ai_chat_http_request_enabled.unwrap_or(base.ai_chat_http_request_enabled),
            ai_chat_http_allow_hosts: self.ai_chat_http_allow_hosts.clone().unwrap_or(base.ai_chat_http_allow_hosts),
            ai_chat_max_parallel_reads: self.ai_chat_max_parallel_reads.unwrap_or(base.ai_chat_max_parallel_reads),
            ai_chat_max_parallel_subagents: self.ai_chat_max_parallel_subagents.unwrap_or(base.ai_chat_max_parallel_subagents),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a layer leaves out is the default.
    #[test]
    fn a_layer_over_the_defaults() {
        let defaults = TurnSettings::default();
        assert_eq!((defaults.ai_chat_max_parallel_reads, defaults.ai_chat_max_parallel_subagents), (4, 4));
        assert!(!defaults.code_sandbox_enabled && !defaults.ai_chat_http_request_enabled && defaults.llm_rows.is_empty());
        let plain = TurnSettingsLayer::default().resolve();
        assert_eq!((plain.ai_chat_max_parallel_reads, plain.code_sandbox_enabled, plain.ai_tool_policy), (4, false, ToolPolicy::default()));
        let layer = TurnSettingsLayer { code_sandbox_enabled: Some(true), ai_chat_max_parallel_reads: Some(1), ..Default::default() };
        let settings = layer.resolve();
        assert!(settings.code_sandbox_enabled && settings.ai_chat_max_parallel_reads == 1 && settings.ai_chat_max_parallel_subagents == 4);
    }

    /// The rows a layer gives are the turn's, in their order.
    #[test]
    fn the_rows_are_the_layers() {
        let rows = crate::testing::rows_of(serde_json::json!([
            {"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "a", "id": "a"},
            {"service": "anthropic", "url": "https://api.example.com", "model": "b", "id": "b", "confirm_reads": true},
        ]));
        let settings = TurnSettingsLayer { llm_rows: Some(rows), ..Default::default() }.resolve();
        assert_eq!(settings.llm_rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["test/a", "test/b"]);
        assert!(!settings.llm_rows[0].confirm_reads && settings.llm_rows[1].confirm_reads);
    }
}
