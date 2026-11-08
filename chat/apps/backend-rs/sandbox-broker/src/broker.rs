//! The broker: who may ask, the machine's places among the runs, one run from
//! the request to the reply, and the sweeps of what runs left
//! (chat-product-split-k2-2026-11-08.md).
//!
//! It runs as root under its own unit, in the machine's mount namespace (the
//! workspaces it mounts are bound into the containers by docker's daemon, which
//! sees the machine's mounts), and listens on the socket its socket unit holds
//! (`chat/deploy/sandbox-broker`). A connection is answered only for a peer among
//! its clients (`SO_PEERCRED`), before a byte of the request is read.
//!
//! It holds docker's socket, so a broker taken over is as good as root. What
//! keeps it is how little it takes: a request of a few fixed fields
//! (`wire`), held to its maxima before anything is done, and one `docker run`
//! whose every argument is its own (`docker::run_args`).

use crate::config::Maxima;
use crate::docker;
use crate::wire::{read_bytes, read_frame, write_frame, Names, Part, Ran, Reply, Request, RunRequest, Status, Tail, RUNS, STREAM_TAIL_BYTES};
use crate::workspace::{self, MIB};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::process::Command;
use tokio::sync::{watch, Semaphore};

/// How long the broker waits for a request's frame once connected: a client that
/// is the chat server sends it at once.
pub const REQUEST_WAIT: Duration = Duration::from_secs(5);

/// How long it waits for the code and the inputs after the frame.
pub const BODY_WAIT: Duration = Duration::from_secs(60);

/// How long a run waits for a place among the machine's runs before it is refused.
pub const QUEUE_WAIT: Duration = Duration::from_secs(60);

/// How long the reply may take to be read.
pub const REPLY_WAIT: Duration = Duration::from_secs(60);

/// What the broker waits for, at most: the constants above (the tests' brokers
/// wait less).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waits {
    pub request: Duration,
    pub body: Duration,
    pub queue: Duration,
    pub reply: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Waits { request: REQUEST_WAIT, body: BODY_WAIT, queue: QUEUE_WAIT, reply: REPLY_WAIT }
    }
}

/// How long the `docker run` client's pipes get to end once the client has exited.
pub const EXIT_GRACE: Duration = Duration::from_secs(10);

/// How long an answer of [`Broker::status`] is reused: the chat server asks every
/// few seconds, and each answer asks docker three times.
pub const STATUS_KEPT: Duration = Duration::from_secs(5);

/// The most connections at once, whatever they ask.
pub const MAX_CONNECTIONS: usize = 64;

const READ_CHUNK: usize = 8 * 1024;

/// The broker's state: who may ask, the most a run may take, the places among
/// the runs, and the runs going on (by their containers' names).
pub struct Broker {
    clients: Vec<u32>,
    runs_dir: PathBuf,
    max: Maxima,
    concurrent: usize,
    /// What its runs go by: the chat's (`wire::RUNS`), or a test's own.
    names: Names,
    waits: Waits,
    /// A place for each container at once.
    slots: Arc<Semaphore>,
    /// As many runs may wait for a place, holding their inputs, as may run.
    waiting: Arc<Semaphore>,
    connections: Arc<Semaphore>,
    status: tokio::sync::Mutex<Option<(Instant, Status)>>,
    active: Arc<Mutex<HashSet<String>>>,
    stopping: watch::Sender<bool>,
}

/// A run going on, by its container's name, until dropped: the sweeps leave it alone.
struct Active {
    names: Arc<Mutex<HashSet<String>>>,
    name: String,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.names.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&self.name);
    }
}

/// How a run's wait ended.
enum End {
    Exited(Option<i32>),
    TimedOut,
    /// The client went away, or the broker is stopping: nobody reads the result.
    Abandoned,
}

impl Broker {
    /// A broker for the peers `clients` (uids), with the runs' directories under
    /// `runs_dir`, `concurrent` containers at once, each held to `max`.
    pub fn new(clients: Vec<u32>, runs_dir: PathBuf, concurrent: usize, max: Maxima) -> Arc<Self> {
        Self::made(clients, runs_dir, concurrent, max, RUNS, Waits::default())
    }

