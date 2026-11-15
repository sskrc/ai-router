//! Running the external tools — ffmpeg, ffprobe, magick, pdftotext, soffice,
//! yt-dlp — so that a wedged or abandoned one is killed and reaped, never left
//! running (audit stage 11).
//!
//! Every runner here puts a time limit on the child and marks it
//! `kill_on_drop`, so a request that goes away takes its child with it. A
//! child that outlives its limit is killed and waited for before the call
//! returns — and so before a media-job slot held around it is released:
//! freeing the slot while the process still ran let the gate admit more work
//! than it was sized for (PA-99).

use crate::arbiter::media::MediaJobClass;

/// A stop request: SIGTERM or SIGINT, from systemd or an operator.
///
/// A unit with `PrivatePIDs=yes` runs its body as PID 1 of its own PID
/// namespace, and the kernel drops a signal sent to such an init unless the
/// process has a handler for it — so without a handler `systemctl stop` waits
/// out `TimeoutStopSec` and ends in SIGKILL
/// (open-research-priority-fixes-2026-10-26.md). The handler has to be there
/// from the first moment, not once the server is up: a stop that came while
/// the service was still starting (the probes of the binaries take seconds)
/// was dropped the same way (early-sigterm-and-probe-warn-2026-11-15.md).
/// So [`StopSignal::install`] is the first thing a service's `main` does after
/// it has a runtime, and the rest of the start asks the signal, never the
/// kernel: a request that came before anyone asked is kept.
#[derive(Clone)]
pub struct StopSignal {
    state: std::sync::Arc<tokio::sync::watch::Sender<bool>>,
}

impl StopSignal {
    /// A signal that nothing raises yet (a test's, or the base of
    /// [`Self::install`]).
    pub(crate) fn unarmed() -> Self {
        Self { state: std::sync::Arc::new(tokio::sync::watch::channel(false).0) }
    }

    /// Takes SIGTERM and SIGINT now. Call it inside the runtime, before any
    /// other work of the start.
    pub fn install() -> Self {
        use tokio::signal::unix::SignalKind;
        Self::install_for(&[SignalKind::terminate(), SignalKind::interrupt()])
    }

    fn install_for(kinds: &[tokio::signal::unix::SignalKind]) -> Self {
        let this = Self::unarmed();
        for kind in kinds {
            // Registered here, synchronously: the signal is taken from this
            // line on, whether or not the task below has run yet.
            match tokio::signal::unix::signal(*kind) {
                Ok(mut stream) => {
                    let raised = this.clone();
                    tokio::spawn(async move {
                        if stream.recv().await.is_some() {
                            raised.request();
                        }
                    });
                }
                // No handler can be installed: this one never resolves.
                Err(error) => tracing::warn!(%error, "a stop signal could not be taken"),
            }
        }
        this
    }

    pub(crate) fn request(&self) {
        self.state.send_replace(true);
    }

    /// Resolves once a stop was requested, now or before this was asked.
    pub async fn requested(&self) {
        let mut seen = self.state.subscribe();
        // The sender lives in `self`, so this does not end with an error.
        let _ = seen.wait_for(|requested| *requested).await;
    }

    pub fn is_requested(&self) -> bool {
        *self.state.borrow()
    }
}

/// Runs `work` (blocking, like a probe that starts a program) off the runtime
/// and waits for its result — unless a stop is requested first, then `None`:
/// the start is given up at once, not after the work. The work goes on in its
/// thread; the caller is to make it end (`native_binaries::cancel_probes`).
pub async fn blocking_unless_stopped<T: Send + 'static>(stop: &StopSignal, work: impl FnOnce() -> T + Send + 'static) -> Result<Option<T>, tokio::task::JoinError> {
    let mut work = tokio::task::spawn_blocking(work);
    tokio::select! {
        biased;
        _ = stop.requested() => Ok(None),
        done = &mut work => done.map(Some),
    }
}

use std::process::Output;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum RunError {
    Spawn(std::io::Error),
    Wait(std::io::Error),
    /// Killed after running for this long.
    TimedOut(Duration),
    /// Killed after writing more than this many bytes to stdout.
    OutputTooLarge(usize),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Spawn(error) => write!(f, "could not start: {error}"),
            RunError::Wait(error) => write!(f, "failed while running: {error}"),
            RunError::TimedOut(limit) => write!(f, "timed out after {}s and was killed", limit.as_secs().max(1)),
            RunError::OutputTooLarge(max) => write!(f, "wrote more than {max} bytes and was killed"),
        }
    }
}

impl std::error::Error for RunError {}

