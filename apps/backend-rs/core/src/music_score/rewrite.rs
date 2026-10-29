//! The two rewrites the backend makes of a score: the chord-free score of a
//! cover (`abc_tools.py strip-chords`) and the instrumental's score, the
//! vocal melody moved to `Ins` (`instrumentalize.py` and the event writer of
//! `compile_score.py`).
//!
//! Both check their result as the helpers do: it reads back, and the notes
//! that were to stay did. A failure of those checks would be a fault here,
//! and is reported as a problem rather than a score that sounds different.

use super::notation::{
    gcd, letter_index, line_spans, match_token, quarters, Key, Meter, Ticks, Token, DURATIONS, LETTERS, NATURAL,
    TICKS_PER_WHOLE,
};
use super::parse::{parse_tune, Score, Track};
use super::{count, parse, Problem, ProblemCode, Voice};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// The section names an instrumental's score may carry (`compile_score.py`).
pub(super) const SECTIONS: [&str; 8] = ["intro", "verse", "pre-chorus", "chorus", "bridge", "interlude", "outro", "instrumental"];

/// What moving the vocal melody to `Ins` did.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreTransfer"))]
pub struct Transfer {
    /// The vocal notes now in `Ins`: all of them, unchanged.
    pub moved_notes: u32,
    pub original_ins_notes: u32,
    /// `Ins` notes no vocal note overlapped.
    pub unaltered_ins_notes: u32,
    pub output_ins_notes: u32,
    /// `Ins` notes a vocal note overlapped: the vocal note wins, and only
    /// their parts outside it are kept.
    pub affected_ins_notes: Vec<AffectedNote>,
    pub nominal_seconds: f64,
}

/// An `Ins` note the vocal melody overlapped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreAffectedNote"))]
pub struct AffectedNote {
    /// Which `Ins` note of the source, from 1.
    pub note: u32,
    /// The bar it starts in, from 1.
    pub bar: u32,
    /// Quarter notes from the start of the score, as a fraction (`3/2`).
    pub onset: String,
    pub pitch: u8,
    /// Quarter notes, as a fraction.
    pub duration: String,
    /// The (onset, length) pieces kept, in quarter notes; none when the
    /// vocal melody covered it whole.
    pub retained: Vec<(String, String)>,
}

/// The first problem of a result that should have read back.
fn unreadable(what: &str, problems: &[Problem]) -> Vec<Problem> {
    let first = problems.first().map(Problem::to_string).unwrap_or_default();
    transform_problem(format!("{what} does not read: {first}"))
}

fn transform_problem(message: impl Into<String>) -> Vec<Problem> {
    vec![Problem { code: ProblemCode::Transform, voice: None, bar: None, line: None, message: message.into() }]
}

fn track(score: &Score, voice: Voice) -> &Track {
    match voice {
        Voice::Vocal => &score.vocal,
        Voice::Ins => &score.ins,
    }
}

/// Removes the chord symbols from a score; with `keep_voice`, the other
/// voice's notes become rests of the same lengths. Every kept sounding note,
/// onset and length, the meters and the tempo stay as they were. The result
/// is the tune alone, without the preamble.
pub fn strip_chords(text: &str, keep_voice: Option<Voice>) -> Result<String, Vec<Problem>> {
    let source = parse(text)?;
    let voices: HashMap<usize, Voice> = source.music_lines.iter().copied().collect();
    let mut output = String::with_capacity(source.text.len());
    for (index, (start, _, next)) in line_spans(&source.text).into_iter().enumerate() {
        let line = &source.text[start..next];
        match voices.get(&index) {
            Some(&voice) => strip_line(line, keep_voice.is_none_or(|kept| kept == voice), &mut output),
            None => output.push_str(line),
        }
    }
    let result = parse_tune(&output, 0).map_err(|problems| unreadable("the score without chords", &problems))?;
    let kept: Vec<Voice> = keep_voice.map_or_else(|| vec![Voice::Vocal, Voice::Ins], |voice| vec![voice]);
    for voice in [Voice::Vocal, Voice::Ins] {
        let (old, new) = (track(&source, voice), track(&result, voice));
        if old.bars != new.bars || (kept.contains(&voice) && old.events() != new.events()) {
            return Err(transform_problem(format!("removing the chords changed {}", voice.name())));
        }
        if !kept.contains(&voice) && !new.notes.is_empty() {
            return Err(transform_problem(format!("{} was not silenced", voice.name())));
        }
        if !new.chords.is_empty() {
            return Err(transform_problem("removing the chords left a chord symbol"));
        }
    }
    Ok(output)
}

