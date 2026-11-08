//! The tests of the sandbox of `run_code` (`code_sandbox`). Those that start
//! containers go the way the chat server's runs go: through a sandbox broker
//! (`ai-chat-sandbox-broker`) of the test's own, in this process, under gVisor
//! (chat-product-split-k2-2026-11-08.md). They skip, and say why, where root,
//! docker, gVisor's runtime with docker's seccomp profile (`--oci-seccomp`) or the
//! image is missing. The test's broker goes by the tests' names
//! (`wire::TEST_RUNS`): run as root on a machine whose broker is running, the
//! tests and that broker do not remove each other's containers. The broker's own
//! tests (its words, its maxima, its workspace, its collection, its sweeps) are
//! its crate's.

use crate::code_sandbox::*;
use crate::Deployment;
#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
mod tests {
    use super::*;
    use ai_chat_sandbox_broker::broker::{Broker, Waits};
    use ai_chat_sandbox_broker::config::Maxima;

    /// A broker of the test's own, listening in a directory of its own, and the
    /// limits that ask it.
    struct TestBroker {
        broker: Arc<Broker>,
        limits: SandboxLimits,
        _dir: ai_chat_base::scratch::ScratchPath,
    }

    fn own_uid() -> u32 {
        // SAFETY: no arguments.
        unsafe { libc::geteuid() }
    }

    /// A broker for this process's user, with the deployment's limits pointed at it.
    async fn listening() -> TestBroker {
        let dir = ai_chat_base::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-chat-k2").unwrap();
        let socket = dir.path().join("broker.sock");
        let runs = dir.path().join("runs");
        std::fs::create_dir(&runs).unwrap();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let broker = Broker::for_tests(vec![own_uid()], runs, 4, Maxima::default(), Waits::default());
        let serving = broker.clone();
        tokio::spawn(async move { serving.serve(listener).await });
        let mut limits = crate::FixedDeployment::default().sandbox().limits;
        limits.broker = socket;
        TestBroker { broker, limits, _dir: dir }
    }

    /// A broker that can run containers here, or why not: the tests that start
    /// one skip rather than fail where root, docker, gVisor's runtime or the image
    /// is missing (a laptop without the sandbox built is not a broken build). The
    /// reason is printed on the way past, so a green run that skipped is not
    /// mistaken for a green run that ran.
    async fn running() -> Option<TestBroker> {
        let reason = if own_uid() != 0 {
            Some("the broker mounts the workspace, which takes root".to_string())
        } else {
            ai_chat_sandbox_broker::docker::status().await.problem
        };
        match reason {
            Some(reason) => {
                eprintln!("skipped: {reason}");
                None
            }
            None => Some(listening().await),
        }
    }

    /// A slot from a gate of the test's own, so that tests running side by
    /// side do not queue behind each other.
    async fn slot() -> SandboxSlot {
        SandboxGate::new(1, 1)
            .acquire(0, Duration::from_secs(1))
            .await
            .expect("an empty gate has room")
    }

    #[test]
    fn cpus_must_look_like_a_number() {
        assert_eq!(sanitized_cpus("2"), "2");
        assert_eq!(sanitized_cpus(" 0.5 "), "0.5");
        assert_eq!(sanitized_cpus("1.0 --privileged"), "1.0");
        assert_eq!(sanitized_cpus("--privileged"), "1.0");
        assert_eq!(sanitized_cpus(""), "1.0");
        assert_eq!(sanitized_cpus("0"), "1.0");
        assert_eq!(sanitized_cpus("1.2.3"), "1.0");
        assert_eq!((cpu_millis("0.5"), cpu_millis("2"), cpu_millis("--privileged")), (500, 2000, 1000));
    }

    /// What the broker is asked is what the deployment says: the limits as
    /// numbers, its socket the one place.
    #[test]
    fn the_broker_is_asked_the_deployments_limits() {
        let limits = crate::FixedDeployment::default().sandbox().limits;
        assert_eq!(limits.broker, PathBuf::from("/run/ai-chat-sandbox-broker.sock"));
        let asked = limits.asked();
        assert_eq!((asked.timeout_seconds, asked.memory_mb, asked.cpu_millis, asked.pids, asked.tmpfs_mb, asked.workspace_mb), (30, 1024, 1000, 128, 64, 128));
        assert_eq!((asked.output_files, asked.output_bytes), (8, 8 * MIB));
        assert!(Maxima::default().refusal(&ai_chat_sandbox_broker::wire::RunRequest { limits: asked, code_bytes: 8, inputs: Vec::new() }).is_none(), "the defaults are within the broker's");
    }

