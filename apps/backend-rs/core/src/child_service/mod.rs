//! The life of a child process that a service holds for its model: the
//! Whisper service's `whisper-server` and the embedding service's
//! `llama-server` (embedding-not-resident-2026-11-15.md, step E1).
//!
//! A service of this kind loads its model by starting the child (on the first
//! request or on `POST /api/ai/load`) and unloads it by killing the child:
//! the end of the process is the one sure sign that the memory is back. What
//! the two services share is here, and each keeps what is its own (the
//! request it serves and the lock it serves it under):
//!
//! - a port for the child, and the proof that the socket answering on it is
//!   the child's own ([`pick_free_port`], [`listener_belongs_to`],
//!   [`wait_until_ready`]);
//! - the end of a child ([`kill_and_reap`]);
//! - what `/api/ai/status` says without taking the service's lock: whether the
//!   model is loaded and what it takes of the device ([`Resident`]);
//! - the clock of a service that unloads itself when it is not used
//!   ([`IdleClock`]); the Whisper service does not keep one;
//! - the end of a child's stderr, read so that the child never blocks on a
//!   full pipe ([`StderrTail`]).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A free port on the loopback, as the OS gives it now. The port is free
/// again when this returns: whoever starts a child on it checks the socket
/// that answers is the child's ([`listener_belongs_to`]).
pub fn pick_free_port() -> Option<u16> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|listener| listener.local_addr().ok())
        .map(|addr| addr.port())
}

/// Whether the socket listening on 127.0.0.1:`port` is one process `pid`
/// holds. `pick_free_port` frees the port before the child binds it, and the
/// start check took any answer on it: a local user who took the port in
/// between was sent the WAVs made from other users' videos and answered with
/// transcripts of their own (security-review-2026-10-07.md SC-16).
pub fn listener_belongs_to(pid: u32, port: u16) -> bool {
    let Some(inode) = listening_inode(port) else {
        return false;
    };
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
        return false;
    };
    let wanted = format!("socket:[{inode}]");
    entries
        .flatten()
        .any(|entry| std::fs::read_link(entry.path()).is_ok_and(|target| target.as_os_str() == wanted.as_str()))
}

/// The inode of the socket listening on 127.0.0.1:`port`, from
/// `/proc/net/tcp`.
fn listening_inode(port: u16) -> Option<u64> {
    let table = std::fs::read_to_string("/proc/net/tcp").ok()?;
    table.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        // sl local_address rem_address st ... inode (the tenth field);
        // 0A is LISTEN. The address is in host byte order.
        if fields.len() < 10 || fields[3] != "0A" {
            return None;
        }
        let (address, local_port) = fields[1].split_once(':')?;
        let loopback = address == "0100007F" || address == "7F000001";
        (loopback && u16::from_str_radix(local_port, 16).ok()? == port).then(|| fields[9].parse().ok())?
    })
}

/// Kill `child` and wait for it: when this returns the process is gone and
/// its memory is back.
pub async fn kill_and_reap(child: &mut tokio::process::Child) {
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// How [`wait_until_ready`] waits for a child.
pub struct ReadyWait<'a> {
    /// What the child is, for the log ("whisper-server").
    pub program: &'a str,
    /// Which binary it is, for the log.
    pub candidate: &'a str,
    /// How many looks it takes before the child is given up.
    pub attempts: usize,
    /// The pause between two looks.
    pub poll: Duration,
    /// The time by which the child has to be ready, whatever the looks took:
    /// a child that takes the connection and never answers is given up at
    /// this time, not after its looks (each may take its timeout).
    pub deadline: Instant,
    /// Set by whoever wants the wait to end (an unload that came while the
    /// child was loading): the child is given up at the next look.
    pub cancelled: Option<&'a AtomicBool>,
}

