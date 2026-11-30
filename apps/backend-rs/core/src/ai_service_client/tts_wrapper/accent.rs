//! A reading's accent phrases (sskrc/ai-router#23): VOICEVOX's `AccentPhrase` (Engine 0.26.1), the shape
//! a caller is given (`POST /v1/audio/accent-phrases`) and gives back to be read
//! (`POST /v1/audio/speech` with `accent_phrases`).
//!
//! Neither side is believed: what the caller sends and what the wrapper or VOICEVOX answers is read
//! field by field into [`AccentPhrase`] and checked ([`phrases_of`]), and only that is passed on. The
//! fields kept are VOICEVOX's: a mora's kana, its consonant and vowel (an upper-case vowel is
//! devoiced), their lengths in seconds and its pitch; a phrase's moras, the mora its accent falls
//! after (1-based), the pause after it and whether it is a question.
//!
//! A mora's pitch and lengths are VOICEVOX's alone: the wrapper's `POST /kana` (the reading of every
//! voice) says none, and COEIROINK takes none (its `prosodyDetail` is the accent only). They are
//! optional here; [`create_kana`] writes what every engine reads, the wrapper's AquesTalk-style notation.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most phrases of one reading, the most moras of one phrase and of the whole reading. A reading
/// is at most 1,000 characters (`SPEECH_TEXT_MAX_CHARS`): a mora is a character or two, a phrase a few.
pub const PHRASES_MAX: usize = 1_000;
pub const PHRASE_MORAS_MAX: usize = 64;
pub const MORAS_MAX: usize = 2_000;
/// The most characters of a mora's kana (`キャ`, and the pause's `、`) and of a consonant or vowel (`ky`, `pau`).
const MORA_TEXT_MAX_CHARS: usize = 4;
const PHONEME_MAX_CHARS: usize = 4;
/// A mora's length (seconds) and pitch (VOICEVOX's log-frequency, some 5 to 6.5; 0 is silent) are
/// numbers in these bounds.
const LENGTH_MAX: f64 = 5.0;
const PITCH_MAX: f64 = 20.0;
/// The notation of a reading is at most this many characters (moras, marks and separators).
pub const KANA_MAX_CHARS: usize = 4_000;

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
    fn devoiced(&self) -> bool {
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
    fn every_mora(&self) -> impl Iterator<Item = &Mora> {
        self.moras.iter().chain(self.pause_mora.iter())
    }
}

/// Whether all of `phrases` say what VOICEVOX needs to make their sound ([`Mora::is_whole`]).
pub fn are_whole(phrases: &[AccentPhrase]) -> bool {
    phrases.iter().flat_map(AccentPhrase::every_mora).all(Mora::is_whole)
}

/// Whether any of `phrases` says a pitch or a length.
pub fn have_sound(phrases: &[AccentPhrase]) -> bool {
    phrases.iter().flat_map(AccentPhrase::every_mora).any(Mora::has_sound)
}

/// A character of the moras' kana: the katakana block (with `ー`, `ヴ` and the small letters).
fn is_katakana(ch: char) -> bool {
    ('\u{30A1}'..='\u{30FA}').contains(&ch) || ch == 'ー'
}

fn optional_number(value: &Value, field: &str, max: f64) -> Result<Option<f64>, String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(number) => number.as_f64().filter(|number| number.is_finite() && (0.0..=max).contains(number)).map(Some).ok_or_else(|| format!("a mora's {field} is a number from 0 to {max}")),
    }
}

fn phoneme(value: Option<&Value>, what: &str) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !text.is_empty() && text.chars().count() <= PHONEME_MAX_CHARS && text.chars().all(|ch| ch.is_ascii_alphabetic()) => Ok(Some(text.clone())),
        Some(_) => Err(format!("a mora's {what} is 1 to {PHONEME_MAX_CHARS} ASCII letters")),
    }
}