    #[test]
    fn output_names_cannot_escape_their_directory() {
        assert_eq!(safe_file_name("chart.png").as_deref(), Some("chart.png"));
        assert_eq!(safe_file_name("../../etc/passwd").as_deref(), Some("passwd"));
        assert_eq!(safe_file_name("/etc/shadow").as_deref(), Some("shadow"));
        assert!(safe_file_name(".hidden").is_none());
        assert!(safe_file_name("").is_none());
        assert!(safe_file_name("bad\u{7}name.png").is_none());
    }

    #[test]
    fn japanese_names_survive() {
        // The whole system is full of them; dropping these would look like
        // "the run produced nothing".
        assert_eq!(safe_file_name("売上.png").as_deref(), Some("売上.png"));
        assert_eq!(
            safe_file_name("/workspace/out/グラフ 1.png").as_deref(),
            Some("グラフ 1.png")
        );
    }

    /// Where there is no broker there is no run, and no other way to one: the
    /// model is told, and the slot comes back.
    #[tokio::test]
    async fn without_a_broker_a_run_says_so() {
        let dir = ai_chat_base::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-chat-k2-none").unwrap();
        let mut limits = crate::FixedDeployment::default().sandbox().limits;
        limits.broker = dir.path().join("no-broker.sock");
        let gate = SandboxGate::new(1, 1);
        let slot = gate.acquire(5, Duration::from_secs(1)).await.unwrap();
        let error = run_python("print(1)", &[], &limits, slot).await.unwrap_err();
        assert!(error.contains("仲立ち"), "{error}");
        assert!(gate.acquire(5, Duration::from_millis(100)).await.is_ok(), "the slot came back");
        assert!(broker_status(&limits).await.is_err());
    }

    /// The broker holds what the chat server asks to its own maxima: a server
    /// whose settings ask more than the broker's `[max]` runs nothing, and is told
    /// which number.
    #[tokio::test]
    async fn the_broker_holds_the_settings_to_its_maxima() {
        let test = listening().await;
        let mut limits = test.limits.clone();
        limits.memory_mb = 64 * 1024;
        let error = run_python("print(1)", &[], &limits, slot().await).await.unwrap_err();
        assert!(error.contains("memory_mb") && error.contains("仲立ちが断りました"), "{error}");
        limits = test.limits.clone();
        limits.timeout = Duration::from_secs(3600);
        let error = run_python("print(1)", &[], &limits, slot().await).await.unwrap_err();
        assert!(error.contains("timeout_seconds"), "{error}");
        assert!(test.broker.active().is_empty());
    }

    /// The real thing: the collection side runs as root on the host, so a link the
    /// run leaves behind comes back as nothing, not as the host file it points at.
    #[tokio::test]
    async fn a_real_run_cannot_export_a_host_file_through_a_symlink() {
        let Some(test) = running().await else { return };
        // The run closes its own output to its uid: the broker reads it all the
        // same (as root, with no capability but the unit's).
        let code = r#"
import os
os.symlink('/etc/hostname', 'hostname.txt')
os.symlink('/etc/shadow', 'shadow.txt')
open('ok.txt', 'w').write('fine')
os.chmod('ok.txt', 0o600)
"#;
        let run = run_python(code, &[], &test.limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "stderr: {}", run.stderr);
        let outputs: Vec<_> = run.outputs.iter().map(|o| (o.name.as_str(), o.bytes.as_slice())).collect();
        assert_eq!(outputs, vec![("ok.txt", b"fine".as_slice())], "links must not be collected");
    }

