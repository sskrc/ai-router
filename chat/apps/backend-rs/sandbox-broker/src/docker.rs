//! The broker's use of docker: one fixed `docker run` for every run, what it
//! asks to say whether a run can start, and the removal of a container.
//!
//! Every run is `docker run --rm` of [`IMAGE`] under gVisor ([`RUNTIME`], given
//! [`RUNTIME_ARGUMENT`]) with the whole set of restrictions below; a request names
//! none of them, and there is no relaxed way (chat-code-execution-2026-09-24.md,
//! chat-product-split-k2-2026-11-08.md).
//!
//! | flag | why |
//! | --- | --- |
//! | `--runtime runsc` | a kernel of gVisor's between the code and the host's (gvisor-in-lxd-2026-11-07.md); docker's `--oci-seccomp` for it holds the code to docker's seccomp profile as well ([`status`]) |
//! | `--pull never` | a missing image is a missing image, never one fetched from a registry by its name |
//! | `--network none` | nothing on the machine or beyond it is reachable |
//! | `--read-only` | the image's own files stay as built |
//! | `--tmpfs /tmp` (sized) | a writable place besides the workspace (docker's `/dev/shm`, 64 MiB, is the other) |
//! | `--user 65534:65534` | `nobody`; the image is never entered as root |
//! | `--cap-drop ALL`, `--security-opt no-new-privileges` | no capability is needed to run python |
//! | `--ulimit nproc` | the tasks the code may have: past it `fork` and a new thread fail, as they did under `--pids-limit` with runc |
//! | `--pids-limit` | the host's tasks of the sandbox, gVisor's own among them (below) |
//! | `--memory`, `--memory-swap`, `--cpus` | a runaway loop costs one container, not the host |
//! | `--log-driver none` | the daemon does not also write everything printed to its disk |
//! | `timeout --signal=KILL` | code that only runs on ends at its time even when the broker is not there to stop it |
//!
//! The `timeout` in the container is no guard against code that means harm: under
//! gVisor the code may stop the container's process 1 (`timeout` itself) with
//! SIGSTOP from inside, and a stopped `timeout` kills nothing. Such a container is
//! stopped by the broker at the run's time; if the broker went down meanwhile, by
//! the sweep of its next start (`Broker::sweep`), which comes with
//! `Restart=on-failure` (5 seconds), with the chat server's question every 30
//! seconds (the socket starts the broker), or with the machine's start.
//!
//! Under gVisor `--pids-limit` counts the host's tasks of the sandbox: its
//! kernel's (26 for a Python that waits), and two for each process of the code,
//! not its threads. Past it the sandbox's kernel cannot make the next process
//! and the whole container ends (exit 2, nothing on stderr) instead of `fork`
//! failing (gvisor-in-lxd-2026-11-07.md section 6). gVisor's kernel holds the
//! code to `RLIMIT_NPROC` itself, counting processes and threads as `--pids-limit`
//! did under runc (`EAGAIN` and "can't start new thread" past it, measured in K2).
//! So the request's `pids` is the code's `nproc`, and the host's limit is set
//! above what that many processes take ([`host_pids`]).

use crate::wire::{Limits, Status, ENTRYPOINT, IMAGE, RUNTIME, RUNTIME_ARGUMENT, WORKSPACE};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// The program, on the unit's `PATH`.
pub const DOCKER: &str = "docker";

/// How long past the run's own timeout the container's `timeout` lets code that
/// only runs on go: the broker stops it first, and this is for when the broker is
/// not there to.
pub const UNWATCHED_GRACE_SECONDS: u64 = 15;

/// How long a question to docker may take (`docker info`, `ps`, `rm`).
const ASK_WAIT: Duration = Duration::from_secs(30);

/// The host's tasks a sandbox of `pids` tasks may have: gVisor's kernel (26
/// waiting, a few more when busy) and two for each process of the code, with
/// room to spare. A process of the code never meets it: `RLIMIT_NPROC` stops the
/// code first.
pub fn host_pids(pids: u64) -> u64 {
    pids.saturating_mul(3).saturating_add(64)
}

/// Thousandths of a CPU as docker's `--cpus` reads them.
pub fn cpus(millis: u64) -> String {
    format!("{}.{:03}", millis / 1000, millis % 1000)
}

/// The arguments of the `docker run` of the run `name` (its container's name),
/// its container labelled `label` (the broker's names, `wire::RUNS`), its
/// workspace at `workspace`, held to `limits`. The broker checked `limits` against
/// its maxima; nothing else of a request comes here.
pub fn run_args(name: &str, label: &str, workspace: &Path, limits: &Limits) -> Vec<String> {
    let pids = limits.pids;
    let memory = format!("{}m", limits.memory_mb);
    let fixed: &[&str] = &[
        "run",
        "--rm",
        "--pull",
        "never",
        "--runtime",
        RUNTIME,
        "--network",
        "none",
        "--read-only",
        "--user",
        "65534:65534",
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--log-driver",
        "none",
        "--env",
        "HOME=/tmp",
        "--env",
        "MPLCONFIGDIR=/tmp/matplotlib",
        "--workdir",
        WORKSPACE,
    ];
    let mut args: Vec<String> = fixed.iter().map(|arg| arg.to_string()).collect();
    args.extend([
        "--label".to_string(),
        label.to_string(),
        "--name".to_string(),
        name.to_string(),
        "--ulimit".to_string(),
        format!("nproc={pids}:{pids}"),
        "--pids-limit".to_string(),
        host_pids(pids).to_string(),
        "--memory".to_string(),
        memory.clone(),
        // Without this docker lets the container swap without limit, which turns
        // a memory cap into a disk-thrashing cap.
        "--memory-swap".to_string(),
        memory,
        "--cpus".to_string(),
        cpus(limits.cpu_millis),
        "--tmpfs".to_string(),
        format!("/tmp:rw,noexec,nosuid,nodev,size={}m", limits.tmpfs_mb),
        "--volume".to_string(),
        format!("{}:{WORKSPACE}", workspace.display()),
        IMAGE.to_string(),
        "timeout".to_string(),
        "--signal=KILL".to_string(),
        limits.timeout_seconds.saturating_add(UNWATCHED_GRACE_SECONDS).to_string(),
        "python3".to_string(),
        format!("{WORKSPACE}/{ENTRYPOINT}"),
    ]);
    args
}

