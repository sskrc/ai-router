//! AI-Router: the server that serves the AI features of the apps that
//! embed them, from one place (ai-router-2026-11-01.md).
//!
//! This crate builds on `ai-router-core` alone, never on `fs` (the backend): the
//! two are to live in different repositories (section 10 of the plan), and
//! `guards` keeps the direction.
//!
//! Steps R1 to R4 are here: the configuration, the database with its tokens,
//! endpoint table and bundles, the token layer, `/healthz`,
//! `/v1/capabilities`, the admin CLI, the compatible chat API
//! (`/v1/models`, `/v1/chat/completions`, `/v1/messages`), and the GPU arbiter
//! with its windows (`vram`, `windows`, `window_api`), and step R4's
//! `POST /v1/embeddings` (`embeddings`). The AI services follow, each as a step
//! of the plan. The chat's host (the turn API, the short tokens) is not here: it is
//! the chat server's (chat-product-split-2026-11-07.md A1).

pub mod activity;
pub mod admin;
pub mod admin_docs;
pub mod admin_ui;
pub mod anthropic_wire;
pub mod api;
pub mod audio_api;
pub mod background_removal;
pub mod benchmark;
pub mod bundles;
pub mod calls;
pub mod capabilities;
pub mod chat_request;
pub mod cli;
pub mod completion;
pub mod config;
pub mod cors;
pub mod db;
pub mod dialogue;
pub mod disabled;
pub mod embeddings;
pub mod endpoints;
pub mod engine_info;
pub mod engine_jobs;
pub mod error;
pub mod files;
pub mod image_api;
pub mod inputs;
pub mod job_api;
pub mod job_runner;
pub mod jobs;
pub mod limits;
pub mod liveness;
pub mod mesh_job;
pub mod models;
pub mod openai_wire;
pub mod policy;
pub mod model_checks;
pub mod row_facts;
pub mod search;
pub mod server;
pub mod size_book;
pub mod sniff;
pub mod speech_text;
pub mod tokens;
pub mod upload_guard;
pub mod upscale;
pub mod upscale_models;
pub mod util;
pub mod video_job;
pub mod vision_api;
pub mod vram;
pub mod web_search;
pub mod window_api;
pub mod windows;

#[cfg(test)]
mod chat_removed;
#[cfg(test)]
mod client_tests;
#[cfg(test)]
mod guards;
#[cfg(test)]
mod new_backends_tests;
#[cfg(test)]
mod mesh_tests;
#[cfg(test)]
mod mesh_trellis2_tests;
#[cfg(test)]
mod setup_files;
#[cfg(test)]
mod testing;
