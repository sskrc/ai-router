//! The extensions of AI-Router's compatible API (`POST /v1/messages`,
//! `POST /v1/chat/completions`) and the class of every call: what a caller that
//! relays many users' conversations through one token adds to a request, what
//! the answer says back, and the wait it is told of (`docs/ai-router.md`,
//! "拡張の見出し"; chat-product-split-r-2026-11-07.md). The spellings are here,
//! once. A chat server sends its messages through its own wire (`llm-wire`,
//! which names none of them: chat-product-split-l2a-2026-11-08.md) and takes
//! the headers, and the reading of what comes back, from here.

use ai_contract::lease::LeaseClass;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;

/// The class a call is served in ([`class_name`]). None: the token's default.
pub const PRIORITY: &str = "x-ai-priority";
/// The window a `batch` call works under (`windows`).
pub const WINDOW: &str = "x-ai-window";
/// Who a request is for, among the users one token relays. ASCII only: a name
/// in any script goes in the body (Anthropic's `metadata.user_id`, OpenAI's
/// `user`), which AI-Router reads as the same name.
pub const END_USER: &str = "x-ai-end-user";
/// `1`: a streamed request is told of its wait for a slot ([`WAIT_EVENT`]).
pub const WAIT_EVENTS: &str = "x-ai-wait-events";
/// The answer's: the row that answered. Said of a row of a service other than
/// an LLM (a bundle of LLM rows is one model, and does not tell its row).
pub const ROW: &str = "x-ai-row";
/// The answer's: the class it was served in.
pub const CLASS: &str = "x-ai-class";
/// The answer's: the fields of the request that were read and left out, named
/// as a comma-separated list.
pub const IGNORED: &str = "x-ai-ignored";
/// The event (Anthropic's form) and the comment (OpenAI's) that tells a wait,
/// before the answer's first piece ([`Wait`]).
pub const WAIT_EVENT: &str = "ai_router_wait";
/// The event (Anthropic's form) that tells how far the model has written a
/// call of a tool the request marked `eager_input_streaming`, while the
/// router still holds the call ([`Draft`], tool-draft-events-2026-12-21.md).
pub const TOOL_DRAFT_EVENT: &str = "ai_router_tool_draft";

/// A class as [`PRIORITY`] and a job's `priority` take it.
pub fn class_name(class: LeaseClass) -> &'static str {
    match class {
        LeaseClass::Interactive => "interactive",
        LeaseClass::UserJob => "user_job",
        LeaseClass::Batch => "batch",
    }
}

/// A class as a caller spells it: [`class_name`]'s names, in any case, with
/// `-` for `_` (`user-job`). None for any other text.
pub fn class_of(text: &str) -> Option<LeaseClass> {
    match text.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "interactive" => Some(LeaseClass::Interactive),
        "user_job" => Some(LeaseClass::UserJob),
        "batch" => Some(LeaseClass::Batch),
        _ => None,
    }
}

/// What a call to the compatible API asks of the extensions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extensions {
    /// [`PRIORITY`].
    pub class: Option<LeaseClass>,
    /// [`WAIT_EVENTS`]: a streamed request is told of its wait.
    pub wait_events: bool,
}

impl Extensions {
    /// The headers that ask it. Which row of a bundle takes a call is not asked
    /// for: a bundle is one model, and AI-Router keeps a conversation on its row
    /// itself (`docs/ai-router.md`, "拡張の見出し").
    pub fn headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(class) = self.class {
            headers.insert(HeaderName::from_static(PRIORITY), HeaderValue::from_static(class_name(class)));
        }
        if self.wait_events {
            headers.insert(HeaderName::from_static(WAIT_EVENTS), HeaderValue::from_static("1"));
        }
        headers
    }
}

/// The row that answered ([`ROW`]), when the answer says.
pub fn answered_row(headers: &HeaderMap) -> Option<String> {
    headers.get(ROW).and_then(|value| value.to_str().ok()).map(str::trim).filter(|row| !row.is_empty()).map(str::to_string)
}

/// What a call waits for ([`Wait::stage`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WaitStage {
    /// A slot of the row (the model's server takes so many calls at once).
    #[default]
    Slot,
    /// The GPU group's turn: another model is in use on the device, or others are ahead for it.
    Queue,
    /// The model is being loaded (what was in its way is unloaded first).
    Loading,
}

impl WaitStage {
    pub fn as_str(self) -> &'static str {
        match self {
            WaitStage::Slot => "slot",
            WaitStage::Queue => "queue",
            WaitStage::Loading => "loading",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "slot" => Some(WaitStage::Slot),
            "queue" => Some(WaitStage::Queue),
            "loading" => Some(WaitStage::Loading),
            _ => None,
        }
    }
}

/// A wait that AI-Router tells of ([`WAIT_EVENT`]): a slot, the GPU's turn, the model's loading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait {
    /// What the call waits for.
    pub stage: WaitStage,
    /// How many calls go first (`0`: this one is next); 0 for a stage that says none (`loading`).
    pub ahead: u64,
    /// The wait of this stage is over.
    pub done: bool,
}

