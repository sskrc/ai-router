//! Which built-in tools a turn of the chat may have (chat-product-split-2026-11-07.md
//! section 3, C2b): their providers, what a step grants, how a lower step
//! narrows it, and the policy one turn's loop reads.
//!
//! Every built-in tool has a provider (`builtin:web`, ...), an MCP server's tool
//! its server (`mcp:<server>`). The steps that cut them, each only within what
//! the one above it left:
//!
//! 1. the machine: what the chat server has (`[turns] code_sandbox`,
//!    `http_request`, an MCP server's definition and its `allowTools` /
//!    `denyTools`, the services of AI-Router a tool calls). The switches of the
//!    harness's rows decide it when a tool is offered (`ToolSpec::refusal`), and
//!    the MCP servers of the machine are the ones [`TurnTools`] names;
//! 2. the app: the chat token's `tools` ([`ToolGrant`]) and `mcp_servers`, which
//!    are [`ToolAccess`] together. A provider it does not name is off, so a token
//!    just made has no built-in tool;
//! 3. the user: what a short token narrows them to ([`ToolAccess::narrow`]; the
//!    short tokens are C5's);
//! 4. the turn: the request's `builtin` ([`TurnTools`]): providers, or tool names
//!    alone (then the other tools of their providers are not offered). An entry
//!    the server does not know is refused (`invalid_builtin`).
//!
//! The policy is one more reason a tool is not offered, never a reason to offer
//! one: a step names only what the step above it has, and what the machine does
//! not have is out whatever the steps say. An app's own tools (the caller's
//! tools of a turn) are outside the steps: the app gives them or not.
//!
//! AI-Router's `ai-contract` has a `tool_policy` of its own, whose providers hold
//! `builtin:files` and `builtin:photos` too: the classes of an app's own tools,
//! which are the app's and no provider of the chat's (G10). AI-Router's router
//! (its policy and its frozen `turns`), its admin screen and the app that had
//! those tools read that one until A1 takes it out of `ai-contract`; the chat
//! reads this one only (`guards.rs` of the harness).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The built-in tools' providers: what each is for, and so what an operator or
/// an app that turns it off means to take away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolProvider {
    /// The media of the chat's files: transcripts, frames, conversion, high
    /// resolution, separating a recording.
    Media,
    /// What reaches a site on the internet: the web search, `http_request`, and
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
    pub const ALL: [ToolProvider; 5] = [Self::Media, Self::Web, Self::Generate, Self::Code, Self::Agent];

    /// The name a policy, a token and a request write.
    pub fn key(self) -> &'static str {
        match self {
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

/// What an MCP server's provider starts with.
pub const MCP_PREFIX: &str = "mcp:";

/// The provider of the tools of an MCP server (the name the configuration gives
/// the server, not the one that is part of a tool's name).
pub fn mcp_provider(server: &str) -> String {
    format!("{MCP_PREFIX}{server}")
}

/// The longest name a policy may write of a provider's server or a tool.
const MAX_NAME_CHARS: usize = 128;

fn is_name(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= MAX_NAME_CHARS && !text.chars().any(char::is_control)
}

/// Whether a policy may write `name` as a provider: a built-in's key, or
/// `mcp:<server>`. Anything else names nothing, and would be read as nothing
/// (a typo must not pass for a provider).
pub fn is_provider_name(name: &str) -> bool {
    ToolProvider::from_key(name).is_some() || name.strip_prefix(MCP_PREFIX).is_some_and(is_name)
}

/// The policy one turn's loop reads: providers on or off and tools on or off,
/// by name. A provider is a [`ToolProvider::key`] or `mcp:<server>`; a tool is a
/// built-in's name or an MCP tool's name as the model sees it
/// (`mcp__<server>__<tool>`). The tool's own word beats its provider's, and
/// what it does not name is on: [`TurnTools::policy`] names every provider the
/// machine has, so "not named" is what the machine does not have. The default,
/// the empty policy, takes nothing out (a test's loop).
///
/// Where it is read is the harness's: what a turn offers, what a call may run
/// and what a card may run all ask it through the same question
/// (`Tool::refusal`, `McpHost`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
}