/// One mora, checked. `pause` is the pause after a phrase (its kana is a mark, not katakana).
fn mora_of(value: &Value, pause: bool) -> Result<Mora, String> {
    if !value.is_object() {
        return Err("a mora is an object".to_string());
    }
    let text = value.get("text").and_then(Value::as_str).filter(|text| !text.is_empty() && text.chars().count() <= MORA_TEXT_MAX_CHARS).ok_or_else(|| format!("a mora's text is 1 to {MORA_TEXT_MAX_CHARS} characters"))?;
    if pause {
        if text.chars().any(|ch| ch.is_control() || ch.is_alphanumeric()) {
            return Err("a pause's text is a mark".to_string());
        }
    } else if !text.chars().all(is_katakana) {
        return Err("a mora's text is katakana".to_string());
    }
    let vowel = phoneme(value.get("vowel"), "vowel")?.ok_or_else(|| "a mora has a vowel".to_string())?;
    Ok(Mora {
        text: text.to_string(),
        consonant: phoneme(value.get("consonant"), "consonant")?,
        consonant_length: optional_number(value, "consonant_length", LENGTH_MAX)?,
        vowel,
        vowel_length: optional_number(value, "vowel_length", LENGTH_MAX)?,
        pitch: optional_number(value, "pitch", PITCH_MAX)?,
    })
}

/// A list of accent phrases in VOICEVOX's shape, read field by field and checked: 1 to [`PHRASES_MAX`]
/// phrases of 1 to [`PHRASE_MORAS_MAX`] moras, at most [`MORAS_MAX`] in all; an accent from 1 to the
/// number of the phrase's moras. Fields that are not VOICEVOX's are left out. The error says what is wrong.
pub fn phrases_of(value: &Value) -> Result<Vec<AccentPhrase>, String> {
    let phrases = value.as_array().ok_or_else(|| "the accent phrases are a list".to_string())?;
    if phrases.is_empty() || phrases.len() > PHRASES_MAX {
        return Err(format!("a reading has 1 to {PHRASES_MAX} accent phrases"));
    }
    let mut total = 0usize;
    phrases
        .iter()
        .map(|phrase| {
            let moras = phrase.get("moras").and_then(Value::as_array).ok_or_else(|| "an accent phrase has a list of moras".to_string())?;
            if moras.is_empty() || moras.len() > PHRASE_MORAS_MAX {
                return Err(format!("an accent phrase has 1 to {PHRASE_MORAS_MAX} moras"));
            }
            total += moras.len();
            if total > MORAS_MAX {
                return Err(format!("a reading has at most {MORAS_MAX} moras"));
            }
            let accent = phrase.get("accent").and_then(Value::as_u64).filter(|accent| (1..=moras.len() as u64).contains(accent)).ok_or_else(|| "an accent phrase's accent is from 1 to its number of moras".to_string())? as u32;
            let pause_mora = match phrase.get("pause_mora") {
                None | Some(Value::Null) => None,
                Some(pause) => Some(mora_of(pause, true)?),
            };
            let is_interrogative = match phrase.get("is_interrogative") {
                None | Some(Value::Null) => false,
                Some(flag) => flag.as_bool().ok_or_else(|| "an accent phrase's is_interrogative is true or false".to_string())?,
            };
            Ok(AccentPhrase { moras: moras.iter().map(|mora| mora_of(mora, false)).collect::<Result<_, _>>()?, accent, pause_mora, is_interrogative })
        })
        .collect()
}

/// The wrapper's own shape of the phrases (`POST /kana`: each mora's `text`, `consonant`, `vowel`;
/// a phrase's `accent`, `pause` as a flag, `is_interrogative`) as VOICEVOX's, checked the same way.
/// A pause is a `、` of no length said. An empty list is no phrases (a text the engine cannot read).
pub fn plain_phrases_of(value: &Value) -> Result<Vec<AccentPhrase>, String> {
    let phrases = value.as_array().ok_or_else(|| "the accent phrases are a list".to_string())?;
    if phrases.is_empty() {
        return Ok(Vec::new());
    }
    let as_voicevox: Vec<Value> = phrases
        .iter()
        .map(|phrase| {
            let mut phrase = phrase.clone();
            if let Some(object) = phrase.as_object_mut() {
                let pause = object.remove("pause").and_then(|pause| pause.as_bool()).unwrap_or(false);
                object.insert("pause_mora".to_string(), if pause { serde_json::to_value(Mora::pause()).unwrap_or(Value::Null) } else { Value::Null });
            }
            phrase
        })
        .collect();
    phrases_of(&Value::Array(as_voicevox))
}

