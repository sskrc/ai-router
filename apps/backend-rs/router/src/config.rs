//! The configuration file: the three things that belong to the machine and
//! not to the table of tokens, rows and bundles (which the database holds, so
//! the admin CLI changes them while the server runs).
//!
//! ```toml
//! listen     = "127.0.0.1:8700"
//! data_dir   = "/var/lib/ai-router"
//! public_url = "https://ai.example.com"   # optional
//! admin_ui_dir = "/opt/ai-router/apps/ai-router-admin/dist"   # optional: the admin screen's built files, served under /ui/
//! hide_paths = ["/var/lib/ai-router-state", "/mnt"]   # optional: what else the converters and the MCP servers do not see (the app beside this router)
//!
//! # The GPU arbiter (all optional; the numbers below are the defaults).
//! [arbiter]
//! margin_mb        = 512    # kept free for the rest of the machine (NVENC of another app)
//! min_hold_seconds = 180    # a window is kept this long before another model may displace it
//! max_hold_seconds = 1200   # ... and at most this long while another model waits
//! lease_seconds    = 60     # a window not renewed for this long is gone
//! embedding_mb     = 1024   # what an embedding server takes of its group's memory (0 for one on the CPU)
//!
//! # The file store (all optional; the numbers below are the defaults).
//! [files]
//! total_mb    = 20480   # everything the store holds; past it the oldest files go
//! max_file_mb = 1024    # one upload, and one file a job makes
//! memo_mb     = 64      # what is remembered of what was made from a file's content
//! files_per_owner = 10000 # the files one holder keeps (507 `files_full` past it)
//! uploads_per_token = 4 # files one token may be receiving at once (429 `uploads_busy` past it)
//! spool_mb    = 4096    # the room, in all, for what is being received and not yet kept (default: 4 x max_file_mb)
//! spool_mb_per_token = 1024 # what one token's requests may hold of it together (default: spool_mb / 4, at least max_file_mb)
//! upload_idle_seconds = 60 # a request sending a file that sends nothing this long is ended (408 `upload_idle`)
//!
//! # The upscaler: realesrgan-ncnn-vulkan, a program of this machine (all optional).
//! [upscale]
//! binary         = "/usr/local/lib/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan"
//! model_dir      = "/usr/local/lib/realesrgan-ncnn-vulkan/models"   # default: `models/` beside the binary
//! helper         = "/opt/ai-router/bin/ai_router_image"            # default: beside the router's own program
//! tile_sizes     = [128, 96, 64]   # tried in this order while an attempt fails for want of memory
//! max_megapixels = 24              # the largest picture taken in (the output is up to 4 times a side)
//! vram_mb        = 1536            # what it takes of its group's GPU while it runs (an estimate); the arbiter keeps this much from other models
//!
//! # The web search (`search`, `POST /v1/search`): the SearXNG the router asks. None: no search.
//! [search]
//! searxng_url     = "http://127.0.0.1:8080"
//! timeout_seconds = 20   # what one search may take, all its pages together
//!
//! # The turn API (all optional; the values below are the defaults).
//! [turns]
//! code_sandbox         = false   # `run_code`: the model's Python in a container (needs docker on this machine)
//! http_request         = false   # `http_request`: the model's own requests to public sites
//! yt_dlp               = false   # `yt_dlp_info`/`yt_dlp_search`/`yt_dlp_download` (runs as the converter user, through a proxy of public addresses)
//! yt_dlp_program       = "/usr/local/bin/yt-dlp"   # default: yt-dlp, then python3 -m yt_dlp
//! http_allow_hosts     = ""      # hosts a read may reach unasked after something was read, and a redirect may go to: names, and `*.name` of two labels or more (`*.example.com`; a start with `*.com` is refused)
//! host_call_seconds    = 600     # how long a turn waits for the caller's tool to answer
//! card_ttl_seconds     = 21600   # how long a card waits for a click
//! parallel_reads       = 4       # read tools one reply of the model runs at once (1 to 16)
//! parallel_subagents   = 4       # sub-agents one `task` call runs at once (1 to 8)
//! slot_wait_seconds    = 600     # how long a call waits for a free slot of a model row
//! max_running          = 16      # turns running at once, all tokens together
//!
//! # What the chat's harness reaches (all optional). The router reads no
//! # environment variable for these: they are written here.
//! [harness]
//! searxng_url         = "http://127.0.0.1:8080"   # the web search (SearXNG); none: no web_search
//! web_search          = true                      # false turns it off whatever the URL
//! searxng_user_agent  = "ai-router-search/1"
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
//! image = "rag-code-sandbox:1"
//! timeout_seconds = 30
//! memory_mb = 1024
//! concurrent = 2
//! concurrent_per_token = 1   # runs at once for one token, whatever end users it names
//!
//! [harness.trace]                                 # every event of a turn, for finding faults (off)
//! enabled = false
//! path = "/var/lib/ai-router/chat-trace.log"
//!
//! # The external MCP servers (a token may use the ones its policy lists). The
//! # shape is a server of `mcpServers` in an MCP client's own file.
//! [harness.mcp_servers.docs]
//! command = "/usr/local/bin/docs-mcp"
//! args    = ["--stdio"]
//!
//! # The memory of a group's device, when `nvidia-smi` cannot tell it (a
//! # group on another machine, or one of several GPUs of this one). Without
//! # either, the models of the group are loaded one at a time.
//! [groups.gpu1]
//! vram_mb   = 12288         # the memory, or
//! gpu_index = 0             # the index `nvidia-smi` gives the device
//! ```
//!
//! A key the file does not know is an error: a misspelt `listen` would
//! otherwise be a server on the wrong address.

