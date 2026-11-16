//! The one change AI-Router makes to a score it is given: for an
//! instrumental — a song asked for with no lyrics — the melody of the
//! score's `Vocal` voice is moved to its `Ins` voice, as the music-gen
//! protocol has it (docs/ai-service-protocols.md): the engine is told to
//! make an instrumental, and a score whose `Vocal` still carries the
//! melody would be planned from as a sung piece. The move follows YuE2's
//! own instrumental editing: `Vocal` keeps its rests and its chord
//! symbols, and where the two voices sound at once the sung melody wins.
//!
//! The dialect is plain (docs/backends/music-gen.md): two monophonic
//! voices of notes, rests, chord symbols and bar lines. A score that
//! does not read in those shapes — a token this module does not know, a
//! voice it cannot pair — is returned unchanged: the move is a courtesy
//! the router offers, never a corruption of the caller's score.

/// `score` with its sung melody moved to its instrument voice, for an
/// instrumental; a score that does not read in the dialect's plain
/// shapes, or has no sung melody to move, comes back unchanged.
pub fn instrumental(score: &str) -> String {
    transform(score).unwrap_or_else(|| score.to_string())
}

// ---------------------------------------------------------------- arithmetic

/// A length in unit notes (the score's `L:`), kept exact: broken rhythms
/// (`>` and `<`) and dotted lengths make thirds and halves of halves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ratio {
    num: i64,
    den: i64,
}

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

impl Ratio {
    fn new(num: i64, den: i64) -> Self {
        let cut = gcd(num, den);
        Self {
            num: num / cut,
            den: den / cut,
        }
    }

    fn zero() -> Self {
        Self { num: 0, den: 1 }
    }

    fn one() -> Self {
        Self { num: 1, den: 1 }
    }
}

impl std::ops::Add for Ratio {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(
            self.num * other.den + other.num * self.den,
            self.den * other.den,
        )
    }
}

impl std::ops::Sub for Ratio {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(
            self.num * other.den - other.num * self.den,
            self.den * other.den,
        )
    }
}

impl std::ops::Mul for Ratio {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self::new(self.num * other.num, self.den * other.den)
    }
}

impl Ord for Ratio {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.num * other.den).cmp(&(other.num * self.den))
    }
}

