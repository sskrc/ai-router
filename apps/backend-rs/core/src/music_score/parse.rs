//! Reading a tune: the fixed header, the groups of `V: Vocal` and `V: Ins`
//! blocks, and each bar's tokens, resolved into sounding notes the way
//! `abc_tools.py`'s `parse` and `parse_bar` resolve them.
//!
//! Where the helper stops at its first error, this goes on and collects:
//! a bad header field that the music does not depend on (the title, the
//! tempo, the voice lines) is one problem among others, a bad bar is one
//! problem and the bar counts as a full one so the bars after it are still
//! read, and only a broken group structure (a missing `V:` line) ends the
//! reading, since nothing after it can be placed.

use super::notation::{
    is_space, letter_index, line_spans, match_token, parse_chord, positive_integer, quarters, Key, Meter, Ticks, Token,
    DURATIONS, NATURAL, TICKS_PER_WHOLE,
};
use super::{Problem, ProblemCode, Voice};

/// The voice lines the header must keep word for word.
const VOCAL_DEFINITION: &str = "V: Vocal clef=treble name=\"Vocal Melody\" snm=\"Vocal\"";
const INS_DEFINITION: &str = "V: Ins clef=treble name=\"Ins Melody\" snm=\"Inst.\"";

/// How many problems one reading reports before it stops: a score written
/// wrong throughout says so in the first fifty.
const MAX_PROBLEMS: usize = 50;

/// One sounding note: tied tokens merged into one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Note {
    pub onset: Ticks,
    /// The MIDI pitch it sounds.
    pub pitch: u8,
    pub duration: Ticks,
    /// How its first token is written: the letter, the alteration in force
    /// and the octave (C4 is middle C), for the MusicXML.
    pub step: u8,
    pub alter: i8,
    pub octave: i32,
}

impl Note {
    /// What the helper compares: onset, pitch and length.
    pub fn event(&self) -> (Ticks, u8, Ticks) {
        (self.onset, self.pitch, self.duration)
    }
}

/// One measure of a voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Bar {
    pub start: Ticks,
    pub length: Ticks,
    pub meter: Meter,
}

impl Bar {
    pub fn end(&self) -> Ticks {
        self.start + self.length
    }
}

/// A chord symbol and where it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Chord {
    pub at: Ticks,
    pub symbol: String,
}

/// One voice, read.
#[derive(Debug, Clone, Default)]
pub(super) struct Track {
    pub notes: Vec<Note>,
    pub bars: Vec<Bar>,
    pub chords: Vec<Chord>,
    /// The key from each time on; the first is the header's at 0.
    pub keys: Vec<(Ticks, Key)>,
}

impl Track {
    pub fn end(&self) -> Ticks {
        self.bars.last().map_or(0, Bar::end)
    }

    /// What the helper compares: (onset, pitch, length) of every note.
    pub fn events(&self) -> Vec<(Ticks, u8, Ticks)> {
        self.notes.iter().map(Note::event).collect()
    }

    /// The harmony in force: the chord symbols, each restatement of the
    /// chord already in force dropped.
    pub fn harmony(&self) -> Vec<(Ticks, &str)> {
        let mut changes: Vec<(Ticks, &str)> = Vec::new();
        for chord in &self.chords {
            if changes.last().is_none_or(|&(_, symbol)| symbol != chord.symbol) {
                changes.push((chord.at, &chord.symbol));
            }
        }
        changes
    }

    /// The bar a time falls in (the last bar for the end).
    pub fn bar_at(&self, time: Ticks) -> usize {
        self.bars.partition_point(|bar| bar.end() <= time).min(self.bars.len().saturating_sub(1))
    }
}

/// Where a `% name` comment starts a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Section {
    /// `None` for the bars before the first comment.
    pub name: Option<String>,
    pub first_bar: usize,
}

/// A score in the native dialect, read and checked (by `music_score::parse`).
#[derive(Debug, Clone)]
pub struct Score {
    /// The text from `X:` on, as given.
    pub(super) text: String,
    /// The lines before `X:` in the text the reader was given.
    pub(super) line_offset: u32,
    /// `L:1/<this>`.
    pub(super) unit_denominator: u32,
    pub(super) bpm: u32,
    pub(super) meter: Meter,
    pub(super) key: Key,
    pub(super) vocal: Track,
    pub(super) ins: Track,
    /// The music lines (line index in `text`) and their voices.
    pub(super) music_lines: Vec<(usize, Voice)>,
    pub(super) sections: Vec<Section>,
}

