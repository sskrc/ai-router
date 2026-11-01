use super::*;

#[derive(Debug, Clone)]
pub struct McpToolMapping {
    /// The name the model sees (`mcp__<server>__<tool>`, with the suffix a
    /// taken name gets): what a policy's `tools` names.
    pub exposed_name: String,
    pub server: String,
    pub tool: String,
    pub kind: String,
    pub require_approval: bool,
    /// The server's `readOnlyHint` for the tool (a meta-tool of the host is not).
    pub read_only: bool,
}
use rag_core::tool_policy::{mcp_provider, ToolPolicy};
use rust_mcp_sdk::error::McpSdkError;
use rust_mcp_sdk::TransportError;
use sha1::{Digest, Sha1};


/// The MCP host's state for `/ai/status` and the chat's metadata
/// (security-review-2026-10-06.md SR-24). Everyone gets the server names, the
/// counts and the errors, with the URLs in them taken out. The servers'
/// definitions (command, args, env, url, headers), where an admin may have
/// put a connection string or a key under any name, go to an admin only:
/// hiding values by their key's name left `args` and URLs in plain view.
pub async fn mcp_host_status(host: &Arc<McpHost>, admin: bool) -> Value {
    host.status(admin).await
}

pub fn mcp_structured_content(raw: &Value, structured: Option<Map<String, Value>>) -> Option<Value> {
    structured.map(Value::Object).or_else(|| {
        raw.get("structuredContent")
            .or_else(|| raw.get("structured_content"))
            .and_then(Value::as_object)
            .cloned()
            .map(Value::Object)
    })
}

pub fn mcp_tool_content(content_parts: &[String], structured: Option<&Value>, raw: &Value) -> String {
    let content = content_parts.join("\n").trim().to_string();
    if !content.is_empty() {
        return content;
    }
    if let Some(summary) = structured
        .and_then(|value| value.get("summary"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        return summary.to_string();
    }
    if let Some(structured) = structured {
        if !structured.is_null() {
            return serde_json::to_string_pretty(structured)
                .unwrap_or_else(|_| "MCP tool completed.".to_string());
        }
    }
    serde_json::to_string_pretty(raw).unwrap_or_else(|_| "MCP tool completed.".to_string())
}

pub fn mcp_clean_text(value: Option<&Value>, limit: usize) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    trim_text(&normalize_whitespace(&text), limit)
}

pub fn mcp_field_any(obj: &Map<String, Value>, keys: &[&str], limit: usize) -> String {
    keys.iter()
        .find_map(|key| {
            let text = mcp_clean_text(obj.get(*key), limit);
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        })
        .unwrap_or_default()
}

pub fn mcp_visible_images(structured: Option<&Value>) -> Vec<Value> {
    let Some(images) = structured
        .and_then(|value| value.get("images"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut visible = Vec::new();
    let mut seen = HashSet::new();
    for image in images {
        let Some(obj) = image.as_object() else {
            continue;
        };
        let image_url = mcp_field_any(
            obj,
            &["image_url", "img_src", "thumbnail_url", "thumbnail"],
            500,
        );
        let thumbnail_url = mcp_field_any(obj, &["thumbnail_url", "thumbnail"], 500);
        let page_url = mcp_field_any(obj, &["page_url", "url"], 500);
        if image_url.is_empty() && thumbnail_url.is_empty() {
            continue;
        }

        let key = if !image_url.is_empty() {
            image_url.clone()
        } else if !thumbnail_url.is_empty() {
            thumbnail_url.clone()
        } else {
            page_url.clone()
        };
        if !seen.insert(key) {
            continue;
        }

        let final_image_url = if image_url.is_empty() {
            thumbnail_url.clone()
        } else {
            image_url.clone()
        };
        let final_thumbnail_url = if thumbnail_url.is_empty() {
            final_image_url.clone()
        } else {
            thumbnail_url
        };
        let mut item = Map::new();
        item.insert(
            "title".to_string(),
            Value::String(mcp_field_any(obj, &["title", "label"], 160)),
        );
        item.insert("image_url".to_string(), Value::String(final_image_url));
        item.insert(
            "thumbnail_url".to_string(),
            Value::String(final_thumbnail_url),
        );
        if !page_url.is_empty() {
            item.insert("page_url".to_string(), Value::String(page_url));
        }
        let engine = mcp_field_any(obj, &["engine"], 40);
        if !engine.is_empty() {
            item.insert("engine".to_string(), Value::String(engine));
        }
        let category = mcp_field_any(obj, &["category"], 40);
        if !category.is_empty() {
            item.insert("category".to_string(), Value::String(category));
        }
        visible.push(Value::Object(item));
        if visible.len() >= 12 {
            break;
        }
    }
    visible
}

#[derive(Debug, Clone)]
pub struct McpServerSpec {
    pub name: String,
    pub transport: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub url: String,
    pub headers: HashMap<String, String>,
    pub allow_tools: HashSet<String>,
    pub deny_tools: HashSet<String>,
    pub expose_resources: bool,
    pub expose_prompts: bool,
    pub require_approval: bool,
    /// Tools (by the server's name for them, meta-tools included) that run
    /// without a card although the server asks for one.
    pub auto_approve: HashSet<String>,
}

impl McpServerSpec {
    /// Whether a call of `tool` waits for the user's card. Every MCP tool
    /// does unless the admin's definition lets it go: with no
    /// `requireApproval` it ran at once, and a prompt injection could send
    /// what the chat had read through any tool the server has
    /// (security-review-2026-10-07.md SC-19).
    pub fn requires_approval(&self, tool: &str) -> bool {
        self.require_approval && !self.auto_approve.contains(tool)
    }

    pub fn from_value(server_name: &str, spec: &Value) -> Option<Self> {
        let obj = spec.as_object()?;
        if obj.get("enabled").and_then(Value::as_bool) == Some(false)
            || obj.get("disabled").and_then(Value::as_bool) == Some(true)
        {
            return None;
        }

        let url = field_str(spec, "url")
            .or_else(|| field_str(spec, "endpoint"))
            .unwrap_or("")
            .to_string();
        let mut transport = field_str(spec, "transport")
            .map(str::to_string)
            .unwrap_or_else(|| {
                if url.is_empty() {
                    "stdio".to_string()
                } else {
                    "streamable_http".to_string()
                }
            })
            .replace('-', "_")
            .to_lowercase();
        if transport == "http" {
            transport = "streamable_http".to_string();
        }
        if !matches!(transport.as_str(), "stdio" | "streamable_http" | "sse") {
            return None;
        }

        let command = field_str(spec, "command").unwrap_or("").to_string();
        if transport == "stdio" && command.is_empty() {
            return None;
        }
        if matches!(transport.as_str(), "streamable_http" | "sse") && url.is_empty() {
            return None;
        }

        let allow_tools = value_string_list(
            obj.get("allowTools")
                .or_else(|| obj.get("allow_tools"))
                .or_else(|| obj.get("tools")),
        )
        .into_iter()
        .collect::<HashSet<_>>();
        let deny_tools = value_string_list(obj.get("denyTools").or_else(|| obj.get("deny_tools")))
            .into_iter()
            .collect::<HashSet<_>>();

        Some(Self {
            name: server_name.to_string(),
            transport,
            command,
            args: value_string_list(obj.get("args")),
            env: value_string_map(obj.get("env")),
            url,
            headers: value_string_map(obj.get("headers")),
            allow_tools,
            deny_tools,
            expose_resources: obj
                .get("exposeResources")
                .or_else(|| obj.get("expose_resources"))
                .and_then(Value::as_bool)
                .unwrap_or(true),
            expose_prompts: obj
                .get("exposePrompts")
                .or_else(|| obj.get("expose_prompts"))
                .and_then(Value::as_bool)
                .unwrap_or(true),
            require_approval: obj
                .get("requireApproval")
                .or_else(|| obj.get("require_approval"))
                .and_then(Value::as_bool)
                .unwrap_or(true),
            auto_approve: value_string_list(obj.get("autoApprove").or_else(|| obj.get("auto_approve")))
                .into_iter()
                .collect::<HashSet<_>>(),
        })
    }

    pub fn to_value(&self) -> Value {
        // Sorted: this value goes into `config_signature`, and a set walks in
        // a different order each time it is built (SE-32).
        let mut allow_tools = self.allow_tools.iter().cloned().collect::<Vec<_>>();
        allow_tools.sort();
        let mut deny_tools = self.deny_tools.iter().cloned().collect::<Vec<_>>();
        deny_tools.sort();
        let mut auto_approve = self.auto_approve.iter().cloned().collect::<Vec<_>>();
        auto_approve.sort();
        json!({
            "name": self.name,
            "transport": self.transport,
            "command": self.command,
            "args": self.args,
            "env": self.env,
            "url": self.url,
            "headers": self.headers,
            "allow_tools": allow_tools,
            "deny_tools": deny_tools,
            "expose_resources": self.expose_resources,
            "expose_prompts": self.expose_prompts,
            "require_approval": self.require_approval,
            "auto_approve": auto_approve,
        })
    }
}

#[derive(Clone, Default)]
pub struct AiChatMcpClientHandler {
    pub roots: Vec<Value>,
}

impl AiChatMcpClientHandler {
    pub fn new(roots: Vec<Value>) -> Self {
        Self { roots }
    }
}

#[async_trait::async_trait]
impl rust_mcp_sdk::mcp_client::ClientHandler for AiChatMcpClientHandler {
    async fn handle_list_roots_request(
        &self,
        _params: Option<RequestParams>,
        _runtime: &dyn McpClient,
    ) -> std::result::Result<ListRootsResult, RpcError> {
        Ok(ListRootsResult {
            meta: None,
            roots: self
                .roots
                .iter()
                .filter_map(root_from_value)
                .collect::<Vec<_>>(),
        })
    }
}

pub fn mcp_client_details(roots: &[Value]) -> InitializeRequestParams {
    let mut capabilities = ClientCapabilities::default();
    if !roots.is_empty() {
        capabilities.roots = Some(ClientRoots {
            list_changed: Some(false),
        });
    }
    InitializeRequestParams {
        capabilities,
        client_info: Implementation {
            name: "fs-ai-chat".into(),
            version: "0.1.0".into(),
            title: Some("FS AIChat Rust Client".into()),
            description: Some("Rust AIChat MCP client".into()),
            icons: Vec::new(),
            website_url: None,
        },
        protocol_version: LATEST_PROTOCOL_VERSION.into(),
        meta: None,
    }
}

pub fn create_mcp_client(
    spec: &McpServerSpec,
    deployment: &dyn Deployment,
) -> Result<Arc<rust_mcp_sdk::mcp_client::ClientRuntime>, String> {
    let roots = deployment.mcp_roots();
    let timeout = deployment.mcp_timeout();
    let client_details = mcp_client_details(&roots);
    let handler = AiChatMcpClientHandler::new(roots);
    if spec.transport == "stdio" {
        let (command, args) = stdio_launch(spec, deployment.environment_names(), &deployment.hidden_places())?;
        let transport = StdioTransport::create_with_server_launch(
            command,
            args,
            if spec.env.is_empty() {
                None
            } else {
                Some(spec.env.clone())
            },
            mcp_transport_options(timeout),
        )
        .map_err(|e| e.to_string())?;
        return Ok(client_runtime::create_client(
            rust_mcp_sdk::mcp_client::McpClientOptions {
                client_details,
                transport,
                handler: handler.to_mcp_client_handler(),
                task_store: None,
                server_task_store: None,
                message_observer: None,
            },
        ));
    }
    if spec.transport == "sse" {
        let transport = ClientSseTransport::new(
            &spec.url,
            ClientSseTransportOptions {
                request_timeout: timeout,
                custom_headers: optional_headers(&spec.headers),
                ..ClientSseTransportOptions::default()
            },
        )
        .map_err(|e| e.to_string())?;
        return Ok(client_runtime::create_client(
            rust_mcp_sdk::mcp_client::McpClientOptions {
                client_details,
                transport,
                handler: handler.to_mcp_client_handler(),
                task_store: None,
                server_task_store: None,
                message_observer: None,
            },
        ));
    }
    Ok(client_runtime::with_transport_options(
        client_details,
        StreamableTransportOptions {
            mcp_url: spec.url.clone(),
            request_options: mcp_request_options(&spec.headers, timeout),
        },
        handler,
        None,
        None,
        None,
    ))
}

/// What a stdio MCP server keeps of the backend's environment
/// (security-review-fixes-2026-10-06.md SR-69). The rest is taken out.
pub const STDIO_KEPT_ENV: &[&str] = &["PATH", "HOME", "LANG"];

/// The user a stdio MCP server runs as when the backend is root, and its
/// home (made by the setup, `ensure_mcp_user`). As root, a server (or a
/// package npx fetched for it) that was taken over had the backend's keys in
/// backend.env and /proc, the data directory and the whole host; emptying
/// its environment (SR-69) did not stop that (security-review-2026-10-07.md
/// SC-60).
/// (The user and its home are setup/constants.json's, common::setup_constants.)
#[cfg(not(any(test, feature = "test-support")))]
pub fn mcp_user() -> &'static str {
    rag_core::setup_constants::get().mcp_user.as_str()
}

pub fn mcp_home() -> &'static str {
    rag_core::setup_constants::get().mcp_home.as_str()
}

