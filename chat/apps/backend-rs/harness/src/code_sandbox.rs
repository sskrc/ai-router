//! Running model-written code in a throwaway container
//! (chat-code-execution-2026-09-24.md).
//!
//! The backend runs as root and mounts the FUSE tree, so nothing the model
//! writes may execute in this process or as this user. Every run goes to
//! `docker run --rm` with the whole set of restrictions below; there is no
//! "relaxed" path and no way for a caller to drop one of them, because a
//! sandbox with an off switch per flag is not a sandbox.
//!
//! | flag | why |
//! | --- | --- |
//! | `--network none` | the internal API token is a skeleton key from any reachable port |
//! | `--read-only` | the image's own files stay as built |
//! | `--tmpfs /tmp` (sized) | the only writable place besides the output mount |
//! | `--user 65534:65534` | `nobody`; the image is never entered as root |
//! | `--cap-drop ALL`, `--security-opt no-new-privileges` | no capability is needed to run python |
//! | `--pids-limit`, `--memory`, `--cpus` | a runaway loop costs one container, not the host |
//! | `--log-driver none` | the daemon does not also write everything printed to its disk |
//!
//! The rest is on this side (security-review-2026-10-06.md SR-27). The
//! workspace is a tmpfs of its own with a size and a file count, so the run
//! cannot fill the host's disk or memory through its one writable mount. The
//! output is read through and only its end kept, since `--memory` does not
//! cover this process. And runs go through [`SandboxGate`], a cap on how many
//! containers run at once, in all and per user.
//!
//! Input files are *copies* the caller already checked against the user's
//! ACL, placed in the workspace. The container never sees the storage tree.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

pub const MIB: u64 = 1024 * 1024;

/// The image of the chat's own (`chat/deploy/code-sandbox`), by the name its
/// installer gives it: what a deployment that names none runs.
pub const DEFAULT_IMAGE: &str = "ai-chat-code-sandbox:1";

