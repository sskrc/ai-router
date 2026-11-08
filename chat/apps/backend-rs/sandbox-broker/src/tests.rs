//! The broker's tests: the words on the socket, the configuration and the
//! maxima, the fixed `docker run`, who is answered, the workspace, the
//! collection and the sweeps. The runs of real containers are the harness's
//! (`code_sandbox_tests.rs`), through a broker of their own; here only the sweep
//! of real containers needs docker, and says why it skipped where it is not. The
//! tests' brokers go by the tests' names (`TEST_RUNS`), never the chat's.

use crate::broker::{read_tail, Broker, Waits};
use crate::client;
use crate::config::{cpu_millis, Config, Maxima};
use crate::docker::{self, host_pids, list_args, run_args};
use crate::wire::*;
use crate::workspace::{collect_outputs, prepare, read_regular_file_capped, sweep_run_directories, write_for_sandbox, MIB, SANDBOX_UID, WORKSPACE_FILES};
use std::path::{Path, PathBuf};
use tokio::io::AsyncReadExt;

/// A directory of the test's own under the temporary directory, removed after.
struct Scratch(PathBuf);

impl Scratch {
    fn new(what: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ai-chat-broker-test-{what}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir(&path).unwrap();
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn own_uid() -> u32 {
    // SAFETY: no arguments.
    unsafe { libc::geteuid() }
}

fn limits() -> Limits {
    Limits { timeout_seconds: 30, memory_mb: 1024, cpu_millis: 1000, pids: 128, tmpfs_mb: 64, workspace_mb: 128, output_files: 8, output_bytes: 8 * MIB }
}

fn request(inputs: &[(&str, u64)]) -> RunRequest {
    RunRequest { limits: limits(), code_bytes: 8, inputs: inputs.iter().map(|(name, bytes)| Part { name: name.to_string(), bytes: *bytes }).collect() }
}

/// A broker of the test's own, for `clients`, listening in `dir`.
async fn listening(dir: &Path, clients: Vec<u32>) -> (std::sync::Arc<Broker>, PathBuf) {
    let (broker, socket, _) = listening_with(dir, clients, 2, Waits::default());
    (broker, socket)
}

/// [`listening`] with `concurrent` places and the test's `waits`, and the task that serves.
fn listening_with(dir: &Path, clients: Vec<u32>, concurrent: usize, waits: Waits) -> (std::sync::Arc<Broker>, PathBuf, tokio::task::JoinHandle<()>) {
    let socket = dir.join("broker.sock");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let broker = Broker::for_tests(clients, dir.join("runs"), concurrent, Maxima::default(), waits);
    std::fs::create_dir(dir.join("runs")).unwrap();
    let serving = broker.clone();
    let task = tokio::spawn(async move { serving.serve(listener).await });
    (broker, socket, task)
}

/// Say why a test that needs root or docker does not run here, and go on past it.
fn skipped(reason: &str) {
    eprintln!("skipped: {reason}");
}

/// A request and a reply go through their frames as they were; a frame past its
/// length, and a request or limits with a word the broker does not know (an
/// image, a flag), are no request.
#[tokio::test]
async fn the_wire_carries_what_it_knows_and_nothing_else() {
    let (mut near, mut far) = tokio::io::duplex(1 << 20);
    let asked = Request::Run(request(&[("売上.csv", 3)]));
    write_frame(&mut near, &asked).await.unwrap();
    assert_eq!(read_frame::<_, Request>(&mut far).await.unwrap(), asked);
    let answered = Reply::Ran(Ran { exit_code: Some(0), timed_out: false, stdout: Tail { bytes: 3, dropped: true }, stderr: Tail::default(), outputs: vec![Part { name: "グラフ.png".into(), bytes: 9 }], dropped_outputs: 1, duration_ms: 5 });
    write_frame(&mut near, &answered).await.unwrap();
    assert_eq!(read_frame::<_, Reply>(&mut far).await.unwrap(), answered);

    let mut long = (MAX_FRAME + 1).to_le_bytes().to_vec();
    long.extend(vec![b' '; 8]);
    let refused = read_frame::<_, Request>(&mut std::io::Cursor::new(long)).await.unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::InvalidData);

    let limits = serde_json::to_value(limits()).unwrap();
    for (word, request) in [
        ("an image", serde_json::json!({"ask": "run", "limits": limits, "code_bytes": 1, "inputs": [], "image": "busybox"})),
        ("a flag", serde_json::json!({"ask": "run", "limits": {"privileged": true}, "code_bytes": 1, "inputs": []})),
        ("a network", serde_json::json!({"ask": "run", "limits": serde_json::json!({"network": "host"}).as_object().unwrap().clone().into_iter().chain(limits.as_object().unwrap().clone()).collect::<serde_json::Map<_, _>>(), "code_bytes": 1, "inputs": []})),
        ("a path", serde_json::json!({"ask": "run", "limits": limits, "code_bytes": 1, "inputs": [{"name": "a", "bytes": 1, "path": "/etc/shadow"}]})),
        ("another question", serde_json::json!({"ask": "exec", "command": "sh"})),
        ("a word after the question of the status", serde_json::json!({"ask": "status", "image": "busybox"})),
    ] {
        assert!(serde_json::from_value::<Request>(request).is_err(), "{word} was read");
    }
    assert_eq!(serde_json::to_value(Request::Status {}).unwrap(), serde_json::json!({"ask": "status"}));
    assert_eq!(serde_json::from_value::<Request>(serde_json::json!({"ask": "status"})).unwrap(), Request::Status {});
    assert!(serde_json::from_value::<Reply>(serde_json::json!({"answer": "status", "ready": true, "image": "x"})).is_err(), "an answer of the status with a word it does not know");
}

/// Each limit is held to the broker's maximum and to what a run needs, the code
/// and the inputs to their counts and bytes, and an input's name to a plain file
/// name of its own: the reason says the field.
#[test]
fn a_request_past_the_maxima_is_refused() {
    let max = Maxima::default();
    assert_eq!(max.refusal(&request(&[("data.json", 10), ("売上.csv", 20)])), None);
    type Change = fn(&mut Limits);
    let past: [(&str, Change); 11] = [
        ("timeout_seconds", |l| l.timeout_seconds = 601),
        ("timeout_seconds", |l| l.timeout_seconds = 0),
        ("memory_mb", |l| l.memory_mb = 2049),
        ("memory_mb", |l| l.memory_mb = 8),
        ("cpu_millis", |l| l.cpu_millis = 2001),
        ("pids", |l| l.pids = 257),
        ("pids", |l| l.pids = 1),
        ("tmpfs_mb", |l| l.tmpfs_mb = 257),
        ("workspace_mb", |l| l.workspace_mb = 0),
        ("output_files", |l| l.output_files = 33),
        ("output_bytes", |l| l.output_bytes = (64 << 20) + 1),
    ];
    for (field, change) in past {
        let mut asked = request(&[]);
        change(&mut asked.limits);
        let reason = max.refusal(&asked).unwrap_or_else(|| panic!("{field} {:?} was taken", asked.limits));
        assert!(reason.starts_with(field), "{reason}");
    }
    let mut code = request(&[]);
    code.code_bytes = MAX_CODE_BYTES + 1;
    assert!(max.refusal(&code).is_some());
    code.code_bytes = 0;
    assert!(max.refusal(&code).is_some(), "no code");
    let many: Vec<(String, u64)> = (0..=MAX_INPUTS).map(|n| (format!("f{n}"), 1)).collect();
    let many: Vec<(&str, u64)> = many.iter().map(|(name, bytes)| (name.as_str(), *bytes)).collect();
    assert!(max.refusal(&request(&many)).is_some(), "too many inputs");
    assert!(max.refusal(&request(&[("a", 40 << 20), ("b", 40 << 20)])).is_some(), "past input_bytes in all");
    assert!(max.refusal(&request(&[("a", u64::MAX), ("b", 2)])).is_some(), "a sum past u64");
    for name in ["../etc/passwd", "/etc/shadow", "a/b", ".env", "", "__main__.py", "bad\u{7}name", &"x".repeat(129)] {
        assert!(max.refusal(&request(&[(name, 1)])).is_some(), "{name:?} was taken");
    }
    assert!(max.refusal(&request(&[("a.csv", 1), ("a.csv", 1)])).is_some(), "the same name twice");
}

/// The configuration: the defaults, the maxima, and a file read otherwise than it
/// was meant stops the start.
#[test]
fn the_configuration_is_read_with_its_defaults_and_checked() {
    let config = Config::parse("clients = [\"ai-chat\"]\n").unwrap();
    assert_eq!((config.runs_dir.as_path(), config.concurrent, config.sweep_seconds), (Path::new("/run/ai-chat-sandbox"), 2, 300));
    let max = config.maxima().unwrap();
    assert_eq!(max, Maxima::default());
    assert_eq!((max.timeout_seconds, max.memory_mb, max.cpu_millis, max.pids, max.input_bytes), (600, 2048, 2000, 256, 64 << 20));
    let own = Config::parse("clients = [\"root\"]\nruns_dir = \"/srv/runs\"\nconcurrent = 4\n[max]\ncpus = \"0.5\"\npids = 64\n").unwrap();
    assert_eq!((own.concurrent, own.maxima().unwrap().cpu_millis, own.maxima().unwrap().pids), (4, 500, 64));
    assert_eq!(own.client_uids().unwrap(), vec![0], "root is uid 0");
    assert!(Config::parse("clients = [\"no-such-user-of-this-machine\"]\n").unwrap().client_uids().is_err());
    for bad in [
        "",
        "clients = []",
        "clients = [\"a\"]\nimage = \"busybox\"",
        "clients = [\"a\"]\nruntime = \"runc\"",
        "clients = [\"a\"]\nruns_dir = \"runs\"",
        "clients = [\"a\"]\nruns_dir = \"/run/a:b\"",
        "clients = [\"a\"]\nruns_dir = \"/run/a,b\"",
        "clients = [\"a\"]\nruns_dir = \"/run/../etc\"",
        "clients = [\"a\"]\nconcurrent = 0",
        "clients = [\"a\"]\nsweep_seconds = 1",
        "clients = [\"a\"]\n[max]\ncpus = \"two\"",
        "clients = [\"a\"]\n[max]\nmemory_mb = 8",
        "clients = [\"a\"]\n[max]\ntimeout_seconds = 0",
        "clients = [\"a\"]\n[max]\nnetwork = \"host\"",
    ] {
        assert!(Config::parse(bad).is_err(), "{bad:?} was taken");
    }
}

#[test]
fn cpus_are_plain_numbers() {
    assert_eq!(cpu_millis("1"), Some(1000));
    assert_eq!(cpu_millis(" 0.5 "), Some(500));
    assert_eq!(cpu_millis("2.25"), Some(2250));
    for bad in ["", "0", "0.0001", "-1", "1e3", "1.0 --privileged", ".5", "5.", "1.2.3", "2048"] {
        assert_eq!(cpu_millis(bad), None, "{bad:?}");
    }
    assert_eq!(docker::cpus(1500), "1.500");
    assert_eq!(docker::cpus(250), "0.250");
}

/// The `docker run` of every run: the image and gVisor's runtime are the
/// broker's, every restriction is there once, the code's tasks are its `nproc`
/// and the host's above them, the workspace is the one mount, and after the
/// image comes only the command of the run.
#[test]
fn the_run_holds_the_fixed_restrictions() {
    let args = run_args("ai-chat-code-abc", CONTAINER_LABEL, Path::new("/run/ai-chat-sandbox/ai-chat-code-abc/workspace"), &limits());
    let pair = |flag: &str| -> Vec<&str> { args.windows(2).filter(|pair| pair[0] == flag).map(|pair| pair[1].as_str()).collect() };
    let image = args.iter().position(|arg| arg == IMAGE).expect("the image");
    let before = &args[..image];
    for (flag, value) in [
        ("--runtime", "runsc"),
        ("--pull", "never"),
        ("--network", "none"),
        ("--user", "65534:65534"),
        ("--cap-drop", "ALL"),
        ("--security-opt", "no-new-privileges"),
        ("--log-driver", "none"),
        ("--label", CONTAINER_LABEL),
        ("--name", "ai-chat-code-abc"),
        ("--ulimit", "nproc=128:128"),
        ("--pids-limit", "448"),
        ("--memory", "1024m"),
        ("--memory-swap", "1024m"),
        ("--cpus", "1.000"),
        ("--tmpfs", "/tmp:rw,noexec,nosuid,nodev,size=64m"),
        ("--volume", "/run/ai-chat-sandbox/ai-chat-code-abc/workspace:/workspace"),
        ("--workdir", "/workspace"),
    ] {
        assert_eq!(pair(flag), vec![value], "{flag}");
    }
    for flag in ["--rm", "--read-only"] {
        assert_eq!(before.iter().filter(|arg| *arg == flag).count(), 1, "{flag}");
    }
    assert_eq!(args[0], "run");
    for loose in ["--privileged", "--cap-add", "--device", "--mount", "--ipc", "--pid", "--userns", "--uts", "--group-add", "--volumes-from", "--security-opt"] {
        let given = args.iter().filter(|arg| *arg == loose || arg.starts_with(&format!("{loose}="))).count();
        assert_eq!(given, usize::from(loose == "--security-opt"), "{loose} in {args:?}");
    }
    assert!(!args.iter().any(|arg| arg == "host" || arg.contains("unconfined")), "{args:?}");
    assert_eq!(&args[image + 1..], ["timeout", "--signal=KILL", "45", "python3", "/workspace/__main__.py"]);
    assert_eq!(host_pids(128), 448);
    assert!(host_pids(16) >= 26 + 2 * 16, "gVisor's own tasks and two for each process of the code");
}

/// The sweeps list the containers of the broker's label, and nothing else: the
/// chat's for the machine's broker, and the tests' own for the tests' brokers,
/// which neither sweep finds of the other (another key of the label, prefixes
/// that do not meet).
#[test]
fn the_sweep_lists_the_chats_label_alone() {
    assert_eq!(RUNS, Names { label: "ai-chat.run-code=1", prefix: "ai-chat-code-" });
    assert_eq!(list_args(RUNS.label), ["ps", "--all", "--filter", "label=ai-chat.run-code=1", "--format", "{{.Names}}"]);
    let key = |label: &str| label.split_once('=').map(|(key, _)| key.to_string()).unwrap();
    assert_ne!(key(TEST_RUNS.label), key(RUNS.label));
    assert!(!TEST_RUNS.prefix.starts_with(RUNS.prefix) && !RUNS.prefix.starts_with(TEST_RUNS.prefix));
}

/// A run directory left behind (the prefix, root's) is swept; one a run holds,
/// and what is not a run's (another prefix, another program's sandbox), stay.
#[test]
fn a_run_directory_left_behind_is_swept_and_a_held_one_is_not() {
    let base = Scratch::new("sweep");
    let left = base.0.join(format!("{RUN_PREFIX}left"));
    let held = base.0.join(format!("{RUN_PREFIX}held"));
    for dir in [&left, &held] {
        std::fs::create_dir_all(dir.join("workspace")).unwrap();
        std::fs::write(dir.join("workspace/main.py"), b"print(1)").unwrap();
    }
    let other = base.0.join("another-sandbox-code-running");
    std::fs::create_dir_all(other.join("workspace")).unwrap();
    let file = base.0.join(format!("{RUN_PREFIX}file"));
    std::fs::write(&file, b"not a directory").unwrap();
    let swept = sweep_run_directories(&base.0, RUN_PREFIX, |name| name == format!("{RUN_PREFIX}held"));
    assert_eq!(swept, 1);
    assert!(!left.exists(), "the run's directory is gone");
    assert!(held.join("workspace/main.py").exists(), "a run going on keeps its directory");
    assert!(other.exists() && file.exists(), "what is not a run's directory stays");
}

/// The reader goes through everything and keeps the end, in a buffer that never
/// grows past its first allocation (SR-27).
#[tokio::test]
async fn a_flooded_stream_is_read_through_and_only_its_end_kept() {
    let keep = STREAM_TAIL_BYTES as usize;
    let flood = tokio::io::repeat(b'x').take(16 * MIB);
    let end = std::io::Cursor::new(b"Traceback: the end".to_vec());
    let tail = read_tail(flood.chain(end), keep).await;
    assert!(tail.dropped);
    assert_eq!(tail.bytes.len(), keep);
    assert!(tail.bytes.ends_with(b"Traceback: the end"));
    assert!(tail.bytes.capacity() <= keep * 2 + 8 * 1024);
    let short = read_tail(std::io::Cursor::new(b"ok\n".to_vec()), keep).await;
    assert!(!short.dropped);
    assert_eq!(short.bytes, b"ok\n");
}

/// The collection runs as root on what the run left: a link (to a host file, or
/// out of the directory) and a FIFO are no outputs, and the bytes are held to
/// their budget.
#[test]
fn collection_never_follows_links_out_of_the_work_directory() {
    let root = Scratch::new("collect");
    let work = root.0.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let host_secret = root.0.join("secret.env");
    std::fs::write(&host_secret, b"API_KEY=secret").unwrap();
    std::os::unix::fs::symlink(&host_secret, work.join("out.txt")).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", work.join("abs.txt")).unwrap();
    let fifo = std::ffi::CString::new(work.join("pipe.txt").to_str().unwrap()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    std::fs::write(work.join("chart.png"), b"png-bytes").unwrap();
    std::fs::write(work.join("huge.bin"), vec![0u8; 64]).unwrap();
    std::fs::write(work.join("in.csv"), b"an input").unwrap();
    std::fs::write(work.join(ENTRYPOINT), b"print(1)").unwrap();
    let (outputs, dropped) = collect_outputs(&work, &["in.csv".to_string()], 8, 32);
    let names: Vec<_> = outputs.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec!["chart.png"], "no link, no FIFO, no input, not the code");
    assert!(outputs.iter().all(|(_, bytes)| !bytes.starts_with(b"API_KEY")));
    assert_eq!(dropped, 1, "huge.bin is past the byte budget");
    let (outputs, dropped) = collect_outputs(&work, &[], 1, 1 << 20);
    assert_eq!((outputs.len(), dropped), (1, 2), "past the count of files");
}

/// Whether this process can mount a workspace (it is root).
fn can_mount() -> bool {
    own_uid() == 0
}

/// Another local user can neither list the run directory nor reach the inputs in
/// it; the container gets the workspace through its own bind (SR-70). The
/// workspace is a sized tmpfs, and without one there is no run (SR-27). A name
/// that is not a run's, and an input that is not a plain name, make none.
#[test]
fn the_run_directory_is_closed_and_its_workspace_sized() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let base = Scratch::new("workspace");
    let name = format!("{RUN_PREFIX}t");
    let root = base.0.join(&name);
    assert!(prepare(&base.0, RUN_PREFIX, "../escape", b"print(1)", &[], MIB).is_err());
    assert!(prepare(&base.0, RUN_PREFIX, &name, b"print(1)", &[("../x".to_string(), b"x".to_vec())], MIB).is_err());
    assert!(!root.exists());
    let inputs = vec![("売上.csv".to_string(), vec![b'1'; 3 * MIB as usize])];
    let prepared = prepare(&base.0, RUN_PREFIX, &name, b"print(1)", &inputs, 2 * MIB);
    if !can_mount() {
        assert!(prepared.is_err(), "a workspace without its size cap");
        assert!(!root.exists());
        return;
    }
    let workspace = prepared.expect("workspace");
    assert_eq!(workspace.dir, root.join("workspace"));
    assert_eq!(mode(&root), 0o700, "the run directory must be root's alone");
    assert_eq!(workspace.input_names, vec!["売上.csv".to_string()]);
    assert_eq!(std::fs::read(workspace.dir.join("売上.csv")).unwrap().len(), 3 * MIB as usize);
    let meta = std::fs::metadata(&workspace.dir).unwrap();
    assert_ne!(meta.dev(), std::fs::metadata(&root).unwrap().dev(), "not a mount of its own");
    assert_eq!((meta.uid(), meta.gid()), (SANDBOX_UID, SANDBOX_UID));
    assert_eq!(mode(&workspace.dir), 0o700);
    // The allowance is on top of the inputs, and that is all there is: the size holds for root too.
    std::fs::write(workspace.dir.join("a.bin"), vec![0u8; MIB as usize]).expect("within");
    let full = std::fs::write(workspace.dir.join("b.bin"), vec![0u8; 2 * MIB as usize]).expect_err("past the allowance");
    assert_eq!(full.raw_os_error(), Some(libc::ENOSPC));
    let _ = std::fs::remove_file(workspace.dir.join("b.bin"));
    let mut made = 0;
    while std::fs::write(workspace.dir.join(format!("f{made}")), b"").is_ok() {
        made += 1;
        assert!(made <= WORKSPACE_FILES, "no cap on the number of files");
    }
    // A name that is already there is not taken over.
    assert!(prepare(&base.0, RUN_PREFIX, &name, b"print(1)", &[], MIB).is_err());
    drop(workspace);
    assert!(!root.exists(), "the run directory goes with the run");
}

