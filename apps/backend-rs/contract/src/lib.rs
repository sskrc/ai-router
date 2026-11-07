//! What AI-Router answers, as types: the shared words of the AI features
//! (ai-router-split-2026-11-02.md). The crate has no I/O and no state; what
//! reads it is `ai-router-client` and `ai-host-contract` (the app's side), the
//! LLM wire (`llm-wire`, which any caller of a model may take),
//! ai-router-core's AI part and the router (the answering side).

pub mod ai_services;
pub mod byte_lines;
pub mod call;
pub mod chat_api;
pub mod conversations;
pub mod engine;
pub mod image_message;
pub mod image_upscale;
pub mod lease;
pub mod music;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod thinking;
pub mod tool_policy;
pub mod transcription;
pub mod user_jobs;

#[cfg(test)]
mod ts_tests;
