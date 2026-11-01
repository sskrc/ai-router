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