/// The AquesTalk-style notation of `phrases`, as VOICEVOX's `create_kana` (and the wrapper's) writes
/// it: `_` before a devoiced mora, `'` after the accent's mora, `？` for a question, `、` after a
/// phrase with a pause and `/` after one without (none after the last). What every engine of the
/// wrapper reads (`kana: true`): the accents, the pauses, the devoicing and the questions, no pitch
/// and no length.
pub fn create_kana(phrases: &[AccentPhrase]) -> String {
    let mut out = String::new();
    for (index, phrase) in phrases.iter().enumerate() {
        for (at, mora) in phrase.moras.iter().enumerate() {
            if mora.devoiced() {
                out.push('_');
            }
            out.push_str(&mora.text);
            if at + 1 == phrase.accent as usize {
                out.push('\'');
            }
        }
        if phrase.is_interrogative {
            out.push('？');
        }
        if index + 1 < phrases.len() {
            out.push(if phrase.pause_mora.is_some() { '、' } else { '/' });
        }
    }
    out
}

/// `phrases` as VOICEVOX takes them in a request (`POST /mora_data`): its `Mora` must have a `pitch` and a
/// `vowel_length` (and a consonant's length when it has one), so what is not said is sent as 0 — VOICEVOX
/// answers all of them anew, and [`fill_sound`] takes from that answer only what the caller did not say.
pub fn with_placeholders(phrases: &[AccentPhrase]) -> Vec<AccentPhrase> {
    let mut sent = phrases.to_vec();
    for mora in sent.iter_mut().flat_map(|phrase| phrase.moras.iter_mut().chain(phrase.pause_mora.iter_mut())) {
        mora.pitch.get_or_insert(0.0);
        mora.vowel_length.get_or_insert(0.0);
        if mora.consonant.is_some() {
            mora.consonant_length.get_or_insert(0.0);
        }
    }
    sent
}

/// Fill what `phrases` do not say of their moras' sound (a pitch, a length) from `filled`, the same
/// phrases as VOICEVOX answers them (`POST /mora_data`). What the caller said is kept. `filled` must
/// have the same phrases and moras (checked): if it does not, nothing is filled and that is the error.
pub fn fill_sound(phrases: &mut [AccentPhrase], filled: &[AccentPhrase]) -> Result<(), String> {
    let same = phrases.len() == filled.len()
        && phrases.iter().zip(filled).all(|(phrase, other)| {
            phrase.moras.len() == other.moras.len() && phrase.pause_mora.is_some() == other.pause_mora.is_some() && phrase.moras.iter().zip(&other.moras).all(|(mora, other)| mora.text == other.text)
        });
    if !same {
        return Err("VOICEVOX answered other accent phrases than it was given".to_string());
    }
    for (phrase, other) in phrases.iter_mut().zip(filled) {
        let pairs = phrase.moras.iter_mut().zip(&other.moras).chain(phrase.pause_mora.iter_mut().zip(other.pause_mora.iter()));
        for (mora, other) in pairs {
            mora.pitch = mora.pitch.or(other.pitch);
            mora.vowel_length = mora.vowel_length.or(other.vowel_length);
            if mora.consonant.is_some() {
                mora.consonant_length = mora.consonant_length.or(other.consonant_length);
            }
        }
    }
    Ok(())
}

/// What the wrapper says of a text it could not read whole (`POST /kana`'s `warnings`): the characters
/// no engine reads and their places (0-based, in characters).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingWarning {
    pub code: String,
    pub characters: Vec<String>,
    pub positions: Vec<u32>,
}

/// The most warnings, and characters of one, kept.
const WARNINGS_MAX: usize = 16;
const WARNING_CHARACTERS_MAX: usize = 200;

