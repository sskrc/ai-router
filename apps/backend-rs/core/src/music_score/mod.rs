//! YuE2's own score: the bounded two-voice ABC dialect (`abc-yue2`) the
//! music model writes as its plan and follows when it is given one
//! (yue2-music-backends-2026-10-29.md §4, yue2-capabilities-2026-10-29.md §3).
//!
//! The checks before a score is sent, the summary a tool returns, the
//! difference an edit made, the chord-free score of a cover, the
//! instrumental's voice transfer and the MusicXML the viewer draws and plays
//! all read a score here, once and the same way: a score that passes is
//! drawn and compared as the model will read it. A user's own MusicXML or
//! MIDI file becomes a score here too ([`import_musicxml()`],
//! [`import_midi()`]), written by the instrumental's writer and read back.
//!
//! The dialect is not ABC at large. A fixed eight-line header (`X:1`, a
//! blank `T:`, `M:`, `L:1/<power of two>`, `Q:1/4=<BPM>`, the `Vocal` and
//! `Ins` voice lines, `K:`), then groups of one to four measures: a
//! `V: Vocal` block and a `V: Ins` block, each optionally restating `M:` and
//! `K:`, after `% section` comments. Both voices are monophonic; chord
//! symbols (`"Am7"`) are written in `Vocal` only. Multipliers are 1, 2, 3, 4,
//! 6, 8, 12, 16, 24, 32 and 48 units; `Z`–`Z4` rest whole measures. An
//! accidental holds for its letter in every octave until the barline or a
//! key change, and an unmarked tied continuation keeps its pitch across a
//! barline. Tuplets, grace notes, note stacks, repeats, slurs, broken
//! rhythms, decorations, lyrics and other voices are refused, not guessed.
//!
//! Ported from the official YuE2 agent skill (multimodal-art-projection/YuE,
//! `skills/yue2-music/`), whose reading this follows token for token:
//! - `scripts/abc_tools.py` (Apache-2.0, Copyright (c) 2026 the YuE2
//!   authors): the reader (`parse`, `parse_bar`), `inspect`, `compare` and
//!   `strip-chords`; `references/abc-editing.md` (Apache-2.0) is its prose
//!   specification.
//! - `instrumental/scripts/instrumentalize.py` and `compile_score.py`, and
//!   `lyric_tags` of `instrumental/scripts/instrumental.py` (MIT, Copyright
//!   (c) 2026 yue2-music contributors): the transfer of the vocal melody to
//!   `Ins` and the section tags of its lyrics.
//!
//! What differs from the helpers:
//! - They stop at the first error; this reports up to fifty problems with
//!   their voice, bar and line, and reads on past a bad bar.
//! - A meter numerator or a tempo past `u32` is refused rather than read.
//! - [`compare()`] says where and how the notes and chords changed, not only
//!   whether they did; the tempo is reported beside the melody instead of
//!   failing it (the helper's `--allow-tempo-change` is the reading here).
//! - [`instrumentalize()`] is the helper's default: the vocal melody wins
//!   where it overlaps `Ins`, and the chords are kept.
//! - [`Score::section_tags`] reads the tune only, not the lines before `X:`.

mod compare;
#[cfg(test)]
mod fixtures;
mod import;
mod musicxml;
mod notation;
mod parse;
mod rewrite;

use serde::Serialize;

pub use compare::{compare, ChordChanges, Comparison, VoiceChanges};
pub use import::{import_midi, import_musicxml, Imported, TrackInfo, MAX_IMPORT_BYTES, MAX_IMPORT_SECONDS};
pub use parse::Score;
pub use rewrite::{instrumentalize, strip_chords, AffectedNote, Transfer};

use notation::{line_spans, TICKS_PER_QUARTER};

/// The name of the dialect, as the music engines' capabilities state it.
pub const DIALECT: &str = "abc-yue2";

/// One of the score's two voices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreVoice"))]
pub enum Voice {
    /// The sung melody; it also carries the chord symbols.
    Vocal,
    /// The instrumental melody: intros, interludes, solos.
    Ins,
}

impl Voice {
    /// The name in `V:` lines.
    pub fn name(self) -> &'static str {
        match self {
            Voice::Vocal => "Vocal",
            Voice::Ins => "Ins",
        }
    }
}

/// What kind of rule a problem breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreProblemCode"))]
pub enum ProblemCode {
    /// One of the eight header lines.
    Header,
    /// The groups: `V:` blocks, music lines, barlines, measure counts.
    Structure,
    /// Notation outside the dialect.
    Token,
    /// A multiplier, or a bar that does not fill its meter.
    Duration,
    Tie,
    Pitch,
    Rest,
    /// A chord symbol outside the vocabulary, or one in `Ins`.
    Chord,
    Key,
    Meter,
    /// The score is valid but the operation cannot be applied to it.
    Transform,
    /// A MusicXML or MIDI file cannot be made a score ([`import_musicxml()`],
    /// [`import_midi()`]).
    Import,
}

