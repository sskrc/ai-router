//! What an edit changed between two scores: per voice, the sounding notes
//! (after merging ties) bar by bar, the harmony, and the header's tempo,
//! key and meter.
//!
//! The helper's `compare` says only whether the notes and the bar grid are
//! identical; that is [`VoiceChanges::same`] here. The rest says where: the
//! bars of each voice are aligned (a longest common subsequence, so a
//! section added or removed does not make every later bar "changed"), and
//! each run of unmatched bars is counted note by note.

use super::count;
use super::notation::Ticks;
use super::parse::{Score, Track};
use serde::Serialize;
use std::ops::Range;

/// Past this many cells the bars are paired by position instead of aligned:
/// a thousand bars on each side, five times a six-minute song.
const ALIGN_MAX_CELLS: usize = 1_000_000;

/// The difference between a score and its edit.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreComparison"))]
pub struct Comparison {
    pub vocal: VoiceChanges,
    pub ins: VoiceChanges,
    /// The chord symbols (written in `Vocal`).
    pub chords: ChordChanges,
    /// Each pair is (before, after).
    pub tempo: (u32, u32),
    pub key: (String, String),
    pub meter: (String, String),
    pub bars: (u32, u32),
    /// The section names in order.
    pub sections: (Vec<String>, Vec<String>),
}

impl Comparison {
    /// Both voices keep every sounding note and the bar grid.
    pub fn same_melody(&self) -> bool {
        self.vocal.same && self.ins.same
    }
}

/// How one voice's melody changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreVoiceChanges"))]
pub struct VoiceChanges {
    /// The same sounding notes (pitch, onset, length) on the same bar grid:
    /// what the helper's `compare` calls a match.
    pub same: bool,
    /// Within the changed bars, notes are paired in order: a pair whose
    /// pitch differs is a pitch change, one whose onset or length differs a
    /// rhythm change (a pair can be both).
    pub pitch_changes: u32,
    pub rhythm_changes: u32,
    /// Notes left unpaired in the changed bars.
    pub added_notes: u32,
    pub removed_notes: u32,
    /// Bars of the edit that differ, as inclusive ranges from 1.
    pub changed_bars: Vec<(u32, u32)>,
    /// Bars of the source the edit dropped with nothing in their place.
    pub removed_bars: Vec<(u32, u32)>,
}

/// How the harmony changed: the chord in force at each time, a symbol that
/// only restates the chord already in force counting as none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(rename = "ScoreChordChanges"))]
pub struct ChordChanges {
    pub same: bool,
    /// Chord changes that differ in symbol or time, added or removed.
    pub changed: u32,
    pub changed_bars: Vec<(u32, u32)>,
    pub removed_bars: Vec<(u32, u32)>,
}

/// Compares an edited score with its source.
pub fn compare(before: &Score, after: &Score) -> Comparison {
    Comparison {
        vocal: voice_changes(&before.vocal, &after.vocal),
        ins: voice_changes(&before.ins, &after.ins),
        chords: chord_changes(&before.vocal, &after.vocal),
        tempo: (before.bpm, after.bpm),
        key: (before.key.name.to_string(), after.key.name.to_string()),
        meter: (before.meter.to_string(), after.meter.to_string()),
        bars: (count(before.vocal.bars.len()), count(after.vocal.bars.len())),
        sections: (before.section_names(), after.section_names()),
    }
}

/// A note within a run of bars: onset from the run's start, pitch, length.
type Relative = (Ticks, u8, Ticks);

/// One bar's melody: its length and its notes from the bar's start.
#[derive(PartialEq)]
struct BarNotes {
    length: Ticks,
    notes: Vec<Relative>,
}

fn bar_notes(track: &Track) -> Vec<BarNotes> {
    let mut bars: Vec<BarNotes> =
        track.bars.iter().map(|bar| BarNotes { length: bar.length, notes: Vec::new() }).collect();
    for note in &track.notes {
        let index = track.bar_at(note.onset);
        if let (Some(bar), Some(start)) = (bars.get_mut(index), track.bars.get(index).map(|b| b.start)) {
            bar.notes.push((note.onset - start, note.pitch, note.duration));
        }
    }
    bars
}