struct Problems {
    list: Vec<Problem>,
    line_offset: u32,
}

impl Problems {
    fn push(
        &mut self,
        code: ProblemCode,
        voice: Option<Voice>,
        bar: Option<usize>,
        line: Option<usize>,
        message: String,
    ) {
        if self.list.len() < MAX_PROBLEMS {
            self.list.push(Problem {
                code,
                voice,
                bar: bar.map(|b| u32::try_from(b).unwrap_or(u32::MAX)),
                line: line.map(|l| self.line_offset.saturating_add(u32::try_from(l + 1).unwrap_or(u32::MAX))),
                message,
            });
        }
    }

    fn full(&self) -> bool {
        self.list.len() >= MAX_PROBLEMS
    }
}

/// One voice while it is read.
struct VoiceState {
    meter: Meter,
    key: Key,
    time: Ticks,
    /// The sounding and written pitch of a note whose tie is still open.
    pending: Option<(i64, i64)>,
    track: Track,
}

/// What a bar's problem is.
type BarError = (ProblemCode, String);

/// Reads the tune (the text from `X:` on); `line_offset` is how many lines
/// came before it, for the problems' line numbers.
pub(super) fn parse_tune(text: &str, line_offset: u32) -> Result<Score, Vec<Problem>> {
    let spans = line_spans(text);
    let lines: Vec<&str> = spans.iter().map(|&(start, end, _)| &text[start..end]).collect();
    let mut problems = Problems { list: Vec::new(), line_offset };
    if lines.len() < 12 {
        problems.push(
            ProblemCode::Header,
            None,
            None,
            None,
            "incomplete native two-voice ABC: a header of 8 lines and at least one group of V: Vocal and V: Ins".into(),
        );
        return Err(problems.list);
    }
    let header = read_header(&lines, &mut problems);
    let Header { meter: Some(meter), unit: Some(unit_denominator), bpm, key: Some(key) } = header else {
        return Err(problems.list);
    };
    let unit_ticks = TICKS_PER_WHOLE / Ticks::from(unit_denominator);
    let new_state = || VoiceState {
        meter,
        key,
        time: 0,
        pending: None,
        track: Track { keys: vec![(0, key)], ..Track::default() },
    };
    let mut states = [new_state(), new_state()];
    let mut music_lines = Vec::new();
    let mut sections = Vec::new();
    // A group whose bars could not all be counted: the voices' grids are
    // then not compared, which would only repeat that problem.
    let mut grid_broken = false;
    let mut bar_failed = false;
    let mut complete = true;
    let mut cursor = 8;
    let mut group = 0;
    'groups: while cursor < lines.len() {
        if problems.full() {
            complete = false;
            break;
        }
        let mut label = None;
        while cursor < lines.len() && lines[cursor].starts_with("% ") {
            label = Some(lines[cursor][2..].to_string());
            cursor += 1;
        }
        if cursor == lines.len() {
            problems.push(
                ProblemCode::Structure,
                None,
                None,
                Some(cursor - 1),
                "dangling section comment without music".into(),
            );
            break;
        }
        group += 1;
        let first_bar = states[0].track.bars.len();
        match label {
            Some(name) => sections.push(Section { name: Some(name), first_bar }),
            None if group == 1 => sections.push(Section { name: None, first_bar }),
            None => {}
        }
        let mut counts = [0usize; 2];
        let mut uncertain = false;
        for (index, voice) in [Voice::Vocal, Voice::Ins].into_iter().enumerate() {
            let state = &mut states[index];
            let expected = format!("V: {}", voice.name());
            if lines.get(cursor).copied() != Some(expected.as_str()) {
                problems.push(
                    ProblemCode::Structure,
                    Some(voice),
                    None,
                    Some(cursor.min(lines.len() - 1)),
                    format!(
                        "group {group}: expected V: {} (a group is a V: Vocal block, then a V: Ins block; no other lines, voices or lyrics)",
                        voice.name()
                    ),
                );
                complete = false;
                break 'groups;
            }
            cursor += 1;
            let mut seen = [false; 2];
            while cursor < lines.len() && (lines[cursor].starts_with("M:") || lines[cursor].starts_with("K:")) {
                let line = lines[cursor];
                let value = &line[2..];
                let is_meter = line.starts_with('M');
                let field = usize::from(!is_meter);
                if seen[field] {
                    let name = if is_meter { "M" } else { "K" };
                    problems.push(
                        ProblemCode::Structure,
                        Some(voice),
                        None,
                        Some(cursor),
                        format!("group {group}: duplicate {name}: field"),
                    );
                }
                seen[field] = true;
                if is_meter {
                    match Meter::parse(value) {
                        Ok(meter) => state.meter = meter,
                        Err(message) => problems.push(ProblemCode::Meter, Some(voice), None, Some(cursor), message),
                    }
                } else {
                    match Key::parse(value) {
                        Some(key) => {
                            state.key = key;
                            state.track.keys.push((state.time, key));
                        }
                        None => {
                            problems.push(ProblemCode::Key, Some(voice), None, Some(cursor), unsupported_key(value))
                        }
                    }
                }
                cursor += 1;
            }
            if cursor >= lines.len() {
                problems.push(
                    ProblemCode::Structure,
                    Some(voice),
                    None,
                    Some(lines.len() - 1),
                    format!("group {group}: missing music line"),
                );
                complete = false;
                break 'groups;
            }
            let line_index = cursor;
            let line = lines[cursor];
            cursor += 1;
            let Some(body) = line.strip_suffix('|') else {
                problems.push(
                    ProblemCode::Structure,
                    Some(voice),
                    None,
                    Some(line_index),
                    "music line must end with a plain barline".into(),
                );
                uncertain = true;
                continue;
            };
            music_lines.push((line_index, voice));
            let mut bars = Vec::new();
            let mut empty = false;
            for bar in body.split('|') {
                let bar = bar.trim_matches(is_space);
                if bar.is_empty() {
                    problems.push(
                        ProblemCode::Structure,
                        Some(voice),
                        Some(state.track.bars.len() + bars.len() + 1),
                        Some(line_index),
                        "empty measure or unsupported double/repeat barline".into(),
                    );
                    empty = true;
                    continue;
                }
                match full_rest_count(bar) {
                    Some(count) => bars.extend(std::iter::repeat_n("Z", count)),
                    None => bars.push(bar),
                }
            }
            uncertain |= empty;
            if !empty && !(1..=4).contains(&bars.len()) {
                problems.push(
                    ProblemCode::Structure,
                    Some(voice),
                    None,
                    Some(line_index),
                    format!("expected 1–4 measures after expanding Z rests, found {}", bars.len()),
                );
            }
            counts[index] = bars.len();
            for body in bars {
                let number = state.track.bars.len() + 1;
                let start = state.time;
                // Every time inside the bar is at most its end, so this one
                // check keeps all of them in range (a meter can be huge).
                if start.checked_add(state.meter.ticks()).is_none() {
                    problems.push(
                        ProblemCode::Duration,
                        Some(voice),
                        Some(number),
                        Some(line_index),
                        "the score is too long".into(),
                    );
                    complete = false;
                    break 'groups;
                }
                let chords_before = state.track.chords.len();
                if let Err((code, message)) = parse_bar(body, state, unit_ticks) {
                    problems.push(code, Some(voice), Some(number), Some(line_index), message);
                    bar_failed = true;
                    // The bar counts as a full one, so the bars after it
                    // stay where they are.
                    let length = state.meter.ticks();
                    state.track.bars.push(Bar { start, length, meter: state.meter });
                    state.time = start + length;
                    state.pending = None;
                }
                if voice == Voice::Ins && state.track.chords.len() > chords_before {
                    problems.push(
                        ProblemCode::Chord,
                        Some(voice),
                        Some(number),
                        Some(line_index),
                        "chord symbols belong in Vocal, not Ins (write them in the Vocal bar at the same time, over its rests if it rests)".into(),
                    );
                }
            }
        }
        if uncertain {
            grid_broken = true;
        } else if counts[0] != counts[1] {
            problems.push(
                ProblemCode::Structure,
                None,
                None,
                None,
                format!(
                    "group {group}: voices have different measure counts (Vocal {}, Ins {})",
                    counts[0], counts[1]
                ),
            );
            grid_broken = true;
        }
    }
    let [vocal, ins] = states;
    if complete {
        for (voice, state) in [(Voice::Vocal, &vocal), (Voice::Ins, &ins)] {
            if state.pending.is_some() {
                problems.push(
                    ProblemCode::Tie,
                    Some(voice),
                    Some(state.track.bars.len()),
                    None,
                    "unresolved tie at end of score".into(),
                );
            }
        }
        if !grid_broken && vocal.track.bars != ins.track.bars {
            let first = vocal.track.bars.iter().zip(&ins.track.bars).position(|(a, b)| a != b);
            problems.push(
                ProblemCode::Meter,
                None,
                first.map(|index| index + 1),
                None,
                "voice meter/time grids differ: write the same M: field in both voices' blocks".into(),
            );
        }
        if !grid_broken && !bar_failed && vocal.track.keys != ins.track.keys {
            let (a, b) = (&vocal.track.keys, &ins.track.keys);
            let index = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
            let at = [a.get(index), b.get(index)].into_iter().flatten().map(|entry| entry.0).min().unwrap_or(0);
            problems.push(
                ProblemCode::Key,
                None,
                Some(vocal.track.bar_at(at) + 1),
                None,
                "voice key-change timelines differ: change the key in both voices at the same time".into(),
            );
        }
    }
    if !problems.list.is_empty() {
        return Err(problems.list);
    }
    Ok(Score {
        text: text.to_string(),
        line_offset,
        unit_denominator,
        bpm: bpm.unwrap_or(1),
        meter,
        key,
        vocal: vocal.track,
        ins: ins.track,
        music_lines,
        sections,
    })
}