/// The broker's unit runs with `UMask=0077` (SR-16): the code and the inputs
/// must still be readable by the container's uid. Checked in a copy of the test
/// binary started with that umask: the umask belongs to the whole process, and
/// the other tests here run side by side.
#[test]
fn the_sandbox_reads_its_files_under_a_closed_umask() {
    use std::os::unix::process::CommandExt;
    let name = concat!(module_path!(), "::under_a_closed_umask");
    let name = name.split_once("::").map(|(_, rest)| rest).unwrap_or(name);
    let mut copy = std::process::Command::new(std::env::current_exe().unwrap());
    copy.args(["--exact", name, "--ignored", "--nocapture", "--test-threads=1"]);
    // SAFETY: umask is async-signal-safe and touches no memory.
    unsafe {
        copy.pre_exec(|| {
            libc::umask(0o077);
            Ok(())
        });
    }
    let output = copy.output().unwrap();
    let report = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "{report}");
    assert!(report.contains("1 passed"), "the copy did not run the test: {report}");
}

#[test]
#[ignore = "run by the_sandbox_reads_its_files_under_a_closed_umask, in a copy with umask 0077"]
fn under_a_closed_umask() {
    use std::os::unix::fs::PermissionsExt;
    // SAFETY: umask only swaps the mask; it is put back at once.
    let umask = unsafe { libc::umask(0o077) };
    // SAFETY: as above.
    unsafe { libc::umask(umask) };
    if umask != 0o077 || !can_mount() {
        // Not the copy, or no workspace without root (the test above checks the refusal).
        return;
    }
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let base = Scratch::new("umask");
    let name = format!("{RUN_PREFIX}u");
    let workspace = prepare(&base.0, RUN_PREFIX, &name, b"print(1)", &[("in.csv".to_string(), b"a,b\n1,2\n".to_vec())], MIB).expect("workspace");
    assert_eq!(mode(&workspace.dir.join(ENTRYPOINT)), 0o644);
    assert_eq!(mode(&workspace.dir.join("in.csv")), 0o644);
    assert_eq!(mode(&base.0.join(&name)), 0o700);
}