/// A music line with its chord symbols removed (the helper's `TOKEN.sub`),
/// and its notes made rests unless `keep_notes`.
fn strip_line(line: &str, keep_notes: bool, out: &mut String) {
    let mut at = 0;
    while let Some(c) = line[at..].chars().next() {
        match match_token(&line[at..]) {
            Some((Token::Chord(_), used)) => at += used,
            Some((Token::Note { duration, .. }, used)) if !keep_notes => {
                out.push('z');
                out.push_str(duration);
                at += used;
            }
            Some((_, used)) => {
                out.push_str(&line[at..at + used]);
                at += used;
            }
            None => {
                out.push(c);
                at += c.len_utf8();
            }
        }
    }
}

/// Moves every vocal note to `Ins` for an instrumental: the vocal melody
/// wins where the two overlap, `Ins` keeps only its notes' parts outside
/// it, and `Vocal` is left with rests and the chord symbols. The result is
/// the tune alone, without the preamble.
pub fn instrumentalize(text: &str) -> Result<(String, Transfer), Vec<Problem>> {
    let source = parse(text)?;
    let (vocal, ins) = (&source.vocal, &source.ins);
    if vocal.notes.is_empty() && ins.notes.is_empty() {
        return Err(transform_problem("the score contains no sounding notes"));
    }
    let occupied: Vec<(Ticks, Ticks)> = vocal.notes.iter().map(|n| (n.onset, n.onset + n.duration)).collect();
    let mut merged = vocal.events();
    let mut affected = Vec::new();
    let mut unaltered = 0;
    for (index, note) in ins.notes.iter().enumerate() {
        let end = note.onset + note.duration;
        let pieces = outside(note.onset, end, &occupied);
        if pieces == [(note.onset, end)] {
            unaltered += 1;
        } else {
            affected.push(AffectedNote {
                note: count(index + 1),
                bar: count(ins.bar_at(note.onset) + 1),
                onset: quarters(note.onset),
                pitch: note.pitch,
                duration: quarters(note.duration),
                retained: pieces.iter().map(|&(a, b)| (quarters(a), quarters(b - a))).collect(),
            });
        }
        merged.extend(pieces.iter().map(|&(a, b)| (a, note.pitch, b - a)));
    }
    merged.sort_unstable();

    for (index, (start, end, _)) in line_spans(&source.text).into_iter().enumerate() {
        if let Some(label) = source.text[start..end].strip_prefix("% ") {
            if !SECTIONS.contains(&label) {
                return Err(vec![Problem {
                    code: ProblemCode::Transform,
                    voice: None,
                    bar: None,
                    line: Some(source.line_offset + count(index + 1)),
                    message: format!(
                        "unknown section label {label:?}: an instrumental's sections are intro, verse, pre-chorus, chorus, bridge, interlude, outro and instrumental"
                    ),
                }]);
            }
        }
    }
    let starts: HashSet<Ticks> = vocal.bars.iter().map(|bar| bar.start).collect();
    if vocal.keys.iter().any(|(at, _)| !starts.contains(at)) {
        return Err(transform_problem(
            "an inline key change occurs inside a bar; move it to a barline without changing pitches first",
        ));
    }
    let sections: HashMap<Ticks, &str> = source
        .sections
        .iter()
        .filter_map(|section| Some((vocal.bars.get(section.first_bar)?.start, section.name.as_deref()?)))
        .collect();
    let mut section = None;
    let bars: Vec<EventBar> = vocal
        .bars
        .iter()
        .map(|bar| {
            let upto = vocal.keys.partition_point(|(at, _)| *at <= bar.start);
            let key = vocal.keys[..upto].last().map_or(source.key, |&(_, key)| key);
            section = sections.get(&bar.start).copied().or(section);
            EventBar { start: bar.start, end: bar.end(), meter: bar.meter, key, section }
        })
        .collect();
    let mut chords: Vec<(Ticks, &str)> = Vec::new();
    for chord in &vocal.chords {
        match chords.last() {
            Some(&(at, symbol)) if at == chord.at => {
                if symbol != chord.symbol {
                    return Err(transform_problem(format!(
                        "conflicting chord symbols {symbol:?} and {:?} at the same time",
                        chord.symbol
                    )));
                }
            }
            _ => chords.push((chord.at, &chord.symbol)),
        }
    }

    let converted = compile(source.bpm, &bars, &[], &merged, &chords).map_err(transform_problem)?;
    let target = parse_tune(&converted, 0).map_err(|problems| unreadable("the instrumental score", &problems))?;
    if target.ins.events() != merged || !target.vocal.notes.is_empty() {
        return Err(transform_problem("the voice transfer changed the intended notes"));
    }
    if target.ins.bars != ins.bars || target.bpm != source.bpm {
        return Err(transform_problem("the voice transfer changed the meter, timing or tempo"));
    }
    if target.vocal.harmony() != vocal.harmony() {
        return Err(transform_problem("the voice transfer changed the harmony"));
    }
    let transfer = Transfer {
        moved_notes: count(vocal.notes.len()),
        original_ins_notes: count(ins.notes.len()),
        unaltered_ins_notes: unaltered,
        output_ins_notes: count(merged.len()),
        affected_ins_notes: affected,
        nominal_seconds: source.nominal_seconds(),
    };
    Ok((converted, transfer))
}