    /// A broker of a test's own: its runs go by the tests' names
    /// (`wire::TEST_RUNS`), which no broker of a machine's sweeps, and its waits are
    /// the test's.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_tests(clients: Vec<u32>, runs_dir: PathBuf, concurrent: usize, max: Maxima, waits: Waits) -> Arc<Self> {
        Self::made(clients, runs_dir, concurrent, max, crate::wire::TEST_RUNS, waits)
    }

    fn made(clients: Vec<u32>, runs_dir: PathBuf, concurrent: usize, max: Maxima, names: Names, waits: Waits) -> Arc<Self> {
        let concurrent = concurrent.max(1);
        Arc::new(Self {
            clients,
            runs_dir,
            max,
            concurrent,
            names,
            waits,
            slots: Arc::new(Semaphore::new(concurrent)),
            waiting: Arc::new(Semaphore::new(concurrent)),
            connections: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
            status: tokio::sync::Mutex::new(None),
            active: Arc::default(),
            stopping: watch::channel(false).0,
        })
    }

    /// The containers of the runs going on now, by name.
    pub fn active(&self) -> Vec<String> {
        let mut names: Vec<String> = self.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).iter().cloned().collect();
        names.sort();
        names
    }

    fn is_active(names: &Mutex<HashSet<String>>, name: &str) -> bool {
        names.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains(name)
    }

    /// Hold the container `name` as a run going on would (the sweep's test).
    #[cfg(test)]
    pub(crate) fn hold_for_test(&self, name: &str) {
        self.active.lock().unwrap().insert(name.to_string());
    }

    /// Take a place among the runs as a run would (the tests of the queue).
    #[cfg(test)]
    pub(crate) fn take_place_for_test(&self) -> tokio::sync::OwnedSemaphorePermit {
        self.slots.clone().try_acquire_owned().expect("a free place")
    }

    /// Stop taking connections, and stop the runs going on (their containers are
    /// removed, and their clients are not answered).
    pub fn stop(&self) {
        self.stopping.send_replace(true);
    }

    async fn stopped(&self) {
        let mut stopping = self.stopping.subscribe();
        let _ = stopping.wait_for(|stopping| *stopping).await;
    }

    /// Whether every run has given its place back within `wait`.
    pub async fn drained(&self, wait: Duration) -> bool {
        tokio::time::timeout(wait, self.slots.acquire_many(self.concurrent as u32)).await.is_ok_and(|permits| permits.is_ok())
    }

    /// Take connections on `listener` until [`Self::stop`].
    pub async fn serve(self: &Arc<Self>, listener: UnixListener) {
        loop {
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                () = self.stopped() => return,
            };
            match accepted {
                Ok((stream, _)) => {
                    let Ok(permit) = self.connections.clone().try_acquire_owned() else {
                        tracing::warn!("a connection was closed: {MAX_CONNECTIONS} are open");
                        continue;
                    };
                    let broker = self.clone();
                    tokio::spawn(async move {
                        broker.connection(stream).await;
                        drop(permit);
                    });
                }
                Err(error) => {
                    tracing::warn!(%error, "a connection could not be taken");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }

    /// One connection: the peer, the request, and its answer.
    async fn connection(self: Arc<Self>, mut stream: UnixStream) {
        // The peer first, before a byte of the request is read: anyone else is
        // answered and let go, not given time to hold a place (SD-16).
        let peer = match stream.peer_cred() {
            Ok(credentials) => credentials.uid(),
            Err(error) => {
                tracing::warn!(%error, "the peer of a connection is not known");
                return;
            }
        };
        if !self.clients.contains(&peer) {
            return refuse(&mut stream, format!("uid {peer} may not ask the sandbox broker")).await;
        }
        let request = match tokio::time::timeout(self.waits.request, read_frame::<_, Request>(&mut stream)).await {
            Ok(Ok(request)) => request,
            Ok(Err(error)) => return refuse(&mut stream, format!("not a request: {error}")).await,
            Err(_) => return refuse(&mut stream, "the request did not arrive in time".to_string()).await,
        };
        match request {
            Request::Status {} => {
                let status = self.status().await;
                let _ = tokio::time::timeout(self.waits.reply, write_frame(&mut stream, &Reply::Status(status))).await;
            }
            Request::Run(request) => self.run(stream, request).await,
        }
    }

    /// Whether a run can start now (docker, gVisor's runtime, the image), as
    /// docker said at most [`STATUS_KEPT`] ago.
    pub async fn status(&self) -> Status {
        let mut kept = self.status.lock().await;
        if let Some((at, status)) = kept.as_ref() {
            if at.elapsed() < STATUS_KEPT {
                return status.clone();
            }
        }
        let status = docker::status().await;
        *kept = Some((Instant::now(), status.clone()));
        status
    }

    /// One run, from its request to its reply.
    async fn run(self: &Arc<Self>, mut stream: UnixStream, request: RunRequest) {
        if let Some(reason) = self.max.refusal(&request) {
            return refuse(&mut stream, reason).await;
        }
        // As many runs may wait, holding their inputs, as may run; past that the
        // broker is full and the run is refused at once.
        let Ok(waiting) = self.waiting.clone().try_acquire_owned() else {
            return refuse(&mut stream, format!("the broker is full: {} runs may wait for a place at once (as many as may run), and as many are waiting or sending their inputs; try again shortly", self.concurrent)).await;
        };
        let (code, inputs) = match tokio::time::timeout(self.waits.body, read_body(&mut stream, &request)).await {
            Ok(Ok(body)) => body,
            Ok(Err(error)) => return refuse(&mut stream, format!("the code and the inputs did not arrive: {error}")).await,
            Err(_) => return refuse(&mut stream, "the code and the inputs did not arrive in time".to_string()).await,
        };
        // Nothing more is to come from the client: from here, its socket readable is the client gone.
        let slot = tokio::select! {
            slot = tokio::time::timeout(self.waits.queue, self.slots.clone().acquire_owned()) => match slot {
                Ok(Ok(slot)) => slot,
                _ => return refuse(&mut stream, format!("no place among the {} runs came free in {} seconds", self.concurrent, self.waits.queue.as_secs())).await,
            },
            () = client_gone(&stream) => return,
            () = self.stopped() => return,
        };
        drop(waiting);
        // Nothing runs where docker lacks what a run is held to (gVisor's runtime
        // with docker's seccomp profile, the image), whatever the client was told
        // before: the answer is kept a few seconds.
        let status = self.status().await;
        if !status.ready {
            return refuse(&mut stream, status.problem.unwrap_or_else(|| "no run can start here".to_string())).await;
        }

        let name = format!("{}{}", self.names.prefix, uuid::Uuid::new_v4().simple());
        // Before the directory and the container are made: the sweeps leave a run's alone.
        self.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(name.clone());
        let active = Active { names: self.active.clone(), name: name.clone() };
        let limits = request.limits;
        let writable = limits.workspace_mb.saturating_mul(MIB);
        let prepared = {
            let (base, prefix, name) = (self.runs_dir.clone(), self.names.prefix, name.clone());
            tokio::task::spawn_blocking(move || workspace::prepare(&base, prefix, &name, &code, &inputs, writable)).await
        };
        let workspace = match prepared {
            Ok(Ok(workspace)) => workspace,
            Ok(Err(error)) => return refuse(&mut stream, format!("the run's workspace: {error}")).await,
            Err(error) => return refuse(&mut stream, format!("the run's workspace: {error}")).await,
        };

        let started = Instant::now();
        let spawned = Command::new(docker::DOCKER)
            .args(docker::run_args(&name, self.names.label, &workspace.dir, &limits))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(error) => return refuse(&mut stream, format!("docker could not start: {error}")).await,
        };
        let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            docker::stop_container(child, &name).await;
            return refuse(&mut stream, "docker's output could not be read".to_string()).await;
        };
        let stdout = tokio::spawn(read_tail(stdout, STREAM_TAIL_BYTES as usize));
        let stderr = tokio::spawn(read_tail(stderr, STREAM_TAIL_BYTES as usize));

        let end = tokio::select! {
            status = child.wait() => End::Exited(status.ok().and_then(|status| status.code())),
            () = tokio::time::sleep(Duration::from_secs(limits.timeout_seconds)) => End::TimedOut,
            () = client_gone(&stream) => End::Abandoned,
            () = self.stopped() => End::Abandoned,
        };
        // The container goes before the place and the workspace are given back. A
        // client that exited took it with it (`--rm`), unless it ended without
        // waiting for that (killed, or docker's `--rm` gave up): it is removed then
        // too, and one already gone counts as removed.
        if matches!(end, End::Exited(_)) {
            docker::remove_until_gone(&name).await;
        } else {
            docker::stop_container(child, &name).await;
        }
        let (stdout, stderr) = (join_tail(stdout).await, join_tail(stderr).await);
        let (exit_code, timed_out) = match end {
            End::Exited(code) => (code, false),
            End::TimedOut => (None, true),
            End::Abandoned => {
                drop(workspace);
                drop(active);
                drop(slot);
                tracing::info!(container = %name, "a run was stopped: its client went away, or the broker is stopping");
                return;
            }
        };
        let collected = {
            let (dir, inputs, files, bytes) = (workspace.dir.clone(), workspace.input_names.clone(), limits.output_files, limits.output_bytes);
            tokio::task::spawn_blocking(move || workspace::collect_outputs(&dir, &inputs, files, bytes)).await
        };
        let (outputs, dropped_outputs) = collected.unwrap_or_default();
        drop(workspace);
        drop(active);
        drop(slot);

        let ran = Ran {
            exit_code,
            timed_out,
            stdout: Tail { bytes: stdout.bytes.len() as u64, dropped: stdout.dropped },
            stderr: Tail { bytes: stderr.bytes.len() as u64, dropped: stderr.dropped },
            outputs: outputs.iter().map(|(name, bytes)| Part { name: name.clone(), bytes: bytes.len() as u64 }).collect(),
            dropped_outputs,
            duration_ms: started.elapsed().as_millis() as u64,
        };
        let sent = async {
            write_frame(&mut stream, &Reply::Ran(ran)).await?;
            stream.write_all(&stdout.bytes).await?;
            stream.write_all(&stderr.bytes).await?;
            for (_, bytes) in &outputs {
                stream.write_all(bytes).await?;
            }
            stream.flush().await
        };
        if !matches!(tokio::time::timeout(self.waits.reply, sent).await, Ok(Ok(()))) {
            tracing::warn!(container = %name, "a run's result could not be sent: its client went away");
        }
    }

    /// Remove the containers of the broker's label (`docker::list_args`) and run
    /// directories that belong to no run going on: what a run left when the
    /// broker went down (a container whose code stopped its `timeout` among it,
    /// `docker.rs`), or when `docker rm` failed (SC-49). Called when the broker
    /// starts and every `sweep_seconds` after. Only what has the broker's label and
    /// a run's name is looked at; each is asked whether a run holds it as it is
    /// found (a run is active before its directory and container are made).
    pub async fn sweep(&self) {
        let mut containers = 0;
        if let Some(names) = docker::listed_containers(self.names.label).await {
            for name in names {
                if !name.starts_with(self.names.prefix) || Self::is_active(&self.active, &name) {
                    continue;
                }
                if docker::remove_container(&name).await {
                    containers += 1;
                } else {
                    tracing::warn!(container = %name, "a container a run left could not be removed");
                }
            }
        }
        let (base, prefix, active) = (self.runs_dir.clone(), self.names.prefix, self.active.clone());
        let directories = tokio::task::spawn_blocking(move || workspace::sweep_run_directories(&base, prefix, |name| Self::is_active(&active, name))).await.unwrap_or(0);
        if containers > 0 || directories > 0 {
            tracing::info!(containers, directories, "what runs left was removed");
        }
    }
}