/// Where the code runs and what it may touch, all from settings.
#[derive(Debug, Clone)]
pub struct SandboxLimits {
    pub image: String,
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

/// How many runs may go at once, on the whole server and per user
/// (security-review-2026-10-06.md SR-27).
///
/// Each run is a container with `memory_mb` of memory and its CPUs, and
/// running is not a confirmed operation (only the save is). Without a cap,
/// conversations side by side, requests without a session and parallel
/// sub-agents multiply that. A run past the cap waits for a slot, up to
/// [`queue_wait`], and is refused after that.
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
/// only once the container is gone, however the run ends.
pub struct SandboxSlot {
    /// Names the run's directory and its container.
    pub run_id: String,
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
            run_id: Uuid::new_v4().simple().to_string(),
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

/// `--cpus` goes onto a command line, so it may only look like a number.
/// Anything else falls back to one CPU rather than being passed through.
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

/// One file the run left in `/workspace/out`.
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

/// What is kept of each stream as it is read: enough bytes for
/// `MAX_STREAM_CHARS` characters of any width.
pub const STREAM_TAIL_BYTES: usize = MAX_STREAM_CHARS * 4;
pub const READ_CHUNK: usize = 8 * 1024;

/// The one directory the run sees: its code, its inputs and its results.
pub const WORKSPACE: &str = "/workspace";
pub const ENTRYPOINT: &str = "__main__.py";

/// The uid and gid the code runs as (`nobody`).
pub const SANDBOX_UID: u32 = 65534;

/// Files the run may create in the workspace besides its inputs. A run
/// writes a handful; the cap keeps empty files from standing in for bytes.
pub const WORKSPACE_FILES: u64 = 1024;

/// How long the `docker run` client and its pipes get to finish once the
/// container has gone.
pub const EXIT_GRACE: Duration = Duration::from_secs(10);

/// The end of one output stream, and whether anything before it was thrown
/// away.
#[derive(Debug, Default)]
pub struct StreamTail {
    pub bytes: Vec<u8>,
    pub dropped: bool,
}

/// Read `reader` to its end, keeping only the last `keep` bytes.
///
/// The container's `--memory` does not cover this process, so what the run
/// prints is never held whole here (security-review-2026-10-06.md SR-27).
/// It is still read to the end rather than left in the pipe: a full pipe
/// would stall a run that prints a lot until its timeout, and the end is the
/// part worth having (the traceback). The buffer is allocated once and does
/// not grow.
pub async fn read_tail<R: AsyncRead + Unpin>(mut reader: R, keep: usize) -> StreamTail {
    let mut bytes = Vec::with_capacity(keep * 2 + READ_CHUNK);
    let mut chunk = [0u8; READ_CHUNK];
    let mut dropped = false;
    loop {
        let read = match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        bytes.extend_from_slice(&chunk[..read]);
        if bytes.len() > keep * 2 {
            bytes.drain(..bytes.len() - keep);
            dropped = true;
        }
    }
    if bytes.len() > keep {
        bytes.drain(..bytes.len() - keep);
        dropped = true;
    }
    StreamTail { bytes, dropped }
}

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

/// A name that is safe to use as a file name here. The code in the
/// container chose it, so it is untrusted.
///
/// `file_name` is what removes the separators and any `..`, so what is left
/// to reject is the handful of names that are still trouble: nothing,
/// a dotfile, a control character, something absurdly long. Non-ASCII stays
/// — half the files in this system are named in Japanese, and an ASCII-only
/// whitelist would silently drop `売上.png` and leave the user staring at a
/// run that "worked" and produced nothing.
pub fn safe_file_name(raw: &str) -> Option<String> {
    let name = Path::new(raw).file_name()?.to_str()?;
    if name.is_empty() || name.starts_with('.') || name.len() > 128 {
        return None;
    }
    if name.chars().any(|ch| ch.is_control()) {
        return None;
    }
    Some(name.to_string())
}

/// Whether `run_code` can run on this machine: the switch to use it is
/// the settings screen's, the image is the setup's (`INSTALL_CODE_SANDBOX`),
/// and the screen offers the switch only when the image is here
/// (architecture-review-install-switches-2026-10-17.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxReadiness {
    Ready,
    /// docker does not answer.
    NoDocker,
    /// docker answers, and the image is not there.
    NoImage,
}

/// docker's server, or what it said instead.
pub async fn docker_answers() -> Result<(), String> {
    let docker = Command::new("docker")
        .arg("version")
        .arg("--format")
        .arg("{{.Server.Version}}")
        .stdin(Stdio::null())
        .output()
        .await;
    match docker {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(format!("docker が使えません: {}", String::from_utf8_lossy(&output.stderr).trim())),
        Err(error) => Err(format!("docker を起動できません: {error}")),
    }
}

pub async fn image_present(image: &str) -> bool {
    Command::new("docker")
        .arg("image")
        .arg("inspect")
        .arg(image)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|status| status.success())
}

/// [`SandboxReadiness`] of this machine for `limits`' image.
pub async fn readiness(limits: &SandboxLimits) -> SandboxReadiness {
    if docker_answers().await.is_err() {
        SandboxReadiness::NoDocker
    } else if !image_present(&limits.image).await {
        SandboxReadiness::NoImage
    } else {
        SandboxReadiness::Ready
    }
}

/// Is a usable docker and sandbox image actually here?
///
/// A missing image is reported rather than worked around: a tool that
/// silently does nothing is worse than one that says it is not installed.
pub async fn preflight(limits: &SandboxLimits) -> Result<(), String> {
    docker_answers().await?;
    if image_present(&limits.image).await {
        Ok(())
    } else {
        Err(format!(
            "サンドボックスのイメージ {} がありません。INSTALL_CODE_SANDBOX=true でセットアップを流し直してください",
            limits.image
        ))
    }
}

/// One run's directory and the workspace in it, unmounted and removed when
/// dropped.
pub struct Workspace {
    /// What the container mounts as [`WORKSPACE`].
    pub dir: PathBuf,
    /// The names the inputs were given there.
    pub input_names: Vec<String>,
    pub mounted: bool,
    /// Removes the run directory; a field, so it goes after `drop` unmounts.
    pub _guard: ai_chat_base::scratch::ScratchPath,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if self.mounted {
            unmount(&self.dir);
        }
    }
}

