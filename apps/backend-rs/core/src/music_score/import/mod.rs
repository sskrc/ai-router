//! A user's own MusicXML or MIDI file as a dialect score to cover
//! (yue2-music-backends-2026-10-29.md §8): the file's melody in `Vocal` with
//! its chord symbols, `Ins` resting, for YuE2 to sing with new words and a
//! new style.
//!
//! The two readers ([`import_musicxml()`], [`import_midi()`]) bring a file to
//! one [`Source`]: the bars with their meters and keys, where sections start,
//! every note of the chosen part on one timeline, the chord symbols and the
//! lyric syllables. From there one path makes the score:
//! - the top note where notes stack: a lower note that starts under a
//!   higher one is left out, one that starts as the higher one ends (within
//!   a sixteenth) follows it;
//! - onsets and ends moved to the nearest 1/32 note, the grid of the
//!   dialect's own exporter; of two notes that land on one point the longer
//!   stays, and a note is cut where the next begins;
//! - the sections named for the lyric tags, by the file's own names (in
//!   English or the Japanese pop terms) or else by their place;
//! - the score written by the instrumental's compiler (`rewrite.rs`), which
//!   ties a length the dialect's multipliers do not write and splits a note
//!   at a chord change, and read back: the melody and the chords that come
//!   back must be the ones written.
//!
//! What was changed to fit is said in the warnings. What cannot fit is a
//! [`Problem`] of [`ProblemCode::Import`]: a file over
//! [`MAX_IMPORT_BYTES`], music over [`MAX_IMPORT_SECONDS`] at its tempo
//! (YuE2's limit; the music is not cut, since which part to keep is the
//! user's choice), a tempo outside 20–400 BPM, no notes, or a file that does
//! not read.

mod midi;
mod musicxml;

pub use midi::import_midi;
pub use musicxml::import_musicxml;

use std::collections::HashMap;
use std::ops::RangeInclusive;

use serde::Serialize;

use super::notation::{Key, Meter, Ticks, TICKS_PER_QUARTER, TICKS_PER_WHOLE};
use super::parse::parse_tune;
use super::rewrite::{compile, Event, EventBar};
use super::{count, title_case, Problem, ProblemCode};

/// The largest file read.
pub const MAX_IMPORT_BYTES: usize = 8 << 20;

/// The longest music made a score: YuE2's limit of about six minutes (the
/// `max_seconds` of its capabilities).
pub const MAX_IMPORT_SECONDS: f64 = 360.0;

/// The tempos a score is written at, in quarter notes a minute.
const TEMPOS: RangeInclusive<u32> = 20..=400;

/// The grid notes are moved to: a 1/32 note.
const GRID: Ticks = TICKS_PER_WHOLE / 32;

/// How far one note may overlap the next and still be one line (legato):
/// a sixteenth note.
const OVERLAP: f64 = (TICKS_PER_QUARTER / 4) as f64;

/// The meter of a file that gives none.
const COMMON_TIME: Meter = Meter { beats: 4, unit: 4 };

/// The key of a file that gives none.
const C_MAJOR: Key = Key { name: "C", fifths: 0, minor: false };

/// What importing a file made.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreImported"))]
pub struct Imported {
    /// The dialect score: the melody and its chord symbols in `Vocal`, `Ins`
    /// resting. It passes [`super::parse()`].
    pub abc: String,
    /// The part or track that became the melody, by its name.
    pub source_part: String,
    /// The part's lyrics (MusicXML), one line per phrase, under the tags of
    /// the score's sections (`[Verse]\n…\n\n[Chorus]\n…\n`).
    pub lyrics_draft: Option<String>,
    /// What was changed to fit the dialect, in English.
    pub warnings: Vec<String>,
    /// The parts of a MusicXML score, or the tracks of a MIDI file that have
    /// notes.
    pub tracks: Vec<TrackInfo>,
}

/// A part of a MusicXML score or a track of a MIDI file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreTrackInfo"))]
pub struct TrackInfo {
    /// Its place in the list, from 0: what [`import_midi()`] takes as `track`.
    pub index: u32,
    pub name: String,
    /// Sounding notes, tied notes counted once.
    pub notes: u32,
    /// Notes overlap (chords, voices): the melody of it is its top notes.
    pub polyphonic: bool,
    /// Drums (the MIDI percussion channel, a part of unpitched notes): never
    /// taken as the melody unless asked for.
    pub percussion: bool,
}

