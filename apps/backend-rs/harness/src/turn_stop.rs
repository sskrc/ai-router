//! How a turn is stopped: the flag the user stops it with, and the look at
//! whether the session it was started from still holds. A task-local, so that
//! what a turn runs (the steps, the tools, the runs of cards) reads it without
//! being handed it.

use super::*;

/// Whether the session a turn was started from is still one.
pub type SessionAlive = Arc<dyn Fn() -> bool + Send + Sync>;

/// What a running turn is held to: the flag the user stops it with (PA-194),
/// and, when it was started from a session, a look at whether that session
/// still holds (SD-42).
pub struct TurnControl {
    pub stop: tokio_util::sync::CancellationToken,
    pub session_alive: Option<SessionAlive>,
}

tokio::task_local! {
    /// The control of the turn this task runs.
    static TURN_STOP: TurnControl;
}

/// Runs `turn` where [`turn_stopped`] and [`until_turn_stopped`] see `stop`
/// (a turn with no session to look at; the tests' turns).
#[cfg(any(test, feature = "test-support"))]
pub async fn run_turn_stoppable<F: std::future::Future>(
    stop: tokio_util::sync::CancellationToken,
    turn: F,
) -> F::Output {
    run_turn_bound(stop, None, turn).await
}

/// [`run_turn_stoppable`] for a turn started from a session: the turn counts
/// as stopped as soon as `session_alive` says the session is over, which is
/// looked at before every step and every tool.
pub async fn run_turn_bound<F: std::future::Future>(
    stop: tokio_util::sync::CancellationToken,
    session_alive: Option<SessionAlive>,
    turn: F,
) -> F::Output {
    TURN_STOP.scope(TurnControl { stop, session_alive }, turn).await
}

/// Whether the user stopped the turn this task runs, or the session it was
/// started from ended.
pub fn turn_stopped() -> bool {
    TURN_STOP
        .try_with(|control| {
            if control.stop.is_cancelled() {
                return true;
            }
            if control.session_alive.as_ref().is_some_and(|alive| !alive()) {
                control.stop.cancel();
                return true;
            }
            false
        })
        .unwrap_or(false)
}

/// Resolves when the user stops the turn this task runs (never, outside a
/// turn).
pub async fn until_turn_stopped() {
    match TURN_STOP.try_with(|control| control.stop.clone()) {
        Ok(stop) => stop.cancelled().await,
        Err(_) => std::future::pending().await,
    }
}

/// What a call that was running when it was stopped reports.
pub fn stopped_error() -> ToolError {
    ToolError::final_error(STOPPED_TOOL_ERROR)
}

/// `work`, unless the turn this task runs is stopped first (or was already):
/// then `work` is dropped where it stands, which kills the programs it
/// started (their process groups) and removes its scratch, and the call is
/// [`stopped_error`]. The stop is also the end of the session the turn was
/// started from (`bind_turn_to_session` cancels it), so a card's run does not
/// outlive its session either (security-review-fixes-2026-10-12.md SE-31).
///
/// For work that only waits on a program or a server. A change of the
/// user's files is not put here: dropped half way, it would be left half
/// made (chat-stop-and-follow-2026-10-30.md CS1).
pub async fn unless_turn_stopped<T>(
    work: impl std::future::Future<Output = Result<T, ToolError>>,
) -> Result<T, ToolError> {
    if turn_stopped() {
        return Err(stopped_error());
    }
    tokio::select! {
        biased;
        _ = until_turn_stopped() => Err(stopped_error()),
        outcome = work => match outcome {
            // A failure that comes after the stop is the stop's: what it did
            // (a child's loop that ended at it).
            Err(_) if turn_stopped() => Err(stopped_error()),
            outcome => outcome,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pid_alive(pid: i32) -> bool {
        // A zombie is gone for this purpose: its program has been killed.
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map(|stat| !stat.rsplit(") ").next().unwrap_or("").starts_with('Z'))
            .unwrap_or(false)
    }

    /// CS1: a program that never ends by itself is killed, with its group, by
    /// the stop of the turn, and the call says it was stopped.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stop_kills_the_program_a_call_waits_on() {
        let dir = std::env::temp_dir().join(format!("chat-stop-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pid_file = dir.join("pid");
        let child_file = dir.join("child");
        let stop = tokio_util::sync::CancellationToken::new();
        let script = format!("echo $$ > {}; sleep 300 & echo $! > {}; wait", pid_file.display(), child_file.display());
        let work = run_turn_stoppable(stop.clone(), async move {
            unless_turn_stopped(async {
                let mut command = tokio::process::Command::new("sh");
                command.args(["-c", &script]);
                ai_router_core::process::run_capped(command, std::time::Duration::from_secs(300), 1024)
                    .await
                    .map(|_| ())
                    .map_err(|error| ToolError::from(error.to_string()))
            })
            .await
        });
        let task = tokio::spawn(work);
        let read_pid = |file: &std::path::Path| {
            std::fs::read_to_string(file).ok().and_then(|text| text.trim().parse::<i32>().ok())
        };
        let (mut leader, mut grandchild) = (None, None);
        for _ in 0..100 {
            (leader, grandchild) = (read_pid(&pid_file), read_pid(&child_file));
            if leader.is_some() && grandchild.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let (leader, grandchild) = (leader.expect("the program started"), grandchild.expect("and its child"));
        assert!(pid_alive(leader) && pid_alive(grandchild));
        stop.cancel();
        let outcome = tokio::time::timeout(std::time::Duration::from_secs(5), task)
            .await
            .expect("the call ended at the stop")
            .unwrap();
        assert_eq!(outcome.unwrap_err().message, crate::turn_stop::stopped_error().message);
        for _ in 0..100 {
            if !pid_alive(leader) && !pid_alive(grandchild) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(!pid_alive(leader), "the program was killed");
        assert!(!pid_alive(grandchild), "and what it started");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// CS1: a call that comes after the stop does not start.
    #[tokio::test]
    async fn a_call_after_the_stop_does_not_start() {
        let stop = tokio_util::sync::CancellationToken::new();
        stop.cancel();
        let started = std::sync::atomic::AtomicBool::new(false);
        let outcome = run_turn_stoppable(stop, unless_turn_stopped(async {
            started.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }))
        .await;
        assert!(outcome.is_err() && !started.load(std::sync::atomic::Ordering::SeqCst));
        // Outside a turn nothing is stopped.
        assert!(unless_turn_stopped(async { Ok(1) }).await.is_ok());
    }

    /// SD-42: a turn started from a session is stopped the moment the session
    /// is not one any more, even if nobody called stop.
    #[tokio::test]
    async fn a_turn_stops_when_its_session_ends() {
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let session_alive: SessionAlive = {
            let alive = alive.clone();
            Arc::new(move || alive.load(std::sync::atomic::Ordering::SeqCst))
        };
        let stop = tokio_util::sync::CancellationToken::new();
        run_turn_bound(stop.clone(), Some(session_alive), async {
            assert!(!turn_stopped(), "the session holds");
            alive.store(false, std::sync::atomic::Ordering::SeqCst);
            assert!(turn_stopped(), "the session ended: the next step is not taken");
            tokio::time::timeout(std::time::Duration::from_secs(1), until_turn_stopped())
                .await
                .expect("a tool that is running is let go of");
        })
        .await;
        assert!(stop.is_cancelled());
        // No session to look at: only the stop flag counts.
        let plain = tokio_util::sync::CancellationToken::new();
        assert!(!run_turn_bound(plain, None, async { turn_stopped() }).await);
    }
}