/// The notes of a run of bars, from the run's start.
fn run_notes(bars: &[BarNotes], run: Range<usize>) -> Vec<Relative> {
    let mut offset = 0;
    let mut notes = Vec::new();
    for bar in &bars[run] {
        notes.extend(bar.notes.iter().map(|&(onset, pitch, length)| (offset + onset, pitch, length)));
        offset += bar.length;
    }
    notes
}

fn voice_changes(before: &Track, after: &Track) -> VoiceChanges {
    let mut changes = VoiceChanges {
        same: before.bars == after.bars && before.events() == after.events(),
        ..VoiceChanges::default()
    };
    let (a, b) = (bar_notes(before), bar_notes(after));
    for hunk in align(&a, &b) {
        let (old, new) = (run_notes(&a, hunk.before.clone()), run_notes(&b, hunk.after.clone()));
        for (x, y) in old.iter().zip(&new) {
            changes.pitch_changes += u32::from(x.1 != y.1);
            changes.rhythm_changes += u32::from(x.0 != y.0 || x.2 != y.2);
        }
        changes.added_notes += count(new.len().saturating_sub(old.len()));
        changes.removed_notes += count(old.len().saturating_sub(new.len()));
        hunk.record(&mut changes.changed_bars, &mut changes.removed_bars);
    }
    changes
}

/// One bar's harmony: the chord changes in it, from the bar's start.
fn chord_bars(track: &Track) -> Vec<Vec<(Ticks, &str)>> {
    let mut bars = vec![Vec::new(); track.bars.len()];
    for (at, symbol) in track.harmony() {
        let index = track.bar_at(at);
        if let (Some(bar), Some(start)) = (bars.get_mut(index), track.bars.get(index).map(|b| b.start)) {
            bar.push((at - start, symbol));
        }
    }
    bars
}

fn chord_changes(before: &Track, after: &Track) -> ChordChanges {
    let mut changes = ChordChanges { same: before.harmony() == after.harmony(), ..ChordChanges::default() };
    let (a, b) = (chord_bars(before), chord_bars(after));
    for hunk in align(&a, &b) {
        let (old, new) = (run_chords(&a, hunk.before.clone(), before), run_chords(&b, hunk.after.clone(), after));
        let differing = old.iter().zip(&new).filter(|(x, y)| x != y).count();
        changes.changed += count(differing + old.len().abs_diff(new.len()));
        hunk.record(&mut changes.changed_bars, &mut changes.removed_bars);
    }
    changes
}

/// The chord changes of a run of bars, from the run's start.
fn run_chords<'a>(bars: &[Vec<(Ticks, &'a str)>], run: Range<usize>, track: &Track) -> Vec<(Ticks, &'a str)> {
    let origin = track.bars.get(run.start).map_or(0, |bar| bar.start);
    let mut list = Vec::new();
    for (bar, chords) in track.bars[run.clone()].iter().zip(&bars[run]) {
        list.extend(chords.iter().map(|&(at, symbol)| (bar.start - origin + at, symbol)));
    }
    list
}

/// A run of bars that differ: these bars of the source against these of
/// the edit (either may be empty).
struct Hunk {
    before: Range<usize>,
    after: Range<usize>,
}

impl Hunk {
    /// Notes the run as changed bars of the edit, or as removed bars of the
    /// source when the edit has nothing in their place.
    fn record(&self, changed: &mut Vec<(u32, u32)>, removed: &mut Vec<(u32, u32)>) {
        let range = |run: &Range<usize>| (count(run.start + 1), count(run.end));
        if self.after.is_empty() {
            removed.push(range(&self.before));
        } else {
            changed.push(range(&self.after));
        }
    }
}

/// The runs of `a` and `b` outside their longest common subsequence.
fn align<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Hunk> {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let matches = if (a.len() + 1).saturating_mul(b.len() + 1) <= ALIGN_MAX_CELLS {
        common_subsequence(a, b)
    } else {
        (0..a.len().min(b.len())).filter(|&i| a[i] == b[i]).map(|i| (i, i)).collect()
    };
    let mut hunks = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (x, y) in matches.into_iter().chain(std::iter::once((a.len(), b.len()))) {
        if x > i || y > j {
            hunks.push(Hunk { before: prefix + i..prefix + x, after: prefix + j..prefix + y });
        }
        (i, j) = (x + 1, y + 1);
    }
    hunks
}

