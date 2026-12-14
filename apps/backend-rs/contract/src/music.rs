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

/// How much time an engine spends on a piece, by a step it names: what each
/// step does (YuE2's sampling steps, ACE-Step's) is the engine's own, the
/// backend never sees its name (music-gen-yue2-recommendations-2026-12-14.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum MusicQuality {
    /// Sooner, at some cost to the sound.
    Draft,
    /// The engine's usual: the same as asking none.
    Standard,
    /// Longer, for a better sound.
    High,
}

impl MusicQuality {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "draft" => Some(Self::Draft),
            "standard" => Some(Self::Standard),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

/// What a score of a recording is written as (music-gen-transcribe-formats-2026-12-14.md): YuE2's
/// ABC, the events heard before they are folded into it (JSON), a MIDI file of those events, or all
/// three. ABC alone is asked the protocol's way (`POST /api/ai/generate` with `only_score`); the
/// others of an engine that says it makes them (`GET /api/ai/transcribe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ScoreFormat {
    Abc,
    Json,
    Midi,
    All,
}

impl ScoreFormat {
    pub const ALL: [ScoreFormat; 4] = [ScoreFormat::Abc, ScoreFormat::Json, ScoreFormat::Midi, ScoreFormat::All];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Abc => "abc",
            Self::Json => "json",
            Self::Midi => "midi",
            Self::All => "all",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|format| format.as_str() == text)
    }

    /// The formats an engine names, those this protocol knows, each once: a name it does not know
    /// is left out, not the whole answer (`all` came after the others).
    pub fn read_said(said: &[String]) -> Vec<Self> {
        let mut formats = Vec::new();
        dedup_into(&mut formats, &said.iter().filter_map(|name| Self::parse(name)).collect::<Vec<_>>());
        formats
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
    /// The qualities it may be asked for; none (an engine that does not say):
    /// it is asked none, and the field is not sent to it.
    #[serde(default)]
    pub qualities: Vec<MusicQuality>,
    /// What it writes a score of a recording as besides the protocol's own ABC (`GET
    /// /api/ai/transcribe`'s `formats`); AI-Router fills it, an engine that has no such way has
    /// none. Read loosely: a format it does not know is dropped.
    #[serde(default, deserialize_with = "loose_formats")]
    pub score_formats: Vec<ScoreFormat>,
}

fn loose_formats<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<ScoreFormat>, D::Error> {
    let said = Vec::<String>::deserialize(deserializer)?;
    Ok(ScoreFormat::read_said(&said))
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
            qualities: Vec::new(),
            score_formats: Vec::new(),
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
        dedup(&mut self.plans);
        dedup(&mut self.qualities);
        dedup(&mut self.score_formats);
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
        Self {
            length: if self.length == other.length { self.length } else { MusicLength::Capped },
            max_seconds: self.max_seconds.max(other.max_seconds),
            min_seconds: self.min_seconds.min(other.min_seconds),
            score: self.score.or(other.score),
            plans: union(&self.plans, &other.plans),
            instrumental: self.instrumental || other.instrumental,
            audio_input: self.audio_input || other.audio_input,
            qualities: union(&self.qualities, &other.qualities),
            score_formats: union(&self.score_formats, &other.score_formats),
        }
    }

    /// Whether a score of a recording may be asked of it as `format`: ABC the protocol's way where
    /// it takes a recording and makes scores, the others where it said it writes them.
    pub fn writes_score_as(&self, format: ScoreFormat) -> bool {
        match format {
            ScoreFormat::Abc => self.audio_input && self.scores(),
            other => self.score_formats.contains(&other),
        }
    }

    /// Whether it may be asked for `quality`.
    pub fn takes_quality(&self, quality: MusicQuality) -> bool {
        self.qualities.contains(&quality)
    }
}

/// What either of two lists has, each once, `mine` first.
fn union<T: Copy + PartialEq>(mine: &[T], theirs: &[T]) -> Vec<T> {
    let mut all = mine.to_vec();
    dedup_into(&mut all, theirs);
    all
}

/// `items` with each kept once, in the order first seen.
fn dedup<T: Copy + PartialEq>(items: &mut Vec<T>) {
    let all = std::mem::take(items);
    dedup_into(items, &all);
}