struct Header {
    meter: Option<Meter>,
    unit: Option<u32>,
    bpm: Option<u32>,
    key: Option<Key>,
}

/// Lines 1–8: `X:1`, `T:`, `M:`, `L:`, `Q:`, the two voice lines, `K:`.
fn read_header(lines: &[&str], problems: &mut Problems) -> Header {
    if lines[0] != "X:1" || lines[1] != "T:" {
        problems.push(
            ProblemCode::Header,
            None,
            None,
            Some(0),
            "expected native X:1 and blank T: header lines".into(),
        );
    }
    let meter = match lines[2].strip_prefix("M:") {
        None => {
            problems.push(ProblemCode::Header, None, None, Some(2), "missing header M:".into());
            None
        }
        Some(value) => match Meter::parse(value) {
            Ok(meter) => Some(meter),
            Err(message) => {
                problems.push(ProblemCode::Meter, None, None, Some(2), message);
                None
            }
        },
    };
    let unit = match lines[3].strip_prefix("L:1/").and_then(positive_integer) {
        None => {
            problems.push(
                ProblemCode::Header,
                None,
                None,
                Some(3),
                "expected L:1/<power of two>, usually L:1/32".into(),
            );
            None
        }
        Some(denominator) if denominator > 1024 || !denominator.is_power_of_two() => {
            problems.push(ProblemCode::Header, None, None, Some(3), "unsupported L: denominator".into());
            None
        }
        Some(denominator) => Some(denominator),
    };
    let bpm = lines[4].strip_prefix("Q:1/4=").and_then(positive_integer);
    if bpm.is_none() {
        problems.push(
            ProblemCode::Header,
            None,
            None,
            Some(4),
            "expected integer quarter-note tempo Q:1/4=<BPM>".into(),
        );
    }
    if lines[5] != VOCAL_DEFINITION || lines[6] != INS_DEFINITION {
        problems.push(
            ProblemCode::Header,
            None,
            None,
            Some(5),
            format!("preserve the native voice definitions: {VOCAL_DEFINITION} and {INS_DEFINITION}"),
        );
    }
    let key = match lines[7].strip_prefix("K:") {
        None => {
            problems.push(ProblemCode::Header, None, None, Some(7), "missing header K:".into());
            None
        }
        Some(value) => {
            let key = Key::parse(value);
            if key.is_none() {
                problems.push(ProblemCode::Key, None, None, Some(7), unsupported_key(value));
            }
            key
        }
    };
    Header { meter, unit, bpm, key }
}