    #[tokio::test]
    async fn a_real_run_computes_and_draws() {
        let Some(test) = running().await else { return };
        // Bare names throughout: that is the whole point of one workspace.
        let code = r#"
import json
import matplotlib.pyplot as plt
with open('data.json') as handle:
    values = json.load(handle)
print('total', sum(values))
plt.plot(values)
plt.title('売上')
plt.savefig('グラフ.png')
try:
    open('/workspace/../escaped.txt', 'w').write('nope')
    print('ESCAPED')
except OSError as error:
    print('escape blocked:', error.strerror)
"#;
        let inputs = vec![SandboxInput {
            name: "data.json".to_string(),
            bytes: b"[1, 2, 3, 4]".to_vec(),
        }];
        let run = run_python(code, &inputs, &test.limits, slot().await).await.expect("run");

        assert!(run.succeeded(), "stderr: {}", run.stderr);
        assert!(run.stdout.contains("total 10"), "stdout: {}", run.stdout);

        // `--read-only` leaves everything but the workspace mount and /tmp
        // read-only, so a write one level above it fails in the sandbox's kernel
        // rather than landing anywhere on the host (EACCES under gVisor, EROFS
        // under runc: the words are not looked at).
        assert!(run.stdout.contains("escape blocked"), "stdout: {}", run.stdout);
        assert!(!run.stdout.contains("ESCAPED"), "stdout: {}", run.stdout);

        let names: Vec<&str> = run.outputs.iter().map(|o| o.name.as_str()).collect();
        assert!(names.contains(&"グラフ.png"), "outputs: {names:?}");
        assert!(!names.contains(&"escaped.txt"), "outputs: {names:?}");
        // The script and the file that was handed in are not results.
        assert!(!names.contains(&"__main__.py"), "outputs: {names:?}");
        assert!(!names.contains(&"data.json"), "outputs: {names:?}");
        let chart = run.outputs.iter().find(|o| o.name == "グラフ.png").expect("chart");
        assert!(chart.is_inline_image());
        assert!(chart.bytes.starts_with(b"\x89PNG"), "not a PNG");
    }

    /// The code runs on gVisor's kernel, not the host's: the runtime is the
    /// broker's, whatever docker's default is. (`dmesg` would say so too, but
    /// docker's seccomp profile refuses it the code.)
    #[tokio::test]
    async fn a_real_run_is_under_gvisor() {
        let Some(test) = running().await else { return };
        let run = run_python("print(open('/proc/version').read())", &[], &test.limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "stderr: {}", run.stderr);
        assert!(run.stdout.contains("-gvisor "), "stdout: {}", run.stdout);
    }

    /// Docker's seccomp profile holds inside the sandbox (`--oci-seccomp`): the
    /// code makes no namespace of its own, so it is no root of one and mounts
    /// nothing. Without the profile gVisor lets it make a user namespace and mount
    /// a tmpfs and a proc in it (chat-product-split-k2-2026-11-08.md).
    #[tokio::test]
    async fn a_real_run_makes_no_namespace_and_mounts_nothing() {
        let Some(test) = running().await else { return };
        let code = r#"
import ctypes, os
print([line.split()[1] for line in open('/proc/self/status') if line.startswith('Seccomp:')][0])
for name, flags in [('user', os.CLONE_NEWUSER), ('user and mount', os.CLONE_NEWUSER | os.CLONE_NEWNS), ('mount', os.CLONE_NEWNS)]:
    try:
        os.unshare(flags)
        print('MADE', name)
    except OSError as error:
        print('refused', name, error.errno)
libc = ctypes.CDLL(None, use_errno=True)
for kind in [b'tmpfs', b'proc']:
    print('mount', kind.decode(), libc.mount(b'none', b'/tmp', kind, 0, None), ctypes.get_errno())
"#;
        let run = run_python(code, &[], &test.limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "stderr: {}", run.stderr);
        assert!(run.stdout.starts_with("2\n"), "the seccomp filter is on: {}", run.stdout);
        assert!(!run.stdout.contains("MADE"), "stdout: {}", run.stdout);
        for line in ["refused user 1", "refused user and mount 1", "mount tmpfs -1 1", "mount proc -1 1"] {
            assert!(run.stdout.contains(line), "{line}: {}", run.stdout);
        }
    }

