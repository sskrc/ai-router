//! The settings a turn runs with: the harness reads its rows, its bundles, its
//! switches and its tool policy from `Settings`, so the router makes one of
//! them for the turn out of what it holds (the endpoint table and the bundles,
//! the token's policy, the operator's `[turns]` and the request).

use crate::config::TurnsConfig;
use crate::policy::{Policy, ServiceKind};
use ai_router_core::config::{llm_models, AiEndpoint};
use ai_router_core::llm_bundles::ModelBundle;
use ai_router_core::tool_policy::{mcp_provider, ToolPolicy, ToolProvider};
use std::collections::HashSet;

/// What a turn is cut to by its token and its request.
pub struct TurnPolicy<'a> {
    pub policy: &'a Policy,
    /// The request's `builtin`: the providers (and tool names) it uses.
    pub builtin: Option<&'a [String]>,
    /// The MCP servers the machine has (their names in its configuration).
    pub servers: Vec<String>,
    /// The providers of the app's own tools, by tool name, for a name in
    /// `builtin`.
    pub own: Vec<(String, String)>,
}

fn is_provider_key(entry: &str) -> bool {
    entry.starts_with("builtin:") || entry.starts_with("mcp:")
}

/// The provider a tool name belongs to: the built-in's, the app's own, or the
/// MCP server in `mcp__<server>__<tool>`.
fn provider_of(name: &str, own: &[(String, String)]) -> Option<String> {
    if let Some(tool) = ai_harness::Tool::named(name) {
        return Some(tool.spec().provider.key().to_string());
    }
    if let Some((_, provider)) = own.iter().find(|(own, _)| own == name) {
        return Some(provider.clone());
    }
    let rest = name.strip_prefix("mcp__")?;
    let (server, _) = rest.split_once("__")?;
    Some(mcp_provider(server))
}

impl TurnPolicy<'_> {
    /// The harness's tool policy: what the token allows, cut to what the
    /// request names.
    ///
    /// The harness's reads "not named is on", the token's "not named is off", so
    /// every provider the machine has is named here. A server of the machine is
    /// on for a token that lists it in `mcp_servers` (and has not switched the
    /// provider off); a tool is on when its provider is and the token has not
    /// switched it off.
    pub fn tool_policy(&self) -> ToolPolicy {
        let named: Option<HashSet<&str>> = self.builtin.map(|list| list.iter().map(|entry| entry.trim()).collect());
        let narrowed_in = |provider: &str| named.as_ref().is_none_or(|named| named.contains(provider));
        let mut out = ToolPolicy::default();
        let token = &self.policy.tools;
        for provider in ToolProvider::ALL {
            let key = provider.key();
            out.providers.insert(key.to_string(), token.provider_allowed(key) && narrowed_in(key));
        }
        for server in &self.servers {
            let key = mcp_provider(server);
            let listed = self.policy.mcp_servers.iter().any(|name| name == server);
            let allowed = listed && token.providers.get(&key).copied().unwrap_or(true);
            let on = allowed && narrowed_in(&key);
            out.providers.insert(key, on);
        }
        // What the token switched off stays off.
        for (name, on) in &token.tools {
            if !on {
                out.tools.insert(name.clone(), false);
            }
        }
        // A tool the request names alone is on when its provider is the token's.
        if let Some(named) = &named {
            for entry in named.iter().filter(|entry| !is_provider_key(entry)) {
                let Some(provider) = provider_of(entry, &self.own) else { continue };
                let allowed = match provider.strip_prefix("mcp:") {
                    Some(server) => self.policy.mcp_servers.iter().any(|name| name == server) && token.providers.get(&provider).copied().unwrap_or(true),
                    None => token.provider_allowed(&provider),
                };
                if allowed && token.tools.get(*entry).copied().unwrap_or(true) {
                    out.tools.insert((*entry).to_string(), true);
                }
            }
        }
        out
    }

    /// What `builtin` names that is neither a provider the router has nor a
    /// tool it knows (an MCP tool is known by its server's name).
    pub fn unknown_entries(&self) -> Vec<String> {
        let Some(list) = self.builtin else { return Vec::new() };
        list.iter()
            .map(|entry| entry.trim())
            .filter(|entry| {
                if is_provider_key(entry) {
                    let known = ToolProvider::from_key(entry).is_some() || entry.strip_prefix("mcp:").is_some_and(|server| !server.is_empty());
                    !known
                } else {
                    provider_of(entry, &self.own).is_none()
                }
            })
            .map(str::to_string)
            .collect()
    }
}

