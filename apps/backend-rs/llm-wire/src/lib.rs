//! The wire of the LLM APIs (chat-product-split-2026-11-07.md section 6, step
//! L1): one row, ready to call, whichever family serves it (`llm`), each
//! family's own wire (`ollama`, `openai_compat`, `anthropic_compat`), what a
//! call asks besides its messages (`llm_call`), and a file being written while
//! the model still writes it (`tool_draft`).
//!
//! It knows no queue. Which row a call goes to, whose turn a row's slots are,
//! and which model a GPU group holds are the caller's; this crate is given a
//! row and the HTTP clients and makes the call. It reads no environment and
//! makes no HTTP client of its own (`guards.rs`).

pub mod anthropic_compat;
pub mod chat_error;
pub mod http;
mod keyed_locks;
pub mod llm;
pub mod llm_call;
pub mod model_list;
pub mod ollama;
pub mod openai_compat;
pub mod strata;
pub mod tool_draft;

#[cfg(test)]
mod guards;