/// Make this process undumpable, so that the children it starts, which run as
/// the same user, cannot read its environment or memory through `/proc`. Call
/// it first thing at the start of the process: the index worker
/// (security-review-2026-10-06.md SR-38, which also holds the endpoint
/// rows' keys in its memory) and the Whisper service, whose whisper.cpp runs
/// as ai-service and could read the media of the other requests from
/// `/proc/<pid>/mem` (security-review-2026-10-07.md SC-47).
pub fn forbid_inspection() -> std::io::Result<()> {
    // SAFETY: PR_SET_DUMPABLE takes one integer argument and touches no memory
    // of ours.
    let result = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// A child's process group, killed whole when this is dropped: when the
/// child is done, has timed out, or the call that waits on it goes away.
///
/// Each runner here starts its child as the leader of a group of its own.
/// Killing only the child left what it had started running: a document
/// that wedged soffice kept `soffice.bin` alive with the pipes open, and the
/// call that read them never returned, nor did the index worker's main loop
/// (security-review-fixes-2026-10-07.md SC-15).
///
/// The group is killed while its leader is still there, ended or not, but not
/// yet reaped: until then the leader's number is the group's, and no one else
/// can have it. Once the leader is reaped the number goes back to the pool,
/// and a `killpg` of it could reach a stranger's group, from a backend that
/// is root (security-review-2026-10-10.md SD-60). So [`ProcessGroup::reaped`]
/// is called as soon as the leader has been waited for, and the group is not
/// signalled again.
struct ProcessGroup {
    group: Option<i32>,
    reaped: std::sync::atomic::AtomicBool,
}

impl ProcessGroup {
    fn of(pid: Option<u32>) -> Self {
        Self {
            group: pid.and_then(|pid| i32::try_from(pid).ok()).filter(|pid| *pid > 1),
            reaped: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// The leader's pid, while it has not been reaped.
    fn leader(&self) -> Option<i32> {
        self.group.filter(|_| !self.reaped.load(std::sync::atomic::Ordering::SeqCst))
    }

    fn kill(&self) {
        if let Some(group) = self.leader() {
            // SAFETY: a signal to a process group this module made, whose
            // leader is not reaped (so the number is still the group's);
            // ESRCH when nothing is left in it.
            unsafe { libc::killpg(group, libc::SIGKILL) };
        }
    }

    /// The leader has been waited for: its number is no longer the group's
    /// to signal.
    fn reaped(&self) {
        self.reaped.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Whether `pid`, a child of this process, has ended; it is not reaped, so
/// its number (its group's) is not given to anyone else yet. `ECHILD` (not
/// ours, or already reaped) is an end too.
pub(crate) fn leader_has_ended(pid: libc::pid_t) -> std::io::Result<bool> {
    // SAFETY: a zeroed siginfo_t is valid, and waitid writes it.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: as above.
    let done = unsafe {
        libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT | libc::WNOHANG)
    };
    if done == -1 {
        let error = std::io::Error::last_os_error();
        return if error.raw_os_error() == Some(libc::ECHILD) { Ok(true) } else { Err(error) };
    }
    // SAFETY: si_pid is set by waitid (0 when nothing has ended).
    Ok(unsafe { info.si_pid() } != 0)
}

/// Wait until `pid`, a child of this process, has ended, without reaping it:
/// the caller kills its group first, and reaps it after
/// (security-review-2026-10-10.md SD-60). By its pidfd, which becomes
/// readable when the process ends; polled where there is none.
async fn leader_ends(pid: i32) {
    use std::os::fd::{FromRawFd, OwnedFd};
    // SAFETY: pidfd_open takes a pid and flags and gives a descriptor (or -1).
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd >= 0 {
        // SAFETY: a descriptor just made, owned by nobody else.
        let pidfd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
        if let Ok(ready) = tokio::io::unix::AsyncFd::with_interest(pidfd, tokio::io::Interest::READABLE) {
            if ready.readable().await.is_ok() {
                return;
            }
        }
    }
    let mut pause = Duration::from_millis(1);
    while !matches!(leader_has_ended(pid), Ok(true) | Err(_)) {
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

/// A child that this process waits for and may cancel: a runner that is not
/// `run`, because it reads the child's output as it comes (a conversion's
/// progress) and stops it on a signal of its own. It starts as the leader of
/// a group of its own, and ends the way [`run_capped`] does: the group is
/// killed (at the end, on [`GroupedChild::kill`], or when this is dropped)
/// while the leader is still not reaped (security-review-fixes-2026-10-10.md SD-18,
/// SD-60).
pub struct GroupedChild {
    // Before `child`: dropped first, while the leader is not yet reaped.
    group: ProcessGroup,
    child: tokio::process::Child,
}

impl GroupedChild {
    /// `command` with its stdout and stderr piped (as the caller set them),
    /// as the leader of a group of its own, killed when this goes.
    pub fn spawn(mut command: tokio::process::Command) -> std::io::Result<Self> {
        use std::os::unix::process::CommandExt;
        command.as_std_mut().process_group(0);
        command.kill_on_drop(true);
        let child = command.spawn()?;
        let group = ProcessGroup::of(child.id());
        Ok(Self { group, child })
    }

    pub fn take_stdout(&mut self) -> Option<tokio::process::ChildStdout> {
        self.child.stdout.take()
    }

    pub fn take_stderr(&mut self) -> Option<tokio::process::ChildStderr> {
        self.child.stderr.take()
    }

    /// Wait for the child to end; what it started goes with it, so that the
    /// pipes it left reach their end.
    pub async fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        if let Some(pid) = self.group.leader() {
            leader_ends(pid).await;
        }
        self.group.kill();
        let status = self.child.wait().await;
        self.group.reaped();
        status
    }

    /// Kill the whole group and wait for the leader: when this returns the
    /// process is gone.
    pub async fn kill(&mut self) {
        self.group.kill();
        let _ = self.child.wait().await;
        self.group.reaped();
    }
}

/// The most a child may write to stdout before it is killed, unless its
/// caller sets its own ([`run_capped`], [`run_blocking_capped`],
/// `Converter::limit_stdout`). Both pipes were read whole into memory: a
/// converter that a crafted file took over could fill the root backend's
/// with no end (security-review-2026-10-07.md SC-14).
pub const DEFAULT_STDOUT_MAX: usize = 256 * 1024 * 1024;

/// How much of stderr is kept: its end, where the error is.
pub const STDERR_TAIL: usize = 64 * 1024;

/// Bytes read from a pipe at a time.
pub(crate) const READ_CHUNK: usize = 64 * 1024;

/// Appends `chunk` to `buffer` and keeps only the last `STDERR_TAIL` bytes.
pub(crate) fn keep_tail(buffer: &mut Vec<u8>, chunk: &[u8]) {
    buffer.extend_from_slice(chunk);
    if buffer.len() > 2 * STDERR_TAIL {
        buffer.drain(..buffer.len() - STDERR_TAIL);
    }
}

pub(crate) fn tail(mut buffer: Vec<u8>) -> Vec<u8> {
    if buffer.len() > STDERR_TAIL {
        buffer.drain(..buffer.len() - STDERR_TAIL);
    }
    buffer
}

/// Reads `pipe` to its end a line at a time (a line ends at `\n` or `\r`),
/// handing each to `each`; a line longer than `max_line` bytes is cut
/// there. For a child's progress output, read as it comes: `lines()` held a
/// line with no end in memory for as long as it grew (SC-14).
pub async fn for_each_line<R>(mut pipe: R, max_line: usize, mut each: impl FnMut(&str))
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::AsyncReadExt;
    let mut chunk = vec![0u8; READ_CHUNK];
    let mut line: Vec<u8> = Vec::new();
    let mut cut = false;
    loop {
        let read = match pipe.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        for &byte in &chunk[..read] {
            if byte == b'\n' || byte == b'\r' {
                if !line.is_empty() {
                    each(&String::from_utf8_lossy(&line));
                }
                line.clear();
                cut = false;
            } else if line.len() < max_line {
                line.push(byte);
            } else if !cut {
                cut = true;
            }
        }
    }
    if !line.is_empty() {
        each(&String::from_utf8_lossy(&line));
    }
}

/// Reads `pipe` to its end and keeps the last [`STDERR_TAIL`] bytes.
pub async fn read_tail<R>(mut pipe: R) -> Vec<u8>
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::AsyncReadExt;
    let mut chunk = vec![0u8; READ_CHUNK];
    let mut buffer = Vec::new();
    loop {
        match pipe.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => keep_tail(&mut buffer, &chunk[..read]),
        }
    }
    tail(buffer)
}

/// How long the readers of a finished child's pipes are waited for once its
/// group is gone. Something outside the group can still hold a pipe (a
/// descendant that started a session of its own); its output is given up
/// rather than the caller.
pub(crate) const PIPE_DRAIN_GRACE: Duration = Duration::from_secs(5);

/// Names a child keeps when its environment is emptied: where programs and
/// libraries are, the locale, the user's home and the temporary directory.
const CHILD_ENV_NAMES: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LANGUAGE",
    "TZ",
    "TMPDIR",
    "LD_LIBRARY_PATH",
    "GPU_DEVICE_ORDINAL",
];

/// Prefixes of the names a child keeps too: the locale's parts, the XDG
/// directories (soffice's profile), and the GPU runtimes' own variables
/// (device selection and driver paths for CUDA, ROCm, Vulkan, VA-API, ggml).
const CHILD_ENV_PREFIXES: &[&str] = &[
    "LC_", "XDG_", "CUDA_", "NVIDIA_", "GGML_", "HIP_", "ROCR_", "HSA_", "VK_", "LIBVA_", "OMP_",
];

/// Whether a child started through [`clear_environment`] keeps `name`. No key
/// or token of this system has one of these names.
pub fn child_keeps_variable(name: &str) -> bool {
    CHILD_ENV_NAMES.contains(&name)
        || CHILD_ENV_PREFIXES
            .iter()
            .any(|prefix| name.len() > prefix.len() && name.starts_with(prefix))
}

/// A command a worker can start: std's or tokio's.
pub trait ChildCommand {
    fn std_mut(&mut self) -> &mut std::process::Command;
}

impl ChildCommand for std::process::Command {
    fn std_mut(&mut self) -> &mut std::process::Command {
        self
    }
}

impl ChildCommand for tokio::process::Command {
    fn std_mut(&mut self) -> &mut std::process::Command {
        self.as_std_mut()
    }
}

/// `command`, to start with an emptied environment ([`clear_environment`]).
/// Every program the index worker and the Whisper service run is built
/// inside a call to this (`every_child_is_contained` checks).
pub fn contained<C: ChildCommand>(mut command: C) -> C {
    clear_environment(command.std_mut());
    command
}

/// Empty `command`'s environment down to what [`child_keeps_variable`] lets
/// through, keeping what was set (or removed) on `command` itself, whichever
/// side of this call that was done on. A child inherits the whole of its
/// parent's environment otherwise: in the index worker that is the full
/// internal token and `QDRANT_API_KEY`, for any code that runs inside a
/// parser to read with getenv (security-review-2026-10-06.md SR-38).
pub fn clear_environment(command: &mut std::process::Command) {
    let own: Vec<(std::ffi::OsString, Option<std::ffi::OsString>)> = command
        .get_envs()
        .map(|(name, value)| (name.to_owned(), value.map(|value| value.to_owned())))
        .collect();
    command.env_clear();
    for (name, value) in crate::env::environment_matching(child_keeps_variable) {
        command.env(name, value);
    }
    for (name, value) in own {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

/// Run `command` to completion, collecting its output, killing it after
/// `limit`. stdout and stderr are piped; stdin is left as the caller set it.
/// stdout is capped at `stdout_max`, stderr kept by its end.
pub async fn run_capped(
    mut command: tokio::process::Command,
    limit: Duration,
    stdout_max: usize,
) -> Result<Output, RunError> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    use tokio::io::AsyncReadExt;
    command.as_std_mut().process_group(0);
    command.kill_on_drop(true).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(RunError::Spawn)?;
    let group = ProcessGroup::of(child.id());
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let finished = tokio::time::timeout(limit, async {
        let read_out = async {
            let mut buffer = Vec::new();
            if let Some(pipe) = stdout.as_mut() {
                let mut chunk = vec![0u8; READ_CHUNK];
                loop {
                    match pipe.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) if buffer.len() + read > stdout_max => {
                            // Stopped where it went past the cap; the child
                            // with it, so its wait ends.
                            group.kill();
                            return Err(RunError::OutputTooLarge(stdout_max));
                        }
                        Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                    }
                }
            }
            Ok(buffer)
        };
        let read_err = async {
            let mut buffer = Vec::new();
            if let Some(pipe) = stderr.as_mut() {
                let mut chunk = vec![0u8; READ_CHUNK];
                loop {
                    match pipe.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => keep_tail(&mut buffer, &chunk[..read]),
                    }
                }
            }
            tail(buffer)
        };
        // Once the child is done, what it started goes too, so the pipes
        // reach their end: its group is killed while the leader is still not
        // reaped (SD-60), and the leader reaped after.
        let wait = async {
            if let Some(pid) = group.leader() {
                leader_ends(pid).await;
            }
            group.kill();
            let status = child.wait().await;
            group.reaped();
            status
        };
        let (status, stdout, stderr) = tokio::join!(wait, read_out, read_err);
        let stdout = stdout?;
        status.map(|status| Output { status, stdout, stderr }).map_err(RunError::Wait)
    })
    .await;
    match finished {
        Ok(output) => output,
        Err(_) => {
            // Kill the group, then reap the leader, before returning, so a
            // slot held around this call is freed only once the process is
            // really gone.
            group.kill();
            let _ = child.wait().await;
            group.reaped();
            Err(RunError::TimedOut(limit))
        }
    }
}