/// A file read as far as the two formats differ.
struct Source {
    bpm: u32,
    /// The bars in order, each as long as its meter.
    bars: Vec<SourceBar>,
    /// The bars where a section starts, with its name in the file if it has
    /// one.
    sections: Vec<(usize, Option<String>)>,
    /// Every sounding note of the chosen part, not yet on the grid.
    notes: Vec<RawNote>,
    /// Chord symbols of the dialect's vocabulary and where they start, not
    /// yet on the grid.
    chords: Vec<(f64, String)>,
    /// The lyrics of the chosen part (MusicXML).
    syllables: Vec<Syllable>,
    warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SourceBar {
    meter: Meter,
    key: Key,
}

/// A note on the file's timeline: onset and end in ticks, not necessarily
/// whole ones.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RawNote {
    onset: f64,
    end: f64,
    pitch: u8,
}

/// One sung syllable.
#[derive(Debug, Clone, PartialEq)]
struct Syllable {
    /// Where its note starts, in ticks.
    at: f64,
    text: String,
    /// The word goes on in the next syllable (`begin`, `middle`).
    joins_next: bool,
    /// The lyric line ends after it.
    ends_line: bool,
}

fn refused(message: impl Into<String>) -> Vec<Problem> {
    vec![Problem { code: ProblemCode::Import, voice: None, bar: None, line: None, message: message.into() }]
}

fn check_size(bytes: &[u8]) -> Result<(), Vec<Problem>> {
    if bytes.is_empty() {
        return Err(refused("the file is empty"));
    }
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(refused(format!(
            "the file is {:.1} MiB; at most {} MiB is read",
            bytes.len() as f64 / f64::from(1 << 20),
            MAX_IMPORT_BYTES >> 20
        )));
    }
    Ok(())
}

/// The quarter-note tempo the score is written at: the file's first,
/// rounded, or 120 when it gives none.
fn tempo(bpm: Option<f64>, warnings: &mut Vec<String>) -> Result<u32, Vec<Problem>> {
    let Some(bpm) = bpm else {
        warnings.push("the file gives no tempo; 120 BPM is assumed".into());
        return Ok(120);
    };
    let whole = bpm.round();
    if !(f64::from(*TEMPOS.start())..=f64::from(*TEMPOS.end())).contains(&whole) {
        return Err(refused(format!(
            "the tempo is {bpm:.0} BPM; a score is sung at {} to {} BPM",
            TEMPOS.start(),
            TEMPOS.end()
        )));
    }
    if (whole - bpm).abs() >= 0.05 {
        warnings.push(format!("the tempo {bpm:.2} BPM is written as {whole} BPM"));
    }
    Ok(whole as u32)
}

/// Refuses music longer than YuE2 sings: `quarters` quarter notes at `bpm`.
fn check_length(quarters: f64, bpm: u32) -> Result<(), Vec<Problem>> {
    let seconds = quarters * 60.0 / f64::from(bpm);
    if seconds <= MAX_IMPORT_SECONDS {
        return Ok(());
    }
    Err(refused(format!(
        "the music lasts {} at {bpm} BPM and YuE2 sings at most {}; cut the file to the part to cover",
        clock(seconds),
        clock(MAX_IMPORT_SECONDS)
    )))
}