/// What a step grants of the built-in tools: the chat token's `tools`, and a
/// short token's narrowing of it. A provider is on or off, and a tool of a
/// provider that is on can then be switched off. A built-in provider it does
/// not name is off; a tool it does not name follows its provider, and a `true`
/// never switches a tool on under a provider that is off. An MCP server's
/// provider is had by listing the server ([`ToolAccess::mcp_servers`]); naming
/// it `false` here takes it away again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolGrant {
    /// `builtin:web`, `mcp:<server>`: on or off.
    #[serde(default)]
    pub providers: BTreeMap<String, bool>,
    /// A tool's name: `false` switches it off under a provider that is on.
    #[serde(default)]
    pub tools: BTreeMap<String, bool>,
}

impl ToolGrant {
    /// Whether the grant switches the built-in provider on (not named: off).
    pub fn provider_allowed(&self, provider: &str) -> bool {
        self.providers.get(provider).copied().unwrap_or(false)
    }

    /// Whether it has `tool` of the built-in provider: the provider is on, and
    /// the tool is not switched off.
    pub fn tool_allowed(&self, provider: &str, tool: &str) -> bool {
        self.provider_allowed(provider) && self.tools.get(tool).copied().unwrap_or(true)
    }

    /// What is wrong with the grant as `field` (`tools`, a short token's
    /// `narrow.tools`) holds it: a provider that names nothing, a tool's name that
    /// is no name.
    pub fn problems(&self, field: &str) -> Vec<String> {
        let mut problems = Vec::new();
        for provider in self.providers.keys().filter(|provider| !is_provider_name(provider)) {
            let builtins = ToolProvider::ALL.iter().map(|provider| provider.key()).collect::<Vec<_>>().join(", ");
            problems.push(format!("{field}.providers: {provider:?} is neither one of {builtins} nor mcp:<server>"));
        }
        for tool in self.tools.keys().filter(|tool| !is_name(tool)) {
            problems.push(format!("{field}.tools: {tool:?} is not a name"));
        }
        problems
    }
}

/// What a step leaves of the built-in tools and the MCP servers (steps 2 and 3):
/// the chat token's `tools` and `mcp_servers`, or what a short token narrowed
/// them to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolAccess {
    #[serde(default)]
    pub tools: ToolGrant,
    /// The MCP servers of the machine (`[harness.mcp_servers]`) it may use.
    #[serde(default)]
    pub mcp_servers: Vec<String>,
}

/// A lower step that asks for what the one above it has not got: the field it
/// asked in (`tools`, `mcp_servers`). A short token's request that does is
/// refused (C5; AI-Router's short tokens answer it `400 narrowing_widens`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Widens(pub &'static str);

impl ToolAccess {
    /// Whether the step has `provider`: a built-in one its grant switches on, or
    /// an MCP server it lists and its grant does not switch off.
    pub fn has_provider(&self, provider: &str) -> bool {
        match provider.strip_prefix(MCP_PREFIX) {
            Some(server) => self.mcp_servers.iter().any(|listed| listed == server) && self.tools.providers.get(provider).copied().unwrap_or(true),
            None => self.tools.provider_allowed(provider),
        }
    }

    /// Whether the step has `tool` of `provider`: the provider, and the tool not
    /// switched off.
    pub fn has_tool(&self, provider: &str, tool: &str) -> bool {
        self.has_provider(provider) && self.tools.tools.get(tool).copied().unwrap_or(true)
    }