/// A peer that is not among the broker's clients is refused before a byte of its
/// request is read; one that is is answered.
#[tokio::test]
async fn only_the_clients_are_answered() {
    let dir = Scratch::new("peers");
    let (_broker, socket) = listening(&dir.0, vec![own_uid().wrapping_add(1)]).await;
    let refused = client::status(&socket).await.unwrap_err();
    assert!(refused.contains("may not ask the sandbox broker"), "{refused}");
    let ran = client::run(&socket, &request(&[]), b"print(1)", &[], Box::new(())).await.unwrap_err();
    assert!(ran.contains("may not ask"), "{ran}");

    let dir = Scratch::new("client");
    let (_broker, socket) = listening(&dir.0, vec![own_uid()]).await;
    let status = client::status(&socket).await.expect("a client is answered");
    assert_eq!(status.ready, status.problem.is_none(), "{status:?}");
}

/// A run past the broker's maxima is refused with the field, though its client
/// sends all its bytes; and a client that names lengths it does not carry sends
/// nothing.
#[tokio::test]
async fn a_run_past_the_maxima_is_refused_whatever_it_sends() {
    let dir = Scratch::new("maxima");
    let (broker, socket) = listening(&dir.0, vec![own_uid()]).await;
    let mut past = request(&[("big.bin", 4 << 20)]);
    past.limits.memory_mb = 1 << 20;
    let big = vec![0u8; 4 << 20];
    let refused = client::run(&socket, &past, b"print(1)", &[&big], Box::new(())).await.unwrap_err();
    assert!(refused.contains("memory_mb"), "{refused}");
    assert!(broker.active().is_empty());
    let unsaid = client::run(&socket, &request(&[]), b"print(1)!", &[], Box::new(())).await.unwrap_err();
    assert!(unsaid.contains("lengths"), "{unsaid}");
}