/// Seconds as `m:ss`.
fn clock(seconds: f64) -> String {
    if seconds.is_nan() || seconds >= 360_000.0 {
        return "over 100 hours".into();
    }
    let whole = seconds.round() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// The list entry of a part or track.
fn track_info(index: usize, name: String, notes: &[RawNote], percussion: bool) -> TrackInfo {
    TrackInfo { index: count(index), name, notes: count(notes.len()), polyphonic: polyphonic(notes), percussion }
}

/// Whether notes sound together: more than one in twenty starts while
/// another sounds on for more than a sixteenth, or with another. A few
/// overlaps are a legato line or a double stop, not chords.
fn polyphonic(notes: &[RawNote]) -> bool {
    let mut spans: Vec<(f64, f64)> = notes.iter().map(|note| (note.onset, note.end)).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sounding_until = f64::NEG_INFINITY;
    let mut last_onset = f64::NEG_INFINITY;
    let mut overlapping = 0;
    for (onset, end) in spans {
        if onset < sounding_until - OVERLAP || onset - last_onset < 1.0 {
            overlapping += 1;
        }
        sounding_until = sounding_until.max(end);
        last_onset = onset;
    }
    overlapping * 20 > notes.len()
}

/// Makes the score from a file's source.
fn finish(source: Source, source_part: String, tracks: Vec<TrackInfo>) -> Result<Imported, Vec<Problem>> {
    let Source { bpm, bars, sections, notes, chords, syllables, mut warnings } = source;
    let mut starts = Vec::with_capacity(bars.len());
    let mut end: Ticks = 0;
    for bar in &bars {
        starts.push(end);
        end += bar.meter.ticks();
    }
    check_length(end as f64 / TICKS_PER_QUARTER as f64, bpm)?;
    let line = top_line(&notes);
    let (melody, moved, dropped) = on_grid(&line, end);
    if melody.is_empty() {
        return Err(refused("the melody has no notes"));
    }
    if moved > 0 {
        warnings.push(format!("{moved} of {} notes were moved to the 1/32-note grid", melody.len()));
    }
    if dropped > 0 {
        warnings.push(format!("{dropped} notes too close to the next to fit the 1/32-note grid were left out"));
    }
    let chords = chords_on_grid(&chords, end);
    let names = section_names(&sections, &starts, end, &melody, &mut warnings);
    let event_bars: Vec<EventBar> = bars
        .iter()
        .zip(&starts)
        .zip(&names)
        .map(|((bar, &start), &name)| EventBar {
            start,
            end: start + bar.meter.ticks(),
            meter: bar.meter,
            key: bar.key,
            section: Some(name),
        })
        .collect();
    let chords: Vec<(Ticks, &str)> = chords.iter().map(|(at, symbol)| (*at, symbol.as_str())).collect();
    let abc = compile(bpm, &event_bars, &melody, &[], &chords)
        .map_err(|message| refused(format!("the melody cannot be written as a score: {message}")))?;
    let score = parse_tune(&abc, 0).map_err(|problems| {
        let first = problems.first().map(Problem::to_string).unwrap_or_default();
        refused(format!("the score made of the file does not read: {first}"))
    })?;
    if score.vocal.events() != melody || !score.ins.notes.is_empty() || score.vocal.harmony() != chords {
        return Err(refused("the score made of the file does not hold the melody and chords it was written from"));
    }
    let lyrics_draft = lyrics_draft(&syllables, &melody, &starts, end, &names);
    Ok(Imported { abc, source_part, lyrics_draft, warnings, tracks })
}

/// The nearest grid point.
fn snap(time: f64) -> Ticks {
    // Times are bounded by the length check before a score is written; a
    // part's list is read before it, and `as` saturates.
    ((time / GRID as f64).round() as Ticks).saturating_mul(GRID)
}

/// The top line: notes by onset, the highest of those that start together,
/// and a higher note cutting the one it starts in.
fn top_line(notes: &[RawNote]) -> Vec<RawNote> {
    let mut sorted: Vec<RawNote> = notes.iter().copied().filter(|note| note.end > note.onset).collect();
    sorted.sort_by(|a, b| a.onset.total_cmp(&b.onset).then(b.pitch.cmp(&a.pitch)));
    let mut line: Vec<RawNote> = Vec::with_capacity(sorted.len());
    for note in sorted {
        match line.last_mut() {
            Some(last) if note.onset < last.end => {
                // A lower note of a chord, or one that starts under a
                // higher note held on, is not the melody.
                if note.onset > last.onset && (note.pitch > last.pitch || last.end - note.onset <= OVERLAP) {
                    last.end = note.onset;
                    line.push(note);
                }
            }
            _ => line.push(note),
        }
    }
    line
}

/// The top line on the grid, before `end`: each onset and end moved to the
/// nearest grid point, a note at least one long, of two that land on one
/// point the longer, and each cut where the next begins. Also how many notes
/// moved and how many were left out.
fn on_grid(line: &[RawNote], end: Ticks) -> (Vec<Event>, usize, usize) {
    let mut placed: Vec<(Event, RawNote)> = Vec::with_capacity(line.len());
    let mut dropped = 0;
    for &note in line {
        let onset = snap(note.onset).max(0);
        if onset >= end {
            dropped += 1;
            continue;
        }
        let stop = snap(note.end).max(onset + GRID).min(end);
        if let Some((last, raw)) = placed.last_mut() {
            if last.0 == onset {
                dropped += 1;
                if note.end - note.onset > raw.end - raw.onset {
                    *last = (onset, note.pitch, stop - onset);
                    *raw = note;
                }
                continue;
            }
            if last.0 + last.2 > onset {
                last.2 = onset - last.0;
            }
        }
        placed.push(((onset, note.pitch, stop - onset), note));
    }
    let moved = placed
        .iter()
        .filter(|((onset, _, length), raw)| {
            (*onset as f64 - raw.onset).abs() > 0.5 || ((onset + length) as f64 - raw.end).abs() > 0.5
        })
        .count();
    (placed.into_iter().map(|(event, _)| event).collect(), moved, dropped)
}

/// The chord symbols on the grid, before `end`: of two at one point the
/// later, and a symbol that restates the chord in force dropped.
fn chords_on_grid(chords: &[(f64, String)], end: Ticks) -> Vec<(Ticks, String)> {
    let mut placed: Vec<(Ticks, &str)> = chords
        .iter()
        .map(|(at, symbol)| (snap(*at).max(0), symbol.as_str()))
        .filter(|&(at, _)| at < end)
        .collect();
    placed.sort_by_key(|&(at, _)| at);
    let mut out: Vec<(Ticks, String)> = Vec::with_capacity(placed.len());
    for (index, &(at, symbol)) in placed.iter().enumerate() {
        if placed.get(index + 1).is_some_and(|next| next.0 == at) {
            continue;
        }
        if out.last().is_none_or(|(_, last)| last != symbol) {
            out.push((at, symbol.to_string()));
        }
    }
    out
}

/// The section of each bar, one of the eight an instrumental's score takes
/// (so a cover can also be made an instrumental). A section the file names
/// is named so; one it does not (a double barline, a rehearsal letter) is
/// named by its place: without melody notes intro, interlude or outro, with
/// them the same as the last section of the same mark, or else verse after
/// anything but a verse and chorus after a verse. A file with no sections
/// is one verse.
fn section_names(
    sections: &[(usize, Option<String>)],
    starts: &[Ticks],
    end: Ticks,
    melody: &[Event],
    warnings: &mut Vec<String>,
) -> Vec<&'static str> {
    let bars = starts.len();
    let mut marked: Vec<(usize, Option<&str>)> = Vec::new();
    for (bar, label) in sections {
        if *bar >= bars {
            continue;
        }
        match marked.iter_mut().find(|(at, _)| at == bar) {
            Some(entry) => entry.1 = entry.1.or(label.as_deref()),
            None => marked.push((*bar, label.as_deref())),
        }
    }
    marked.sort_by_key(|&(bar, _)| bar);
    if marked.first().is_none_or(|&(bar, _)| bar != 0) {
        marked.insert(0, (0, None));
    }
    if marked.len() == 1 {
        return vec![marked[0].1.and_then(known_section).unwrap_or("verse"); bars];
    }
    let mut names = Vec::with_capacity(bars);
    let mut by_mark: HashMap<String, &'static str> = HashMap::new();
    let mut guessed = false;
    let mut previous: Option<&'static str> = None;
    for (index, &(first, label)) in marked.iter().enumerate() {
        let last = marked.get(index + 1).map_or(bars, |next| next.0);
        let name = match label.and_then(known_section) {
            Some(name) => name,
            None => {
                guessed = true;
                let (from, to) = (starts[first], starts.get(last).copied().unwrap_or(end));
                let next = melody.partition_point(|note| note.0 + note.2 <= from);
                let sung = melody.get(next).is_some_and(|note| note.0 < to);
                let mark = label.map(words).filter(|mark| !mark.is_empty());
                if !sung {
                    if index == 0 {
                        "intro"
                    } else if index + 1 == marked.len() {
                        "outro"
                    } else {
                        "interlude"
                    }
                } else if let Some(&name) = mark.as_ref().and_then(|mark| by_mark.get(mark)) {
                    name
                } else {
                    let name = if previous == Some("verse") { "chorus" } else { "verse" };
                    if let Some(mark) = mark {
                        by_mark.insert(mark, name);
                    }
                    name
                }
            }
        };
        names.extend(std::iter::repeat_n(name, last - first));
        previous = Some(name);
    }
    if guessed {
        warnings.push(
            "sections the file does not name were called intro, verse, chorus, interlude or outro by their place; rename the % comments and the lyric tags to fit the song"
                .into(),
        );
    }
    names
}