impl PartialOrd for Ratio {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

// ------------------------------------------------------------------- reading

#[derive(Debug, Clone)]
enum Sound {
    Note { pitch: String, tie: bool },
    Rest { letter: char },
}

#[derive(Debug, Clone)]
struct Event {
    start: Ratio,
    dur: Ratio,
    sound: Sound,
}

/// One voice read: its events in order, its chord symbols and bar lines
/// by the time they stand at, and its whole length.
struct Parsed {
    events: Vec<Event>,
    chords: Vec<(Ratio, String)>,
    bars: Vec<(Ratio, String)>,
    total: Ratio,
}

enum Item {
    Chord(String),
    Bar(String),
    Note {
        pitch: String,
        dur: Ratio,
        tie: bool,
    },
    Rest {
        dur: Ratio,
        letter: char,
    },
    Broken {
        greater: bool,
    },
}

/// The length written after a note or a rest: `2`, `/`, `/2`, `3/2`, or
/// nothing (one unit). A length of nothing at all is not one: a bare
/// number is no token of the dialect.
fn written_length(chars: &[char], at: &mut usize) -> Option<Ratio> {
    let digits = |chars: &[char], at: &mut usize| {
        let mut text = String::new();
        while *at < chars.len() && chars[*at].is_ascii_digit() {
            text.push(chars[*at]);
            *at += 1;
        }
        text
    };
    let num = digits(chars, at);
    if *at < chars.len() && chars[*at] == '/' {
        *at += 1;
        let den = digits(chars, at);
        let num: i64 = if num.is_empty() { 1 } else { num.parse().ok()? };
        let den: i64 = if den.is_empty() { 2 } else { den.parse().ok()? };
        if num <= 0 || den <= 0 {
            return None;
        }
        return Some(Ratio::new(num, den));
    }
    if num.is_empty() {
        return Some(Ratio::one());
    }
    let num: i64 = num.parse().ok()?;
    if num <= 0 {
        return None;
    }
    Some(Ratio::new(num, 1))
}

/// The tokens of one voice's music, or nothing when a shape is not the
/// dialect's: tuplets, grace notes, slurs, decorations and chords are
/// none of them, so a voice using one is left as it stands.
fn tokenize(body: &str) -> Option<Vec<Item>> {
    let chars: Vec<char> = body.chars().collect();
    let mut items = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        match c {
            _ if c.is_whitespace() => at += 1,
            '"' => {
                let start = at;
                at += 1;
                while at < chars.len() && chars[at] != '"' {
                    at += 1;
                }
                if at >= chars.len() {
                    return None;
                }
                at += 1;
                items.push(Item::Chord(chars[start..at].iter().collect()));
            }
            '|' => {
                let mut text = "|".to_string();
                at += 1;
                if at < chars.len() && matches!(chars[at], ']' | ':' | '|') {
                    text.push(chars[at]);
                    at += 1;
                }
                items.push(Item::Bar(text));
            }
            ':' if chars.get(at + 1) == Some(&'|') => {
                items.push(Item::Bar(":|".to_string()));
                at += 2;
            }
            '[' if chars.get(at + 1) == Some(&'|') => {
                items.push(Item::Bar("[|".to_string()));
                at += 2;
            }
            '>' => {
                items.push(Item::Broken { greater: true });
                at += 1;
            }
            '<' => {
                items.push(Item::Broken { greater: false });
                at += 1;
            }
            'z' | 'Z' | 'x' => {
                at += 1;
                let dur = written_length(&chars, &mut at)?;
                items.push(Item::Rest { dur, letter: c });
            }
            '^' | '_' | '=' | 'A'..='G' | 'a'..='g' => {
                let start = at;
                let mut marks = 0;
                while at < chars.len() && matches!(chars[at], '^' | '_' | '=') {
                    marks += 1;
                    at += 1;
                }
                if marks > 2 || at >= chars.len() || !matches!(chars[at], 'A'..='G' | 'a'..='g') {
                    return None;
                }
                at += 1;
                while at < chars.len() && matches!(chars[at], '\'' | ',') {
                    at += 1;
                }
                let pitch: String = chars[start..at].iter().collect();
                let dur = written_length(&chars, &mut at)?;
                let tie = at < chars.len() && chars[at] == '-';
                if tie {
                    at += 1;
                }
                items.push(Item::Note { pitch, dur, tie });
            }
            _ => return None,
        }
    }
    Some(items)
}

/// One voice's music read onto a timeline: chord symbols stand at the
/// next sound after them, a broken rhythm lengthens the sound before it
/// and shortens the one after it.
fn parse_voice(body: &str) -> Option<Parsed> {
    let mut parsed = Parsed {
        events: Vec::new(),
        chords: Vec::new(),
        bars: Vec::new(),
        total: Ratio::zero(),
    };
    let mut cursor = Ratio::zero();
    let mut next = Ratio::one();
    let mut waiting: Vec<String> = Vec::new();
    for item in tokenize(body)? {
        match item {
            Item::Chord(text) => waiting.push(text),
            Item::Bar(text) => parsed.bars.push((cursor, text)),
            Item::Broken { greater } => {
                let last = parsed.events.last_mut()?;
                if greater {
                    last.dur = last.dur * Ratio::new(3, 2);
                    next = Ratio::new(1, 2);
                } else {
                    last.dur = last.dur * Ratio::new(1, 2);
                    next = Ratio::new(3, 2);
                }
                cursor = last.start + last.dur;
            }
            Item::Note { pitch, dur, tie } => {
                let dur = dur * next;
                next = Ratio::one();
                for text in waiting.drain(..) {
                    parsed.chords.push((cursor, text));
                }
                parsed.events.push(Event {
                    start: cursor,
                    dur,
                    sound: Sound::Note { pitch, tie },
                });
                cursor = cursor + dur;
            }
            Item::Rest { dur, letter } => {
                let dur = dur * next;
                next = Ratio::one();
                for text in waiting.drain(..) {
                    parsed.chords.push((cursor, text));
                }
                parsed.events.push(Event {
                    start: cursor,
                    dur,
                    sound: Sound::Rest { letter },
                });
                cursor = cursor + dur;
            }
        }
    }
    for text in waiting {
        parsed.chords.push((cursor, text));
    }
    parsed.total = cursor;
    Some(parsed)
}