use crate::error::{Error, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the file is looked for when the CLI is not told.
pub const DEFAULT_PATH: &str = "/etc/ai-router/ai-router.toml";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The address the server listens on. Written out and never defaulted:
    /// the server is meant to be reached from other machines, and which
    /// interfaces take it is the operator's decision.
    pub listen: SocketAddr,
    /// Where `router.db` and what the router keeps live; an absolute path.
    pub data_dir: PathBuf,
    /// The URL callers reach the router by, when it is not `listen` (behind
    /// a proxy with TLS). Answered in `GET /v1/capabilities`.
    #[serde(default)]
    pub public_url: Option<String>,
    /// The built admin screen (`apps/ai-router-admin`), which the router serves
    /// under `/ui/` (`admin_ui`); an absolute path. None: no screen.
    #[serde(default)]
    pub admin_ui_dir: Option<PathBuf>,
    /// Directories (absolute) the converters and the stdio MCP servers do not see,
    /// besides `data_dir`: the data, the mount and the pools of the app that
    /// lives on the same machine, which this router knows nothing of. The setup
    /// writes them. A place those children need (their programs, their
    /// workspaces) is not covered and is said in the log.
    #[serde(default)]
    pub hide_paths: Vec<PathBuf>,
    #[serde(default)]
    pub arbiter: ArbiterConfig,
    #[serde(default)]
    pub files: FilesConfig,
    #[serde(default)]
    pub upscale: UpscaleConfig,
    #[serde(default)]
    pub search: SearchConfig,
    #[serde(default)]
    pub turns: TurnsConfig,
    #[serde(default)]
    pub harness: HarnessConfig,
    /// What the file says of a group's device, by the group's name in the
    /// endpoint table.
    #[serde(default)]
    pub groups: BTreeMap<String, GroupConfig>,
}

/// What the chat's harness reaches and is held to on this machine
/// (ai-router-2026-11-01.md section 7): the web search, the external MCP
/// servers, the step limits, the sandbox of the model's code, the pictures and
/// the trace. They are given to the harness as its `Deployment`: the harness
/// reads no variable of the process, and neither does the router.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessConfig {
    /// The SearXNG the web search asks. None: the tool is not offered.
    #[serde(default)]
    pub searxng_url: Option<String>,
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

/// How the model's code is run when `[turns] code_sandbox` is on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxConfig {
    #[serde(default = "SandboxConfig::default_image")]
    pub image: String,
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
    fn default_image() -> String {
        "rag-code-sandbox:1".to_string()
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
    /// Where it is written (absolute); none: `chat-trace.log` in `data_dir` (a place of root's, 0700, not
    /// the shared `/tmp`: what a turn says is in it, ai-router-security-review-2026-11-01.md RS-22).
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
        "ai-router-search/1".to_string()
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
    /// waits for `pending_ttl` (`[turns]`'s). The router keeps no folder of the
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
                enabled: self.web_search && self.searxng_url.is_some(),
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
                    image: sandbox.image.clone(),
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
                path: trace.path.clone().unwrap_or_else(|| std::env::temp_dir().join("ai_router_chat_trace.log")),
                max_bytes: trace.max_bytes,
            },
            pending_ttl,
            // A stdio MCP server is started with the router's own environment taken out
            // of its own, by name (`env -u`): the launcher does not empty it by itself.
            // The router reads no variable for its configuration, but what the unit
            // gives it (an `EnvironmentFile` an operator added a key to) is not for a
            // server to find (RS-18).
            environment_names: ai_router_core::env::environment_names(),
            hidden_places,
        }
    }
}