/// The arguments that list the containers a sweep looks at: those of `label`
/// (the broker's, `wire::RUNS`), by name. The sweep removes only those of them
/// whose name is a run's.
pub fn list_args(label: &str) -> [String; 6] {
    ["ps".to_string(), "--all".to_string(), "--filter".to_string(), format!("label={label}"), "--format".to_string(), "{{.Names}}".to_string()]
}

/// What docker prints for `args`, or what went wrong.
async fn ask(args: &[String]) -> Result<String, String> {
    let output = Command::new(DOCKER).args(args).stdin(Stdio::null()).kill_on_drop(true).output();
    match tokio::time::timeout(ASK_WAIT, output).await {
        Ok(Ok(output)) if output.status.success() => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        Ok(Ok(output)) => Err(String::from_utf8_lossy(&output.stderr).trim().chars().take(500).collect()),
        Ok(Err(error)) => Err(format!("docker could not start: {error}")),
        Err(_) => Err(format!("docker did not answer in {} seconds", ASK_WAIT.as_secs())),
    }
}

/// The containers of `label`, by name; `None` when docker did not say.
pub async fn listed_containers(label: &str) -> Option<Vec<String>> {
    let listed = ask(&list_args(label)).await.ok()?;
    Some(listed.lines().map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).collect())
}

/// What is wrong with docker's runtimes (`docker info --format '{{json
/// .Runtimes}}'`) for a run, if anything: [`RUNTIME`] is not among them, or
/// docker does not give it [`RUNTIME_ARGUMENT`] (the seccomp profile would not
/// hold inside the sandbox).
pub fn runtime_problem(runtimes: &str) -> Option<String> {
    let Ok(runtimes) = serde_json::from_str::<serde_json::Value>(runtimes.trim()) else {
        return Some("docker's runtimes could not be read".to_string());
    };
    let Some(runtime) = runtimes.get(RUNTIME) else {
        return Some(format!("docker has no runtime {RUNTIME:?}: gVisor is not installed for it (runsc install -- {RUNTIME_ARGUMENT})"));
    };
    let given = runtime.get("runtimeArgs").and_then(|args| args.as_array()).is_some_and(|args| args.iter().any(|arg| arg.as_str() == Some(RUNTIME_ARGUMENT)));
    (!given).then(|| format!("docker's runtime {RUNTIME:?} is not given {RUNTIME_ARGUMENT}: the seccomp profile would not hold inside the sandbox (runsc install -- {RUNTIME_ARGUMENT}, then systemctl reload docker)"))
}

/// Whether a run can start: docker answers, knows [`RUNTIME`] with
/// [`RUNTIME_ARGUMENT`], and has [`IMAGE`].
pub async fn status() -> Status {
    let not = |problem: String| Status { ready: false, problem: Some(problem) };
    let runtimes = match ask(&["info".to_string(), "--format".to_string(), "{{json .Runtimes}}".to_string()]).await {
        Ok(runtimes) => runtimes,
        Err(error) => return not(format!("docker does not answer: {error}")),
    };
    if let Some(problem) = runtime_problem(&runtimes) {
        return not(problem);
    }
    if let Err(error) = ask(&["image".to_string(), "inspect".to_string(), "--format".to_string(), "{{.Id}}".to_string(), IMAGE.to_string()]).await {
        return not(format!("the image {IMAGE} is not built: {error}"));
    }
    Status { ready: true, problem: None }
}

/// `docker rm --force name`; true once the container is gone (one that is not
/// there counts: the client may never have made it, or `--rm` took it).
pub async fn remove_container(name: &str) -> bool {
    match ask(&["rm".to_string(), "--force".to_string(), name.to_string()]).await {
        Ok(_) => true,
        Err(error) => error.contains("No such container"),
    }
}

/// Remove the container `name`, trying again until it is gone: only then does
/// the run give its place and its workspace back. Giving them back after one
/// failed try let containers run on outside the cap (SC-49).
pub async fn remove_until_gone(name: &str) {
    let mut pause = Duration::from_secs(5);
    for attempt in 1.. {
        if remove_container(name).await {
            return;
        }
        if attempt == 1 || attempt % 10 == 0 {
            tracing::warn!(container = name, attempt, "a run's container could not be removed; trying again");
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(120));
    }
}

/// Kill the `docker run` client, then remove the container. In this order
/// because the client may not have created the container yet (a loaded host
/// takes seconds to start one): removed first, it would be created afterwards
/// and run on.
pub async fn stop_container(mut client: tokio::process::Child, name: &str) {
    let _ = client.start_kill();
    let _ = client.wait().await;
    remove_until_gone(name).await;
}