// -------------------------------------------------------------------- moving

/// The part of the span `of` outside the span `cut`, as none, one or two spans.
fn subtract(of: (Ratio, Ratio), cut: (Ratio, Ratio)) -> Vec<(Ratio, Ratio)> {
    let (start, stop) = of;
    let (cut_start, cut_stop) = cut;
    if cut_stop <= start || cut_start >= stop {
        return vec![of];
    }
    let mut out = Vec::new();
    if cut_start > start {
        out.push((start, cut_start));
    }
    if cut_stop < stop {
        out.push((cut_stop, stop));
    }
    out
}

/// `notes` in order with the gaps between them filled with rests of
/// `letter`, out to `total`: a whole voice, sounding or silent throughout.
fn fill(notes: Vec<Event>, total: Ratio, letter: char) -> Vec<Event> {
    let mut notes = notes;
    notes.sort_by(|a, b| a.start.cmp(&b.start));
    let mut out = Vec::new();
    let mut cursor = Ratio::zero();
    for note in notes {
        if note.start > cursor {
            out.push(Event {
                start: cursor,
                dur: note.start - cursor,
                sound: Sound::Rest { letter },
            });
        }
        if note.start + note.dur > cursor {
            cursor = note.start + note.dur;
            out.push(note);
        }
    }
    if cursor < total {
        out.push(Event {
            start: cursor,
            dur: total - cursor,
            sound: Sound::Rest { letter },
        });
    }
    out
}

/// A length as the dialect writes it: nothing for one unit, `/` for a half.
fn length_text(dur: Ratio) -> String {
    if dur == Ratio::one() {
        String::new()
    } else if dur.den == 1 {
        dur.num.to_string()
    } else if dur.num == 1 && dur.den == 2 {
        "/".to_string()
    } else {
        format!("{}/{}", dur.num, dur.den)
    }
}

fn event_text(event: &Event) -> String {
    match &event.sound {
        Sound::Note { pitch, tie } => {
            let mut text = pitch.clone();
            text.push_str(&length_text(event.dur));
            if *tie {
                text.push('-');
            }
            text
        }
        Sound::Rest { letter } => format!("{letter}{}", length_text(event.dur)),
    }
}

/// A voice written out: its chord symbols before the sound they stand at,
/// its bar lines after the sound they end, a line for each bar.
fn render(events: &[Event], chords: &[(Ratio, String)], bars: &[(Ratio, String)]) -> String {
    let mut before: Vec<Vec<&str>> = vec![Vec::new(); events.len()];
    let mut after: Vec<Vec<&str>> = vec![Vec::new(); events.len()];
    let mut trailing: Vec<&str> = Vec::new();
    for (at, text) in chords {
        match events
            .iter()
            .position(|event| event.start + event.dur > *at)
        {
            Some(index) => before[index].push(text),
            None => trailing.push(text),
        }
    }
    for (at, text) in bars {
        if *at == Ratio::zero() && !events.is_empty() {
            before[0].push(text);
            continue;
        }
        match events
            .iter()
            .position(|event| event.start + event.dur >= *at)
        {
            Some(index) => after[index].push(text),
            None => trailing.push(text),
        }
    }
    let mut out = String::new();
    for (index, event) in events.iter().enumerate() {
        for text in &before[index] {
            out.push_str(text);
        }
        out.push_str(&event_text(event));
        for text in &after[index] {
            out.push_str(text);
            out.push('\n');
        }
    }
    for text in trailing {
        out.push_str(text);
    }
    out.trim_end().to_string()
}

