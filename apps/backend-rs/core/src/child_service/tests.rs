use super::*;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use tokio::process::Command;

/// SC-16: the listener on a port is this process's own socket or
/// another's; a port nobody listens on is no one's.
#[test]
fn a_listener_is_known_by_the_process_that_holds_it() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(listener_belongs_to(std::process::id(), port));
    let mut other = std::process::Command::new("sleep").arg("5").spawn().unwrap();
    assert!(!listener_belongs_to(other.id(), port), "a process that does not hold it");
    let _ = other.kill();
    let _ = other.wait();
    drop(listener);
    assert!(!listener_belongs_to(std::process::id(), port), "nobody listens any more");
}

#[test]
fn a_free_port_is_one_nobody_listens_on() {
    let port = pick_free_port().expect("a port");
    assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok(), "it is free when it is handed over");
}

/// Killing is waiting for the end: the process is gone when it returns.
#[tokio::test]
async fn a_killed_child_is_gone_when_the_kill_returns() {
    let mut child = Command::new("sleep").arg("30").kill_on_drop(true).spawn().unwrap();
    let pid = child.id().unwrap() as libc::pid_t;
    kill_and_reap(&mut child).await;
    // SAFETY: signal 0 only asks whether the process exists.
    assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "the child is gone, not a zombie");
}