/// Wait until the child answers a GET of `probe_url` with a success, and the
/// socket that answered on `port` is the child's own (SC-16). `false` when it
/// ended, when another process answered on its port, when it did not answer
/// by the deadline or the looks, or when the wait was cancelled (the caller
/// kills it then).
pub async fn wait_until_ready(child: &mut tokio::process::Child, client: &reqwest::Client, probe_url: &str, port: u16, wait: &ReadyWait<'_>) -> bool {
    for _ in 0..wait.attempts {
        if wait.cancelled.is_some_and(|cancelled| cancelled.load(Ordering::Relaxed)) {
            tracing::info!(candidate = wait.candidate, "{} was not waited for any longer", wait.program);
            return false;
        }
        if Instant::now() >= wait.deadline {
            tracing::warn!(candidate = wait.candidate, "{} was not ready in time", wait.program);
            return false;
        }
        if let Ok(Some(status)) = child.try_wait() {
            tracing::warn!(candidate = wait.candidate, %status, "{} exited during startup", wait.program);
            return false;
        }
        if let Ok(response) = client.get(probe_url).timeout(Duration::from_secs(2)).send().await {
            if response.status().is_success() {
                // The answer has to be the child's (SC-16).
                if child.id().is_some_and(|pid| listener_belongs_to(pid, port)) {
                    return true;
                }
                tracing::warn!(port, candidate = wait.candidate, "another process answered on {}'s port; not using it", wait.program);
                return false;
            }
        }
        tokio::time::sleep(wait.poll).await;
    }
    false
}

/// Whether `pid` is `ancestor` or one of its descendants, by the parents in
/// `/proc`. `None` when `/proc` has no such process in this PID namespace (a
/// process of another namespace has the number the driver gave, which is not
/// one here).
pub fn descends_from(pid: u32, ancestor: u32) -> Option<bool> {
    let mut current = pid;
    for _ in 0..64 {
        if current == ancestor {
            return Some(true);
        }
        if current <= 1 {
            return Some(false);
        }
        let stat = match std::fs::read_to_string(format!("/proc/{current}/stat")) {
            Ok(stat) => stat,
            // Not there: the first look says "not in this namespace"; a parent
            // that vanished on the way is no descendant.
            Err(_) => return if current == pid { None } else { Some(false) },
        };
        // `pid (comm) state ppid ...`; comm may hold spaces and brackets.
        let after = stat.rsplit_once(')')?.1;
        current = after.split_whitespace().nth(1)?.parse().ok()?;
    }
    Some(false)
}

/// The process the driver listed anew while the child started, taken for the
/// child's own only when it can be: one that is visible here and is not the
/// child or its descendant is another process that began to use the device at
/// the same moment (its memory is not the model's). One that is not visible
/// here is of another namespace, as the unit's own one is: it cannot be
/// checked, and is taken.
pub fn adopt_device_pid(found: Option<u32>, child_pid: Option<u32>) -> Option<u32> {
    let (found, child) = (found?, child_pid?);
    match descends_from(found, child) {
        Some(false) => {
            tracing::warn!(found, child, "a process that is not the child began to use the device as it started; its memory is not reported as the model's");
            None
        }
        Some(true) | None => Some(found),
    }
}

/// What `status` says of the child without taking the lock a request holds
/// for its whole run: whether the model is loaded, and what it takes of the
/// device. A hand-kept mirror of the session, written after every change of it.
#[derive(Debug)]
pub struct Resident {
    /// Mirrors `session.is_some()`.
    loaded: AtomicBool,
    /// The pid of the child that holds the model (0 when none).
    child_pid: AtomicU32,
    /// The number the driver gives the child, found when it began to use the
    /// device (a unit in its own PID namespace does not know the host's
    /// number for it); 0 when not found.
    device_pid: AtomicU32,
}

impl Resident {
    pub fn new(loaded: bool) -> Self {
        Self { loaded: AtomicBool::new(loaded), child_pid: AtomicU32::new(0), device_pid: AtomicU32::new(0) }
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded.load(Ordering::Relaxed)
    }

    /// Record the session state after every mutation, so `status` never has
    /// to look inside the lock.
    pub fn mark_loaded(&self, loaded: bool) {
        self.loaded.store(loaded, Ordering::Relaxed);
        if !loaded {
            self.child_pid.store(0, Ordering::Relaxed);
            self.device_pid.store(0, Ordering::Relaxed);
        }
    }

    /// [`Self::mark_loaded`] for a child just started: its pid, or none.
    pub fn mark_session(&self, child_pid: Option<u32>) {
        self.child_pid.store(child_pid.unwrap_or(0), Ordering::Relaxed);
        self.loaded.store(child_pid.is_some(), Ordering::Relaxed);
    }

