//! What a token of the chat may do (chat-product-split-2026-11-07.md section 3).
//!
//! The chat's fields only: what AI-Router holds of a caller (`models`,
//! `services`, `external_providers`, the classes, its calls at once) is the
//! policy of the AI-Router token bound to the chat token (`tokens`), and
//! AI-Router keeps it. A policy file may leave fields out; what is left out is
//! what the token is not given (no connection, no built-in tool, no MCP server,
//! no files, no origin), except the numbers, which have a plain default.
//!
//! Every field of the section is here, the ones a later step reads included:
//! the files (`files_bytes`, `files_ttl_seconds`: C4), the short tokens
//! (`session_tokens_per_user`: C5) and the admin's screen (`admin`: P3).

use crate::error::{Error, Result};
use ai_contract::tool_policy::ToolProvider;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Which built-in tools a token may have, in two steps: a provider is on or
/// off, and a tool of an enabled provider can then be switched off. A provider
/// the policy does not name is off, so a token just made has no built-in tool
/// at all (section 3, step 2); a tool it does not name follows its provider.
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
}

/// A token's policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// The connections (`[[connections]] name`) the token's turns may call a
    /// model through, in the order a turn's `model` is looked for in them. None
    /// by default: a token just made calls no model. An external API's
    /// connection carries what a turn holds out of the operator's network, so it
    /// is never had unless named here (chat-product-split-2026-11-07.md section 3).
    #[serde(default)]
    pub connections: Vec<String>,
    /// How many of the token's turns run at once (a decision's turn too): one
    /// more is refused at its start (`429 too_many_running`), never in its middle.
    /// Kept at or below the `interactive` calls the bound AI-Router token may have
    /// at once, the turns do not wait for each other's calls (a task's children
    /// call at once too, and wait for a place among the token's calls).
    #[serde(default = "Policy::default_concurrency")]
    pub concurrency: u32,
    /// The built-in tools the token's turns may have.
    #[serde(default)]
    pub tools: ToolPolicy,
    /// The MCP servers of this machine (`[harness.mcp_servers]`) the token's
    /// turns may use.
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// Whether the token's caller may have the turn run what asks first
    /// without a click: `approval_mode: full`, and the keys of `always_allow`.
    /// Not by default: whether to trust a caller with that is the operator's
    /// choice for each token (ai-router-security-review-2026-11-01.md RS-2). A
    /// request for it from a token without it is refused by code.
    #[serde(default)]
    pub skip_confirmation: bool,
    /// How many short tokens one end user of the app may have that have not
    /// ended (RS-9). The short tokens come with C5.
    #[serde(default = "Policy::default_session_tokens_per_user")]
    pub session_tokens_per_user: u32,
    /// The origins (`https://app.example.com`) a page may call from; none by
    /// default.
    #[serde(default)]
    pub cors_origins: Vec<String>,
    /// How many turns the token may start in a minute (a decision's turn too).
    #[serde(default = "Policy::default_rate")]
    pub rate_per_minute: u32,
    /// How much the token may keep in the chat's files, in bytes; 0 is none.
    /// The chat's files come with C4.
    #[serde(default)]
    pub files_bytes: u64,
    /// How long a file of the chat is kept.
    #[serde(default = "Policy::default_files_ttl")]
    pub files_ttl_seconds: u64,
    /// Whether the token may read and change what the chat server holds (the
    /// admin's API and screen, P3). Not for an app.
    #[serde(default)]
    pub admin: bool,
}

impl Default for Policy {
    fn default() -> Self {
        serde_json::from_str("{}").expect("every field has a default")
    }
}

/// The longest name or origin a policy may list.
const MAX_NAME_CHARS: usize = 128;
/// The most entries one list of a policy may have.
const MAX_LIST: usize = 256;

impl Policy {
    fn default_files_ttl() -> u64 {
        3600
    }
    fn default_rate() -> u32 {
        600
    }
    fn default_session_tokens_per_user() -> u32 {
        32
    }
    /// AI-Router's default for a token's `interactive` calls at once.
    fn default_concurrency() -> u32 {
        4
    }

    /// A policy as an admin wrote it, checked.
    pub fn parse(text: &str) -> Result<Self> {
        let policy: Policy = serde_json::from_str(text).map_err(|error| Error::Invalid(format!("the policy is not a policy: {error}")))?;
        policy.validate()?;
        Ok(policy)
    }