fn unsupported_key(value: &str) -> String {
    format!("unsupported key {value:?}; use a standard major or minor K: field (C, F#, Bb, Am, C#m …)")
}

/// `Z`, `Z2`, `Z3`, `Z4`: how many whole resting measures.
fn full_rest_count(bar: &str) -> Option<usize> {
    match bar {
        "Z" => Some(1),
        "Z2" => Some(2),
        "Z3" => Some(3),
        "Z4" => Some(4),
        _ => None,
    }
}

/// One measure's tokens (`parse_bar`): notes, rests, chord symbols and
/// inline key changes, which must fill the meter exactly.
fn parse_bar(body: &str, state: &mut VoiceState, unit_ticks: Ticks) -> Result<(), BarError> {
    let length = state.meter.ticks();
    let start = state.time;
    let mut offset: Ticks = 0;
    // The native exporters propagate an accidental by letter, across
    // octaves, until the barline or a key change.
    let mut local: [Option<i64>; 7] = [None; 7];
    if body == "Z" {
        if state.pending.is_some() {
            return Err((ProblemCode::Tie, "a tie enters a full-measure rest".into()));
        }
        offset = length;
    } else {
        let mut cursor = 0;
        while let Some(c) = body[cursor..].chars().next() {
            if is_space(c) {
                cursor += c.len_utf8();
                continue;
            }
            let rest = &body[cursor..];
            let Some((token, used)) = match_token(rest) else {
                let shown: String = rest.chars().take(24).collect();
                return Err((
                    ProblemCode::Token,
                    format!(
                        "unsupported token at {shown:?}: the dialect has notes, rests, \"chord\" symbols, [K:] and ties only (no tuplets, grace notes, note stacks, repeats, slurs, broken rhythms or decorations)"
                    ),
                ));
            };
            cursor += used;
            if offset >= length {
                return Err((ProblemCode::Duration, "event after the measure end".into()));
            }
            match token {
                Token::Chord(symbol) => {
                    if parse_chord(symbol).is_none() {
                        return Err((
                            ProblemCode::Chord,
                            format!(
                                "unsupported chord {symbol:?}: a root (C, F#, Bb …), one of the qualities major, m, dim, aug, 7, maj7, m7, dim7, m7b5, sus4, sus2, 6, m6, 7sus4, m(maj7), and an optional /bass"
                            ),
                        ));
                    }
                    state.track.chords.push(Chord { at: start + offset, symbol: symbol.to_string() });
                }
                Token::Key(name) => {
                    let key = Key::parse(name).ok_or_else(|| (ProblemCode::Key, unsupported_key(name)))?;
                    state.key = key;
                    state.track.keys.push((start + offset, key));
                    local = [None; 7];
                }
                Token::Note { accidental, letter, octave, duration, tie } => {
                    let units = multiplier(duration);
                    if !DURATIONS.contains(&units) {
                        return Err((
                            ProblemCode::Duration,
                            format!(
                                "unsupported duration {units}; use 1, 2, 3, 4, 6, 8, 12, 16, 24, 32 or 48, and tie supported lengths for others"
                            ),
                        ));
                    }
                    let length_of_token = units as Ticks * unit_ticks;
                    if offset + length_of_token > length {
                        return Err((ProblemCode::Duration, "note/rest exceeds meter duration".into()));
                    }
                    let up = octave.bytes().filter(|&b| b == b'\'').count() as i64;
                    let down = octave.bytes().filter(|&b| b == b',').count() as i64;
                    if up > 0 && down > 0 {
                        return Err((ProblemCode::Pitch, "mixed octave marks".into()));
                    }
                    if letter == b'z' {
                        if accidental.is_some() || !octave.is_empty() || tie {
                            return Err((
                                ProblemCode::Rest,
                                "a rest cannot have accidentals, octave marks or ties".into(),
                            ));
                        }
                        if state.pending.is_some() {
                            return Err((ProblemCode::Tie, "a tie enters a rest".into()));
                        }
                    } else {
                        sound(state, &mut local, start + offset, length_of_token, accidental, letter, up - down, tie)?;
                    }
                    offset += length_of_token;
                }
            }
        }
    }
    if offset != length {
        return Err((
            ProblemCode::Duration,
            format!(
                "duration {} quarter notes != meter duration {} (a {} bar)",
                quarters(offset),
                quarters(length),
                state.meter
            ),
        ));
    }
    state.track.bars.push(Bar { start, length, meter: state.meter });
    state.time = start + length;
    Ok(())
}