/// The two voices of one part of a song, rewritten: the sung voice as
/// rests (its chord symbols kept), the instrument voice as the sung
/// melody over its own notes. The instrument voice keeps its own bar
/// lines, or the sung voice's when it has none — a voice made for it
/// (an empty `ins`) has the sung voice's. Says whether anything was sung.
fn moved(vocal: &Parsed, ins: &Parsed) -> (String, String, bool) {
    let sung: Vec<&Event> = vocal
        .events
        .iter()
        .filter(|event| matches!(event.sound, Sound::Note { .. }))
        .collect();
    let rests: Vec<Event> = vocal
        .events
        .iter()
        .map(|event| match &event.sound {
            Sound::Note { .. } => Event {
                start: event.start,
                dur: event.dur,
                sound: Sound::Rest { letter: 'z' },
            },
            Sound::Rest { .. } => event.clone(),
        })
        .collect();
    let vocal_text = render(&fill(rests, vocal.total, 'z'), &vocal.chords, &vocal.bars);
    let mut notes: Vec<Event> = Vec::new();
    for event in &ins.events {
        if let Sound::Note { pitch, tie } = &event.sound {
            let stop = event.start + event.dur;
            let mut spans = vec![(event.start, stop)];
            for voice in &sung {
                spans = spans
                    .into_iter()
                    .flat_map(|span| subtract(span, (voice.start, voice.start + voice.dur)))
                    .collect();
            }
            for (start, end) in spans {
                notes.push(Event {
                    start,
                    dur: end - start,
                    sound: Sound::Note {
                        pitch: pitch.clone(),
                        tie: *tie && end == stop,
                    },
                });
            }
        }
    }
    for voice in &sung {
        if let Sound::Note { pitch, tie } = &voice.sound {
            notes.push(Event {
                start: voice.start,
                dur: voice.dur,
                sound: Sound::Note {
                    pitch: pitch.clone(),
                    tie: *tie,
                },
            });
        }
    }
    let bars: &[(Ratio, String)] = if ins.bars.is_empty() { &vocal.bars } else { &ins.bars };
    let ins_text = render(&fill(notes, vocal.total.max(ins.total), 'Z'), &ins.chords, bars);
    (vocal_text, ins_text, !sung.is_empty())
}

// ---------------------------------------------------------------- the score

/// One part of a song's body: a `V:` line and the music under it, with
/// the comment and blank lines around it kept where they stood.
#[derive(Clone)]
struct Section {
    /// `V` for the sung voice, `I` for the instrument voice.
    voice: char,
    line: String,
    leading: Vec<String>,
    music: String,
    trailing: Vec<String>,
}

/// The voice a body line opens, when it opens one: `V: Vocal` or `V: Ins`
/// (the header's own `V:` lines stand before the `K:` line and never
/// reach here).
fn section_voice(line: &str) -> Option<char> {
    let rest = line.trim_start().strip_prefix("V:")?.trim_start();
    match rest.split_whitespace().next()? {
        "Vocal" => Some('V'),
        "Ins" => Some('I'),
        _ => None,
    }
}

/// A music line without its trailing comment (a `%` inside a chord
/// symbol is not one).
fn music_text(line: &str) -> String {
    let mut quoted = false;
    for (index, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '%' if !quoted => return line[..index].trim_end().to_string(),
            _ => {}
        }
    }
    line.to_string()
}

