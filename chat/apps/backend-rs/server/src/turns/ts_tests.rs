//! The TypeScript of the turn API for the web app, the SDKs and the chat's screen
//! (`chat/apps/chat-types`: `turn`, `chatTools`), made by the tests so the server
//! and its callers say the same: what a caller reads on the stream (`TurnEvent`
//! and the loop's own events of `ai_harness`), what it sends (`TurnBody`,
//! `Decision`, `HostResult`), and the table of the chat's tools the screen draws
//! them by. The types are the ones the handlers build and read (`wire`, `request`,
//! `api`), so what is written is what is on the wire.

use super::api::{HostResult, HostResultAnswer, StopAnswer};
use super::request::{Decision, Input, TurnBody};
use super::wire::{FileObject, OperationStatus, ToolEnd, ToolEndKind, TurnEvent, TurnStatus};
use ai_contract::lease::LeaseClass;
use ai_harness::{CameraWords, LoopEvent, Pick, Question, QuestionAnswer, QuestionOption, ToolEventKind, ToolResult, UsageReading};
use ai_host_contract::testing::{chat_types_dir, settle_generated};
use ts_rs::TS;

/// The types of the turn API for the web app, SDKs and the chat's screen,
/// made by the test so the server and its callers say the same.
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
        "// Made from chat/apps/backend-rs/harness/src/wire.rs and chat/apps/backend-rs/server/src/turns/{wire,request,api}.rs\n\
         // by the test `the_frontend_types_are_generated_from_the_turn_wire`. Not to be edited: in\n\
         // chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-chat-server --lib -- the_frontend_types` and commit it.\n\n\
         import type { ThinkingLevel } from './chatApi.generated';\n\
         import type { ApprovalCard, HostToolCall, HostToolOutcome, HostToolSpec } from './hostTools.generated';\n\n\
         // ---- What the loop makes (the screen of an app that runs the loop itself reads these as they are).\n\n",
    );
    for declaration in [
        LeaseClass::decl(&cfg),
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
    out.push_str("// ---- What the chat server sends of a turn (`GET /v1/turns/{id}/stream`).\n\n");
    for declaration in [
        Question::decl(&cfg),
        QuestionOption::decl(&cfg),
        Pick::decl(&cfg),
        QuestionAnswer::decl(&cfg),
        FileObject::decl(&cfg),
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
    ] {
        out.push_str(&exported(declaration));
    }
    let out = out.trim_end().to_string() + "\n";
    settle_generated(&chat_types_dir(), "turn.generated.ts", &out);
}

/// What the screen knows of each tool of the chat: what it does, who provides
/// it, and the job its card starts (the icon of a call, the bar of a job, the
/// name it is shown by). The harness's rows are the table; the tools the server
/// runs itself are listed here. The tools of the app that calls the turn are the
/// app's to say (`ChatHost.tools`). Made by this test.
#[test]
fn the_frontend_table_of_the_chat_tools_is_generated() {
    use ai_harness::{Tool, ToolClass, ToolJob};
    use ai_contract::tool_policy::ToolProvider as P;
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
        "// Made from chat/apps/backend-rs/harness/src/tool_spec.rs and chat/apps/backend-rs/server/src/turns/ts_tests.rs by the test\n\
         // `the_frontend_table_of_the_chat_tools_is_generated`. Not to be edited: in\n\
         // chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-chat-server --lib -- the_frontend_table_of_the_chat_tools` and commit it.\n\n\
         export type ToolClass = 'read' | 'edit_text' | 'change_files' | 'outbound' | 'web_search' | 'http_request' | 'code' | 'delegate' | 'bookkeeping' | 'ask';\n\n\
         export type ToolJob = 'yt_dlp' | 'conversion' | 'upscale' | 'generation' | 'separation';\n\n\
         /** What a tool is for, as a tool policy names it (`mcp:<server>` is an MCP server's). */\n\
         export type ToolProvider = {PROVIDERS};\n\n\
         export interface ChatToolInfo {\n    class: ToolClass;\n    provider: ToolProvider;\n    job?: ToolJob;\n}\n\n\
         /** The chat's tools: what each does, who provides it, and the job its card starts. The tools of the app that calls the turn are the app's (`ChatHost.tools`). */\n\
         export const CHAT_TOOLS: Readonly<Record<string, ChatToolInfo>> = {\n",
    )
    .replace("{PROVIDERS}", &P::ALL.iter().map(|provider| format!("'{}'", provider.key())).collect::<Vec<_>>().join(" | "));
    // The tools the server runs itself (its media and generation tools, and
    // yt-dlp) are not rows of the harness's table.
    let server_tools: [(&str, &str, &str, Option<&str>); 13] = [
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
    for (name, class, provider, job) in server_tools {
        out.push_str(&line(name, class, provider, job));
    }
    for tool in Tool::ALL {
        let spec = tool.spec();
        out.push_str(&line(spec.name, class(spec.class), spec.provider.key(), spec.job.map(job)));
    }
    out.push_str("};\n");
    settle_generated(&chat_types_dir(), "chatTools.generated.ts", &out);
}