    /// Runs `start` (which starts the child) and finds which process of the
    /// driver's list the child is: the one that was not there before it
    /// started, if it can be the child's ([`adopt_device_pid`]; `child_pid_of`
    /// says the child's own number). `Some` from `start` is the child; the
    /// number is kept for [`Self::vram_bytes`].
    pub async fn find_device_pid<T>(&self, start: impl std::future::Future<Output = Option<T>>, child_pid_of: impl Fn(&T) -> Option<u32>) -> Option<T> {
        let before = crate::gpu_memory::compute_pids().await;
        let started = start.await;
        let found = match (&started, before) {
            (Some(_), Some(before)) => crate::gpu_memory::compute_pids().await.and_then(|after| crate::gpu_memory::the_new_pid(&before, &after)),
            _ => None,
        };
        let adopted = adopt_device_pid(found, started.as_ref().and_then(&child_pid_of));
        self.device_pid.store(adopted.unwrap_or(0), Ordering::Relaxed);
        started
    }

    /// What the model takes of the device: the child's, which only a loaded
    /// model has. `None` when the machine cannot say (no NVIDIA tool, or the
    /// child is not in the tool's view). The number the driver gave the child
    /// is the one asked for when it was found; the child's own number is the
    /// driver's only where there is no namespace between them, so it is asked
    /// for when none was found.
    pub async fn vram_bytes(&self) -> Option<u64> {
        let device = self.device_pid.load(Ordering::Relaxed);
        let pid = if device != 0 { device } else { self.child_pid.load(Ordering::Relaxed) };
        if self.is_loaded() && pid != 0 {
            crate::gpu_memory::process_memory(&[pid]).await
        } else {
            None
        }
    }
}

/// When the model was last used, for a service that unloads it when it has not
/// been for a while. The service tells the clock the time (`now`), so that a
/// test can move it without waiting.
#[derive(Debug)]
pub struct IdleClock {
    last_used: parking_lot::Mutex<Instant>,
}

impl IdleClock {
    pub fn new(now: Instant) -> Self {
        Self { last_used: parking_lot::Mutex::new(now) }
    }

    /// The model was used (a request began or ended, or it was loaded) at `now`.
    pub fn touch(&self, now: Instant) {
        *self.last_used.lock() = now;
    }

    pub fn idle_for(&self, now: Instant) -> Duration {
        now.saturating_duration_since(*self.last_used.lock())
    }

    /// Whether the model has been idle for `timeout` at `now`. `None` is a
    /// service that does not unload itself.
    pub fn is_due(&self, timeout: Option<Duration>, now: Instant) -> bool {
        timeout.is_some_and(|timeout| self.idle_for(now) >= timeout)
    }
}

/// The end of a child's stderr, kept while the child runs. A child's stderr
/// that nobody reads fills its pipe (64 KiB) and the child blocks in its next
/// log line; one read into memory without a limit grows with it. This reads it
/// to its end, in chunks, and keeps the last [`crate::process::STDERR_TAIL`]
/// bytes, for the log when the child fails to start or ends.
#[derive(Debug)]
pub struct StderrTail {
    kept: std::sync::Arc<parking_lot::Mutex<Vec<u8>>>,
    reader: tokio::task::JoinHandle<()>,
}

impl StderrTail {
    /// Takes the child's stderr (it was started with `Stdio::piped()`) and
    /// reads it in a task of its own, which ends with the pipe.
    pub fn attach(child: &mut tokio::process::Child) -> Option<Self> {
        use tokio::io::AsyncReadExt;
        let mut pipe = child.stderr.take()?;
        let kept = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
        let writer = kept.clone();
        let reader = tokio::spawn(async move {
            let mut chunk = vec![0u8; crate::process::READ_CHUNK];
            loop {
                match pipe.read(&mut chunk).await {
                    // The end of the pipe, or a pipe that cannot be read: not a
                    // reason to read it again at once.
                    Ok(0) | Err(_) => break,
                    Ok(read) => crate::process::keep_tail(&mut writer.lock(), &chunk[..read]),
                }
            }
        });
        Some(Self { kept, reader })
    }

    /// The last `max_chars` characters kept, trimmed, for a log line.
    pub fn last_text(&self, max_chars: usize) -> String {
        let text = String::from_utf8_lossy(&self.kept.lock()).into_owned();
        let text = text.trim();
        let skip = text.chars().count().saturating_sub(max_chars);
        text.chars().skip(skip).collect()
    }
}

impl Drop for StderrTail {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

#[cfg(test)]
mod tests;