/// The user the tests become when they run as root, and where they start:
/// rag-mcp and its home are not there before the setup makes them.
#[cfg(any(test, feature = "test-support"))]
pub const MCP_TEST_USER: &str = "nobody";
#[cfg(any(test, feature = "test-support"))]
pub fn mcp_workdir() -> &'static str {
    "/"
}
/// Where a server starts: its home, not the backend's working directory, so
/// that what it writes beside itself stays in a place of its own.
#[cfg(not(any(test, feature = "test-support")))]
pub fn mcp_workdir() -> &'static str {
    mcp_home()
}

/// The uid and gid a stdio MCP server runs as: `None` when this process is
/// not root (nobody to become). Root without the user starts nothing,
/// rather than the server as root.
pub fn mcp_identity() -> Result<Option<(u32, u32)>, String> {
    // SAFETY: no arguments.
    if unsafe { libc::geteuid() } != 0 {
        return Ok(None);
    }
    #[cfg(any(test, feature = "test-support"))]
    let name = MCP_TEST_USER;
    #[cfg(not(any(test, feature = "test-support")))]
    let name = mcp_user();
    let user = users::get_user_by_name(name).ok_or_else(|| {
        format!("the MCP user {name} does not exist (the setup makes it); stdio MCP servers are not run as root")
    })?;
    let (uid, gid) = (user.uid(), user.primary_group_id());
    if uid == 0 || gid == 0 {
        return Err(format!("the MCP user {name} is root's uid or group"));
    }
    Ok(Some((uid, gid)))
}

/// What runs in the server's own mount and IPC namespaces, as root, before
/// [`MCP_USER`] is taken on (SE-41): a `/dev` that holds only the nodes every
/// tool opens (null, zero, full, random, urandom, tty), the links for the
/// descriptors, and a `/dev/shm` of its own, put together in a tmpfs and moved
/// over the container's. The setup attaches the GPU with its nodes open to
/// every uid (`/dev/dri`, `/dev/nvidia*`, `/dev/kfd`), which the lack of groups
/// (`--clear-groups`) does not close, and the GPU is the AI services' too. This
/// is `PrivateDevices=yes` of rag-convert@ and the converters' own `/dev`
/// (converter_sandbox.rs, SE-40); `exec "$@"` is the `setpriv` that follows.
/// A failure of any step ends the shell (`set -e`): the server does not start
/// in the container's `/dev`.
pub const STDIO_PRIVATE_DEV: &str = r#"set -eu
# The places of this machine that the server does not see (the storage of another
# program that lives here): each is covered by an empty tmpfs in this mount
# namespace. They come in RAG_MCP_HIDE, one to a line, and the variable is gone
# before the server is started.
if [ -n "${RAG_MCP_HIDE:-}" ]; then
    list=$RAG_MCP_HIDE
    unset RAG_MCP_HIDE
    old_ifs=$IFS
    IFS='
'
    for place in $list; do
        [ -d "$place" ] || continue
        mount -t tmpfs -o ro,mode=0555,nosuid,nodev,noexec,size=4k,nr_inodes=2 tmpfs "$place"
    done
    IFS=$old_ifs
fi
unset RAG_MCP_HIDE
holder=$(mktemp -d /run/rag-mcp-dev.XXXXXX)
mount -t tmpfs -o mode=0755,nosuid,noexec,size=64k,nr_inodes=64 tmpfs "$holder"
for node in null zero full random urandom tty; do
    [ -e "/dev/$node" ] || continue
    : > "$holder/$node"
    mount --bind "/dev/$node" "$holder/$node"
done
ln -s /proc/self/fd "$holder/fd"
ln -s /proc/self/fd/0 "$holder/stdin"
ln -s /proc/self/fd/1 "$holder/stdout"
ln -s /proc/self/fd/2 "$holder/stderr"
mkdir -m 1777 "$holder/shm"
mount -t tmpfs -o mode=1777,nosuid,nodev,noexec,size=128m tmpfs "$holder/shm"
# The terminals of servers that open a pty: an instance of devpts that is this
# namespace's own (a mount of it is always a new instance), so a server
# allocates its own and sees none of the container's. /dev/ptmx is the
# instance's multiplexer; the group is not set, since the user has no tty
# group (46e).
mkdir -m 755 "$holder/pts"
mount -t devpts -o mode=0600,ptmxmode=0666,max=256,nosuid,noexec devpts "$holder/pts"
ln -s pts/ptmx "$holder/ptmx"
mount --move "$holder" /dev
rmdir "$holder"
# Nothing of the backend's but the three it is given: the descriptors from 3
# up are closed here, as root, before the server is anyone's (a library that
# makes one without close-on-exec would hand it on to a server taken over,
# open-research-priority-fixes-2026-10-26.md). Python closes the range at
# once and starts what follows; a host with no Python goes on without it.
closer='import os, sys, resource
top = min(resource.getrlimit(resource.RLIMIT_NOFILE)[0], 1 << 20)
os.closerange(3, top)
os.execvp(sys.argv[1], sys.argv[1:])'
if [ -x /usr/bin/python3 ]; then
    exec /usr/bin/python3 -I -c "$closer" "$@"
fi
exec "$@""#;

/// What a stdio server is started with: `names` are the variables of the
/// backend's environment, which are taken out of the server's own.
/// The command line that starts a stdio MCP server with only
/// `STDIO_KEPT_ENV` and the definition's own `env`
/// (security-review-fixes-2026-10-06.md SR-69). rust-mcp-transport adds the `env`
/// to the backend's whole environment, which holds FS_INTERNAL_API_TOKEN and
/// the other secrets of backend.env, and has no way to clear it. So the
/// server is started through `env -u NAME ...` for every other variable. Only
/// names go on the command line: the definition's values still travel in the
/// environment, out of `ps`.
///
/// As root, it is `env` that runs first, still root, and `setpriv` after it:
/// `env` empties the environment while the process is root's, so what
/// `setpriv` starts, and the server it starts in turn, never had the
/// backend's keys. The other way round (`setpriv`, then `env`), the process
/// that emptied the environment already ran as [`MCP_USER`], with the keys
/// still in its `/proc/<pid>/environ`, which any process of that user could
/// read in the moment before the server was started (security-review-2026-10-10.md
/// SD-64). `setpriv` drops to [`MCP_USER`]: no other groups, no new
/// privileges, its own home (SC-60). Between them, `unshare` gives the server
/// a mount namespace and an IPC namespace of its own, and a `/dev` without the
/// GPU's nodes ([`STDIO_PRIVATE_DEV`], SE-41).
pub fn stdio_launch_taking_out(spec: &McpServerSpec, names: Vec<String>) -> Result<(String, Vec<String>), String> {
    stdio_launch(spec, names, &[])
}

/// [`stdio_launch_taking_out`] with `hidden`: directories (absolute, one to a
/// line when written, so none has a line break) that the server does not see in
/// its own mount namespace, as the converters do not
/// (ai-router-security-review-2026-11-01.md RS-4). Also, as root, the server is in
/// a PID namespace of its own with its own `/proc`: it sees no other server's
/// processes, so it cannot read another server's environment or signal it
/// (RS-5), and it is killed with the `unshare` that started it
/// (`--kill-child`), which the namespace's init would otherwise outlive.
pub fn stdio_launch(spec: &McpServerSpec, mut names: Vec<String>, hidden: &[std::path::PathBuf]) -> Result<(String, Vec<String>), String> {
    let identity = mcp_identity()?;
    let found = |path: &'static str, name: &'static str| {
        if std::path::Path::new(path).exists() { path } else { name }
    };
    let mut args = Vec::new();
    names.sort();
    for name in names {
        if STDIO_KEPT_ENV.contains(&name.as_str()) || spec.env.contains_key(&name) || name.contains('=') {
            continue;
        }
        args.push("-u".to_string());
        args.push(name);
    }
    if let Some((uid, gid)) = identity {
        args.push(format!("--chdir={}", mcp_workdir()));
        args.push("--".to_string());
        args.push(format!("HOME={}", mcp_home()));
        let hidden: Vec<String> = hidden.iter().map(|place| place.to_string_lossy().to_string()).filter(|place| place.starts_with('/') && !place.contains(['\n', '\0'])).collect();
        if !hidden.is_empty() {
            args.push(format!("RAG_MCP_HIDE={}", hidden.join("\n")));
        }
        args.extend([
            found("/usr/bin/unshare", "unshare").to_string(),
            "--mount".to_string(),
            "--ipc".to_string(),
            "--pid".to_string(),
            "--fork".to_string(),
            "--kill-child".to_string(),
            "--mount-proc".to_string(),
            "--propagation=private".to_string(),
            "--".to_string(),
            found("/bin/sh", "sh").to_string(),
            "-c".to_string(),
            STDIO_PRIVATE_DEV.to_string(),
            "rag-mcp-dev".to_string(),
            found("/usr/bin/setpriv", "setpriv").to_string(),
            format!("--reuid={uid}"),
            format!("--regid={gid}"),
            "--clear-groups".to_string(),
            "--no-new-privs".to_string(),
            "--".to_string(),
        ]);
    } else {
        args.push("--".to_string());
    }
    args.push(spec.command.clone());
    args.extend(spec.args.iter().cloned());
    Ok((found("/usr/bin/env", "env").to_string(), args))
}