/// The turn API's switches and times (ai-router-2026-11-01.md section 7).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnsConfig {
    /// `run_code`, which runs the model's Python in a container, is off until
    /// the operator turns it on (as a calling app's switch is).
    #[serde(default)]
    pub code_sandbox: bool,
    /// `http_request`, off until the operator turns it on.
    #[serde(default)]
    pub http_request: bool,
    /// yt-dlp for the model (`yt_dlp_info`, `yt_dlp_search`, `yt_dlp_download`), off
    /// until the operator turns it on: a call sends a request to a site the model
    /// picked.
    #[serde(default)]
    pub yt_dlp: bool,
    /// The program that runs it (absolute); none: `yt-dlp`, then `python3 -m yt_dlp`.
    #[serde(default)]
    pub yt_dlp_program: Option<PathBuf>,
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
    /// How long a call waits for a free slot of a model row before it fails.
    #[serde(default = "TurnsConfig::default_slot_wait")]
    pub slot_wait_seconds: u64,
}

impl TurnsConfig {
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
    fn default_slot_wait() -> u64 {
        600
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
        Self { code_sandbox: false, http_request: false, yt_dlp: false, yt_dlp_program: None, http_allow_hosts: String::new(), host_call_seconds: Self::default_host_call(), card_ttl_seconds: Self::default_card_ttl(), max_running: Self::default_max_running(), parallel_reads: Self::default_parallel_reads(), parallel_subagents: Self::default_parallel_subagents(), slot_wait_seconds: Self::default_slot_wait() }
    }
}

/// The arbiter's numbers (ai-router-2026-11-01.md sections 3 and 4).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArbiterConfig {
    /// What is kept free of every group's memory for the rest of the machine:
    /// an NVENC encode of another app on the same GPU takes some.
    #[serde(default = "ArbiterConfig::default_margin_mb")]
    pub margin_mb: u64,
    /// Once a model is loaded for a window, no other model displaces it for
    /// this long.
    #[serde(default = "ArbiterConfig::default_min_hold")]
    pub min_hold_seconds: u64,
    /// While other models wait, the window ends after this long.
    #[serde(default = "ArbiterConfig::default_max_hold")]
    pub max_hold_seconds: u64,
    /// How long a window lasts without a renewal.
    #[serde(default = "ArbiterConfig::default_lease")]
    pub lease_seconds: u64,
    /// What an embedding server takes of its group's memory, in MiB. The server
    /// says nothing of it, and it is resident (never unloaded), so the arbiter
    /// keeps this much back from the group's budget (section 3, rule 5). 0 for
    /// a server that runs on the CPU. Every embedding row is taken to take it.
    #[serde(default = "ArbiterConfig::default_embedding_mb")]
    pub embedding_mb: u64,
}

impl ArbiterConfig {
    fn default_margin_mb() -> u64 {
        512
    }
    fn default_min_hold() -> u64 {
        180
    }
    fn default_max_hold() -> u64 {
        1200
    }
    fn default_lease() -> u64 {
        60
    }
    fn default_embedding_mb() -> u64 {
        1024
    }

    pub fn margin_bytes(&self) -> u64 {
        self.margin_mb.saturating_mul(1 << 20)
    }

    pub fn embedding_bytes(&self) -> u64 {
        self.embedding_mb.saturating_mul(1 << 20)
    }

    pub fn min_hold(&self) -> Duration {
        Duration::from_secs(self.min_hold_seconds)
    }

    pub fn max_hold(&self) -> Duration {
        Duration::from_secs(self.max_hold_seconds)
    }

    pub fn lease(&self) -> Duration {
        Duration::from_secs(self.lease_seconds)
    }
}

impl Default for ArbiterConfig {
    fn default() -> Self {
        Self {
            margin_mb: Self::default_margin_mb(),
            min_hold_seconds: Self::default_min_hold(),
            max_hold_seconds: Self::default_max_hold(),
            lease_seconds: Self::default_lease(),
            embedding_mb: Self::default_embedding_mb(),
        }
    }
}