/// [`run_capped`], after taking a turn at the media-job gate for `class`; the
/// slot is held until the child has exited or been killed.
pub async fn run_media_command_capped(
    command: tokio::process::Command,
    limit: Duration,
    class: MediaJobClass,
    stdout_max: usize,
) -> Result<Output, RunError> {
    run_holding(crate::arbiter::media::acquire(class).await, command, limit, stdout_max).await
}

/// [`run_capped`] while `slot` is held: it is dropped only once the child is
/// gone, killed or not.
async fn run_holding<S>(
    slot: S,
    command: tokio::process::Command,
    limit: Duration,
    stdout_max: usize,
) -> Result<Output, RunError> {
    let output = run_capped(command, limit, stdout_max).await;
    drop(slot);
    output
}

/// [`run_capped`] for synchronous code (the index worker's document extraction,
/// thumbnailing): both pipes are drained on their own threads so a full one
/// cannot stall the child, and a child past `limit` is killed and reaped.
pub fn run_blocking(command: std::process::Command, limit: Duration) -> Result<Output, RunError> {
    run_blocking_inner(command, None, limit, DEFAULT_STDOUT_MAX)
}

/// [`run_blocking`] with a stdout cap of the caller's.
pub fn run_blocking_capped(command: std::process::Command, limit: Duration, stdout_max: usize) -> Result<Output, RunError> {
    run_blocking_inner(command, None, limit, stdout_max)
}