/// `<base>/ai-chat-code-<run_id>` ([`RUN_PREFIX`]), root's alone, with the
/// workspace in it holding the code and the inputs.
///
/// The run directory is 0700: `base` is `/tmp`, which every local user
/// shares, and the inputs are copies of files only the caller may read.
/// Docker binds the workspace itself, so the container never goes through
/// the run directory and does not need it open
/// (security-review-2026-10-06.md SR-70).
///
/// The workspace is a tmpfs of its own, room for the code and the inputs
/// plus `writable_bytes` and [`WORKSPACE_FILES`] files: it is the one place
/// the run writes outside the container's own sized `/tmp`, and the plain
/// directory it used to be took whatever the host's `/tmp` had (SR-27).
/// Where it cannot be mounted (the backend not root), there is no run.
pub fn prepare_workspace(
    base: &Path,
    run_id: &str,
    code: &str,
    inputs: &[SandboxInput],
    writable_bytes: u64,
) -> Result<Workspace, String> {
    // Inputs sit in the same directory the code runs in, and the outputs
    // land there too. Splitting them (`/workspace/in` read-only, `out`
    // writable) read well and failed in practice: a model writes
    // `pd.read_csv("売上.csv")` and `plt.savefig("chart.png")` with bare
    // names, and only one of the two can be right when there are two
    // directories. With one, both are.
    let placed: Vec<(String, &SandboxInput)> = inputs
        .iter()
        .filter_map(|input| Some((safe_file_name(&input.name)?, input)))
        .filter(|(name, _)| name != ENTRYPOINT)
        .collect();

    let root = base.join(format!("{RUN_PREFIX}{run_id}"));
    let dir = root.join("workspace");
    // Not `create_dir_all`: the name is fresh, and one already there is not ours.
    create_private_dir(&root).map_err(|e| format!("作業ディレクトリを作れません: {e}"))?;
    let guard = ai_chat_base::scratch::ScratchPath::new(root);
    std::fs::create_dir(&dir).map_err(|e| format!("作業ディレクトリを作れません: {e}"))?;
    let mut workspace = Workspace {
        dir,
        input_names: Vec::new(),
        mounted: false,
        _guard: guard,
    };

    let size = writable_bytes
        + in_pages(code.len())
        + placed
            .iter()
            .map(|(_, input)| in_pages(input.bytes.len()))
            .sum::<u64>();
    let files = WORKSPACE_FILES + placed.len() as u64 + 1;
    mount_workspace(&workspace.dir, size, files)
        .map_err(|e| format!("作業ディレクトリ (大きさの上限付きの tmpfs) を用意できません: {e}"))?;
    workspace.mounted = true;

    write_for_sandbox(&workspace.dir.join(ENTRYPOINT), code.as_bytes())
        .map_err(|e| format!("コードを書き出せません: {e}"))?;
    for (name, input) in placed {
        write_for_sandbox(&workspace.dir.join(&name), &input.bytes)
            .map_err(|e| format!("入力ファイルを置けません: {e}"))?;
        workspace.input_names.push(name);
    }
    Ok(workspace)
}

/// Write a file the container reads, and open it to the container's uid.
///
/// The backend's unit runs with `UMask=0077`, so a plain write leaves the
/// file 0600, root's alone, and the run as 65534 could not read its own
/// code. The mode is set after the write: a mode given at creation is
/// narrowed by the umask (security-review-2026-10-06.md SR-16). No one else
/// gets to the file: the workspace is the container's 0700 mount, inside the
/// run directory that is root's alone.
pub fn write_for_sandbox(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, bytes)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644))
}

/// `len` bytes as tmpfs counts them: whole pages.
pub fn in_pages(len: usize) -> u64 {
    // SAFETY: no arguments; returns -1 only for an unknown name.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
    (len as u64).div_ceil(page) * page
}

