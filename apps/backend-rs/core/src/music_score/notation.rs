//! The dialect's vocabulary: its unit of time, the keys, meters and chord
//! symbols it allows, its tokens, and how the helper splits lines and tests
//! for spaces (Python's `splitlines` and `isspace`, so that a line or a bar
//! is the same line or bar here as there).

/// A time or a length: 1/1024 of a whole note (1/256 of a quarter note).
/// `L:` is at most 1/1024 and a meter's denominator at most 1024, so every
/// time the dialect can write is a whole number of these.
pub(super) type Ticks = i64;
pub(super) const TICKS_PER_QUARTER: Ticks = 256;
pub(super) const TICKS_PER_WHOLE: Ticks = 1024;

/// The note-length multipliers the dialect writes (`C`, `C2`, … `C48`);
/// other lengths are tied pieces of these.
pub(super) const DURATIONS: [u64; 11] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48];

/// The chord qualities a quoted symbol may have, after its root.
const QUALITIES: [&str; 15] = [
    "", "m", "dim", "aug", "7", "maj7", "m7", "dim7", "m7b5", "sus4", "sus2", "6", "m6", "7sus4", "m(maj7)",
];

/// The seven letters in the order the key signatures and the spelling use,
/// with their semitones above C.
pub(super) const LETTERS: [u8; 7] = *b"CDEFGAB";
pub(super) const NATURAL: [i64; 7] = [0, 2, 4, 5, 7, 9, 11];

const MAJOR_KEYS: [&str; 15] = ["Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#"];
const MINOR_KEYS: [&str; 15] = [
    "Abm", "Ebm", "Bbm", "Fm", "Cm", "Gm", "Dm", "Am", "Em", "Bm", "F#m", "C#m", "G#m", "D#m", "A#m",
];

pub(super) fn letter_index(letter: u8) -> Option<usize> {
    LETTERS.iter().position(|&l| l == letter)
}

/// A standard major or minor key (`K:D`, `K:F#m`); modes are not in the
/// dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Key {
    pub name: &'static str,
    /// Sharps (positive) or flats (negative) in the signature.
    pub fifths: i8,
    pub minor: bool,
}

impl Key {
    pub fn parse(text: &str) -> Option<Key> {
        for (keys, minor) in [(&MAJOR_KEYS, false), (&MINOR_KEYS, true)] {
            if let Some(index) = keys.iter().position(|&k| k == text) {
                return Some(Key { name: keys[index], fifths: index as i8 - 7, minor });
            }
        }
        None
    }

    /// The key with this many sharps (positive) or flats (negative), as a
    /// key signature in a MusicXML or MIDI file gives it.
    pub fn from_fifths(fifths: i8, minor: bool) -> Option<Key> {
        let index = usize::try_from(i16::from(fifths) + 7).ok()?;
        let keys = if minor { &MINOR_KEYS } else { &MAJOR_KEYS };
        keys.get(index).map(|&name| Key { name, fifths, minor })
    }

    /// The signature's alteration of a letter (index into [`LETTERS`]).
    pub fn signature(self, letter: usize) -> i64 {
        let count = self.fifths.unsigned_abs() as usize;
        if self.fifths > 0 && b"FCGDAEB"[..count].contains(&LETTERS[letter]) {
            1
        } else if self.fifths < 0 && b"BEADGCF"[..count].contains(&LETTERS[letter]) {
            -1
        } else {
            0
        }
    }
}

/// An explicit fractional meter (`4/4`, `6/8`, `7/8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Meter {
    pub beats: u32,
    pub unit: u32,
}

impl Meter {
    pub fn parse(text: &str) -> Result<Meter, String> {
        let unsupported = || format!("unsupported meter {text:?}; write an explicit fraction");
        let (beats, unit) = text.split_once('/').ok_or_else(unsupported)?;
        let beats = positive_integer(beats).ok_or_else(unsupported)?;
        let unit = positive_integer(unit).ok_or_else(unsupported)?;
        if unit > 1024 || !unit.is_power_of_two() {
            return Err(format!("unsupported meter denominator {unit}"));
        }
        Ok(Meter { beats, unit })
    }

    pub fn ticks(self) -> Ticks {
        TICKS_PER_WHOLE * Ticks::from(self.beats) / Ticks::from(self.unit)
    }
}

impl std::fmt::Display for Meter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.beats, self.unit)
    }
}

