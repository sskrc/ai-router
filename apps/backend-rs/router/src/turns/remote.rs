//! The caller's tools: the app that called the turn does the work, and the
//! router asks it over the stream the caller opened (ai-router-2026-11-01.md
//! section 7). The router never connects to the caller: a call goes out as
//! the event `host_tool_call`, and the caller answers by a POST of its own
//! (`/v1/turns/{id}/host-results`), which reaches the call that waits here.

use super::live::LiveTurn;
use ai_harness::{HostToolCall, HostToolOutcome, HostToolSpec, HostTools};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;

/// The one id the caller's tools go by. The cards of its tools carry it in
/// their approval keys (`host:app:<key>`), which a caller keeps for "always
/// allow", so it does not change.
pub const CALLER: &str = "app";

pub struct RemoteHost {
    specs: Vec<HostToolSpec>,
    turn: Arc<LiveTurn>,
    /// The turn's events: a call goes out in its order among them.
    events: mpsc::Sender<Value>,
}

impl RemoteHost {
    pub fn new(specs: Vec<HostToolSpec>, turn: Arc<LiveTurn>, events: mpsc::Sender<Value>) -> Self {
        Self { specs, turn, events }
    }
}

#[async_trait::async_trait]
impl HostTools for RemoteHost {
    fn id(&self) -> &str {
        CALLER
    }

    fn tools(&self) -> Vec<HostToolSpec> {
        self.specs.clone()
    }

    async fn call(&self, call: HostToolCall) -> HostToolOutcome {
        // Waiting before the call goes out, so an answer that comes at once
        // finds it.
        let answer = self.turn.await_answer(&call.call_id);
        let event = json!({
            "type": "host_tool_call",
            "call_id": call.call_id,
            "name": call.name,
            "arguments": call.arguments,
            "phase": call.phase,
            "operation_ref": call.operation_ref,
        });
        if self.events.send(event).await.is_err() {
            return HostToolOutcome::failed("the turn is over", false);
        }
        // How long to wait is the loop's (`HostToolSet::timeout`): this future
        // is dropped when it runs out, or when the turn is stopped, and the
        // call is then no longer waited for.
        let _forget = Forget { turn: &self.turn, call_id: &call.call_id };
        match answer.await {
            Ok(outcome) => outcome,
            Err(_) => HostToolOutcome::failed("the caller did not answer", false),
        }
    }
}

/// Takes the call out of what the turn waits for when its wait is over,
/// however it ended.
struct Forget<'a> {
    turn: &'a LiveTurn,
    call_id: &'a str,
}

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        self.turn.forget(self.call_id);
    }
}