/// Mount a tmpfs of `size` bytes and `files` inodes on `dir`, owned by the
/// sandbox's uid and closed to everyone else. Nothing in it runs: the code is
/// read by `python3`, not executed.
pub fn mount_workspace(dir: &Path, size: u64, files: u64) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let target = std::ffi::CString::new(dir.as_os_str().as_bytes())
        .map_err(std::io::Error::other)?;
    let options = std::ffi::CString::new(format!(
        "size={size},nr_inodes={files},mode=0700,uid={SANDBOX_UID},gid={SANDBOX_UID}"
    ))
    .map_err(std::io::Error::other)?;
    let flags = libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC;
    // SAFETY: NUL-terminated strings that outlive the call; tmpfs reads its
    // options as a string and has no source device.
    let result = unsafe {
        libc::mount(
            c"ai-chat-code-sandbox".as_ptr(),
            target.as_ptr(),
            c"tmpfs".as_ptr(),
            flags,
            options.as_ptr().cast(),
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Lazily: a container still holding its bind (a stopped run whose removal
/// is under way) keeps its view until it goes, and the memory goes with it.
pub fn unmount(dir: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(target) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return;
    };
    // SAFETY: a NUL-terminated path.
    if unsafe { libc::umount2(target.as_ptr(), libc::MNT_DETACH) } != 0 {
        tracing::warn!(
            dir = %dir.display(),
            error = %std::io::Error::last_os_error(),
            "run_code: the workspace could not be unmounted"
        );
    }
}

/// The label every run's container carries, so the ones this process did not
/// remove (it went down, or `docker rm` failed) are found and removed later
/// (security-review-2026-10-07.md SC-49).
///
/// It and [`RUN_PREFIX`] are the chat's own: the sweeps go by them, and a sweep
/// that went by the names of another program's sandbox on the same machine
/// (AI-Router's frozen copy of the harness, RAG-System's before it) would
/// remove that program's running containers and unmount their workspaces
/// (chat-product-split-g5-2026-11-08.md; `guards.rs` holds them apart).
pub const CONTAINER_LABEL: &str = "ai-chat.run-code=1";

/// What the name of a run's container and of its run directory
/// (`<base>/ai-chat-code-<run_id>`) start with: the run directories the sweep
/// at the start removes are the ones of this prefix.
pub const RUN_PREFIX: &str = "ai-chat-code-";

/// The containers of the runs going on now: the sweep leaves them alone.
pub fn active_containers() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static ACTIVE: OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    ACTIVE.get_or_init(Default::default)
}

pub fn set_active(name: &str, active: bool) {
    if let Ok(mut names) = active_containers().lock() {
        if active {
            names.insert(name.to_string());
        } else {
            names.remove(name);
        }
    }
}

/// `docker rm --force name`; true once the container is gone (a container
/// that is not there counts: the client may never have made it).
pub async fn remove_container(name: &str) -> bool {
    let removal = Command::new("docker")
        .args(["rm", "--force", name])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(30), removal).await {
        Ok(Ok(output)) => {
            output.status.success() || String::from_utf8_lossy(&output.stderr).contains("No such container")
        }
        _ => false,
    }
}

/// Remove the labelled containers that belong to no run going on now, and,
/// at the start (`at_start`), the run directories under `base` that a run
/// left mounted. Called when the backend starts and every few minutes after
/// (SC-49): a container this process did not remove ran on with no time
/// limit, outside the cap on runs, and its workspace's tmpfs stayed mounted.
pub async fn sweep_containers(base: &Path, at_start: bool) {
    let listed = Command::new("docker")
        .args(["ps", "--all", "--filter", &format!("label={CONTAINER_LABEL}"), "--format", "{{.Names}}"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    if let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(30), listed).await {
        let active = active_containers().lock().map(|names| names.clone()).unwrap_or_default();
        for name in String::from_utf8_lossy(&output.stdout).lines().map(str::trim) {
            if !name.is_empty() && !active.contains(name) {
                if remove_container(name).await {
                    tracing::info!(container = name, "run_code: removed a container left behind");
                } else {
                    tracing::warn!(container = name, "run_code: a container left behind could not be removed");
                }
            }
        }
    }
    if at_start {
        sweep_run_directories(base);
    }
}

/// The [`RUN_PREFIX`] run directories under `base` that are root's (this
/// process's), their workspace unmounted, removed. Only at the start, when
/// no run is going on.
pub fn sweep_run_directories(base: &Path) {
    use std::os::unix::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    // SAFETY: geteuid takes nothing and cannot fail.
    let own = unsafe { libc::geteuid() };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(RUN_PREFIX) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if !meta.is_dir() || meta.uid() != own {
            continue;
        }
        let workspace = path.join("workspace");
        // A mount point sits on another device than its directory.
        if std::fs::symlink_metadata(&workspace).is_ok_and(|inner| inner.dev() != meta.dev()) {
            unmount(&workspace);
        }
        let _ = std::fs::remove_dir_all(&path);
    }
}

/// A started `docker run` and the slot it holds.
///
/// A run can be abandoned: the user stops the turn and the tool's future is
/// dropped, or it returns early. Killing the `docker run` client then is not
/// enough, because the container goes on without it and without a timeout.
/// So the container is removed, and only after that is the slot given back;
/// otherwise stopped runs would pile up past the cap (SR-27).
pub struct RunningContainer {
    pub name: String,
    /// `None` once the client has exited on its own (the container has
    /// stopped, and `--rm` removes it) or the container has been stopped.
    pub child: Option<tokio::process::Child>,
    pub slot: Option<SandboxSlot>,
}