/// The parts of [start, end) outside the occupied intervals (sorted and
/// apart, as a monophonic voice's notes are).
fn outside(start: Ticks, end: Ticks, occupied: &[(Ticks, Ticks)]) -> Vec<(Ticks, Ticks)> {
    let mut pieces = Vec::new();
    let mut cursor = start;
    let first = occupied.partition_point(|&(_, right)| right <= start);
    for &(left, right) in occupied[first..].iter().take_while(|&&(left, _)| left < end) {
        if left > cursor {
            pieces.push((cursor, left));
        }
        cursor = cursor.max(right);
    }
    if cursor < end {
        pieces.push((cursor, end));
    }
    pieces
}

/// One bar of the score to write.
pub(super) struct EventBar<'a> {
    pub start: Ticks,
    pub end: Ticks,
    pub meter: Meter,
    pub key: Key,
    /// The section the bar is in.
    pub section: Option<&'a str>,
}

/// A sounding note to write: onset, MIDI pitch and length.
pub(super) type Event = (Ticks, u8, Ticks);

/// The coarsest whole-note fraction that writes `time`: 1/1024 of a whole
/// is one tick.
fn whole_denominator(time: Ticks) -> u64 {
    TICKS_PER_WHOLE as u64 / gcd(time.unsigned_abs(), TICKS_PER_WHOLE as u64)
}

fn lcm(a: u64, b: u64) -> u64 {
    a / gcd(a, b) * b
}

