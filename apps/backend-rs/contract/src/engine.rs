//! What an engine says of itself and the limits of its protocol
//! (docs/ai-service-protocols.md), as AI-Router answers them: the types the
//! app reads (`GET /v1/engines`) and the shapes an output must have.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The most text one speech request carries (Unicode scalar values); the
/// caller splits a longer text at its sentences.
pub const SPEECH_TEXT_MAX_CHARS: usize = 1_000;
/// The most one speech reply may be.
pub const SPEECH_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// The most one generated image may be.
pub const IMAGE_OUTPUT_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// The most one generated piece of music may be.
pub const MUSIC_OUTPUT_MAX_BYTES: u64 = 512 * 1024 * 1024;
/// The most one score may be: 64,000 characters of four bytes.
pub const SCORE_OUTPUT_MAX_BYTES: u64 = 256 * 1024;
/// The most the events of a recording (JSON) or their MIDI file may be (YuE2-V100's own limit,
/// music-gen-transcribe-formats-2026-12-14.md).
pub const SCORE_EVENTS_MAX_BYTES: u64 = 8 * 1024 * 1024;
/// The music protocols' text limits (`music-gen` and YuE2-Turbo's alike).
pub const MUSIC_TAGS_MAX_CHARS: usize = 2_000;
pub const MUSIC_LYRICS_MAX_CHARS: usize = 16_000;
pub const SCORE_MAX_CHARS: usize = 64_000;
/// The most outputs one job may have.
pub const JOB_OUTPUTS_MAX: usize = 16;
/// How often a running job is asked about.
pub const JOB_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// The longest a job may take, queued and running, before the backend gives
/// up on the engine and deletes it: a piece of music takes minutes, and an
/// engine that says `running` for ever would hold the GPU group and one of
/// the user's places for as long.
pub const JOB_MAX_WAIT: Duration = Duration::from_secs(3 * 3600);

/// The most one stem of `input_bytes` of WAV may be: a stem is as long as
/// its input, and may come back in 32-bit samples.
pub fn separation_stem_max_bytes(input_bytes: u64) -> u64 {
    input_bytes.saturating_mul(2).saturating_add(1024 * 1024)
}

/// What an engine says of itself (`GET /api/ai/about`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct EngineAbout {
    pub engine: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    /// What the screens must show for it (a training set's attribution).
    #[serde(default)]
    pub credits: Vec<Credit>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct Credit {
    pub text: String,
    /// Only an `http(s)://` link is kept.
    #[serde(default)]
    pub url: Option<String>,
}

/// One voice of a speech engine (`GET /api/ai/voices`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct Voice {
    pub id: String,
    pub name: String,
    /// The language's primary tag (`ja`, `en`).
    pub lang: String,
    /// The character and the style of a voice of the VOICEVOX/COEIROINK wrapper (`ずんだもん`,
    /// `ノーマル`; `name` is both), and the character's id at its engine (what its pictures and
    /// terms are found by). The router writes them for the wrapper's voices only: a protocol
    /// engine's are not taken (sskrc/ai-router#23 D).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_uuid: Option<String>,
}

impl Voice {
    /// A voice of these three, with nothing of a character.
    pub fn plain(id: impl Into<String>, name: impl Into<String>, lang: impl Into<String>) -> Self {
        Self { id: id.into(), name: name.into(), lang: lang.into(), speaker: None, style: None, speaker_uuid: None }
    }
}

/// One model of a separation engine (`GET /api/ai/models`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct SeparationModel {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    pub stems: Vec<String>,
}

/// One model of a background-removal engine (`GET /api/ai/background-removal`,
/// birefnet-background-removal-2026-12-01.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundRemovalModel {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// What a background-removal engine answers with: the picture with the
/// foreground's transparency, or the transparency alone (a grey PNG).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CutOutput {
    #[default]
    Rgba,
    Mask,
}

impl CutOutput {
    pub const ALL: [CutOutput; 2] = [CutOutput::Rgba, CutOutput::Mask];

    pub fn as_str(self) -> &'static str {
        match self {
            CutOutput::Rgba => "rgba",
            CutOutput::Mask => "mask",
        }
    }

    pub fn of(said: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|output| output.as_str() == said)
    }
}

/// The kind of bytes an output must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputShape {
    /// A PCM WAV (speech; the separation's stems may be FLAC too: `Audio`).
    Wav,
    /// WAV, FLAC, MP3 or Ogg.
    Audio,
    Png,
    /// A score: ABC as text (`text/vnd.abc`, or plain text), UTF-8.
    Score,
    /// The events a recording was heard as (`application/json`): an object, read whole after it is
    /// fetched (music-gen-transcribe-formats-2026-12-14.md).
    Events,
    /// A standard MIDI file (`audio/midi`).
    Midi,
}

impl OutputShape {
    /// Whether `content_type` and the first bytes agree on a kind this shape
    /// takes.
    pub fn accepts(self, content_type: &str, head: &[u8]) -> bool {
        let essence = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        let wav = matches!(essence.as_str(), "audio/wav" | "audio/x-wav" | "audio/wave") && head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE";
        match self {
            OutputShape::Wav => wav,
            OutputShape::Audio => {
                wav || (essence == "audio/flac" && head.starts_with(b"fLaC"))
                    || (matches!(essence.as_str(), "audio/mpeg" | "audio/mp3")
                        && (head.starts_with(b"ID3") || (head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0)))
                    || (essence == "audio/ogg" && head.starts_with(b"OggS"))
            }
            OutputShape::Png => essence == "image/png" && head.starts_with(b"\x89PNG\r\n\x1a\n"),
            OutputShape::Score => matches!(essence.as_str(), "text/vnd.abc" | "text/plain") && !head.contains(&0),
            OutputShape::Events => essence == "application/json" && head.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{'),
            OutputShape::Midi => matches!(essence.as_str(), "audio/midi" | "audio/x-midi" | "audio/mid") && head.starts_with(b"MThd"),
        }
    }

    /// The shape of an output of `content_type`, of those a score of a recording comes as.
    pub fn of_score(content_type: &str) -> Option<Self> {
        let essence = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        match essence.as_str() {
            "text/vnd.abc" | "text/plain" => Some(Self::Score),
            "application/json" => Some(Self::Events),
            "audio/midi" | "audio/x-midi" | "audio/mid" => Some(Self::Midi),
            _ => None,
        }
    }
}

/// The file extension of an audio `content_type` the protocol allows
/// (`OutputShape::Audio`); `None` for any other.
pub fn audio_extension(content_type: &str) -> Option<&'static str> {
    match content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("wav"),
        "audio/flac" => Some("flac"),
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/ogg" => Some("ogg"),
        _ => None,
    }
}

/// What the clip service answers for search queries.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct EncodedTexts {
    pub model: Option<String>,
    pub vectors: Vec<Option<Vec<f32>>>,
}