/// Tell the client its run is not started, for `reason`.
async fn refuse(stream: &mut UnixStream, reason: String) {
    tracing::warn!(%reason, "a request was refused");
    let _ = tokio::time::timeout(REPLY_WAIT, write_frame(stream, &Reply::Refused { reason })).await;
}

/// The code's bytes and the inputs', as the request announced them (it was held
/// to the maxima before this).
async fn read_body(stream: &mut UnixStream, request: &RunRequest) -> std::io::Result<(Vec<u8>, Vec<(String, Vec<u8>)>)> {
    let code = read_bytes(stream, request.code_bytes).await?;
    let mut inputs = Vec::with_capacity(request.inputs.len());
    for part in &request.inputs {
        inputs.push((part.name.clone(), read_bytes(stream, part.bytes).await?));
    }
    Ok((code, inputs))
}

/// When the client has gone: its side shut, closed, or anything sent after a
/// request that asks for nothing more.
async fn client_gone(stream: &UnixStream) {
    loop {
        if stream.readable().await.is_err() {
            return;
        }
        let mut byte = [0u8; 1];
        match stream.try_read(&mut byte) {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
            _ => return,
        }
    }
}

/// The end of one output stream, and whether anything before it was thrown away.
#[derive(Debug, Default)]
pub struct StreamTail {
    pub bytes: Vec<u8>,
    pub dropped: bool,
}

/// Read `reader` to its end, keeping only the last `keep` bytes.
///
/// The container's `--memory` does not cover this process, so what the run
/// prints is never held whole here (security-review-2026-10-06.md SR-27). It is
/// still read to the end rather than left in the pipe: a full pipe would stall a
/// run that prints a lot until its timeout, and the end is the part worth having
/// (the traceback). The buffer is allocated once and does not grow.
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

/// The reader's result, or nothing if it has not finished soon after the client exited.
async fn join_tail(reader: tokio::task::JoinHandle<StreamTail>) -> StreamTail {
    let abort = reader.abort_handle();
    match tokio::time::timeout(EXIT_GRACE, reader).await {
        Ok(Ok(tail)) => tail,
        _ => {
            abort.abort();
            StreamTail::default()
        }
    }
}