/// `POST /kana`'s warnings, checked: a code that is a short token, characters of a character or two
/// each (an emoji may be a few code points: 8 at most), places that fit a `u32`.
pub fn warnings_of(value: &Value) -> Vec<ReadingWarning> {
    let Some(warnings) = value.as_array() else {
        return Vec::new();
    };
    warnings
        .iter()
        .filter_map(|warning| {
            let code = warning.get("code")?.as_str().filter(|code| !code.is_empty() && code.len() <= 32 && code.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'))?.to_string();
            let characters = warning.get("characters").and_then(Value::as_array).map(|characters| characters.iter().filter_map(Value::as_str).filter(|ch| !ch.is_empty() && ch.chars().count() <= 8).take(WARNING_CHARACTERS_MAX).map(str::to_string).collect()).unwrap_or_default();
            let positions = warning.get("positions").and_then(Value::as_array).map(|positions| positions.iter().filter_map(Value::as_u64).filter_map(|at| u32::try_from(at).ok()).take(WARNING_CHARACTERS_MAX).collect()).unwrap_or_default();
            Some(ReadingWarning { code, characters, positions })
        })
        .take(WARNINGS_MAX)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tanaka() -> Value {
        json!([{"moras": [
            {"text": "タ", "consonant": "t", "consonant_length": 0.05, "vowel": "a", "vowel_length": 0.1, "pitch": 5.6},
            {"text": "ナ", "consonant": "n", "consonant_length": 0.04, "vowel": "a", "vowel_length": 0.1, "pitch": 5.9},
            {"text": "カ", "consonant": "k", "consonant_length": 0.06, "vowel": "a", "vowel_length": 0.1, "pitch": 5.8},
         ], "accent": 3, "pause_mora": {"text": "、", "consonant": null, "consonant_length": null, "vowel": "pau", "vowel_length": 0.3, "pitch": 0.0}, "is_interrogative": false},
         {"moras": [
            {"text": "デ", "consonant": "d", "consonant_length": 0.05, "vowel": "e", "vowel_length": 0.1, "pitch": 5.7},
            {"text": "ス", "consonant": "s", "consonant_length": 0.06, "vowel": "U", "vowel_length": 0.08, "pitch": 0.0},
         ], "accent": 1, "pause_mora": null, "is_interrogative": true, "something": "else"}])
    }

    /// VOICEVOX's phrases are read as they are, and written back with what VOICEVOX has (a field of
    /// another kind is left out).
    #[test]
    fn voicevoxs_phrases_are_read_and_written_back() {
        let phrases = phrases_of(&tanaka()).unwrap();
        assert_eq!(phrases.len(), 2);
        assert_eq!((phrases[0].accent, phrases[1].is_interrogative, phrases[0].pause_mora.as_ref().map(|pause| pause.vowel.as_str())), (3, true, Some("pau")));
        assert!(are_whole(&phrases) && have_sound(&phrases));
        let written = serde_json::to_value(&phrases).unwrap();
        assert!(written[1].get("something").is_none());
        assert_eq!(written[0]["moras"][0], json!({"text": "タ", "consonant": "t", "consonant_length": 0.05, "vowel": "a", "vowel_length": 0.1, "pitch": 5.6}));
        assert_eq!(phrases_of(&written).unwrap(), phrases, "what is written reads back the same");
    }

    /// What is not of the shape, or outside the bounds, is refused with what is wrong.
    #[test]
    fn phrases_outside_the_shape_are_refused() {
        let with = |path: &str, value: Value| {
            let mut phrases = tanaka();
            *phrases.pointer_mut(path).unwrap() = value;
            phrases_of(&phrases)
        };
        assert!(phrases_of(&json!([])).is_err());
        assert!(phrases_of(&json!({"moras": []})).is_err());
        assert!(with("/0/accent", json!(0)).is_err(), "the accent is 1-based");
        assert!(with("/0/accent", json!(4)).is_err(), "past the moras");
        assert!(with("/0/moras/0/text", json!("ta")).is_err(), "katakana");
        assert!(with("/0/moras/0/text", json!("タタタタタ")).is_err(), "too long");
        assert!(with("/0/moras/0/vowel", json!("a/../b")).is_err());
        assert!(with("/0/moras/0/consonant", json!(1)).is_err());
        assert!(with("/0/moras/0/pitch", json!(-1.0)).is_err());
        assert!(with("/0/moras/0/pitch", json!(1e9)).is_err());
        assert!(with("/0/moras/0/vowel_length", json!("0.1")).is_err());
        assert!(with("/0/pause_mora/text", json!("ア")).is_err(), "a pause is a mark");
        assert!(with("/1/is_interrogative", json!("yes")).is_err());
        let long = json!([{"moras": vec![json!({"text": "ア", "vowel": "a"}); PHRASE_MORAS_MAX + 1], "accent": 1}]);
        assert!(phrases_of(&long).is_err());
        let many = Value::Array(vec![json!({"moras": vec![json!({"text": "ア", "vowel": "a"}); 40], "accent": 1}); 51]);
        assert!(phrases_of(&many).unwrap_err().contains("moras"), "{} moras in all", 40 * 51);
    }

    /// The wrapper's own shape (`POST /kana`) is read as VOICEVOX's, with no pitch and no length.
    #[test]
    fn the_wrappers_plain_phrases_are_read_as_voicevoxs() {
        let plain = json!([{"moras": [{"text": "タ", "consonant": "t", "vowel": "a"}, {"text": "ロ", "consonant": "r", "vowel": "o"}, {"text": "ー", "consonant": null, "vowel": "o"}], "accent": 1, "pause": true, "is_interrogative": false},
                           {"moras": [{"text": "ス", "consonant": "s", "vowel": "U"}], "accent": 1, "pause": false, "is_interrogative": true}]);
        let phrases = plain_phrases_of(&plain).unwrap();
        assert_eq!(phrases[0].pause_mora, Some(Mora::pause()));
        assert_eq!(phrases[1].pause_mora, None);
        assert!(!are_whole(&phrases) && !have_sound(&phrases));
        assert_eq!(create_kana(&phrases), "タ'ロー、_ス'？");
        assert!(plain_phrases_of(&json!([])).unwrap().is_empty());
    }

    /// The notation is VOICEVOX's: the accent's mark after its mora, the devoiced mora marked, the
    /// question, and a pause or none between phrases.
    #[test]
    fn the_notation_is_written_as_voicevox_writes_it() {
        assert_eq!(create_kana(&phrases_of(&tanaka()).unwrap()), "タナカ'、デ'_ス？");
        let three = json!([{"moras": [{"text": "ア", "vowel": "a"}], "accent": 1}, {"moras": [{"text": "イ", "vowel": "i"}, {"text": "ウ", "vowel": "u"}], "accent": 2}, {"moras": [{"text": "エ", "vowel": "e"}], "accent": 1}]);
        assert_eq!(create_kana(&phrases_of(&three).unwrap()), "ア'/イウ'/エ'");
    }

    /// What VOICEVOX's `Mora` requires is in what is sent to it, the caller's values kept.
    #[test]
    fn what_voicevox_requires_is_sent() {
        let said = phrases_of(&json!([{"moras": [{"text": "タ", "consonant": "t", "vowel": "a", "pitch": 6.0}, {"text": "ー", "vowel": "a"}], "accent": 1, "pause_mora": {"text": "、", "vowel": "pau"}}])).unwrap();
        let sent = with_placeholders(&said);
        assert!(are_whole(&sent));
        let written = serde_json::to_value(&sent).unwrap();
        assert_eq!(written[0]["moras"][0], json!({"text": "タ", "consonant": "t", "consonant_length": 0.0, "vowel": "a", "vowel_length": 0.0, "pitch": 6.0}));
        assert_eq!(written[0]["moras"][1], json!({"text": "ー", "vowel": "a", "vowel_length": 0.0, "pitch": 0.0}));
        assert_eq!(written[0]["pause_mora"], json!({"text": "、", "vowel": "pau", "vowel_length": 0.0, "pitch": 0.0}));
    }

    /// What the caller did not say of a mora's sound is taken from VOICEVOX's answer; what it said is kept;
    /// an answer of other moras fills nothing.
    #[test]
    fn the_sound_not_said_is_filled_from_voicevox() {
        let mut said = phrases_of(&tanaka()).unwrap();
        said[0].moras[0].pitch = None;
        said[0].moras[1].vowel_length = None;
        said[0].moras[2].pitch = Some(6.5);
        let mut answered = phrases_of(&tanaka()).unwrap();
        answered[0].moras[0].pitch = Some(4.0);
        answered[0].moras[1].vowel_length = Some(0.2);
        answered[0].moras[2].pitch = Some(1.0);
        fill_sound(&mut said, &answered).unwrap();
        assert_eq!((said[0].moras[0].pitch, said[0].moras[1].vowel_length, said[0].moras[2].pitch), (Some(4.0), Some(0.2), Some(6.5)));
        answered[1].moras.pop();
        assert!(fill_sound(&mut said, &answered).is_err());
    }

    /// The warnings of a text that cannot be read are checked before they go to a caller.
    #[test]
    fn the_warnings_are_checked() {
        let warnings = warnings_of(&json!([{"code": "unreadable_characters", "characters": ["😀", "toolongtoolong", 5], "positions": [2, -1, 4294967296u64]}, {"code": "not a token"}, "x"]));
        assert_eq!(warnings, vec![ReadingWarning { code: "unreadable_characters".to_string(), characters: vec!["😀".to_string()], positions: vec![2] }]);
        assert!(warnings_of(&json!("nothing")).is_empty());
    }
}
