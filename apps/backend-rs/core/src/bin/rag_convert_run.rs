//! One converter run for the index worker or the Whisper service
//! (`common::convert_broker`, security-review-2026-10-07.md SC-18).
//!
//! systemd starts it for each connection to ai-convert.socket
//! (`ai-convert@.service`, `Accept=yes`), as a uid of the run's own, with
//! the connection as stdin. `--clients rag-index,rag-ai` names the users that
//! may connect.

use std::os::fd::{AsRawFd, BorrowedFd};

fn clients() -> Vec<u32> {
    let mut args = std::env::args().skip(1);
    let mut names = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--clients" {
            names.extend(args.next().unwrap_or_default().split(',').map(str::to_string));
        } else if let Some(list) = arg.strip_prefix("--clients=") {
            names.extend(list.split(',').map(str::to_string));
        }
    }
    names
        .iter()
        .filter(|name| !name.is_empty())
        .filter_map(|name| match users::get_user_by_name(name) {
            Some(user) => Some(user.uid()),
            None => {
                tracing::warn!(user = %name, "a client of the converter broker that does not exist");
                None
            }
        })
        .collect()
}

fn main() {
    ai_router_core::logging::init();
    // The connection, off stdin: the converter's stdin is the one it is
    // handed, and nothing else of this process's reaches it.
    // SAFETY: systemd hands the connection over as descriptor 0.
    let connection = match unsafe { BorrowedFd::borrow_raw(0) }.try_clone_to_owned() {
        Ok(fd) => std::os::unix::net::UnixStream::from(fd),
        Err(error) => {
            tracing::error!(%error, "no connection on stdin");
            std::process::exit(1);
        }
    };
    if let Ok(null) = std::fs::File::open("/dev/null") {
        // SAFETY: dup2 over this process's own stdin.
        unsafe { libc::dup2(null.as_raw_fd(), 0) };
    }
    // Alone in a PID namespace, or not at all: the unit's `PrivatePIDs=yes`
    // is what keeps the runs that are going at once from seeing each other
    // (they share a uid), and an older systemd starts the run without it
    // (security-review-fixes-2026-10-10.md SD-62).
    // SAFETY: getpid takes no arguments.
    if let Some(problem) = ai_router_core::convert_broker::isolation_problem(unsafe { libc::getpid() }) {
        tracing::error!(%problem, "a converter run was refused");
        let _ = ai_router_core::convert_broker::refuse_run(&connection, problem);
        std::process::exit(1);
    }
    let base = std::env::temp_dir();
    if let Err(error) = ai_router_core::convert_broker::serve(connection, &clients(), &base) {
        tracing::error!(%error, "a converter run ended in an error");
        std::process::exit(1);
    }
}
