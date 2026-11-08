//! Running model-written code in a throwaway container
//! (chat-code-execution-2026-09-24.md), through the sandbox broker
//! (chat-product-split-k2-2026-11-08.md).
//!
//! Nothing the model writes runs in this process or as its user, and this
//! process starts no container: that takes docker's socket, which is as good as
//! root, and the chat server is not given it. The broker
//! (`ai-chat-sandbox-broker`, a unit of its own) is asked over its socket to run
//! the code with the inputs under the limits, and answers the end of each stream
//! and the files the run left. It runs one image under gVisor (`runsc`) with one
//! set of restrictions (no network, a read-only image, `nobody`, no capability,
//! sized memory, CPUs, tasks, `/tmp` and workspace), holds every limit asked to
//! its own maxima, and stops the container when the caller goes away; a request
//! names no image, flag, mount or path. There is no other way here: a machine
//! without the broker runs no code (`guards.rs` holds docker out of this crate).
//!
//! What stays on this side is what the tool is held to: how many runs go at once
//! in all, per user and per token ([`SandboxGate`], SR-27, RS-21), and what the
//! model is shown of the streams ([`clamp_stream`]).
//!
//! Input files are *copies* the caller already checked against the user's
//! access, sent to the broker. The container never sees the storage.

use ai_chat_sandbox_broker::client;
use ai_chat_sandbox_broker::wire::{Limits, Part, RunRequest};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub use ai_chat_sandbox_broker::wire::{safe_file_name, DEFAULT_SOCKET, STREAM_TAIL_BYTES};

pub const MIB: u64 = 1024 * 1024;

/// What the code is run with and held to, all from settings: where the broker
/// is asked, and the limits asked of it (each no more than the broker's own maximum).
#[derive(Debug, Clone)]
pub struct SandboxLimits {
    /// The broker's socket (`[harness.sandbox] broker`).
    pub broker: PathBuf,
    pub timeout: Duration,
    pub memory_mb: u64,
    pub cpus: String,
    pub pids: u64,
    pub tmpfs_mb: u64,
    /// What the run may write into the workspace, besides the inputs.
    pub workspace_mb: u64,
    pub max_output_files: usize,
    pub max_output_bytes: u64,
    pub max_input_bytes: u64,
}

impl SandboxLimits {
    /// The limits as the broker is asked them.
    pub fn asked(&self) -> Limits {
        Limits {
            timeout_seconds: self.timeout.as_secs().max(1),
            memory_mb: self.memory_mb,
            cpu_millis: cpu_millis(&self.cpus),
            pids: self.pids,
            tmpfs_mb: self.tmpfs_mb,
            workspace_mb: self.workspace_mb,
            output_files: self.max_output_files as u64,
            output_bytes: self.max_output_bytes,
        }
    }
}

/// How many runs may go at once, on the whole server and per user
/// (security-review-2026-10-06.md SR-27).
///
/// Each run is a container with `memory_mb` of memory and its CPUs, and
/// running is not a confirmed operation (only the save is). Without a cap,
/// conversations side by side, requests without a session and parallel
/// sub-agents multiply that. A run past the cap waits for a slot, up to
/// [`queue_wait`], and is refused after that. The broker holds the machine's
/// containers to a count of its own as well.
pub struct SandboxGate {
    pub total: Arc<Semaphore>,
    pub total_limit: usize,
    pub per_user_limit: usize,
    pub users: std::sync::Mutex<HashMap<u32, Arc<Semaphore>>>,
    /// The runs of a group of users (an app's token, whose users each have their own number):
    /// a caller that names a new user for each run does not get past the cap of its token
    /// (ai-router-security-review-2026-11-01.md RS-21). No group, no such cap.
    pub per_group_limit: usize,
    pub groups: std::sync::Mutex<HashMap<u32, Arc<Semaphore>>>,
}

/// The right to run one container. [`run_python`] takes it and gives it back
/// only once the broker says the container is gone, however the run ends.
pub struct SandboxSlot {
    pub _user: OwnedSemaphorePermit,
    pub _group: Option<OwnedSemaphorePermit>,
    pub _total: OwnedSemaphorePermit,
}

impl SandboxGate {
    pub fn new(total: usize, per_user: usize) -> Self {
        Self::with_groups(total, per_user, total)
    }