/// `[1-9][0-9]*` as a number. Larger than `u32` is refused: the helper
/// takes any size, but no score has a meter or a tempo of four billion.
pub(super) fn positive_integer(text: &str) -> Option<u32> {
    if text.is_empty() || text.starts_with('0') || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A quoted chord symbol taken apart: root, quality and slash bass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ChordSymbol<'a> {
    pub root: PitchName,
    pub quality: &'a str,
    pub bass: Option<PitchName>,
}

/// A note name in a chord symbol: a letter and its alteration (`Bb` is B, -1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PitchName {
    pub letter: u8,
    pub alter: i8,
}

/// The helper's `CHORD` pattern: `[A-G](bb|##|b|#)?` + a quality +
/// optional `/` and a bass note name, matched whole.
pub(super) fn parse_chord(text: &str) -> Option<ChordSymbol<'static>> {
    let (root, rest) = pitch_name(text)?;
    for quality in QUALITIES {
        let Some(after) = rest.strip_prefix(quality) else { continue };
        if after.is_empty() {
            return Some(ChordSymbol { root, quality, bass: None });
        }
        if let Some(bass) = after.strip_prefix('/') {
            if let Some((bass, "")) = pitch_name(bass) {
                return Some(ChordSymbol { root, quality, bass: Some(bass) });
            }
        }
    }
    None
}

/// A letter and its accidental at the start of `text`. Taking the longest
/// accidental is what the pattern's backtracking would settle on: no quality
/// begins with `b` or `#`.
fn pitch_name(text: &str) -> Option<(PitchName, &str)> {
    let letter = *text.as_bytes().first()?;
    if !(b'A'..=b'G').contains(&letter) {
        return None;
    }
    let rest = &text[1..];
    for (accidental, alter) in [("bb", -2), ("##", 2), ("b", -1), ("#", 1)] {
        if let Some(after) = rest.strip_prefix(accidental) {
            return Some((PitchName { letter, alter }, after));
        }
    }
    Some((PitchName { letter, alter: 0 }, rest))
}

/// The spans of Python's `str.splitlines()`: (start, end of the content,
/// start of the next line). The helper splits on its separators, not only
/// on `\n`, so a line number here is a line number there.
pub(super) fn line_spans(text: &str) -> Vec<(usize, usize, usize)> {
    let mut spans = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = match c {
            '\r' if matches!(chars.peek(), Some((_, '\n'))) => {
                chars.next();
                at + 2
            }
            '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                at + c.len_utf8()
            }
            _ => continue,
        };
        spans.push((start, at, next));
        start = next;
    }
    if start < text.len() {
        spans.push((start, text.len(), text.len()));
    }
    spans
}

/// Python's `str.isspace()` for one character: Unicode white space, and the
/// information separators that are not line breaks (`\x1f`).
pub(super) fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\x1f'
}