/// A section name in the file as one of the eight, by its words in English
/// or the Japanese pop terms, the numbering and remarks after them ignored
/// (`Verse 2`, `Pre-Chorus`, `chorus x2`, `サビ1`).
fn known_section(label: &str) -> Option<&'static str> {
    let words: Vec<String> = label
        .split(|c: char| !c.is_alphabetic() && !is_wide_letter(c))
        .filter(|word| !word.is_empty())
        .map(fold)
        .collect();
    // All the words, the first, the first two.
    let candidates =
        [words.concat(), words.first().cloned().unwrap_or_default(), words.iter().take(2).cloned().collect()];
    candidates.iter().find_map(|key| {
        Some(match key.as_str() {
            "intro" | "introduction" | "イントロ" | "前奏" => "intro",
            "verse" | "aメロ" | "amelo" => "verse",
            "prechorus" | "bメロ" | "bmelo" | "build" | "buildup" => "pre-chorus",
            "chorus" | "refrain" | "hook" | "サビ" | "大サビ" | "落ちサビ" | "ラスサビ" => "chorus",
            "bridge" | "middleeight" | "middle" | "cメロ" | "cmelo" | "dメロ" => "bridge",
            "interlude" | "間奏" | "break" => "interlude",
            "solo" | "guitarsolo" | "instrumental" | "inst" | "ソロ" | "ギターソロ" => "instrumental",
            "outro" | "ending" | "coda" | "アウトロ" | "後奏" | "エンディング" => "outro",
            _ => return None,
        })
    })
}

