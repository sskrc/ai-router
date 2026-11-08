//! The configuration file: what belongs to the machine and not to the table of
//! tokens (which the database holds, so the admin CLI changes it while the
//! server runs).
//!
//! ```toml
//! [server]
//! listen     = "127.0.0.1:8710"
//! data_dir   = "/var/lib/ai-chat"        # optional: this is the default
//! hide_paths = ["/var/lib/an-app", "/mnt"]   # optional: what else the converters and the MCP servers do not see
//!
//! # The AI-Router (optional): the connection of the kind `ai_router` calls it, and
//! # the AI-Router token it calls with is the chat token's (`ai_chat token create
//! # --router-token`).
//! [router]
//! url = "http://127.0.0.1:8700"
//! poll_seconds  = 15             # how often a round asks AI-Router what each bound AI-Router token may use
//! stale_seconds = 45             # what was heard is believed this long; then AI-Router is not known again
//!
//! # Where a turn's model is called (chat-product-split-2026-11-07.md section 2). A
//! # token uses only the connections its policy names (`connections`): a token just
//! # made calls no model. A turn's `model` is looked for in the token's connections,
//! # in the order the policy names them.
//! [[connections]]
//! name = "router"
//! kind = "ai_router"           # AI-Router's compatible API in Anthropic's form: its rows and bundles
//! # confirm_reads = true       # the default: AI-Router may hand a call to a row on another machine
//!
//! # An external API the server calls itself. What a turn holds leaves for it, so a
//! # token has it only when its policy names it.
//! [[connections]]
//! name = "cloud"
//! kind = "anthropic"           # or "openai" (an OpenAI-compatible API)
//! url = "https://api.anthropic.com"
//! api_key_file = "/etc/ai-chat/keys/cloud"   # read at the start; not readable by others
//! # confirm_reads = false      # the default for an external API: the operator chose to send there
//! [[connections.models]]
//! id = "claude"                # what a turn's `model` names
//! model = "claude-sonnet-4-5"  # the API's name of it
//! label = "Claude"             # optional
//! context_length = 200000      # optional: the window, images, thinking and its depths,
//! images = true                # when the API's server does not say
//! thinking = "always"
//! thinking_levels = ["low", "medium", "high"]
//!
//! # The turn API (all optional; the values below are the defaults).
//! [turns]
//! code_sandbox         = false   # `run_code`: the model's Python in a container (needs the sandbox broker on this machine)
//! http_request         = false   # `http_request`: the model's own requests to public sites
//! http_allow_hosts     = ""      # hosts a read may reach unasked after something was read, and a redirect may go to: names, and `*.name` of two labels or more
//! host_call_seconds    = 600     # how long a turn waits for the caller's tool to answer
//! card_ttl_seconds     = 21600   # how long a card waits for a click
//! parallel_reads       = 4       # read tools one reply of the model runs at once (1 to 16)
//! parallel_subagents   = 4       # sub-agents one `task` call runs at once (1 to 8)
//! max_running          = 16      # turns running at once, all tokens together
//! yt_dlp               = false   # `yt_dlp_*`: yt-dlp as a converter of its own, through a proxy of public addresses
//! yt_dlp_program       = "/opt/ai-chat/yt-dlp/bin/yt-dlp"   # default: yt-dlp, then python3 -m yt_dlp
//! media_runs           = 2       # runs of ffmpeg and yt-dlp at once on this machine ...
//! media_runs_per_token = 1       # ... and for one token, whatever end users it names
//!
//! # What the chat's harness reaches (all optional). The server reads no
//! # environment variable for these: they are written here.
//! [harness]
//! # The machine's own SearXNG, for a chat server that does not use AI-Router's
//! # search; none: web_search goes through AI-Router (`POST /v1/search`) when the
//! # AI-Router token bound to the chat token may use `search`.
//! searxng_url         = "http://127.0.0.1:8080"
//! web_search          = true                      # false: no web_search at all, neither the SearXNG of the URL nor AI-Router's
//! searxng_user_agent  = "ai-chat-search/1"
//! searxng_timeout_seconds = 20
//! mcp_idle_seconds    = 300                       # a connection to an MCP server nobody uses is closed after this
//! mcp_roots           = ["/srv/shared"]           # the roots the MCP servers are told of
//! mcp_timeout_seconds = 20                        # a request to an MCP server
//! mcp_cache_seconds   = 60                        # a server's list of tools is kept this long
//! agent_max_steps     = 40                        # steps of a turn (0: no limit)
//! subagent_max_steps  = 12
//! direct_image_input  = true                      # a picture a tool made is shown to the model as it is ...
//! direct_image_max_bytes = 20971520               # ... up to this large
//!
//! [harness.sandbox]                               # run_code, when [turns] code_sandbox is on
//! broker = "/run/ai-chat-sandbox-broker.sock"     # the sandbox broker's socket, which runs the containers
//! timeout_seconds = 30                            # what a run asks of the broker: within its [max]
//! memory_mb = 1024
//! concurrent = 2
//! concurrent_per_token = 1   # runs at once for one token, whatever end users it names
//!
//! [harness.trace]                                 # every event of a turn, for finding faults (off)
//! enabled = false
//! path = "/var/lib/ai-chat/chat-trace.log"
//!
//! # The external MCP servers (a token may use the ones its policy lists). The
//! # shape is a server of `mcpServers` in an MCP client's own file.
//! [harness.mcp_servers.docs]
//! command = "/usr/local/bin/docs-mcp"
//! args    = ["--stdio"]
//!
//! # The chat's files (all optional; the values below are the defaults). How much
//! # a token keeps and for how long is its policy's (`files_bytes`,
//! # `files_ttl_seconds`); these are the machine's limits around them.
//! [files]
//! dir             = "/var/lib/ai-chat/files"  # default: `files` in data_dir
//! total_mb        = 10240   # the whole store: past it a holder's own oldest files go
//! max_file_mb     = 512     # one file
//! files_per_token = 10000   # files one token keeps, all its end users together
//! uploads_per_token = 4     # uploads of one token coming in at once
//! # spool_mb      = 2048    # uploads coming in, all tokens together (default: four of max_file_mb)
//! upload_idle_seconds = 60  # an upload that sends nothing this long is ended
//! sweep_seconds   = 60      # how often what ran out is removed
//! ```
//!
//! A key the file does not know is an error: a misspelt `listen` would
//! otherwise be a server on the wrong address.