/// The stdio servers being run, and the sweep of what they leave. A server
/// (or a package npx fetched for it) that was taken over could leave a
/// process behind, as [`MCP_USER`], to wait for the next server's start and
/// read what that one had (security-review-2026-10-10.md SD-64). All the
/// servers share the one user, so the sweep waits for the last of them to be
/// done: the count and the sweep are under one lock, so a server starting
/// cannot be swept before it has begun.
pub static STDIO_RUNS: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

#[cfg(any(test, feature = "test-support"))]
pub static STDIO_SWEEPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// One stdio server's call, from before its client is made until after it is
/// dropped. Declare it before the client: locals drop in reverse order.
pub struct StdioRun(bool);

impl StdioRun {
    pub fn begin(spec: &McpServerSpec) -> StdioRun {
        // Only a server that runs as the MCP user (the backend is root) is
        // swept for: there is no one to sweep otherwise.
        let swept = spec.transport == "stdio" && matches!(mcp_identity(), Ok(Some(_)));
        if swept {
            *STDIO_RUNS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
        }
        StdioRun(swept)
    }
}

impl Drop for StdioRun {
    fn drop(&mut self) {
        if !self.0 {
            return;
        }
        let mut runs = STDIO_RUNS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *runs = runs.saturating_sub(1);
        if *runs == 0 {
            sweep_stdio_processes();
        }
    }
}

/// Kill what the MCP user left running (the tests only count it: it is a
/// shared user there, `nobody`, and the other tests run as it too).
pub fn sweep_stdio_processes() {
    #[cfg(any(test, feature = "test-support"))]
    {
        STDIO_SWEEPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    #[cfg(not(any(test, feature = "test-support")))]
    if let Ok(Some((uid, gid))) = mcp_identity() {
        sweep_processes_of(uid, gid);
    }
}

/// Kill every process of `uid`: `kill -9 -1` as that user reaches them all,
/// the ones that left their process group too.
pub fn sweep_processes_of(uid: u32, gid: u32) {
    let mut command = std::process::Command::new("/usr/bin/setpriv");
    command
        .args([&format!("--reuid={uid}"), &format!("--regid={gid}"), "--clear-groups", "--no-new-privs", "--"])
        // The shell's own `kill`: procps' reads `-1` as an option.
        .args(["/bin/sh", "-c", "kill -9 -1"])
        .env_clear()
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let _ = rag_core::process::run_blocking(command, Duration::from_secs(10));
}

pub fn mcp_transport_options(timeout: Duration) -> TransportOptions {
    TransportOptions {
        timeout,
        ..TransportOptions::default()
    }
}

pub fn mcp_request_options(headers: &HashMap<String, String>, timeout: Duration) -> RequestOptions {
    RequestOptions {
        request_timeout: timeout,
        custom_headers: optional_headers(headers),
        ..RequestOptions::default()
    }
}

pub fn optional_headers(headers: &HashMap<String, String>) -> Option<HashMap<String, String>> {
    if headers.is_empty() {
        None
    } else {
        Some(headers.clone())
    }
}

/// The roots of `text` (the shape of an environment's `AI_MCP_ROOTS_JSON`: a
/// list of `{uri | path, name}`, or `{roots: [...]}`), as `{uri, name}`.
pub fn roots_from_text(text: &str) -> Vec<Value> {
    let Ok(value) = serde_json::from_str::<Value>(text.trim()) else {
        return Vec::new();
    };
    let items = value
        .as_array()
        .cloned()
        .or_else(|| value.get("roots").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    items
        .into_iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let mut uri = obj
                .get("uri")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_string();
            let path = obj
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if uri.is_empty() && !path.is_empty() {
                uri = path_to_file_uri(path)?;
            }
            if uri.is_empty() {
                return None;
            }
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or(&uri)
                .to_string();
            Some(json!({"uri": uri, "name": name}))
        })
        .collect()
}

pub fn root_from_value(value: &Value) -> Option<Root> {
    Some(Root {
        meta: None,
        name: value
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string),
        uri: value.get("uri")?.as_str()?.to_string(),
    })
}

pub fn path_to_file_uri(path: &str) -> Option<String> {
    let expanded = expand_user_path(path);
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir().ok()?.join(expanded)
    };
    let resolved =
        std::fs::canonicalize(&absolute).unwrap_or_else(|_| lexical_normalize_path(absolute));
    url::Url::from_file_path(resolved)
        .ok()
        .map(|url| url.to_string())
}

pub fn expand_user_path(path: &str) -> std::path::PathBuf {
    if path == "~" {
        if let Some(home) = rag_core::data_dir::home() {
            return home;
        }
    }
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = rag_core::data_dir::home() {
            return home.join(rest);
        }
    }
    std::path::PathBuf::from(path)
}

pub fn lexical_normalize_path(path: std::path::PathBuf) -> std::path::PathBuf {
    let mut normalized = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            std::path::Component::RootDir => normalized.push(std::path::MAIN_SEPARATOR.to_string()),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            std::path::Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}


pub fn value_string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(config_value_to_string)
                .filter(|value| !value.trim().is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

pub fn value_string_map(value: Option<&Value>) -> HashMap<String, String> {
    value
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), config_value_to_string(value)))
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default()
}

pub fn config_value_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn extract_servers(raw: &Value) -> HashMap<String, Value> {
    let servers = raw
        .get("mcpServers")
        .or_else(|| raw.get("servers"))
        .and_then(Value::as_object)
        .cloned()
        .or_else(|| raw.as_object().cloned())
        .unwrap_or_default();
    servers
        .into_iter()
        .filter_map(|(server_name, spec)| {
            McpServerSpec::from_value(&server_name, &spec)
                .map(|normalized| (server_name, normalized.to_value()))
        })
        .collect()
}

pub fn duplicate_tool_suffix(server_name: &str, tool_name: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(format!("{server_name}:{tool_name}").as_bytes());
    let digest = hasher.finalize();
    hex::encode(digest).chars().take(8).collect()
}

pub fn redacted_config(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    if is_secret_mcp_key(&key) {
                        (key, Value::String("[REDACTED]".to_string()))
                    } else {
                        (key, redacted_config(value))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(redacted_config).collect()),
        other => other,
    }
}

pub fn is_secret_mcp_key(key: &str) -> bool {
    let lower = key.to_lowercase();
    [
        "secret",
        "token",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "api-key",
        "authorization",
        "cookie",
        "session",
        "credential",
        "client_secret",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// The approval card of an MCP call that waits for the user's click.
pub fn mcp_pending_operation(
    operation_id: &str,
    exposed_name: &str,
    mapping: &McpToolMapping,
    arguments: Value,
) -> Value {
    let shown_arguments = mcp_arguments_for_card(&arguments);
    json!({
        "operation_id": operation_id,
        "kind": "mcp_call",
        // "Always allow" on this card covers this server's tool only, not
        // every MCP tool (security-review-2026-10-06.md SR-66).
        "approval_key": mcp_approval_key(mapping),
        "arguments": {
            "exposed_name": exposed_name,
            "tool_arguments": arguments,
        },
        "target": {
            "path": format!("{}/{}", mapping.server, mapping.tool),
            "name": mapping.tool,
            "server": mapping.server,
            "tool": mapping.tool,
            "kind": mapping.kind,
        },
        "preview": {
            "summary": format!("MCP {} の {} を実行します。", mapping.server, mapping.tool),
            "warning": "外部 MCP server の機能を実行します。送る引数を確かめてください。",
            // What the call sends, for the user to read before the click
            // (security-review-2026-10-06.md SR-26).
            "arguments": shown_arguments,
        }
    })
}

/// What "always allow" remembers for an MCP card: the server and the tool
/// (security-review-2026-10-06.md SR-66). The kind alone (`mcp_call`) is the
/// same for every tool of every server, so one click on a read-only tool let
/// every other one run without a card.
pub fn mcp_approval_key(mapping: &McpToolMapping) -> String {
    format!("mcp_call:{}/{}", mapping.server, mapping.tool)
}

impl McpToolMapping {
    /// Whether the policy lets the tool be offered and run: the server is
    /// its provider, and its public name is what a policy's `tools` names.
    pub fn allowed_by(&self, policy: &ToolPolicy) -> bool {
        policy.allows(&mcp_provider(&self.server), &self.exposed_name)
    }

    /// The error of a call, or of a card's click, of a tool the policy has
    /// taken out: the same call will meet it again.
    pub fn refusal(&self, policy: &ToolPolicy) -> Result<(), ToolError> {
        if self.allowed_by(policy) {
            Ok(())
        } else {
            Err(ToolError::final_error(format!("{} は方針で使えません", self.exposed_name)))
        }
    }
}

/// What the click runs is what the card named (security-review-2026-10-12.md
/// SE-32). The card carries the public name, but the name table is built
/// again (restart, config change, a server that did not answer), and a name
/// can come to mean another server's tool. The card's server, tool, call kind
/// and "always allow" key are compared with what the name means now;
/// anything that differs, or that the card does not say, runs nothing.
pub fn card_matches_mapping(card: &Value, mapping: &McpToolMapping) -> Result<(), String> {
    let target = card.get("target");
    let named = |key: &str| target.and_then(|target| target.get(key)).and_then(Value::as_str);
    // The kind decides which call `execute_named_tool` makes: a server's real
    // `read_resource` tool and its resource-read meta-tool share (server, tool).
    let same = named("server") == Some(mapping.server.as_str())
        && named("tool") == Some(mapping.tool.as_str())
        && named("kind") == Some(mapping.kind.as_str())
        && card.get("approval_key").and_then(Value::as_str) == Some(mcp_approval_key(mapping).as_str());
    if same {
        return Ok(());
    }
    Err(format!(
        "承認したカードの MCP の呼び出し先 ({}/{} [{}]) と、今この公開名が指す先 ({}/{} [{}]) が違うので、実行しません。もう一度呼び出しからやり直してください。",
        named("server").unwrap_or("?"),
        named("tool").unwrap_or("?"),
        named("kind").unwrap_or("?"),
        mapping.server,
        mapping.tool,
        mapping.kind,
    ))
}

/// How much of an MCP call's arguments the card shows.
pub const MCP_CARD_ARGUMENT_CHARS: usize = 20_000;

/// An MCP call's arguments as the approval card shows them
/// (security-review-2026-10-06.md SR-26): indented JSON, with the values of
/// secret-looking keys hidden but their length shown, so a large value
/// under such a key still stands out. Past `MCP_CARD_ARGUMENT_CHARS` the
/// rest is cut, and the card says how much.
pub fn mcp_arguments_for_card(arguments: &Value) -> String {
    fn mask(value: &Value) -> Value {
        match value {
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, value)| {
                        if is_secret_mcp_key(key) {
                            let length = match value {
                                Value::String(text) => text.chars().count(),
                                other => other.to_string().chars().count(),
                            };
                            (key.clone(), Value::String(format!("[伏せ字: {length} 文字]")))
                        } else {
                            (key.clone(), mask(value))
                        }
                    })
                    .collect(),
            ),
            Value::Array(items) => Value::Array(items.iter().map(mask).collect()),
            other => other.clone(),
        }
    }
    let text = serde_json::to_string_pretty(&mask(arguments)).unwrap_or_else(|_| "{}".to_string());
    let total = text.chars().count();
    if total <= MCP_CARD_ARGUMENT_CHARS {
        return text;
    }
    let shown: String = text.chars().take(MCP_CARD_ARGUMENT_CHARS).collect();
    format!("{shown}\n… (残り {} 文字は表示していません)", total - MCP_CARD_ARGUMENT_CHARS)
}

