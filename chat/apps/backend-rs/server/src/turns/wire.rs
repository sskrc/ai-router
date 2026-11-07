//! The events the chat server sends of a turn: what a caller reads on the
//! stream (`TurnEvent`, with the loop's own events of `ai_harness::LoopEvent`
//! and a tool's result `ai_harness::ToolResult` under the names of the turn
//! API, `events.rs`).
//!
//! They are the same JSON as AI-Router's turn API (`router/src/turns/wire.rs`
//! until A1). The TypeScript the SDK and the screen's parts read is written from
//! these types by `ts_tests.rs` (`turn.generated.ts` of `chat/apps/chat-types`).
//! The tests below hold the JSON to AI-Router's.

use ai_contract::lease::LeaseClass;
use ai_harness::{ApprovalCard, HostToolCall, Question, UsageReading};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum TurnStatus {
    Done,
    Stopped,
    /// A card waits for the user's click (`decisions`).
    WaitingApproval,
    /// A question waits for the user's answer (`decisions`).
    WaitingAnswer,
    Failed,
}

/// What came of the card the user approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum OperationStatus {
    Executed,
    Failed,
}

/// A file of the chat's, as an answer shows it (`/v1/files`, and the files a
/// turn's tools made in its `files` event): OpenAI's file object with the chat's
/// fields, the shape of AI-Router's (`files::FileRecord::object`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct FileObject {
    pub id: String,
    /// Always `file`.
    #[cfg_attr(test, ts(type = "\"file\""))]
    pub object: String,
    pub bytes: u64,
    pub created_at: i64,
    pub expires_at: i64,
    pub filename: String,
    /// `input` (the caller's upload) or `output` (what a tool made).
    #[cfg_attr(test, ts(type = "\"input\" | \"output\""))]
    pub purpose: String,
    /// The type found in the bytes (an upload's), or the one the tool gave, held
    /// to one type.
    pub mime_type: String,
    /// `image`, `audio`, `video`, `text` or `document`.
    #[cfg_attr(test, ts(type = "\"image\" | \"audio\" | \"video\" | \"text\" | \"document\""))]
    pub kind: String,
    /// The SHA-256 of the content, in hex.
    pub sha256: String,
}

/// An event the server makes itself, or the loop's under the turn API's name.
/// The rest of what the stream carries is the loop's: `LoopEvent`s of the same
/// names, and a tool's end (`tool_end`: `events::to_wire`). Every event on the
/// stream also has its number, `seq`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TurnEvent {
    /// The first event: the model the turn asked for, the row that answers and
    /// the class of the turn.
    TurnStarted { turn_id: String, model: String, row: String, class: LeaseClass },
    /// A piece of the answer (the loop's `draft_token` or `token`). The text of
    /// a step that called tools is taken back by `assistant_text`.
    Content {
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<usize>,
    },
    /// The turn asks the caller to run one of its tools. The caller answers by
    /// `POST /v1/turns/{id}/host-results`.
    HostToolCall(HostToolCall),
    /// A card the user has to answer: the turn ends `waiting_approval`.
    ApprovalRequired { operation_id: String, kind: String, approval_key: String, card: ApprovalCard },
    /// A question the user has to answer: the turn ends `waiting_answer`.
    AskUser { operation_id: String, questions: Vec<Question>, card: ApprovalCard },
    /// What came of the card that `decisions` approved (the first event of the
    /// turn that goes on).
    OperationDone {
        operation_id: String,
        status: OperationStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// The files the turn's tools made, which the chat keeps for the turn's
    /// holder until they run out (`chat:<id>`, `GET /v1/files/{id}/content`), and
    /// the names of the ones whose bytes never landed (no room, a write that failed).
    Files { files: Vec<FileObject>, not_kept: Vec<String> },
    /// The turn failed (`turn_end` follows with `failed`).
    Error { code: String, message: String },
    /// The last event. The caller keeps `transcript_append` and sends it back
    /// in `messages` of the next turn.
    TurnEnd {
        status: TurnStatus,
        answer: String,
        thinking: String,
        /// What this turn adds to what the model reads next time, in the order
        /// it read it (user message, calls with their thinking signatures,
        /// results, the answer). Kept and sent back as it is.
        #[cfg_attr(test, ts(type = "Array<unknown>"))]
        transcript_append: Vec<Value>,
        /// The cards that wait for an answer.
        operations: Vec<String>,
        #[cfg_attr(test, ts(type = "Array<unknown>"))]
        sources: Vec<Value>,
        #[cfg_attr(test, ts(type = "Array<unknown>"))]
        presented_files: Vec<Value>,
        #[cfg_attr(test, ts(type = "Array<unknown>"))]
        todos: Vec<Value>,
        #[cfg_attr(test, ts(optional = false))]
        context_usage: Option<UsageReading>,
        /// The row that answered.
        row: String,
    },
}

/// The `type` of a tool's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ToolEndKind {
    ToolEnd,
}