/// The rows and bundles the token may use, by the rule the compatible API
/// resolves a `model` by: the LLM rows the policy lists (the hosted ones for a
/// token that may reach them), the rows of a bundle it lists, and the rows of
/// the other services it may call.
pub fn rows_for(policy: &Policy, rows: &[AiEndpoint], bundles: &[ModelBundle]) -> (Vec<AiEndpoint>, Vec<ModelBundle>) {
    let models = llm_models(rows, &Default::default());
    let listed: Vec<ModelBundle> = bundles.iter().filter(|bundle| policy.lists(&bundle.id) && !bundle.rows(&models).is_empty()).cloned().collect();
    let in_bundles: HashSet<String> = listed.iter().flat_map(|bundle| bundle.rows(&models).into_iter().map(|row| row.id.clone())).collect();
    let allowed = |row: &AiEndpoint| -> bool {
        let Some(kind) = ServiceKind::of_service(&row.service) else { return false };
        if !policy.allows_service(kind) || !policy.allows_reach(row) {
            return false;
        }
        match row.id.as_deref() {
            Some(id) if kind == ServiceKind::Llm => policy.lists(id) || in_bundles.contains(id),
            Some(id) => policy.lists(id),
            None => false,
        }
    };
    (rows.iter().filter(|row| allowed(row)).cloned().collect(), listed)
}