/// `McpHost::status` over a snapshot: the public part, and for an admin the
/// definitions and capabilities as well (security-review-2026-10-06.md SR-24).
pub fn status_value(config: &HashMap<String, Value>, guard: &McpHostState, admin: bool, enabled: bool, roots: usize) -> Value {
    let mut servers = config.keys().cloned().collect::<Vec<_>>();
    servers.sort();
    let errors = guard
        .errors
        .iter()
        .map(|error| {
            if admin {
                return error.clone();
            }
            json!({
                "server": error.get("server").cloned().unwrap_or(Value::Null),
                "error": without_urls(error.get("error").and_then(Value::as_str).unwrap_or("")),
            })
        })
        .collect::<Vec<_>>();
    let mut status = json!({
        "enabled": enabled,
        "configured": !config.is_empty(),
        "servers": servers,
        "tool_count": guard.tools.len(),
        "resource_count": guard.resources.values().map(|v| v.len()).sum::<usize>(),
        "resource_template_count": guard.resource_templates.values().map(|v| v.len()).sum::<usize>(),
        "prompt_count": guard.prompts.values().map(|v| v.len()).sum::<usize>(),
        "root_count": roots,
        "errors": errors,
    });
    if admin {
        if let Some(obj) = status.as_object_mut() {
            obj.insert(
                "capabilities".to_string(),
                redacted_config(json!(guard.capabilities.clone())),
            );
            obj.insert("config".to_string(), redacted_config(json!(config.clone())));
        }
    }
    status
}

#[derive(Clone, Default)]
pub struct McpHostState {
    pub cache_signature: String,
    pub cache_expires_at: Option<Instant>,
    pub tools: Vec<Value>,
    pub tool_map: HashMap<String, McpToolMapping>,
    pub resources: HashMap<String, Vec<Value>>,
    pub resource_templates: HashMap<String, Vec<Value>>,
    pub prompts: HashMap<String, Vec<Value>>,
    pub capabilities: HashMap<String, Value>,
    pub errors: Vec<Value>,
    pub last_config: HashMap<String, Value>,
}

/// The MCP servers' tools, resources and prompts as discovered, the sweep
/// that discovers them, and the connections the sweep and the calls share
/// (ai-router-2026-11-01.md A6). In the chat's state.
pub struct McpHost {
    pub state: tokio::sync::Mutex<McpHostState>,
    /// Held for the duration of a discovery sweep, so that concurrent
    /// callers queue here instead of each starting their own sweep.
    pub refresh_lock: tokio::sync::Mutex<()>,
    /// A server is started once and kept: one connection per server, closed
    /// when nobody has used it for `AI_MCP_IDLE_SECONDS`.
    pub pool: McpPool,
    /// What the machine says (`Deployment`): whether MCP is on, the servers,
    /// the roots, the times.
    pub deployment: Arc<dyn Deployment>,
    /// The tests' own definitions and idle time, so that they do not share
    /// the process's environment.
    #[cfg(any(test, feature = "test-support"))]
    pub config_override: Option<Value>,
    #[cfg(any(test, feature = "test-support"))]
    pub idle_override: Option<Duration>,
}

impl Default for McpHost {
    fn default() -> Self {
        Self::new(Arc::new(FixedDeployment::default()))
    }
}

impl McpHost {
    pub fn new(deployment: Arc<dyn Deployment>) -> Self {
        Self {
            state: tokio::sync::Mutex::new(McpHostState::default()),
            refresh_lock: tokio::sync::Mutex::new(()),
            pool: McpPool::default(),
            deployment,
            #[cfg(any(test, feature = "test-support"))]
            config_override: None,
            #[cfg(any(test, feature = "test-support"))]
            idle_override: None,
        }
    }

