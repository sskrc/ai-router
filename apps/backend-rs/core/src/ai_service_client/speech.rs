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
use bytes::Bytes;
use std::time::Duration;
use tokio::sync::mpsc;

/// The wrapper's settings for a reading: how high, how lively, how loud,
/// and whether the text is AquesTalk-style kana notation rather than plain
/// text. Only the wrapper takes them (its engines have the notions); a
/// protocol engine is refused them here. The router never sends them to one:
/// for a row of its family it leaves them out and says so (`X-AI-Ignored`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReadingSettings {
    /// The pitch, −1 to 1.
    pub pitch: Option<f64>,
    /// The intonation, 0 to 4.
    pub intonation: Option<f64>,
    /// The volume, 0 to 4.
    pub volume: Option<f64>,
    /// The silence before and after the voice, in seconds, 0 to 5 (sskrc/ai-router#23).
    pub pre_phoneme_length: Option<f64>,
    pub post_phoneme_length: Option<f64>,
    /// The text is kana notation (`kana: true` at the wrapper).
    pub kana: bool,
}

impl ReadingSettings {
    /// Whether any of them is asked.
    pub fn any(&self) -> bool {
        !self.asked().is_empty()
    }

    /// The names of the fields asked (`kana` only when `true`): what a row of another
    /// engine leaves out and says it did (`X-AI-Ignored`).
    pub fn asked(&self) -> Vec<&'static str> {
        [
            ("pitch", self.pitch.is_some()),
            ("intonation", self.intonation.is_some()),
            ("volume", self.volume.is_some()),
            ("pre_phoneme_length", self.pre_phoneme_length.is_some()),
            ("post_phoneme_length", self.post_phoneme_length.is_some()),
            ("kana", self.kana),
        ]
            .into_iter()
            .filter_map(|(name, asked)| asked.then_some(name))
            .collect()
    }
}

/// The range of a number of a reading and what the engine reads when it is not sent: the
/// wrapper's table (the `API.md` of tts-wrapper's repository), the one place the request, the wrapper's
/// client and `GET /v1/engines` read it from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingRange {
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

impl SettingRange {
    pub fn contains(&self, value: f64) -> bool {
        (self.min..=self.max).contains(&value)
    }
}

/// The speed, which every engine takes.
pub const SPEED: SettingRange = SettingRange { min: 0.5, max: 2.0, default: 1.0 };
/// The wrapper's own.
pub const PITCH: SettingRange = SettingRange { min: -1.0, max: 1.0, default: 0.0 };
pub const INTONATION: SettingRange = SettingRange { min: 0.0, max: 4.0, default: 1.0 };
pub const VOLUME: SettingRange = SettingRange { min: 0.0, max: 4.0, default: 1.0 };
/// The silence before and after the voice (`pre_phoneme_length`, `post_phoneme_length`), in seconds.
pub const PHONEME_LENGTH: SettingRange = SettingRange { min: 0.0, max: 5.0, default: 0.1 };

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
    /// `settings` are the wrapper's; a protocol engine takes none of them.
    pub async fn speech(&self, request: &SpeechRequest<'_>, settings: &ReadingSettings, timeout: Duration) -> Result<Vec<u8>, String> {
        match self {
            Self::Protocol(service) => match settings.any() {
                true => Err("this engine takes no reading settings".to_string()),
                false => service.speech(request, timeout).await,
            },
            Self::Wrapper(wrapper) => wrapper.speech(request, settings, timeout).await,
        }
    }

    /// Streamed WAV of one piece of text. For `Wrapper`, calls `POST /tts/stream`; for a
    /// protocol engine without a streaming route, synthesizes the piece and emits it once.
    pub async fn speech_stream(&self, request: &SpeechRequest<'_>, settings: &ReadingSettings, timeout: Duration) -> Result<mpsc::Receiver<Result<Bytes, String>>, String> {
        match self {
            Self::Protocol(service) => match settings.any() {
                true => Err("this engine takes no reading settings".to_string()),
                false => {
                    let wav = service.speech(request, timeout).await?;
                    let (tx, rx) = mpsc::channel(1);
                    let _ = tx.send(Ok(Bytes::from(wav))).await;
                    Ok(rx)
                }
            },
            Self::Wrapper(wrapper) => wrapper.speech_stream(request, settings, timeout).await,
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

    /// The wrapper's settings are refused for a protocol engine, before it is asked anything.
    #[tokio::test]
    async fn a_protocol_engine_takes_no_reading_settings() {
        let engine = SpeechEngine::for_row(reqwest::Client::new(), &AiEndpoint::new("kokoro", "http://127.0.0.1:9", "g")).unwrap();
        let request = SpeechRequest { text: "hi", voice: "af_heart", speed: 1.0, lang: "en" };
        let settings = ReadingSettings { pitch: Some(0.1), ..ReadingSettings::default() };
        let error = engine.speech(&request, &settings, Duration::from_secs(1)).await.unwrap_err();
        assert!(error.contains("no reading settings"), "{error}");
    }
}