/// The broker builds on no crate of the chat's or of AI-Router's: a path
/// dependency is a finding. It runs as root, and what it is made of is what it is.
#[test]
fn the_broker_builds_on_no_crate_of_the_chats_or_ai_routers() {
    let manifest = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let paths: Vec<&str> = manifest.lines().filter(|line| !line.trim_start().starts_with('#') && line.contains("path")).filter(|line| !line.trim_start().starts_with("path = \"src/")).collect();
    assert!(paths.is_empty(), "the broker depends on a crate by path: {paths:?}");
}

/// Why the test that starts real containers cannot here, if it cannot: it skips
/// rather than fails where docker, gVisor's runtime (with docker's seccomp
/// profile), the image or root is missing, and says why on the way past.
async fn cannot_run_containers() -> bool {
    let reason = if !can_mount() { Some("the broker runs as root".to_string()) } else { docker::status().await.problem };
    if let Some(reason) = &reason {
        skipped(reason);
    }
    reason.is_some()
}

/// The sweep removes the containers a run of its broker left (its label, a run's
/// name, no run of its going on), and none else: one a run holds, one of another
/// label, one of another name, and one of the chat's own runs (a test's broker
/// goes by the tests' names, so a machine's running broker loses nothing to it).
/// Containers are created and not started.
#[tokio::test]
async fn the_sweep_removes_only_the_containers_runs_left() {
    if cannot_run_containers().await {
        return;
    }
    let dir = Scratch::new("sweep-containers");
    let broker = Broker::for_tests(vec![own_uid()], dir.0.clone(), 1, Maxima::default(), Waits::default());
    let id = uuid::Uuid::new_v4().simple().to_string();
    let left = format!("{}left-{id}", TEST_RUNS.prefix);
    let held = format!("{}held-{id}", TEST_RUNS.prefix);
    let other_label = format!("{}other-{id}", TEST_RUNS.prefix);
    let other_name = format!("not-a-run-{id}");
    let the_chats = format!("{}running-{id}", RUNS.prefix);
    let create = |name: &str, label: &str| {
        let (name, label) = (name.to_string(), label.to_string());
        async move {
            let created = tokio::process::Command::new("docker").args(["create", "--pull", "never", "--network", "none", "--name", &name, "--label", &label, IMAGE, "true"]).output().await.unwrap();
            assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
        }
    };
    create(&left, TEST_RUNS.label).await;
    create(&held, TEST_RUNS.label).await;
    create(&other_label, "ai-chat-test.other=1").await;
    create(&other_name, TEST_RUNS.label).await;
    create(&the_chats, RUNS.label).await;
    let exists = |name: &str| {
        let name = name.to_string();
        async move { tokio::process::Command::new("docker").args(["container", "inspect", &name]).output().await.unwrap().status.success() }
    };
    broker.hold_for_test(&held);
    broker.sweep().await;
    let survived = (exists(&left).await, exists(&held).await, exists(&other_label).await, exists(&other_name).await, exists(&the_chats).await);
    for name in [&left, &held, &other_label, &other_name, &the_chats] {
        let _ = docker::remove_container(name).await;
    }
    assert_eq!(survived, (false, true, true, true, true), "(left, held, another label, another name, the chat's own)");
}

