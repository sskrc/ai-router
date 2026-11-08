//! The settings a turn runs with: the harness reads its rows, its switches and
//! its tool policy from `Settings`, so the server makes one of them for the
//! turn out of what it holds (the rows of the connection the turn calls, the
//! token's policy, the operator's `[turns]` and the request).
//!
//! The built-in tools are cut in the four steps of section 3 of
//! chat-product-split-2026-11-07.md, each only within what the one above it
//! left (`ai_host_contract::tool_policy`): the machine (`[turns]`, `[harness]`,
//! the MCP servers it has, AI-Router's services: the switches of the harness's
//! rows), the token (`tools`, `mcp_servers`), the short token that narrows it
//! (C5), the request (`builtin`).

use crate::config::TurnsConfig;
use crate::policy::Policy;
use ai_harness::tool_policy::{McpToolNames, McpToolOf, ToolAccess, ToolPolicy, ToolProvider, TurnTools};
use ai_harness::{McpHost, ModelRow, Tool, ToolSpec};
use std::collections::HashMap;
use std::sync::Arc;

/// The built-in tools a turn's `builtin` may name, each with its provider: the
/// harness's table and the server's own tools (C3's media and generation tools).
pub fn known_tools(own: &[ToolSpec]) -> Vec<(&'static str, ToolProvider)> {
    let table = Tool::ALL.iter().map(|tool| tool.spec()).map(|spec| (spec.name, spec.provider));
    table.chain(own.iter().map(|spec| (spec.name, spec.provider))).collect()
}

/// Which server of the machine each MCP tool the request's `builtin` names alone
/// is a tool of, as the machine's MCP host reads the name (`McpHost::tool_of`):
/// a name's server part is not its server's configured name.
pub async fn mcp_tool_names(mcp: &Arc<McpHost>, builtin: Option<&[String]>) -> HashMap<String, McpToolOf> {
    let mut names = HashMap::new();
    for entry in builtin.into_iter().flatten().map(|entry| entry.trim()).filter(|entry| entry.starts_with("mcp__")) {
        let of = mcp.tool_of(entry).await;
        names.insert(entry.to_string(), of);
    }
    names
}

/// The tool policy of a turn: what the token's step left (`access`, or a short
/// token's narrowing of it), cut to the request's `builtin`, over the MCP servers
/// the machine has (`servers`, and `mcp_tools` for an MCP tool named alone) and
/// the tools the server knows. `Err` with what `builtin` names that the server
/// has no word for: the turn is refused (`invalid_builtin`), not run with
/// something narrower.
pub fn tool_policy(access: &ToolAccess, builtin: Option<&[String]>, servers: &[String], own: &[ToolSpec], mcp_tools: &dyn McpToolNames) -> Result<ToolPolicy, Vec<String>> {
    let known = known_tools(own);
    let turn = TurnTools { access, builtin, servers, known: &known, mcp_tools };
    let unknown = turn.unknown_entries();
    if unknown.is_empty() {
        Ok(turn.policy())
    } else {
        Err(unknown)
    }
}

/// What the steps above a turn leave of the built-in tools (`access`: the
/// token's, or a short token's narrowing of it, over the MCP servers the machine
/// has): a turn's policy with no `builtin`. What the round and
/// `/v1/capabilities` read of a token.
pub fn steps_policy(access: &ToolAccess, servers: &[String]) -> ToolPolicy {
    let known = known_tools(&super::media::specs());
    let nothing: HashMap<String, McpToolOf> = HashMap::new();
    TurnTools { access, builtin: None, servers, known: &known, mcp_tools: &nothing }.policy()
}