/// One token of a bar, as the helper's `TOKEN` pattern reads it.
pub(super) enum Token<'a> {
    Chord(&'a str),
    Key(&'a str),
    Note {
        accidental: Option<&'a str>,
        /// `A`–`G`, `a`–`g` or `z` (a rest).
        letter: u8,
        octave: &'a str,
        duration: &'a str,
        tie: bool,
    },
}

/// The token at the start of `text` and its length in bytes, or `None`
/// where the helper's pattern does not match.
pub(super) fn match_token(text: &str) -> Option<(Token<'_>, usize)> {
    if let Some(rest) = text.strip_prefix('"') {
        if let Some(end) = rest.find(['"', '\n']) {
            if rest.as_bytes()[end] == b'"' {
                return Some((Token::Chord(&rest[..end]), end + 2));
            }
        }
    }
    if let Some(rest) = text.strip_prefix("[K:") {
        if let Some(end) = rest.find([']', '\n']) {
            if end > 0 && rest.as_bytes()[end] == b']' {
                return Some((Token::Key(&rest[..end]), end + 4));
            }
        }
    }
    let bytes = text.as_bytes();
    // `^^` and `__` before `^` and `_`, as the pattern's alternation tries
    // them; a doubled sign without a letter after it matches nothing either way.
    let accidental = ["^^", "__", "^", "_", "="].into_iter().find(|sign| text.starts_with(sign));
    let mut at = accidental.map_or(0, str::len);
    let letter = *bytes.get(at)?;
    if !matches!(letter, b'A'..=b'G' | b'a'..=b'g' | b'z') {
        return None;
    }
    at += 1;
    let octave_start = at;
    while matches!(bytes.get(at), Some(b',' | b'\'')) {
        at += 1;
    }
    let duration_start = at;
    while bytes.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    let tie = bytes.get(at) == Some(&b'-');
    let end = at + usize::from(tie);
    let token = Token::Note {
        accidental,
        letter,
        octave: &text[octave_start..duration_start],
        duration: &text[duration_start..at],
        tie,
    };
    Some((token, end))
}

/// A length written as a fraction of a quarter note, as the helper prints
/// it (`3/2`, `4`).
pub(super) fn quarters(ticks: Ticks) -> String {
    let divisor = gcd(ticks.unsigned_abs(), TICKS_PER_QUARTER as u64) as Ticks;
    let (numerator, denominator) = (ticks / divisor, TICKS_PER_QUARTER / divisor);
    if denominator == 1 {
        numerator.to_string()
    } else {
        format!("{numerator}/{denominator}")
    }
}

pub(super) fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_chord_vocabulary_is_accepted() {
        for symbol in ["C", "Dbaug", "F#m7/C#", "Gm6/Bb", "A7/E", "Ebbdim7", "B##m7b5", "Csus4", "D7sus4", "Em(maj7)"] {
            assert!(parse_chord(symbol).is_some(), "{symbol}");
        }
        let chord = parse_chord("F#m7/C#").expect("chord");
        assert_eq!(chord.root, PitchName { letter: b'F', alter: 1 });
        assert_eq!(chord.quality, "m7");
        assert_eq!(chord.bass, Some(PitchName { letter: b'C', alter: 1 }));
        for symbol in ["C:maj", "Cmaj9", "A7alt", "H", "c", "C/5", "Cm7 ", ""] {
            assert!(parse_chord(symbol).is_none(), "{symbol}");
        }
    }

    #[test]
    fn keys_carry_their_signatures() {
        let d = Key::parse("D").expect("D");
        assert_eq!((d.fifths, d.minor), (2, false));
        assert_eq!((0..7).map(|i| d.signature(i)).collect::<Vec<_>>(), vec![1, 0, 0, 1, 0, 0, 0]);
        let c_minor = Key::parse("Cm").expect("Cm");
        assert_eq!((c_minor.fifths, c_minor.minor), (-3, true));
        assert_eq!((0..7).map(|i| c_minor.signature(i)).collect::<Vec<_>>(), vec![0, 0, -1, 0, 0, -1, -1]);
        for name in ["Dmix", "C ", "c", "Amin", "Gbm"] {
            assert!(Key::parse(name).is_none(), "{name}");
        }
        assert_eq!(Key::from_fifths(2, false), Some(d));
        assert_eq!(Key::from_fifths(-3, true), Some(c_minor));
        assert_eq!(Key::from_fifths(7, true).map(|k| k.name), Some("A#m"));
        assert_eq!(Key::from_fifths(-8, false), None);
        assert_eq!(Key::from_fifths(i8::MIN, false), None);
    }

    #[test]
    fn meters_are_explicit_fractions_over_powers_of_two() {
        assert_eq!(Meter::parse("7/8").map(Meter::ticks), Ok(7 * 128));
        for text in ["C", "4/3", "0/4", "4/04", " 4/4", "4/2048"] {
            assert!(Meter::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn tokens_are_matched_as_the_helpers_pattern_matches_them() {
        let Some((Token::Note { accidental, letter, octave, duration, tie }, used)) = match_token("^^c,,012-D") else {
            panic!("note");
        };
        assert_eq!((accidental, letter, octave, duration, tie, used), (Some("^^"), b'c', ",,", "012", true, 9));
        assert!(matches!(match_token("\"Am7\"C"), Some((Token::Chord("Am7"), 5))));
        assert!(matches!(match_token("[K:Bb]C"), Some((Token::Key("Bb"), 6))));
        for text in ["^^", "\"open", "[K:]", "[CEG]", "Z", "(3", "H"] {
            assert!(match_token(text).is_none(), "{text}");
        }
    }

    #[test]
    fn lines_split_where_python_splits_them() {
        let text = "a\r\nb\rc\u{2028}d\n\ne";
        let lines: Vec<_> = line_spans(text).iter().map(|&(s, e, _)| &text[s..e]).collect();
        assert_eq!(lines, vec!["a", "b", "c", "d", "", "e"]);
        assert!(line_spans("").is_empty());
        assert_eq!(line_spans("x\n").len(), 1);
    }

    #[test]
    fn lengths_print_as_quarter_note_fractions() {
        assert_eq!(quarters(0), "0");
        assert_eq!(quarters(1024), "4");
        assert_eq!(quarters(384), "3/2");
        assert_eq!(quarters(1), "1/256");
    }
}