fn transform(score: &str) -> Option<String> {
    let lines: Vec<&str> = score.lines().collect();
    let key = lines
        .iter()
        .position(|line| line.trim_start().starts_with("K:"))?;
    let mut sections: Vec<Section> = Vec::new();
    let mut preamble: Vec<String> = Vec::new();
    let mut current: Option<Section> = None;
    let mut waiting: Vec<String> = Vec::new();
    for line in &lines[key + 1..] {
        if let Some(voice) = section_voice(line) {
            match current.take() {
                Some(mut section) => {
                    section.trailing.append(&mut waiting);
                    sections.push(section);
                }
                None => preamble.append(&mut waiting),
            }
            current = Some(Section {
                voice,
                line: line.to_string(),
                leading: Vec::new(),
                music: String::new(),
                trailing: Vec::new(),
            });
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('%') {
            waiting.push(line.to_string());
            continue;
        }
        let section = current.as_mut()?;
        if section.music.is_empty() {
            section.leading.append(&mut waiting);
        } else {
            section.trailing.append(&mut waiting);
        }
        if !section.music.is_empty() {
            section.music.push('\n');
        }
        section.music.push_str(&music_text(line));
    }
    match current.take() {
        Some(mut section) => {
            section.trailing.append(&mut waiting);
            sections.push(section);
        }
        None => preamble.append(&mut waiting),
    }
    if !sections.iter().any(|section| section.voice == 'V') {
        return None;
    }
    let mut done: Vec<Section> = Vec::new();
    let mut moved_any = false;
    let mut index = 0;
    while index < sections.len() {
        let section = &sections[index];
        if section.voice != 'V' {
            done.push(section.clone());
            index += 1;
            continue;
        }
        let vocal = parse_voice(&section.music)?;
        let paired = sections.get(index + 1).filter(|next| next.voice == 'I');
        let (vocal_text, ins_text, did) = match paired {
            Some(ins) => moved(&vocal, &parse_voice(&ins.music)?),
            None => moved(
                &vocal,
                &Parsed {
                    events: Vec::new(),
                    chords: Vec::new(),
                    bars: Vec::new(),
                    total: Ratio::zero(),
                },
            ),
        };
        moved_any |= did;
        done.push(Section {
            music: vocal_text,
            ..section.clone()
        });
        match paired {
            Some(ins) => {
                done.push(Section {
                    music: ins_text,
                    ..ins.clone()
                });
                index += 2;
            }
            None => {
                done.push(Section {
                    voice: 'I',
                    line: "V: Ins".to_string(),
                    leading: Vec::new(),
                    music: ins_text,
                    trailing: Vec::new(),
                });
                index += 1;
            }
        }
    }
    if !moved_any {
        return None;
    }
    let mut out: Vec<String> = lines[..=key].iter().map(ToString::to_string).collect();
    out.append(&mut preamble);
    for section in &done {
        out.push(section.line.clone());
        out.extend(section.leading.iter().cloned());
        if !section.music.is_empty() {
            out.extend(section.music.lines().map(ToString::to_string));
        }
        out.extend(section.trailing.iter().cloned());
    }
    let mut text = out.join("\n");
    if score.ends_with('\n') {
        text.push('\n');
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALIGNED: &str = "\
X:1
T:
M:4/4
L:1/16
Q:1/4=96
V: Vocal clef=treble name=\"Vocal Melody\" snm=\"Vocal\"
V: Ins clef=treble name=\"Ins Melody\" snm=\"Inst.\"
K:C
% verse
V: Vocal
\"C\"C4E4G4E4|\"G\"D4F4G8|
V: Ins
E16|C16|
";

    #[test]
    fn the_sung_melody_moves_to_the_instrument_voice() {
        let expected = "\
X:1
T:
M:4/4
L:1/16
Q:1/4=96
V: Vocal clef=treble name=\"Vocal Melody\" snm=\"Vocal\"
V: Ins clef=treble name=\"Ins Melody\" snm=\"Inst.\"
K:C
% verse
V: Vocal
\"C\"z4z4z4z4|
\"G\"z4z4z8|
V: Ins
C4E4G4E4|
D4F4G8|
";
        assert_eq!(instrumental(ALIGNED), expected);
    }

    #[test]
    fn where_the_voices_sound_at_once_the_sung_melody_wins() {
        let score = "X:1\nK:C\nV: Vocal\nE8z8|\nV: Ins\nC16|\n";
        let out = instrumental(score);
        assert!(
            out.contains("E8C8|"),
            "the instrument keeps the part of its note the voice leaves: {out}"
        );
        assert!(out.contains("z8z8|"), "the voice is rests: {out}");
    }

    #[test]
    fn a_sung_voice_without_an_instrument_voice_gains_one() {
        let score = "X:1\nK:C\nV: Vocal\n\"C\"E8F8|\n";
        let out = instrumental(score);
        assert!(
            out.contains("V: Ins\nE8F8|"),
            "the melody under a new instrument voice: {out}"
        );
        assert!(
            out.contains("\"C\"z8z8|"),
            "the voice is rests, its chord kept: {out}"
        );
    }

    #[test]
    fn a_score_that_does_not_read_in_the_plain_shapes_is_unchanged() {
        for score in [
            "X:1\nK:C\nV: Vocal\n(3E2E2E2 z8|\nV: Ins\nZ16|\n", // a tuplet
            "X:1\nK:C\nV: Vocal\n{ge}E8 z8|\nV: Ins\nZ16|\n",   // grace notes
            "X:1\nK:C\nV: Vocal\n[CEG]8 z8|\nV: Ins\nZ16|\n",   // a chord
            "X:1\nK:C\nV: Vocal\nz8 Z8|\nV: Ins\nZ16|\n",       // nothing sung
            "X:1\nK:C\nV: Ins\nE16|\n",                         // no sung voice
        ] {
            assert_eq!(instrumental(score), score, "unchanged: {score}");
        }
    }
}
