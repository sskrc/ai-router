//! A reading's accent phrases (sskrc/ai-router#23): VOICEVOX's `AccentPhrase` (Engine 0.26.1), what
//! `POST /v1/audio/accent-phrases` answers and `POST /v1/audio/speech` takes back as `accent_phrases`.
//! The shape both sides read; the router's checks of it are its own (`ai-router-core`'s `tts_wrapper::accent`).
//!
//! A mora's pitch and lengths are VOICEVOX's alone: a COEIROINK voice's phrases have none.

use serde::{Deserialize, Serialize};

/// One mora.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mora {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consonant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consonant_length: Option<f64>,
    pub vowel: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vowel_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<f64>,
}

impl Mora {
    /// The pause after a phrase, with nothing said of its length.
    pub fn pause() -> Self {
        Self { text: "、".to_string(), consonant: None, consonant_length: None, vowel: "pau".to_string(), vowel_length: None, pitch: None }
    }

    /// Whether its vowel is devoiced (VOICEVOX writes it upper case).
    pub fn is_devoiced(&self) -> bool {
        matches!(self.vowel.as_str(), "A" | "I" | "U" | "E" | "O")
    }

    /// Whether it says all VOICEVOX needs to make its sound: a pitch, a vowel's length, and a
    /// consonant's length when it has a consonant.
    pub fn is_whole(&self) -> bool {
        self.pitch.is_some() && self.vowel_length.is_some() && (self.consonant.is_none() || self.consonant_length.is_some())
    }

    /// Whether it says any of what only VOICEVOX takes (a pitch or a length).
    pub fn has_sound(&self) -> bool {
        self.pitch.is_some() || self.vowel_length.is_some() || self.consonant_length.is_some()
    }
}

/// One accent phrase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccentPhrase {
    pub moras: Vec<Mora>,
    /// The mora the pitch falls after, 1-based (1 to the number of moras).
    pub accent: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_mora: Option<Mora>,
    #[serde(default)]
    pub is_interrogative: bool,
}

impl AccentPhrase {
    /// Its moras, and the pause after it when it has one.
    pub fn moras_and_pause(&self) -> impl Iterator<Item = &Mora> {
        self.moras.iter().chain(self.pause_mora.iter())
    }
}

/// What the wrapper says of a text it could not read whole (`POST /kana`'s `warnings`): the characters
/// no engine reads and their places (0-based, in characters).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingWarning {
    pub code: String,
    pub characters: Vec<String>,
    pub positions: Vec<u32>,
}