    /// A host over `raw` (the shape of `AI_MCP_CONFIG_JSON`) that closes a
    /// connection left alone for `idle`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_config(raw: Value, idle: Duration) -> Self {
        Self { config_override: Some(raw), idle_override: Some(idle), ..Self::default() }
    }

    /// The roots the servers are told of.
    pub fn roots(&self) -> Vec<Value> {
        self.deployment.mcp_roots()
    }

    pub fn enabled(&self) -> bool {
        self.deployment.mcp_enabled()
    }

    pub fn idle_timeout(&self) -> Duration {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(idle) = self.idle_override {
            return idle;
        }
        self.deployment.mcp_idle()
    }

    pub fn load_config(&self) -> HashMap<String, Value> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(raw) = &self.config_override {
            return extract_servers(raw);
        }
        if !self.enabled() {
            return HashMap::new();
        }
        extract_servers(&self.deployment.mcp_servers())
    }

    pub async fn status(self: &Arc<Self>, admin: bool) -> Value {
        // Never discover inline: a sweep starts every configured server and
        // lists its tools, each with a 20s timeout, so a status poll would
        // take that long whenever one is unreachable. Report the cached
        // snapshot and let a background sweep refresh it.
        // The configured set comes from the live config, so it is right even
        // before the first sweep lands; the counts come from the snapshot.
        let config = self.load_config();
        if !self.cache_is_fresh(&self.config_signature(&config)).await {
            self.spawn_refresh();
        }
        let guard = self.state.lock().await;
        status_value(&config, &guard, admin, self.enabled(), self.roots().len())
    }

    /// The tools to offer a turn. An old list is returned at once and a new
    /// one is fetched behind it: a turn does not wait for servers to answer
    /// again. Only while there is no list (the first turn after a start, or
    /// after the definitions changed) does it wait, for the servers asked
    /// together and for `AI_MCP_TIMEOUT_SECONDS` at most. What `policy` takes
    /// out (a server's provider `mcp:<server>`, or a tool by its name) is not
    /// in it.
    pub async fn tool_definitions(self: &Arc<Self>, policy: &ToolPolicy) -> Vec<Value> {
        self.listed().await;
        let guard = self.state.lock().await;
        guard
            .tools
            .iter()
            .filter(|tool| {
                let name = tool.get("name").and_then(Value::as_str).unwrap_or("");
                guard.tool_map.get(name).is_none_or(|mapping| mapping.allowed_by(policy))
            })
            .cloned()
            .collect()
    }

    /// Whether a call of `exposed_name` may run beside other reads: a tool
    /// the server says only reads (`readOnlyHint`) that the admin lets run
    /// without a card. The hint is the server's word, so it counts only for
    /// a tool the admin has already let go unasked (`requireApproval`,
    /// `autoApprove`). Not known while the list is being swapped: not beside.
    pub fn runs_alongside(&self, exposed_name: &str) -> bool {
        self.state.try_lock().is_ok_and(|guard| {
            guard
                .tool_map
                .get(exposed_name)
                .is_some_and(|mapping| mapping.kind == "tool" && mapping.read_only && !mapping.require_approval)
        })
    }

    pub fn config_signature(&self, config: &HashMap<String, Value>) -> String {
        serde_json::to_string(&json!({
            "servers": config,
            "roots": self.roots(),
        }))
        .unwrap_or_default()
    }

    /// True when the cached snapshot still matches the configuration and has
    /// not expired — i.e. a discovery sweep would be redundant.
    pub async fn cache_is_fresh(&self, signature: &str) -> bool {
        let guard = self.state.lock().await;
        guard.cache_signature == signature
            && guard
                .cache_expires_at
                .is_some_and(|expires| expires > Instant::now())
    }

    /// A list for the current definitions: waits for a sweep only when there
    /// is none, and starts one behind an old list.
    pub async fn listed(self: &Arc<Self>) {
        let signature = self.config_signature(&self.load_config());
        let (fresh, known) = {
            let guard = self.state.lock().await;
            let known = guard.cache_signature == signature && guard.cache_expires_at.is_some();
            (known && guard.cache_expires_at.is_some_and(|expires| expires > Instant::now()), known)
        };
        if fresh {
            return;
        }
        if known {
            self.spawn_refresh();
            return;
        }
        self.refresh().await;
    }

    /// Refresh off the request path, so a slow or unreachable MCP server
    /// delays only the next snapshot, never the caller.
    pub fn spawn_refresh(self: &Arc<Self>) {
        let host = self.clone();
        tokio::spawn(async move {
            host.refresh().await;
        });
    }

    pub async fn refresh(&self) {
        let ttl = self.deployment.mcp_cache_ttl();
        let config = self.load_config();
        let signature = self.config_signature(&config);
        if self.cache_is_fresh(&signature).await {
            return;
        }
        let _sweep = self.refresh_lock.lock().await;
        // Another caller may have finished a sweep while we queued for it.
        if self.cache_is_fresh(&signature).await {
            return;
        }
        let mut tools = Vec::new();
        let mut tool_map = HashMap::new();
        let mut resources = HashMap::new();
        let mut resource_templates = HashMap::new();
        let mut prompts = HashMap::new();
        let mut capabilities = HashMap::new();
        let mut errors = Vec::new();
        let owners = plain_name_owners(&config);
        // By name, not in the order the map happens to walk this time.
        let mut ordered = config.iter().collect::<Vec<_>>();
        ordered.sort_by(|a, b| a.0.cmp(b.0));
        // All the servers at once, each for the request timeout at most: the
        // sweep takes as long as the slowest, not the sum.
        let limit = self.deployment.mcp_timeout();
        let answers = futures::future::join_all(ordered.iter().map(|(server_name, spec)| async move {
            let found = tokio::time::timeout(limit, self.discover_server(server_name, (*spec).clone()))
                .await
                .unwrap_or_else(|_| Err(format!("MCP server {server_name} did not answer in {} seconds", limit.as_secs())));
            ((*server_name).clone(), found)
        }))
        .await;
        for (server_name, found) in answers {
            match found {
                Ok(discovered) => {
                    resources.insert(server_name.clone(), discovered.resources);
                    resource_templates.insert(server_name.clone(), discovered.resource_templates);
                    prompts.insert(server_name.clone(), discovered.prompts);
                    capabilities.insert(server_name.clone(), discovered.capabilities);
                    for tool in discovered.tools {
                        register_discovered_tool(&mut tool_map, &mut tools, &server_name, tool, &owners);
                    }
                }
                Err(error) => {
                    errors.push(json!({"server": server_name, "error": error}));
                }
            }
        }
        // A server taken out of the definitions is not kept open.
        self.pool.retain(|name| config.contains_key(name)).await;
        let mut guard = self.state.lock().await;
        guard.cache_signature = signature;
        guard.cache_expires_at = Some(Instant::now() + ttl);
        guard.tools = tools;
        guard.tool_map = tool_map;
        guard.resources = resources;
        guard.resource_templates = resource_templates;
        guard.prompts = prompts;
        guard.capabilities = capabilities;
        guard.errors = errors;
        guard.last_config = config;
    }

    pub async fn discover_server(
        &self,
        server_name: &str,
        spec: Value,
    ) -> Result<DiscoveredServer, String> {
        let spec = McpServerSpec::from_value(server_name, &spec)
            .ok_or_else(|| format!("MCP server {server_name} is disabled or invalid"))?;
        let listing = spec.clone();
        let has_roots = !self.roots().is_empty();
        self.with_client(&spec, true, move |client| {
            let spec = listing.clone();
            async move { list_server(&client, &spec, has_roots).await }
        })
        .await
    }

    /// `op` on the server's open client, which is opened first when there is
    /// none. A connection that is gone (a server that died while nobody used
    /// it, a session the server forgot) is closed and the request goes to a
    /// new one, once: when the request cannot have been taken (`not_delivered`),
    /// or does the same twice with no harm (`idempotent`: a list, a read, a
    /// tool that says it only reads). A request that may have been run is not
    /// sent again.
    pub async fn with_client<T, F, Fut>(&self, spec: &McpServerSpec, idempotent: bool, op: F) -> Result<T, String>
    where
        F: Fn(Arc<rust_mcp_sdk::mcp_client::ClientRuntime>) -> Fut,
        Fut: std::future::Future<Output = Result<T, McpSdkError>>,
    {
        let mut again = false;
        loop {
            let (connection, _in_flight, was_used) = self.pool.acquire(spec, self.idle_timeout(), self.deployment.as_ref()).await?;
            match op(connection.client.clone()).await {
                Ok(value) => {
                    connection.served();
                    return Ok(value);
                }
                Err(error) => {
                    let broken = is_connection_error(&error);
                    if broken {
                        self.pool.discard(&spec.name, &connection).await;
                    }
                    if broken && was_used && !again && (idempotent || not_delivered(&error)) {
                        again = true;
                        continue;
                    }
                    return Err(error.to_string());
                }
            }
        }
    }

    /// A tool in the name table, as a sweep would have put it (the tests of
    /// the loop, which have no server).
    #[cfg(any(test, feature = "test-support"))]
    pub async fn seed_for_test(&self, exposed_name: &str, mapping: McpToolMapping) {
        let mapping = McpToolMapping { exposed_name: exposed_name.to_string(), ..mapping };
        self.state.lock().await.tool_map.insert(exposed_name.to_string(), mapping);
    }

    /// Close every connection (the tests; nothing else ends a host).
    #[cfg(any(test, feature = "test-support"))]
    pub async fn close_all(&self) {
        self.pool.retain(|_| false).await;
    }

    pub async fn call_tool(
        self: &Arc<Self>,
        policy: &ToolPolicy,
        sink: Option<&McpSink<'_>>,
        exposed_name: &str,
        arguments: Value,
    ) -> Result<ToolResult, ToolError> {
        let mapping = self.mapping_for_exposed_name(exposed_name).await?;
        mapping.refusal(policy)?;
        if mapping.require_approval {
            let operation_id = Uuid::new_v4().simple().to_string();
            let pending = mcp_pending_operation(&operation_id, exposed_name, &mapping, arguments);
            return Ok(ToolResult::pending(
                exposed_name,
                &operation_id,
                0,
                "MCP tool の実行にはユーザー確認が必要です。".to_string(),
                pending,
            ));
        }
        Ok(self.execute_named_tool(&mapping, arguments, sink).await?)
    }

    pub async fn mapping_for_exposed_name(self: &Arc<Self>, exposed_name: &str) -> Result<McpToolMapping, String> {
        self.listed().await;
        let guard = self.state.lock().await;
        guard
            .tool_map
            .get(exposed_name)
            .cloned()
            .ok_or_else(|| format!("Unknown MCP tool: {exposed_name}"))
    }

    pub async fn execute_operation(
        self: &Arc<Self>,
        policy: &ToolPolicy,
        operation: Value,
        sink: Option<&McpSink<'_>>,
    ) -> Result<Value, ToolError> {
        self.listed().await;
        let kind = field_str(&operation, "kind").ok_or_else(|| "kind is required".to_string())?;
        let args = operation
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let mapping = {
            let guard = self.state.lock().await;
            guard
                .tool_map
                .values()
                .find(|m| m.tool == kind || m.kind == kind)
                .cloned()
        };
        if kind == "mcp_call" {
            let exposed_name = field_str(&args, "exposed_name")
                .ok_or_else(|| "exposed_name is required".to_string())?;
            let tool_arguments = args
                .get("tool_arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            return self
                .execute_mcp_call(
                    policy,
                    exposed_name,
                    tool_arguments,
                    operation.get("preview").cloned(),
                    &operation,
                    sink,
                )
                .await;
        }
        if let Some(mapping) = mapping {
            if mapping.kind == "tool" {
                mapping.refusal(policy)?;
                return Ok(self.execute_named_tool(&mapping, args, sink).await.map(|res| {
                    json!({
                        "context": res.content,
                        "sources": res.sources,
                        "generated": generated_of(&res),
                        "meta": {
                            "operation": "mcp_call",
                            "pending_operation": null,
                            "operation_result": {
                                "server": mapping.server,
                                "tool": mapping.tool,
                            }
                        }
                    })
                })?);
            }
        }
        Err(format!("Unsupported operation kind: {kind}").into())
    }

    pub async fn execute_named_tool(
        &self,
        mapping: &McpToolMapping,
        arguments: Value,
        sink: Option<&McpSink<'_>>,
    ) -> Result<ToolResult, String> {
        let guard = self.state.lock().await;
        let config = guard
            .last_config
            .get(&mapping.server)
            .cloned()
            .unwrap_or_else(|| json!({}));
        drop(guard);
        let spec = McpServerSpec::from_value(&mapping.server, &config)
            .ok_or_else(|| format!("MCP server {} is disabled or invalid", mapping.server))?;
        match mapping.kind.as_str() {
            "resource_read" => {
                field_str(&arguments, "uri").ok_or_else(|| "uri is required".to_string())?;
            }
            "prompt_get" => {
                field_str(&arguments, "name").ok_or_else(|| "name is required".to_string())?;
            }
            _ => {}
        }
        // A tool that says it only reads may be asked again if the
        // connection broke on the way; the others are asked once.
        let idempotent = mapping.kind != "tool" || mapping.read_only;
        let reply = {
            let (mapping, arguments) = (mapping.clone(), arguments.clone());
            self.with_client(&spec, idempotent, move |client| {
                let (mapping, arguments) = (mapping.clone(), arguments.clone());
                async move { request(&client, &mapping, &arguments).await }
            })
            .await?
        };
        let (mut result, media) = result_of_reply(mapping, reply);
        let filed = file_media(sink, media).await;
        if !filed.notes.is_empty() {
            result.content = [result.content.trim_end(), &filed.notes.join("\n")]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
        }
        result.llm_images = filed.llm_images;
        if !filed.generated.is_empty() {
            result.payload = ToolPayload::Generated(GeneratedPayload { generated: filed.generated });
        }
        Ok(result)
    }

    pub async fn execute_mcp_call(
        self: &Arc<Self>,
        policy: &ToolPolicy,
        exposed_name: &str,
        arguments: Value,
        preview: Option<Value>,
        card: &Value,
        sink: Option<&McpSink<'_>>,
    ) -> Result<Value, ToolError> {
        let mapping = self.mapping_for_exposed_name(exposed_name).await?;
        mapping.refusal(policy)?;
        card_matches_mapping(card, &mapping)?;
        let result = self.execute_named_tool(&mapping, arguments, sink).await?;
        let content = result.content.clone();
        let sources = result.sources.clone();
        let operation_result = result.operation_result.clone().unwrap_or_else(|| {
            json!({
                "operation": "mcp_call",
                "mcp": {
                    "server": mapping.server,
                    "tool": mapping.tool,
                    "kind": mapping.kind,
                },
                "content": content.clone(),
            })
        });
        Ok(json!({
            "context": content,
            "sources": sources,
            "generated": generated_of(&result),
            "meta": {
                "operation": "mcp_call",
                "pending_operation": null,
                "operation_result": operation_result,
                "preview": preview.unwrap_or_else(|| json!({})),
            }
        }))
    }
}

/// The files a result put in the conversation, as its card lists them.
pub fn generated_of(result: &ToolResult) -> Vec<Value> {
    match &result.payload {
        ToolPayload::Generated(payload) => payload.generated.clone(),
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// The connections (ai-router-2026-11-01.md A6)
// ---------------------------------------------------------------------------

/// A connection that has been left this long is asked `ping` before it is
/// used again: a server that died meanwhile is found out before the call, not
/// by it.
pub const MCP_PING_AFTER: Duration = Duration::from_secs(10);

/// One server's open client. The stdio process (or the session of an HTTP
/// server) lives as long as this does.
pub struct McpConnection {
    pub client: Arc<rust_mcp_sdk::mcp_client::ClientRuntime>,
    /// After the client, which drops first: what the server leaves behind is
    /// swept once the last of the stdio servers is gone (SD-64).
    pub _run: StdioRun,
    /// The definition it was opened for: a changed one opens a new one.
    pub signature: String,
    /// How long a `ping` is waited for.
    pub ping_limit: Duration,
    pub usage: std::sync::Mutex<ConnectionUse>,
    pub closed: std::sync::atomic::AtomicBool,
}

pub struct ConnectionUse {
    /// The requests in progress. A connection with any is not closed for
    /// being idle.
    pub in_flight: usize,
    pub last_used: Instant,
    /// The requests it has answered: none means it was just opened.
    pub served: u64,
}

/// A request in progress on a connection, until it is dropped.
pub struct InFlight(Arc<McpConnection>);

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut usage = self.0.usage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        usage.in_flight = usage.in_flight.saturating_sub(1);
        usage.last_used = Instant::now();
    }
}

impl McpConnection {
    /// A request starts: the guard, whether the connection had answered
    /// before, and how long it had been left.
    pub fn begin(self: &Arc<Self>) -> (InFlight, bool, Duration) {
        let mut usage = self.usage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let idle_for = usage.last_used.elapsed();
        usage.in_flight += 1;
        (InFlight(self.clone()), usage.served > 0, idle_for)
    }

    pub fn served(&self) {
        self.usage.lock().unwrap_or_else(std::sync::PoisonError::into_inner).served += 1;
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Whether the server answers: any answer of its own does (a server with
    /// no `ping` says so), a connection that is gone or silent does not.
    pub async fn answers(&self) -> bool {
        let limit = self.ping_limit;
        match tokio::time::timeout(limit, self.client.ping(None, Some(limit))).await {
            Ok(Ok(_)) => true,
            Ok(Err(error)) => !is_connection_error(&error),
            Err(_) => false,
        }
    }

    /// Ends the client, and with it the stdio process; what is left of it is
    /// swept when this is dropped and no other stdio server is running.
    pub async fn close(&self) {
        if self.closed.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), self.client.shut_down()).await;
    }
}