use crate::error::{Error, Result};
use ai_contract::thinking::{ThinkingLevel, ThinkingSupport};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the file is looked for when the CLI is not told.
pub const DEFAULT_PATH: &str = "/etc/ai-chat/ai-chat.toml";
/// Where `chat.db` and what the server keeps live when the file does not say.
pub const DEFAULT_DATA_DIR: &str = "/var/lib/ai-chat";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub server: ServerConfig,
    /// The AI-Router a connection of the kind `ai_router` calls.
    #[serde(default)]
    pub router: Option<RouterConfig>,
    /// Where a turn's model is called.
    #[serde(default)]
    pub connections: Vec<ConnectionConfig>,
    #[serde(default)]
    pub turns: TurnsConfig,
    #[serde(default)]
    pub harness: HarnessConfig,
    /// The chat's files (`files`).
    #[serde(default)]
    pub files: FilesConfig,
}

/// The machine's limits of the chat's files (`files::Files`): where they are,
/// how much the store holds in all, one file, a token's count, the uploads
/// coming in, and how often what ran out goes. What one token keeps and for
/// how long is its policy's (`files_bytes`, `files_ttl_seconds`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilesConfig {
    /// The store's directory; none: `files` in `[server] data_dir` (set when the
    /// file is read, so it is never none after `Config::parse`).
    #[serde(default)]
    pub dir: Option<PathBuf>,
    /// What the whole store may hold, in MiB: past it a holder's own oldest files go.
    #[serde(default = "FilesConfig::default_total_mb")]
    pub total_mb: u64,
    /// The largest file, in MiB.
    #[serde(default = "FilesConfig::default_max_file_mb")]
    pub max_file_mb: u64,
    /// How many files one token keeps, all its end users together: a content is
    /// counted once for each holder, so a count is what keeps the rows of one
    /// content from piling up.
    #[serde(default = "FilesConfig::default_files_per_token")]
    pub files_per_token: u64,
    /// How many files one token may be sending at once.
    #[serde(default = "FilesConfig::default_uploads_per_token")]
    pub uploads_per_token: usize,
    /// The room, in all, for the files coming in and not yet kept: the temporary
    /// directory is no larger than this for them, however many callers send.
    /// Default: four files of the largest size. One token's uploads coming in hold
    /// no more than its own room (`files_bytes`).
    #[serde(default)]
    pub spool_mb: Option<u64>,
    /// How long an upload may send nothing before it is ended: one that stops
    /// short gives back its place and its room.
    #[serde(default = "FilesConfig::default_upload_idle_seconds")]
    pub upload_idle_seconds: u64,
    /// How often what ran out is removed.
    #[serde(default = "FilesConfig::default_sweep_seconds")]
    pub sweep_seconds: u64,
}

impl FilesConfig {
    fn default_total_mb() -> u64 {
        10 * 1024
    }
    fn default_max_file_mb() -> u64 {
        512
    }
    fn default_files_per_token() -> u64 {
        10_000
    }
    fn default_uploads_per_token() -> usize {
        4
    }
    fn default_sweep_seconds() -> u64 {
        60
    }
    fn default_upload_idle_seconds() -> u64 {
        60
    }

    pub fn upload_idle(&self) -> Duration {
        Duration::from_secs(self.upload_idle_seconds.max(1))
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_mb.saturating_mul(1 << 20)
    }

    pub fn max_file_bytes(&self) -> u64 {
        self.max_file_mb.saturating_mul(1 << 20)
    }

    pub fn spool_bytes(&self) -> u64 {
        match self.spool_mb {
            Some(mb) => mb.saturating_mul(1 << 20),
            None => self.max_file_bytes().saturating_mul(4),
        }
    }

    /// The store's directory (`dir`, which `Config::parse` fills).
    pub fn place(&self) -> PathBuf {
        self.dir.clone().unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR).join("files"))
    }

    pub fn sweep_every(&self) -> Duration {
        Duration::from_secs(self.sweep_seconds.max(1))
    }
}

impl Default for FilesConfig {
    fn default() -> Self {
        toml::from_str("").expect("every key has a default")
    }
}

/// Where the server listens and keeps what it keeps.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    /// The address the server listens on. Written out and never defaulted:
    /// which interfaces take it is the operator's decision.
    pub listen: SocketAddr,
    /// Where `chat.db` and what the server keeps live; an absolute path.
    #[serde(default = "ServerConfig::default_data_dir")]
    pub data_dir: PathBuf,
    /// Directories (absolute) the converters and the stdio MCP servers do not
    /// see, besides `data_dir`: the data of an app that lives on the same
    /// machine, which this server knows nothing of.
    #[serde(default)]
    pub hide_paths: Vec<PathBuf>,
}

impl ServerConfig {
    fn default_data_dir() -> PathBuf {
        PathBuf::from(DEFAULT_DATA_DIR)
    }
}

/// The AI-Router the turns call (section 2 of chat-product-split-2026-11-07.md).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouterConfig {
    /// AI-Router's base URL (`http://127.0.0.1:8700`), without `/v1`.
    pub url: String,
    /// How often the round asks AI-Router what each bound AI-Router token may use
    /// (`liveness`): a turn and `/v1/capabilities` read what it heard.
    #[serde(default = "RouterConfig::default_poll_seconds")]
    pub poll_seconds: u64,
    /// How long what the round heard is believed: past it, unheard since, AI-Router
    /// is not known again, and its models and the tools of its services are not
    /// offered. More than `poll_seconds`.
    #[serde(default = "RouterConfig::default_stale_seconds")]
    pub stale_seconds: u64,
}

impl RouterConfig {
    /// AI-Router's own round (`liveness::INTERVAL` of its router). A machine
    /// without `[router]` asks its external APIs this often.
    pub const DEFAULT_POLL_SECONDS: u64 = 15;
    /// Three rounds: one that is not answered does not take the tools away.
    pub const DEFAULT_STALE_SECONDS: u64 = 45;

