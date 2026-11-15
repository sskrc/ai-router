//! Speech from text on either of its two protocols (new-backends-2026-11-15.md
//! section 1 (b)): an engine of `tts` (docs/ai-service-protocols.md,
//! `AiService`) or the VOICEVOX/COEIROINK wrapper's own API (`tts-wrapper`,
//! [`TtsWrapper`]).
//!
//! The two differ in their routes, their voices' ids and in what they say of
//! themselves, and the same kind of work (`tts`) is asked of both: the reading
//! (`POST /v1/audio/speech`) and the voices of `GET /v1/engines` work with one
//! [`SpeechEngine`] and never look at which it is. The family of the row picks
//! it here, once (the way [`super::music::MusicEngine`] does for music).

use super::heavy::{EngineAbout, SpeechRequest, Voice};
use super::tts_wrapper::TtsWrapper;
use super::AiService;
use crate::ai_services::{family_of, Family};
use std::time::Duration;

/// The speech engine of a row.
#[derive(Debug, Clone)]
pub enum SpeechEngine {
    Protocol(AiService),
    Wrapper(TtsWrapper),
}

impl SpeechEngine {
    /// The engine of `row`, by its family; `None` for a row that is not one of speech.
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Option<Self> {
        match family_of(&row.service)? {
            Family::Tts => Some(Self::Protocol(AiService::for_row(client, row))),
            Family::TtsWrapper => Some(Self::Wrapper(TtsWrapper::for_row(client, row))),
            _ => None,
        }
    }

    /// The engine, its license and the credits the screens show.
    pub async fn about(&self, timeout: Duration) -> Result<EngineAbout, String> {
        match self {
            Self::Protocol(service) => service.about(timeout).await,
            Self::Wrapper(wrapper) => wrapper.about(timeout).await,
        }
    }

    /// The voices (each one's `id` is a token of the protocol: `[A-Za-z0-9_.-]`, 64 at most).
    pub async fn voices(&self, timeout: Duration) -> Result<Vec<Voice>, String> {
        match self {
            Self::Protocol(service) => service.voices(timeout).await,
            Self::Wrapper(wrapper) => wrapper.voices(timeout).await,
        }
    }

    /// The WAV of one piece of text (at most `SPEECH_TEXT_MAX_CHARS` characters).
    pub async fn speech(&self, request: &SpeechRequest<'_>, timeout: Duration) -> Result<Vec<u8>, String> {
        match self {
            Self::Protocol(service) => service.speech(request, timeout).await,
            Self::Wrapper(wrapper) => wrapper.speech(request, timeout).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AiEndpoint;

    /// The family of the row picks the engine; a row of another kind of work has none.
    #[test]
    fn the_family_of_the_row_picks_the_engine() {
        let client = reqwest::Client::new();
        let engine = |service: &str| SpeechEngine::for_row(client.clone(), &AiEndpoint::new(service, "http://127.0.0.1:9", "g"));
        assert!(matches!(engine("kokoro"), Some(SpeechEngine::Protocol(_))));
        assert!(matches!(engine("tts-wrapper"), Some(SpeechEngine::Wrapper(_))));
        for service in ["whisper", "image-gen", "triposr", "hyperflow", "nope"] {
            assert!(engine(service).is_none(), "{service}");
        }
    }
}