/// The file store's numbers (ai-router-2026-11-01.md section 8). A token's own
/// room and time are its policy's (`files_bytes`, `files_ttl_seconds`); these
/// are the machine's.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilesConfig {
    /// What the whole store may hold, in MiB: past it the oldest files go.
    #[serde(default = "FilesConfig::default_total_mb")]
    pub total_mb: u64,
    /// The largest file one request may bring, or a job may make, in MiB.
    #[serde(default = "FilesConfig::default_max_file_mb")]
    pub max_file_mb: u64,
    /// What the notes of what was made from a file's content may take in all,
    /// in MiB; past it the oldest go.
    #[serde(default = "FilesConfig::default_memo_mb")]
    pub memo_mb: u64,
    /// How many files one holder (a token, or a short token's end user) keeps, its uploads and
    /// what its jobs made together: past it a new one is `files_full`. The room (`files_bytes`) does
    /// not hold the count of small files, and what the holder keeps is counted from its rows when a
    /// file comes in (chat-product-split-v1b-2026-11-08.md). As the chat's `files_per_token`.
    #[serde(default = "FilesConfig::default_files_per_owner")]
    pub files_per_owner: u64,
    /// How many files one token may be receiving (or holding, received and not yet kept) at once.
    #[serde(default = "FilesConfig::default_uploads_per_token")]
    pub uploads_per_token: usize,
    /// The room, in all, for the files being received and not yet kept: the temporary directory is
    /// no larger than this for what comes in, however many callers there are. Default: four files
    /// of the largest size (`max_file_mb`), so the temporary directory is a few times one file.
    /// One token's uploads to keep (`POST /v1/files`) hold no more of it than the token's room
    /// (`files_bytes`) together.
    #[serde(default)]
    pub spool_mb: Option<u64>,
    /// What one token's requests may hold of that room together, in MiB: its uploads to keep and
    /// the files its calls bring to work on (`inputs::read_form`, a token with no room for files
    /// too), so one token cannot take the whole of it. Default: a quarter of `spool_mb` (four
    /// tokens fill it), and no less than one file of the largest size (`max_file_mb`), which a
    /// recording to transcribe may be.
    #[serde(default)]
    pub spool_mb_per_token: Option<u64>,
    /// How long a request that sends a file (an upload to keep, or a call's file to work on) may
    /// send nothing before it is ended (`408 upload_idle`): one that stops short gives back its
    /// place and its room.
    #[serde(default = "FilesConfig::default_upload_idle_seconds")]
    pub upload_idle_seconds: u64,
}

impl FilesConfig {
    fn default_uploads_per_token() -> usize {
        4
    }

    fn default_files_per_owner() -> u64 {
        10_000
    }

    fn default_upload_idle_seconds() -> u64 {
        60
    }

    pub fn upload_idle(&self) -> Duration {
        Duration::from_secs(self.upload_idle_seconds.max(1))
    }

    pub fn spool_bytes(&self) -> u64 {
        match self.spool_mb {
            Some(mb) => mb.saturating_mul(1 << 20),
            None => self.max_file_bytes().saturating_mul(4),
        }
    }

    pub fn spool_bytes_per_token(&self) -> u64 {
        match self.spool_mb_per_token {
            Some(mb) => mb.saturating_mul(1 << 20),
            None => (self.spool_bytes() / 4).max(self.max_file_bytes()),
        }
    }

    fn default_total_mb() -> u64 {
        20 * 1024
    }
    fn default_max_file_mb() -> u64 {
        1024
    }
    fn default_memo_mb() -> u64 {
        64
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_mb.saturating_mul(1 << 20)
    }

    pub fn max_file_bytes(&self) -> u64 {
        self.max_file_mb.saturating_mul(1 << 20)
    }

    pub fn memo_bytes(&self) -> u64 {
        self.memo_mb.saturating_mul(1 << 20)
    }
}

impl Default for FilesConfig {
    fn default() -> Self {
        Self {
            total_mb: Self::default_total_mb(),
            max_file_mb: Self::default_max_file_mb(),
            memo_mb: Self::default_memo_mb(),
            files_per_owner: Self::default_files_per_owner(),
            uploads_per_token: Self::default_uploads_per_token(),
            spool_mb: None,
            spool_mb_per_token: None,
            upload_idle_seconds: Self::default_upload_idle_seconds(),
        }
    }
}

/// The upscaler's places and limits (ai-router-upscale-job-2026-11-01.md). It is
/// not a row of the endpoint table: realesrgan-ncnn-vulkan is a program of this
/// machine, not a server, so what names it is the file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpscaleConfig {
    /// The program. Default: where the setup puts it (`upscale_models::DEFAULT_BINARY`).
    #[serde(default)]
    pub binary: Option<PathBuf>,
    /// The models it loads. Default: `models/` beside the program.
    #[serde(default)]
    pub model_dir: Option<PathBuf>,
    /// The child that reads a picture (`ai_router_image`). Default: beside the
    /// router's own program.
    #[serde(default)]
    pub helper: Option<PathBuf>,
    /// The tile sizes, largest first; an attempt that fails for memory is run
    /// again with the next. Default: 128, 96 and 64.
    #[serde(default)]
    pub tile_sizes: Option<Vec<u32>>,
    /// The most pixels of a picture taken in, in millions. Default: 24.
    #[serde(default)]
    pub max_megapixels: Option<u32>,
    /// What the upscaler takes of the GPU while it runs, in MiB: the size the
    /// arbiter gives its model, which no server says (it is a program started
    /// for one picture). Default: [`UpscaleConfig::DEFAULT_VRAM_MB`].
    #[serde(default)]
    pub vram_mb: Option<u64>,
}

