//! The events a turn's loop makes, as serde types that go to JSON as they are
//! (ai-types-turn-events-2026-11-01.md). An app's screen reads them as they
//! come (an app's chat), and AI-Router carries them over its stream under
//! the names of its plan (`router/src/turns/events.rs`). The TypeScript types
//! are made from these by the router's test (`ts` feature), so the screen, the
//! SDK and the loop say the same.
//!
//! A tool's result (`tool_result`, `tool_error`) is `ToolResult`, which has its
//! own `type`; every other event is a [`LoopEvent`]. The closing events
//! (`metadata`, `done`) are the caller's to send, once the turn is over.

use super::*;
use ai_contract::call::ContextUsage;

/// An event of the loop, but a tool's result (`ToolResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LoopEvent {
    /// A piece of the answer that stands (an error told as the answer, the
    /// limit reached).
    Token { content: String },
    /// A piece of a step's text as it streams. The step's `assistant_text` can
    /// still take it back (ai-chat-answer-streaming-2026-09-28.md).
    DraftToken {
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<usize>,
    },
    /// A piece of the model's reasoning.
    Thinking {
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<usize>,
    },
    /// A file the model is writing: which, how many lines so far, never the text.
    ToolDraft {
        /// The call's slot in the reply.
        index: u64,
        tool: String,
        lines: usize,
        bytes: usize,
        /// The file, once its name has been read in full.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<usize>,
    },
    /// A call begins.
    ToolStart {
        tool: String,
        /// The name the screen shows.
        label: String,
        /// The arguments, shortened for the card.
        detail: String,
        call_id: String,
        step: usize,
        /// A sub-agent's call carries the sub-agent's id and name
        /// (`tag_agent`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_label: Option<String>,
    },
    /// Step `step`'s `draft_token`s were not the answer: they leave it, and
    /// this text (unless blank) joins the trace. `discarded` names the
    /// reprompt that threw a finished-looking reply away.
    AssistantText {
        content: String,
        step: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        discarded: Option<String>,
    },
    /// How full the model's window is for step `step`: the gauge replaces its
    /// reading with this. `estimated`: guessed before the step, until the
    /// server says.
    Context {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<usize>,
        prompt_tokens: u64,
        completion_tokens: u64,
        /// None: no ring is drawn, rather than a guessed one.
        #[cfg_attr(feature = "ts", ts(optional = false))]
        context_length: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        estimated: Option<bool>,
    },
    /// The turn's list of things to do, as it stands.
    Todo {
        /// `id`, `content`, `status` (`pending`, `in_progress`, `completed`,
        /// `cancelled`) and `priority` (`high`, `medium`, `low`) of each.
        #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
        items: Vec<Value>,
        step: usize,
        call_id: String,
    },
    /// What the turn waits on before its first word, or while a tool runs.
    Status {
        /// `slot_wait`, `inference`, `model_loading`, `model_downloading`,
        /// `transcribing`.
        stage: String,
        /// `slot_wait`: how many calls are ahead.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ahead: Option<usize>,
        /// `model_downloading`: the pulled blob's bytes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        completed: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// A `task` sub-agent starts. Its tool events come tagged with `agent_id`.
    SubagentStart {
        agent_id: String,
        description: String,
        agent: String,
        model_id: String,
        model_label: String,
        group: String,
        step: usize,
        call_id: String,
    },
    SubagentDone {
        agent_id: String,
        description: String,
        agent: String,
        model_id: String,
        model_label: String,
        report: String,
        steps: usize,
        tool_calls: usize,
        #[cfg_attr(feature = "ts", ts(optional = false))]
        error: Option<String>,
        /// It stopped on a card the user has to answer.
        pending: bool,
        duration_ms: u64,
        step: usize,
        call_id: String,
    },
    /// A long tool (a transcription) says what it is waiting on: the running
    /// card shows the latest line.
    ToolProgress { call_id: String, message: String },
    /// The app has stored this turn's rows (or named the conversation): the
    /// numbers editing a message needs, and the title it was given. Not made
    /// by the loop: an app that keeps conversations says it; AI-Router, which
    /// keeps none, does not.
    Session {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user_seq: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        assistant_seq: Option<i64>,
        /// The row that answers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// What a camera frame showed, under the marker's id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        camera: Option<CameraWords>,
    },
    /// The turn's closing event: what the answer cites and shows, and how full
    /// the context is.
    Metadata {
        phase: String,
        #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
        sources: Vec<Value>,
        #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
        presented_files: Vec<Value>,
        #[cfg_attr(feature = "ts", ts(optional = false))]
        context_usage: Option<UsageReading>,
    },
    /// The end of the stream. The reader takes it as the end and does not pass it on.
    Done,
}

