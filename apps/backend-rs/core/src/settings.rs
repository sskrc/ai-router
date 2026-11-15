//! Why a row of a table is refused: the reasons the checks of the endpoint
//! table ([`crate::config::check_ai_endpoints`]) and of the bundles
//! ([`crate::llm_bundles::check_model_bundles`]) give, as codes the admin screen
//! can translate (`Invalid`), and the place of the value that is wrong
//! (`SettingError`).
//!
//! The router's own configuration is a file and the rows of its database
//! (`router/src/config.rs`, `endpoints.rs`). The table of settings of the app that
//! first held this code (the mount, the sign-in, the photo switches) is not here.

use serde::Serialize;

/// What is wrong with a value, as a code the screens translate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Invalid {
    /// Empty where a value is needed.
    Required,
    /// Not what the setting holds (a JSON value of another shape).
    Malformed,
    /// A GPU group a YuE2-Turbo row shares with another service: Turbo
    /// keeps its weights on the device and cannot let them go for the other.
    GroupOfItsOwn,
    /// A row of an engine of its own API (`tts-wrapper`, `triposr`, `hyperflow`)
    /// whose URL is a public address, with a key or without: its calls would skip
    /// the GPU's queue (`takes_gpu`), the key would go to a public host (in the
    /// clear on `http://`), and the engines' one key is made for a trusted network.
    /// A loopback or private address only (new-backends-2026-11-15.md; behind a
    /// TLS proxy, the proxy's private name).
    NeedsPrivateAddress,
    /// An id a row or another bundle already has.
    IdTaken,
    /// A bundle's member that is not an LLM row of the endpoint table with
    /// a model.
    NotAnLlmRow,
}

/// One value that is wrong: the setting, and inside it the place of the
/// value (`ai_endpoints.1.url`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SettingError {
    pub field: String,
    #[serde(flatten)]
    pub invalid: Invalid,
}

impl SettingError {
    pub fn new(field: impl Into<String>, invalid: Invalid) -> Self {
        Self { field: field.into(), invalid }
    }
}
