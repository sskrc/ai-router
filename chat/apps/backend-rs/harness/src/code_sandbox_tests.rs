//! The tests of the sandbox of `run_code` (`code_sandbox`) that start its
//! containers. They were in the backend's tree until `run_code` moved to
//! AI-Router (ai-removed-from-rag-system-2026-11-01.md).

use crate::code_sandbox::*;
use crate::Deployment;
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use std::process::Stdio;
#[cfg(test)]
use std::time::Duration;
#[cfg(test)]
use tokio::io::AsyncReadExt;
#[cfg(test)]
use tokio::process::Command;
#[cfg(test)]
use uuid::Uuid;

#[cfg(test)]
mod tests {
    use super::*;

    /// SC-49: at the start, a run directory a run left behind (this
    /// process's, [`RUN_PREFIX`]) is removed; anything else there is not.
    #[test]
    fn a_run_directory_left_behind_is_swept_at_the_start() {
        let base = ai_chat_base::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-chat-sc49").unwrap();
        let left = base.path().join(format!("{RUN_PREFIX}left"));
        std::fs::create_dir_all(left.join("workspace")).unwrap();
        std::fs::write(left.join("workspace/main.py"), b"print(1)").unwrap();
        let other = base.path().join("not-a-run");
        std::fs::create_dir(&other).unwrap();
        sweep_run_directories(base.path());
        assert!(!left.exists(), "the run's directory is gone");
        assert!(other.exists(), "what is not a run's stays");
        assert!(CONTAINER_LABEL.contains('='), "a label docker filters on");
    }

    /// Whether this process can mount the workspace (it is root).
    fn can_mount() -> bool {
        // SAFETY: no arguments.
        let euid = unsafe { libc::geteuid() };
        euid == 0
    }

    /// Why the tests that start a real container cannot here, if they cannot.
    ///
    /// They skip rather than fail where docker, the image or root is missing:
    /// a laptop without the sandbox built is not a broken build. The reason
    /// is printed on the way past, so a green run that skipped is not
    /// mistaken for a green run that ran.
    async fn skipped(limits: &SandboxLimits) -> bool {
        let reason = match preflight(limits).await {
            Err(reason) => Some(reason),
            Ok(()) if !can_mount() => Some("the workspace is mounted, which takes root".to_string()),
            Ok(()) => None,
        };
        if let Some(reason) = &reason {
            eprintln!("skipped: {reason}");
        }
        reason.is_some()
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

    /// The real thing, when this machine has docker, the image and root.
    ///
    /// The collection side runs as root on the host: a link the run leaves
    /// behind must come back as nothing, not as the host file it points at.
    #[tokio::test]
    async fn a_real_run_cannot_export_a_host_file_through_a_symlink() {
        let limits = crate::FixedDeployment::default().sandbox().limits;
        if skipped(&limits).await {
            return;
        }
        let code = r#"
import os
os.symlink('/etc/hostname', 'hostname.txt')
os.symlink('/etc/shadow', 'shadow.txt')
open('ok.txt', 'w').write('fine')
"#;
        let run = run_python(code, &[], &limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "stderr: {}", run.stderr);
        let names: Vec<_> = run.outputs.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, vec!["ok.txt"], "links must not be collected");
    }