/// Writes a score in the native dialect from events (`compile_score.py`'s
/// `compile_events`): the two melodies, each monophonic, and the chords on
/// `Vocal`; one group per run of up to four bars with the same meter, key
/// and section, `L:` the coarsest power of two from 1/32 that writes every
/// time, and each bar's notes spelled for its key. The instrumental writes
/// notes in `Ins` only, an imported melody in `Vocal` only, where a chord
/// change inside a note splits it with a tie.
pub(super) fn compile(
    bpm: u32,
    bars: &[EventBar],
    vocal: &[Event],
    ins: &[Event],
    chords: &[(Ticks, &str)],
) -> Result<String, String> {
    if vocal.is_empty() && ins.is_empty() {
        return Err("the score has no sounding notes".into());
    }
    if [vocal, ins].iter().any(|notes| notes.windows(2).any(|pair| pair[0].0 + pair[0].2 > pair[1].0)) {
        return Err("overlapping melody notes; choose one lead line first".into());
    }
    let mut unit: u64 = 32;
    for bar in bars {
        unit = lcm(unit, 4 * u64::from(bar.meter.unit));
    }
    for &(onset, _, duration) in vocal.iter().chain(ins) {
        unit = lcm(lcm(unit, whole_denominator(onset)), whole_denominator(duration));
    }
    for &(at, _) in chords {
        unit = lcm(unit, whole_denominator(at));
    }
    if unit > 1024 || !unit.is_power_of_two() {
        return Err("the rhythm is outside the power-of-two grid".into());
    }
    let unit_ticks = TICKS_PER_WHOLE / unit as Ticks;
    let vocal = write_voice(bars, vocal, chords, unit_ticks)?;
    let ins = write_voice(bars, ins, &[], unit_ticks)?;

    let Some(opening) = bars.first() else {
        return Err("the score has no bars".into());
    };
    let mut lines = vec![
        "X:1".to_string(),
        "T:".to_string(),
        format!("M:{}", opening.meter),
        format!("L:1/{unit}"),
        format!("Q:1/4={bpm}"),
        "V: Vocal clef=treble name=\"Vocal Melody\" snm=\"Vocal\"".to_string(),
        "V: Ins clef=treble name=\"Ins Melody\" snm=\"Inst.\"".to_string(),
        format!("K:{}", opening.key.name),
    ];
    let same = |a: &EventBar, b: &EventBar| a.meter == b.meter && a.key == b.key && a.section == b.section;
    let mut index = 0;
    while index < bars.len() {
        let bar = &bars[index];
        let previous = if index == 0 { bar } else { &bars[index - 1] };
        let mut end = index + 1;
        while end < bars.len() && end - index < 4 && same(&bars[end], bar) {
            end += 1;
        }
        if let Some(section) = bar.section {
            if index == 0 || previous.section != Some(section) {
                lines.push(format!("% {section}"));
            }
        }
        for (voice, rendered) in [("Vocal", &vocal), ("Ins", &ins)] {
            lines.push(format!("V: {voice}"));
            if bar.meter != previous.meter {
                lines.push(format!("M:{}", bar.meter));
            }
            if bar.key != previous.key {
                lines.push(format!("K:{}", bar.key.name));
            }
            lines.push(compress(&rendered[index..end]));
        }
        index = end;
    }
    Ok(lines.join("\n") + "\n")
}