/// A server's place in the pool. Held while its connection is made, so that
/// two calls that need it do not start two processes.
#[derive(Default)]
pub struct McpSlot {
    pub live: tokio::sync::Mutex<Option<Arc<McpConnection>>>,
}

#[derive(Default)]
pub struct McpPool {
    pub slots: std::sync::Mutex<HashMap<String, Arc<McpSlot>>>,
}

impl McpPool {
    pub fn slot(&self, name: &str) -> Arc<McpSlot> {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        slots.entry(name.to_string()).or_default().clone()
    }

    /// The server's connection, opened when there is none, for a request to
    /// run on; and whether it had answered before (a request that fails on
    /// such a connection may be put to a new one).
    pub async fn acquire(&self, spec: &McpServerSpec, idle: Duration, deployment: &dyn Deployment) -> Result<(Arc<McpConnection>, InFlight, bool), String> {
        let slot = self.slot(&spec.name);
        for _ in 0..2 {
            let (connection, in_flight, was_used, idle_for) = Self::checkout(&slot, spec, idle, deployment).await?;
            if was_used && idle_for >= MCP_PING_AFTER && !connection.answers().await {
                drop(in_flight);
                self.discard(&spec.name, &connection).await;
                continue;
            }
            return Ok((connection, in_flight, was_used));
        }
        Err(format!("MCP server {} did not answer", spec.name))
    }

    pub async fn checkout(
        slot: &Arc<McpSlot>,
        spec: &McpServerSpec,
        idle: Duration,
        deployment: &dyn Deployment,
    ) -> Result<(Arc<McpConnection>, InFlight, bool, Duration), String> {
        let signature = spec.to_value().to_string();
        let mut live = slot.live.lock().await;
        if let Some(connection) = live.clone() {
            if connection.signature == signature && !connection.is_closed() {
                let (in_flight, was_used, idle_for) = connection.begin();
                return Ok((connection, in_flight, was_used, idle_for));
            }
            // A definition that changed, or a connection that was closed.
            *live = None;
            connection.close().await;
        }
        let connection = connect(spec, signature, deployment).await?;
        let (in_flight, was_used, idle_for) = connection.begin();
        *live = Some(connection.clone());
        watch_idle(slot.clone(), &connection, idle);
        Ok((connection, in_flight, was_used, idle_for))
    }

    /// Takes `connection` out of the pool (if it is still the server's) and
    /// closes it.
    pub async fn discard(&self, name: &str, connection: &Arc<McpConnection>) {
        let slot = self.slot(name);
        {
            let mut live = slot.live.lock().await;
            if live.as_ref().is_some_and(|current| Arc::ptr_eq(current, connection)) {
                *live = None;
            }
        }
        connection.close().await;
    }

    /// Closes the connections of the servers `keep` does not name.
    pub async fn retain(&self, keep: impl Fn(&str) -> bool) {
        let slots = self
            .slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(name, _)| !keep(name))
            .map(|(_, slot)| slot.clone())
            .collect::<Vec<_>>();
        for slot in slots {
            let taken = slot.live.lock().await.take();
            if let Some(connection) = taken {
                connection.close().await;
            }
        }
    }
}

/// A new connection: the process started (or the session opened) and
/// initialized.
pub async fn connect(spec: &McpServerSpec, signature: String, deployment: &dyn Deployment) -> Result<Arc<McpConnection>, String> {
    // Before the client (dropped after it).
    let run = StdioRun::begin(spec);
    let client = create_mcp_client(spec, deployment)?;
    client.clone().start().await.map_err(|error| error.to_string())?;
    Ok(Arc::new(McpConnection {
        client,
        _run: run,
        signature,
        ping_limit: deployment.mcp_timeout().min(Duration::from_secs(5)),
        usage: std::sync::Mutex::new(ConnectionUse { in_flight: 0, last_used: Instant::now(), served: 0 }),
        closed: std::sync::atomic::AtomicBool::new(false),
    }))
}

/// Closes `connection` once it has been left alone for `idle`. The check is
/// made under the slot's lock, where a request takes the connection, so a
/// connection is not closed under one that is taking it. The watcher does not
/// keep the connection alive: one that was closed another way is dropped (and
/// its stdio process swept for) at once, not when the watcher next wakes.
pub fn watch_idle(slot: Arc<McpSlot>, connection: &Arc<McpConnection>, idle: Duration) {
    let weak = Arc::downgrade(connection);
    tokio::spawn(async move {
        loop {
            let wait = {
                let Some(connection) = weak.upgrade() else { return };
                if connection.is_closed() {
                    return;
                }
                let usage = connection.usage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if usage.in_flight > 0 {
                    idle
                } else {
                    idle.saturating_sub(usage.last_used.elapsed())
                }
            };
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
                continue;
            }
            let mut live = slot.live.lock().await;
            let Some(connection) = weak.upgrade() else { return };
            let unused = {
                let usage = connection.usage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                usage.in_flight == 0 && usage.last_used.elapsed() >= idle
            };
            if !unused {
                continue;
            }
            if live.as_ref().is_some_and(|current| Arc::ptr_eq(current, &connection)) {
                *live = None;
            }
            drop(live);
            connection.close().await;
            return;
        }
    });
}

/// A failure of the connection itself, not an answer the server gave: the
/// process is gone, the session expired, the line broke.
pub fn is_connection_error(error: &McpSdkError) -> bool {
    match error {
        McpSdkError::Transport(error) => !matches!(error, TransportError::JsonrpcError(_) | TransportError::Configuration { .. }),
        McpSdkError::Io(_) | McpSdkError::Join(_) => true,
        // The client's own "no transport" after it was shut down; the server's
        // answers are errors with a code and a message of their own.
        McpSdkError::RpcError(error) => error.message.contains("closed") || error.message.contains("does not exist"),
        _ => false,
    }
}

/// A failure that means the request never reached the server: the write that
/// failed, the session that was gone, the connection that was not made.
pub fn not_delivered(error: &McpSdkError) -> bool {
    match error {
        McpSdkError::Transport(error) => matches!(
            error,
            TransportError::SendFailure(_)
                | TransportError::SessionExpired
                | TransportError::FailedToOpenSSEStream(_)
                | TransportError::Io(_)
        ),
        McpSdkError::Io(_) => true,
        McpSdkError::RpcError(error) => error.message.contains("closed") || error.message.contains("does not exist"),
        _ => false,
    }
}

/// One request of a call, on the open client.
pub async fn request(
    client: &rust_mcp_sdk::mcp_client::ClientRuntime,
    mapping: &McpToolMapping,
    arguments: &Value,
) -> Result<McpReply, McpSdkError> {
    Ok(match mapping.kind.as_str() {
        "tool" => McpReply::Tool(
            client
                .request_tool_call(CallToolRequestParams {
                    name: mapping.tool.clone(),
                    arguments: Some(arguments.as_object().cloned().unwrap_or_default()),
                    meta: None,
                    task: None,
                })
                .await?,
        ),
        "resource_read" => McpReply::Resource(
            client
                .request_resource_read(ReadResourceRequestParams {
                    uri: field_str(arguments, "uri").unwrap_or_default().to_string(),
                    meta: None,
                })
                .await?,
        ),
        "prompt_get" => {
            let prompt_args = arguments
                .get("arguments")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            McpReply::Prompt(
                client
                    .request_prompt(GetPromptRequestParams {
                        name: field_str(arguments, "name").unwrap_or_default().to_string(),
                        arguments: if prompt_args.is_empty() {
                            None
                        } else {
                            Some(
                                prompt_args
                                    .into_iter()
                                    .map(|(key, value)| {
                                        let string_value = value
                                            .as_str()
                                            .map(str::to_string)
                                            .unwrap_or_else(|| value.to_string());
                                        (key, string_value)
                                    })
                                    .collect::<BTreeMap<_, _>>(),
                            )
                        },
                        meta: None,
                    })
                    .await?,
            )
        }
        "resource_list" => McpReply::Resources(client.request_resource_list(None).await?),
        "prompt_list" => McpReply::Prompts(client.request_prompt_list(None).await?),
        _ => McpReply::Nothing,
    })
}

/// What the server answered to a call.
pub enum McpReply {
    Tool(rust_mcp_sdk::schema::CallToolResult),
    Resource(rust_mcp_sdk::schema::ReadResourceResult),
    Prompt(rust_mcp_sdk::schema::GetPromptResult),
    Resources(rust_mcp_sdk::schema::ListResourcesResult),
    Prompts(rust_mcp_sdk::schema::ListPromptsResult),
    Nothing,
}

/// The call's result for the model, and the pictures and sounds in it.
pub fn result_of_reply(mapping: &McpToolMapping, reply: McpReply) -> (ToolResult, Vec<McpMedia>) {
    let operation = |content: &str| {
        json!({
            "operation": "mcp_call",
            "mcp": {
                "server": mapping.server,
                "tool": mapping.tool,
                "kind": mapping.kind,
            },
            "content": content,
        })
    };
    let fresh_id = || Uuid::new_v4().simple().to_string();
    match reply {
        McpReply::Tool(tool_result) => {
            let mut raw = serde_json::to_value(&tool_result).unwrap_or_else(|_| json!({}));
            let structured = mcp_structured_content(&raw, tool_result.structured_content.clone());
            let mut content_parts = Vec::new();
            let mut media = Vec::new();
            for item in tool_result.content.iter() {
                if let Ok(text) = item.as_text_content() {
                    content_parts.push(text.text.clone());
                } else if let Ok(image) = item.as_image_content() {
                    media.push(McpMedia { sound: false, mime: image.mime_type.clone(), data: image.data.clone() });
                } else if let Ok(audio) = item.as_audio_content() {
                    media.push(McpMedia { sound: true, mime: audio.mime_type.clone(), data: audio.data.clone() });
                }
            }
            // The bytes go to the conversation's files, not into the raw
            // result that the trace and the card keep.
            strip_media_data(&mut raw);
            let content = if content_parts.is_empty() && !media.is_empty() {
                String::new()
            } else {
                mcp_tool_content(&content_parts, structured.as_ref(), &raw)
            };
            let is_error = tool_result.is_error.unwrap_or(false);
            let mut result = if is_error {
                let mut error = ToolResult::err(&mapping.tool, &fresh_id(), 0, content.clone());
                error.detail = Some(format!("MCP server={} tool={}", mapping.server, mapping.tool));
                error
            } else {
                ToolResult::ok(&mapping.tool, &fresh_id(), 0, content.clone())
            };
            result.images = mcp_visible_images(structured.as_ref());
            result.raw = Some(raw.clone());
            result.operation_result = Some(json!({
                "operation": "mcp_call",
                "mcp": {
                    "server": mapping.server,
                    "tool": mapping.tool,
                    "kind": mapping.kind,
                    "structured_content": structured,
                },
                "content": content,
                "raw": raw,
            }));
            (result, media)
        }
        McpReply::Resource(resource) => {
            let text = serde_json::to_string_pretty(&resource).unwrap_or_else(|_| "resource read".to_string());
            let mut result = ToolResult::ok(&mapping.tool, &fresh_id(), 0, text.clone());
            result.raw = Some(serde_json::to_value(&resource).unwrap_or_else(|_| json!({})));
            result.operation_result = Some(operation(&text));
            (result, Vec::new())
        }
        McpReply::Prompt(prompt) => {
            let text = serde_json::to_string_pretty(&prompt).unwrap_or_else(|_| "prompt get".to_string());
            let mut result = ToolResult::ok(&mapping.tool, &fresh_id(), 0, text.clone());
            result.raw = Some(serde_json::to_value(&prompt).unwrap_or_else(|_| json!({})));
            result.operation_result = Some(operation(&text));
            (result, Vec::new())
        }
        McpReply::Resources(resources) => {
            let text = serde_json::to_string_pretty(&resources).unwrap_or_else(|_| "resource list".to_string());
            (ToolResult::ok(&mapping.tool, &fresh_id(), 0, text), Vec::new())
        }
        McpReply::Prompts(prompts) => {
            let text = serde_json::to_string_pretty(&prompts).unwrap_or_else(|_| "prompt list".to_string());
            (ToolResult::ok(&mapping.tool, &fresh_id(), 0, text), Vec::new())
        }
        McpReply::Nothing => (ToolResult::ok(&mapping.tool, &fresh_id(), 0, "MCP operation executed.".to_string()), Vec::new()),
    }
}

