//! The VOICEVOX/COEIROINK wrapper's own API (`tts-wrapper`,
//! new-backends-2026-11-15.md section 1 (b)): `GET /speakers`, `POST /tts`,
//! `GET /health`, `GET /engines`, `POST /unload`. Speech for the kind `tts`:
//! [`super::speech::SpeechEngine`] is the face the routes use, and the wrapper is
//! its second engine beside `AiService`.
//!
//! **A skeleton**: step T1 writes the bodies. The names and the shapes are
//! settled, the bodies answer [`super::own_api::NOT_YET`] (a row of the
//! family is then found down, and no call is sent to it). What T1 fills:
//!
//! - [`TtsWrapper::state`]: `GET /health` and `GET /engines` (RSS only: no
//!   `vram_bytes`).
//! - [`TtsWrapper::voices`]: `GET /speakers?engine=coeiroink` every time, and
//!   VOICEVOX's only while `GET /engines` says it runs (the last answer is
//!   kept: `GET /speakers` starts VOICEVOX); the ids written as `voicevox.3`,
//!   `coeiroink.<style>` (`Voice.id` has no `:`).
//! - [`TtsWrapper::about`]: made here, the wrapper has no `about`.
//! - [`TtsWrapper::speech`]: `POST /tts`, the WAV read up to its limit and checked.
//! - [`TtsWrapper::unload`]: `POST /unload`, a 409 asked again a few times.
//!
//! The wrapper's key (`TTS_API_KEY`, if its operator set one) is the row's `api_key`,
//! sent as `X-API-Key`; `GET /health` asks none and starts no engine (the liveness
//! probe). The row's URL is a private address (`Invalid::NeedsPrivateAddress`), and
//! what comes back is not believed.

use super::heavy::{EngineAbout, SpeechRequest, Voice};
use super::own_api::{EngineState, NOT_YET};
use crate::http::RowServer;
use std::time::Duration;

/// The wrapper at a row's URL, asked with the row's key (a proxy in front of
/// it may check one; the wrapper reads none).
#[derive(Debug, Clone)]
pub struct TtsWrapper {
    server: RowServer,
}

impl TtsWrapper {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: RowServer::x_api_key(client, base_url, api_key) }
    }

    pub fn base_url(&self) -> &str {
        self.server.base_url()
    }

    /// How the wrapper is: up, busy, which engine runs.
    pub async fn state(&self, _timeout: Duration) -> Result<EngineState, String> {
        Err(NOT_YET.to_string())
    }

    /// What the router says of the wrapper (it answers nothing of itself): the
    /// credits of VOICEVOX and COEIROINK, and that the characters' own terms apply.
    pub async fn about(&self, _timeout: Duration) -> Result<EngineAbout, String> {
        Err(NOT_YET.to_string())
    }

    /// The voices, as `Voice` of the protocol.
    pub async fn voices(&self, _timeout: Duration) -> Result<Vec<Voice>, String> {
        Err(NOT_YET.to_string())
    }

    /// The WAV of one piece of text.
    pub async fn speech(&self, _request: &SpeechRequest<'_>, _timeout: Duration) -> Result<Vec<u8>, String> {
        Err(NOT_YET.to_string())
    }

    /// Stop the engine that runs (`POST /unload`, without `force`).
    pub async fn unload(&self, _timeout: Duration) -> Result<(), String> {
        Err(NOT_YET.to_string())
    }
}