impl UpscaleConfig {
    /// An estimate, not a measurement: realesrgan-ncnn-vulkan with the 128 tile
    /// the setup uses, loading one of the 4x models, holds about a gigabyte and
    /// a half on the device. A machine that sees more says it in `vram_mb`.
    pub const DEFAULT_VRAM_MB: u64 = 1536;

    /// What the upscaler takes of its group's memory, in bytes.
    pub fn vram_bytes(&self) -> u64 {
        self.vram_mb.unwrap_or(Self::DEFAULT_VRAM_MB).saturating_mul(1 << 20)
    }
}

/// The web search's SearXNG (ai-router-web-search-2026-11-07.md section 1). Not
/// a row of the endpoint table: it is the machine's, one for every token, and
/// uses no GPU. The setup puts one on this machine; an operator with a SearXNG
/// of their own names that one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchConfig {
    /// Where SearXNG answers (`http://127.0.0.1:8080`): an http or https URL,
    /// which may have a path. None: no search (`not_configured`).
    #[serde(default)]
    pub searxng_url: Option<String>,
    /// What one search may take, the pages it fills its count from together.
    #[serde(default = "SearchConfig::default_timeout")]
    pub timeout_seconds: u64,
}

impl SearchConfig {
    fn default_timeout() -> u64 {
        20
    }

    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_seconds)
    }
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self { searxng_url: None, timeout_seconds: Self::default_timeout() }
    }
}

/// The longest a search may be given: past it, the caller waits for a SearXNG
/// that has stopped answering.
const SEARCH_TIMEOUT_MAX: u64 = 120;

/// The most megapixels the file may let in: the output is 4 times a side.
const UPSCALE_MEGAPIXELS_MAX: u32 = 100;
const UPSCALE_TILE_MAX: u32 = 1024;