/// One voice's bars: its notes, the rests between them and the chord
/// symbols, the chord in force restated at each bar's start. A bar with
/// neither notes nor chords is `Z`.
fn write_voice(
    bars: &[EventBar],
    notes: &[Event],
    chords: &[(Ticks, &str)],
    unit_ticks: Ticks,
) -> Result<Vec<String>, String> {
    let mut rendered = Vec::with_capacity(bars.len());
    let mut first = 0;
    let mut next_chord = 0;
    let mut current: Option<&str> = None;
    for bar in bars {
        while first < notes.len() && notes[first].0 + notes[first].2 <= bar.start {
            first += 1;
        }
        while next_chord < chords.len() && chords[next_chord].0 <= bar.start {
            current = Some(chords[next_chord].1);
            next_chord += 1;
        }
        let mut changes: Vec<(Ticks, &str)> = current.map(|symbol| (bar.start, symbol)).into_iter().collect();
        while next_chord < chords.len() && chords[next_chord].0 < bar.end {
            current = Some(chords[next_chord].1);
            changes.push(chords[next_chord]);
            next_chord += 1;
        }
        // The bar in pieces: from, to, the pitch sounding (none for a rest)
        // and whether its note goes on past the bar.
        let mut pieces: Vec<(Ticks, Ticks, Option<u8>, bool)> = Vec::new();
        let mut cursor = bar.start;
        for &(onset, pitch, duration) in notes[first..].iter().take_while(|note| note.0 < bar.end) {
            let (a, b) = (onset.max(bar.start), (onset + duration).min(bar.end));
            if a > cursor {
                pieces.push((cursor, a, None, false));
            }
            pieces.push((a, b, Some(pitch), b < onset + duration));
            cursor = b;
        }
        if pieces.is_empty() && changes.is_empty() {
            rendered.push("Z".to_string());
            continue;
        }
        if cursor < bar.end {
            pieces.push((cursor, bar.end, None, false));
        }
        let mut written = String::new();
        let mut active = [None; 7];
        let mut change = changes.iter().peekable();
        for (from, to, pitch, goes_on) in pieces {
            let mut at = from;
            while at < to {
                while let Some(&(_, symbol)) = change.next_if(|&&(time, _)| time <= at) {
                    written.push('"');
                    written.push_str(symbol);
                    written.push('"');
                }
                // A chord change inside the piece cuts it there, tied.
                let stop = change.peek().map_or(to, |&&(time, _)| time.min(to));
                match pitch {
                    Some(pitch) => {
                        let parts = lengths(stop - at, unit_ticks)?;
                        for (index, units) in parts.iter().enumerate() {
                            written.push_str(&spelling(pitch, bar.key, &mut active));
                            if *units != 1 {
                                written.push_str(&units.to_string());
                            }
                            if index + 1 < parts.len() || stop < to || goes_on {
                                written.push('-');
                            }
                        }
                    }
                    None => rests(stop - at, unit_ticks, &mut written)?,
                }
                at = stop;
            }
        }
        rendered.push(written);
    }
    Ok(rendered)
}

/// A length as the multipliers that write it, longest first.
fn lengths(ticks: Ticks, unit_ticks: Ticks) -> Result<Vec<u64>, String> {
    if ticks <= 0 || ticks % unit_ticks != 0 {
        return Err(format!("unrepresentable length {} quarter notes", quarters(ticks)));
    }
    let mut left = (ticks / unit_ticks) as u64;
    let mut parts = Vec::new();
    for &part in DURATIONS.iter().rev() {
        while left >= part {
            parts.push(part);
            left -= part;
        }
    }
    Ok(parts)
}

fn rests(ticks: Ticks, unit_ticks: Ticks, out: &mut String) -> Result<(), String> {
    for units in lengths(ticks, unit_ticks)? {
        out.push('z');
        if units != 1 {
            out.push_str(&units.to_string());
        }
    }
    Ok(())
}

/// A MIDI pitch as a note name in `key`, with an accidental only where the
/// bar's state needs one (`compile_score.py`'s `spelling`): the letter the
/// signature already alters, then the smallest alteration, then sharps in
/// sharp keys and flats in flat keys.
fn spelling(pitch: u8, key: Key, active: &mut [Option<i64>; 7]) -> String {
    let prefer_sharp = key.fifths >= 0;
    // The helper's min() over (rank, letter, alteration, octave) tuples.
    let best = LETTERS
        .iter()
        .enumerate()
        .flat_map(|(index, &letter)| {
            [-1i64, 0, 1].into_iter().filter_map(move |alteration| {
                let base = i64::from(pitch) - alteration - 60 - NATURAL[index];
                let rank = (
                    alteration != key.signature(index),
                    alteration.abs(),
                    if prefer_sharp { alteration < 0 } else { alteration > 0 },
                );
                (base.rem_euclid(12) == 0).then_some((rank, letter, alteration, base.div_euclid(12)))
            })
        })
        .min();
    let Some((_, letter, alteration, octave)) = best else {
        return String::new();
    };
    let index = letter_index(letter).unwrap_or(0);
    let mut name = String::new();
    if active[index].unwrap_or_else(|| key.signature(index)) != alteration {
        name.push(match alteration {
            -1 => '_',
            0 => '=',
            _ => '^',
        });
        active[index] = Some(alteration);
    }
    let letter = char::from(letter);
    match octave {
        o if o < 0 => {
            name.push(letter);
            name.extend(std::iter::repeat_n(',', o.unsigned_abs() as usize));
        }
        0 => name.push(letter),
        o => {
            name.push(letter.to_ascii_lowercase());
            name.extend(std::iter::repeat_n('\'', (o - 1) as usize));
        }
    }
    name
}