/// A note token's pitch, and whether it starts a note or continues a tie.
fn sound(
    state: &mut VoiceState,
    local: &mut [Option<i64>; 7],
    onset: Ticks,
    duration: Ticks,
    accidental: Option<&str>,
    letter: u8,
    octave_marks: i64,
    tie: bool,
) -> Result<(), BarError> {
    let upper = letter.to_ascii_uppercase();
    let index = letter_index(upper).unwrap_or(0);
    let lower = letter.is_ascii_lowercase();
    let written = 60 + NATURAL[index] + if lower { 12 } else { 0 } + 12 * octave_marks;
    let mut alteration = local[index].unwrap_or_else(|| state.key.signature(index));
    if let Some(accidental) = accidental {
        alteration = match accidental {
            "=" => 0,
            "_" => -1,
            "__" => -2,
            "^" => 1,
            _ => 2,
        };
        local[index] = Some(alteration);
    }
    let mut pitch = written + alteration;
    if let Some((old_pitch, old_written)) = state.pending {
        // An unmarked continuation keeps its tied accidental across a
        // barline; it does not alter later untied notes in that bar.
        if accidental.is_none() && written == old_written {
            pitch = old_pitch;
        }
        if pitch != old_pitch {
            return Err((ProblemCode::Tie, format!("tie changes pitch from {old_pitch} to {pitch}")));
        }
        if let Some(last) = state.track.notes.last_mut() {
            last.duration += duration;
        }
    } else {
        if !(0..=127).contains(&pitch) {
            return Err((ProblemCode::Pitch, format!("pitch {pitch} is outside MIDI range")));
        }
        state.track.notes.push(Note {
            onset,
            pitch: pitch as u8,
            duration,
            step: upper,
            alter: alteration as i8,
            octave: (4 + i64::from(lower) + octave_marks) as i32,
        });
    }
    state.pending = tie.then_some((pitch, written));
    Ok(())
}

