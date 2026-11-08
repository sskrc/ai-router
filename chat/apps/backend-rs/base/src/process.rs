//! Running the external tools — ffmpeg, yt-dlp, the helpers of the sandbox and
//! of the MCP servers — so that a wedged or abandoned one is killed and reaped,
//! never left running (audit stage 11).
//!
//! Every runner here puts a time limit on the child and marks it
//! `kill_on_drop`, so a request that goes away takes its child with it. A
//! child that outlives its limit is killed and waited for before the call
//! returns — and so before a count of runs held around it is given back:
//! giving it back while the process still ran let more work in than the count
//! was sized for (PA-99).
//!
//! (The copy's source is `core/src/process.rs` of AI-Router's `ai-router-core`;
//! the chat takes no turn at a media queue around a run, and reads no child's
//! output as it comes, so those runners did not come.)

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
/// it first thing at the start of the process: the chat server holds the
/// AI-Router tokens bound to the chat's and the external APIs' keys in its
/// memory (security-review-2026-10-06.md SR-38, security-review-2026-10-07.md
/// SC-47).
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
/// call that read them never returned (security-review-fixes-2026-10-07.md
/// SC-15).
///
/// The group is killed while its leader is still there, ended or not, but not
/// yet reaped: until then the leader's number is the group's, and no one else
/// can have it. Once the leader is reaped the number goes back to the pool,
/// and a `killpg` of it could reach a stranger's group, from a server that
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
fn leader_has_ended(pid: libc::pid_t) -> std::io::Result<bool> {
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

/// The most a child may write to stdout before it is killed, unless its
/// caller sets its own ([`run_capped`], [`run_blocking_capped`],
/// `Converter::limit_stdout`). Both pipes were read whole into memory: a
/// converter that a crafted file took over could fill the root server's
/// with no end (security-review-2026-10-07.md SC-14).
pub const DEFAULT_STDOUT_MAX: usize = 256 * 1024 * 1024;

/// How much of stderr is kept: its end, where the error is.
pub const STDERR_TAIL: usize = 64 * 1024;

/// Bytes read from a pipe at a time.
const READ_CHUNK: usize = 64 * 1024;

/// Appends `chunk` to `buffer` and keeps only the last `STDERR_TAIL` bytes.
fn keep_tail(buffer: &mut Vec<u8>, chunk: &[u8]) {
    buffer.extend_from_slice(chunk);
    if buffer.len() > 2 * STDERR_TAIL {
        buffer.drain(..buffer.len() - STDERR_TAIL);
    }
}

fn tail(mut buffer: Vec<u8>) -> Vec<u8> {
    if buffer.len() > STDERR_TAIL {
        buffer.drain(..buffer.len() - STDERR_TAIL);
    }
    buffer
}

/// How long the readers of a finished child's pipes are waited for once its
/// group is gone. Something outside the group can still hold a pipe (a
/// descendant that started a session of its own); its output is given up
/// rather than the caller.
const PIPE_DRAIN_GRACE: Duration = Duration::from_secs(5);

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
/// directories, and the GPU runtimes' own variables (device selection and
/// driver paths for CUDA, ROCm, Vulkan, VA-API, ggml).
const CHILD_ENV_PREFIXES: &[&str] = &[
    "LC_", "XDG_", "CUDA_", "NVIDIA_", "GGML_", "HIP_", "ROCR_", "HSA_", "VK_", "LIBVA_", "OMP_",
];

/// Whether a child started with an emptied environment keeps `name` (a
/// converter keeps a part of these: `converter_keeps_variable`). No key or
/// token of this system has one of these names.
pub fn child_keeps_variable(name: &str) -> bool {
    CHILD_ENV_NAMES.contains(&name)
        || CHILD_ENV_PREFIXES
            .iter()
            .any(|prefix| name.len() > prefix.len() && name.starts_with(prefix))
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
            // count held around this call is given back only once the process
            // is really gone.
            group.kill();
            let _ = child.wait().await;
            group.reaped();
            Err(RunError::TimedOut(limit))
        }
    }
}

/// [`run_capped`] for synchronous code (the MCP servers' leftovers, a
/// workspace's removal): both pipes are drained on their own threads so a full
/// one cannot stall the child, and a child past `limit` is killed and reaped.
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
        let pid_file = std::env::temp_dir().join(format!("ai-chat-group-{}", std::process::id()));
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
        let pid_file = std::env::temp_dir().join(format!("ai-chat-group-async-{}", std::process::id()));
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

    /// A child keeps the locale, its places and the runtimes' variables, and
    /// nothing named like a key or a token.
    #[test]
    fn a_child_keeps_no_secret_by_its_name() {
        for kept in ["PATH", "HOME", "LANG", "LC_ALL", "CUDA_VISIBLE_DEVICES", "XDG_RUNTIME_DIR"] {
            assert!(child_keeps_variable(kept), "{kept}");
        }
        for dropped in ["AI_CHAT_LOG", "ANTHROPIC_API_KEY", "OPENAI_API_KEY", "MCP_SERVER_KEY", "LC_", "TOKEN", "AWS_SECRET_ACCESS_KEY"] {
            assert!(!child_keeps_variable(dropped), "{dropped}");
        }
    }
}