/// Why a score is refused, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreProblem"))]
pub struct Problem {
    pub code: ProblemCode,
    pub voice: Option<Voice>,
    /// The voice's measure, from 1.
    pub bar: Option<u32>,
    /// The line of the text given, from 1 (the lines before `X:` count).
    pub line: Option<u32>,
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut place = Vec::new();
        if let Some(line) = self.line {
            place.push(format!("line {line}"));
        }
        match (self.voice, self.bar) {
            (Some(voice), Some(bar)) => place.push(format!("{} bar {bar}", voice.name())),
            (Some(voice), None) => place.push(voice.name().to_string()),
            (None, Some(bar)) => place.push(format!("bar {bar}")),
            (None, None) => {}
        }
        if place.is_empty() {
            write!(f, "{}", self.message)
        } else {
            write!(f, "{}: {}", place.join(", "), self.message)
        }
    }
}

/// What a tool says of a score.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreSummary"))]
pub struct Summary {
    pub sections: Vec<SectionSummary>,
    pub bars: u32,
    /// The header's key (`C`, `F#m`).
    pub key: String,
    /// The header's meter (`4/4`).
    pub meter: String,
    pub tempo_bpm: u32,
    /// The chord symbols, each once, in the order they are first used.
    pub chords: Vec<String>,
    /// The length the score asks for at its tempo; the model may sing it a
    /// little longer or shorter.
    pub nominal_seconds: f64,
    /// Sounding notes, tied tokens counted once.
    pub vocal_notes: u32,
    pub ins_notes: u32,
    pub has_chords: bool,
}

/// One section: the bars from a `% name` comment to the next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreSectionSummary"))]
pub struct SectionSummary {
    /// `None` for bars before the first comment.
    pub name: Option<String>,
    pub bars: u32,
}

/// Splits a text at its first line beginning with `X:`: what comes before is
/// outside the tune in ABC, and the backend keeps a score's request there as
/// `%` comment lines. A text without an `X:` line is all tune, so reading it
/// reports the missing header where it is.
pub fn split_preamble(text: &str) -> (&str, &str) {
    let start = line_spans(text)
        .into_iter()
        .find(|&(start, end, _)| text[start..end].starts_with("X:"))
        .map_or(0, |(start, _, _)| start);
    text.split_at(start)
}

/// Reads and checks a score; a preamble before `X:` is skipped (its lines
/// still count in the problems' line numbers).
pub fn parse(text: &str) -> Result<Score, Vec<Problem>> {
    let (preamble, tune) = split_preamble(text);
    let offset = u32::try_from(line_spans(preamble).len()).unwrap_or(u32::MAX);
    parse::parse_tune(tune, offset)
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Score {
    /// The tune as given, from `X:` on.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn summary(&self) -> Summary {
        let total = self.vocal.bars.len();
        let sections = self
            .sections
            .iter()
            .enumerate()
            .map(|(index, section)| {
                let end = self.sections.get(index + 1).map_or(total, |next| next.first_bar);
                SectionSummary { name: section.name.clone(), bars: count(end - section.first_bar) }
            })
            .collect();
        let mut chords: Vec<String> = Vec::new();
        for chord in &self.vocal.chords {
            if !chords.contains(&chord.symbol) {
                chords.push(chord.symbol.clone());
            }
        }
        Summary {
            sections,
            bars: count(total),
            key: self.key.name.to_string(),
            meter: self.meter.to_string(),
            tempo_bpm: self.bpm,
            has_chords: !chords.is_empty(),
            chords,
            nominal_seconds: self.nominal_seconds(),
            vocal_notes: count(self.vocal.notes.len()),
            ins_notes: count(self.ins.notes.len()),
        }
    }

    /// The length at the score's tempo: its quarter notes × 60 ÷ BPM.
    pub fn nominal_seconds(&self) -> f64 {
        self.vocal.end() as f64 / TICKS_PER_QUARTER as f64 * 60.0 / f64::from(self.bpm)
    }

    /// The section comments as lyric tags (`[Verse]\n\n[Chorus]\n`), as the
    /// instrumental skill's `lyric_tags` writes the lyrics of a score with no
    /// sung words.
    pub fn section_tags(&self) -> String {
        let tags: Vec<String> = line_spans(&self.text)
            .into_iter()
            .filter_map(|(start, end, _)| self.text[start..end].strip_prefix("% "))
            .map(|label| format!("[{}]", title_case(label)))
            .collect();
        if tags.is_empty() {
            String::new()
        } else {
            tags.join("\n\n") + "\n"
        }
    }

    /// The score as a MusicXML 4.0 `score-partwise` document: part P1 the
    /// vocal melody with the chord symbols, P2 the instrumental melody.
    pub fn to_musicxml(&self) -> String {
        musicxml::write(self)
    }

    /// The named sections, in order.
    fn section_names(&self) -> Vec<String> {
        self.sections.iter().filter_map(|section| section.name.clone()).collect()
    }
}