/// A child that ends during its start is not waited for to the end of the
/// attempts; a socket that answers but is not the child's is not trusted.
#[tokio::test]
async fn a_child_is_ready_only_by_its_own_answer() {
    let client = reqwest::Client::new();
    let wait = ReadyWait { program: "test-server", candidate: "test", attempts: 40, poll: Duration::from_millis(25), deadline: Instant::now() + Duration::from_secs(60), cancelled: None };

    // Something else listens and answers 200: the child does not hold that socket.
    let app = axum::Router::new().route("/", axum::routing::get(|| async { "ok" }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut child = Command::new("sleep").arg("30").kill_on_drop(true).spawn().unwrap();
    assert!(!wait_until_ready(&mut child, &client, &format!("http://127.0.0.1:{port}/"), port, &wait).await, "another process answered");
    kill_and_reap(&mut child).await;

    // The child ends at once.
    let mut child = Command::new("true").kill_on_drop(true).spawn().unwrap();
    let started = Instant::now();
    assert!(!wait_until_ready(&mut child, &client, "http://127.0.0.1:1/", 1, &ReadyWait { attempts: 400, poll: Duration::from_millis(50), ..wait }).await);
    assert!(started.elapsed() < Duration::from_secs(5), "it was given up when it ended, not after 20 s");
}

#[test]
fn the_idle_clock_is_due_after_the_timeout_and_a_use_moves_it() {
    let start = Instant::now();
    let clock = IdleClock::new(start);
    let timeout = Some(Duration::from_secs(600));
    assert!(!clock.is_due(timeout, start + Duration::from_secs(599)));
    assert!(clock.is_due(timeout, start + Duration::from_secs(600)));
    clock.touch(start + Duration::from_secs(500));
    assert!(!clock.is_due(timeout, start + Duration::from_secs(1000)), "a use started the wait again");
    assert!(clock.is_due(timeout, start + Duration::from_secs(1100)));
    assert!(!clock.is_due(None, start + Duration::from_secs(1_000_000)), "no timeout, no unloading");
    assert_eq!(clock.idle_for(start), Duration::ZERO, "a time before the last use is no idleness");
}

#[test]
fn the_resident_mirror_forgets_the_child_when_it_is_unloaded() {
    let resident = Resident::new(false);
    assert!(!resident.is_loaded());
    resident.mark_session(Some(4242));
    assert!(resident.is_loaded());
    resident.mark_session(None);
    assert!(!resident.is_loaded());
    resident.mark_loaded(true);
    assert!(resident.is_loaded());
    resident.mark_loaded(false);
    assert!(!resident.is_loaded());
}

/// A child's stderr that nobody reads would fill its pipe and block it in its
/// next line (the child here writes a megabyte, then says what it died of):
/// it ends, and the end of what it said is kept.
#[tokio::test]
async fn a_child_that_talks_much_to_stderr_is_not_blocked() {
    let mut command = Command::new("sh");
    command.args(["-c", "head -c 1000000 /dev/zero | tr '\\0' 'x' >&2; printf '\\nthe error' >&2"]).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = command.spawn().unwrap();
    let tail = StderrTail::attach(&mut child).expect("stderr was piped");
    let status = tokio::time::timeout(Duration::from_secs(20), child.wait()).await.expect("a child blocked on its stderr never ends").unwrap();
    assert!(status.success());
    // The reader ends with the pipe; give it its last chunk.
    for _ in 0..100 {
        if tail.last_text(9) == "the error" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(tail.last_text(9), "the error");
    assert!(tail.kept.lock().len() <= 2 * crate::process::STDERR_TAIL, "what is kept is a tail, not the whole");
}

/// A child that takes the connection and does not answer is not waited for
/// through all the looks (each may take its timeout): the deadline ends the
/// wait; so does a cancel.
#[tokio::test]
async fn a_child_that_never_answers_is_given_up_at_the_deadline_or_when_cancelled() {
    let client = reqwest::Client::new();
    // A socket that accepts and says nothing.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    let _holder = std::thread::spawn(move || {
        let mut held = Vec::new();
        while let Ok((stream, _)) = silent.accept() {
            held.push(stream);
        }
    });
    let url = format!("http://127.0.0.1:{port}/");
    let wait = ReadyWait { program: "test-server", candidate: "test", attempts: 100_000, poll: Duration::from_millis(20), deadline: Instant::now() + Duration::from_millis(600), cancelled: None };
    let mut child = Command::new("sleep").arg("30").kill_on_drop(true).spawn().unwrap();
    let began = Instant::now();
    let outcome = tokio::time::timeout(Duration::from_secs(30), wait_until_ready(&mut child, &client, &url, port, &wait)).await.expect("the wait went on through its looks");
    assert!(!outcome);
    assert!(began.elapsed() < Duration::from_secs(6), "{:?}: it waited through its looks", began.elapsed());

    let cancelled = AtomicBool::new(true);
    let wait = ReadyWait { deadline: Instant::now() + Duration::from_secs(600), cancelled: Some(&cancelled), ..wait };
    let began = Instant::now();
    assert!(!wait_until_ready(&mut child, &client, &url, port, &wait).await);
    assert!(began.elapsed() < Duration::from_secs(1), "a cancel is seen at the next look");
    kill_and_reap(&mut child).await;
}

/// A process the driver listed anew is taken for the child's only if it can
/// be: the child or what descends from it. Another visible process is not; a
/// number that is not a process here (the driver's number for one of another
/// namespace) cannot be checked and is taken.
#[tokio::test]
async fn a_new_process_of_the_driver_is_taken_only_if_it_descends_from_the_child() {
    let mut child = Command::new("sh").args(["-c", "sleep 30 & wait"]).kill_on_drop(true).spawn().unwrap();
    let child_pid = child.id().unwrap();
    // The grandchild is there once the shell has started it.
    let mut grandchild = None;
    for _ in 0..100 {
        grandchild = std::fs::read_to_string(format!("/proc/{child_pid}/task/{child_pid}/children")).ok().and_then(|text| text.split_whitespace().next().and_then(|pid| pid.parse::<u32>().ok()));
        if grandchild.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let grandchild = grandchild.expect("the shell's child");
    let mut other = Command::new("sleep").arg("30").kill_on_drop(true).spawn().unwrap();
    let other_pid = other.id().unwrap();

    assert_eq!(adopt_device_pid(Some(child_pid), Some(child_pid)), Some(child_pid), "the child itself");
    assert_eq!(adopt_device_pid(Some(grandchild), Some(child_pid)), Some(grandchild), "what the child started");
    assert_eq!(adopt_device_pid(Some(other_pid), Some(child_pid)), None, "another process of this machine began to use the device");
    assert_eq!(adopt_device_pid(Some(4_000_000), Some(child_pid)), Some(4_000_000), "not a process here: another namespace's number");
    assert_eq!(adopt_device_pid(None, Some(child_pid)), None);
    assert_eq!(adopt_device_pid(Some(child_pid), None), None);
    assert_eq!(descends_from(std::process::id(), child_pid), Some(false), "the parent is not the child's descendant");
    kill_and_reap(&mut child).await;
    kill_and_reap(&mut other).await;
}
