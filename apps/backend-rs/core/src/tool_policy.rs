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
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The built-in tools' providers: what each is for, and so what an operator
/// who turns it off means to take away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolProvider {
    /// The user's files: search, read, edit, move, delete, make folders, and
    /// the conversation's own files.
    Files,
    /// The photo library's search.
    Photos,
    /// The media of files: transcripts, frames, conversion, high resolution,
    /// separating a recording.
    Media,
    /// What reaches a site on the internet: web search, `http_request`, and
    /// yt-dlp (it sends a request to a site the model picked).
    Web,
    /// What an engine makes: images, music, and the simulation page.
    Generate,
    /// The model's code (`run_code`).
    Code,
    /// The turn's own: delegation to sub-agents, the checklist, asking the
    /// user, loading a deferred definition.
    Agent,
}

impl ToolProvider {
    pub const ALL: [ToolProvider; 7] = [Self::Files, Self::Photos, Self::Media, Self::Web, Self::Generate, Self::Code, Self::Agent];

    /// The name a policy and a token write.
    pub fn key(self) -> &'static str {
        match self {
            Self::Files => "builtin:files",
            Self::Photos => "builtin:photos",
            Self::Media => "builtin:media",
            Self::Web => "builtin:web",
            Self::Generate => "builtin:generate",
            Self::Code => "builtin:code",
            Self::Agent => "builtin:agent",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.key() == key)
    }
}

/// The provider of the tools of an MCP server (the name the config gives the
/// server, not the one that is part of a tool's name).
pub fn mcp_provider(server: &str) -> String {
    format!("mcp:{server}")
}

/// Providers on or off, and tools on or off, by name. A provider is a
/// [`ToolProvider::key`] or `mcp:<server>`; a tool is a built-in's name or an
/// MCP tool's name as the model sees it (`mcp__<server>__<tool>`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct ToolPolicy {
    #[serde(default)]
    pub providers: BTreeMap<String, bool>,
    #[serde(default)]
    pub tools: BTreeMap<String, bool>,
}

impl ToolPolicy {
    /// Whether the policy lets `tool` of `provider` be offered: the tool's
    /// own switch if it has one, else its provider's, else on.
    pub fn allows(&self, provider: &str, tool: &str) -> bool {
        self.tools.get(tool).or_else(|| self.providers.get(provider)).copied().unwrap_or(true)
    }

    /// The names trimmed, a blank one dropped: how the rest of the backend
    /// reads it, whichever source gave it.
    pub fn normalized(self) -> Self {
        let clean = |map: BTreeMap<String, bool>| {
            map.into_iter().map(|(name, on)| (name.trim().to_string(), on)).filter(|(name, _)| !name.is_empty()).collect()
        };
        Self { providers: clean(self.providers), tools: clean(self.tools) }
    }
}

/// A provider that is neither a built-in's nor `mcp:<server>` names nothing,
/// and the policy would have no effect: a typo must not read as "on".
pub fn check_tool_policy(policy: &ToolPolicy, field: &str, errors: &mut Vec<SettingError>) {
    for provider in policy.providers.keys() {
        let known = ToolProvider::from_key(provider).is_some() || provider.strip_prefix("mcp:").is_some_and(|server| !server.trim().is_empty());
        if !known {
            errors.push(SettingError::new(format!("{field}.providers.{provider}"), Invalid::Malformed));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(providers: &[(&str, bool)], tools: &[(&str, bool)]) -> ToolPolicy {
        let map = |pairs: &[(&str, bool)]| pairs.iter().map(|(name, on)| (name.to_string(), *on)).collect();
        ToolPolicy { providers: map(providers), tools: map(tools) }
    }

    /// Nothing named is on; a provider off takes its tools; a tool's own
    /// word beats the provider's in both directions.
    #[test]
    fn the_tools_word_beats_its_providers() {
        let web = ToolProvider::Web.key();
        assert!(ToolPolicy::default().allows(web, "web_search"));
        let off = policy(&[(web, false)], &[]);
        assert!(!off.allows(web, "web_search") && !off.allows(web, "http_request"));
        assert!(off.allows(ToolProvider::Files.key(), "read_file"), "another provider is untouched");
        let one_kept = policy(&[(web, false)], &[("web_search", true)]);
        assert!(one_kept.allows(web, "web_search") && !one_kept.allows(web, "http_request"));
        let one_out = policy(&[(web, true)], &[("http_request", false)]);
        assert!(one_out.allows(web, "web_search") && !one_out.allows(web, "http_request"));
    }

    #[test]
    fn a_mcp_server_is_a_provider_of_its_own() {
        let off = policy(&[(&mcp_provider("mail"), false)], &[]);
        assert!(!off.allows(&mcp_provider("mail"), "mcp__mail__send"));
        assert!(off.allows(&mcp_provider("calendar"), "mcp__calendar__list"));
        let one = policy(&[(&mcp_provider("mail"), false)], &[("mcp__mail__list", true)]);
        assert!(one.allows(&mcp_provider("mail"), "mcp__mail__list") && !one.allows(&mcp_provider("mail"), "mcp__mail__send"));
    }

    #[test]
    fn the_keys_round_trip_and_a_policy_reads_from_json() {
        for provider in ToolProvider::ALL {
            assert_eq!(ToolProvider::from_key(provider.key()), Some(provider));
        }
        let read: ToolPolicy = serde_json::from_str(r#"{"providers":{"builtin:web":false},"tools":{"read_file":false}}"#).unwrap();
        assert_eq!(read, policy(&[("builtin:web", false)], &[("read_file", false)]));
        assert_eq!(serde_json::to_string(&ToolPolicy::default()).unwrap(), r#"{"providers":{},"tools":{}}"#);
        assert_eq!(serde_json::from_str::<ToolPolicy>("{}").unwrap(), ToolPolicy::default(), "either map may be left out");
        assert!(serde_json::from_str::<ToolPolicy>(r#"{"provider":{}}"#).is_err(), "a misspelled field is not read as an empty policy");
    }

    #[test]
    fn a_provider_that_names_nothing_is_an_error() {
        let mut errors = Vec::new();
        let wrong = policy(&[("builtin:web", false), ("builtin:webb", false), ("mcp:", true), ("mcp:mail", false), ("web", false)], &[("anything", false)]);
        check_tool_policy(&wrong, "ai_tool_policy", &mut errors);
        let fields: Vec<&str> = errors.iter().map(|error| error.field.as_str()).collect();
        assert_eq!(fields, ["ai_tool_policy.providers.builtin:webb", "ai_tool_policy.providers.mcp:", "ai_tool_policy.providers.web"]);
    }

    #[test]
    fn names_are_trimmed_and_a_blank_one_is_dropped() {
        let read = policy(&[(" builtin:web ", false), ("  ", false)], &[(" read_file", false)]).normalized();
        assert_eq!(read, policy(&[("builtin:web", false)], &[("read_file", false)]));
    }
}