    #[tokio::test]
    async fn a_real_run_computes_and_draws() {
        let limits = crate::FixedDeployment::default().sandbox().limits;
        if skipped(&limits).await {
            return;
        }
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
        let run = run_python(code, &inputs, &limits, slot().await).await.expect("run");

        assert!(run.succeeded(), "stderr: {}", run.stderr);
        assert!(run.stdout.contains("total 10"), "stdout: {}", run.stdout);

        // `--read-only` leaves everything but the workspace mount and /tmp
        // read-only, so a write one level above it fails in the kernel
        // rather than landing anywhere on the host.
        assert!(
            run.stdout.contains("escape blocked"),
            "stdout: {}",
            run.stdout
        );
        assert!(!run.stdout.contains("ESCAPED"), "stdout: {}", run.stdout);

        let names: Vec<&str> = run.outputs.iter().map(|o| o.name.as_str()).collect();
        assert!(names.contains(&"グラフ.png"), "outputs: {names:?}");
        assert!(!names.contains(&"escaped.txt"), "outputs: {names:?}");
        // The script and the file that was handed in are not results.
        assert!(!names.contains(&"__main__.py"), "outputs: {names:?}");
        assert!(!names.contains(&"data.json"), "outputs: {names:?}");
        let chart = run
            .outputs
            .iter()
            .find(|o| o.name == "グラフ.png")
            .expect("chart");
        assert!(chart.is_inline_image());
        assert!(chart.bytes.starts_with(b"\x89PNG"), "not a PNG");
    }

    /// The network is the one thing a sandbox escape would want.
    #[tokio::test]
    async fn a_real_run_has_no_network() {
        let limits = crate::FixedDeployment::default().sandbox().limits;
        if skipped(&limits).await {
            return;
        }
        let code = r#"
import socket
try:
    socket.create_connection(('1.1.1.1', 53), timeout=3)
    print('REACHED')
except OSError as error:
    print('blocked', type(error).__name__)
"#;
        let run = run_python(code, &[], &limits, slot().await).await.expect("run");
        assert!(!run.stdout.contains("REACHED"), "stdout: {}", run.stdout);
        assert!(run.stdout.contains("blocked"), "stdout: {}", run.stdout);
    }

    /// A loop that never ends costs one container and one timeout.
    #[tokio::test]
    async fn a_real_run_is_cut_off_at_the_timeout() {
        let mut limits = crate::FixedDeployment::default().sandbox().limits;
        if skipped(&limits).await {
            return;
        }
        limits.timeout = Duration::from_secs(5);
        let run = run_python("while True: pass", &[], &limits, slot().await)
            .await
            .expect("run");
        assert!(run.timed_out);
        assert!(!run.succeeded());
    }

    /// Printing without end costs this process the tail of each stream, not
    /// the whole of it, and the run still ends on its own
    /// (security-review-2026-10-06.md SR-27).
    #[tokio::test]
    async fn a_real_run_that_floods_its_output_comes_back_with_the_end() {
        let limits = crate::FixedDeployment::default().sandbox().limits;
        if skipped(&limits).await {
            return;
        }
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
        let run = run_python(code, &[], &limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "timed out: {}", run.timed_out);
        for (name, stream) in [("stdout", &run.stdout), ("stderr", &run.stderr)] {
            assert!(stream.starts_with("[先頭を省略しました]"), "{name}: {}", &stream[..80]);
            assert!(stream.chars().count() <= MAX_STREAM_CHARS + 32, "{name} is not clamped");
        }
        assert!(run.stdout.trim_end().ends_with("END OF STDOUT"));
        assert!(run.stderr.trim_end().ends_with("END OF STDERR"));
    }

    /// The workspace takes what it was sized for and no more, from the
    /// container's side as well (SR-27).
    #[tokio::test]
    async fn a_real_run_cannot_write_past_its_workspace() {
        let mut limits = crate::FixedDeployment::default().sandbox().limits;
        if skipped(&limits).await {
            return;
        }
        limits.workspace_mb = 2;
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
        let run = run_python(code, &inputs, &limits, slot().await).await.expect("run");
        assert!(run.stdout.contains("full: No space left on device"), "stdout: {}", run.stdout);
        assert!(!run.stdout.contains("WROTE"), "stdout: {}", run.stdout);
        // The input did not count against what the run may write.
        assert!(run.stdout.contains("111111"), "stdout: {}", &run.stdout[..80.min(run.stdout.len())]);
        for output in &run.outputs {
            assert!(output.bytes.len() as u64 <= 2 * MIB, "{} is {} bytes", output.name, output.bytes.len());
        }
    }