impl RunningContainer {
    pub async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        let Some(child) = self.child.as_mut() else {
            return Err(std::io::Error::other("the docker client has already exited"));
        };
        let status = child.wait().await?;
        self.child = None;
        Ok(status)
    }

    /// Stop it now: at the timeout.
    pub async fn stop(&mut self) {
        if let Some(child) = self.child.take() {
            stop_container(child, &self.name).await;
        }
    }
}

impl Drop for RunningContainer {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            set_active(&self.name, false);
            return;
        };
        let name = std::mem::take(&mut self.name);
        let slot = self.slot.take();
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn(async move {
                    stop_container(child, &name).await;
                    set_active(&name, false);
                    drop(slot);
                });
            }
            Err(_) => {
                // No runtime left to wait on: the process is going down.
                let _ = child.start_kill();
                let _ = std::process::Command::new("docker")
                    .args(["rm", "--force", &name])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }
}

/// Kill the client, then remove the container. In this order because the
/// client may not have created the container yet (a loaded host takes
/// seconds to start one): removed first, it would be created afterwards and
/// run on. Tried again until it is gone, and only then does the caller give
/// the slot back: giving it back after one failed try let containers run on
/// outside the cap (SC-49).
pub async fn stop_container(mut client: tokio::process::Child, name: &str) {
    let _ = client.start_kill();
    let _ = client.wait().await;
    let mut pause = Duration::from_secs(5);
    for attempt in 1.. {
        if remove_container(name).await {
            return;
        }
        if attempt == 1 || attempt % 10 == 0 {
            tracing::warn!(container = name, attempt, "run_code: the container could not be removed; trying again");
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(120));
    }
}

/// The reader's result, or nothing if it has not finished soon after the
/// client exited.
pub async fn join_tail(reader: tokio::task::JoinHandle<StreamTail>) -> StreamTail {
    let abort = reader.abort_handle();
    match tokio::time::timeout(EXIT_GRACE, reader).await {
        Ok(Ok(tail)) => tail,
        _ => {
            abort.abort();
            StreamTail::default()
        }
    }
}