/// A group's device, as the file says it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupConfig {
    /// The device's memory in MiB; it wins over `gpu_index`.
    #[serde(default)]
    pub vram_mb: Option<u64>,
    /// The device's index in `nvidia-smi`, whose memory is read.
    #[serde(default)]
    pub gpu_index: Option<u32>,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|error| Error::Invalid(format!("the configuration file {} cannot be read: {error}", path.display())))?;
        Self::parse(&text).map_err(|error| Error::Invalid(format!("the configuration file {}: {error}", path.display())))
    }

    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        let mut config: Config = toml::from_str(text).map_err(|error| error.message().to_string())?;
        if !config.data_dir.is_absolute() {
            return Err("data_dir must be an absolute path".to_string());
        }
        if config.turns.yt_dlp_program.as_ref().is_some_and(|program| !program.is_absolute()) {
            return Err("turns.yt_dlp_program must be an absolute path".to_string());
        }
        if config.admin_ui_dir.as_ref().is_some_and(|dir| !dir.is_absolute()) {
            return Err("admin_ui_dir must be an absolute path".to_string());
        }
        for place in &config.hide_paths {
            let text = place.to_string_lossy();
            // `components()` drops a `.` inside a path, so the text is what is looked at.
            let dots = text.split('/').any(|part| part == "." || part == "..");
            if !place.is_absolute() || dots || text.chars().any(char::is_control) {
                return Err(format!("hide_paths: {text:?} is not a plain absolute path"));
            }
        }
        if let Some(public_url) = config.public_url.take().map(|url| url.trim().trim_end_matches('/').to_string()).filter(|url| !url.is_empty()) {
            let parsed = url::Url::parse(&public_url).map_err(|error| format!("public_url: {error}"))?;
            if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
                return Err("public_url must be an http or https URL".to_string());
            }
            config.public_url = Some(public_url);
        }
        if config.harness.trace.path.is_none() {
            config.harness.trace.path = Some(config.data_dir.join("chat-trace.log"));
        }
        if let Some(problem) = ai_harness::http_request::allow_hosts_problem(&config.turns.http_allow_hosts) {
            return Err(format!("turns.http_allow_hosts: {problem}"));
        }
        let harness = &config.harness;
        if let Some(url) = &harness.searxng_url {
            let parsed = url::Url::parse(url.trim()).map_err(|error| format!("harness.searxng_url: {error}"))?;
            if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
                return Err("harness.searxng_url must be an http or https URL".to_string());
            }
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
        let arbiter = &config.arbiter;
        if arbiter.min_hold_seconds > arbiter.max_hold_seconds {
            return Err("arbiter: min_hold_seconds is longer than max_hold_seconds".to_string());
        }
        if !(5..=3600).contains(&arbiter.lease_seconds) || arbiter.max_hold_seconds > 24 * 3600 {
            return Err("arbiter: lease_seconds is 5 to 3600 and max_hold_seconds at most a day".to_string());
        }
        let files = &config.files;
        if files.total_mb == 0 || files.max_file_mb == 0 || files.memo_mb == 0 || files.max_file_mb > files.total_mb {
            return Err("files: total_mb, max_file_mb and memo_mb are more than 0, and max_file_mb is not more than total_mb".to_string());
        }
        if files.uploads_per_token == 0 || files.spool_bytes() < files.max_file_bytes() || files.spool_bytes_per_token() < files.max_file_bytes() {
            return Err("files: uploads_per_token is more than 0, and spool_mb and spool_mb_per_token are at least max_file_mb (one file must fit)".to_string());
        }
        if files.files_per_owner == 0 {
            return Err("files: files_per_owner is more than 0".to_string());
        }
        if files.upload_idle_seconds == 0 {
            return Err("files: upload_idle_seconds is more than 0".to_string());
        }
        let upscale = &config.upscale;
        for path in [&upscale.binary, &upscale.model_dir, &upscale.helper].into_iter().flatten() {
            if !path.is_absolute() {
                return Err("upscale: binary, model_dir and helper are absolute paths".to_string());
            }
        }
        if upscale.tile_sizes.as_ref().is_some_and(|sizes| sizes.is_empty() || sizes.iter().any(|size| *size == 0 || *size > UPSCALE_TILE_MAX)) {
            return Err(format!("upscale: tile_sizes is a list of sizes from 1 to {UPSCALE_TILE_MAX}"));
        }
        if upscale.max_megapixels.is_some_and(|megapixels| megapixels == 0 || megapixels > UPSCALE_MEGAPIXELS_MAX) {
            return Err(format!("upscale: max_megapixels is 1 to {UPSCALE_MEGAPIXELS_MAX}"));
        }
        if upscale.vram_mb == Some(0) {
            return Err("upscale: vram_mb is more than 0 (the arbiter would take the upscaler for free)".to_string());
        }
        if let Some(url) = config.search.searxng_url.take().map(|url| url.trim().trim_end_matches('/').to_string()).filter(|url| !url.is_empty()) {
            let parsed = url::Url::parse(&url).map_err(|error| format!("search.searxng_url: {error}"))?;
            // The router adds `/search` and the words as the query: the URL is where SearXNG's paths start.
            if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() || parsed.query().is_some() || parsed.fragment().is_some() {
                return Err("search.searxng_url must be an http or https URL without a query".to_string());
            }
            config.search.searxng_url = Some(url);
        }
        if !(1..=SEARCH_TIMEOUT_MAX).contains(&config.search.timeout_seconds) {
            return Err(format!("search: timeout_seconds is 1 to {SEARCH_TIMEOUT_MAX}"));
        }
        for (group, device) in &config.groups {
            if group.trim().is_empty() || device.vram_mb == Some(0) {
                return Err(format!("groups.{group}: a name, and a vram_mb that is more than 0"));
            }
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_read_and_a_public_url_is_tidied() {
        let config = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/var/lib/ai-router\"\npublic_url = \"https://ai.example.com/\"\n").unwrap();
        assert_eq!(config.listen.port(), 8700);
        assert_eq!(config.data_dir, Path::new("/var/lib/ai-router"));
        assert_eq!(config.public_url.as_deref(), Some("https://ai.example.com"));
        let bare = Config::parse("listen = \"[::1]:8700\"\ndata_dir = \"/d\"").unwrap();
        assert_eq!(bare.public_url, None);
        assert_eq!(bare.admin_ui_dir, None, "no screen unless the file names its files");
        let with_screen = Config::parse("listen = \"[::1]:8700\"\ndata_dir = \"/d\"\nadmin_ui_dir = \"/srv/admin/dist\"").unwrap();
        assert_eq!(with_screen.admin_ui_dir.as_deref(), Some(Path::new("/srv/admin/dist")));
    }

    /// What else the converters and the MCP servers do not see is written as plain
    /// absolute paths; anything else stops the start (RS-4).
    /// The turn's trace goes under the data directory unless the file says another place (not
    /// the shared `/tmp`), and a stdio MCP server is started with the router's environment
    /// taken out of its own (RS-18, RS-22).
    #[test]
    fn the_trace_is_kept_in_the_data_directory_and_the_environment_is_named() {
        let head = "listen = \"127.0.0.1:8700\"\ndata_dir = \"/var/lib/ai-router\"\n";
        let config = Config::parse(head).unwrap();
        assert_eq!(config.harness.trace.path.as_deref(), Some(Path::new("/var/lib/ai-router/chat-trace.log")));
        let own = Config::parse(&format!("{head}[harness.trace]\npath = \"/srv/trace.log\"")).unwrap();
        assert_eq!(own.harness.trace.path.as_deref(), Some(Path::new("/srv/trace.log")));
        let deployment = config.harness.deployment(Duration::from_secs(60), Vec::new());
        assert!(deployment.environment_names.iter().any(|name| name == "PATH"), "the process's variables are named, so that `env -u` takes them out: {:?}", deployment.environment_names);
        assert_eq!(deployment.trace.path, Path::new("/var/lib/ai-router/chat-trace.log"));
    }

    /// The hosts a read may reach unasked are names and `*.` names of two labels or more; one that would be every site
    /// stops the start (RS-17).
    #[test]
    fn the_allowed_hosts_are_not_every_site() {
        let head = "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[turns]\n";
        assert!(Config::parse(&format!("{head}http_allow_hosts = \"example.com, *.docs.example.org\"")).is_ok());
        for bad in ["*", "*.com", "com", "ex*.com"] {
            let error = Config::parse(&format!("{head}http_allow_hosts = \"{bad}\"")).unwrap_err();
            assert!(error.contains("http_allow_hosts"), "{bad}: {error}");
        }
    }

    #[test]
    fn the_places_to_hide_are_plain_absolute_paths() {
        let head = "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n";
        let config = Config::parse(&format!("{head}hide_paths = [\"/var/lib/ai-router-state\", \"/mnt\"]")).unwrap();
        assert_eq!(config.hide_paths, [Path::new("/var/lib/ai-router-state"), Path::new("/mnt")]);
        assert!(Config::parse(head).unwrap().hide_paths.is_empty());
        for bad in ["\"relative\"", "\"/a/../b\"", "\"/a/./b\"", "\"/a\\nb\""] {
            let error = Config::parse(&format!("{head}hide_paths = [{bad}]")).unwrap_err();
            assert!(error.contains("hide_paths"), "{bad}: {error}");
        }
    }

    #[test]
    fn the_arbiters_numbers_and_the_groups_devices_are_read() {
        let bare = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"").unwrap();
        assert_eq!(bare.arbiter, ArbiterConfig::default());
        assert_eq!((bare.arbiter.margin_bytes(), bare.arbiter.min_hold(), bare.arbiter.max_hold()), (512 << 20, Duration::from_secs(180), Duration::from_secs(1200)));
        assert!(bare.groups.is_empty());
        let text = "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[arbiter]\nmargin_mb = 1024\n[groups.gpu1]\nvram_mb = 12288\n[groups.gpu2]\ngpu_index = 1\n";
        let config = Config::parse(text).unwrap();
        assert_eq!(config.arbiter.margin_bytes(), 1024 << 20);
        assert_eq!((bare.arbiter.embedding_bytes(), config.arbiter.embedding_bytes()), (1024 << 20, 1024 << 20));
        let cpu = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[arbiter]\nembedding_mb = 0\n").unwrap();
        assert_eq!(cpu.arbiter.embedding_bytes(), 0, "an embedding server on the CPU takes none of the group's memory");
        assert_eq!(config.groups["gpu1"], GroupConfig { vram_mb: Some(12288), gpu_index: None });
        assert_eq!(config.groups["gpu2"], GroupConfig { vram_mb: None, gpu_index: Some(1) });
    }

    #[test]
    fn the_file_stores_numbers_are_read() {
        let bare = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"").unwrap();
        assert_eq!(bare.files, FilesConfig::default());
        assert_eq!((bare.files.total_bytes(), bare.files.max_file_bytes(), bare.files.memo_bytes()), (20 << 30, 1 << 30, 64 << 20));
        assert_eq!(bare.files.upload_idle(), Duration::from_secs(60));
        let set = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\ntotal_mb = 100\nmax_file_mb = 10\nupload_idle_seconds = 5\n").unwrap();
        assert_eq!((set.files.total_mb, set.files.max_file_mb, set.files.memo_mb, set.files.upload_idle()), (100, 10, 64, Duration::from_secs(5)));
        // One token's share of what is being received: a quarter of it all, and at least one file of the largest size.
        assert_eq!((bare.files.spool_bytes(), bare.files.spool_bytes_per_token(), bare.files.files_per_owner), (4 << 30, 1 << 30, 10_000));
        assert_eq!(set.files.spool_bytes_per_token(), 10 << 20);
        let wide = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\nmax_file_mb = 10\nspool_mb = 400\n").unwrap();
        assert_eq!(wide.files.spool_bytes_per_token(), 100 << 20);
        let narrow = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\nmax_file_mb = 10\nspool_mb = 20\n").unwrap();
        assert_eq!(narrow.files.spool_bytes_per_token(), 10 << 20, "one file of the largest size fits");
        let given = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\nspool_mb_per_token = 2048\nfiles_per_owner = 50\n").unwrap();
        assert_eq!((given.files.spool_bytes_per_token(), given.files.files_per_owner), (2 << 30, 50));
    }

    #[test]
    fn the_upscalers_places_and_limits_are_read() {
        let bare = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"").unwrap();
        assert_eq!(bare.upscale, UpscaleConfig::default());
        let text = "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[upscale]\nbinary = \"/opt/r/realesrgan\"\nmodel_dir = \"/opt/r/models\"\nhelper = \"/opt/b/ai_router_image\"\ntile_sizes = [64, 32]\nmax_megapixels = 8\nvram_mb = 2048\n";
        let set = Config::parse(text).unwrap().upscale;
        assert_eq!((set.vram_mb, set.vram_bytes()), (Some(2048), 2048 << 20));
        assert_eq!(bare.upscale.vram_bytes(), UpscaleConfig::DEFAULT_VRAM_MB << 20, "an estimate when the file says nothing");
        assert_eq!((set.binary.as_deref(), set.model_dir.as_deref(), set.helper.as_deref()), (Some(Path::new("/opt/r/realesrgan")), Some(Path::new("/opt/r/models")), Some(Path::new("/opt/b/ai_router_image"))));
        assert_eq!((set.tile_sizes, set.max_megapixels), (Some(vec![64, 32]), Some(8)));
    }

    /// The search's SearXNG: none unless the file names one, tidied of its last `/`, an http or
    /// https URL that may have a path (an operator's own SearXNG behind a prefix) and no query.
    #[test]
    fn the_searchs_searxng_is_read() {
        let head = "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n";
        let bare = Config::parse(head).unwrap();
        assert_eq!(bare.search, SearchConfig::default());
        assert_eq!((bare.search.searxng_url.as_deref(), bare.search.timeout()), (None, Duration::from_secs(20)));
        let set = Config::parse(&format!("{head}[search]\nsearxng_url = \" http://127.0.0.1:8080/ \"\ntimeout_seconds = 5\n")).unwrap().search;
        assert_eq!((set.searxng_url.as_deref(), set.timeout_seconds), (Some("http://127.0.0.1:8080"), 5));
        let prefixed = Config::parse(&format!("{head}[search]\nsearxng_url = \"https://search.example.com/searx/\"\n")).unwrap().search;
        assert_eq!(prefixed.searxng_url.as_deref(), Some("https://search.example.com/searx"));
        assert_eq!(Config::parse(&format!("{head}[search]\nsearxng_url = \"\"\n")).unwrap().search.searxng_url, None, "a blank URL is none");
        for bad in ["searxng_url = \"ftp://x\"", "searxng_url = \"127.0.0.1:8080\"", "searxng_url = \"http://x/?q=1\"", "searxng_url = \"http://x/#a\"", "timeout_seconds = 0", "timeout_seconds = 121", "url = \"http://x\""] {
            let error = Config::parse(&format!("{head}[search]\n{bad}\n")).unwrap_err();
            assert!(error.contains("search") || error.contains("unknown field"), "{bad}: {error}");
        }
    }

    #[test]
    fn a_file_that_is_not_what_it_should_be_is_refused() {
        for bad in [
            "data_dir = \"/d\"",
            "listen = \"127.0.0.1:8700\"",
            "listen = \"127.0.0.1\"\ndata_dir = \"/d\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"relative/dir\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\npublic_url = \"ftp://x\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\nadmin_ui_dir = \"dist\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\nlisten_on = \"x\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[arbiter]\nmin_hold_seconds = 60\nmax_hold_seconds = 10",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[arbiter]\nlease_seconds = 1",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[arbiter]\nwindows = 3",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[groups.gpu1]\nvram_mb = 0",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\nmax_file_mb = 100\ntotal_mb = 10",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\nmemo_mb = 0",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\nupload_idle_seconds = 0",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\nspool_mb_per_token = 100",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[files]\nfiles_per_owner = 0",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[upscale]\nbinary = \"relative/realesrgan\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[upscale]\ntile_sizes = []",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[upscale]\ntile_sizes = [0]",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[upscale]\nmax_megapixels = 0",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[upscale]\nmax_megapixels = 101",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[upscale]\nvram_mb = 0",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\n[upscale]\ncpu = true",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad:?} was taken");
        }
    }
}
