//! The TypeScript of the jobs an app runs for its users (`userJobs`), in the
//! workspace package `apps/ai-types`. The app that hosts the chat reads it for
//! its own transfer list; the chat has the rows of the jobs it follows as types of
//! its own (`chat/apps/chat-types`, `chatJobs`). This crate owns the shapes,
//! so its test writes the file.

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

/// `userJobs.generated.ts`: the jobs the app lists and follows.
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
