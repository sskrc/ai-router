//! AI-Router: the server that serves the AI features of RAG-System, and of
//! the apps that embed them, from one place (ai-router-2026-11-01.md).
//!
//! This crate builds on `rag-core` alone, never on `fs` (the backend): the
//! two are to live in different repositories (section 10 of the plan), and
//! `guards` keeps the direction.
//!
//! Step R1 is here: the configuration, the database with its tokens, endpoint
//! table and bundles, the token layer, `/healthz`, `/v1/capabilities` and the
//! admin CLI. The compatible API, the windows, the embeddings, the AI services
//! and the turns follow, each as a step of the plan.

pub mod api;
pub mod bundles;
pub mod capabilities;
pub mod cli;
pub mod config;
pub mod db;
pub mod endpoints;
pub mod error;
pub mod liveness;
pub mod policy;
pub mod server;
pub mod tokens;
pub mod util;

#[cfg(test)]
mod guards;
