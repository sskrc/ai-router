//! `ai_chat_sandbox_broker [--config <file>]`: the broker of `run_code`, started
//! by its socket unit (`ai-chat-sandbox-broker.socket`, `Accept=no`), which hands
//! it the listening socket as its descriptor 3. It sweeps what runs left when it
//! starts and every `sweep_seconds`, and on SIGTERM stops the runs going on
//! (their containers are removed) before it ends.

use ai_chat_sandbox_broker::broker::Broker;
use ai_chat_sandbox_broker::config::{Config, DEFAULT_PATH};
use std::os::fd::{FromRawFd, RawFd};
use std::process::ExitCode;
use std::time::Duration;

/// The first descriptor systemd hands a service of its socket units (`SD_LISTEN_FDS_START`).
const LISTEN_FD: RawFd = 3;

/// How long the runs going on get to stop when the broker is stopped.
const STOP_WAIT: Duration = Duration::from_secs(60);

fn main() -> ExitCode {
    tracing_subscriber::fmt().with_writer(std::io::stderr).with_max_level(tracing::Level::INFO).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = match args.as_slice() {
        [] => DEFAULT_PATH.to_string(),
        [flag, path] if flag == "--config" => path.clone(),
        _ => {
            tracing::error!("usage: ai_chat_sandbox_broker [--config <file>] (started by ai-chat-sandbox-broker.socket)");
            return ExitCode::from(2);
        }
    };
    match start(&path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "the sandbox broker did not start");
            ExitCode::FAILURE
        }
    }
}

fn start(path: &str) -> Result<(), String> {
    let config = Config::load(std::path::Path::new(path))?;
    let clients = config.client_uids()?;
    let max = config.maxima()?;
    let listener = listener_from_systemd()?;
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|error| format!("the runtime: {error}"))?;
    runtime.block_on(async move {
        listener.set_nonblocking(true).map_err(|error| format!("the socket: {error}"))?;
        let listener = tokio::net::UnixListener::from_std(listener).map_err(|error| format!("the socket: {error}"))?;
        let broker = Broker::new(clients, config.runs_dir.clone(), config.concurrent, max);
        // No run is going on yet: whatever a run left is removed.
        broker.sweep().await;
        let sweeper = {
            let broker = broker.clone();
            let every = Duration::from_secs(config.sweep_seconds);
            tokio::spawn(async move {
                let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
                loop {
                    ticks.tick().await;
                    broker.sweep().await;
                }
            })
        };
        tracing::info!(runs_dir = %config.runs_dir.display(), concurrent = config.concurrent, "the sandbox broker is up");
        let serving = {
            let broker = broker.clone();
            tokio::spawn(async move { broker.serve(listener).await })
        };
        stopped().await;
        broker.stop();
        let _ = serving.await;
        if !broker.drained(STOP_WAIT).await {
            tracing::warn!("runs were still being stopped when the broker ended; the next start removes what they left");
        }
        sweeper.abort();
        tracing::info!("the sandbox broker stopped");
        Ok(())
    })
}

/// The socket systemd listens on for the broker, as descriptor 3: refused unless
/// it is a listening Unix stream socket (a broker started otherwise does not
/// take whatever its descriptor 3 happens to be).
fn listener_from_systemd() -> Result<std::os::unix::net::UnixListener, String> {
    let option = |name: libc::c_int| -> Option<libc::c_int> {
        let mut value: libc::c_int = 0;
        let mut size = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: getsockopt writes at most `size` bytes into `value`.
        let result = unsafe { libc::getsockopt(LISTEN_FD, libc::SOL_SOCKET, name, (&mut value as *mut libc::c_int).cast(), &mut size) };
        (result == 0).then_some(value)
    };
    if option(libc::SO_DOMAIN) != Some(libc::AF_UNIX) || option(libc::SO_TYPE) != Some(libc::SOCK_STREAM) || option(libc::SO_ACCEPTCONN) != Some(1) {
        return Err("descriptor 3 is not a listening Unix socket: the broker is started by ai-chat-sandbox-broker.socket".to_string());
    }
    // SAFETY: fcntl on a descriptor this process holds.
    unsafe { libc::fcntl(LISTEN_FD, libc::F_SETFD, libc::FD_CLOEXEC) };
    // SAFETY: descriptor 3 is a listening Unix socket (above), handed to this
    // process alone, and owned by the listener from here.
    Ok(unsafe { std::os::unix::net::UnixListener::from_raw_fd(LISTEN_FD) })
}

async fn stopped() {
    use tokio::signal::unix::{signal, SignalKind};
    let mut terminate = signal(SignalKind::terminate()).expect("a SIGTERM handler");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}