/// What the server listed: tools (with whether each says it only reads),
/// resources and prompts.
pub async fn list_server(
    client: &rust_mcp_sdk::mcp_client::ClientRuntime,
    spec: &McpServerSpec,
    has_roots: bool,
) -> Result<DiscoveredServer, McpSdkError> {
    let server_name = spec.name.as_str();
    let mut tools = Vec::new();
    let mut resources = Vec::new();
    let mut resource_templates = Vec::new();
    let mut prompts = Vec::new();
    let capabilities = json!({
        "tools": client.server_has_tools(),
        "resources": client.server_has_resources(),
        "prompts": client.server_has_prompts(),
        "roots": has_roots,
        "transport": spec.transport,
    });
    if client.server_has_tools().unwrap_or(false) {
        let list = client.request_tool_list(None).await?;
        tools.extend(list.tools.into_iter().filter_map(|tool| {
            let name = tool.name.trim().to_string();
            if name.is_empty() {
                return None;
            }
            if !spec.allow_tools.is_empty() && !spec.allow_tools.contains(&name) {
                return None;
            }
            if spec.deny_tools.contains(&name) {
                return None;
            }
            let read_only = tool.annotations.as_ref().and_then(|annotations| annotations.read_only_hint).unwrap_or(false);
            let desc = tool.description.unwrap_or_default();
            let params = serde_json::to_value(tool.input_schema)
                .unwrap_or_else(|_| json!({"type":"object","properties":{}}));
            Some(json!({
                "name": format!(
                    "mcp__{}__{}",
                    safe_name_with_fallback(server_name, "server"),
                    safe_name_with_fallback(&name, "tool")
                ),
                "description": format!("[MCP:{}] {}", server_name, desc),
                "parameters": params,
                "mcp": {
                    "server": server_name,
                    "requires_approval": spec.requires_approval(&name),
                    "tool": name,
                    "kind": "tool",
                    "read_only": read_only,
                }
            }))
        }));
    }
    if spec.expose_resources && client.server_has_resources().unwrap_or(false) {
        if let Ok(list) = client.request_resource_list(None).await {
            resources.extend(list.resources.into_iter().map(|res| {
                json!({
                    "name": res.name,
                    "description": res.description,
                    "uri": res.uri,
                    "mime_type": res.mime_type,
                })
            }));
        }
        if let Ok(list) = client.request_resource_template_list(None).await {
            resource_templates.extend(list.resource_templates.into_iter().map(|res| {
                json!({
                    "name": res.name,
                    "description": res.description,
                    "uri_template": res.uri_template,
                })
            }));
        }
        tools.extend(resource_tools(server_name, |tool| spec.requires_approval(tool)));
    }
    if spec.expose_prompts && client.server_has_prompts().unwrap_or(false) {
        if let Ok(list) = client.request_prompt_list(None).await {
            prompts.extend(list.prompts.into_iter().map(|prompt| {
                json!({
                    "name": prompt.name,
                    "description": prompt.description,
                })
            }));
        }
        tools.extend(prompt_tools(server_name, |tool| spec.requires_approval(tool)));
    }
    Ok(DiscoveredServer {
        tools,
        resources,
        resource_templates,
        prompts,
        capabilities,
    })
}

// ---------------------------------------------------------------------------
// Pictures and sounds in a result (ai-router-2026-11-01.md A6)
// ---------------------------------------------------------------------------

/// A picture or a sound a tool returned: base64 as the server sent it, and
/// the type it said.
pub struct McpMedia {
    pub sound: bool,
    pub mime: String,
    pub data: String,
}

/// How many pictures and sounds of one result are taken, and how large one
/// may be (decoded).
pub const MCP_MEDIA_FILES: usize = 8;
pub const MCP_MEDIA_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Where an MCP result's pictures and sounds go: the files of the
/// conversation (the message that holds the call, or the card), and, when the
/// turn's row takes images, the model.
pub struct McpSink<'a> {
    pub state: &'a ChatContext,
    pub file_to: Option<&'a FileTo>,
    /// The turn's rows: with them, a picture is shown to the model too.
    pub models: Option<&'a TurnModels>,
}

/// The message of a conversation that the files go under.
#[derive(Debug, Clone)]
pub struct FileTo {
    pub session_id: String,
    pub message_id: String,
}

impl FileTo {
    pub fn of_turn(turn: &TurnRecord) -> Self {
        Self { session_id: turn.session_id.clone(), message_id: turn.assistant_message_id.clone() }
    }
}

/// What came of a result's pictures and sounds.
#[derive(Default)]
pub struct FiledMedia {
    /// The files put in the conversation, as the card lists them.
    pub generated: Vec<Value>,
    /// Pictures for the model: base64 of the copy a converter made.
    pub llm_images: Vec<String>,
    /// Lines for the model, after the result's text.
    pub notes: Vec<String>,
}

/// The base64 of a result's `data` with the bytes taken out: the raw result
/// goes into the trace and the card, which are not for megabytes.
pub fn strip_media_data(raw: &mut Value) {
    let Some(items) = raw.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    for item in items {
        let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "image" | "audio") {
            continue;
        }
        if let Some(object) = item.as_object_mut() {
            let length = object.get("data").and_then(Value::as_str).map(str::len).unwrap_or(0);
            object.insert("data".to_string(), Value::String(format!("[{length} characters of base64 left out]")));
        }
    }
}

/// The type of a sound by its first bytes, whatever the server called it: the
/// stored file is served to the browser as this.
pub fn sniff_audio(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes {
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => Some(("audio/wav", "wav")),
        [b'O', b'g', b'g', b'S', ..] => Some(("audio/ogg", "ogg")),
        [b'f', b'L', b'a', b'C', ..] => Some(("audio/flac", "flac")),
        [b'I', b'D', b'3', ..] => Some(("audio/mpeg", "mp3")),
        [0x1A, 0x45, 0xDF, 0xA3, ..] => Some(("audio/webm", "webm")),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some(("audio/mp4", "m4a")),
        // An MPEG audio frame (layer III) or an ADTS one (layer 0).
        [0xFF, second, ..] if second & 0xE0 == 0xE0 => match (second >> 1) & 3 {
            1 => Some(("audio/mpeg", "mp3")),
            0 => Some(("audio/aac", "aac")),
            _ => None,
        },
        _ => None,
    }
}

/// A result's pictures and sounds, taken into the conversation. A picture is
/// not kept as the server sent it: what is filed, and what the model sees, is
/// the copy a converter made (`image_copy`, SC-25). A sound is filed under
/// the type its bytes say, if they say one of the known; the model is told
/// of it, and not given it.
pub async fn file_media(sink: Option<&McpSink<'_>>, media: Vec<McpMedia>) -> FiledMedia {
    let mut filed = FiledMedia::default();
    if media.is_empty() {
        return filed;
    }
    let Some(sink) = sink else {
        filed.notes.push(format!("(画像・音声 {} 件は、ここでは取り込めません)", media.len()));
        return filed;
    };
    let shows_images = sink.state.chat.deployment.direct_image_input()
        && match sink.models {
            Some(models) => turn_takes_images(sink.state, models).await,
            None => false,
        };
    let total = media.len();
    // Numbered by kind: the first picture and the first sound are each 1.
    let (mut pictures, mut sounds) = (0, 0);
    for item in media.into_iter().take(MCP_MEDIA_FILES) {
        let counter = if item.sound { &mut sounds } else { &mut pictures };
        *counter += 1;
        let number = *counter;
        let what = if item.sound { "音声" } else { "画像" };
        if item.data.len() > MCP_MEDIA_MAX_BYTES / 3 * 4 + 4 {
            filed.notes.push(format!("({what} {number} は大きすぎるので取り込みませんでした)"));
            continue;
        }
        let Ok(bytes) = BASE64_STANDARD.decode(item.data.trim()) else {
            filed.notes.push(format!("({what} {number} は base64 として読めないので取り込みませんでした)"));
            continue;
        };
        if item.sound {
            let Some((mime, extension)) = sniff_audio(&bytes) else {
                filed.notes.push(format!("(音声 {number} ({}) は対応する形式ではないので取り込みませんでした)", item.mime));
                continue;
            };
            let name = format!("mcp-audio-{number}.{extension}");
            match keep(sink, "document", &name, mime, &bytes).await {
                Some(file) => {
                    let reference = super::ports::reference(file["id"].as_str().unwrap_or(""));
                    let hint = sink.state.own.prompt().filed_sound_hint.replace("{reference}", &reference);
                    filed.notes.push(format!(
                        "音声 {name} ({mime}、{} bytes) をチャット欄に出しました ({reference})。音声の中身はモデルには渡していません。{hint}",
                        bytes.len(),
                    ));
                    filed.generated.push(file);
                }
                None => filed.notes.push(format!("(音声 {number} は会話に置けませんでした)")),
            }
            continue;
        }
        let declared = super::ports::sniffed_coder(&bytes)
            .map(|coder| format!("image/{coder}"))
            .unwrap_or_else(|| item.mime.clone());
        let copy = match sink.state.images.copy_bytes(bytes, &declared).await {
            Ok(copy) if copy.bytes.len() <= sink.state.chat.deployment.direct_image_max_bytes() => copy,
            Ok(_) => {
                filed.notes.push(format!("(画像 {number} は変換しても大きすぎるので取り込みませんでした)"));
                continue;
            }
            Err(error) => {
                tracing::warn!(%error, "an MCP picture was not taken");
                filed.notes.push(format!("(画像 {number} は変換できなかったので取り込みませんでした)"));
                continue;
            }
        };
        let name = format!("mcp-image-{number}.jpg");
        if let Some(file) = keep(sink, "image", &name, copy.mime, &copy.bytes).await {
            filed.notes.push(format!(
                "画像 {name} をチャット欄に出しました ({})。",
                super::ports::reference(file["id"].as_str().unwrap_or(""))
            ));
            filed.generated.push(file);
        }
        if shows_images {
            filed.llm_images.push(BASE64_STANDARD.encode(&copy.bytes));
        }
    }
    if total > MCP_MEDIA_FILES {
        filed.notes.push(format!("(画像・音声は {MCP_MEDIA_FILES} 件までなので、残りの {} 件は取り込みませんでした)", total - MCP_MEDIA_FILES));
    }
    if !filed.llm_images.is_empty() {
        filed.notes.push(format!(
            "画像 {} 枚は縮小したコピーをこの結果に直接添付しました。添付画像を自分の目で確認してください。座標や大きさは元の画像のものではないので、言うときは比率で言ってください。",
            filed.llm_images.len()
        ));
    } else if filed.generated.iter().any(|file| file["kind"] == "image") {
        filed.notes.push(sink.state.own.prompt().filed_image_hint);
    }
    filed
}