    /// A run whose `docker run` client ended before its container (killed here)
    /// does not leave the container running: the broker removes it before it
    /// answers and gives the place back.
    #[tokio::test]
    async fn a_run_whose_docker_client_dies_takes_its_container_with_it() {
        let Some(mut test) = running().await else { return };
        test.limits.timeout = Duration::from_secs(300);
        let limits = test.limits.clone();
        let run = tokio::spawn(async move { run_python("print('started', flush=True)\nwhile True: pass", &[], &limits, slot().await).await });
        let exists = |name: String| async move { tokio::process::Command::new("docker").args(["container", "inspect", "--format", "{{.State.Running}}", &name]).output().await.is_ok_and(|output| output.status.success()) };
        let mut client = None;
        for _ in 0..60 {
            if let Some(name) = test.broker.active().first().cloned() {
                if exists(name.clone()).await {
                    client = docker_client_of(&name).map(|pid| (name, pid));
                    if client.is_some() {
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let (name, pid) = client.expect("the run's docker client");
        // SAFETY: kill takes integers only; the process is the broker's docker client.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
        let ran = tokio::time::timeout(Duration::from_secs(60), run).await.expect("answered").unwrap().expect("a run");
        assert!(!ran.timed_out && ran.exit_code.is_none(), "{ran:?}");
        assert!(!exists(name).await, "the container outlived its client");
        assert!(test.broker.active().is_empty());
    }

    /// The process of the `docker run` that starts the container `name`.
    fn docker_client_of(name: &str) -> Option<i32> {
        std::fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
            let pid: i32 = entry.file_name().to_str()?.parse().ok()?;
            let line = std::fs::read(entry.path().join("cmdline")).ok()?;
            let args: Vec<&[u8]> = line.split(|byte| *byte == 0).collect();
            let named = args.windows(2).any(|pair| pair[0] == b"--name" && pair[1] == name.as_bytes());
            (args.first().is_some_and(|program| program.ends_with(b"docker")) && args.get(1) == Some(&b"run".as_slice()) && named).then_some(pid)
        })
    }

    /// The network is the one thing a sandbox escape would want.
    #[tokio::test]
    async fn a_real_run_has_no_network() {
        let Some(test) = running().await else { return };
        let code = r#"
import socket
for host, port in [('1.1.1.1', 53), ('10.0.0.1', 80), ('127.0.0.1', 8710)]:
    try:
        socket.create_connection((host, port), timeout=3)
        print('REACHED', host)
    except OSError as error:
        print('blocked', host, type(error).__name__)
try:
    socket.getaddrinfo('example.com', 443)
    print('RESOLVED')
except OSError as error:
    print('no name', type(error).__name__)
print(sorted(name for _, name in socket.if_nameindex()))
"#;
        let run = run_python(code, &[], &test.limits, slot().await).await.expect("run");
        assert!(!run.stdout.contains("REACHED") && !run.stdout.contains("RESOLVED"), "stdout: {}", run.stdout);
        assert!(run.stdout.contains("blocked 1.1.1.1") && run.stdout.contains("no name"), "stdout: {}", run.stdout);
        assert!(run.stdout.contains("['lo']"), "only the loopback of its own: {}", run.stdout);
    }

    /// What the code might reach for from inside comes to nothing: docker's
    /// socket is not there, the host's processes are not seen, `/etc/shadow`, root
    /// and a write outside the workspace are refused (`/var/tmp` too, which the
    /// image leaves open to everyone: the root is read-only). A mount is the next
    /// test's (it is refused for want of a capability whatever the profile; the
    /// way around that, a namespace of the code's own, is what the profile stops).
    #[tokio::test]
    async fn a_real_run_reaches_nothing_of_the_host() {
        let Some(test) = running().await else { return };
        let code = r#"
import os
for path in ['/run/docker.sock', '/var/run/docker.sock', '/run/containerd/containerd.sock', '/run/ai-chat-sandbox-broker.sock']:
    print('there' if os.path.exists(path) else 'absent', path)
print('processes', len([name for name in os.listdir('/proc') if name.isdigit()]))
def attempt(what, action):
    try:
        action()
        print('ESCAPED', what)
    except (OSError, PermissionError) as error:
        print('refused', what, type(error).__name__)
attempt('shadow', lambda: open('/etc/shadow').read())
attempt('setuid', lambda: os.setuid(0))
attempt('etc', lambda: open('/etc/x', 'w').write('x'))
attempt('usr', lambda: open('/usr/lib/x', 'w').write('x'))
# Open to everyone in the image (1777): only the read-only root refuses it.
attempt('var-tmp', lambda: open('/var/tmp/x', 'w').write('x'))
attempt('chown', lambda: os.chown('/workspace', 0, 0))
attempt('mknod', lambda: os.mknod('/workspace/dev', 0o600 | 0o020000, os.makedev(1, 3)))
print('uid', os.getuid(), os.geteuid(), 'caps', open('/proc/self/status').read().split('CapEff:')[1].split()[0])
"#;
        let run = run_python(code, &[], &test.limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "stderr: {}", run.stderr);
        assert!(!run.stdout.contains("there ") && !run.stdout.contains("ESCAPED"), "stdout: {}", run.stdout);
        let processes: usize = run.stdout.lines().find_map(|line| line.strip_prefix("processes ")).and_then(|count| count.trim().parse().ok()).expect("a count");
        assert!(processes <= 4, "the sandbox's own processes alone: {processes}");
        assert!(run.stdout.contains("uid 65534 65534 caps 0000000000000000"), "stdout: {}", run.stdout);
    }

    /// A loop that never ends costs one container and one timeout.
    #[tokio::test]
    async fn a_real_run_is_cut_off_at_the_timeout() {
        let Some(mut test) = running().await else { return };
        test.limits.timeout = Duration::from_secs(5);
        let run = run_python("print('started', flush=True)\nwhile True: pass", &[], &test.limits, slot().await).await.expect("run");
        assert!(run.timed_out);
        assert!(!run.succeeded());
        assert!(run.stdout.contains("started"), "what was printed before the stop comes back: {}", run.stdout);
        assert!(test.broker.active().is_empty());
    }

    /// Past its tasks the code's `fork` and a new thread fail, and the code goes
    /// on: under gVisor the host's `--pids-limit` alone would end the whole
    /// container (gvisor-in-lxd-2026-11-07.md section 6), so the code is held to
    /// `RLIMIT_NPROC` below it.
    #[tokio::test]
    async fn a_real_run_that_forks_past_its_tasks_is_told_so() {
        let Some(mut test) = running().await else { return };
        test.limits.pids = 32;
        let code = r#"
import os, threading, time
forked = 0
try:
    for _ in range(300):
        if os.fork() == 0:
            time.sleep(3)
            os._exit(0)
        forked += 1
except OSError as error:
    print('fork refused after', forked, error.errno)
for _ in range(forked):
    os.wait()
threads = []
try:
    for _ in range(300):
        thread = threading.Thread(target=time.sleep, args=(2,))
        thread.start()
        threads.append(thread)
except RuntimeError as error:
    print('thread refused after', len(threads))
print('went on')
"#;
        let run = run_python(code, &[], &test.limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "exit {:?}, stderr: {}", run.exit_code, run.stderr);
        assert!(run.stdout.contains("fork refused after") && run.stdout.contains(" 11\n"), "EAGAIN: {}", run.stdout);
        assert!(run.stdout.contains("thread refused after") && run.stdout.contains("went on"), "stdout: {}", run.stdout);
    }

    /// A fork bomb costs its container and its timeout, nothing more, and the
    /// container is gone after.
    #[tokio::test]
    async fn a_fork_bomb_costs_its_container_alone() {
        let Some(mut test) = running().await else { return };
        test.limits.timeout = Duration::from_secs(8);
        let code = "import os\nwhile True:\n    try:\n        os.fork()\n    except OSError:\n        pass\n";
        let run = run_python(code, &[], &test.limits, slot().await).await.expect("run");
        assert!(!run.succeeded());
        assert!(test.broker.active().is_empty());
    }

    /// Printing without end costs this process the tail of each stream, not
    /// the whole of it, and the run still ends on its own
    /// (security-review-2026-10-06.md SR-27).
    #[tokio::test]
    async fn a_real_run_that_floods_its_output_comes_back_with_the_end() {
        let Some(test) = running().await else { return };
        // About 50 MB on stdout and 5 MB on stderr.
        let code = r#"
import sys
line = 'x' * 1000 + '\n'
for _ in range(50_000):
    sys.stdout.write(line)
print('END OF STDOUT')
sys.stderr.write(('e' * 1000 + '\n') * 5_000)
sys.stderr.write('END OF STDERR\n')
"#;
        let run = run_python(code, &[], &test.limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "timed out: {}", run.timed_out);
        for (name, stream) in [("stdout", &run.stdout), ("stderr", &run.stderr)] {
            assert!(stream.starts_with("[先頭を省略しました]"), "{name}: {}", &stream[..80]);
            assert!(stream.chars().count() <= MAX_STREAM_CHARS + 32, "{name} is not clamped");
        }
        assert!(run.stdout.trim_end().ends_with("END OF STDOUT"));
        assert!(run.stderr.trim_end().ends_with("END OF STDERR"));
    }

    /// One write of more than 64 KiB arrives whole: gVisor writes a pipe 64 KiB at
    /// a time, and an unbuffered Python stream dropped the rest of such a write
    /// without a word (gvisor-in-lxd-2026-11-07.md section 6). The image's Python
    /// writes through a buffer that writes the rest.
    #[tokio::test]
    async fn a_real_run_writes_more_than_64_kib_at_once() {
        let Some(test) = running().await else { return };
        let code = "import sys\nsys.stdout.write('a' * 999_990 + 'BIG-END\\n')\nsys.stderr.write('e' * 500_000 + 'ERR-END\\n')\nprint('after')\n";
        let run = run_python(code, &[], &test.limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "stderr: {}", run.stderr);
        assert!(run.stdout.contains("BIG-END\nafter"), "the end of the big write: {}", &run.stdout[run.stdout.len().saturating_sub(200)..]);
        assert!(run.stderr.trim_end().ends_with("ERR-END"), "{}", &run.stderr[run.stderr.len().saturating_sub(200)..]);
    }

    /// The workspace takes what it was sized for and no more, from the
    /// container's side as well (SR-27).
    #[tokio::test]
    async fn a_real_run_cannot_write_past_its_workspace() {
        let Some(mut test) = running().await else { return };
        test.limits.workspace_mb = 2;
        let code = r#"
print(open('in.csv').read().strip())
try:
    with open('big.bin', 'wb') as handle:
        handle.write(b'x' * (8 * 1024 * 1024))
    print('WROTE')
except OSError as error:
    print('full:', error.strerror)
"#;
        let inputs = vec![SandboxInput {
            name: "in.csv".to_string(),
            bytes: vec![b'1'; 3 * 1024 * 1024],
        }];
        let run = run_python(code, &inputs, &test.limits, slot().await).await.expect("run");
        assert!(run.stdout.contains("full: No space left on device"), "stdout: {}", run.stdout);
        assert!(!run.stdout.contains("WROTE"), "stdout: {}", run.stdout);
        // The input did not count against what the run may write.
        assert!(run.stdout.contains("111111"), "stdout: {}", &run.stdout[..80.min(run.stdout.len())]);
        for output in &run.outputs {
            assert!(output.bytes.len() as u64 <= 2 * MIB, "{} is {} bytes", output.name, output.bytes.len());
        }
    }

    /// Stopping the turn drops the tool's future. The container must go with
    /// it, not at its timeout, and the slot must not come back before it has
    /// (SR-27).
    #[tokio::test]
    async fn a_run_dropped_midway_takes_its_container_with_it() {
        let Some(mut test) = running().await else { return };
        test.limits.timeout = Duration::from_secs(300);
        let exists = |name: String| async move {
            tokio::process::Command::new("docker")
                .args(["container", "inspect", &name])
                .output()
                .await
                .is_ok_and(|output| output.status.success())
        };
        let gate = SandboxGate::new(1, 1);
        let slot = gate.acquire(7, Duration::from_secs(1)).await.expect("slot");
        let limits = test.limits.clone();
        let run = tokio::spawn(async move { run_python("while True: pass", &[], &limits, slot).await });

        let mut started = None;
        for _ in 0..60 {
            if let Some(name) = test.broker.active().first().cloned() {
                if exists(name.clone()).await {
                    started = Some(name);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let name = started.expect("the container never started");
        assert!(gate.acquire(7, Duration::from_millis(100)).await.is_err(), "the slot is in use");

        run.abort();
        let again = gate.acquire(7, Duration::from_secs(30)).await;
        assert!(again.is_ok(), "the slot did not come back long before the run's timeout");
        assert!(!exists(name).await, "the container outlived its run");
        assert!(test.broker.active().is_empty(), "the broker holds no run");
    }

    /// The users of one group (a token that names a new end user for each run) share a cap of
    /// their own: the second user of a full group waits and is refused, another group is not held
    /// back, and the slot comes back when a run ends (RS-21).
    #[tokio::test]
    async fn the_users_of_a_group_share_its_cap() {
        let gate = SandboxGate::with_groups(8, 1, 1);
        let wait = Duration::from_millis(100);
        let first = gate.acquire_in(Some(1), 10, wait).await.expect("the first run of the group");
        // Another user number, the same group: past the cap, though each user has none running.
        let refused = gate.acquire_in(Some(1), 11, wait).await.err().expect("refused");
        assert!(refused.contains("1 つのトークン"), "{refused}");
        // Another group, and a user with no group, are as they were.
        let other = gate.acquire_in(Some(2), 12, wait).await.expect("another group");
        let ungrouped = gate.acquire(13, wait).await.expect("no group, no group cap");
        drop(first);
        assert!(gate.acquire_in(Some(1), 14, wait).await.is_ok(), "the slot came back");
        drop((other, ungrouped));
    }

    #[test]
    fn svg_is_not_an_inline_image() {
        let svg = SandboxOutput {
            name: "a.svg".to_string(),
            bytes: Vec::new(),
            mime: "image/svg+xml".to_string(),
        };
        assert!(svg.is_image());
        assert!(!svg.is_inline_image());
    }

    #[test]
    fn streams_are_cut_from_the_front_so_the_traceback_survives() {
        let long = "x".repeat(MAX_STREAM_CHARS + 100);
        let clamped = clamp_stream(long.as_bytes(), false);
        assert!(clamped.starts_with("[先頭を省略しました]"));
        assert!(clamped.chars().count() <= MAX_STREAM_CHARS + 32);

        let short = clamp_stream(b"Traceback (most recent call last)", false);
        assert_eq!(short, "Traceback (most recent call last)");

        // The reader's cut fell inside a character: no U+FFFD at the start,
        // and the cut is said even when what is left is short.
        let mut cut = "あい".as_bytes()[1..].to_vec();
        cut.extend_from_slice(b"\nTraceback");
        let clamped = clamp_stream(&cut, true);
        assert_eq!(clamped, "[先頭を省略しました]\nい\nTraceback");
        assert_eq!(STREAM_TAIL_BYTES as usize, MAX_STREAM_CHARS * 4, "the broker keeps enough bytes for the characters shown");
    }

    /// A user past the cap waits for their own run, others go ahead up to
    /// the server's cap, and a run that waits too long is refused (SR-27).
    #[tokio::test]
    async fn runs_past_the_caps_wait_for_a_slot_or_are_refused() {
        let gate = SandboxGate::new(2, 1);
        let short = Duration::from_millis(50);
        let first = gate.acquire(1000, short).await.expect("room for the first");

        let refused = gate.acquire(1000, short).await.err().expect("one per user");
        assert!(refused.contains("1 人あたり同時に 1 件"), "{refused}");

        let other = gate.acquire(1001, short).await.expect("another user has room");
        let refused = gate.acquire(1002, short).await.err().expect("two on the server");
        assert!(refused.contains("サーバー全体で同時に 2 件"), "{refused}");

        // A waiting run takes the slot that frees up.
        let waiting = gate.acquire(1000, Duration::from_secs(5));
        tokio::pin!(waiting);
        assert!(tokio::time::timeout(short, &mut waiting).await.is_err(), "it should wait");
        drop(first);
        let second = waiting.await.expect("the freed slot");

        drop((second, other));
        let _ = gate.acquire(1003, short).await.expect("room again");
        // Users with nothing running leave nothing behind.
        assert_eq!(gate.users.lock().unwrap().len(), 1);
    }

    #[test]
    fn images_are_recognised_by_extension() {
        assert_eq!(mime_for("a.png"), "image/png");
        assert_eq!(mime_for("a.SVG"), "image/svg+xml");
        assert_eq!(mime_for("a.bin"), "application/octet-stream");
        // An HTML artefact is handed back as text: it must never be served
        // back to a browser as a page.
        assert_eq!(mime_for("a.html"), "text/plain");
    }
}