    /// Every problem of the policy, in one message.
    pub fn validate(&self) -> Result<()> {
        let mut problems: Vec<String> = Vec::new();
        check_names("connections", &self.connections, &mut problems);
        check_names("mcp_servers", &self.mcp_servers, &mut problems);
        if self.concurrency == 0 {
            problems.push("concurrency: 0 would refuse every turn".to_string());
        }
        for provider in self.tools.providers.keys() {
            if !is_provider_name(provider) {
                let builtins = ToolProvider::ALL.iter().map(|provider| provider.key()).collect::<Vec<_>>().join(", ");
                problems.push(format!("tools.providers: {provider:?} is neither one of {builtins} nor mcp:<server>"));
            }
        }
        for tool in self.tools.tools.keys() {
            if tool.trim().is_empty() || tool.chars().count() > MAX_NAME_CHARS || tool.chars().any(char::is_control) {
                problems.push(format!("tools.tools: {tool:?} is not a name"));
            }
        }
        if self.files_bytes > 0 && self.files_ttl_seconds == 0 {
            problems.push("files_ttl_seconds: a room for files without a time to keep them".to_string());
        }
        if self.rate_per_minute == 0 {
            problems.push("rate_per_minute: 0 would refuse every turn".to_string());
        }
        if self.session_tokens_per_user == 0 {
            problems.push("session_tokens_per_user: 0 would let no short token be made".to_string());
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

/// A built-in provider (the contract's list, one place for the harness and the
/// tokens) or `mcp:<server>`.
fn is_provider_name(name: &str) -> bool {
    if ToolProvider::from_key(name).is_some() {
        return true;
    }
    name.strip_prefix("mcp:").is_some_and(|server| !server.trim().is_empty() && server.chars().count() <= MAX_NAME_CHARS && !server.chars().any(char::is_control))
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

    /// What a policy does not say, the token is not given: a token just made
    /// has no connection, no built-in tool, no MCP server, no files, no origin
    /// and no admin's rights; the numbers have their defaults.
    #[test]
    fn a_policy_without_fields_is_given_nothing() {
        let policy = Policy::parse("{}").unwrap();
        assert_eq!(policy, Policy::default());
        assert!(policy.connections.is_empty() && policy.tools.providers.is_empty() && policy.mcp_servers.is_empty() && policy.cors_origins.is_empty());
        assert_eq!(policy.concurrency, 4);
        let named = Policy::parse(r#"{"connections": ["router", "cloud"], "concurrency": 2}"#).unwrap();
        assert_eq!((named.connections, named.concurrency), (vec!["router".to_string(), "cloud".to_string()], 2));
        assert!(Policy::parse(r#"{"concurrency": 0}"#).is_err());
        assert!(Policy::parse(r#"{"connections": [""]}"#).is_err());
        assert!(!policy.tools.provider_allowed("builtin:agent"), "a provider not named is off");
        assert!(!policy.skip_confirmation && !policy.admin);
        assert_eq!((policy.files_bytes, policy.files_ttl_seconds), (0, 3600));
        assert_eq!((policy.rate_per_minute, policy.session_tokens_per_user), (600, 32));
    }

    /// AI-Router's fields are not the chat's: a policy that names one is refused
    /// (it belongs to the AI-Router token bound to the chat token).
    #[test]
    fn ai_routers_fields_are_not_a_chat_policys() {
        // `concurrency` is the chat's turns at once, a number: AI-Router's calls
        // of each class are the AI-Router token's.
        for field in [r#"{"models": ["*"]}"#, r#"{"services": ["llm"]}"#, r#"{"external_providers": true}"#, r#"{"max_class": "batch"}"#, r#"{"concurrency": {"interactive": 4}}"#] {
            assert!(Policy::parse(field).is_err(), "{field} was taken");
        }
    }

    #[test]
    fn a_bad_policy_is_refused_with_every_problem() {
        let error = Policy::parse(
            r#"{"rate_per_minute": 0, "session_tokens_per_user": 0,
                "cors_origins": ["https://app.example.com/path", "ftp://x"],
                "tools": {"providers": {"builtin:nope": true, "web": true, "mcp:": true}},
                "files_bytes": 10, "files_ttl_seconds": 0, "mcp_servers": [""]}"#,
        )
        .unwrap_err()
        .to_string();
        for part in ["rate_per_minute", "session_tokens_per_user", "cors_origins", "builtin:nope", "\"web\"", "\"mcp:\"", "files_ttl_seconds", "mcp_servers"] {
            assert!(error.contains(part), "{part} missing from: {error}");
        }
        assert!(Policy::parse(r#"{"mcp_server": []}"#).is_err(), "a field it does not know is refused");
        assert!(Policy::parse(r#"{"cors_origins": ["https://app.example.com:8443"]}"#).is_ok());
    }

    /// The providers are the contract's list (the harness's own), and an MCP
    /// server's.
    #[test]
    fn a_tool_follows_its_provider_and_can_be_switched_off_under_it() {
        let policy = Policy::parse(r#"{"tools": {"providers": {"builtin:web": true, "mcp:docs": false}, "tools": {"http_request": false, "run_code": true}}}"#).unwrap();
        assert!(policy.tools.tool_allowed("builtin:web", "web_search"));
        assert!(!policy.tools.tool_allowed("builtin:web", "http_request"));
        assert!(!policy.tools.tool_allowed("builtin:code", "run_code"), "a tool is not switched on under a provider that is off");
        assert!(!policy.tools.provider_allowed("mcp:docs"));
        for provider in ToolProvider::ALL {
            assert!(Policy::parse(&format!(r#"{{"tools": {{"providers": {{"{}": true}}}}}}"#, provider.key())).is_ok(), "{}", provider.key());
        }
    }
}