/// The units and the file the installer puts in place (`chat/deploy/sandbox-broker`)
/// say what the broker and the chat server go by: the socket where the server
/// asks, the runs' directory, the configuration's place, and a file that reads as
/// the defaults with its clients. A unit that drifted from them would start a
/// broker nobody reaches.
#[test]
fn the_units_say_what_the_broker_goes_by() {
    let deploy = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/sandbox-broker");
    let read = |name: &str| std::fs::read_to_string(deploy.join(name)).unwrap_or_else(|error| panic!("deploy/sandbox-broker/{name}: {error}"));
    let socket = read("ai-chat-sandbox-broker.socket");
    assert!(socket.lines().any(|line| line == format!("ListenStream={DEFAULT_SOCKET}")), "{socket}");
    assert!(socket.lines().any(|line| line == "Accept=no") && socket.lines().any(|line| line == "SocketMode=0660"), "{socket}");
    let service = read("ai-chat-sandbox-broker.service");
    assert!(service.lines().any(|line| line == format!("ExecStart=/usr/local/bin/ai_chat_sandbox_broker --config {}", crate::config::DEFAULT_PATH)), "{service}");
    let config = Config::parse(&read("sandbox-broker.toml")).expect("the file the installer writes");
    assert!(service.lines().any(|line| line == format!("RuntimeDirectory={}", config.runs_dir.file_name().unwrap().to_string_lossy())), "{service}");
    assert_eq!(config.runs_dir, Path::new("/run/ai-chat-sandbox"));
    assert_eq!((config.concurrent, config.sweep_seconds, config.maxima().unwrap()), (2, 300, Maxima::default()), "the file says the defaults");
    // No mount namespace of its own: docker's daemon binds the workspace it mounts.
    // (PrivateNetwork= gave a unit on ai-router-dev a mount namespace of its own too.)
    for namespaced in ["ProtectSystem=", "PrivateTmp=", "ProtectHome=", "PrivateMounts=", "ReadOnlyPaths=", "ReadWritePaths=", "TemporaryFileSystem=", "PrivateDevices=", "ProtectKernelTunables=", "PrivateNetwork="] {
        assert!(!service.lines().any(|line| line.starts_with(namespaced)), "{namespaced} gives the broker a mount namespace of its own");
    }
    // The mounts, and the run's files written and read back: nothing more.
    assert_eq!(service.lines().filter(|line| line.starts_with("CapabilityBoundingSet=")).collect::<Vec<_>>(), ["CapabilityBoundingSet=CAP_SYS_ADMIN CAP_DAC_OVERRIDE"]);
}