    fn default_poll_seconds() -> u64 {
        Self::DEFAULT_POLL_SECONDS
    }
    fn default_stale_seconds() -> u64 {
        Self::DEFAULT_STALE_SECONDS
    }

    pub fn poll(&self) -> Duration {
        Duration::from_secs(self.poll_seconds)
    }

    pub fn stale(&self) -> Duration {
        Duration::from_secs(self.stale_seconds)
    }
}

/// What kind of thing a connection reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    /// AI-Router (`[router]`), its compatible API in Anthropic's form with the
    /// extension headers, with the AI-Router token bound to the chat token.
    AiRouter,
    /// An OpenAI-compatible API the server calls itself.
    Openai,
    /// Anthropic's Messages API, called by the server itself.
    Anthropic,
}

/// One connection (`[[connections]]`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionConfig {
    /// What a token's policy names it by (`connections`).
    pub name: String,
    pub kind: ConnectionKind,
    /// An external API's base URL (an OpenAI-compatible one with its `/v1`). Not
    /// for AI-Router, which is `[router]`.
    #[serde(default)]
    pub url: Option<String>,
    /// An external API's key, in a file of its own (absolute; read at the start,
    /// and refused unless it is its owner's alone: `connections::read_key`):
    /// never in this file.
    #[serde(default)]
    pub api_key_file: Option<PathBuf>,
    /// Whether what a read returns waits for the user's click before the model
    /// reads it (SR-25). Not given: yes for AI-Router (which may hand a call to a
    /// row on another machine), no for an external API (the operator chose to
    /// send there). Turning it off is the operator's to answer for.
    #[serde(default)]
    pub confirm_reads: Option<bool>,
    /// An external API's models. Not for AI-Router, whose rows and bundles are
    /// what the bound AI-Router token may use.
    #[serde(default)]
    pub models: Vec<ModelConfig>,
}

impl ConnectionConfig {
    /// Whether a read waits for a click on it, its default applied.
    pub fn confirms_reads(&self) -> bool {
        self.confirm_reads.unwrap_or(self.kind == ConnectionKind::AiRouter)
    }
}

/// A model of an external API's connection (`[[connections.models]]`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelConfig {
    /// What a turn's `model` names it by.
    pub id: String,
    /// The API's name of it.
    pub model: String,
    #[serde(default)]
    pub label: Option<String>,
    /// What the API's server does not say of it (`llm-wire`'s rule: what the
    /// server says first, where it says it).
    #[serde(default)]
    pub context_length: Option<u64>,
    #[serde(default)]
    pub images: Option<bool>,
    #[serde(default)]
    pub thinking: Option<ThinkingSupport>,
    #[serde(default)]
    pub thinking_level: Option<ThinkingLevel>,
    #[serde(default)]
    pub thinking_levels: Vec<ThinkingLevel>,
}

/// The longest name of a connection or of a model of one.
const MAX_CONNECTION_NAME_CHARS: usize = 64;

