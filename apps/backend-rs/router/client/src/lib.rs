//! The typed client of AI-Router's API (ai-router-2026-11-01.md, step C1).
//!
//! One [`RouterClient`] is a router (its URL) and a token. It speaks the routes an
//! app that embeds the AI features needs: what the token can use
//! (`capabilities`), the windows a background caller works under, the calls of the AI services (embeddings, transcription,
//! speech, pictures, OCR, faces, CLIP), the web search and the long jobs. What
//! a call answers is read into a type here, so an app does not write the
//! wire's spellings (`X-AI-Window`, `window_required`) itself. The spellings of
//! the compatible API's extensions are here too (`extensions`), for a caller
//! that sends its messages through a wire of its own.
//!
//! It builds on `ai-contract` alone and makes no HTTP client of its own: it
//! takes the caller's `ai` one (which follows no redirect, so the token never
//! goes where a 3xx points). A call sets its own
//! timeout, since that client has none.
//!
//! What the answers look like is the router's, and `ai_router`'s own tests run
//! this client against the real router. The types both read (`capabilities`,
//! `ServiceKind`, `Reach`, the search's request and results) are defined once,
//! here or in `ai-contract`.

pub mod capabilities;
mod body;
mod client;
pub mod dialogue;
pub mod engines;
mod error;
mod mixed;
mod sse;
pub mod extensions;
pub mod jobs;
pub mod search;
pub mod services;
pub mod windows;

pub use capabilities::{Availability, Capabilities, Concurrency, Reach};
pub use client::{CallOptions, RouterClient};
pub use dialogue::{Dialogue, DialogueEvents, DialogueOptions, DialogueSender, Event as DialogueEvent, Start as DialogueStart};
pub use engines::Engines;
pub use error::{Error, Result};
pub use ai_contract::lease::LeaseClass;
pub use ai_contract::ai_services::ServiceKind;

#[cfg(test)]
mod guards;