/// What the collection reads is a regular file at the moment it is opened: a
/// link (wherever it points) and a FIFO (which would hang a blocking open) are
/// nothing, and the read stops at its cap.
#[test]
fn reading_an_output_never_follows_a_link_or_waits_on_a_fifo() {
    let dir = Scratch::new("read");
    let target = dir.0.join("target.txt");
    std::fs::write(&target, b"the host's file").unwrap();
    std::os::unix::fs::symlink(&target, dir.0.join("link.txt")).unwrap();
    let fifo = std::ffi::CString::new(dir.0.join("pipe.txt").to_str().unwrap()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    assert_eq!(read_regular_file_capped(&dir.0.join("link.txt"), 1024), None, "a link is followed");
    assert_eq!(read_regular_file_capped(&dir.0.join("pipe.txt"), 1024), None, "a FIFO is read");
    assert_eq!(read_regular_file_capped(&target, 1024).as_deref(), Some(b"the host's file".as_slice()));
    assert_eq!(read_regular_file_capped(&target, 4), None, "past the cap");
}

/// As root, a link the run left to a file only root may read comes back as
/// nothing (the case the opening without following is for: a reader that is not
/// root could not read the file anyway).
#[test]
fn as_root_a_link_to_a_file_only_root_reads_is_nothing() {
    if !can_mount() {
        return skipped("a file only root reads is read by root alone");
    }
    let dir = Scratch::new("read-root");
    std::os::unix::fs::symlink("/etc/shadow", dir.0.join("shadow.txt")).unwrap();
    assert!(std::fs::read("/etc/shadow").is_ok(), "root reads it");
    assert_eq!(read_regular_file_capped(&dir.0.join("shadow.txt"), 1 << 20), None);
}

/// The code and the inputs are written as new files: a name already there, a
/// link among them, is not written through (and what it points at is untouched).
#[test]
fn the_code_and_the_inputs_are_never_written_through_what_is_there() {
    let dir = Scratch::new("write");
    let target = dir.0.join("target.txt");
    std::fs::write(&target, b"untouched").unwrap();
    std::os::unix::fs::symlink(&target, dir.0.join("link.py")).unwrap();
    assert!(write_for_sandbox(&dir.0.join("link.py"), b"print(1)").is_err(), "written through a link");
    assert!(write_for_sandbox(&target, b"over").is_err(), "written over a file");
    assert_eq!(std::fs::read(&target).unwrap(), b"untouched");
    write_for_sandbox(&dir.0.join("new.py"), b"print(1)").expect("a new file");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(dir.0.join("new.py")).unwrap().permissions().mode() & 0o777, 0o644);
}