/// The settings of a turn.
pub fn turn_settings(config: &TurnsConfig, policy: &Policy, rows: &[AiEndpoint], bundles: &[ModelBundle], tool_policy: ToolPolicy) -> ai_harness::TurnSettings {
    let (rows, bundles) = rows_for(policy, rows, bundles);
    ai_harness::TurnSettings {
        ai_endpoints: rows,
        ai_model_bundles: bundles,
        ai_tool_policy: tool_policy,
        code_sandbox_enabled: config.code_sandbox,
        ai_chat_http_request_enabled: config.http_request,
        ai_chat_http_allow_hosts: config.http_allow_hosts.clone(),
        ai_chat_max_parallel_reads: config.parallel_reads.clamp(1, 16),
        ai_chat_max_parallel_subagents: config.parallel_subagents.clamp(1, 8),
        ai_llm_slot_wait_seconds: config.slot_wait_seconds.max(1),
        // What `ApprovalPolicy` reads for `approval_mode: full`: the token's.
        ai_chat_full_access_enabled: policy.skip_confirmation,
        ..ai_harness::TurnSettings::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(text: &str) -> Policy {
        Policy::parse(text).unwrap()
    }

    fn allows(tool_policy: &ToolPolicy, provider: &str, tool: &str) -> bool {
        tool_policy.allows(provider, tool)
    }

    /// A provider the token does not name is off for the harness too, which
    /// would otherwise read "not named" as on.
    #[test]
    fn what_the_token_does_not_name_is_off() {
        let token = policy(r#"{"tools": {"providers": {"builtin:web": true}, "tools": {"http_request": false}}, "mcp_servers": ["docs"]}"#);
        let cut = TurnPolicy { policy: &token, builtin: None, servers: vec!["docs".into(), "other".into()], own: vec![] }.tool_policy();
        assert!(allows(&cut, "builtin:web", "web_search"));
        assert!(!allows(&cut, "builtin:web", "http_request"), "a tool the token switched off");
        assert!(!allows(&cut, "builtin:code", "run_code"));
        assert!(!allows(&cut, "builtin:files", "read_file"));
        assert!(allows(&cut, "mcp:docs", "mcp__docs__find"), "a server the token lists");
        assert!(!allows(&cut, "mcp:other", "mcp__other__x"), "a server of the machine the token does not list");
    }

    /// The request only narrows: a provider it names that the token does not
    /// have stays off, and a tool it names alone is on only under the token's
    /// providers.
    #[test]
    fn a_request_narrows_and_never_widens() {
        let token = policy(r#"{"tools": {"providers": {"builtin:web": true, "builtin:agent": true}}, "mcp_servers": ["docs"]}"#);
        let only_agent = vec!["builtin:agent".to_string(), "builtin:code".to_string()];
        let cut = TurnPolicy { policy: &token, builtin: Some(&only_agent), servers: vec!["docs".into()], own: vec![] }.tool_policy();
        assert!(allows(&cut, "builtin:agent", "todo_write"));
        assert!(!allows(&cut, "builtin:web", "web_search"), "narrowed out");
        assert!(!allows(&cut, "builtin:code", "run_code"), "the token has not got it");
        assert!(!allows(&cut, "mcp:docs", "mcp__docs__find"));

        let one_tool = vec!["web_search".to_string(), "run_code".to_string()];
        let cut = TurnPolicy { policy: &token, builtin: Some(&one_tool), servers: vec![], own: vec![] }.tool_policy();
        assert!(allows(&cut, "builtin:web", "web_search"), "a tool named alone, under a provider of the token's");
        assert!(!allows(&cut, "builtin:web", "http_request"));
        assert!(!allows(&cut, "builtin:code", "run_code"), "the token has not got its provider");

        let none: Vec<String> = Vec::new();
        let cut = TurnPolicy { policy: &token, builtin: Some(&none), servers: vec![], own: vec![] }.tool_policy();
        assert!(!allows(&cut, "builtin:web", "web_search") && !allows(&cut, "builtin:agent", "todo_write"), "an empty list is none");
    }

    #[test]
    fn entries_nobody_has_are_found() {
        let token = Policy::default();
        let list = vec!["builtin:web".to_string(), "builtin:nothing".to_string(), "web_search".to_string(), "no_such_tool".to_string(), "mcp__docs__find".to_string()];
        let unknown = TurnPolicy { policy: &token, builtin: Some(&list), servers: vec![], own: vec![] }.unknown_entries();
        assert_eq!(unknown, ["builtin:nothing", "no_such_tool"]);
    }

    /// The turn's table is what the token may use: a hosted row only for a token
    /// that may reach one, and a row it does not list not at all.
    #[test]
    fn the_table_is_cut_to_the_token() {
        let rows = ai_router_core::config::parse_ai_endpoints(
            r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "a", "id": "local", "group": "gpu1"},
                {"service": "ollama", "url": "http://127.0.0.1:11434", "model": "b", "id": "unlisted", "group": "gpu1"},
                {"service": "openai", "url": "https://api.openai.com/v1", "model": "gpt", "id": "cloud", "group": "cloud"}]"#,
        );
        let token = policy(r#"{"models": ["local", "cloud"], "services": ["llm"]}"#);
        let (cut, _) = rows_for(&token, &rows, &[]);
        assert_eq!(cut.iter().map(|row| row.id.clone().unwrap()).collect::<Vec<_>>(), ["local"]);
        let reaching = policy(r#"{"models": ["local", "cloud"], "services": ["llm"], "external_providers": true}"#);
        let (cut, _) = rows_for(&reaching, &rows, &[]);
        assert_eq!(cut.len(), 2);
    }

    /// What the operator wrote under `[turns]` is what the harness reads: the
    /// numbers it runs in parallel and waits for, kept inside the harness's
    /// own limits.
    #[test]
    fn the_turns_numbers_reach_the_harness_inside_its_limits() {
        let config = TurnsConfig { parallel_reads: 99, parallel_subagents: 0, slot_wait_seconds: 0, code_sandbox: true, ..TurnsConfig::default() };
        let settings = turn_settings(&config, &Policy::default(), &[], &[], ToolPolicy::default());
        assert_eq!((settings.ai_chat_max_parallel_reads, settings.ai_chat_max_parallel_subagents, settings.ai_llm_slot_wait_seconds), (16, 1, 1));
        assert!(settings.code_sandbox_enabled);
        let defaults = turn_settings(&TurnsConfig::default(), &Policy::default(), &[], &[], ToolPolicy::default());
        assert_eq!((defaults.ai_chat_max_parallel_reads, defaults.ai_chat_max_parallel_subagents, defaults.ai_llm_slot_wait_seconds), (4, 4, 600));
    }
}
