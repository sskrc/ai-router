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
use ai_router_core::arbiter::gpu::LeaseClass;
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

/// The `type` of a tool's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ToolEndKind {
    ToolEnd,
}

/// A tool's end on the stream: the loop's `tool_result` or `tool_error` under
/// the plan's name (`events::to_wire`). `ok` says which of the two it was, and
/// the card of the call, if it made one, is an event of its own after it, so
/// there is no `pending_operation` here. What the loop's result carries is
/// the same fields (`ai_harness::ToolResult`); the fields of the payloads some
/// tools' results carry beside them (`ToolPayload`) are `payload` here, the
/// TypeScript's `Partial<...>` of them all. A test reads a result with every
/// field into this and compares: a field the loop's result gets that this does
/// not have fails it, instead of being dropped from the wire.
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

    /// A tool's end has every field the loop's result has but the card (and the
    /// payload's, which ride beside them): a field the result gets that `ToolEnd`
    /// lacks would land in `payload` untyped, and this fails instead.
    #[test]
    fn a_tools_end_has_every_field_of_the_loops_result() {
        let mut result = ai_harness::ToolResult::ok("read_file", "c1", 2, "読みました".to_string());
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
        assert_eq!(end_keys, expected, "what goes out is the result's fields, the card off and `ok` on, `type` the plan's");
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
            "// Made from chat/apps/backend-rs/harness/src/wire.rs and apps/backend-rs/router/src/turns/wire.rs by the test\n\
             // `the_frontend_types_are_generated_from_the_turn_wire`. Not to be edited:\n\
             // run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-router -- the_frontend_types` and commit it.\n\n\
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
            ToolEndKind::decl(&cfg),
            ToolEnd::decl(&cfg),
            format!("type ToolEnd = ToolEndFields & Partial<{}>;", payloads.join(" & ")),
        ] {
            out.push_str(&exported(declaration));
        }
        out.push_str(
            "/** An event of the stream, but for the number every one has. The loop's `tool_result` and `tool_error`, `draft_token` and `token` are `tool_end` and `content` here, and `metadata`, `done`, `session` and `tool_progress` are not sent. */\n\
             export type TurnStreamEvent = (\n    \
                 | TurnEvent\n    \
                 | ToolEnd\n    \
                 | Extract<LoopEvent, { type: 'thinking' | 'tool_draft' | 'tool_start' | 'assistant_text' | 'context' | 'todo' | 'status' | 'subagent_start' | 'subagent_done' }>\n\
             ) & { seq: number };\n\n",
        );
        out.push_str("// ---- What a caller sends.\n\n");
        for declaration in [
            ai_harness::AppRules::decl(&cfg),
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
        ai_router_core::source_scan::settle_generated(ai_router_core::source_scan::GeneratedHome::AiTypes, "turn.generated.ts", &out);
    }

    /// What the screen knows of each tool of AI-Router: what it does, who provides
    /// it, and the job its card starts (the icon of a call, the bar of a job, the
    /// name it is shown by). The harness's rows are the table; the tools the router
    /// runs itself are listed here. The tools of the app that calls the turn (the
    /// files' of RAG-System) are the app's to say (`ChatHost::tools`). Made by this
    /// test.
    #[test]
    fn the_frontend_table_of_the_chat_tools_is_generated() {
        use ai_harness::{Tool, ToolClass, ToolJob};
        use ai_router_core::tool_policy::ToolProvider as P;
        let class = |class: ToolClass| match class {
            ToolClass::Read => "read",
            ToolClass::EditText => "edit_text",
            ToolClass::ChangeFiles => "change_files",
            ToolClass::Outbound => "outbound",
            ToolClass::WebSearch => "web_search",
            ToolClass::HttpRequest => "http_request",
            ToolClass::Code => "code",
            ToolClass::Delegate => "delegate",
            ToolClass::Bookkeeping => "bookkeeping",
            ToolClass::Ask => "ask",
        };
        let job = |job: ToolJob| match job {
            ToolJob::YtDlp => "yt_dlp",
            ToolJob::Conversion => "conversion",
            ToolJob::Upscale => "upscale",
            ToolJob::Generation => "generation",
            ToolJob::Separation => "separation",
        };
        let mut out = String::from(
            "// Made from apps/backend-rs/router/src/turns/wire.rs by its test\n\
             // `the_frontend_table_of_the_chat_tools_is_generated`. Not to be edited:\n\
             // run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-router --lib -- the_frontend_table_of_the_chat_tools` and commit it.\n\n\
             export type ToolClass = 'read' | 'edit_text' | 'change_files' | 'outbound' | 'web_search' | 'http_request' | 'code' | 'delegate' | 'bookkeeping' | 'ask';\n\n\
             export type ToolJob = 'yt_dlp' | 'conversion' | 'upscale' | 'generation' | 'separation';\n\n\
             /** What a tool is for, as a tool policy names it (`mcp:<server>` is an MCP server's). */\n\
             export type ToolProvider = {PROVIDERS};\n\n\
             export interface ChatToolInfo {\n    class: ToolClass;\n    provider: ToolProvider;\n    job?: ToolJob;\n}\n\n\
             /** AI-Router's tools: what each does, who provides it, and the job its card starts. The tools of the app that calls the turn are the app's (`ChatHost.tools`). */\n\
             export const CHAT_TOOLS: Readonly<Record<string, ChatToolInfo>> = {\n",
        )
        .replace("{PROVIDERS}", &P::ALL.iter().map(|provider| format!("'{}'", provider.key())).collect::<Vec<_>>().join(" | "));
        // The tools the router runs itself (its media and generation tools, and
        // yt-dlp) are not rows of the harness's table.
        let routers: [(&str, &str, &str, Option<&str>); 13] = [
            ("yt_dlp_search", "outbound", "builtin:web", Some("yt_dlp")),
            ("yt_dlp_info", "outbound", "builtin:web", Some("yt_dlp")),
            ("yt_dlp_download", "outbound", "builtin:web", Some("yt_dlp")),
            ("yt_dlp_download_search", "outbound", "builtin:web", Some("yt_dlp")),
            ("ffmpeg_convert", "outbound", "builtin:media", Some("conversion")),
            ("image_upscale", "outbound", "builtin:media", Some("upscale")),
            ("generate_image", "outbound", "builtin:generate", Some("generation")),
            ("generate_music", "outbound", "builtin:generate", Some("generation")),
            ("generate_music_turbo", "outbound", "builtin:generate", Some("generation")),
            ("cover_music", "outbound", "builtin:generate", Some("generation")),
            ("separate_audio", "outbound", "builtin:media", Some("separation")),
            ("media_transcript", "read", "builtin:media", None),
            ("video_frames", "read", "builtin:media", None),
        ];
        let line = |name: &str, class: &str, provider: &str, job: Option<&str>| match job {
            Some(job) => format!("    {name}: {{ class: '{class}', provider: '{provider}', job: '{job}' }},\n"),
            None => format!("    {name}: {{ class: '{class}', provider: '{provider}' }},\n"),
        };
        for (name, class, provider, job) in routers {
            out.push_str(&line(name, class, provider, job));
        }
        for tool in Tool::ALL {
            let spec = tool.spec();
            out.push_str(&line(spec.name, class(spec.class), spec.provider.key(), spec.job.map(job)));
        }
        out.push_str("};\n");
        ai_router_core::source_scan::settle_generated(ai_router_core::source_scan::GeneratedHome::AiTypes, "chatTools.generated.ts", &out);
    }
}