    /// This step as a lower one narrows it (step 3): `tools` read as a grant of
    /// its own (a built-in provider it does not name is off), `mcp_servers` the
    /// servers kept (in this step's order, each once). What either leaves out is
    /// not had; what is had is what both have. `None` keeps this step's. `Err` for
    /// a lower step that switches on what this one has not got (a provider, a
    /// server, a tool this one switched off): it is never read as narrower, nor as
    /// wider.
    pub fn narrow(&self, tools: Option<&ToolGrant>, mcp_servers: Option<&[String]>) -> Result<ToolAccess, Widens> {
        let mut out = self.clone();
        if let Some(servers) = mcp_servers {
            if servers.iter().any(|server| !self.mcp_servers.contains(server)) {
                return Err(Widens("mcp_servers"));
            }
            let mut kept: Vec<String> = Vec::new();
            for server in self.mcp_servers.iter().filter(|server| servers.contains(server)) {
                if !kept.contains(server) {
                    kept.push(server.clone());
                }
            }
            out.mcp_servers = kept;
        }
        let Some(lower) = tools else { return Ok(out) };
        let switched_on_without = lower.providers.iter().any(|(provider, on)| *on && !self.has_provider(provider))
            || lower.tools.iter().any(|(tool, on)| *on && self.tools.tools.get(tool) == Some(&false));
        if switched_on_without {
            return Err(Widens("tools"));
        }
        for provider in ToolProvider::ALL {
            let key = provider.key();
            out.tools.providers.insert(key.to_string(), self.tools.provider_allowed(key) && lower.provider_allowed(key));
        }
        for (key, on) in &lower.providers {
            if key.starts_with(MCP_PREFIX) && !on {
                out.tools.providers.insert(key.clone(), false);
            }
        }
        for (tool, on) in &lower.tools {
            if !on {
                out.tools.tools.insert(tool.clone(), false);
            }
        }
        Ok(out)
    }
}

fn is_provider_key(entry: &str) -> bool {
    entry.starts_with("builtin:") || entry.starts_with(MCP_PREFIX)
}

/// Which server of the machine an MCP tool's public name
/// (`mcp__<server>__<tool>`) is a tool of. The name's server part is a safe
/// form of the server's configured name, and two configured names can have the
/// same one (`メール` and `server` are both `server`; a server that does not own
/// its plain names has a suffix on its tools' names), so the name is not read
/// as its server part: the machine's MCP host answers from the table of names
/// its servers' lists made (`McpHost::tool_of` of the harness).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpToolOf {
    /// A tool of this server (the name its configuration gives it).
    Server(String),
    /// A name more than one server of the machine could have, which no list
    /// has decided: it is not turned on.
    Undecided,
    /// A name no server of the machine has: the request is refused for it.
    Unknown,
}

/// How the server reads the public names of the MCP tools a request names
/// ([`McpToolOf`]). The chat server asks its MCP host for each name before the
/// turn starts and hands the answers over as a table; a name it did not ask
/// about is unknown.
pub trait McpToolNames {
    fn server_of(&self, tool: &str) -> McpToolOf;
}

impl McpToolNames for HashMap<String, McpToolOf> {
    fn server_of(&self, tool: &str) -> McpToolOf {
        self.get(tool).cloned().unwrap_or(McpToolOf::Unknown)
    }
}

/// One turn's tools (step 4): what the steps above left (`access`), cut to what
/// the request names (`builtin`), as the loop reads them ([`ToolPolicy`]).
pub struct TurnTools<'a> {
    /// What the token's step left, or a short token's narrowing of it.
    pub access: &'a ToolAccess,
    /// The request's `builtin`: the providers and the tool names it uses. `None`:
    /// all that `access` has; empty: none.
    pub builtin: Option<&'a [String]>,
    /// The MCP servers the machine has, by the names its configuration gives them.
    pub servers: &'a [String],
    /// The built-in tools the server knows, each with its provider: the
    /// harness's table and the server's own tools.
    pub known: &'a [(&'static str, ToolProvider)],
    /// Which server each MCP tool `builtin` names alone is a tool of.
    pub mcp_tools: &'a dyn McpToolNames,
}