impl Wait {
    /// The wait an event of the stream tells of (its JSON:
    /// `{"type": "ai_router_wait", "stage": "queue", "ahead": 2, "done": false}`; an event with no `stage` is
    /// the slot's); none for any other event.
    pub fn of(event: &Value) -> Option<Self> {
        (event.get("type").and_then(Value::as_str) == Some(WAIT_EVENT)).then(|| Self {
            stage: event.get("stage").and_then(Value::as_str).and_then(WaitStage::parse).unwrap_or_default(),
            ahead: event.get("ahead").and_then(Value::as_u64).unwrap_or(0),
            done: event.get("done").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// A call the model is still writing ([`TOOL_DRAFT_EVENT`]): which tool,
/// the file it names once that is read whole, and the newlines and bytes of
/// its arguments so far. The arguments themselves are not told: the call
/// comes whole, as ever, when its step ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The call's place among the step's calls, as the row numbered it.
    pub index: u64,
    pub tool: String,
    /// The value of the call's `target`, `path` or `file`.
    pub target: Option<String>,
    pub lines: u64,
    pub bytes: u64,
}

impl Draft {
    /// The event's JSON:
    /// `{"type": "ai_router_tool_draft", "index": 0, "tool": "write_file", "target": "/a.md", "lines": 12, "bytes": 340}`.
    pub fn data(&self) -> Value {
        let mut data = serde_json::json!({"type": TOOL_DRAFT_EVENT, "index": self.index, "tool": self.tool, "lines": self.lines, "bytes": self.bytes});
        if let Some(target) = &self.target {
            data["target"] = serde_json::json!(target);
        }
        data
    }

    /// The draft an event of the stream tells of; none for any other event,
    /// or one with no tool.
    pub fn of(event: &Value) -> Option<Self> {
        if event.get("type").and_then(Value::as_str) != Some(TOOL_DRAFT_EVENT) {
            return None;
        }
        let tool = event.get("tool").and_then(Value::as_str).filter(|tool| !tool.is_empty())?;
        Some(Self {
            index: event.get("index").and_then(Value::as_u64).unwrap_or(0),
            tool: tool.to_string(),
            target: event.get("target").and_then(Value::as_str).filter(|target| !target.is_empty()).map(str::to_string),
            lines: event.get("lines").and_then(Value::as_u64).unwrap_or(0),
            bytes: event.get("bytes").and_then(Value::as_u64).unwrap_or(0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_call_asks_for_its_class_and_its_waits() {
        let asked = Extensions { class: Some(LeaseClass::UserJob), wait_events: true }.headers();
        assert_eq!((&asked[PRIORITY], &asked[WAIT_EVENTS]), (&HeaderValue::from_static("user_job"), &HeaderValue::from_static("1")));
        assert!(Extensions::default().headers().is_empty(), "nothing asked, nothing sent");
        assert!(asked.get("x-ai-prefer-row").is_none(), "no row is asked for: a bundle is one model");
        assert_eq!([LeaseClass::Interactive, LeaseClass::UserJob, LeaseClass::Batch].map(class_name), ["interactive", "user_job", "batch"]);
        for class in [LeaseClass::Interactive, LeaseClass::UserJob, LeaseClass::Batch] {
            assert_eq!(class_of(class_name(class)), Some(class));
        }
        assert_eq!((class_of(" User-Job "), class_of("urgent"), class_of("")), (Some(LeaseClass::UserJob), None, None));
    }

    #[test]
    fn an_answer_says_its_row_and_a_stream_its_waits() {
        let mut headers = HeaderMap::new();
        assert_eq!(answered_row(&headers), None);
        headers.insert(ROW, HeaderValue::from_static(" gemma-a "));
        assert_eq!(answered_row(&headers).as_deref(), Some("gemma-a"));
        headers.insert(ROW, HeaderValue::from_static(" "));
        assert_eq!(answered_row(&headers), None);

        assert_eq!(Wait::of(&json!({"type": "ai_router_wait", "ahead": 2, "done": false})), Some(Wait { stage: WaitStage::Slot, ahead: 2, done: false }));
        assert_eq!(Wait::of(&json!({"type": "ai_router_wait", "ahead": 0, "done": true})), Some(Wait { stage: WaitStage::Slot, ahead: 0, done: true }));
        assert_eq!(Wait::of(&json!({"type": "ai_router_wait", "stage": "queue", "ahead": 1, "done": false})), Some(Wait { stage: WaitStage::Queue, ahead: 1, done: false }));
        assert_eq!(Wait::of(&json!({"type": "ai_router_wait", "stage": "loading", "done": true})), Some(Wait { stage: WaitStage::Loading, ahead: 0, done: true }));
        assert_eq!(Wait::of(&json!({"type": "message_start", "message": {}})), None);
    }

    #[test]
    fn a_draft_is_read_back_as_it_was_written() {
        let named = Draft { index: 1, tool: "write_file".into(), target: Some("/a.md".into()), lines: 12, bytes: 340 };
        assert_eq!(Draft::of(&named.data()), Some(named.clone()));
        let unnamed = Draft { target: None, ..named };
        assert!(unnamed.data().get("target").is_none());
        assert_eq!(Draft::of(&unnamed.data()), Some(unnamed));
        assert_eq!(Draft::of(&json!({"type": "ai_router_tool_draft", "lines": 3})), None, "no tool, no draft");
        assert_eq!(Draft::of(&json!({"type": "ai_router_wait", "tool": "x"})), None);
        assert_eq!(Wait::of(&json!({"type": "ai_router_tool_draft", "tool": "x"})), None);
    }
}
