//! The events the router sends of a turn, and the TypeScript types of the turn
//! API (ai-types-turn-events-2026-11-01.md): what a caller reads on the stream
//! (`TurnEvent`, with the loop's own events of `ai_harness::LoopEvent` and a
//! tool's result `ai_harness::ToolResult` under the names of the plan,
//! `events.rs`), and what it sends (`request`, `session_tokens`, `api`).
//!
//! The types are what the router writes: the handlers build them and send them
//! as JSON, and the router's test writes the TypeScript the SDK and the
//! screens read (`apps/ai-types/src/turn.generated.ts`).

use crate::files::FileObject;
use ai_harness::{ApprovalCard, HostToolCall, Question, UsageReading};
use rag_core::arbiter::gpu::LeaseClass;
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

/// An event the router makes itself, or the loop's under the router's name.
/// The rest of what the stream carries is the loop's: `LoopEvent`s of the same
/// names, and a tool's end (`tool_end`: `events::to_wire`). Every event on the
/// stream also has its number, `seq`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TurnEvent {
    /// The first event: the row that answers and the class of the turn.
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
    /// The files the tools made and the store kept for the token, and the names
    /// of the ones it had no room for.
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

impl TurnEvent {
    /// The event as it goes on the stream.
    pub fn into_value(self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_tokens::{Narrowing, Request as SessionTokenRequest, Response as SessionTokenResponse};
    use crate::turns::api::{HostResult, HostResultAnswer, StopAnswer};
    use crate::turns::request::{Decision, Input, TurnBody};
    use ai_harness::{CameraWords, HostPhase, LoopEvent, Pick, QuestionAnswer, QuestionOption, ToolEventKind, ToolResult};
    use ts_rs::TS;

    /// The events of the stream, as the plan names them.
    #[test]
    fn the_events_are_the_json_the_callers_read() {
        let started = TurnEvent::TurnStarted { turn_id: "t".into(), model: "gemma".into(), row: "local".into(), class: LeaseClass::Interactive }.into_value();
        assert_eq!(started, json!({"type": "turn_started", "turn_id": "t", "model": "gemma", "row": "local", "class": "interactive"}));
        let call = TurnEvent::HostToolCall(HostToolCall { call_id: "c".into(), name: "n".into(), arguments: json!({}), phase: HostPhase::Execute, operation_ref: None }).into_value();
        assert_eq!(call, json!({"type": "host_tool_call", "call_id": "c", "name": "n", "arguments": {}, "phase": "execute"}));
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

    /// The types of the turn API for the web app, SDKs and the chat's screen,
    /// made by the test so the router and its callers say the same.
    #[test]
    fn the_frontend_types_are_generated_from_the_turn_wire() {
        let cfg = ts_rs::Config::new().with_large_int("number");
        let exported = |declaration: String| match declaration.strip_prefix("type ") {
            Some(rest) => format!("export type {rest}\n\n"),
            None => format!("{}\n\n", declaration.replacen("\ntype ", "\nexport type ", 1)),
        };
        // A result carries the fields of at most one of `ToolPayload`'s payloads
        // beside its own: all of them, each optional.
        let payloads: Vec<String> = ai_harness::ToolPayload::decl(&cfg)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.ends_with("Payload") && *word != "ToolPayload")
            .map(str::to_string)
            .collect();
        let mut out = String::from(
            "// Made from apps/backend-rs/harness/src/wire.rs and router/src/turns/wire.rs by the test\n\
             // `the_frontend_types_are_generated_from_the_turn_wire`. Not to be edited:\n\
             // run `RAG_WRITE_GENERATED=1 cargo test -p ai-router -- the_frontend_types` and commit it.\n\n\
             import type { LeaseClass } from './arbiter.generated';\n\
             import type { ApprovalCard, HostToolCall, HostToolOutcome, HostToolSpec } from './hostTools.generated';\n\
             import type { ThinkingLevel } from './aiSettings.generated';\n\n\
             // ---- What the loop makes (the screen of an app that runs the loop itself reads these as they are).\n\n",
        );
        for declaration in [
            ToolEventKind::decl(&cfg),
            ToolResult::decl(&cfg),
            format!("type ToolResult = ToolResultFields & Partial<{}>;", payloads.join(" & ")),
            ai_harness::JobPayload::decl(&cfg),
            ai_harness::UploadsPayload::decl(&cfg),
            ai_harness::CodePayload::decl(&cfg),
            ai_harness::FramesPayload::decl(&cfg),
            ai_harness::PresentedPayload::decl(&cfg),
            ai_harness::SimulationPayload::decl(&cfg),
            ai_harness::GeneratedPayload::decl(&cfg),
            UsageReading::decl(&cfg),
            CameraWords::decl(&cfg),
            LoopEvent::decl(&cfg),
        ] {
            out.push_str(&exported(declaration));
        }
        out.push_str(
            "/** Everything the loop makes: a tool's result and the other events. */\n\
             export type ScreenEvent = LoopEvent | ToolResult;\n\n",
        );
        out.push_str("// ---- What AI-Router sends of a turn (`GET /v1/turns/{id}/stream`).\n\n");
        for declaration in [
            Question::decl(&cfg),
            QuestionOption::decl(&cfg),
            Pick::decl(&cfg),
            QuestionAnswer::decl(&cfg),
            crate::files::FileObject::decl(&cfg),
            TurnStatus::decl(&cfg),
            OperationStatus::decl(&cfg),
            TurnEvent::decl(&cfg),
        ] {
            out.push_str(&exported(declaration));
        }
        out.push_str(
            "/** A tool's end: the loop's `tool_result` or `tool_error` under the plan's name. `ok` says which; a card of the call comes as its own event (`approval_required`, `ask_user`) after it. */\n\
             export type ToolEnd = Omit<ToolResult, 'type' | 'pending_operation'> & { type: 'tool_end', ok: boolean };\n\n\
             /** An event of the stream, but for the number every one has. The loop's `tool_result` and `tool_error`, `draft_token` and `token` are `tool_end` and `content` here, and `metadata`, `done`, `session` and `tool_progress` are not sent. */\n\
             export type TurnStreamEvent = (\n    \
                 | TurnEvent\n    \
                 | ToolEnd\n    \
                 | Extract<LoopEvent, { type: 'thinking' | 'tool_draft' | 'tool_start' | 'assistant_text' | 'context' | 'todo' | 'status' | 'subagent_start' | 'subagent_done' }>\n\
             ) & { seq: number };\n\n",
        );
        out.push_str("// ---- What a caller sends.\n\n");
        for declaration in [
            Input::decl(&cfg),
            Decision::decl(&cfg),
            TurnBody::decl(&cfg),
            HostResult::decl(&cfg),
            HostResultAnswer::decl(&cfg),
            StopAnswer::decl(&cfg),
            Narrowing::decl(&cfg),
            SessionTokenRequest::decl(&cfg),
            SessionTokenResponse::decl(&cfg),
        ] {
            out.push_str(&exported(declaration));
        }
        let out = out.trim_end().to_string() + "\n";
        rag_core::source_scan::settle_generated(rag_core::source_scan::GeneratedHome::AiTypes, "turn.generated.ts", &out);
    }
}