/// [`run_blocking_capped`] with `input` written to the child's stdin (on its
/// own thread, so a child that writes before it has read everything cannot
/// deadlock against us).
pub fn run_blocking_with_input_capped(
    command: std::process::Command,
    input: Vec<u8>,
    limit: Duration,
    stdout_max: usize,
) -> Result<Output, RunError> {
    run_blocking_inner(command, Some(input), limit, stdout_max)
}

/// [`run_blocking_capped`] after a turn at the media-job gate for `class`, for
/// a tool started from synchronous code outside any slot (the upscale's
/// ImageMagick fallback, PA-263). Call it from a blocking thread: it waits
/// for the gate on the current runtime. Without a runtime (plain tests) it
/// runs ungated.
pub fn run_media_command_blocking_capped(
    command: std::process::Command,
    limit: Duration,
    class: MediaJobClass,
    stdout_max: usize,
) -> Result<Output, RunError> {
    let _slot = tokio::runtime::Handle::try_current()
        .ok()
        .map(|runtime| runtime.block_on(crate::arbiter::media::acquire(class)));
    run_blocking_capped(command, limit, stdout_max)
}

fn run_blocking_inner(
    mut command: std::process::Command,
    input: Option<Vec<u8>>,
    limit: Duration,
    stdout_max: usize,
) -> Result<Output, RunError> {
    use std::io::{Read, Write};
    use std::process::Stdio;
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    use std::os::unix::process::CommandExt;
    let mut child = command
        .process_group(0)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(RunError::Spawn)?;
    let group = ProcessGroup::of(Some(child.id()));
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // A write error means the child stopped reading; its exit status
        // tells the rest.
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    // Each pipe on a thread of its own. stdout past `stdout_max` makes the
    // reader stop (`None`) and say so: the group is killed from here, while
    // the leader is not reaped, never from a thread that cannot know whether
    // it is (SD-60). stderr keeps its end.
    let too_much = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let drain = |pipe: Option<Box<dyn Read + Send>>, cap: Option<usize>| {
        let (sender, receiver) = std::sync::mpsc::channel::<Option<Vec<u8>>>();
        let too_much = too_much.clone();
        std::thread::spawn(move || {
            let mut buffer = Vec::new();
            if let Some(mut pipe) = pipe {
                let mut chunk = vec![0u8; READ_CHUNK];
                loop {
                    match pipe.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => match cap {
                            Some(cap) if buffer.len() + read > cap => {
                                too_much.store(true, std::sync::atomic::Ordering::SeqCst);
                                let _ = sender.send(None);
                                return;
                            }
                            Some(_) => buffer.extend_from_slice(&chunk[..read]),
                            None => keep_tail(&mut buffer, &chunk[..read]),
                        },
                    }
                }
            }
            let _ = sender.send(Some(if cap.is_some() { buffer } else { tail(buffer) }));
        });
        receiver
    };
    let stdout = drain(child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>), Some(stdout_max));
    let stderr = drain(child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>), None);
    let deadline = Instant::now() + limit;
    // The leader is looked at without being reaped (`waitid` with
    // `WNOWAIT`), and its group killed before the reap, so that its number
    // cannot have been given to anyone else (SD-60). Polled from 1 ms up to
    // 50 ms: most of these tools finish in a few milliseconds, and a fixed
    // 50 ms step made every call that long.
    let mut pause = Duration::from_millis(1);
    let status = loop {
        let ended = leader_has_ended(child.id() as libc::pid_t);
        let overflowed = too_much.load(std::sync::atomic::Ordering::SeqCst);
        let timed_out = !matches!(ended, Ok(true)) && Instant::now() >= deadline;
        if matches!(ended, Ok(true)) || overflowed || timed_out || ended.is_err() {
            // The rest of the group too, so the readers reach the end of the
            // pipes; then the leader is reaped.
            group.kill();
            let reaped = child.wait();
            group.reaped();
            break match (ended, overflowed, timed_out) {
                (Err(error), _, _) => Err(RunError::Wait(error)),
                (_, true, _) => Err(RunError::OutputTooLarge(stdout_max)),
                (_, _, true) => Err(RunError::TimedOut(limit)),
                _ => reaped.map_err(RunError::Wait),
            };
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    };
    let drain_until = Instant::now() + PIPE_DRAIN_GRACE;
    let collect = |receiver: std::sync::mpsc::Receiver<Option<Vec<u8>>>| {
        receiver
            .recv_timeout(drain_until.saturating_duration_since(Instant::now()))
            .unwrap_or(Some(Vec::new()))
    };
    let stdout = collect(stdout);
    let stderr = collect(stderr).unwrap_or_default();
    let Some(stdout) = stdout else {
        return Err(RunError::OutputTooLarge(stdout_max));
    };
    status.map(|status| Output { status, stdout, stderr })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reason for the signal's place at the start of `main`: a request that
    /// comes before anyone asks is kept, not dropped. (Raised on SIGUSR1, which
    /// nothing else here handles, so that the run does not stop.)
    #[tokio::test]
    async fn a_stop_that_came_before_anyone_asked_is_kept() {
        let stop = StopSignal::install_for(&[tokio::signal::unix::SignalKind::user_defined1()]);
        assert!(!stop.is_requested());
        // SAFETY: raises a signal that the line above has taken.
        assert_eq!(unsafe { libc::raise(libc::SIGUSR1) }, 0);
        tokio::time::timeout(Duration::from_secs(5), stop.requested()).await.expect("the signal was not kept");
        assert!(stop.is_requested());
        // Asked again, and by a copy: still there.
        tokio::time::timeout(Duration::from_secs(1), stop.clone().requested()).await.unwrap();
    }

    /// A start that is blocked on a program does not hold a stop back.
    #[tokio::test]
    async fn blocking_work_is_given_up_when_a_stop_is_requested() {
        let (release, held) = std::sync::mpsc::channel::<()>();
        let stop = StopSignal::unarmed();
        let raise = stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            raise.request();
        });
        let began = Instant::now();
        let gave_up = blocking_unless_stopped(&stop, move || held.recv_timeout(Duration::from_secs(20)).is_ok()).await.unwrap();
        assert_eq!(gave_up, None);
        assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
        let _ = release.send(());

        // Work that ends first has its result.
        let done = blocking_unless_stopped(&StopSignal::unarmed(), || 7).await.unwrap();
        assert_eq!(done, Some(7));
    }

    /// The services' `main` takes the stop signals before anything that takes
    /// time (`forbid_inspection` is a system call; the runtime is a few
    /// milliseconds): a PID 1 drops a SIGTERM until it has a handler.
    #[test]
    fn the_services_take_the_stop_signals_before_they_start_anything() {
        for file in ["embedding_service.rs", "whisper_service.rs"] {
            let text = std::fs::read_to_string(std::path::Path::new(crate::source_scan::BACKEND_DIR).join("core/src/bin").join(file)).unwrap();
            let install = text.find("StopSignal::install()").unwrap_or_else(|| panic!("{file} does not take the stop signals"));
            for later in ["logging::init", "::run(", "use_broker"] {
                if let Some(at) = text.find(later) {
                    assert!(install < at, "{file}: {later} comes before the stop signals");
                }
            }
        }
    }

    #[tokio::test]
    async fn a_child_past_its_limit_is_killed_and_reaped() {
        let mut command = tokio::process::Command::new("sh");
        command.args(["-c", "echo $$; sleep 30"]);
        let started = Instant::now();
        let error = run_capped(command, Duration::from_millis(300), DEFAULT_STDOUT_MAX).await.unwrap_err();
        assert!(matches!(error, RunError::TimedOut(_)), "{error}");
        assert!(started.elapsed() < Duration::from_secs(5));

        let mut command = tokio::process::Command::new("sh");
        command.args(["-c", "printf out; printf err >&2"]);
        let output = run_capped(command, Duration::from_secs(5), DEFAULT_STDOUT_MAX).await.unwrap();
        assert!(output.status.success());
        assert_eq!((output.stdout.as_slice(), output.stderr.as_slice()), (b"out".as_slice(), b"err".as_slice()));
    }

    /// SC-15: what the child started goes with it. A grandchild holding the
    /// pipes kept the call from returning after the child had ended or
    /// been killed, and outlived it.
    #[test]
    fn the_childs_whole_group_is_killed() {
        let pid_file = std::env::temp_dir().join(format!("ai-router-group-{}", std::process::id()));
        let script = format!("sleep 30 & echo $! > {}; wait", pid_file.display());
        for (limit, ends_well) in [(Duration::from_millis(400), false), (Duration::from_secs(20), true)] {
            let mut command = std::process::Command::new("sh");
            // A grandchild that keeps the pipes: on its own when the child
            // ends at once, killed with the child when it times out.
            if ends_well {
                command.args(["-c", &format!("(sleep 30 & echo $! > {}) ; true", pid_file.display())]);
            } else {
                command.args(["-c", &script]);
            }
            let started = Instant::now();
            let result = run_blocking(command, limit);
            assert!(started.elapsed() < Duration::from_secs(10), "returned in {:?}", started.elapsed());
            assert_eq!(result.is_ok(), ends_well, "{result:?}");
            let grandchild: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
            std::thread::sleep(Duration::from_millis(100));
            // SAFETY: signal 0 only asks whether the process exists.
            assert_ne!(unsafe { libc::kill(grandchild, 0) }, 0, "the grandchild is gone");
        }
        let _ = std::fs::remove_file(&pid_file);
    }

    /// SC-14: stdout past the cap kills the child and fails the call;
    /// stderr keeps its end only.
    #[tokio::test]
    async fn output_past_the_cap_is_refused_and_stderr_keeps_its_end() {
        let flood = "head -c 50000000 /dev/zero";
        let mut command = std::process::Command::new("sh");
        command.args(["-c", flood]);
        let started = Instant::now();
        assert!(matches!(run_blocking_capped(command, Duration::from_secs(20), 1 << 20), Err(RunError::OutputTooLarge(_))));
        assert!(started.elapsed() < Duration::from_secs(10));
        let mut command = tokio::process::Command::new("sh");
        command.args(["-c", flood]);
        assert!(matches!(run_capped(command, Duration::from_secs(20), 1 << 20).await, Err(RunError::OutputTooLarge(_))));

        let mut command = std::process::Command::new("sh");
        command.args(["-c", "head -c 1000000 /dev/zero >&2; printf END >&2; printf ok"]);
        let output = run_blocking(command, Duration::from_secs(20)).unwrap();
        assert_eq!(output.stdout, b"ok");
        assert_eq!(output.stderr.len(), STDERR_TAIL);
        assert!(output.stderr.ends_with(b"END"));
        let mut command = tokio::process::Command::new("sh");
        command.args(["-c", "head -c 1000000 /dev/zero >&2; printf END >&2"]);
        let output = run_capped(command, Duration::from_secs(20), DEFAULT_STDOUT_MAX).await.unwrap();
        assert!(output.stderr.len() <= STDERR_TAIL && output.stderr.ends_with(b"END"));
    }

    #[tokio::test]
    async fn the_async_runner_kills_the_group_too() {
        let pid_file = std::env::temp_dir().join(format!("ai-router-group-async-{}", std::process::id()));
        let mut command = tokio::process::Command::new("sh");
        command.args(["-c", &format!("(sleep 30 & echo $! > {}) ; printf done", pid_file.display())]);
        let started = Instant::now();
        let output = run_capped(command, Duration::from_secs(20), DEFAULT_STDOUT_MAX).await.unwrap();
        assert_eq!(output.stdout, b"done");
        assert!(started.elapsed() < Duration::from_secs(10));
        let grandchild: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        // SAFETY: as above.
        assert_ne!(unsafe { libc::kill(grandchild, 0) }, 0);
        let _ = std::fs::remove_file(&pid_file);
    }

    /// SD-60: once the leader has been waited for, its number is not the
    /// group's to signal any more: a process that has since become the
    /// leader of that number (here: one that joined the group before the
    /// leader was reaped, which keeps the number in use) is left alone. A
    /// group not yet reaped is killed, whole.
    #[test]
    fn a_group_is_not_signalled_after_its_leader_is_reaped() {
        use std::os::unix::process::CommandExt;
        let sleeper = |group: i32| {
            std::process::Command::new("sleep").arg("30").process_group(group).spawn().unwrap()
        };
        let alive = |pid: u32| {
            // SAFETY: signal 0 only asks whether the process exists.
            unsafe { libc::kill(pid as i32, 0) == 0 }
        };
        for reaped in [true, false] {
            let mut leader = sleeper(0);
            let number = leader.id();
            let mut member = sleeper(number as i32);
            let group = ProcessGroup::of(Some(number));
            leader.kill().unwrap();
            // Ended, not yet reaped.
            while !leader_has_ended(number as i32).unwrap() {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(alive(number), "a leader that has ended is still there until it is reaped");
            leader.wait().unwrap();
            if reaped {
                group.reaped();
            }
            drop(group);
            std::thread::sleep(Duration::from_millis(100));
            // The member (still in the group of the leader's number) is
            // killed only where the group was not marked as reaped.
            assert_eq!(member.try_wait().unwrap().is_some(), !reaped, "reaped: {reaped}");
            let _ = member.kill();
            let _ = member.wait();
        }
    }

    /// The async wait for a leader's end, by its pidfd: it does not reap it
    /// (the group is killed first), and ends when the child does.
    #[tokio::test]
    async fn a_leader_is_waited_for_without_being_reaped() {
        use std::os::unix::process::CommandExt;
        let mut child = std::process::Command::new("sh").args(["-c", "sleep 0.3"]).process_group(0).spawn().unwrap();
        let pid = child.id() as i32;
        assert!(!leader_has_ended(pid).unwrap());
        let started = Instant::now();
        tokio::time::timeout(Duration::from_secs(10), leader_ends(pid)).await.expect("the end is seen");
        assert!(started.elapsed() >= Duration::from_millis(200), "waited for the end");
        assert!(leader_has_ended(pid).unwrap(), "still there, as a zombie");
        assert!(std::path::Path::new(&format!("/proc/{pid}")).exists(), "not reaped");
        assert!(child.wait().unwrap().success());
        // Reaped: a pid that is not ours is an end too.
        assert!(leader_has_ended(pid).unwrap());
    }

    #[test]
    fn the_blocking_runner_kills_too() {
        let mut command = std::process::Command::new("sleep");
        command.arg("30");
        let started = Instant::now();
        assert!(matches!(run_blocking(command, Duration::from_millis(300)), Err(RunError::TimedOut(_))));
        assert!(started.elapsed() < Duration::from_secs(5));
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "printf ok"]);
        assert_eq!(run_blocking(command, Duration::from_secs(5)).unwrap().stdout, b"ok");
        let command = std::process::Command::new("cat");
        let echoed = run_blocking_with_input_capped(command, vec![b'z'; 1 << 20], Duration::from_secs(5), DEFAULT_STDOUT_MAX).unwrap();
        assert_eq!(echoed.stdout.len(), 1 << 20, "a large input does not deadlock");
    }

    /// The slot is held while the command runs — and after a timeout, until
    /// the killed child is reaped.
    #[tokio::test]
    async fn the_media_slot_is_held_until_the_child_is_gone() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        struct Held(Arc<AtomicUsize>);
        impl Drop for Held {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let held = Arc::new(AtomicUsize::new(0));
        let slot = || {
            held.fetch_add(1, Ordering::SeqCst);
            Held(held.clone())
        };
        let mut command = tokio::process::Command::new("sleep");
        command.arg("0.3");
        let running = tokio::spawn(run_holding(slot(), command, Duration::from_secs(5), DEFAULT_STDOUT_MAX));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(held.load(Ordering::SeqCst), 1);
        running.await.unwrap().unwrap();
        assert_eq!(held.load(Ordering::SeqCst), 0);

        let mut command = tokio::process::Command::new("sleep");
        command.arg("30");
        assert!(run_holding(slot(), command, Duration::from_millis(200), DEFAULT_STDOUT_MAX).await.is_err());
        assert_eq!(held.load(Ordering::SeqCst), 0);
    }

    /// A function that builds an ffmpeg, ffprobe, exiftool or ImageMagick
    /// command hands it to a runner here (or returns it), and never waits on
    /// it itself: the photo preview, the face crop, the frame-rate probe,
    /// exiftool and the index worker's frames did, with no limit, inside a
    /// media-job slot (security-review-fixes-2026-10-06.md SR-71). Read from the
    /// source, a function at a time.
    #[test]
    fn no_media_tool_is_waited_on_without_a_limit() {
        use crate::source_scan::{production_lines, rust_sources};
        const BUILDERS: &[&str] = &[
            "ffmpeg::ffmpeg(",
            "ffmpeg::ffprobe(",
            "Converter::new(\"exiftool\")",
            "imagemagick::command(",
        ];
        const WAITS: &[&str] = &[".output()", ".status()", ".spawn()", "wait_with_output"];
        let starts_fn = |line: &str| {
            let mut rest = line.trim_start();
            for prefix in ["pub(crate) ", "pub(super) ", "pub ", "const ", "async ", "unsafe "] {
                rest = rest.strip_prefix(prefix).unwrap_or(rest);
            }
            rest.starts_with("fn ")
        };
        let mut found = Vec::new();
        for (rel, path) in rust_sources() {
            let text = std::fs::read_to_string(&path).unwrap();
            let mut function: Option<(usize, String)> = None;
            let mut regions = Vec::new();
            for (n, line) in production_lines(&text) {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                if starts_fn(line) {
                    regions.extend(function.take());
                    function = Some((n, String::new()));
                }
                if let Some((_, body)) = function.as_mut() {
                    body.push_str(line);
                    body.push('\n');
                }
            }
            regions.extend(function);
            for (n, body) in regions {
                let builds = BUILDERS.iter().any(|builder| body.contains(builder));
                let waits = WAITS.iter().any(|wait| body.contains(wait));
                if builds && waits {
                    found.push(format!("{rel}:{}", n + 1));
                }
            }
        }
        assert!(
            found.is_empty(),
            "run media tools through common::process (a limit, and the slot held until the child is gone):\n{}",
            found.join("\n")
        );
    }
}