/// A name a policy and a turn can write: letters, digits, `-`, `_`, `.`.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_CONNECTION_NAME_CHARS && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// What is wrong with the connections, as one message.
fn check_connections(config: &mut Config) -> std::result::Result<(), String> {
    // AI-Router is one (`[router]`) and so is the AI-Router token bound to a chat
    // token: a second connection to it would be the same rows, the same token and
    // the same places of its calls by another name.
    if config.connections.iter().filter(|connection| connection.kind == ConnectionKind::AiRouter).count() > 1 {
        return Err("connections: AI-Router is one connection (kind = \"ai_router\" once)".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    for connection in &mut config.connections {
        let name = connection.name.clone();
        if !plain_name(&name) || !seen.insert(name.clone()) {
            return Err(format!("connections: {name:?} is not a name of its own (letters, digits, -, _, .; up to {MAX_CONNECTION_NAME_CHARS})"));
        }
        match connection.kind {
            ConnectionKind::AiRouter => {
                if config.router.is_none() {
                    return Err(format!("connections.{name}: a connection to AI-Router needs [router]"));
                }
                if connection.url.is_some() || connection.api_key_file.is_some() || !connection.models.is_empty() {
                    return Err(format!("connections.{name}: AI-Router's address is [router]'s, its key the chat token's, its models what the key may use"));
                }
            }
            ConnectionKind::Openai | ConnectionKind::Anthropic => {
                let url = connection.url.as_deref().ok_or_else(|| format!("connections.{name}: an external API needs its url"))?;
                connection.url = Some(web_url(&format!("connections.{name}.url"), url)?);
                if connection.api_key_file.as_ref().is_some_and(|file| !plain_absolute(file)) {
                    return Err(format!("connections.{name}.api_key_file is a plain absolute path"));
                }
                if connection.models.is_empty() {
                    return Err(format!("connections.{name}: an external API's connection names its models ([[connections.models]])"));
                }
                let mut ids = std::collections::HashSet::new();
                for model in &connection.models {
                    if !plain_name(&model.id) || !ids.insert(model.id.clone()) || model.model.trim().is_empty() {
                        return Err(format!("connections.{name}.models: {:?} is not an id of its own with a model", model.id));
                    }
                }
            }
        }
    }
    Ok(())
}

/// What the chat's harness reaches and is held to on this machine: the web
/// search, the external MCP servers, the step limits, the sandbox of the
/// model's code, the pictures and the trace. They are given to the harness as
/// its `Deployment`: the harness reads no variable of the process, and neither
/// does the server.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessConfig {
    /// The machine's own SearXNG, which the web search asks when it is named. None:
    /// the web search goes through AI-Router's (`POST /v1/search`), offered when
    /// the AI-Router token bound to the turn's chat token may use `search`.
    #[serde(default)]
    pub searxng_url: Option<String>,
    /// The operator's switch of the web search: false, there is none, whichever
    /// way it would go (this SearXNG or AI-Router's).
    #[serde(default = "HarnessConfig::default_true")]
    pub web_search: bool,
    #[serde(default = "HarnessConfig::default_agent")]
    pub searxng_user_agent: String,
    #[serde(default = "HarnessConfig::default_search_timeout")]
    pub searxng_timeout_seconds: u64,
    /// The external MCP servers by name, each as in an MCP client's own file.
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, serde_json::Value>,
    #[serde(default = "HarnessConfig::default_idle")]
    pub mcp_idle_seconds: u64,
    /// How long a request to an MCP server may take.
    #[serde(default = "HarnessConfig::default_mcp_timeout")]
    pub mcp_timeout_seconds: u64,
    /// How long a list of a server's tools is kept before it is asked again.
    #[serde(default = "HarnessConfig::default_mcp_cache")]
    pub mcp_cache_seconds: u64,
    /// Directories (absolute) the MCP servers are told of as their roots.
    #[serde(default)]
    pub mcp_roots: Vec<PathBuf>,
    /// The most steps of a turn (0 is no limit) and of a sub-agent.
    #[serde(default = "HarnessConfig::default_agent_steps")]
    pub agent_max_steps: usize,
    #[serde(default = "HarnessConfig::default_subagent_steps")]
    pub subagent_max_steps: usize,
    /// Whether a picture a tool made is shown to the model as it is, and the
    /// largest that is.
    #[serde(default = "HarnessConfig::default_true")]
    pub direct_image_input: bool,
    #[serde(default = "HarnessConfig::default_image_bytes")]
    pub direct_image_max_bytes: usize,
    #[serde(default)]
    pub sandbox: SandboxConfig,
    #[serde(default)]
    pub trace: TraceConfig,
}

/// How the model's code is run when `[turns] code_sandbox` is on: the sandbox
/// broker it is asked of (chat-product-split-k2-2026-11-08.md), and what a run
/// asks of it. The image, the runtime and the restrictions are the broker's, and
/// so is the most a run may take (its `[max]`): a run that asks more is refused.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxConfig {
    /// The broker's socket (absolute).
    #[serde(default = "SandboxConfig::default_broker")]
    pub broker: PathBuf,
    #[serde(default = "SandboxConfig::default_timeout")]
    pub timeout_seconds: u64,
    #[serde(default = "SandboxConfig::default_memory")]
    pub memory_mb: u64,
    #[serde(default = "SandboxConfig::default_cpus")]
    pub cpus: String,
    #[serde(default = "SandboxConfig::default_pids")]
    pub pids: u64,
    #[serde(default = "SandboxConfig::default_tmpfs")]
    pub tmpfs_mb: u64,
    #[serde(default = "SandboxConfig::default_workspace")]
    pub workspace_mb: u64,
    #[serde(default = "SandboxConfig::default_files")]
    pub max_output_files: usize,
    #[serde(default = "SandboxConfig::default_output_bytes")]
    pub max_output_bytes: u64,
    #[serde(default = "SandboxConfig::default_input_bytes")]
    pub max_input_bytes: u64,
    /// How many runs at once, in all and for one user.
    #[serde(default = "SandboxConfig::default_concurrent")]
    pub concurrent: usize,
    #[serde(default = "SandboxConfig::default_per_user")]
    pub concurrent_per_user: usize,
    /// How many runs at once for one token, whatever users it names (`end_user`s): a caller that
    /// names a new user for each run does not get past it (RS-21).
    #[serde(default = "SandboxConfig::default_per_token")]
    pub concurrent_per_token: usize,
}

impl SandboxConfig {
    /// Where the broker's socket unit listens (`chat/deploy/sandbox-broker`).
    fn default_broker() -> PathBuf {
        PathBuf::from(ai_harness::code_sandbox::DEFAULT_SOCKET)
    }
    fn default_timeout() -> u64 {
        30
    }
    fn default_memory() -> u64 {
        1024
    }
    fn default_cpus() -> String {
        "1.0".to_string()
    }
    fn default_pids() -> u64 {
        128
    }
    fn default_tmpfs() -> u64 {
        64
    }
    fn default_workspace() -> u64 {
        128
    }
    fn default_files() -> usize {
        8
    }
    fn default_output_bytes() -> u64 {
        8 << 20
    }
    fn default_input_bytes() -> u64 {
        32 << 20
    }
    fn default_concurrent() -> usize {
        2
    }
    fn default_per_user() -> usize {
        1
    }
    fn default_per_token() -> usize {
        1
    }
}

impl Default for SandboxConfig {
    fn default() -> Self {
        toml::from_str("").expect("every key has a default")
    }
}

/// The trace file of the harness: every event of a turn, for finding out what
/// went wrong. Off unless written here.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct TraceConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Whether the text of the messages goes in (otherwise a preview of it).
    #[serde(default)]
    pub include_text: bool,
    #[serde(default = "TraceConfig::default_preview")]
    pub preview_chars: usize,
    /// Where it is written (absolute); none: `chat-trace.log` in `data_dir` (a place of the server's
    /// user's, 0700, not the shared `/tmp`: what a turn says is in it, RS-22).
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Rotated once it would pass this; 0 does not rotate.
    #[serde(default = "TraceConfig::default_max")]
    pub max_bytes: u64,
}

impl TraceConfig {
    fn default_preview() -> usize {
        240
    }
    fn default_max() -> u64 {
        16 << 20
    }
}

impl HarnessConfig {
    fn default_true() -> bool {
        true
    }
    fn default_agent() -> String {
        "ai-chat-search/1".to_string()
    }
    fn default_search_timeout() -> u64 {
        20
    }
    fn default_idle() -> u64 {
        300
    }
    fn default_mcp_timeout() -> u64 {
        20
    }
    fn default_mcp_cache() -> u64 {
        60
    }
    fn default_agent_steps() -> usize {
        ai_harness::DEFAULT_AGENT_MAX_STEPS
    }
    fn default_subagent_steps() -> usize {
        ai_harness::DEFAULT_SUBAGENT_MAX_STEPS
    }
    fn default_image_bytes() -> usize {
        20 << 20
    }
}

impl Default for HarnessConfig {
    fn default() -> Self {
        toml::from_str("").expect("every key has a default")
    }
}