    /// [`Self::new`] with a cap for a group of users too.
    pub fn with_groups(total: usize, per_user: usize, per_group: usize) -> Self {
        let total = total.max(1);
        Self {
            total: Arc::new(Semaphore::new(total)),
            total_limit: total,
            per_user_limit: per_user.max(1),
            users: std::sync::Mutex::new(HashMap::new()),
            per_group_limit: per_group.max(1),
            groups: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// A slot for one run of `uid`'s, waiting up to `wait` for it.
    ///
    /// The user's own slot is taken first, so that one user's queue holds
    /// none of the server's slots while it waits.
    pub async fn acquire(&self, uid: u32, wait: Duration) -> Result<SandboxSlot, String> {
        self.acquire_in(None, uid, wait).await
    }

    /// [`Self::acquire`] for a user of `group`: the group's slot is taken first of all, so that a
    /// group's queue holds none of the user's or the server's while it waits.
    pub async fn acquire_in(&self, group: Option<u32>, uid: u32, wait: Duration) -> Result<SandboxSlot, String> {
        let deadline = tokio::time::Instant::now() + wait;
        let group = match group {
            None => None,
            Some(group) => {
                let semaphore = {
                    let mut groups = self.groups.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    groups.retain(|_, semaphore| Arc::strong_count(semaphore) > 1);
                    groups.entry(group).or_insert_with(|| Arc::new(Semaphore::new(self.per_group_limit))).clone()
                };
                match tokio::time::timeout_at(deadline, semaphore.acquire_owned()).await {
                    Ok(Ok(permit)) => Some(permit),
                    _ => {
                        return Err(format!(
                            "run_code は 1 つのトークンあたり同時に {} 件までです。{} 秒待っても前の実行が終わりませんでした。終わってからやり直してください",
                            self.per_group_limit,
                            wait.as_secs()
                        ))
                    }
                }
            }
        };
        let user = {
            let mut users = self.users.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            // Users with nothing running or waiting hold no entry.
            users.retain(|_, semaphore| Arc::strong_count(semaphore) > 1);
            users
                .entry(uid)
                .or_insert_with(|| Arc::new(Semaphore::new(self.per_user_limit)))
                .clone()
        };
        let user = match tokio::time::timeout_at(deadline, user.acquire_owned()).await {
            Ok(Ok(permit)) => permit,
            _ => {
                return Err(format!(
                    "run_code は 1 人あたり同時に {} 件までです。{} 秒待っても前の実行が終わりませんでした。終わってからやり直してください",
                    self.per_user_limit,
                    wait.as_secs()
                ))
            }
        };
        let total = match tokio::time::timeout_at(deadline, self.total.clone().acquire_owned()).await
        {
            Ok(Ok(permit)) => permit,
            _ => {
                return Err(format!(
                    "run_code はサーバー全体で同時に {} 件までで、{} 秒待っても空きませんでした。少し待ってからやり直してください",
                    self.total_limit,
                    wait.as_secs()
                ))
            }
        };
        Ok(SandboxSlot {
            _user: user,
            _group: group,
            _total: total,
        })
    }
}

/// The server's gate, sized when it is first used (by what the deployment says).
pub fn sandbox_gate(concurrent: usize, per_user: usize, per_group: usize) -> &'static SandboxGate {
    static GATE: OnceLock<SandboxGate> = OnceLock::new();
    GATE.get_or_init(|| SandboxGate::with_groups(concurrent, per_user, per_group))
}

/// How long a run waits for a slot: one run's time limit, and the margin it
/// takes to start, stop and collect.
pub fn queue_wait(limits: &SandboxLimits) -> Duration {
    limits.timeout + Duration::from_secs(30)
}

/// `cpus` of the configuration may only look like a number. Anything else falls
/// back to one CPU rather than being passed on.
pub fn sanitized_cpus(value: &str) -> String {
    let trimmed = value.trim();
    let shaped = !trimmed.is_empty()
        && trimmed.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        && trimmed.chars().filter(|ch| *ch == '.').count() <= 1
        && trimmed.parse::<f64>().map(|n| n > 0.0).unwrap_or(false);
    if shaped {
        trimmed.to_string()
    } else {
        "1.0".to_string()
    }
}

/// [`sanitized_cpus`] in thousandths of a CPU, as the broker is asked them.
pub fn cpu_millis(value: &str) -> u64 {
    let cpus: f64 = sanitized_cpus(value).parse().unwrap_or(1.0);
    ((cpus * 1000.0).round() as u64).max(1)
}

/// One file the run left in its workspace.
#[derive(Debug, Clone)]
pub struct SandboxOutput {
    pub name: String,
    pub bytes: Vec<u8>,
    pub mime: String,
}

impl SandboxOutput {
    pub fn is_image(&self) -> bool {
        self.mime.starts_with("image/")
    }