/// The MIME type of the marker a shared camera frame leaves in a
/// conversation's row in place of the picture. The frontend says the same
/// (`cameraCapture.ts`).
pub const CAMERA_FRAME_MIME: &str = "application/x-camera-frame";

/// The words a camera frame showed, under the id of its marker in the
/// conversation (`Session::camera`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CameraWords {
    pub id: String,
    pub words: String,
}

/// What one step read, as the gauge shows it (`ContextUsage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct UsageReading {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    #[cfg_attr(feature = "ts", ts(optional = false))]
    pub context_length: Option<u64>,
}

impl From<ContextUsage> for UsageReading {
    fn from(usage: ContextUsage) -> Self {
        Self { prompt_tokens: usage.prompt_tokens, completion_tokens: usage.completion_tokens, context_length: usage.context_length }
    }
}

impl LoopEvent {
    /// The event as it goes on the stream.
    pub fn into_value(self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }

    /// The window's gauge, from what a step read.
    pub fn context(step: Option<usize>, usage: ContextUsage, estimated: bool) -> Self {
        Self::Context {
            step,
            prompt_tokens: usage.prompt_tokens,
            completion_tokens: usage.completion_tokens,
            context_length: usage.context_length,
            estimated: estimated.then_some(true),
        }
    }

    /// Only a stage: the others of a status are for the stage that has them.
    pub fn stage(stage: &str) -> Self {
        Self::Status { stage: stage.to_string(), ahead: None, completed: None, total: None, detail: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The events go to JSON with the names and the fields the screens read:
    /// what is left out is left out, and what is `null` is `null`.
    #[test]
    fn the_events_are_the_json_the_screens_read() {
        assert_eq!(LoopEvent::DraftToken { content: "a".into(), step: Some(2) }.into_value(), json!({"type": "draft_token", "content": "a", "step": 2}));
        assert_eq!(LoopEvent::Thinking { content: "t".into(), step: None }.into_value(), json!({"type": "thinking", "content": "t"}));
        assert_eq!(LoopEvent::Done.into_value(), json!({"type": "done"}));
        let usage = ContextUsage { prompt_tokens: 10, completion_tokens: 2, context_length: None };
        assert_eq!(
            LoopEvent::context(Some(1), usage, false).into_value(),
            json!({"type": "context", "step": 1, "prompt_tokens": 10, "completion_tokens": 2, "context_length": null}),
            "no window is `null`, and `estimated` is only said when it is so"
        );
        assert_eq!(LoopEvent::context(None, usage, true).into_value()["estimated"], true);
        assert_eq!(LoopEvent::stage("inference").into_value(), json!({"type": "status", "stage": "inference"}));
        let done = LoopEvent::SubagentDone {
            agent_id: "task-1".into(),
            description: "d".into(),
            agent: "explore".into(),
            model_id: "m".into(),
            model_label: "M".into(),
            report: "r".into(),
            steps: 1,
            tool_calls: 2,
            error: None,
            pending: false,
            duration_ms: 5,
            step: 1,
            call_id: "c".into(),
        }
        .into_value();
        assert!(done["error"].is_null() && done.as_object().unwrap().contains_key("error"), "{done}");
        let read: LoopEvent = serde_json::from_value(done).unwrap();
        assert!(matches!(read, LoopEvent::SubagentDone { tool_calls: 2, .. }));
    }
}