/// A file put under the message, the bytes first and then the row (a row
/// whose bytes did not land is drawn as a broken picture). `None` when there
/// is no message to put it under or it did not land.
pub async fn keep(sink: &McpSink<'_>, kind: &str, name: &str, mime: &str, bytes: &[u8]) -> Option<Value> {
    let file_to = sink.file_to?;
    let id = Uuid::new_v4().to_string();
    if !sink.state.chat_files.write_bytes(&file_to.session_id, &id, bytes).await {
        return None;
    }
    match sink.state.chat_files.append(&file_to.message_id, Some(&id), kind, name, mime, bytes.len() as i64) {
        Ok(_) => Some(json!({ "id": id, "name": name, "mime": mime, "size": bytes.len(), "kind": kind })),
        Err(error) => {
            tracing::warn!(%error, "an MCP file could not be filed");
            None
        }
    }
}

/// Which server's tools keep a plain public name (SE-32). Public names are
/// `mcp__<safe server>__<safe tool>`, and two configured servers can have the
/// same `<safe server>` ("メール" and "カレンダー" are both "server"). Of
/// those the one with the smallest configured name owns the plain names; the
/// others always get a suffix, whether or not the owner answered this time.
pub fn plain_name_owners(config: &HashMap<String, Value>) -> HashMap<String, String> {
    let mut owners: HashMap<String, String> = HashMap::new();
    for server_name in config.keys() {
        let safe = safe_name_with_fallback(server_name, "server");
        match owners.get(&safe) {
            Some(owner) if owner <= server_name => {}
            _ => {
                owners.insert(safe, server_name.clone());
            }
        }
    }
    owners
}

/// One discovered tool into the name table. A tool whose public name is
/// taken, or whose server does not own its plain names, gets the suffix.
pub fn register_discovered_tool(
    tool_map: &mut HashMap<String, McpToolMapping>,
    tools: &mut Vec<Value>,
    server_name: &str,
    mut tool: Value,
    owners: &HashMap<String, String>,
) {
    let Some(mut name) = tool.get("name").and_then(Value::as_str).map(|s| s.to_string()) else {
        return;
    };
    let metadata = tool.get("mcp").and_then(Value::as_object).cloned().unwrap_or_default();
    let mcp_tool = metadata.get("tool").and_then(Value::as_str).unwrap_or("").to_string();
    let owns_plain = owners
        .get(&safe_name_with_fallback(server_name, "server"))
        .is_none_or(|owner| owner == server_name);
    if !owns_plain || tool_map.contains_key(&name) {
        let suffix = duplicate_tool_suffix(server_name, &mcp_tool);
        name = format!("{name}__{suffix}");
        if let Some(obj) = tool.as_object_mut() {
            obj.insert("name".to_string(), Value::String(name.clone()));
        }
    }
    let mapping = McpToolMapping {
        exposed_name: name.clone(),
        server: metadata.get("server").and_then(Value::as_str).unwrap_or(server_name).to_string(),
        tool: mcp_tool,
        kind: metadata.get("kind").and_then(Value::as_str).unwrap_or("tool").to_string(),
        // Unsaid is asked (SC-19).
        require_approval: metadata
            .get("requires_approval")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        // Unsaid is a write: the hint is the server's, and only a yes counts.
        read_only: metadata.get("read_only").and_then(Value::as_bool).unwrap_or(false),
    };
    tool_map.insert(name, mapping);
    tools.push(tool);
}

#[derive(Debug, Clone)]
pub struct DiscoveredServer {
    pub tools: Vec<Value>,
    pub resources: Vec<Value>,
    pub resource_templates: Vec<Value>,
    pub prompts: Vec<Value>,
    pub capabilities: Value,
}

pub fn safe_name_with_fallback(value: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut last_was_underscore = false;
    for ch in value.chars() {
        let safe = if ch.is_ascii_alphanumeric() || ch == '_' {
            ch
        } else {
            '_'
        };
        if safe == '_' {
            if last_was_underscore {
                continue;
            }
            last_was_underscore = true;
            out.push(safe);
        } else {
            last_was_underscore = false;
            out.push(safe);
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        fallback.to_string()
    } else if out
        .chars()
        .next()
        .map(|ch| ch.is_ascii_alphabetic() || ch == '_')
        .unwrap_or(false)
    {
        out.chars().take(48).collect()
    } else {
        format!("_{out}").chars().take(48).collect()
    }
}

pub fn merge_json_values(base: &mut Value, override_value: Value) {
    match (base, override_value) {
        (Value::Object(base_map), Value::Object(override_map)) => {
            for (key, value) in override_map {
                match base_map.get_mut(&key) {
                    Some(existing) => merge_json_values(existing, value),
                    None => {
                        base_map.insert(key, value);
                    }
                }
            }
        }
        (base_slot, override_value) => {
            *base_slot = override_value;
        }
    }
}

pub fn resource_tools(server_name: &str, require_approval: impl Fn(&str) -> bool) -> Vec<Value> {
    vec![
        json!({
            "name": format!("mcp__{}__list_resources", safe_name_with_fallback(server_name, "server")),
            "description": format!("[MCP:{}] List available MCP resources and resource templates.", server_name),
            "parameters": {"type": "object", "properties": {}, "additionalProperties": false},
            "mcp": {
                "server": server_name,
                "tool": "list_resources",
                "kind": "resource_list",
                "requires_approval": require_approval("list_resources"),
            }
        }),
        json!({
            "name": format!("mcp__{}__read_resource", safe_name_with_fallback(server_name, "server")),
            "description": format!("[MCP:{}] Read an MCP resource by URI.", server_name),
            "parameters": object_schema(json!({"uri": {"type": "string"}}), &["uri"]),
            "mcp": {
                "server": server_name,
                "tool": "read_resource",
                "kind": "resource_read",
                "requires_approval": require_approval("read_resource"),
            }
        }),
    ]
}

pub fn prompt_tools(server_name: &str, require_approval: impl Fn(&str) -> bool) -> Vec<Value> {
    vec![
        json!({
            "name": format!("mcp__{}__list_prompts", safe_name_with_fallback(server_name, "server")),
            "description": format!("[MCP:{}] List available MCP prompts.", server_name),
            "parameters": {"type": "object", "properties": {}, "additionalProperties": false},
            "mcp": {
                "server": server_name,
                "tool": "list_prompts",
                "kind": "prompt_list",
                "requires_approval": require_approval("list_prompts"),
            }
        }),
        json!({
            "name": format!("mcp__{}__get_prompt", safe_name_with_fallback(server_name, "server")),
            "description": format!("[MCP:{}] Get an MCP prompt by name.", server_name),
            "parameters": object_schema(json!({"name": {"type": "string"}, "arguments": {"type": "object", "additionalProperties": true}}), &["name"]),
            "mcp": {
                "server": server_name,
                "tool": "get_prompt",
                "kind": "prompt_get",
                "requires_approval": require_approval("get_prompt"),
            }
        }),
    ]
}


#[cfg(test)]
mod launch_tests {
    use super::*;

    fn is_root() -> bool {
        // SAFETY: no arguments.
        unsafe { libc::geteuid() == 0 }
    }

    fn probe(script: &str) -> McpServerSpec {
        McpServerSpec::from_value("probe", &json!({"command": "/bin/sh", "args": ["-c", script]})).unwrap()
    }

    /// The places given to the launch reach the script as one variable of lines,
    /// which the script drops before the server starts, and the server is put in
    /// a PID namespace of its own that dies with its `unshare` (RS-4, RS-5).
    #[test]
    fn the_launch_names_the_hidden_places_and_a_pid_namespace_of_its_own() {
        let hidden = [std::path::PathBuf::from("/var/lib/rag-system"), std::path::PathBuf::from("/mnt"), std::path::PathBuf::from("relative"), std::path::PathBuf::from("/with\nbreak")];
        let (_, args) = stdio_launch(&probe("true"), Vec::new(), &hidden).unwrap();
        if !is_root() {
            assert!(!args.iter().any(|arg| arg.starts_with("RAG_MCP_HIDE=")), "nobody to become, and no mount namespace to cover in: {args:?}");
            return;
        }
        assert!(args.iter().any(|arg| arg == "RAG_MCP_HIDE=/var/lib/rag-system\n/mnt"), "only plain absolute paths, one to a line: {args:?}");
        for flag in ["--pid", "--fork", "--kill-child", "--mount-proc"] {
            assert!(args.iter().any(|arg| arg == flag), "{flag} in {args:?}");
        }
        assert!(STDIO_PRIVATE_DEV.contains("unset RAG_MCP_HIDE"), "the server is not told the list");
        let (_, none) = stdio_launch(&probe("true"), Vec::new(), &[]).unwrap();
        assert!(!none.iter().any(|arg| arg.starts_with("RAG_MCP_HIDE=")));
    }

    /// As root (where the MCP user is a user of its own), a server does not see the
    /// places that were hidden, nor the processes outside its PID namespace, and is
    /// not told the list. Not run as anyone else: there is no mount namespace to make.
    #[test]
    fn a_server_does_not_see_the_hidden_places_or_the_other_processes() {
        if !is_root() {
            eprintln!("skipped: needs root to make the namespaces");
            return;
        }
        let place = std::env::temp_dir().join(format!("rag-mcp-hide-{}", std::process::id()));
        std::fs::create_dir_all(&place).unwrap();
        std::fs::set_permissions(&place, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(place.join("secret"), "x").unwrap();
        std::fs::set_permissions(place.join("secret"), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
        let script = format!("ls -A {0} | wc -l; echo ---; ls /proc | grep -c '^[0-9]*$'; echo ---; env | grep -c RAG_MCP_HIDE; true", place.display());
        let (command, args) = stdio_launch(&probe(&script), Vec::new(), std::slice::from_ref(&place)).unwrap();
        let output = std::process::Command::new(&command).args(&args).output().unwrap();
        let _ = std::fs::remove_dir_all(&place);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let printed = String::from_utf8_lossy(&output.stdout).to_string();
        let parts: Vec<String> = printed.split("---\n").map(|part| part.trim().to_string()).collect();
        assert_eq!(parts[0], "0", "the place is covered: {printed}");
        let visible: u32 = parts[1].parse().unwrap();
        assert!(visible <= 8, "a PID namespace of its own sees few processes, not the machine's: {printed}");
        assert_eq!(parts[2], "0", "the server is not told the list: {printed}");
    }
}