/// A tool's end on the stream: the loop's `tool_result` or `tool_error` under
/// the turn API's name (`events::to_wire`). `ok` says which of the two it was,
/// and the card of the call, if it made one, is an event of its own after it,
/// so there is no `pending_operation` here. What the loop's result carries is
/// the same fields (`ai_harness::ToolResult`); the fields of the payloads some
/// tools' results carry beside them (`ToolPayload`) are `payload` here. A test
/// reads a result with every field into this and compares: a field the loop's
/// result gets that this does not have fails it, instead of being dropped from
/// the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields, rename = "ToolEndFields"))]
pub struct ToolEnd {
    #[serde(rename = "type")]
    pub event_type: ToolEndKind,
    pub ok: bool,
    pub tool: String,
    pub call_id: String,
    pub step: usize,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(type = "Array<unknown>"))]
    pub sources: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(type = "Array<unknown>"))]
    pub images: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_approved: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "unknown"))]
    pub operation_result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "unknown"))]
    pub raw: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_label: Option<String>,
    /// The fields of the payload the tool's result carried, as they were.
    #[serde(flatten)]
    #[cfg_attr(test, ts(skip))]
    pub payload: serde_json::Map<String, Value>,
}

impl ToolEnd {
    /// The loop's result event (`tool_result` or `tool_error`, its card taken
    /// off) as a tool's end. None when it is not a result.
    pub fn of(mut result: Value) -> Option<Self> {
        let fields = result.as_object_mut()?;
        fields.remove("pending_operation");
        let ok = fields.get("error").is_none_or(Value::is_null);
        fields.insert("type".to_string(), json!("tool_end"));
        fields.insert("ok".to_string(), json!(ok));
        serde_json::from_value(result).ok()
    }

    pub fn into_value(self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

impl TurnEvent {
    /// The event as it goes on the stream.
    pub fn into_value(self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_harness::HostPhase;

    /// The events of the stream, as the turn API names them: the JSON AI-Router's
    /// turn API sends, which the SDK reads.
    #[test]
    fn the_events_are_the_json_the_callers_read() {
        let started = TurnEvent::TurnStarted { turn_id: "t".into(), model: "gemma".into(), row: "local".into(), class: LeaseClass::Interactive }.into_value();
        assert_eq!(started, json!({"type": "turn_started", "turn_id": "t", "model": "gemma", "row": "local", "class": "interactive"}));
        let call = TurnEvent::HostToolCall(HostToolCall { call_id: "c".into(), name: "n".into(), arguments: json!({}), phase: HostPhase::Execute, operation_ref: None }).into_value();
        assert_eq!(call, json!({"type": "host_tool_call", "call_id": "c", "name": "n", "arguments": {}, "phase": "execute"}));
        let done = TurnEvent::OperationDone { operation_id: "op".into(), status: OperationStatus::Executed, error: None }.into_value();
        assert_eq!(done, json!({"type": "operation_done", "operation_id": "op", "status": "executed"}));
        let files = TurnEvent::Files { files: Vec::new(), not_kept: vec!["plot.png".into()] }.into_value();
        assert_eq!(files, json!({"type": "files", "files": [], "not_kept": ["plot.png"]}));
        let end = TurnEvent::TurnEnd {
            status: TurnStatus::WaitingAnswer,
            answer: String::new(),
            thinking: String::new(),
            transcript_append: Vec::new(),
            operations: vec!["op".into()],
            sources: Vec::new(),
            presented_files: Vec::new(),
            todos: Vec::new(),
            context_usage: None,
            row: "local".into(),
        }
        .into_value();
        assert_eq!(end["status"], "waiting_answer");
        assert!(end["context_usage"].is_null() && end.as_object().unwrap().contains_key("context_usage"), "{end}");
        assert!(serde_json::from_value::<TurnEvent>(end).is_ok());
    }

    /// A tool's end has every field the loop's result has but the card (and the
    /// payload's, which ride beside them): a field the result gets that `ToolEnd`
    /// lacks would land in `payload` untyped, and this fails instead.
    #[test]
    fn a_tools_end_has_every_field_of_the_loops_result() {
        let mut result = ai_harness::ToolResult::ok("read_note", "c1", 2, "読みました".to_string());
        result.summary = Some("要約".into());
        result.error = Some("失敗".into());
        result.retryable = Some(true);
        result.detail = Some("詳細".into());
        result.duration_ms = Some(12);
        result.source_count = Some(1);
        result.file_count = Some(2);
        result.unit_count = Some(3);
        result.mode = Some("m".into());
        result.sources = vec![json!({"path": "/a"})];
        result.images = vec![json!({"id": "i"})];
        result.pending_operation = Some(json!({"operation_id": "op"}));
        result.auto_approved = Some("always".into());
        result.operation_result = Some(json!({"ok": true}));
        result.raw = Some(json!({"x": 1}));
        result.agent_id = Some("task-1".into());
        result.agent_label = Some("探す".into());
        let event = result.into_event();
        let result_keys: std::collections::BTreeSet<String> = event.as_object().unwrap().keys().cloned().collect();
        let end = ToolEnd::of(event).expect("a result reads as a tool's end");
        assert!(end.payload.is_empty(), "a field of the loop's result that ToolEnd does not have: {:?}", end.payload);
        let end_keys: std::collections::BTreeSet<String> = end.into_value().as_object().unwrap().keys().cloned().collect();
        let mut expected = result_keys;
        expected.remove("pending_operation");
        expected.insert("ok".to_string());
        assert_eq!(end_keys, expected, "what goes out is the result's fields, the card off and `ok` on, `type` the turn API's");
    }
}
