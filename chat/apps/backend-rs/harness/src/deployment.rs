//! What the machine the harness runs on decides for it: the web search, the
//! external MCP servers, the sandbox for the model's code, the step limits and
//! the like (ai-router-2026-11-01.md section 7).
//!
//! The harness reads no environment variable. The program that runs it answers
//! this trait: the chat server from its configuration file (the `[harness]`
//! table of its TOML, `HarnessConfig::deployment`, as a [`FixedDeployment`]),
//! and a test from a [`FixedDeployment`] of its own. What AI-Router offers the
//! turn (its search, its services) is not the machine's and not here: the chat
//! server reads it from AI-Router's `GET /v1/capabilities` for the turn's token
//! (`Reachability::router_service`). A guard (`guards`) keeps the harness's
//! sources from reading the environment again.

use super::*;
use crate::code_sandbox::{SandboxLimits, DEFAULT_SOCKET};
use std::path::PathBuf;

/// How the chat reaches its web search: whether the operator lets it be offered
/// at all, the machine's own SearXNG (when it has one), how the requests
/// introduce themselves and how long they take.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchConfig {
    /// The operator's switch (`[harness] web_search`): off, there is no web
    /// search, whichever way it would go (the machine's SearXNG or AI-Router's
    /// search). Step 1 of section 3 of chat-product-split-2026-11-07.md.
    pub enabled: bool,
    /// The machine's own SearXNG (`[harness] searxng_url`); empty when it has none,
    /// and the search goes through AI-Router's when AI-Router says so.
    pub url: String,
    pub user_agent: String,
    pub timeout: Duration,
}

impl SearchConfig {
    /// Whether the search asks the machine's own SearXNG: switched on, and named.
    pub fn asks_searxng(&self) -> bool {
        self.enabled && !self.url.trim().is_empty()
    }
}

impl Default for SearchConfig {
    /// Off: a web search is there when the deployment turns it on.
    fn default() -> Self {
        Self { enabled: false, url: String::new(), user_agent: "ai-chat-search/1".to_string(), timeout: Duration::from_secs(20) }
    }
}

/// What the trace file is: whether it is written, how much of the text goes in,
/// where, and how big it grows before it is rotated.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceSettings {
    pub enabled: bool,
    pub include_text: bool,
    pub preview_chars: usize,
    pub path: PathBuf,
    /// Rotate once the file would pass this; `0` does not rotate.
    pub max_bytes: u64,
}

impl Default for TraceSettings {
    /// Off: the trace writes every chat event.
    fn default() -> Self {
        Self { enabled: false, include_text: false, preview_chars: 240, path: std::env::temp_dir().join("ai-chat-trace.log"), max_bytes: 16 * 1024 * 1024 }
    }
}

/// How the sandbox of the model's code is run, as the deployment gives it.
#[derive(Debug, Clone)]
pub struct SandboxSettings {
    pub limits: SandboxLimits,
    /// How many runs at once, in all and for one user.
    pub concurrent: usize,
    pub concurrent_per_user: usize,
    /// How many runs at once for the users of one group (an app's token: `OwnHosts::sandbox_group`).
    pub concurrent_per_group: usize,
    /// Whether what the code made may be saved into the user's storage.
    pub save_enabled: bool,
}

impl Default for SandboxSettings {
    fn default() -> Self {
        Self {
            limits: SandboxLimits {
                broker: PathBuf::from(DEFAULT_SOCKET),
                timeout: Duration::from_secs(30),
                memory_mb: 1024,
                cpus: "1.0".to_string(),
                pids: 128,
                tmpfs_mb: 64,
                workspace_mb: 128,
                max_output_files: 8,
                max_output_bytes: 8 * 1024 * 1024,
                max_input_bytes: 32 * 1024 * 1024,
            },
            concurrent: 2,
            concurrent_per_user: 1,
            concurrent_per_group: 2,
            save_enabled: false,
        }
    }
}