impl HarnessConfig {
    /// What the harness is given: the machine's answers, as fixed ones. A card
    /// waits for `pending_ttl` (`[turns]`'s). The server keeps no folder of the
    /// user's, so what the sandbox made is never saved into one.
    pub fn deployment(&self, pending_ttl: Duration, hidden_places: Vec<PathBuf>) -> ai_harness::FixedDeployment {
        let roots = self
            .mcp_roots
            .iter()
            .filter_map(|root| {
                let uri = ai_harness::path_to_file_uri(&root.to_string_lossy())?;
                let name = root.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| uri.clone());
                Some(serde_json::json!({"uri": uri, "name": name}))
            })
            .collect();
        let sandbox = &self.sandbox;
        let trace = &self.trace;
        ai_harness::FixedDeployment {
            search: ai_harness::SearchConfig {
                // The switch alone: the URL is one way to search, AI-Router's another.
                enabled: self.web_search,
                url: self.searxng_url.clone().unwrap_or_default().trim().trim_end_matches('/').to_string(),
                user_agent: self.searxng_user_agent.clone(),
                timeout: Duration::from_secs(self.searxng_timeout_seconds),
            },
            mcp_enabled: !self.mcp_servers.is_empty(),
            mcp_servers: serde_json::json!({"mcpServers": self.mcp_servers}),
            mcp_roots: roots,
            mcp_idle: Duration::from_secs(self.mcp_idle_seconds),
            mcp_timeout: Duration::from_secs(self.mcp_timeout_seconds),
            mcp_cache_ttl: Duration::from_secs(self.mcp_cache_seconds),
            agent_max_steps: self.agent_max_steps,
            subagent_max_steps: self.subagent_max_steps.max(1),
            sandbox: ai_harness::SandboxSettings {
                limits: ai_harness::code_sandbox::SandboxLimits {
                    broker: sandbox.broker.clone(),
                    timeout: Duration::from_secs(sandbox.timeout_seconds.clamp(1, 600)),
                    memory_mb: sandbox.memory_mb,
                    cpus: ai_harness::code_sandbox::sanitized_cpus(&sandbox.cpus),
                    pids: sandbox.pids,
                    tmpfs_mb: sandbox.tmpfs_mb,
                    workspace_mb: sandbox.workspace_mb,
                    max_output_files: sandbox.max_output_files,
                    max_output_bytes: sandbox.max_output_bytes,
                    max_input_bytes: sandbox.max_input_bytes,
                },
                concurrent: sandbox.concurrent.max(1),
                concurrent_per_user: sandbox.concurrent_per_user.max(1),
                concurrent_per_group: sandbox.concurrent_per_token.max(1),
                save_enabled: false,
            },
            direct_image_input: self.direct_image_input,
            direct_image_max_bytes: self.direct_image_max_bytes,
            trace: ai_harness::TraceSettings {
                enabled: trace.enabled,
                include_text: trace.include_text,
                preview_chars: trace.preview_chars,
                path: trace.path.clone().unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR).join("chat-trace.log")),
                max_bytes: trace.max_bytes,
            },
            pending_ttl,
            // A stdio MCP server is started with the server's own environment taken out
            // of its own, by name (`env -u`): the launcher does not empty it by itself.
            // The server reads no variable for its configuration, but what the unit
            // gives it is not for an MCP server to find (RS-18).
            environment_names: ai_chat_base::env::environment_names(),
            hidden_places,
        }
    }
}

/// The turn API's switches and times.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnsConfig {
    /// `run_code`, which runs the model's Python in a container, is off until
    /// the operator turns it on.
    #[serde(default)]
    pub code_sandbox: bool,
    /// `http_request`, off until the operator turns it on.
    #[serde(default)]
    pub http_request: bool,
    /// The hosts a read by `http_request` may reach without a card after something
    /// was read.
    #[serde(default)]
    pub http_allow_hosts: String,
    /// How long a turn waits for the caller's tool to answer.
    #[serde(default = "TurnsConfig::default_host_call")]
    pub host_call_seconds: u64,
    /// How long a card waits for a click.
    #[serde(default = "TurnsConfig::default_card_ttl")]
    pub card_ttl_seconds: u64,
    /// How many turns run at once.
    #[serde(default = "TurnsConfig::default_max_running")]
    pub max_running: usize,
    /// How many read tools one reply of the model runs at once.
    #[serde(default = "TurnsConfig::default_parallel_reads")]
    pub parallel_reads: u64,
    /// How many sub-agents one `task` call runs at once.
    #[serde(default = "TurnsConfig::default_parallel_subagents")]
    pub parallel_subagents: u64,
    /// yt-dlp for the model (`yt_dlp_info`, `yt_dlp_search`, `yt_dlp_download`,
    /// `yt_dlp_download_search`), off until the operator turns it on: a call
    /// sends a request to a site the model picked.
    #[serde(default)]
    pub yt_dlp: bool,
    /// The program that runs it (absolute); none: `yt-dlp`, then `python3 -m yt_dlp`.
    #[serde(default)]
    pub yt_dlp_program: Option<PathBuf>,
    /// How many runs of the media programs (ffmpeg's conversions and frames,
    /// yt-dlp) go at once on this machine, and for one token, whatever end users
    /// it names: a run waits for its place.
    #[serde(default = "TurnsConfig::default_media_runs")]
    pub media_runs: usize,
    #[serde(default = "TurnsConfig::default_media_runs_per_token")]
    pub media_runs_per_token: usize,
}

impl TurnsConfig {
    fn default_media_runs() -> usize {
        2
    }
    fn default_media_runs_per_token() -> usize {
        1
    }
    fn default_host_call() -> u64 {
        600
    }
    fn default_card_ttl() -> u64 {
        6 * 60 * 60
    }
    fn default_max_running() -> usize {
        16
    }
    fn default_parallel_reads() -> u64 {
        4
    }
    fn default_parallel_subagents() -> u64 {
        4
    }

    pub fn host_call(&self) -> Duration {
        Duration::from_secs(self.host_call_seconds.max(1))
    }

    pub fn card_ttl(&self) -> Duration {
        Duration::from_secs(self.card_ttl_seconds.max(60))
    }
}

impl Default for TurnsConfig {
    fn default() -> Self {
        toml::from_str("").expect("every key has a default")
    }
}

