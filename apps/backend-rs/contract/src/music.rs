//! What a music engine makes, as AI-Router answers it (`GET /v1/engines`).

use serde::{Deserialize, Serialize};


/// How the engine plans a piece: a score of melody and chords first, of the
/// melody only, or none (YuE2's `cot`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum MusicPlan {
    Full,
    Melody,
    Off,
}

impl MusicPlan {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "full" => Some(Self::Full),
            "melody" => Some(Self::Melody),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Melody => "melody",
            Self::Off => "off",
        }
    }
}

/// What decides a piece's length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum MusicLength {
    /// The seconds it is asked for.
    Duration,
    /// Its lyrics and score (YuE2-Turbo): it is asked for no length.
    Lyrics,
    /// Its lyrics and score, stopped at the seconds it is asked for (YuE2 on
    /// ComfyUI, whose node takes the longest it may make): `duration` is the
    /// longest the piece may be, and may be left out (the engine's longest).
    /// A piece whose lyrics end sooner ends sooner.
    Capped,
}

impl MusicLength {
    /// Whether a request may say how long the piece is (`duration`).
    pub fn takes_seconds(self) -> bool {
        matches!(self, Self::Duration | Self::Capped)
    }
}

/// The kinds of score there are: YuE2's dialect of ABC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub enum ScoreDialect {
    #[serde(rename = "abc-yue2")]
    AbcYue2,
}

/// What a music engine makes (`music-gen`'s `GET /api/ai/music`; fixed for
/// YuE2-Turbo).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct MusicCapabilities {
    pub length: MusicLength,
    /// The longest piece, in seconds.
    pub max_seconds: u32,
    pub score: Option<ScoreDialect>,
    /// The plans it takes; none when it makes no scores.
    #[serde(default)]
    pub plans: Vec<MusicPlan>,
    /// It makes an instrumental when given no lyrics.
    #[serde(default)]
    pub instrumental: bool,
    /// It takes a recording to make a song of (a cover): the recording is
    /// transcribed and the piece follows its score.
    #[serde(default)]
    pub audio_input: bool,
}

impl MusicCapabilities {
    /// What YuE2-Turbo makes: YuE2's songs and scores, about six minutes at
    /// the most (9,000 semantic tokens), lyrics required. It makes covers of
    /// a recording (its own `/v1/covers`), so it takes audio.
    pub fn yue2_turbo() -> Self {
        Self {
            length: MusicLength::Lyrics,
            max_seconds: 360,
            score: Some(ScoreDialect::AbcYue2),
            plans: vec![MusicPlan::Full, MusicPlan::Melody, MusicPlan::Off],
            instrumental: false,
            audio_input: true,
        }
    }

    /// Kept only when it says something the protocol allows.
    pub fn checked(mut self) -> Result<Self, String> {
        if !(5..=3_600).contains(&self.max_seconds) {
            return Err("the engine's longest piece is outside 5 to 3600 seconds".to_string());
        }
        if self.score.is_none() {
            self.plans.clear();
        }
        self.plans.dedup();
        Ok(self)
    }

    /// Whether it takes and makes scores.
    pub fn scores(&self) -> bool {
        self.score.is_some()
    }
}