    /// Stopping the turn drops the tool's future. The container must go with
    /// it, and the slot must not come back before it has (SR-27).
    #[tokio::test]
    async fn a_run_dropped_midway_takes_its_container_with_it() {
        let limits = crate::FixedDeployment::default().sandbox().limits;
        if skipped(&limits).await {
            return;
        }
        let exists = |name: String| async move {
            Command::new("docker")
                .args(["container", "inspect", &name])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await
                .is_ok_and(|status| status.success())
        };
        let gate = SandboxGate::new(1, 1);
        let slot = gate.acquire(7, Duration::from_secs(1)).await.expect("slot");
        let name = format!("{RUN_PREFIX}{}", slot.run_id);
        let run = tokio::spawn(async move { run_python("while True: pass", &[], &limits, slot).await });

        let mut started = false;
        for _ in 0..60 {
            if exists(name.clone()).await {
                started = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert!(started, "the container never started");
        assert!(gate.acquire(7, Duration::from_millis(100)).await.is_err(), "the slot is in use");

        run.abort();
        let again = gate.acquire(7, Duration::from_secs(60)).await;
        assert!(again.is_ok(), "the slot never came back");
        assert!(!exists(name).await, "the container outlived its run");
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
    }

    /// The reader goes through everything and keeps the end, in a buffer
    /// that never grows past its first allocation (SR-27).
    #[tokio::test]
    async fn a_flooded_stream_is_read_through_and_only_its_end_kept() {
        let flood = tokio::io::repeat(b'x').take(16 * MIB);
        let end = std::io::Cursor::new(b"Traceback: the end".to_vec());
        let tail = read_tail(flood.chain(end), STREAM_TAIL_BYTES).await;
        assert!(tail.dropped);
        assert_eq!(tail.bytes.len(), STREAM_TAIL_BYTES);
        assert!(tail.bytes.ends_with(b"Traceback: the end"));
        assert!(tail.bytes.capacity() <= STREAM_TAIL_BYTES * 2 + READ_CHUNK);

        let short = read_tail(std::io::Cursor::new(b"ok\n".to_vec()), STREAM_TAIL_BYTES).await;
        assert!(!short.dropped);
        assert_eq!(short.bytes, b"ok\n");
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
        assert_ne!(second.run_id, other.run_id);

        drop((second, other));
        let _ = gate.acquire(1003, short).await.expect("room again");
        // Users with nothing running leave nothing behind.
        assert_eq!(gate.users.lock().unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn collection_never_follows_links_out_of_the_work_directory() {
        let root = std::env::temp_dir().join(format!("sandbox-collect-{}", uuid::Uuid::new_v4()));
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let host_secret = root.join("secret.env");
        std::fs::write(&host_secret, b"API_KEY=secret").unwrap();

        std::os::unix::fs::symlink(&host_secret, work.join("out.txt")).unwrap();
        std::os::unix::fs::symlink("/etc/hostname", work.join("abs.txt")).unwrap();
        let fifo = std::ffi::CString::new(work.join("pipe.txt").to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        std::fs::write(work.join("chart.png"), b"png-bytes").unwrap();
        std::fs::write(work.join("huge.bin"), vec![0u8; 64]).unwrap();

        let mut limits = crate::FixedDeployment::default().sandbox().limits;
        limits.max_output_bytes = 32;
        let (outputs, dropped) = collect_outputs(&work, &[], &limits);
        let names: Vec<_> = outputs.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, vec!["chart.png"]);
        assert!(outputs.iter().all(|o| !o.bytes.starts_with(b"API_KEY")));
        // huge.bin is over the byte budget; the links and the FIFO are not
        // regular files and are not even candidates.
        assert_eq!(dropped, 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Another local user can neither list the run directory nor reach the
    /// inputs in it; the container gets the workspace through its own bind
    /// (SR-70). The workspace is a sized tmpfs of the container's, and
    /// without one there is no run (SR-27).
    #[cfg(unix)]
    #[test]
    fn the_run_directory_is_closed_and_its_workspace_sized() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        let base = std::env::temp_dir().join(format!("sandbox-parent-{}", Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();
        let root = base.join(format!("{RUN_PREFIX}t"));

        let inputs = vec![SandboxInput {
            name: "売上.csv".to_string(),
            bytes: vec![b'1'; 3 * MIB as usize],
        }];
        let prepared = prepare_workspace(&base, "t", "print(1)", &inputs, 2 * MIB);
        if !can_mount() {
            assert!(prepared.is_err(), "a workspace without its size cap");
            assert!(!root.exists());
            std::fs::remove_dir_all(&base).unwrap();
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

        // The allowance is on top of the inputs, and that is all there is:
        // the size holds for root too.
        std::fs::write(workspace.dir.join("a.bin"), vec![0u8; MIB as usize]).expect("within");
        let full = std::fs::write(workspace.dir.join("b.bin"), vec![0u8; 2 * MIB as usize])
            .expect_err("past the allowance");
        assert_eq!(full.raw_os_error(), Some(libc::ENOSPC));
        let _ = std::fs::remove_file(workspace.dir.join("b.bin"));
        let mut made = 0;
        while std::fs::write(workspace.dir.join(format!("f{made}")), b"").is_ok() {
            made += 1;
            assert!(made <= WORKSPACE_FILES, "no cap on the number of files");
        }

        // A name that is already there is not taken over.
        assert!(prepare_workspace(&base, "t", "print(1)", &[], MIB).is_err());

        drop(workspace);
        assert!(!root.exists(), "the run directory goes with the run");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// The backend's unit runs with `UMask=0077` (SR-16). The code and the
    /// inputs must still be readable by the container's uid, and what the
    /// run leaves must still come back. Checked in a copy of the test binary
    /// started with that umask: the umask belongs to the whole process, and
    /// the other tests here run side by side.
    #[cfg(unix)]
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
        let report = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.status.success(), "{report}");
        assert!(report.contains("1 passed"), "the copy did not run the test: {report}");
    }

    #[tokio::test]
    #[ignore = "run by the_sandbox_reads_its_files_under_a_closed_umask, in a copy with umask 0077"]
    async fn under_a_closed_umask() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: umask only swaps the mask; it is put back at once.
        let umask = unsafe { libc::umask(0o077) };
        // SAFETY: as above.
        unsafe { libc::umask(umask) };
        if umask != 0o077 || !can_mount() {
            // Not the copy, or no workspace without root (the test above
            // checks the refusal).
            return;
        }
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        let inputs = vec![SandboxInput {
            name: "in.csv".to_string(),
            bytes: b"a,b\n1,2\n".to_vec(),
        }];

        let base = std::env::temp_dir().join(format!("sandbox-umask-{}", Uuid::new_v4()));
        std::fs::create_dir(&base).unwrap();
        let workspace = prepare_workspace(&base, "u", "print(1)", &inputs, MIB).expect("workspace");
        assert_eq!(mode(&workspace.dir.join(ENTRYPOINT)), 0o644);
        assert_eq!(mode(&workspace.dir.join("in.csv")), 0o644);
        assert_eq!(mode(&base.join(format!("{RUN_PREFIX}u"))), 0o700);
        drop(workspace);
        std::fs::remove_dir_all(&base).unwrap();

        let limits = crate::FixedDeployment::default().sandbox().limits;
        if skipped(&limits).await {
            return;
        }
        // The run closes its own output to its uid: collection, as root,
        // does not depend on the mode.
        let code = r#"
import os
print(open('in.csv').read().strip())
open('out.txt', 'w').write('done')
os.chmod('out.txt', 0o600)
"#;
        let run = run_python(code, &inputs, &limits, slot().await).await.expect("run");
        assert!(run.succeeded(), "stderr: {}", run.stderr);
        assert!(run.stdout.contains("a,b"), "stdout: {}", run.stdout);
        let outputs: Vec<_> = run.outputs.iter().map(|o| (o.name.as_str(), o.bytes.as_slice())).collect();
        assert_eq!(outputs, vec![("out.txt", b"done".as_slice())]);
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
