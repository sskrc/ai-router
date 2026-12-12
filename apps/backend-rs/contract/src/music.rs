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

/// The shortest piece the protocol lets a request ask for, in seconds.
pub const MUSIC_MIN_SECONDS: u32 = 5;

fn shortest() -> u32 {
    MUSIC_MIN_SECONDS
}

/// What a music engine makes (`music-gen`'s `GET /api/ai/music`; fixed for
/// YuE2-Turbo).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct MusicCapabilities {
    pub length: MusicLength,
    /// The longest piece, in seconds.
    pub max_seconds: u32,
    /// The shortest piece it makes when asked for seconds (`length` `duration`
    /// or `capped`); an engine that does not say it makes the protocol's
    /// shortest, [`MUSIC_MIN_SECONDS`] (ACE-Step's is 10:
    /// ace-step-music-gen-2026-12-12.md).
    #[serde(default = "shortest")]
    pub min_seconds: u32,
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
            min_seconds: MUSIC_MIN_SECONDS,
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
        if !(MUSIC_MIN_SECONDS..=self.max_seconds).contains(&self.min_seconds) {
            return Err("the engine's shortest piece is outside 5 seconds to its longest".to_string());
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

    /// Whether a piece of `seconds` may be asked of it, a row allowing pieces
    /// of up to `row_limit` seconds.
    pub fn takes_seconds(&self, seconds: u32, row_limit: u32) -> bool {
        self.length.takes_seconds() && (self.min_seconds..=self.max_seconds.min(row_limit)).contains(&seconds)
    }

    /// What the rows of one family make together, as a caller is told it
    /// (`GET /v1/engines`): what some row makes. The longest is the longest
    /// of them, the shortest the shortest, and a length the rows disagree
    /// on is `capped` (seconds may be given or left out), since a request is
    /// given to a row that makes it (ace-step-music-gen-2026-12-12.md).
    pub fn joined(&self, other: &Self) -> Self {
        let mut plans = self.plans.clone();
        plans.extend(other.plans.iter().copied().filter(|plan| !self.plans.contains(plan)));
        Self {
            length: if self.length == other.length { self.length } else { MusicLength::Capped },
            max_seconds: self.max_seconds.max(other.max_seconds),
            min_seconds: self.min_seconds.min(other.min_seconds),
            score: self.score.or(other.score),
            plans,
            instrumental: self.instrumental || other.instrumental,
            audio_input: self.audio_input || other.audio_input,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> Result<MusicCapabilities, String> {
        serde_json::from_str::<MusicCapabilities>(json).map_err(|error| error.to_string())?.checked()
    }

    /// ACE-Step's answer (sskrc/ai-router#26) reads, its shortest the protocol's when it says none.
    #[test]
    fn the_shortest_piece_is_five_seconds_unless_the_engine_says() {
        let ace = read(r#"{"length": "duration", "max_seconds": 240, "score": null, "plans": [], "instrumental": true, "audio_input": false}"#).unwrap();
        assert_eq!((ace.min_seconds, ace.max_seconds, ace.scores()), (5, 240, false));
        let said = read(r#"{"length": "duration", "max_seconds": 240, "min_seconds": 10, "score": null}"#).unwrap();
        assert_eq!(said.min_seconds, 10);
        assert!(!said.takes_seconds(9, 600) && said.takes_seconds(10, 600) && said.takes_seconds(240, 600) && !said.takes_seconds(121, 120));
        assert!(read(r#"{"length": "duration", "max_seconds": 240, "min_seconds": 4, "score": null}"#).is_err());
        assert!(read(r#"{"length": "duration", "max_seconds": 240, "min_seconds": 241, "score": null}"#).is_err());
        assert!(!MusicCapabilities::yue2_turbo().takes_seconds(30, 600), "a piece of lyrics takes no seconds");
    }

    /// Two rows of one family, one of YuE2's scores and one of seconds: a caller is told what either makes.
    #[test]
    fn the_rows_of_a_family_are_joined_as_what_some_row_makes() {
        let scores = read(r#"{"length": "capped", "max_seconds": 360, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": false, "audio_input": true}"#).unwrap();
        let seconds = read(r#"{"length": "duration", "max_seconds": 240, "min_seconds": 10, "score": null, "plans": [], "instrumental": true}"#).unwrap();
        let joined = scores.joined(&seconds);
        assert_eq!(joined, MusicCapabilities { length: MusicLength::Capped, max_seconds: 360, min_seconds: 5, score: Some(ScoreDialect::AbcYue2), plans: vec![MusicPlan::Full, MusicPlan::Melody, MusicPlan::Off], instrumental: true, audio_input: true });
        assert_eq!(seconds.joined(&scores), joined, "in either order");
        assert_eq!(seconds.joined(&seconds), seconds, "one engine's alone is its own");
        let lyrics = MusicCapabilities { length: MusicLength::Lyrics, ..scores.clone() };
        assert_eq!(lyrics.joined(&seconds).length, MusicLength::Capped);
    }
}