/// A group's bars, with runs of whole-measure rests written `Z2`–`Z4`.
fn compress(bars: &[String]) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < bars.len() {
        if bars[index] != "Z" {
            out.push_str(&bars[index]);
            out.push('|');
            index += 1;
            continue;
        }
        let run = bars[index..].iter().take_while(|bar| *bar == "Z").count();
        out.push('Z');
        if run > 1 {
            out.push_str(&run.to_string());
        }
        out.push('|');
        index += run;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{header, SCORE};
    use super::*;

    fn one_group(vocal: &str, ins: &str) -> String {
        format!("{}% verse\nV: Vocal\n{vocal}\nV: Ins\n{ins}\n", header("4/4", 32, 88, "C"))
    }

    #[test]
    fn stripping_chords_keeps_every_note() {
        let preamble = "% seed: 1\n";
        let stripped = strip_chords(&format!("{preamble}{SCORE}"), None).expect("strip");
        assert!(!stripped.contains("\"C\""));
        assert!(stripped.starts_with("X:1\n"), "the preamble is not returned");
        assert!(stripped.contains("name=\"Vocal Melody\""), "the header's quotes stay");
        let (before, after) = (parse(SCORE).expect("source"), parse(&stripped).expect("stripped"));
        assert_eq!(before.vocal.events(), after.vocal.events());
        assert!(after.vocal.chords.is_empty());
        assert_eq!(stripped, super::super::fixtures::MELODY);
    }

    #[test]
    fn keeping_one_voice_rests_the_other_on_the_same_grid() {
        let text = one_group("\"Am\"^F8-F8c16|", "C,8D,8E,16|");
        let kept = strip_chords(&text, Some(Voice::Ins)).expect("strip");
        assert!(kept.contains("\nz8z8z16|\n"), "{kept}");
        let after = parse(&kept).expect("kept");
        assert!(after.vocal.notes.is_empty());
        assert_eq!(after.ins.events(), parse(&text).expect("source").ins.events());
        let vocal_only = strip_chords(&text, Some(Voice::Vocal)).expect("strip");
        assert!(vocal_only.contains("\n^F8-F8c16|\nV: Ins\nz8z8z16|\n"), "{vocal_only}");
    }

    #[test]
    fn stripping_a_broken_score_reports_its_problems() {
        let problems = strip_chords(&one_group("C5C27|", "Z|"), None).expect_err("broken");
        assert_eq!(problems[0].code, ProblemCode::Duration);
    }

    #[test]
    fn the_whole_vocal_melody_moves_to_ins_with_the_chords_kept() {
        let (converted, transfer) = instrumentalize(SCORE).expect("instrumental");
        let source = parse(SCORE).expect("source");
        let target = parse(&converted).expect("converted");
        assert!(target.vocal.notes.is_empty());
        assert_eq!(target.ins.events(), source.vocal.events());
        assert_eq!(target.vocal.harmony(), source.vocal.harmony());
        assert_eq!(target.section_tags(), "[Verse]\n\n[Chorus]\n");
        assert_eq!(transfer.moved_notes, 56);
        assert_eq!((transfer.original_ins_notes, transfer.output_ins_notes), (0, 56));
        assert!(transfer.affected_ins_notes.is_empty());
        // The written form, as compile_score.py writes it: L:1/32 at least,
        // the chord over a whole-bar rest in Vocal.
        assert!(converted.contains("L:1/32\n"));
        assert!(converted.contains(
            "% verse\nV: Vocal\n\"C\"z32|\"G\"z32|\"Am\"z32|\"F\"z32|\nV: Ins\nE4G4A4G4E4D4C8|D4E4G4E4D4C4D8|E4G4A4c4B4A4G8|F4E4D4E4G4E4C8|\n"
        ));
    }

    #[test]
    fn the_vocal_melody_wins_where_it_overlaps_ins() {
        let text = one_group("\"C\"C8z24|", "D32|");
        let (converted, transfer) = instrumentalize(&text).expect("instrumental");
        let expected = format!("{}% verse\nV: Vocal\n\"C\"z32|\nV: Ins\nC8D24|\n", header("4/4", 32, 88, "C"));
        assert_eq!(converted, expected);
        assert_eq!(transfer.moved_notes, 1);
        assert_eq!((transfer.original_ins_notes, transfer.unaltered_ins_notes, transfer.output_ins_notes), (1, 0, 2));
        assert_eq!(
            transfer.affected_ins_notes,
            vec![AffectedNote {
                note: 1,
                bar: 1,
                onset: "0".into(),
                pitch: 62,
                duration: "4".into(),
                retained: vec![("1".into(), "3".into())],
            }]
        );
    }

    #[test]
    fn moved_notes_are_spelled_for_the_bar() {
        // B-flat is written A-sharp in C, a sharp key: the spelling is
        // compile_score.py's, the pitch is the source's.
        let (converted, _) = instrumentalize(&one_group("^F8F8f8=F8|_B32-|B32|", "Z3|")).expect("instrumental");
        assert!(converted.contains("\nV: Vocal\nZ3|\nV: Ins\n^F8F8f8=F8|^A32-|^A32|\n"), "{converted}");
        let (converted, _) = instrumentalize(&one_group("Z|", "D16-D16|")).expect("instrumental");
        assert!(converted.contains("\nV: Vocal\nZ|\nV: Ins\nD32|\n"), "{converted}");
    }

    #[test]
    fn a_chord_change_inside_a_vocal_note_ties_it() {
        let (key, meter) = (Key::parse("C").expect("C"), Meter { beats: 4, unit: 4 });
        let bars = [
            EventBar { start: 0, end: 1024, meter, key, section: Some("verse") },
            EventBar { start: 1024, end: 2048, meter, key, section: Some("verse") },
        ];
        let chords = [(0, "C"), (512, "Am7"), (1024, "F")];
        let written = compile(88, &bars, &[(0, 64, 1536)], &[], &chords).expect("compile");
        assert!(written.contains("\nV: Vocal\n\"C\"E16-\"Am7\"E16-|\"F\"E16z16|\nV: Ins\nZ2|\n"), "{written}");
        let read = parse(&written).expect("score");
        assert_eq!(read.vocal.events(), vec![(0, 64, 1536)]);
        assert_eq!(read.vocal.harmony(), vec![(0, "C"), (512, "Am7"), (1024, "F")]);
    }

    #[test]
    fn an_unknown_section_label_cannot_be_transferred() {
        let text = one_group("C32|", "Z|").replace("% verse", "% solo");
        let problems = instrumentalize(&text).expect_err("solo");
        assert_eq!((problems[0].code, problems[0].line), (ProblemCode::Transform, Some(9)));
    }

    #[test]
    fn spelling_prefers_the_signature_then_sharps_or_flats() {
        let c = Key::parse("C").expect("C");
        let f = Key::parse("F").expect("F");
        assert_eq!(spelling(61, c, &mut [None; 7]), "^C");
        assert_eq!(spelling(70, f, &mut [None; 7]), "B");
        assert_eq!(spelling(70, c, &mut [None; 7]), "^A");
        assert_eq!(spelling(59, c, &mut [None; 7]), "B,");
        assert_eq!(spelling(84, c, &mut [None; 7]), "c'");
    }
}
