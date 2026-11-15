//! The `llama-server --embedding` child of the embedding service: what it is
//! started from (the binary, the model, the sizes), how it is started and
//! trusted, and how it ends.

use crate::child_service::{kill_and_reap, pick_free_port, wait_until_ready, ReadyWait, StderrTail};
use crate::env::{env_optional_string, env_positive_usize};
use crate::native_binaries::{self, NativeBinaryKind, NativeBinarySelection, ProbeResult};
use crate::process::contained;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::process::Command;

/// A `llama-server` that can be started: where it is, and what it needs to
/// find its libraries.
#[derive(Debug, Clone)]
pub(crate) struct Launch {
    pub program: PathBuf,
    /// For the log and the record of the selection.
    pub label: String,
    pub library_path: Option<String>,
    pub selection: Option<(NativeBinarySelection, Option<ProbeResult>)>,
}

/// What the child is started with (the unit's settings, `AI_EMBEDDING_NATIVE_*`).
#[derive(Debug, Clone)]
pub(crate) struct ChildSettings {
    /// The GGUF file; `None` when none is configured or it is not there.
    pub model: Option<PathBuf>,
    pub threads: usize,
    pub context: usize,
    pub batch: usize,
    pub ubatch: usize,
    pub gpu_layers: usize,
    pub backend_state_dir: Option<PathBuf>,
    /// How long the start may take to load the model, in all.
    pub ready: ReadyLimits,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ReadyLimits {
    /// From the start of the start to its end, all the launches together.
    pub total: Duration,
    pub poll: Duration,
}

impl ChildSettings {
    pub(crate) fn from_env() -> Self {
        let model = env_optional_string("AI_EMBEDDING_NATIVE_MODEL").map(PathBuf::from).filter(|path| path.is_file());
        Self {
            model,
            threads: env_positive_usize("AI_EMBEDDING_NATIVE_THREADS", 4),
            context: env_positive_usize("AI_EMBEDDING_NATIVE_CONTEXT", 8192),
            batch: env_positive_usize("AI_EMBEDDING_NATIVE_BATCH", 8192),
            ubatch: env_positive_usize("AI_EMBEDDING_NATIVE_UBATCH", 8192),
            gpu_layers: crate::env::env_usize("AI_EMBEDDING_NATIVE_GPU_LAYERS", 999),
            backend_state_dir: crate::backend_runtime::state_dir_from_env("AI_EMBEDDING_NATIVE_BACKEND_STATE_DIR"),
            // Loading takes about two seconds; a cold disk a few more. A start that
            // has not come up in two minutes is given up, whatever the child does.
            ready: ReadyLimits { total: Duration::from_secs(120), poll: Duration::from_millis(100) },
        }
    }
}

/// The `llama-server` binaries this machine has, the one that passed its probe
/// first (CUDA, then Vulkan, then CPU, as the native stack orders them), the
/// others after it as a fallback for a start that fails. Probed once, when the
/// service starts, not at every start of the child (the probe starts the
/// binary, which takes a second and a half). Blocking: call it off the runtime.
pub(crate) fn select_launches() -> Vec<Launch> {
    let candidates = native_binaries::resolve_llama_candidates();
    let mut launches: Vec<Launch> = Vec::new();
    let mut probed_first = false;
    for candidate in &candidates {
        let probe = native_binaries::probe_selection(NativeBinaryKind::LlamaServer, candidate);
        if native_binaries::probes_cancelled() {
            // The service is stopping: nothing is to be started from this.
            return Vec::new();
        }
        if !probe.ok {
            // A candidate behind one that passed is only the fallback of a fallback
            // (a machine whose CUDA works has no Vulkan device to pass): not worth a
            // warning at every start (embedding-not-resident-e7-2026-11-15.md).
            // Ahead of the first that passes, or with none passing, it is the reason
            // a slower binary runs, and it is said.
            let label = candidate.display_label();
            let detail = probe.detail.as_deref().unwrap_or("probe failed");
            if probed_first {
                tracing::debug!(candidate = %label, backend = %candidate.backend, detail, "skipping candidate that failed the startup probe (an earlier one passed)");
            } else {
                tracing::warn!(candidate = %label, backend = %candidate.backend, detail, "skipping candidate that failed the startup probe");
            }
        }
        let ok = probe.ok;
        let launch = Launch {
            program: candidate.executable_path.clone(),
            label: candidate.display_label(),
            library_path: native_binaries::llama_library_search_path(candidate),
            selection: Some((candidate.clone(), Some(probe))),
        };
        if ok && !probed_first {
            probed_first = true;
            launches.insert(0, launch);
        } else {
            launches.push(launch);
        }
    }
    if let Some(first) = launches.first() {
        tracing::info!(selection = %first.label, "using llama-server binary");
    }
    launches
}

/// Writes down which binary ran, for the setup's status (`backend_runtime`).
pub(crate) fn record_selection(launch: &Launch, state_dir: Option<&Path>) {
    let (Some(state_dir), Some((selection, probe))) = (state_dir, launch.selection.as_ref()) else {
        return;
    };
    let record = crate::backend_runtime::LlamaServerSelection {
        component: selection.component.clone(),
        backend: selection.backend.clone(),
        bundle: selection.bundle.clone(),
        executable_path: selection.executable_path.clone(),
        device: probe.as_ref().and_then(|probe| probe.device.clone()).or_else(|| Some(selection.backend.clone())),
        devices: probe.as_ref().map(|probe| probe.devices.clone()).unwrap_or_default(),
        probe: probe.as_ref().map(|probe| if probe.ok { "ok" } else { "failed" }.to_string()),
    };
    if let Err(error) = crate::backend_runtime::write_llama_server_selection(state_dir, &record) {
        tracing::warn!(%error, "failed to record the llama-server selection");
    }
}

/// A running `llama-server` that holds the model.
pub(crate) struct EmbeddingChild {
    process: parking_lot::Mutex<tokio::process::Child>,
    /// `http://127.0.0.1:<port>`.
    base_url: String,
    /// The key of this start only: the child asks it of every request but its
    /// health check, and nobody else knows it. A local process that finds the
    /// child's port cannot use it.
    key: String,
    stderr: Option<StderrTail>,
    /// Set by a request that found it dead or wedged: the next request starts
    /// another.
    broken: AtomicBool,
}

impl EmbeddingChild {
    pub(crate) fn pid(&self) -> Option<u32> {
        self.process.lock().id()
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    pub(crate) fn mark_broken(&self) {
        self.broken.store(true, Ordering::Relaxed);
    }

    /// Whether the process runs and no request found it wedged.
    pub(crate) fn is_alive(&self) -> bool {
        !self.broken.load(Ordering::Relaxed) && matches!(self.process.lock().try_wait(), Ok(None))
    }

    /// Kill the process and wait for it: the memory is back when this returns.
    /// What it said last goes to the log when it was not alive.
    pub(crate) async fn shutdown(self) {
        let mut process = self.process.into_inner();
        let ended = process.try_wait().ok().flatten();
        if let (Some(status), Some(stderr)) = (ended, self.stderr.as_ref()) {
            tracing::warn!(%status, said = %stderr.last_text(600), "llama-server had ended on its own");
        }
        kill_and_reap(&mut process).await;
    }
}

/// Start the child from the first of `launches` that comes up, and wait until it
/// answers its health check and the socket that answers is its own. `None` when
/// none does (the reason is in the log), when the time for the whole start is
/// used, or when `abort` is set (an unload came while the model was loading:
/// the child is killed, not waited for).
pub(crate) async fn start_child(launches: &[Launch], settings: &ChildSettings, http: &reqwest::Client, abort: &AtomicBool) -> Option<EmbeddingChild> {
    let Some(model) = settings.model.as_ref() else {
        tracing::warn!("the embedding model is not configured or not there (AI_EMBEDDING_NATIVE_MODEL)");
        return None;
    };
    if launches.is_empty() {
        tracing::error!(root = %native_binaries::default_binary_root().display(), "no suitable llama-server binary was found");
        return None;
    }
    let deadline = Instant::now() + settings.ready.total;
    for launch in launches {
        if abort.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return None;
        }
        let Some(port) = pick_free_port() else {
            tracing::warn!(candidate = %launch.label, "no free port for llama-server; trying the next backend");
            continue;
        };
        let key = uuid::Uuid::new_v4().simple().to_string();
        let mut command = contained(Command::new(&launch.program));
        command
            .args(["--host", "127.0.0.1", "--port", &port.to_string(), "--embedding", "--pooling", "cls", "--no-ui", "--parallel", "1", "-m"])
            .arg(model)
            .args(["-c", &settings.context.to_string(), "-b", &settings.batch.to_string(), "-ub", &settings.ubatch.to_string()])
            .args(["-t", &settings.threads.to_string(), "--threads-batch", &settings.threads.to_string(), "-ngl", &settings.gpu_layers.to_string()]);
        // The environment of the unit is not the child's (`contained`): what
        // it gets is its key and where its libraries are.
        command.env("LLAMA_API_KEY", &key);
        if let Some(library_path) = launch.library_path.as_ref() {
            command.env("LD_LIBRARY_PATH", library_path);
        }
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
        die_with_the_service(&mut command);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                tracing::warn!(candidate = %launch.label, %error, "llama-server failed to start; trying the next backend");
                continue;
            }
        };
        let stderr = StderrTail::attach(&mut child);
        let wait = ReadyWait { program: "llama-server", candidate: &launch.label, attempts: usize::MAX, poll: settings.ready.poll, deadline, cancelled: Some(abort) };
        let base_url = format!("http://127.0.0.1:{port}");
        if wait_until_ready(&mut child, http, &format!("{base_url}/health"), port, &wait).await {
            tracing::info!(port, candidate = %launch.label, "llama-server ready");
            record_selection(launch, settings.backend_state_dir.as_deref());
            return Some(EmbeddingChild { process: parking_lot::Mutex::new(child), base_url, key, stderr, broken: AtomicBool::new(false) });
        }
        if abort.load(Ordering::Relaxed) {
            // Given up on a stop (or an unload) while the model was loading, not a
            // child that failed: said as the news it is (interrupted-start-quiet-2026-11-15.md).
            tracing::info!(candidate = %launch.label, "llama-server given up while it loaded; the start was ended");
        } else if let Some(stderr) = stderr.as_ref() {
            // What it said before it was given up: the reason it did not load.
            tracing::warn!(candidate = %launch.label, said = %stderr.last_text(600), "llama-server did not come up");
        }
        kill_and_reap(&mut child).await;
    }
    None
}

/// The child is killed by the kernel when the service ends, however it ends
/// (a kill, a crash): `kill_on_drop` runs only when the service drops it. The
/// unit's cgroup would clear it too, but not on a service run by hand.
fn die_with_the_service(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    let service = std::process::id() as libc::pid_t;
    // SAFETY: the closure runs in the child between fork and exec and calls
    // prctl, getppid and _exit only, which are async-signal-safe and allocate
    // nothing. The spawning thread is one of the runtime's workers, which live
    // as long as the service does (the signal is sent when the thread that
    // spawned the child ends).
    unsafe {
        command.as_std_mut().pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as libc::c_ulong, 0, 0, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            // The service may have ended before the signal was asked for, and
            // then nothing would send it.
            if libc::getppid() != service {
                libc::_exit(1);
            }
            Ok(())
        });
    }
}
