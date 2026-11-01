//! The chat's harness: the loop of a turn and the tools it runs itself
//! (ai-router-2026-11-01.md B5).
//!
//! The harness builds on `rag-core` alone, never on `fs` (the backend): the
//! two are to live in different repositories (section 10 of the plan), and
//! `guards` keeps the direction. What the loop needs of the app that runs it
//! it is given: the settings now, the cards waiting for a click and the files
//! of a conversation (`ports`), and the tools of the app (`contract`,
//! `host_tools`).

pub mod contract;
pub mod language;
pub mod lines;
pub mod ports;
pub mod text;

pub use contract::*;
pub use language::*;
pub use ports::*;

#[cfg(test)]
mod guards;