/// Run `code` with `inputs` in the workspace, and collect what it left.
/// `slot` is held until the container is gone.
pub async fn run_python(
    code: &str,
    inputs: &[SandboxInput],
    limits: &SandboxLimits,
    slot: SandboxSlot,
) -> Result<SandboxRun, String> {
    let run_id = slot.run_id.clone();
    let workspace = prepare_workspace(
        &std::env::temp_dir(),
        &run_id,
        code,
        inputs,
        limits.workspace_mb.saturating_mul(MIB),
    )?;

    let container = format!("{RUN_PREFIX}{run_id}");
    let mut command = Command::new("docker");
    command
        .arg("run")
        .arg("--rm")
        .arg("--name")
        .arg(&container)
        .arg("--label")
        .arg(CONTAINER_LABEL)
        .arg("--network")
        .arg("none")
        .arg("--read-only")
        .arg("--user")
        .arg(format!("{SANDBOX_UID}:{SANDBOX_UID}"))
        .arg("--cap-drop")
        .arg("ALL")
        .arg("--security-opt")
        .arg("no-new-privileges")
        .arg("--pids-limit")
        .arg(limits.pids.to_string())
        .arg("--memory")
        .arg(format!("{}m", limits.memory_mb))
        // Without this docker lets the container swap without limit, which
        // turns a memory cap into a disk-thrashing cap.
        .arg("--memory-swap")
        .arg(format!("{}m", limits.memory_mb))
        .arg("--cpus")
        .arg(&limits.cpus)
        .arg("--tmpfs")
        .arg(format!(
            "/tmp:rw,noexec,nosuid,size={}m",
            limits.tmpfs_mb
        ))
        // The output reaches us through the attached client either way; the
        // default driver would also write all of it to the daemon's disk
        // until the container is removed.
        .arg("--log-driver")
        .arg("none")
        .arg("--env")
        .arg("HOME=/tmp")
        .arg("--env")
        .arg("MPLCONFIGDIR=/tmp/matplotlib")
        .arg("--volume")
        .arg(format!("{}:{WORKSPACE}", workspace.dir.display()))
        .arg("--workdir")
        .arg(WORKSPACE)
        .arg(&limits.image)
        .arg("python3")
        .arg(format!("{WORKSPACE}/{ENTRYPOINT}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let started = std::time::Instant::now();
    // Before the client starts: the sweep must not take it for a leftover.
    set_active(&container, true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            set_active(&container, false);
            return Err(format!("docker を起動できません: {error}"));
        }
    };
    let streams = (child.stdout.take(), child.stderr.take());
    let mut running = RunningContainer {
        name: container,
        child: Some(child),
        slot: Some(slot),
    };
    let (Some(stdout), Some(stderr)) = streams else {
        return Err("docker の出力を受け取れません".to_string());
    };
    let stdout = tokio::spawn(read_tail(stdout, STREAM_TAIL_BYTES));
    let stderr = tokio::spawn(read_tail(stderr, STREAM_TAIL_BYTES));

    let (exit_code, timed_out) = match tokio::time::timeout(limits.timeout, running.wait()).await {
        Ok(Ok(status)) => (status.code(), false),
        Ok(Err(error)) => return Err(format!("実行に失敗しました: {error}")),
        Err(_) => {
            running.stop().await;
            (None, true)
        }
    };
    let stdout = join_tail(stdout).await;
    let stderr = join_tail(stderr).await;
    drop(running);

    let (outputs, dropped_outputs) =
        collect_outputs(&workspace.dir, &workspace.input_names, limits);
    drop(workspace);

    Ok(SandboxRun {
        exit_code,
        stdout: clamp_stream(&stdout.bytes, stdout.dropped),
        stderr: clamp_stream(&stderr.bytes, stderr.dropped),
        timed_out,
        outputs,
        dropped_outputs,
        duration_ms: started.elapsed().as_millis(),
    })
}

/// Read back what the run left. The order is the directory's own, sorted so
/// the same run gives the same answer twice.
///
/// The script and the files that were handed in are not results: returning
/// them would show the user their own CSV back as a new artefact, and a save
/// would try to write it next to itself. A run that means to hand back a
/// changed input saves it under a new name.
pub fn collect_outputs(
    work_dir: &Path,
    input_names: &[String],
    limits: &SandboxLimits,
) -> (Vec<SandboxOutput>, usize) {
    let Ok(entries) = std::fs::read_dir(work_dir) else {
        return (Vec::new(), 0);
    };
    // The run could write anything into this directory -- including a
    // symlink to a host file -- and collection runs as the backend's user
    // (root). `file_type()` does not follow links, so only regular files are
    // considered; `read_regular_file_capped` re-checks on the opened handle.
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .collect();
    files.sort();

    let mut outputs = Vec::new();
    let mut dropped = 0usize;
    let mut total: u64 = 0;
    for path in files {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            dropped += 1;
            continue;
        };
        let Some(name) = safe_file_name(name) else {
            dropped += 1;
            continue;
        };
        if name == ENTRYPOINT || input_names.contains(&name) {
            continue;
        }
        if outputs.len() >= limits.max_output_files {
            dropped += 1;
            continue;
        }
        let remaining = limits.max_output_bytes.saturating_sub(total);
        let Some(bytes) = read_regular_file_capped(&path, remaining) else {
            dropped += 1;
            continue;
        };
        if bytes.is_empty() {
            dropped += 1;
            continue;
        }
        total = total.saturating_add(bytes.len() as u64);
        let mime = mime_for(&name);
        outputs.push(SandboxOutput { name, bytes, mime });
    }
    (outputs, dropped)
}

/// The file's bytes if `path` is -- at the moment it is opened, not when it
/// was listed -- a regular file of at most `cap` bytes. `O_NOFOLLOW` refuses a
/// symlink swapped in after the listing and `O_NONBLOCK` keeps a FIFO from
/// hanging the open; the length is taken from the open handle and the read
/// itself stops at `cap + 1`, so neither a lie nor a growing file gets past it.
#[cfg(unix)]
pub fn read_regular_file_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > cap {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(cap.saturating_add(1)).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= cap).then_some(bytes)
}

#[cfg(not(unix))]
pub fn read_regular_file_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    (bytes.len() as u64 <= cap).then_some(bytes)
}

/// A new directory only its owner can enter, closed from the moment it
/// exists (the umask can only take bits away from 0700).
#[cfg(unix)]
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir(path)
}