/// The settings of a turn: the rows of the connection it calls (`upstream`),
/// the operator's switches and numbers, whether `run_code` can run here
/// (`runs_code`: the operator's switch and the sandbox broker's answer,
/// `Turns::runs_code`), and the tool policy the token and the request left.
pub fn turn_settings(config: &TurnsConfig, runs_code: bool, policy: &Policy, rows: Vec<ModelRow>, tool_policy: ToolPolicy) -> ai_harness::TurnSettings {
    ai_harness::TurnSettings {
        llm_rows: rows,
        ai_tool_policy: tool_policy,
        code_sandbox_enabled: runs_code,
        ai_chat_http_request_enabled: config.http_request,
        ai_chat_http_allow_hosts: config.http_allow_hosts.clone(),
        ai_chat_max_parallel_reads: config.parallel_reads.clamp(1, 16),
        ai_chat_max_parallel_subagents: config.parallel_subagents.clamp(1, 8),
        // What `ApprovalPolicy` reads for `approval_mode: full`: the token's.
        ai_chat_full_access_enabled: policy.skip_confirmation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_harness::{row, tool_def, Detail, Sources, Switch, ToolClass};
    use serde_json::json;

    fn policy(text: &str) -> Policy {
        Policy::parse(text).unwrap()
    }

    /// A machine that has no MCP tool by any name.
    fn no_mcp() -> HashMap<String, McpToolOf> {
        HashMap::new()
    }

    /// The names of the MCP tools a request names alone are read by the
    /// machine's MCP host, and only those: a name its server part reads as a
    /// server the token does not list is that server's, whatever the part says.
    #[tokio::test]
    async fn the_mcp_tools_a_request_names_are_read_by_the_machine() {
        let spec = json!({"command": "/bin/true"});
        let mcp = Arc::new(McpHost::with_config(json!({"mcpServers": {"server": spec, "My Docs": spec}}), std::time::Duration::from_secs(60)));
        {
            // A list that has settled: no server is started.
            let mut state = mcp.state.lock().await;
            state.cache_signature = mcp.config_signature(&mcp.load_config());
            state.cache_expires_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(3600));
        }
        mcp.seed_for_test("mcp__server__send", ai_harness::McpToolMapping { exposed_name: String::new(), server: "server".into(), tool: "send".into(), kind: "tool".into(), require_approval: true, read_only: false }).await;
        let builtin = vec![" mcp__My_Docs__find".to_string(), "mcp__server__send".to_string(), "builtin:web".to_string(), "todo_write".to_string(), "mcp__nobody__x".to_string()];
        let names = mcp_tool_names(&mcp, Some(&builtin)).await;
        assert_eq!(names.len(), 3, "only the MCP tools, trimmed: {names:?}");
        assert_eq!(names["mcp__My_Docs__find"], McpToolOf::Server("My Docs".to_string()));
        assert_eq!(names["mcp__server__send"], McpToolOf::Server("server".to_string()));
        assert_eq!(names["mcp__nobody__x"], McpToolOf::Unknown);
        assert!(mcp_tool_names(&mcp, None).await.is_empty());
    }

    /// What a turn's `builtin` may name is the harness's table, every tool of it
    /// with its provider, and the server's own tools (none until C3).
    #[test]
    fn a_turn_names_the_harness_table_and_the_servers_own_tools() {
        let known = known_tools(&[]);
        assert_eq!(known.len(), Tool::ALL.len());
        for tool in Tool::ALL {
            assert!(known.contains(&(tool.name(), tool.spec().provider)), "{}", tool.name());
        }
        let transcript = row("media_transcript", ToolProvider::Media, ToolClass::Read, Switch::ALWAYS, |_| tool_def("media_transcript", "d", json!({"type": "object", "properties": {}})), Detail::Args(&[]), Sources::Dropped);
        let token = policy(r#"{"tools": {"providers": {"builtin:media": true, "builtin:agent": true}}}"#);
        let named = vec!["media_transcript".to_string()];
        assert_eq!(tool_policy(&token.access(), Some(&named), &[], &[], &no_mcp()), Err(named.clone()), "a tool the server does not run is no word of it");
        let cut = tool_policy(&token.access(), Some(&named), &[], &[transcript], &no_mcp()).unwrap();
        assert!(cut.allows("builtin:media", "media_transcript") && !cut.allows("builtin:media", "ffmpeg_convert"), "one of the server's own, named alone");
        assert!(!cut.allows("builtin:agent", "todo_write"));
    }

    /// The token's step and the request's: a token just made has nothing, and
    /// the request is refused for an entry the server has no word for.
    #[test]
    fn a_turns_policy_is_the_tokens_cut_by_the_request() {
        let fresh = tool_policy(&Policy::default().access(), None, &["docs".to_string()], &[], &no_mcp()).unwrap();
        assert!(fresh.providers.values().all(|on| !on), "{fresh:?}");
        let token = policy(r#"{"tools": {"providers": {"builtin:web": true}}, "mcp_servers": ["docs"]}"#);
        let cut = tool_policy(&token.access(), None, &["docs".to_string()], &[], &no_mcp()).unwrap();
        assert!(cut.allows("builtin:web", "web_search") && cut.allows("mcp:docs", "mcp__docs__find") && !cut.allows("builtin:code", "run_code"));
        let docs: HashMap<String, McpToolOf> = [("mcp__docs__find".to_string(), McpToolOf::Server("docs".to_string()))].into();
        let wrong = vec!["builtin:files".to_string(), "web_search".to_string(), "mcp__docs__find".to_string(), "mcp__gone__x".to_string(), "nothing".to_string()];
        assert_eq!(tool_policy(&token.access(), Some(&wrong), &[], &[], &docs), Err(vec!["builtin:files".to_string(), "mcp__gone__x".to_string(), "nothing".to_string()]));
    }

    /// What the operator wrote under `[turns]` is what the harness reads: the
    /// numbers it runs in parallel and waits for, kept inside the harness's
    /// own limits; and `approval_mode: full` is the token's.
    #[test]
    fn the_turns_numbers_reach_the_harness_inside_its_limits() {
        let config = TurnsConfig { parallel_reads: 99, parallel_subagents: 0, code_sandbox: true, ..TurnsConfig::default() };
        let settings = turn_settings(&config, true, &Policy::default(), Vec::new(), ToolPolicy::default());
        assert_eq!((settings.ai_chat_max_parallel_reads, settings.ai_chat_max_parallel_subagents), (16, 1));
        assert!(settings.code_sandbox_enabled && !settings.ai_chat_full_access_enabled);
        assert!(!turn_settings(&config, false, &Policy::default(), Vec::new(), ToolPolicy::default()).code_sandbox_enabled, "the broker's answer, not the switch alone");
        let defaults = turn_settings(&TurnsConfig::default(), false, &policy(r#"{"skip_confirmation": true}"#), Vec::new(), ToolPolicy::default());
        assert_eq!((defaults.ai_chat_max_parallel_reads, defaults.ai_chat_max_parallel_subagents), (4, 4));
        assert!(defaults.ai_chat_full_access_enabled);
    }
}