/// What a tool's name that `builtin` names alone is.
enum NamedTool {
    /// A tool of this provider.
    Of(String),
    /// An MCP tool of no one server ([`McpToolOf::Undecided`]): known, never on.
    Undecided,
    Unknown,
}

impl TurnTools<'_> {
    /// The provider of a tool `builtin` names alone: a built-in's, or the MCP
    /// server whose tool it is, as the machine reads the name.
    fn named_tool(&self, name: &str) -> NamedTool {
        if let Some((_, provider)) = self.known.iter().find(|(known, _)| *known == name) {
            return NamedTool::Of(provider.key().to_string());
        }
        if !name.starts_with("mcp__") {
            return NamedTool::Unknown;
        }
        match self.mcp_tools.server_of(name) {
            McpToolOf::Server(server) => NamedTool::Of(mcp_provider(&server)),
            McpToolOf::Undecided => NamedTool::Undecided,
            McpToolOf::Unknown => NamedTool::Unknown,
        }
    }

    /// The loop's policy of the turn. Every provider the machine has is named:
    /// on when `access` has it and `builtin` names it (or names nothing). A tool
    /// `access` switched off stays off; a tool `builtin` names alone is on when
    /// `access` has it (an MCP tool: the server whose tool the machine says it
    /// is), and the other tools of its provider stay off unless the provider is
    /// named too.
    pub fn policy(&self) -> ToolPolicy {
        let named: Option<HashSet<&str>> = self.builtin.map(|list| list.iter().map(|entry| entry.trim()).collect());
        let narrowed_in = |provider: &str| named.as_ref().is_none_or(|named| named.contains(provider));
        let mut out = ToolPolicy::default();
        let keys = ToolProvider::ALL.iter().map(|provider| provider.key().to_string()).chain(self.servers.iter().map(|server| mcp_provider(server)));
        for key in keys {
            let on = self.access.has_provider(&key) && narrowed_in(&key);
            out.providers.insert(key, on);
        }
        for (tool, on) in &self.access.tools.tools {
            if !on {
                out.tools.insert(tool.clone(), false);
            }
        }
        for entry in named.iter().flatten().filter(|entry| !is_provider_key(entry)) {
            let NamedTool::Of(provider) = self.named_tool(entry) else { continue };
            if self.access.has_tool(&provider, entry) {
                out.tools.insert((*entry).to_string(), true);
            }
        }
        out
    }

    /// What `builtin` names that is neither a provider the server has words for
    /// nor a tool it knows (an MCP tool is known when a server of the machine may
    /// have it): the request is refused for them (`invalid_builtin`), not read
    /// as something narrower.
    pub fn unknown_entries(&self) -> Vec<String> {
        let Some(list) = self.builtin else { return Vec::new() };
        list.iter()
            .map(|entry| entry.trim())
            .filter(|entry| if is_provider_key(entry) { !is_provider_name(entry) } else { matches!(self.named_tool(entry), NamedTool::Unknown) })
            .map(str::to_string)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(providers: &[(&str, bool)], tools: &[(&str, bool)]) -> ToolPolicy {
        let map = |pairs: &[(&str, bool)]| pairs.iter().map(|(name, on)| (name.to_string(), *on)).collect();
        ToolPolicy { providers: map(providers), tools: map(tools) }
    }

    fn access(text: &str) -> ToolAccess {
        serde_json::from_str(text).unwrap()
    }

    /// The tools of the tests' server, with their providers.
    const KNOWN: &[(&str, ToolProvider)] = &[
        ("web_search", ToolProvider::Web),
        ("http_request", ToolProvider::Web),
        ("run_code", ToolProvider::Code),
        ("todo_write", ToolProvider::Agent),
        ("ask_user", ToolProvider::Agent),
        ("media_transcript", ToolProvider::Media),
    ];

    /// The MCP host of the tests' machine: `docs` has `find` and `write`.
    struct DocsTools;

    impl McpToolNames for DocsTools {
        fn server_of(&self, tool: &str) -> McpToolOf {
            match tool {
                "mcp__docs__find" | "mcp__docs__write" => McpToolOf::Server("docs".to_string()),
                _ => McpToolOf::Unknown,
            }
        }
    }

    fn turn<'a>(access: &'a ToolAccess, builtin: Option<&'a [String]>, servers: &'a [String]) -> TurnTools<'a> {
        TurnTools { access, builtin, servers, known: KNOWN, mcp_tools: &DocsTools }
    }

    /// G10: the chat's providers are its own tools'; an app's files and photos
    /// are the app's (its tools are the caller's), and are no provider.
    #[test]
    fn the_providers_are_the_chats_tools_and_no_apps() {
        for provider in ToolProvider::ALL {
            assert_eq!(ToolProvider::from_key(provider.key()), Some(provider));
            assert!(is_provider_name(provider.key()));
        }
        let keys: Vec<&str> = ToolProvider::ALL.iter().map(|provider| provider.key()).collect();
        assert_eq!(keys, ["builtin:media", "builtin:web", "builtin:generate", "builtin:code", "builtin:agent"]);
        for gone in ["builtin:files", "builtin:photos", "builtin:", "web", "mcp:", "mcp: ", "mcp:a\nb"] {
            assert!(!is_provider_name(gone), "{gone:?}");
        }
        assert!(is_provider_name(&mcp_provider("docs")));
        assert!(!is_provider_name(&mcp_provider(&"x".repeat(MAX_NAME_CHARS + 1))));
    }

    /// The loop's policy: nothing named is on; a provider off takes its tools; a
    /// tool's own word beats the provider's in both directions; an MCP server is a
    /// provider of its own.
    #[test]
    fn the_tools_word_beats_its_providers() {
        let web = ToolProvider::Web.key();
        assert!(ToolPolicy::default().allows(web, "web_search"));
        let off = policy(&[(web, false)], &[]);
        assert!(!off.allows(web, "web_search") && !off.allows(web, "http_request"));
        assert!(off.allows(ToolProvider::Code.key(), "run_code"), "another provider is untouched");
        let one_kept = policy(&[(web, false)], &[("web_search", true)]);
        assert!(one_kept.allows(web, "web_search") && !one_kept.allows(web, "http_request"));
        let one_out = policy(&[(web, true)], &[("http_request", false)]);
        assert!(one_out.allows(web, "web_search") && !one_out.allows(web, "http_request"));
        let mail = policy(&[(&mcp_provider("mail"), false)], &[("mcp__mail__list", true)]);
        assert!(mail.allows(&mcp_provider("mail"), "mcp__mail__list") && !mail.allows(&mcp_provider("mail"), "mcp__mail__send"));
        assert!(mail.allows(&mcp_provider("calendar"), "mcp__calendar__list"));
    }

    /// A grant and an access read from JSON as a token's policy writes them: a
    /// misspelled field is not read as an empty one, and a provider that names
    /// nothing is a problem of the grant.
    #[test]
    fn a_grant_reads_from_json_and_says_what_is_wrong() {
        let read: ToolAccess = access(r#"{"tools": {"providers": {"builtin:web": true}, "tools": {"http_request": false}}, "mcp_servers": ["docs"]}"#);
        assert!(read.has_tool("builtin:web", "web_search") && !read.has_tool("builtin:web", "http_request"));
        assert!(read.has_provider("mcp:docs") && !read.has_provider("mcp:other"), "a server it lists, and one it does not");
        assert!(!read.has_provider("builtin:code"), "a built-in provider it does not name");
        assert_eq!(serde_json::from_str::<ToolAccess>("{}").unwrap(), ToolAccess::default());
        assert!(serde_json::from_str::<ToolGrant>(r#"{"provider": {}}"#).is_err(), "a misspelled field");
        assert!(serde_json::from_str::<ToolPolicy>(r#"{"provider": {}}"#).is_err());
        let wrong: ToolGrant = serde_json::from_str(r#"{"providers": {"builtin:files": true, "web": true, "mcp:": true, "mcp:docs": false, "builtin:web": true}, "tools": {"": false, "run_code": false}}"#).unwrap();
        let problems = wrong.problems("tools").join("; ");
        for part in ["\"builtin:files\"", "\"web\"", "\"mcp:\"", "tools.tools: \"\""] {
            assert!(problems.contains(part), "{part} missing from: {problems}");
        }
        assert_eq!(wrong.problems("tools").len(), 4);
        assert!(ToolGrant::default().problems("tools").is_empty());
    }

    /// Step 2: a provider the token does not name is off for the loop too, which
    /// would otherwise read "not named" as on: a token just made has no built-in
    /// tool and no MCP server of the machine.
    #[test]
    fn what_the_token_does_not_name_is_off() {
        let token = access(r#"{"tools": {"providers": {"builtin:web": true}, "tools": {"http_request": false}}, "mcp_servers": ["docs"]}"#);
        let servers = ["docs".to_string(), "other".to_string()];
        let cut = turn(&token, None, &servers).policy();
        assert!(cut.allows("builtin:web", "web_search"));
        assert!(!cut.allows("builtin:web", "http_request"), "a tool the token switched off");
        assert!(!cut.allows("builtin:code", "run_code"));
        assert!(cut.allows("mcp:docs", "mcp__docs__find"), "a server the token lists");
        assert!(!cut.allows("mcp:other", "mcp__other__x"), "a server of the machine the token does not list");
        let fresh = turn(&ToolAccess::default(), None, &servers).policy();
        for provider in ToolProvider::ALL {
            assert!(!fresh.providers[provider.key()], "{} is on for a token just made", provider.key());
        }
        assert!(!fresh.providers["mcp:docs"] && !fresh.providers["mcp:other"]);
        // Naming everything does not give a token just made anything.
        let everything: Vec<String> = ToolProvider::ALL.iter().map(|provider| provider.key().to_string()).chain(["mcp:docs".to_string(), "run_code".to_string(), "mcp__docs__find".to_string()]).collect();
        let asked = turn(&ToolAccess::default(), Some(&everything), &servers).policy();
        assert!(asked.providers.values().all(|on| !on) && asked.tools.is_empty(), "{asked:?}");
    }

    /// Step 4 only narrows: a provider the request names that the token does not
    /// have stays off, a tool it names alone is on only under the token's
    /// providers and takes the rest of its provider out, and an empty list is none.
    #[test]
    fn a_request_narrows_and_never_widens() {
        let token = access(r#"{"tools": {"providers": {"builtin:web": true, "builtin:agent": true}, "tools": {"http_request": false}}, "mcp_servers": ["docs"]}"#);
        let servers = ["docs".to_string()];
        let only_agent = vec!["builtin:agent".to_string(), "builtin:code".to_string()];
        let cut = turn(&token, Some(&only_agent), &servers).policy();
        assert!(cut.allows("builtin:agent", "todo_write"));
        assert!(!cut.allows("builtin:web", "web_search"), "narrowed out");
        assert!(!cut.allows("builtin:code", "run_code"), "the token has not got it");
        assert!(!cut.allows("mcp:docs", "mcp__docs__find"));

        let one_tool = vec!["web_search".to_string(), "run_code".to_string(), "http_request".to_string(), "mcp__docs__find".to_string()];
        let cut = turn(&token, Some(&one_tool), &servers).policy();
        assert!(cut.allows("builtin:web", "web_search"), "a tool named alone, under a provider of the token's");
        assert!(!cut.allows("builtin:web", "yt_dlp_info"), "the rest of its provider is not offered");
        assert!(!cut.allows("builtin:web", "http_request"), "a tool the token switched off, named alone");
        assert!(!cut.allows("builtin:code", "run_code"), "the token has not got its provider");
        assert!(cut.allows("mcp:docs", "mcp__docs__find") && !cut.allows("mcp:docs", "mcp__docs__write"), "an MCP tool named alone");

        let none: Vec<String> = Vec::new();
        let cut = turn(&token, Some(&none), &servers).policy();
        assert!(!cut.allows("builtin:web", "web_search") && !cut.allows("builtin:agent", "todo_write") && !cut.allows("mcp:docs", "mcp__docs__find"), "an empty list is none");
    }

    /// An entry of `builtin` the server has no word for is found (and the turn
    /// refused): a provider that is not one, an app's (G10), a tool nobody
    /// has; an MCP server's provider and tool are known by their form.
    #[test]
    fn entries_nobody_has_are_found() {
        let list: Vec<String> = ["builtin:web", "builtin:nothing", "builtin:files", "builtin:photos", "web_search", "no_such_tool", "mcp__docs__find", "mcp:docs", "mcp:", "mcp____x", "mcp__docs__", " media_transcript "].iter().map(|entry| entry.to_string()).collect();
        let unknown = turn(&ToolAccess::default(), Some(&list), &[]).unknown_entries();
        assert_eq!(unknown, ["builtin:nothing", "builtin:files", "builtin:photos", "no_such_tool", "mcp:", "mcp____x", "mcp__docs__"]);
        assert!(turn(&ToolAccess::default(), None, &[]).unknown_entries().is_empty());
    }

    /// An MCP tool named alone is its server's as the machine reads the name, not
    /// as its server part reads: two configured servers whose names read the
    /// same (`server` and `メール` are both `server`) lend each other none of
    /// their tools, a server whose name is not its safe form (`My Docs`) is found,
    /// a name of no one server is not on, and a name nobody has is refused.
    #[test]
    fn an_mcp_tool_named_alone_is_its_servers_as_the_machine_reads_the_name() {
        let token = access(r#"{"mcp_servers": ["server", "My Docs"]}"#);
        let servers = ["server".to_string(), "メール".to_string(), "My Docs".to_string()];
        let names: HashMap<String, McpToolOf> = [
            ("mcp__server__send", McpToolOf::Server("server".to_string())),
            ("mcp__server__send__a1b2c3d4", McpToolOf::Server("メール".to_string())),
            ("mcp__My_Docs__find", McpToolOf::Server("My Docs".to_string())),
            ("mcp__server__other", McpToolOf::Undecided),
        ]
        .into_iter()
        .map(|(name, of)| (name.to_string(), of))
        .collect();
        let builtin: Vec<String> = ["mcp__server__send", "mcp__server__send__a1b2c3d4", "mcp__My_Docs__find", "mcp__server__other"].map(String::from).to_vec();
        let turn = TurnTools { access: &token, builtin: Some(&builtin), servers: &servers, known: KNOWN, mcp_tools: &names };
        assert!(turn.unknown_entries().is_empty());
        let cut = turn.policy();
        assert!(cut.allows("mcp:server", "mcp__server__send"));
        assert!(!cut.allows("mcp:メール", "mcp__server__send__a1b2c3d4"), "a server the token does not list, though its tools' names read as one it does");
        assert!(cut.allows("mcp:My Docs", "mcp__My_Docs__find") && !cut.allows("mcp:My Docs", "mcp__My_Docs__write"), "a server whose name is not its safe form, its tool alone");
        assert!(!cut.allows("mcp:server", "mcp__server__other") && !cut.allows("mcp:メール", "mcp__server__other"), "a name of no one server");
        let nobody = vec!["mcp__nobody__x".to_string()];
        assert_eq!(TurnTools { builtin: Some(&nobody), ..turn }.unknown_entries(), nobody);
    }

    /// Step 3 narrows the token's step: what it keeps is what both have, and what
    /// it does not name of the built-in providers is not kept.
    #[test]
    fn a_short_token_keeps_what_both_have() {
        let token = access(r#"{"tools": {"providers": {"builtin:web": true, "builtin:agent": true, "builtin:code": true}, "tools": {"http_request": false}}, "mcp_servers": ["docs", "mail"]}"#);
        let lower: ToolGrant = serde_json::from_str(r#"{"providers": {"builtin:web": true, "builtin:code": false, "mcp:mail": false}, "tools": {"web_search": false}}"#).unwrap();
        let narrowed = token.narrow(Some(&lower), Some(&["docs".to_string(), "mail".to_string()])).unwrap();
        assert!(narrowed.has_provider("builtin:web"));
        assert!(!narrowed.has_provider("builtin:agent"), "a built-in provider the narrowing does not name");
        assert!(!narrowed.has_provider("builtin:code"));
        assert!(!narrowed.has_tool("builtin:web", "web_search") && !narrowed.has_tool("builtin:web", "http_request"), "the tools either switched off");
        assert!(narrowed.has_provider("mcp:docs") && !narrowed.has_provider("mcp:mail"));

        let fewer = token.narrow(None, Some(&["mail".to_string()])).unwrap();
        assert!(!fewer.has_provider("mcp:docs") && fewer.has_provider("mcp:mail"));
        assert!(fewer.has_provider("builtin:agent"), "the tools are the token's when the narrowing says nothing of them");
        let asked = ["mail".to_string(), "docs".to_string(), "mail".to_string()];
        assert_eq!(token.narrow(None, Some(&asked)).unwrap().mcp_servers, ["docs", "mail"], "in the token's order, each once");
        assert_eq!(token.narrow(None, None).unwrap(), token);
        let nothing = token.narrow(Some(&ToolGrant::default()), Some(&[])).unwrap();
        let cut = turn(&nothing, None, &["docs".to_string()]).policy();
        assert!(cut.providers.values().all(|on| !on), "{cut:?}");
    }

    /// Step 3 never widens: a narrowing that switches on what the token has not
    /// got is refused, by the field it asked in, not read as narrower.
    #[test]
    fn a_short_token_asks_for_no_more_than_the_token_has() {
        let token = access(r#"{"tools": {"providers": {"builtin:web": true, "mcp:mail": false}, "tools": {"http_request": false}}, "mcp_servers": ["docs", "mail"]}"#);
        let grant = |text: &str| serde_json::from_str::<ToolGrant>(text).unwrap();
        assert_eq!(token.narrow(Some(&grant(r#"{"providers": {"builtin:code": true}}"#)), None), Err(Widens("tools")));
        assert_eq!(token.narrow(Some(&grant(r#"{"providers": {"mcp:mail": true}}"#)), None), Err(Widens("tools")), "a server the token switched off");
        assert_eq!(token.narrow(Some(&grant(r#"{"providers": {"mcp:other": true}}"#)), None), Err(Widens("tools")), "a server the token does not list");
        assert_eq!(token.narrow(Some(&grant(r#"{"providers": {"builtin:web": true}, "tools": {"http_request": true}}"#)), None), Err(Widens("tools")), "a tool the token switched off");
        assert_eq!(token.narrow(None, Some(&["other".to_string()])), Err(Widens("mcp_servers")));
        // Switching off what the token has not got asks for nothing.
        assert!(token.narrow(Some(&grant(r#"{"providers": {"builtin:web": true, "builtin:code": false}, "tools": {"run_code": false}}"#)), None).is_ok());
        // Narrowed twice, the second from the first, it only gets narrower.
        let once = token.narrow(Some(&grant(r#"{"providers": {"builtin:web": true}}"#)), Some(&["docs".to_string()])).unwrap();
        assert_eq!(once.narrow(None, Some(&["mail".to_string()])), Err(Widens("mcp_servers")));
    }
}