fn dedup_into<T: Copy + PartialEq>(items: &mut Vec<T>, more: &[T]) {
    for item in more {
        if !items.contains(item) {
            items.push(*item);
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
        assert_eq!(joined, MusicCapabilities { length: MusicLength::Capped, max_seconds: 360, min_seconds: 5, score: Some(ScoreDialect::AbcYue2), plans: vec![MusicPlan::Full, MusicPlan::Melody, MusicPlan::Off], instrumental: true, audio_input: true, qualities: Vec::new(), score_formats: Vec::new() });
        assert_eq!(seconds.joined(&scores), joined, "in either order");
        assert_eq!(seconds.joined(&seconds), seconds, "one engine's alone is its own");
        let lyrics = MusicCapabilities { length: MusicLength::Lyrics, ..scores.clone() };
        assert_eq!(lyrics.joined(&seconds).length, MusicLength::Capped);
    }

    /// The qualities an engine says (sskrc/ai-router#27): none when it says none, each once, and the
    /// rows of a family together take what some row takes.
    #[test]
    fn the_qualities_are_what_the_engine_says() {
        let silent = read(r#"{"length": "capped", "max_seconds": 360, "score": "abc-yue2", "plans": ["full"]}"#).unwrap();
        assert!(silent.qualities.is_empty() && !silent.takes_quality(MusicQuality::Standard));
        let yue2 = read(r#"{"length": "capped", "max_seconds": 360, "score": "abc-yue2", "plans": ["full", "full"], "qualities": ["draft", "high", "draft", "standard"]}"#).unwrap();
        assert_eq!((yue2.plans.clone(), yue2.qualities.clone()), (vec![MusicPlan::Full], vec![MusicQuality::Draft, MusicQuality::High, MusicQuality::Standard]));
        assert!(read(r#"{"length": "capped", "max_seconds": 360, "score": null, "qualities": ["best"]}"#).is_err(), "a step the protocol has not is no answer, as a plan it has not");
        let ace = read(r#"{"length": "duration", "max_seconds": 240, "score": null, "qualities": ["standard"]}"#).unwrap();
        assert_eq!(silent.joined(&yue2).qualities, yue2.qualities);
        assert_eq!(ace.joined(&yue2).qualities, vec![MusicQuality::Standard, MusicQuality::Draft, MusicQuality::High]);
        assert!(MusicCapabilities::yue2_turbo().qualities.is_empty(), "YuE2-Turbo's API has no such field");
        assert_eq!((MusicQuality::parse(" High "), MusicQuality::parse("best")), (Some(MusicQuality::High), None));
    }

    /// The formats an engine's way of transcribing says (music-gen-transcribe-formats-2026-12-14.md):
    /// what it does not know is dropped, not the answer; ABC is the protocol's way of any engine
    /// that takes a recording and makes scores.
    #[test]
    fn the_score_formats_are_read_loosely() {
        let said = |names: &[&str]| ScoreFormat::read_said(&names.iter().map(|name| name.to_string()).collect::<Vec<_>>());
        assert_eq!(said(&["all", "abc", "json", "midi"]), vec![ScoreFormat::All, ScoreFormat::Abc, ScoreFormat::Json, ScoreFormat::Midi]);
        assert_eq!(said(&["midi", "musicxml", "MIDI"]), vec![ScoreFormat::Midi]);
        let caps: MusicCapabilities = serde_json::from_str(r#"{"length": "capped", "max_seconds": 300, "score": "abc-yue2", "plans": ["full"], "audio_input": true, "score_formats": ["json", "png"]}"#).unwrap();
        assert_eq!(caps.score_formats, vec![ScoreFormat::Json]);
        assert!(caps.writes_score_as(ScoreFormat::Abc) && caps.writes_score_as(ScoreFormat::Json) && !caps.writes_score_as(ScoreFormat::Midi));
        let deaf = MusicCapabilities { audio_input: false, ..caps.clone() };
        assert!(!deaf.writes_score_as(ScoreFormat::Abc));
        let none = read(r#"{"length": "capped", "max_seconds": 360, "score": "abc-yue2"}"#).unwrap();
        assert!(none.score_formats.is_empty());
        assert_eq!(none.joined(&caps).score_formats, vec![ScoreFormat::Json]);
        assert_eq!(ScoreFormat::parse(" Midi "), Some(ScoreFormat::Midi));
    }
}