/// Python's `str.title()`: a cased letter after a cased letter is lowered,
/// any other is raised (`pre-chorus` → `Pre-Chorus`).
fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut after_cased = false;
    for c in text.chars() {
        let cased = c.is_lowercase() || c.is_uppercase();
        if cased && after_cased {
            out.extend(c.to_lowercase());
        } else if cased {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        after_cased = cased;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::fixtures::{header, MELODY, SCORE, SCORE_JAZZ};
    use super::*;

    #[test]
    fn the_summary_names_sections_chords_and_length() {
        let summary = parse(SCORE).expect("score").summary();
        assert_eq!(
            summary.sections,
            vec![
                SectionSummary { name: Some("verse".into()), bars: 4 },
                SectionSummary { name: Some("chorus".into()), bars: 4 },
            ]
        );
        assert_eq!(summary.bars, 8);
        assert_eq!((summary.key.as_str(), summary.meter.as_str(), summary.tempo_bpm), ("C", "4/4", 88));
        assert_eq!(summary.chords, vec!["C", "G", "Am", "F"]);
        assert!(summary.has_chords);
        assert_eq!((summary.vocal_notes, summary.ins_notes), (56, 0));
        assert!(!parse(MELODY).expect("melody").summary().has_chords);
    }

    #[test]
    fn the_nominal_length_is_bars_times_beats_over_tempo() {
        // 8 bars of 4/4 at 88 BPM: 32 quarter notes.
        let seconds = parse(SCORE_JAZZ).expect("jazz").nominal_seconds();
        assert!((seconds - 32.0 * 60.0 / 88.0).abs() < 1e-9, "{seconds}");
        let text = format!("{}V: Vocal\nC24|D24|\nV: Ins\nZ2|\n", header("3/4", 32, 120, "C"));
        let seconds = parse(&text).expect("waltz").nominal_seconds();
        assert!((seconds - 3.0).abs() < 1e-9, "{seconds}");
    }

    #[test]
    fn the_section_tags_are_the_section_comments_title_cased() {
        assert_eq!(parse(SCORE).expect("score").section_tags(), "[Verse]\n\n[Chorus]\n");
        let text = format!("{}% pre-chorus\nV: Vocal\nC32|\nV: Ins\nZ|\n", header("4/4", 32, 88, "C"));
        assert_eq!(parse(&text).expect("score").section_tags(), "[Pre-Chorus]\n");
        let text = format!("{}V: Vocal\nC32|\nV: Ins\nZ|\n", header("4/4", 32, 88, "C"));
        let score = parse(&text).expect("score");
        assert_eq!(score.section_tags(), "");
        assert_eq!(score.summary().sections, vec![SectionSummary { name: None, bars: 1 }]);
    }

    #[test]
    fn a_preamble_before_x_is_skipped_and_counted_in_line_numbers() {
        let preamble = "% tags: warm piano pop\n% seed: 7\n\n";
        let text = format!("{preamble}{SCORE}");
        assert_eq!(split_preamble(&text), (preamble, SCORE));
        assert_eq!(parse(&text).expect("score").text(), SCORE);
        let broken = SCORE.replace("\"G\"D2E2", "\"G\"D3E2");
        let problems = parse(&format!("{preamble}{broken}")).expect_err("broken");
        assert_eq!(problems[0].line, Some(3 + 11));
        assert_eq!(problems[0].bar, Some(2));
        assert_eq!(split_preamble("no tune"), ("", "no tune"));
    }

    #[test]
    fn a_problem_reads_with_its_place() {
        let problem = Problem {
            code: ProblemCode::Duration,
            voice: Some(Voice::Vocal),
            bar: Some(2),
            line: Some(11),
            message: "unsupported duration 5".into(),
        };
        assert_eq!(problem.to_string(), "line 11, Vocal bar 2: unsupported duration 5");
        let json = serde_json::to_value(&problem).expect("json");
        assert_eq!(json["voice"], "Vocal");
        assert_eq!(json["code"], "duration");
    }

    #[test]
    fn the_typescript_types_carry_the_score_prefix() {
        // `Voice` is the speech engine's voice in api.generated.ts already.
        use ts_rs::TS;
        let cfg = ts_rs::Config::new().with_large_int("number");
        let declarations = [
            Voice::decl(&cfg),
            ProblemCode::decl(&cfg),
            Problem::decl(&cfg),
            Summary::decl(&cfg),
            SectionSummary::decl(&cfg),
            Comparison::decl(&cfg),
            VoiceChanges::decl(&cfg),
            ChordChanges::decl(&cfg),
            Transfer::decl(&cfg),
            AffectedNote::decl(&cfg),
        ];
        for declaration in &declarations {
            assert!(declaration.starts_with("type Score"), "{declaration}");
        }
        assert!(declarations[2].contains("voice: ScoreVoice | null"), "{}", declarations[2]);
        assert!(declarations[5].contains("tempo: [number, number]"), "{}", declarations[5]);
    }

    #[test]
    fn title_case_follows_python() {
        assert_eq!(title_case("verse"), "Verse");
        assert_eq!(title_case("guitar SOLO 2nd"), "Guitar Solo 2Nd");
        assert_eq!(title_case("サビ"), "サビ");
    }
}
