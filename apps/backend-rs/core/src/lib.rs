//! What a node runs without the backend, and what the backend builds on:
//! the settings and the environment, the HTTP clients, the GPU arbiter and the
//! inventory, the converters and their broker, the native binaries, the
//! transcription and the Whisper service. The backend (the fs crate) re-exports
//! these modules as `fs::common::*`; an AI node builds this crate alone
//! (architecture-review-workspace-2026-10-19.md).

// What AI-Router answers, in the contract crate; the old paths stay.
pub use ai_contract::{ai_services, byte_lines, thinking};

pub mod ai_backends;
pub mod ai_service_client;
pub mod anthropic_compat;
pub mod arbiter;
pub mod audit;
pub mod backend_runtime;
pub mod config;
pub mod convert_broker;
pub mod converter;
pub mod converter_sandbox;
pub mod data_dir;
pub mod egress_proxy;
pub mod embedding_server;
pub mod env;
pub mod external_services;
pub mod ffmpeg;
pub mod gpu_group;
pub mod gpu_memory;
pub mod gpu_inventory;
pub mod http;
pub mod image_upscale;
pub mod inode;
pub mod keyed_locks;
pub mod language;
pub mod llm;
pub mod llm_call;
pub mod llm_bundles;
pub mod llm_slots;
pub mod logging;
pub mod loopback_owner;
pub mod media_types;
pub mod metadata;
pub mod music_score;
pub mod names;
pub mod native_binaries;
pub mod ollama;
pub mod openai_compat;
pub mod process;
pub mod row_choice;
pub mod scratch;
pub mod settings;
pub mod setup_constants;
pub mod text_tokens;
pub mod tool_draft;
pub mod tool_policy;
pub mod transcription;
pub mod util;
pub mod whisper_cpp;
pub mod whisper_service;
pub mod xml_depth;
pub mod xml_text;
pub mod zip_open;

// What the tests of both crates read: the sources.
#[cfg(any(test, feature = "test-support"))]
pub mod source_scan;
// The setup (ai-router-setup.sh, setup/) held to what it decided, and the helpers that render it.
#[cfg(any(test, feature = "test-support"))]
pub mod setup_script;