/// What the app that runs the harness says of the machine. Each answer is asked
/// when it is wanted, so an app whose settings change while it runs is seen to.
pub trait Deployment: Send + Sync {
    fn search(&self) -> SearchConfig;
    fn mcp_enabled(&self) -> bool;
    /// The MCP servers, in the shape of an MCP client's own file
    /// (`{"mcpServers": {name: {...}}}`).
    fn mcp_servers(&self) -> Value;
    /// The roots the servers are told of: `{"uri", "name"}`.
    fn mcp_roots(&self) -> Vec<Value>;
    /// How long a connection nobody uses is kept.
    fn mcp_idle(&self) -> Duration;
    /// How long a request to a server may take.
    fn mcp_timeout(&self) -> Duration;
    /// How long a list of a server's tools is kept before it is asked again.
    fn mcp_cache_ttl(&self) -> Duration;
    /// The steps of a turn; `0` is no limit.
    fn agent_max_steps(&self) -> usize;
    /// The steps of a sub-agent.
    fn subagent_max_steps(&self) -> usize;
    fn sandbox(&self) -> SandboxSettings;
    /// Whether a picture a tool made is shown to the model as it is, and the
    /// largest that is.
    fn direct_image_input(&self) -> bool;
    fn direct_image_max_bytes(&self) -> usize;
    fn trace(&self) -> TraceSettings;
    /// How long a card waits for a click.
    fn pending_ttl(&self) -> Duration;
    /// The names of the variables of the app's own environment: a stdio MCP
    /// server is started with them taken out of its own (a server of this
    /// machine must not find the app's keys by name).
    fn environment_names(&self) -> Vec<String>;
    /// Directories of this machine a stdio MCP server does not see (covered by an
    /// empty tmpfs in its mount namespace): the storage of another program that
    /// lives here. None by default.
    fn hidden_places(&self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }
}

/// A deployment of fixed answers: what a test runs with, and what the chat
/// server builds from its configuration file.
#[derive(Debug, Clone)]
pub struct FixedDeployment {
    pub search: SearchConfig,
    pub mcp_enabled: bool,
    pub mcp_servers: Value,
    pub mcp_roots: Vec<Value>,
    pub mcp_idle: Duration,
    pub mcp_timeout: Duration,
    pub mcp_cache_ttl: Duration,
    pub agent_max_steps: usize,
    pub subagent_max_steps: usize,
    pub sandbox: SandboxSettings,
    pub direct_image_input: bool,
    pub direct_image_max_bytes: usize,
    pub trace: TraceSettings,
    pub pending_ttl: Duration,
    pub environment_names: Vec<String>,
    pub hidden_places: Vec<std::path::PathBuf>,
}

impl Default for FixedDeployment {
    fn default() -> Self {
        Self {
            search: SearchConfig::default(),
            mcp_enabled: false,
            mcp_servers: json!({}),
            mcp_roots: Vec::new(),
            mcp_idle: Duration::from_secs(300),
            mcp_timeout: Duration::from_secs(20),
            mcp_cache_ttl: Duration::from_secs(60),
            agent_max_steps: DEFAULT_AGENT_MAX_STEPS,
            subagent_max_steps: DEFAULT_SUBAGENT_MAX_STEPS,
            sandbox: SandboxSettings::default(),
            direct_image_input: true,
            direct_image_max_bytes: 20 * 1024 * 1024,
            trace: TraceSettings::default(),
            pending_ttl: Duration::from_secs(6 * 60 * 60),
            environment_names: Vec::new(),
            hidden_places: Vec::new(),
        }
    }
}

impl Deployment for FixedDeployment {
    fn search(&self) -> SearchConfig {
        self.search.clone()
    }
    fn mcp_enabled(&self) -> bool {
        self.mcp_enabled
    }
    fn mcp_servers(&self) -> Value {
        self.mcp_servers.clone()
    }
    fn mcp_roots(&self) -> Vec<Value> {
        self.mcp_roots.clone()
    }
    fn mcp_idle(&self) -> Duration {
        self.mcp_idle
    }
    fn mcp_timeout(&self) -> Duration {
        self.mcp_timeout
    }
    fn mcp_cache_ttl(&self) -> Duration {
        self.mcp_cache_ttl
    }
    fn agent_max_steps(&self) -> usize {
        self.agent_max_steps
    }
    fn subagent_max_steps(&self) -> usize {
        self.subagent_max_steps
    }
    fn sandbox(&self) -> SandboxSettings {
        self.sandbox.clone()
    }
    fn direct_image_input(&self) -> bool {
        self.direct_image_input
    }
    fn direct_image_max_bytes(&self) -> usize {
        self.direct_image_max_bytes
    }
    fn trace(&self) -> TraceSettings {
        self.trace.clone()
    }
    fn pending_ttl(&self) -> Duration {
        self.pending_ttl
    }
    fn environment_names(&self) -> Vec<String> {
        self.environment_names.clone()
    }
    fn hidden_places(&self) -> Vec<std::path::PathBuf> {
        self.hidden_places.clone()
    }
}