/// A plain absolute path: no `.` or `..` part, no control character.
fn plain_absolute(place: &Path) -> bool {
    let text = place.to_string_lossy();
    // `components()` drops a `.` inside a path, so the text is what is looked at.
    let dots = text.split('/').any(|part| part == "." || part == "..");
    place.is_absolute() && !dots && !text.chars().any(char::is_control)
}

/// An http or https URL with a host, without its last `/`.
fn web_url(field: &str, text: &str) -> std::result::Result<String, String> {
    let url = text.trim().trim_end_matches('/').to_string();
    let parsed = url::Url::parse(&url).map_err(|error| format!("{field}: {error}"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
        return Err(format!("{field} must be an http or https URL"));
    }
    Ok(url)
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|error| Error::Invalid(format!("the configuration file {} cannot be read: {error}", path.display())))?;
        Self::parse(&text).map_err(|error| Error::Invalid(format!("the configuration file {}: {error}", path.display())))
    }

    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        let mut config: Config = toml::from_str(text).map_err(|error| error.message().to_string())?;
        if !plain_absolute(&config.server.data_dir) {
            return Err("server.data_dir must be a plain absolute path".to_string());
        }
        for place in &config.server.hide_paths {
            if !plain_absolute(place) {
                return Err(format!("server.hide_paths: {:?} is not a plain absolute path", place.to_string_lossy()));
            }
        }
        if let Some(router) = config.router.as_mut() {
            router.url = web_url("router.url", &router.url)?;
            if router.poll_seconds == 0 || router.poll_seconds > 3600 {
                return Err("router.poll_seconds: 1 to 3600".to_string());
            }
            if router.stale_seconds <= router.poll_seconds || router.stale_seconds > 86_400 {
                return Err("router.stale_seconds: more than router.poll_seconds (what one round heard is gone before the next would hear it), and no more than 86400".to_string());
            }
        }
        check_connections(&mut config)?;
        if config.harness.trace.path.is_none() {
            config.harness.trace.path = Some(config.server.data_dir.join("chat-trace.log"));
        }
        if let Some(problem) = ai_harness::http_request::allow_hosts_problem(&config.turns.http_allow_hosts) {
            return Err(format!("turns.http_allow_hosts: {problem}"));
        }
        let harness = &config.harness;
        if let Some(url) = &harness.searxng_url {
            web_url("harness.searxng_url", url)?;
        }
        if harness.searxng_timeout_seconds == 0 || harness.mcp_idle_seconds == 0 || harness.mcp_timeout_seconds == 0 {
            return Err("harness: searxng_timeout_seconds, mcp_idle_seconds and mcp_timeout_seconds are more than 0".to_string());
        }
        if harness.trace.path.as_ref().is_some_and(|path| !path.is_absolute()) {
            return Err("harness.trace.path is an absolute path".to_string());
        }
        if harness.mcp_roots.iter().any(|root| !root.is_absolute()) {
            return Err("harness.mcp_roots are absolute paths".to_string());
        }
        if harness.mcp_servers.iter().any(|(name, spec)| name.trim().is_empty() || !spec.is_object()) {
            return Err("harness.mcp_servers: each server is a table with a name".to_string());
        }
        if !plain_absolute(&harness.sandbox.broker) {
            return Err("harness.sandbox.broker must be a plain absolute path".to_string());
        }
        if config.turns.max_running == 0 {
            return Err("turns.max_running: 0 would refuse every turn".to_string());
        }
        if config.turns.yt_dlp_program.as_ref().is_some_and(|program| !plain_absolute(program)) {
            return Err("turns.yt_dlp_program must be a plain absolute path".to_string());
        }
        if config.turns.media_runs == 0 || config.turns.media_runs_per_token == 0 {
            return Err("turns: media_runs and media_runs_per_token are more than 0".to_string());
        }
        let files = &mut config.files;
        let place = files.dir.clone().unwrap_or_else(|| config.server.data_dir.join("files"));
        if !plain_absolute(&place) {
            return Err("files.dir must be a plain absolute path".to_string());
        }
        files.dir = Some(place);
        if files.total_mb == 0 || files.max_file_mb == 0 || files.files_per_token == 0 || files.uploads_per_token == 0 || files.sweep_seconds == 0 || files.upload_idle_seconds == 0 || files.spool_mb == Some(0) {
            return Err("files: total_mb, max_file_mb, files_per_token, uploads_per_token, spool_mb, upload_idle_seconds and sweep_seconds are more than 0".to_string());
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "[server]\nlisten = \"127.0.0.1:8710\"\n";

    #[test]
    fn the_file_is_read_with_its_defaults() {
        let bare = Config::parse(HEAD).unwrap();
        assert_eq!(bare.server.listen.port(), 8710);
        assert_eq!(bare.server.data_dir, Path::new(DEFAULT_DATA_DIR), "the data directory has a default; the address has not");
        assert!(bare.server.hide_paths.is_empty());
        assert_eq!(bare.router, None);
        assert_eq!(bare.turns, TurnsConfig::default());
        assert_eq!((bare.turns.host_call(), bare.turns.card_ttl(), bare.turns.max_running), (Duration::from_secs(600), Duration::from_secs(6 * 3600), 16));
        assert!(!bare.turns.code_sandbox && !bare.turns.http_request);
        assert_eq!(bare.harness.sandbox.broker, Path::new("/run/ai-chat-sandbox-broker.sock"));
        assert_eq!(bare.harness.searxng_user_agent, "ai-chat-search/1");

        assert_eq!(bare.files.place(), Path::new(DEFAULT_DATA_DIR).join("files"), "the files are in the data directory unless said otherwise");
        assert_eq!((bare.files.max_file_bytes(), bare.files.spool_bytes(), bare.files.files_per_token, bare.files.sweep_every(), bare.files.upload_idle()), (512 << 20, 2048 << 20, 10_000, Duration::from_secs(60), Duration::from_secs(60)));

        let full = Config::parse(&format!("{HEAD}data_dir = \"/srv/chat\"\nhide_paths = [\"/srv/app\"]\n[router]\nurl = \"http://10.0.0.5:8700/\"\n[turns]\ncode_sandbox = true\nmax_running = 4\n")).unwrap();
        assert_eq!(full.server.data_dir, Path::new("/srv/chat"));
        assert_eq!(full.files.place(), Path::new("/srv/chat/files"), "under the data directory the file names");
        let own = Config::parse(&format!("{HEAD}[files]\ndir = \"/srv/files\"\nmax_file_mb = 8\nspool_mb = 16\n")).unwrap();
        assert_eq!((own.files.place(), own.files.max_file_bytes(), own.files.spool_bytes()), (PathBuf::from("/srv/files"), 8 << 20, 16 << 20));
        let router = full.router.unwrap();
        assert_eq!(router.url, "http://10.0.0.5:8700", "the URL without its last /");
        assert_eq!((router.poll(), router.stale()), (Duration::from_secs(15), Duration::from_secs(45)), "the round's defaults");
        let quick = Config::parse(&format!("{HEAD}[router]\nurl = \"http://x\"\npoll_seconds = 2\nstale_seconds = 5\n")).unwrap().router.unwrap();
        assert_eq!((quick.poll_seconds, quick.stale_seconds), (2, 5));
        let longest = Config::parse(&format!("{HEAD}[router]\nurl = \"http://x\"\npoll_seconds = 3600\nstale_seconds = 86400\n")).unwrap().router.unwrap();
        assert_eq!((longest.poll_seconds, longest.stale_seconds), (3600, 86400), "the longest taken");
        assert!(full.turns.code_sandbox);
        assert_eq!(full.turns.max_running, 4);
    }

    /// The turn's trace goes under the data directory unless the file says another place (not
    /// the shared `/tmp`), and a stdio MCP server is started with the server's environment
    /// taken out of its own (RS-18, RS-22).
    #[test]
    fn the_trace_is_kept_in_the_data_directory_and_the_environment_is_named() {
        let config = Config::parse(&format!("{HEAD}data_dir = \"/var/lib/chat\"\n")).unwrap();
        assert_eq!(config.harness.trace.path.as_deref(), Some(Path::new("/var/lib/chat/chat-trace.log")));
        let own = Config::parse(&format!("{HEAD}[harness.trace]\npath = \"/srv/trace.log\"")).unwrap();
        assert_eq!(own.harness.trace.path.as_deref(), Some(Path::new("/srv/trace.log")));
        let deployment = config.harness.deployment(Duration::from_secs(60), Vec::new());
        assert!(deployment.environment_names.iter().any(|name| name == "PATH"), "the process's variables are named, so that `env -u` takes them out: {:?}", deployment.environment_names);
        assert_eq!(deployment.trace.path, Path::new("/var/lib/chat/chat-trace.log"));
        assert!(!deployment.search.asks_searxng() && !deployment.mcp_enabled && !deployment.sandbox.save_enabled);
        assert!(deployment.search.enabled, "the web search is on (through AI-Router's) unless the operator switches it off");
        let off = Config::parse(&format!("{HEAD}[harness]\nsearxng_url = \"http://127.0.0.1:8080\"\nweb_search = false\n")).unwrap().harness.deployment(Duration::from_secs(60), Vec::new());
        assert!(!off.search.enabled && !off.search.asks_searxng(), "switched off whatever the URL");
    }

    /// The `[harness]` part of the file is read and held: the machine's SearXNG
    /// (without its last `/`), the MCP roots, the steps' limits, and what is not
    /// written is off; what is wrong with it stops the start. AI-Router's
    /// `router/src/turns/tests.rs` test of the same name (without a URL the search
    /// goes through AI-Router's here: the test above).
    #[test]
    fn the_harness_part_of_the_file_is_read_and_held() {
        let config = Config::parse(&format!("{HEAD}[harness]\nsearxng_url = \"http://127.0.0.1:8080/\"\nmcp_roots = [\"/srv/shared\"]\n")).unwrap().harness;
        let given = config.deployment(Duration::from_secs(60), Vec::new());
        assert_eq!((given.search.enabled, given.search.url.as_str(), given.search.asks_searxng()), (true, "http://127.0.0.1:8080", true));
        assert_eq!(given.mcp_roots, vec![serde_json::json!({"uri": "file:///srv/shared", "name": "shared"})]);
        assert!(!given.mcp_enabled, "no server, no MCP");
        assert_eq!((given.agent_max_steps, given.subagent_max_steps, given.mcp_timeout), (40, 12, Duration::from_secs(20)));
        assert!(!given.sandbox.save_enabled && !given.trace.enabled, "nothing is saved into a folder, and no trace, unless written");
        for bad in ["searxng_url = \"ftp://x\"", "mcp_roots = [\"relative\"]", "mcp_idle_seconds = 0", "mcp_timeout_seconds = 0", "searxng_timeout_seconds = 0", "unknown = 1", "trace.path = \"relative.log\"", "mcp_servers.docs = 1"] {
            assert!(Config::parse(&format!("{HEAD}[harness]\n{bad}\n")).is_err(), "{bad}");
        }
    }

    /// The hosts a read may reach unasked are names and `*.` names of two labels or more; one that would be every site
    /// stops the start (RS-17).
    #[test]
    fn the_allowed_hosts_are_not_every_site() {
        assert!(Config::parse(&format!("{HEAD}[turns]\nhttp_allow_hosts = \"example.com, *.docs.example.org\"")).is_ok());
        for bad in ["*", "*.com", "com", "ex*.com"] {
            let error = Config::parse(&format!("{HEAD}[turns]\nhttp_allow_hosts = \"{bad}\"")).unwrap_err();
            assert!(error.contains("http_allow_hosts"), "{bad}: {error}");
        }
    }

    #[test]
    fn a_file_that_is_not_what_it_should_be_is_refused() {
        for bad in [
            "",
            "[server]\ndata_dir = \"/d\"",
            "[server]\nlisten = \"127.0.0.1\"",
            "listen = \"127.0.0.1:8710\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\ndata_dir = \"relative/dir\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\ndata_dir = \"/a/../b\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\nhide_paths = [\"relative\"]",
            "[server]\nlisten = \"127.0.0.1:8710\"\nlisten_on = \"x\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[router]\nurl = \"ftp://x\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[router]\n",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[router]\nurl = \"http://x\"\ntoken = \"air_x\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[router]\nurl = \"http://x\"\npoll_seconds = 0",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[router]\nurl = \"http://x\"\npoll_seconds = 50",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[router]\nurl = \"http://x\"\npoll_seconds = 10\nstale_seconds = 10",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[router]\nurl = \"http://x\"\npoll_seconds = 3601\nstale_seconds = 7200",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[router]\nurl = \"http://x\"\nstale_seconds = 86401",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[harness]\nsearxng_url = \"file:///x\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[harness]\nmcp_timeout_seconds = 0",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[harness]\nmcp_roots = [\"relative\"]",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[turns]\nmax_running = 0",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[turns]\nyt_dlp_program = \"yt-dlp\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[turns]\nyt_dlp_program = \"/opt/../yt-dlp\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[turns]\nmedia_runs = 0",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[turns]\nmedia_runs_per_token = 0",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[files]\ntotal = 1",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[files]\ndir = \"files\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[files]\nmax_file_mb = 0",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[files]\nsweep_seconds = 0",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[turns]\nslot_wait_seconds = 600",
            // The image is the broker's: no setting of the server names it, or reaches docker.
            "[server]\nlisten = \"127.0.0.1:8710\"\n[harness.sandbox]\nimage = \"busybox\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[harness.sandbox]\nbroker = \"broker.sock\"",
            "[server]\nlisten = \"127.0.0.1:8710\"\n[harness.sandbox]\nbroker = \"/run/../var/run/docker.sock\"",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad:?} was taken");
        }
    }

    /// yt-dlp is off, and the media programs run two at once and one for a token,
    /// unless the file says otherwise.
    #[test]
    fn the_media_programs_are_the_files_to_switch_and_bound() {
        let turns = Config::parse(HEAD).unwrap().turns;
        assert_eq!((turns.yt_dlp, turns.yt_dlp_program.is_none(), turns.media_runs, turns.media_runs_per_token), (false, true, 2, 1));
        let turns = Config::parse(&format!("{HEAD}[turns]\nyt_dlp = true\nyt_dlp_program = \"/opt/ai-chat/yt-dlp/bin/yt-dlp\"\nmedia_runs = 4\nmedia_runs_per_token = 2\n")).unwrap().turns;
        assert_eq!((turns.yt_dlp, turns.media_runs, turns.media_runs_per_token), (true, 4, 2));
        assert_eq!(turns.yt_dlp_program.as_deref(), Some(Path::new("/opt/ai-chat/yt-dlp/bin/yt-dlp")));
    }

    /// The connections: AI-Router's is `[router]` with the chat token's key, is one,
    /// and confirms reads unless told not to; an external API's has its URL, its
    /// key in a file and its models, and does not confirm reads unless told to.
    #[test]
    fn the_connections_are_read_and_checked() {
        let router = "[router]\nurl = \"http://127.0.0.1:8700\"\n";
        let config = Config::parse(&format!(
            "{HEAD}{router}[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n\
             [[connections]]\nname = \"cloud\"\nkind = \"anthropic\"\nurl = \"https://api.example.com/\"\napi_key_file = \"/etc/ai-chat/keys/cloud\"\n\
             [[connections.models]]\nid = \"claude\"\nmodel = \"claude-x\"\ncontext_length = 200000\nthinking = \"always\"\nthinking_levels = [\"low\", \"high\"]\n"
        ))
        .unwrap();
        let [router_row, cloud] = &config.connections[..] else { panic!("two connections") };
        assert_eq!((router_row.kind, router_row.confirms_reads()), (ConnectionKind::AiRouter, true));
        assert_eq!((cloud.kind, cloud.confirms_reads(), cloud.url.as_deref()), (ConnectionKind::Anthropic, false, Some("https://api.example.com")));
        assert_eq!((cloud.models[0].context_length, cloud.models[0].thinking, cloud.models[0].thinking_levels.len()), (Some(200000), Some(ThinkingSupport::Always), 2));
        let relaxed = Config::parse(&format!("{HEAD}{router}[[connections]]\nname = \"relaxed\"\nkind = \"ai_router\"\nconfirm_reads = false\n")).unwrap();
        assert!(!relaxed.connections[0].confirms_reads(), "the operator's word");
        assert!(Config::parse(HEAD).unwrap().connections.is_empty(), "none by default");

        let model = "[[connections.models]]\nid = \"m\"\nmodel = \"x\"\n";
        for bad in [
            "[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n".to_string(),
            format!("{router}[[connections]]\nname = \"router\"\nkind = \"ai_router\"\nurl = \"http://x\"\n"),
            format!("{router}[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n{model}"),
            format!("{router}[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n[[connections]]\nname = \"again\"\nkind = \"ai_router\"\n"),
            format!("[[connections]]\nname = \"cloud\"\nkind = \"openai\"\n{model}"),
            "[[connections]]\nname = \"cloud\"\nkind = \"openai\"\nurl = \"https://x\"\n".to_string(),
            format!("[[connections]]\nname = \"cloud\"\nkind = \"openai\"\nurl = \"ftp://x\"\n{model}"),
            format!("[[connections]]\nname = \"cloud\"\nkind = \"openai\"\nurl = \"https://x\"\napi_key_file = \"keys/x\"\n{model}"),
            format!("[[connections]]\nname = \"a b\"\nkind = \"openai\"\nurl = \"https://x\"\n{model}"),
            format!("[[connections]]\nname = \"c\"\nkind = \"openai\"\nurl = \"https://x\"\n{model}[[connections]]\nname = \"c\"\nkind = \"openai\"\nurl = \"https://y\"\n{model}"),
            format!("[[connections]]\nname = \"c\"\nkind = \"openai\"\nurl = \"https://x\"\n{model}{model}"),
            format!("[[connections]]\nname = \"c\"\nkind = \"ollama\"\nurl = \"http://x\"\n{model}"),
            format!("[[connections]]\nname = \"c\"\nkind = \"openai\"\nurl = \"https://x\"\napi_key = \"sk-inline\"\n{model}"),
        ] {
            assert!(Config::parse(&format!("{HEAD}{bad}")).is_err(), "{bad:?} was taken");
        }
    }
}
