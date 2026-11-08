//! The TypeScript of what the chat reads of the app that hosts it: the status
//! and the model menu, the instructions, the conversations, and the jobs it
//! follows. It goes to the workspace package `chat/apps/chat-types`
//! (`chatApi`, `chatJobs`), which the chat's screen and the SDK read. This crate
//! owns the shapes, so its tests write the files; the app's own answers are
//! written by the app's, and the turn's by the chat server's.

use crate::capabilities::*;
use crate::chat_api::*;
use crate::conversations::*;
use crate::jobs::*;
use crate::testing::{chat_types_dir, settle_generated};
use ai_contract::thinking::{ThinkingLevel, ThinkingSupport};
use ts_rs::TS;

fn exported(declaration: String) -> String {
    match declaration.strip_prefix("type ") {
        Some(rest) => format!("export type {rest}\n\n"),
        None => format!("{}\n\n", declaration.replacen("\ntype ", "\nexport type ", 1)),
    }
}

fn file(header: &str, declarations: Vec<String>) -> String {
    let mut out = String::from(header);
    for declaration in declarations {
        out.push_str(&exported(declaration));
    }
    out.trim_end().to_string() + "\n"
}

/// `chatApi.generated.ts`: with `AI_ROUTER_WRITE_GENERATED` set this test writes it,
/// and either way it fails when the file on disk is not what the types say. How a
/// model thinks (`ThinkingLevel`, `ThinkingSupport`) is `ai-contract`'s, which
/// AI-Router's admin screen reads too (`aiSettings`); the chat declares the words
/// again from the same Rust types, so the two cannot differ.
#[test]
fn the_frontend_types_are_generated_from_the_chat_host_answers() {
    let cfg = ts_rs::Config::new().with_large_int("number");
    let text = file(
        "// Made from chat/apps/backend-rs/host-contract/src/{chat_api,conversations}.rs and\n\
         // apps/backend-rs/contract/src/thinking.rs by the test\n\
         // `the_frontend_types_are_generated_from_the_chat_host_answers`. Not to be edited: in\n\
         // chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types` and commit it.\n\n",
        vec![
            // How a model thinks.
            ThinkingSupport::decl(&cfg),
            ThinkingLevel::decl(&cfg),
            // The AI status (the chat's model menu).
            ChatModelKind::decl(&cfg),
            ChatModelRow::decl(&cfg),
            ChatModelState::decl(&cfg),
            CaptionModelRow::decl(&cfg),
            CaptionModelState::decl(&cfg),
            AiModels::decl(&cfg),
            FeatureState::decl(&cfg),
            AiStatus::decl(&cfg),
            VoiceTranscript::decl(&cfg),
            // The user's instructions to the chat (settings).
            ChatPreferences::decl(&cfg),
            ChatPreferencesUpdate::decl(&cfg),
            // A conversation as it opens, and a message's folded parts.
            ChatSession::decl(&cfg),
            MessageRole::decl(&cfg),
            MessageStatus::decl(&cfg),
            ChatAttachmentRow::decl(&cfg),
            MessageView::decl(&cfg),
            SessionDetailResponse::decl(&cfg),
            MessageDetails::decl(&cfg),
        ],
    );
    settle_generated(&chat_types_dir(), "chatApi.generated.ts", &text);
}

/// `chatJobs.generated.ts`: the jobs the chat lists and follows.
#[test]
fn the_frontend_types_are_generated_from_the_chat_jobs() {
    let cfg = ts_rs::Config::new().with_large_int("number");
    let text = file(
        "// Made from chat/apps/backend-rs/host-contract/src/jobs.rs by its test\n\
         // `the_frontend_types_are_generated_from_the_chat_jobs`. Not to be edited: in\n\
         // chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types` and commit it.\n\n",
        vec![ChatJobKind::decl(&cfg), ChatJobState::decl(&cfg), ChatJob::decl(&cfg), ChatJobOutput::decl(&cfg)],
    );
    settle_generated(&chat_types_dir(), "chatJobs.generated.ts", &text);
}

/// `capabilities.generated.ts`: what `GET /v1/capabilities` of the chat server
/// answers (`capabilities.rs`). How a model thinks is declared in `chatApi`.
#[test]
fn the_frontend_types_are_generated_from_the_capabilities() {
    let cfg = ts_rs::Config::new().with_large_int("number");
    let text = file(
        "// Made from chat/apps/backend-rs/host-contract/src/capabilities.rs by its test\n\
         // `the_frontend_types_are_generated_from_the_capabilities`. Not to be edited: in\n\
         // chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types` and commit it.\n\n\
         import type { ThinkingLevel, ThinkingSupport } from './chatApi.generated';\n\n",
        vec![
            ServerInfo::decl(&cfg),
            TokenInfo::decl(&cfg),
            ShortInfo::decl(&cfg),
            ConnectionState::decl(&cfg),
            RouterInfo::decl(&cfg),
            ConnectionKind::decl(&cfg),
            ConnectionInfo::decl(&cfg),
            RowKind::decl(&cfg),
            RowState::decl(&cfg),
            RowInfo::decl(&cfg),
            RouterService::decl(&cfg),
            ServiceState::decl(&cfg),
            ServiceInfo::decl(&cfg),
            ToolsInfo::decl(&cfg),
            Capabilities::decl(&cfg),
        ],
    );
    settle_generated(&chat_types_dir(), "capabilities.generated.ts", &text);
}