/// The index pairs of a longest common subsequence.
fn common_subsequence<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let width = b.len() + 1;
    // lengths[i * width + j]: the longest common subsequence of a[i..] and b[j..].
    let mut lengths = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lengths[i * width + j] = if a[i] == b[j] {
                lengths[(i + 1) * width + j + 1] + 1
            } else {
                lengths[(i + 1) * width + j].max(lengths[i * width + j + 1])
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            pairs.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if lengths[(i + 1) * width + j] >= lengths[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{MELODY, SCORE, SCORE_JAZZ};
    use super::super::parse;
    use super::*;

    fn score(text: &str) -> Score {
        parse(text).expect("score")
    }

    #[test]
    fn a_reharmonization_keeps_the_melody_and_changes_every_chord() {
        let comparison = compare(&score(SCORE), &score(SCORE_JAZZ));
        assert!(comparison.same_melody());
        assert_eq!(comparison.vocal, VoiceChanges { same: true, ..VoiceChanges::default() });
        assert!(!comparison.chords.same);
        assert_eq!(comparison.chords.changed, 8);
        assert_eq!(comparison.chords.changed_bars, vec![(1, 8)]);
        assert_eq!(comparison.tempo, (88, 88));
        assert_eq!(comparison.key, ("C".to_string(), "C".to_string()));
        assert_eq!(comparison.bars, (8, 8));
        assert_eq!(comparison.sections.0, vec!["verse", "chorus"]);
    }

    #[test]
    fn removing_the_chords_is_the_same_melody_without_harmony() {
        let comparison = compare(&score(SCORE), &score(MELODY));
        assert!(comparison.same_melody());
        assert_eq!(comparison.chords.changed, 8);
        assert_eq!(comparison.chords.changed_bars, vec![(1, 8)]);
        assert!(compare(&score(SCORE), &score(SCORE)).chords.same);
    }

    #[test]
    fn a_melody_edit_reports_its_pitch_and_rhythm_changes_by_bar() {
        // Bar 2's first note D → F; bar 7's A2c2 → A3c1.
        let edited = SCORE.replace("\"G\"D2E2G2E2D2C2D4", "\"G\"F2E2G2E2D2C2D4").replace("\"G\"A2c2", "\"G\"A3c1");
        let comparison = compare(&score(SCORE), &score(&edited));
        let vocal = &comparison.vocal;
        assert!(!vocal.same);
        assert_eq!((vocal.pitch_changes, vocal.rhythm_changes), (1, 2));
        assert_eq!((vocal.added_notes, vocal.removed_notes), (0, 0));
        assert_eq!(vocal.changed_bars, vec![(2, 2), (7, 7)]);
        assert!(comparison.ins.same);
        assert!(comparison.chords.same);
    }

    #[test]
    fn a_removed_section_is_reported_as_removed_bars() {
        let end = SCORE.find("% chorus").expect("chorus");
        let comparison = compare(&score(SCORE), &score(&SCORE[..end]));
        assert_eq!(comparison.vocal.removed_bars, vec![(5, 8)]);
        assert_eq!(comparison.vocal.removed_notes, 28);
        assert!(comparison.vocal.changed_bars.is_empty());
        assert_eq!(comparison.bars, (8, 4));
        assert_eq!(comparison.sections.1, vec!["verse"]);
    }

    #[test]
    fn a_tempo_change_alone_keeps_the_melody() {
        let comparison = compare(&score(SCORE), &score(&SCORE.replace("Q:1/4=88", "Q:1/4=76")));
        assert!(comparison.same_melody());
        assert!(comparison.chords.same);
        assert_eq!(comparison.tempo, (88, 76));
    }

    #[test]
    fn alignment_finds_inserted_and_replaced_runs() {
        let hunks = align(&[1, 2, 3, 4], &[1, 9, 2, 3, 5]);
        let runs: Vec<_> = hunks.iter().map(|h| (h.before.clone(), h.after.clone())).collect();
        assert_eq!(runs, vec![(1..1, 1..2), (3..4, 4..5)]);
        assert!(align(&[1, 2], &[1, 2]).is_empty());
    }
}