/// A token's multiplier: empty is 1. Leading zeros are read as Python's
/// `int` reads them; a number past `u64` stays unsupported.
fn multiplier(digits: &str) -> u64 {
    if digits.is_empty() {
        return 1;
    }
    digits
        .bytes()
        .fold(0u64, |value, digit| value.saturating_mul(10).saturating_add(u64::from(digit - b'0')))
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{header, MELODY, SCORE, SCORE_JAZZ};
    use super::super::notation::TICKS_PER_QUARTER;
    use super::*;

    fn tune(text: &str) -> Score {
        match parse_tune(text, 0) {
            Ok(tune) => tune,
            Err(problems) => panic!("{text}\n{problems:#?}"),
        }
    }

    fn problems(text: &str) -> Vec<Problem> {
        match parse_tune(text, 0) {
            Ok(_) => panic!("accepted:\n{text}"),
            Err(problems) => problems,
        }
    }

    /// A one-group 4/4 score, L:1/32, with these two bodies.
    fn one_group(key: &str, vocal: &str, ins: &str) -> String {
        format!("{}% verse\nV: Vocal\n{vocal}\nV: Ins\n{ins}\n", header("4/4", 32, 88, key))
    }

    fn pitches(track: &Track) -> Vec<u8> {
        track.notes.iter().map(|n| n.pitch).collect()
    }

    fn assert_rejected(vocal: &str, code: ProblemCode, needle: &str) {
        let text = one_group("C", vocal, "Z|");
        let found = problems(&text);
        assert!(
            found.iter().any(|p| p.code == code && p.message.contains(needle)),
            "{vocal}: wanted {code:?} with {needle:?}, got {found:#?}"
        );
    }

    #[test]
    fn the_three_official_examples_are_read() {
        for text in [SCORE, SCORE_JAZZ, MELODY] {
            let tune = tune(text);
            assert_eq!(tune.vocal.bars.len(), 8);
            assert_eq!(tune.ins.bars.len(), 8);
            assert_eq!(tune.vocal.notes.len(), 56);
            assert!(tune.ins.notes.is_empty());
            assert_eq!(tune.bpm, 88);
            assert_eq!(tune.unit_denominator, 16);
            assert_eq!(tune.vocal.end(), 32 * TICKS_PER_QUARTER);
        }
        assert_eq!(tune(SCORE).vocal.chords.len(), 8);
        assert!(tune(MELODY).vocal.chords.is_empty());
    }

    #[test]
    fn notes_are_resolved_to_midi_pitches_onsets_and_lengths() {
        let tune = tune(SCORE);
        let first: Vec<_> = tune.vocal.notes[..3].iter().map(Note::event).collect();
        // E2 G2 A2 at L:1/16: eighth notes, E4 G4 A4.
        assert_eq!(first, vec![(0, 64, 128), (128, 67, 128), (256, 69, 128)]);
        assert_eq!(tune.vocal.chords[1], Chord { at: 4 * TICKS_PER_QUARTER, symbol: "G".into() });
    }

    #[test]
    fn an_accidental_carries_by_letter_across_octaves_until_the_barline() {
        let tune = tune(&one_group("C", "^F8f8F,8F8|F8f8F16|", "Z2|"));
        assert_eq!(pitches(&tune.vocal), vec![66, 78, 54, 66, 65, 77, 65]);
    }

    #[test]
    fn a_key_change_resets_the_accidentals_of_the_bar() {
        let tune = tune(&one_group("C", "^C8[K:G]C8F16|", "z8[K:G]z24|"));
        // C# before the change, C after it, and F sounds F# in G.
        assert_eq!(pitches(&tune.vocal), vec![61, 60, 66]);
        assert_eq!(tune.vocal.keys.len(), 2);
    }

    #[test]
    fn the_key_signature_applies_to_unmarked_notes() {
        let d = tune(&one_group("D", "F8c8=F8F8|", "Z|"));
        assert_eq!(pitches(&d.vocal), vec![66, 73, 65, 65]);
        // B-flat minor has five flats: B, E, A, D and G.
        let b_flat_minor = tune(&one_group("Bbm", "B8E8D8G8|", "Z|"));
        assert_eq!(pitches(&b_flat_minor.vocal), vec![70, 63, 61, 66]);
    }

    #[test]
    fn a_tie_merges_into_one_sounding_note() {
        let tune = tune(&one_group("C", "C16-C16|", "Z|"));
        assert_eq!(tune.vocal.notes.iter().map(Note::event).collect::<Vec<_>>(), vec![(0, 60, 1024)]);
    }

    #[test]
    fn a_tie_across_the_barline_keeps_its_pitch() {
        // In C, ^F32-|F8F24| is a five-quarter F-sharp, then a three-quarter
        // F-natural (abc-editing.md).
        let tune = tune(&one_group("C", "^F32-|F8F24|", "Z2|"));
        let events: Vec<_> = tune.vocal.notes.iter().map(Note::event).collect();
        assert_eq!(events, vec![(0, 66, 5 * 256), (5 * 256, 65, 3 * 256)]);
    }

    #[test]
    fn full_measure_rests_count_measures() {
        let tune = tune(&one_group("C", "Z4|", "Z2|Z|Z|"));
        assert_eq!(tune.vocal.bars.len(), 4);
        assert_eq!(tune.vocal.bars, tune.ins.bars);
        assert_eq!(tune.vocal.end(), 4 * 1024);
    }

    #[test]
    fn a_meter_change_in_both_voices_is_read() {
        let text = format!(
            "{}% verse\nV: Vocal\nC32|\nV: Ins\nZ|\n% chorus\nV: Vocal\nM:3/4\nC24|D24|\nV: Ins\nM:3/4\nZ2|\n",
            header("4/4", 32, 120, "C")
        );
        let tune = tune(&text);
        let lengths: Vec<_> = tune.vocal.bars.iter().map(|b| b.length).collect();
        assert_eq!(lengths, vec![1024, 768, 768]);
        assert_eq!(tune.vocal.bars, tune.ins.bars);
        assert_eq!(tune.sections.len(), 2);
    }

    #[test]
    fn a_meter_change_in_one_voice_only_is_rejected() {
        let text = format!(
            "{}% verse\nV: Vocal\nC32|\nV: Ins\nZ|\n% chorus\nV: Vocal\nM:3/4\nC24|\nV: Ins\nZ|\n",
            header("4/4", 32, 120, "C")
        );
        assert!(problems(&text).iter().any(|p| p.code == ProblemCode::Meter && p.bar == Some(2)));
    }

    #[test]
    fn every_unsupported_construct_is_a_problem() {
        // Tuplet, grace note, note stack, slur, broken rhythm, decorations.
        for vocal in ["(3C8D8E8z8|", "{g}C32|", "[CEG]32|", "(C16D16)|", "C16>D16|", "!trill!C32|", "~C32|", ".C32|"] {
            assert_rejected(vocal, ProblemCode::Token, "unsupported token");
        }
        // Repeat signs and an alternate ending.
        assert_rejected("C32:|", ProblemCode::Token, "unsupported token");
        assert_rejected("|:C32|", ProblemCode::Structure, "repeat barline");
        assert_rejected("[1C32|", ProblemCode::Token, "unsupported token");
        assert_rejected("C32||", ProblemCode::Structure, "double/repeat");
        // A multiplier outside the list.
        assert_rejected("C5C27|", ProblemCode::Duration, "unsupported duration 5");
        // A bar that does not fill its meter, or overflows it.
        assert_rejected("C16|", ProblemCode::Duration, "meter duration");
        assert_rejected("C24C16|", ProblemCode::Duration, "exceeds");
        // A tie that changes pitch: the contradictory accidental.
        assert_rejected("^F16-=F16|", ProblemCode::Tie, "tie changes pitch");
        // A rest with a tie, an accidental.
        assert_rejected("z16-z16|", ProblemCode::Rest, "rest cannot");
        assert_rejected("C16-z16|", ProblemCode::Tie, "tie enters a rest");
        // Chord symbols outside the vocabulary.
        assert_rejected("\"C13\"C32|", ProblemCode::Chord, "unsupported chord");
        assert_rejected("\"Cmaj9\"C32|", ProblemCode::Chord, "unsupported chord");
        // A compressed rest over a chord change.
        assert_rejected("\"Am\"Z|", ProblemCode::Token, "unsupported token");
    }

    #[test]
    fn a_lyric_line_or_another_voice_breaks_the_group() {
        let text = format!(
            "{}% verse\nV: Vocal\nC32|\nw: la la\nV: Ins\nZ|\n",
            header("4/4", 32, 88, "C")
        );
        let found = problems(&text);
        assert!(found.iter().any(|p| p.code == ProblemCode::Structure && p.line == Some(12)), "{found:#?}");
        let text = format!("{}% verse\nV: Piano\nC32|\nV: Ins\nZ|\n", header("4/4", 32, 88, "C"));
        assert!(problems(&text).iter().any(|p| p.message.contains("expected V: Vocal")));
        let custom = header("4/4", 32, 88, "C").replace("snm=\"Inst.\"", "snm=\"Piano\"");
        let text = format!("{custom}% verse\nV: Vocal\nC32|\nV: Ins\nZ|\n");
        assert!(problems(&text).iter().any(|p| p.code == ProblemCode::Header && p.line == Some(6)));
    }

    #[test]
    fn an_unresolved_tie_at_the_end_is_a_problem() {
        assert_rejected("C32-|", ProblemCode::Tie, "unresolved tie");
    }

    #[test]
    fn a_chord_symbol_in_ins_is_a_problem() {
        let found = problems(&one_group("C", "z32|", "\"C\"C32|"));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].code, found[0].voice, found[0].bar), (ProblemCode::Chord, Some(Voice::Ins), Some(1)));
    }

    #[test]
    fn several_problems_are_reported_with_their_bars_and_lines() {
        let text = one_group("C", "C5C27|D32|E33|z32|", "Z4|");
        let found = problems(&text);
        let places: Vec<_> = found.iter().map(|p| (p.bar, p.line)).collect();
        assert_eq!(places, vec![(Some(1), Some(11)), (Some(3), Some(11))]);
    }

    #[test]
    fn the_header_is_checked_line_by_line() {
        let text = one_group("C", "C32|", "Z|").replace("Q:1/4=88", "Q:88").replace("L:1/32", "L:1/12");
        let found = problems(&text);
        let lines: Vec<_> = found.iter().map(|p| p.line).collect();
        assert_eq!(lines, vec![Some(4), Some(5)]);
        assert!(problems("X:1\nT:\n").iter().any(|p| p.message.contains("incomplete")));
        let text = one_group("Dmix", "C32|", "Z|");
        assert!(problems(&text).iter().any(|p| p.code == ProblemCode::Key && p.line == Some(8)));
    }

    #[test]
    fn unusual_text_is_a_problem_not_a_panic() {
        for body in ["ü", "\"Ç", "[K:", "[K:G", "^", "^^", "C'',8", "Cé", "\"\"C32", "C99999999999999999999999"] {
            assert!(parse_tune(&one_group("C", &format!("{body}|"), "Z|"), 0).is_err(), "{body}");
        }
        // An ideographic space is a space, as Python's isspace() says.
        assert!(parse_tune(&one_group("C", "C8\u{3000}C8 C16|", "Z|"), 0).is_ok());
        let huge = header("4294967295/1", 32, 88, "C");
        assert!(parse_tune(&format!("{huge}V: Vocal\nZ4|\nV: Ins\nZ4|\n"), 0).is_ok());
        assert!(parse_tune(&header("4294967296/1", 32, 88, "C").repeat(2), 0).is_err());
    }

    #[test]
    fn different_bar_counts_in_a_group_are_a_problem() {
        let found = problems(&one_group("C", "C32|D32|", "Z|"));
        assert!(found.iter().any(|p| p.message.contains("different measure counts")), "{found:#?}");
    }
}
