//! Which tools the chat may offer: a switch per provider and a switch per
//! tool (ai-router-2026-11-01.md B1, section 7).
//!
//! Every tool has a provider: a built-in one by its row of the chat's table
//! (`builtin:files`, `builtin:web`, ...), an MCP tool by the server it came
//! from (`mcp:<server>`). A policy says which providers are on and which
//! tools are on; the tool's own word beats its provider's, so a policy can
//! turn the web off and keep one tool of it, or leave a provider on and take
//! one tool out. What the policy does not name is on: the default is the
//! empty policy.
//!
//! The policy is one more reason a tool is not offered, never a reason to
//! offer one. The settings that switch tools on and off (`code_sandbox_enabled`
//! and the others) and an MCP server's `allowTools` / `denyTools` stay as
//! they were, and a tool that either of them has taken out is out whatever
//! the policy says. The chat takes the one in the settings (`ai_tool_policy`);
//! the AI-Router's tokens will each carry one and the caller's request will
//! narrow it.
//!
//! Where the policy is read is the chat's: what a turn offers, what a call
//! may run, and what a card may run all ask it through the same question
//! (`ai_chat::tool_spec::Tool::refusal`, `McpHost`).

use crate::settings::{Invalid, SettingError};

// The policy itself is the contract's (a token of AI-Router carries one); that
// a setting holds only a valid one is this crate's.
pub use ai_contract::tool_policy::*;

/// A provider that is neither a built-in's nor `mcp:<server>` names nothing,
/// and the policy would have no effect: a typo must not read as "on".
pub fn check_tool_policy(policy: &ToolPolicy, field: &str, errors: &mut Vec<SettingError>) {
    for provider in policy.unknown_providers() {
        errors.push(SettingError::new(format!("{field}.providers.{provider}"), Invalid::Malformed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(providers: &[(&str, bool)]) -> ToolPolicy {
        ToolPolicy { providers: providers.iter().map(|(name, on)| (name.to_string(), *on)).collect(), ..Default::default() }
    }

    #[test]
    fn a_provider_that_names_nothing_is_an_error() {
        let mut errors = Vec::new();
        let wrong = policy(&[("builtin:web", false), ("builtin:webb", false), ("mcp:", true), ("mcp:mail", false), ("web", false)]);
        check_tool_policy(&wrong, "ai_tool_policy", &mut errors);
        let fields: Vec<&str> = errors.iter().map(|error| error.field.as_str()).collect();
        assert_eq!(fields, ["ai_tool_policy.providers.builtin:webb", "ai_tool_policy.providers.mcp:", "ai_tool_policy.providers.web"]);
    }
}