/// As root, a run directory of the prefix that another user owns is not the
/// broker's, and the sweep leaves it.
#[test]
fn as_root_the_sweep_leaves_another_users_directories() {
    if !can_mount() {
        return skipped("a directory of another user's is made by root alone");
    }
    let base = Scratch::new("sweep-owner");
    let theirs = base.0.join(format!("{RUN_PREFIX}theirs"));
    let ours = base.0.join(format!("{RUN_PREFIX}ours"));
    std::fs::create_dir(&theirs).unwrap();
    std::fs::create_dir(&ours).unwrap();
    std::os::unix::fs::chown(&theirs, Some(SANDBOX_UID), Some(SANDBOX_UID)).unwrap();
    assert_eq!(sweep_run_directories(&base.0, RUN_PREFIX, |_| false), 1);
    assert!(theirs.exists() && !ours.exists());
}

/// A run starts only where docker gives gVisor's runtime docker's seccomp
/// profile (`--oci-seccomp`): one without it, or without the runtime, is
/// answered why.
#[test]
fn docker_must_give_gvisor_its_seccomp_profile() {
    assert_eq!(docker::runtime_problem(r#"{"runc": {"path": "runc"}, "runsc": {"path": "/usr/bin/runsc", "runtimeArgs": ["--oci-seccomp"], "status": {}}}"#), None);
    assert_eq!(docker::runtime_problem(r#"{"runsc": {"path": "/usr/bin/runsc", "runtimeArgs": ["--debug", "--oci-seccomp"]}}"#), None);
    for (what, runtimes) in [
        ("without the argument", r#"{"runsc": {"path": "/usr/bin/runsc"}}"#),
        ("another argument", r#"{"runsc": {"path": "/usr/bin/runsc", "runtimeArgs": ["--oci-seccomp=false"]}}"#),
        ("the argument to another runtime", r#"{"runc": {"path": "runc", "runtimeArgs": ["--oci-seccomp"]}, "runsc": {"path": "/usr/bin/runsc"}}"#),
    ] {
        let problem = docker::runtime_problem(runtimes).unwrap_or_else(|| panic!("{what} was taken"));
        assert!(problem.contains("seccomp"), "{what}: {problem}");
    }
    assert!(docker::runtime_problem(r#"{"runc": {"path": "runc"}}"#).unwrap().contains("no runtime"));
    assert!(docker::runtime_problem("not json").is_some());
}

/// A run is refused where docker cannot start one (no docker, no gVisor with its
/// seccomp profile, no image), whatever the client was told before, and says why.
#[tokio::test]
async fn a_run_is_refused_where_no_run_can_start() {
    let status = docker::status().await;
    if status.ready {
        return skipped("docker can start runs here: the refusal is seen where it cannot");
    }
    let dir = Scratch::new("no-docker");
    let (broker, socket) = listening(&dir.0, vec![own_uid()]).await;
    let refused = client::run(&socket, &request(&[]), b"print(1)", &[], Box::new(())).await.unwrap_err();
    assert!(refused.contains(status.problem.as_deref().unwrap_or("?").split(':').next().unwrap()), "{refused} / {status:?}");
    assert!(broker.active().is_empty());
}

/// A client sends a request's header and holds it there.
async fn half_a_request(socket: &Path) -> tokio::net::UnixStream {
    let mut stream = tokio::net::UnixStream::connect(socket).await.unwrap();
    write_frame(&mut stream, &Request::Run(request(&[]))).await.unwrap();
    stream
}

/// As many runs may wait for a place, holding their inputs, as may run: past
/// that a run is refused at once, saying the broker is full, and the ones that
/// wait go on when a place comes free.
#[tokio::test]
async fn past_its_places_a_run_is_refused_at_once() {
    let dir = Scratch::new("places");
    let (broker, socket, _) = listening_with(&dir.0, vec![own_uid()], 1, Waits::default());
    let place = broker.take_place_for_test();
    let waiting = {
        let socket = socket.clone();
        tokio::spawn(async move { client::run(&socket, &request(&[]), b"print(1)", &[], Box::new(())).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!waiting.is_finished(), "the second run waits for the place");
    let started = std::time::Instant::now();
    let refused = client::run(&socket, &request(&[]), b"print(1)", &[], Box::new(())).await.unwrap_err();
    assert!(refused.contains("the broker is full"), "{refused}");
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "refused at once");
    drop(place);
    let answered = tokio::time::timeout(std::time::Duration::from_secs(60), waiting).await.expect("the waiting run goes on").unwrap();
    assert!(!answered.as_ref().is_err_and(|error| error.contains("full")), "{answered:?}");

    // Two that send their header and none of their code hold the two that may wait: a third is refused.
    let dir = Scratch::new("places-unsent");
    let (_broker, socket, _) = listening_with(&dir.0, vec![own_uid()], 2, Waits::default());
    let _held = (half_a_request(&socket).await, half_a_request(&socket).await);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let refused = client::run(&socket, &request(&[]), b"print(1)", &[], Box::new(())).await.unwrap_err();
    assert!(refused.contains("the broker is full: 2 runs may wait"), "{refused}");
}

/// A stopped broker takes no more connections and lets the runs that wait for a
/// place go unanswered; it is drained once every place is back.
#[tokio::test]
async fn a_stopped_broker_takes_no_more_and_lets_its_waiting_runs_go() {
    let dir = Scratch::new("stop");
    let (broker, socket, serving) = listening_with(&dir.0, vec![own_uid()], 1, Waits::default());
    let place = broker.take_place_for_test();
    let waiting = {
        let socket = socket.clone();
        tokio::spawn(async move { client::run(&socket, &request(&[]), b"print(1)", &[], Box::new(())).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!broker.drained(std::time::Duration::from_millis(100)).await, "a place is held");
    broker.stop();
    tokio::time::timeout(std::time::Duration::from_secs(5), serving).await.expect("the broker stopped taking connections").unwrap();
    let let_go = tokio::time::timeout(std::time::Duration::from_secs(5), waiting).await.expect("the waiting run was let go").unwrap();
    assert!(let_go.unwrap_err().contains("切れました"), "it was not answered");
    assert!(tokio::net::UnixStream::connect(&socket).await.is_err(), "a connection after the stop");
    drop(place);
    assert!(broker.drained(std::time::Duration::from_secs(1)).await);
}

/// A request that does not arrive in time is refused, and so are a code and
/// inputs that do not.
#[tokio::test]
async fn what_does_not_arrive_in_time_is_refused() {
    let waits = Waits { request: std::time::Duration::from_millis(300), body: std::time::Duration::from_millis(300), ..Waits::default() };
    let dir = Scratch::new("waits");
    let (_broker, socket, _) = listening_with(&dir.0, vec![own_uid()], 1, waits);
    let mut silent = tokio::net::UnixStream::connect(&socket).await.unwrap();
    let answer = tokio::time::timeout(std::time::Duration::from_secs(5), read_frame::<_, Reply>(&mut silent)).await.expect("answered within the wait").unwrap();
    assert_eq!(answer, Reply::Refused { reason: "the request did not arrive in time".to_string() });

    let mut short = tokio::net::UnixStream::connect(&socket).await.unwrap();
    let mut asked = request(&[]);
    asked.code_bytes = 10;
    write_frame(&mut short, &Request::Run(asked)).await.unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut short, b"pri").await.unwrap();
    let answer = tokio::time::timeout(std::time::Duration::from_secs(5), read_frame::<_, Reply>(&mut short)).await.expect("answered within the wait").unwrap();
    assert_eq!(answer, Reply::Refused { reason: "the code and the inputs did not arrive in time".to_string() });
}

/// Past its connections, the broker closes a new one unanswered; once they go,
/// it answers again.
#[tokio::test]
async fn past_its_connections_a_connection_is_closed_unanswered() {
    let dir = Scratch::new("connections");
    let (_broker, socket, _) = listening_with(&dir.0, vec![own_uid()], 1, Waits { request: std::time::Duration::from_secs(60), ..Waits::default() });
    let mut idle = Vec::new();
    for _ in 0..crate::broker::MAX_CONNECTIONS {
        idle.push(tokio::net::UnixStream::connect(&socket).await.unwrap());
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let mut one_more = tokio::net::UnixStream::connect(&socket).await.unwrap();
    let mut byte = [0u8; 1];
    let read = tokio::time::timeout(std::time::Duration::from_secs(2), one_more.read(&mut byte)).await.expect("closed at once");
    assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");
    drop(idle);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(client::status(&socket).await.is_ok(), "answered again");
}

/// What a client reads of a run is what it asked for: the outputs' names are
/// plain file names, their count and bytes within the run's limits, the streams'
/// ends within what is kept. A reply past any of them is refused whole.
#[tokio::test]
async fn the_client_takes_only_what_it_asked_for() {
    async fn answered(ran: Ran, bytes: Vec<u8>) -> Result<client::Outcome, String> {
        let dir = Scratch::new("client-read");
        let socket = dir.0.join("fake.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let fake = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _: Request = read_frame(&mut stream).await.unwrap();
            let _ = read_bytes(&mut stream, 8).await.unwrap();
            write_frame(&mut stream, &Reply::Ran(ran)).await.unwrap();
            let _ = tokio::io::AsyncWriteExt::write_all(&mut stream, &bytes).await;
        });
        let outcome = client::run(&socket, &request(&[]), b"print(1)", &[], Box::new(())).await;
        let _ = fake.await;
        outcome
    }
    let ran = |outputs: Vec<(&str, u64)>, stdout: u64| Ran { exit_code: Some(0), timed_out: false, stdout: Tail { bytes: stdout, dropped: false }, stderr: Tail::default(), outputs: outputs.into_iter().map(|(name, bytes)| Part { name: name.to_string(), bytes }).collect(), dropped_outputs: 0, duration_ms: 1 };
    let good = answered(ran(vec![("グラフ.png", 3)], 2), b"okpng".to_vec()).await.expect("a reply within its limits");
    assert_eq!((good.stdout.as_slice(), good.outputs.clone()), (b"ok".as_slice(), vec![("グラフ.png".to_string(), b"png".to_vec())]));
    for (what, reply) in [
        ("a path", ran(vec![("../escape.txt", 1)], 0)),
        ("a dotfile", ran(vec![(".bashrc", 1)], 0)),
        ("past the count", ran((0..9).map(|_| ("a.txt", 1)).collect(), 0)),
        ("past the bytes", ran(vec![("big.bin", 8 * MIB + 1)], 0)),
        ("past the stream's end", ran(Vec::new(), STREAM_TAIL_BYTES + 1)),
    ] {
        assert!(answered(reply, vec![b'x'; 16]).await.is_err(), "{what} was taken");
    }
}
