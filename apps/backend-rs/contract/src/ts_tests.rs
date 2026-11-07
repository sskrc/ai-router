//! The TypeScript of what the chat reads of the app that hosts it: the status
//! and the model menu, the instructions, the conversations, the jobs. It goes
//! to the workspace package `apps/ai-types` (`aiApi`, `userJobs`), which the
//! chat, the SDK and the admin screen read. This crate owns the shapes, so its
//! tests write the files; the app's own answers are written by the app's.

use crate::chat_api::*;
use crate::conversations::*;
use crate::testing::{ai_types_dir, settle_generated};
use crate::user_jobs::*;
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

/// `aiApi.generated.ts`: with `AI_ROUTER_WRITE_GENERATED` set this test writes it,
/// and either way it fails when the file on disk is not what the types say.
#[test]
fn the_frontend_types_are_generated_from_the_chat_host_answers() {
    let cfg = ts_rs::Config::new().with_large_int("number");
    let text = file(
        "// Made from apps/backend-rs/contract/src/{chat_api,conversations}.rs by its test\n\
         // `the_frontend_types_are_generated_from_the_chat_host_answers`. Not to be edited: run\n\
         // `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-contract -- the_frontend_types` and commit it.\n\n\
         import type { ThinkingLevel, ThinkingSupport } from './aiSettings.generated';\n\n",
        vec![
            // The AI status (the chat's model menu, the dashboard).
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
    settle_generated(&ai_types_dir(), "aiApi.generated.ts", &text);
}

/// `userJobs.generated.ts`: the jobs the chat lists and follows.
#[test]
fn the_frontend_types_are_generated_from_the_jobs() {
    let cfg = ts_rs::Config::new().with_large_int("number");
    let text = file(
        "// Made from apps/backend-rs/contract/src/user_jobs.rs by its test\n\
         // `the_frontend_types_are_generated_from_the_jobs`. Not to be edited: run\n\
         // `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-contract -- the_frontend_types` and commit it.\n\n",
        vec![JobKind::decl(&cfg), JobState::decl(&cfg), UserJob::decl(&cfg), JobOutput::decl(&cfg)],
    );
    settle_generated(&ai_types_dir(), "userJobs.generated.ts", &text);
}