    /// Can a browser be handed this straight back as a picture?
    ///
    /// SVG cannot: an inline SVG from the app's own origin is a script, so
    /// the attachment endpoint serves it as an opaque download and an
    /// `<img>` pointed at it would show nothing.
    pub fn is_inline_image(&self) -> bool {
        self.is_image() && !self.mime.contains("svg")
    }
}

#[derive(Debug, Clone)]
pub struct SandboxRun {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    /// The run hit the wall clock and was killed.
    pub timed_out: bool,
    pub outputs: Vec<SandboxOutput>,
    /// Files left behind that did not fit under the caps.
    pub dropped_outputs: usize,
    pub duration_ms: u128,
}

impl SandboxRun {
    pub fn succeeded(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
    }
}

/// A file to place in the run's workspace.
pub struct SandboxInput {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub const MAX_STREAM_CHARS: usize = 8_000;

/// Text the model reads back, bounded so one `print` loop cannot eat the
/// context window. Cutting from the end keeps the traceback, which is the
/// part it needs to fix its own code. `dropped` says the reader already
/// threw the front away.
pub fn clamp_stream(raw: &[u8], dropped: bool) -> String {
    // The reader's cut can land inside a character; what is left of it
    // would come out as U+FFFD.
    let raw = if dropped {
        let partial = raw
            .iter()
            .take(3)
            .take_while(|byte| (**byte & 0xC0) == 0x80)
            .count();
        &raw[partial..]
    } else {
        raw
    };
    let text = String::from_utf8_lossy(raw);
    let count = text.chars().count();
    if count <= MAX_STREAM_CHARS && !dropped {
        return text.into_owned();
    }
    let tail: String = text
        .chars()
        .skip(count.saturating_sub(MAX_STREAM_CHARS))
        .collect();
    format!("[先頭を省略しました]\n{tail}")
}

pub fn mime_for(name: &str) -> String {
    let ext = Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "csv" => "text/csv",
        "json" => "application/json",
        "txt" | "md" | "log" => "text/plain",
        "html" | "htm" => "text/plain",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// Whether a run can start on this machine, as the broker at `limits.broker`
/// says: the app asks it, and offers `run_code` only while it says so
/// (`TurnSettings::code_sandbox_enabled`). `Err`: the broker is not there or did
/// not answer, in words for the log.
pub async fn broker_status(limits: &SandboxLimits) -> Result<ai_chat_sandbox_broker::wire::Status, String> {
    client::status(&limits.broker).await
}

/// Run `code` with `inputs` in the workspace through the broker at
/// `limits.broker`, and collect what it left. `slot` is held until the broker
/// says the container is gone: a run abandoned midway (the turn was stopped, and
/// this future dropped) tells the broker so, and the slot goes once the broker
/// has removed the container (`client::run`).
pub async fn run_python(code: &str, inputs: &[SandboxInput], limits: &SandboxLimits, slot: SandboxSlot) -> Result<SandboxRun, String> {
    let request = RunRequest {
        limits: limits.asked(),
        code_bytes: code.len() as u64,
        inputs: inputs.iter().map(|input| Part { name: input.name.clone(), bytes: input.bytes.len() as u64 }).collect(),
    };
    let bytes: Vec<&[u8]> = inputs.iter().map(|input| input.bytes.as_slice()).collect();
    let ran = client::run(&limits.broker, &request, code.as_bytes(), &bytes, Box::new(slot)).await?;
    let outputs = ran
        .outputs
        .into_iter()
        .map(|(name, bytes)| {
            let mime = mime_for(&name);
            SandboxOutput { name, bytes, mime }
        })
        .collect();
    Ok(SandboxRun {
        exit_code: ran.exit_code,
        stdout: clamp_stream(&ran.stdout, ran.stdout_dropped),
        stderr: clamp_stream(&ran.stderr, ran.stderr_dropped),
        timed_out: ran.timed_out,
        outputs,
        dropped_outputs: ran.dropped_outputs as usize,
        duration_ms: u128::from(ran.duration_ms),
    })
}