/// A mark's words, folded, as a key that finds the same mark again.
fn words(label: &str) -> String {
    label.split(|c: char| !c.is_alphabetic() && !is_wide_letter(c)).map(fold).collect()
}

/// A full-width Latin letter (`Ａ`).
fn is_wide_letter(c: char) -> bool {
    matches!(c, '\u{FF21}'..='\u{FF3A}' | '\u{FF41}'..='\u{FF5A}')
}

/// Lower case, full-width Latin letters as ASCII.
fn fold(word: &str) -> String {
    word.chars()
        .map(|c| if is_wide_letter(c) { char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c) } else { c })
        .flat_map(char::to_lowercase)
        .collect()
}

/// The lyrics under the tags of the score's sections (a run of bars with
/// one name is one section, as the score's `%` comments are), every section
/// tagged even where nothing is sung, so the two line up. A line ends where
/// the file ends one, where the melody rests a quarter note or more before
/// a syllable, and at a section's end. Words are joined with spaces, a word's
/// syllables without, and kana and CJK ideographs without either.
fn lyrics_draft(
    syllables: &[Syllable],
    melody: &[Event],
    starts: &[Ticks],
    end: Ticks,
    names: &[&'static str],
) -> Option<String> {
    if syllables.is_empty() || names.is_empty() {
        return None;
    }
    let mut sections: Vec<(&str, Vec<String>)> = Vec::new();
    let mut section_of_bar = Vec::with_capacity(names.len());
    for (index, &name) in names.iter().enumerate() {
        if index == 0 || names[index - 1] != name {
            sections.push((name, Vec::new()));
        }
        section_of_bar.push(sections.len() - 1);
    }
    let mut order: Vec<&Syllable> = syllables.iter().collect();
    order.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut open: Option<usize> = None;
    let mut line = String::new();
    let mut joins = false;
    let mut line_ended = false;
    for syllable in order {
        let at = snap(syllable.at).clamp(0, end - 1);
        let bar = starts.partition_point(|&start| start <= at).saturating_sub(1);
        let section = section_of_bar.get(bar).copied().unwrap_or(0);
        let before = melody.partition_point(|note| note.0 < at);
        let rested = before.checked_sub(1).is_some_and(|last| {
            let (onset, _, length) = melody[last];
            at - (onset + length) >= TICKS_PER_QUARTER
        });
        if open != Some(section) || line_ended || rested {
            if let Some(index) = open.filter(|_| !line.is_empty()) {
                sections[index].1.push(std::mem::take(&mut line));
            }
            line.clear();
            open = Some(section);
            joins = false;
        }
        let text = syllable.text.trim();
        if !text.is_empty() {
            let close = line.chars().next_back().is_some_and(unspaced) && text.chars().next().is_some_and(unspaced);
            if !line.is_empty() && !joins && !close {
                line.push(' ');
            }
            line.push_str(text);
        }
        joins = syllable.joins_next;
        line_ended = syllable.ends_line;
    }
    if let Some(index) = open.filter(|_| !line.is_empty()) {
        sections[index].1.push(line);
    }
    let blocks: Vec<String> = sections
        .iter()
        .map(|(name, lines)| {
            let mut block = format!("[{}]", title_case(name));
            for line in lines {
                block.push('\n');
                block.push_str(line);
            }
            block
        })
        .collect();
    Some(blocks.join("\n\n") + "\n")
}

/// Writing without spaces between words: kana, CJK ideographs and their
/// punctuation, full-width forms.
fn unspaced(c: char) -> bool {
    matches!(
        c,
        '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}'
    )
}

/// Asserts that the score made reads, with these bars, key, meter and tempo.
#[cfg(test)]
fn assert_shape(imported: &Imported, bars: u32, key: &str, meter: &str, bpm: u32) {
    let summary = match super::parse(&imported.abc) {
        Ok(score) => score.summary(),
        Err(problems) => panic!("{problems:#?}\n{}", imported.abc),
    };
    let shape = (summary.bars, summary.key.as_str(), summary.meter.as_str(), summary.tempo_bpm);
    assert_eq!(shape, (bars, key, meter, bpm), "{}", imported.abc);
}

#[cfg(test)]
mod tests {
    use super::super::rewrite::SECTIONS;
    use super::*;

    fn note(onset: f64, end: f64, pitch: u8) -> RawNote {
        RawNote { onset, end, pitch }
    }

    #[test]
    fn the_top_line_takes_the_highest_note_and_follows_a_legato_line() {
        // A C-E-G chord, then a lower note under the held G, then a lower
        // note that starts as the G ends, then a higher note that cuts it.
        let notes = [
            note(0.0, 512.0, 60),
            note(0.0, 512.0, 67),
            note(0.0, 512.0, 64),
            note(256.0, 512.0, 48),
            note(500.0, 768.0, 62),
            note(640.0, 1024.0, 72),
        ];
        let line = top_line(&notes);
        assert_eq!(line, vec![note(0.0, 500.0, 67), note(500.0, 640.0, 62), note(640.0, 1024.0, 72)]);
        assert!(polyphonic(&notes));
        assert!(!polyphonic(&line));
    }

    #[test]
    fn notes_move_to_the_grid_and_the_longer_of_two_on_one_point_stays() {
        let line = [
            note(3.0, 250.0, 60),
            // Lands on 256 with the next one, and is shorter.
            note(250.0, 262.0, 61),
            note(262.0, 512.0, 62),
            note(512.0, 520.0, 64),
        ];
        let (events, moved, dropped) = on_grid(&line, 1024);
        assert_eq!(events, vec![(0, 60, 256), (256, 62, 256), (512, 64, 32)]);
        assert_eq!((moved, dropped), (3, 1));
        // Nothing past the end; a note that crosses it is cut there.
        let (events, _, dropped) = on_grid(&[note(900.0, 2000.0, 60), note(1100.0, 1200.0, 62)], 1024);
        assert_eq!((events, dropped), (vec![(896, 60, 128)], 1));
    }

    #[test]
    fn chords_on_one_point_keep_the_later_and_restatements_go() {
        let chords = [(0.0, "C".to_string()), (5.0, "Am".to_string()), (256.0, "Am".to_string()), (512.0, "F".to_string())];
        assert_eq!(chords_on_grid(&chords, 512), vec![(0, "Am".to_string())]);
    }

    #[test]
    fn section_marks_are_named_in_english_and_japanese() {
        for (label, name) in [
            ("Verse 2", "verse"),
            ("PRE-CHORUS", "pre-chorus"),
            ("Chorus x2", "chorus"),
            ("Guitar Solo", "instrumental"),
            ("Ａメロ", "verse"),
            ("Bメロ", "pre-chorus"),
            ("サビ1", "chorus"),
            ("大サビ", "chorus"),
            ("間奏", "interlude"),
            ("Middle 8", "bridge"),
            ("Coda", "outro"),
        ] {
            assert_eq!(known_section(label), Some(name), "{label}");
        }
        for label in ["A", "B2", "rit.", "", "Verso"] {
            assert_eq!(known_section(label), None, "{label}");
        }
        for name in ["intro", "verse", "pre-chorus", "chorus", "bridge", "interlude", "outro", "instrumental"] {
            assert!(SECTIONS.contains(&name));
        }
    }

    #[test]
    fn unnamed_sections_are_named_by_their_place() {
        // Six one-bar sections: nothing sung, then A, B, A, nothing, and a
        // known name.
        let starts: Vec<Ticks> = (0..6).map(|bar| bar * 1024).collect();
        let melody = [(1024, 60, 1024), (2048, 60, 1024), (3072, 60, 1024), (5120, 60, 1024)];
        let sections = vec![
            (0, None),
            (1, Some("A".to_string())),
            (2, Some("B".to_string())),
            (3, Some("A".to_string())),
            (4, None),
            (5, Some("Bridge".to_string())),
        ];
        let mut warnings = Vec::new();
        let names = section_names(&sections, &starts, 6 * 1024, &melody, &mut warnings);
        assert_eq!(names, vec!["intro", "verse", "chorus", "verse", "interlude", "bridge"]);
        assert_eq!(warnings.len(), 1);
        // No sections at all: one verse, and nothing to say.
        let mut warnings = Vec::new();
        assert_eq!(section_names(&[], &starts, 6 * 1024, &melody, &mut warnings), vec!["verse"; 6]);
        assert!(warnings.is_empty());
    }

    #[test]
    fn the_lyrics_draft_breaks_lines_at_rests_and_joins_syllables() {
        let syllable = |at: f64, text: &str, joins_next: bool| Syllable { at, text: text.into(), joins_next, ends_line: false };
        // Bars of 1024; "Hel-lo world" then a half rest, "a-gain", then the
        // chorus in Japanese.
        let melody = [(0, 60, 256), (256, 62, 256), (512, 64, 256), (1280, 65, 256), (1536, 67, 256), (2048, 60, 256), (2304, 60, 256)];
        let syllables = [
            syllable(0.0, "Hel", true),
            syllable(256.0, "lo", false),
            syllable(512.0, "world", false),
            syllable(1280.0, "a", true),
            syllable(1536.0, "gain", false),
            syllable(2048.0, "は", false),
            syllable(2304.0, "る", false),
        ];
        let names = ["verse", "verse", "chorus"];
        let draft = lyrics_draft(&syllables, &melody, &[0, 1024, 2048], 3072, &names);
        assert_eq!(draft.as_deref(), Some("[Verse]\nHello world\nagain\n\n[Chorus]\nはる\n"));
        assert_eq!(lyrics_draft(&[], &melody, &[0], 1024, &["verse"]), None);
    }

    #[test]
    fn lengths_and_tempos_outside_the_limits_are_refused() {
        assert!(check_length(720.0, 120).is_ok());
        let problems = check_length(722.0, 120).expect_err("too long");
        assert_eq!(problems[0].code, ProblemCode::Import);
        assert!(problems[0].message.contains("6:01 at 120 BPM"), "{}", problems[0].message);
        assert!(check_length(f64::INFINITY, 120).is_err());
        let mut warnings = Vec::new();
        assert_eq!(tempo(Some(92.5), &mut warnings), Ok(93));
        assert_eq!(tempo(None, &mut warnings), Ok(120));
        assert_eq!(warnings.len(), 2);
        assert!(tempo(Some(1000.0), &mut warnings).is_err());
        assert!(tempo(Some(f64::NAN), &mut warnings).is_err());
        assert_eq!(clock(f64::INFINITY), "over 100 hours");
    }

    #[test]
    fn the_typescript_types_carry_the_score_prefix() {
        use ts_rs::TS;
        let cfg = ts_rs::Config::new().with_large_int("number");
        let imported = Imported::decl(&cfg);
        assert!(imported.starts_with("type ScoreImported"), "{imported}");
        assert!(imported.contains("tracks: Array<ScoreTrackInfo>"), "{imported}");
        assert!(TrackInfo::decl(&cfg).starts_with("type ScoreTrackInfo"));
    }
}
