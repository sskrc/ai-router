//! A score as MusicXML 4.0 (`score-partwise`), for the viewer's
//! OpenSheetMusicDisplay and its MIDI player: P1 is the vocal melody with
//! the chord symbols as `<harmony>`, P2 the instrumental melody.
//!
//! The notes are the sounding notes the reader resolved, not the tokens:
//! each is cut at the barlines, at chord changes inside it (so a chord
//! starts on a note) and at inline key changes, and each piece is written as
//! the longest note values that fit, joined by ties. A pitch keeps the
//! letter and octave it was written with, its `<alter>` the alteration in
//! force. A bar a voice rests through is a whole-measure rest.

use super::notation::{gcd, parse_chord, Key, PitchName, Ticks, TICKS_PER_QUARTER, TICKS_PER_WHOLE};
use super::parse::{Bar, Chord, Note, Score, Track};
use super::{title_case, Voice};

/// Note values, longest first: (length, `<type>`).
const VALUES: [(Ticks, &str); 12] = [
    (2048, "breve"),
    (1024, "whole"),
    (512, "half"),
    (256, "quarter"),
    (128, "eighth"),
    (64, "16th"),
    (32, "32nd"),
    (16, "64th"),
    (8, "128th"),
    (4, "256th"),
    (2, "512th"),
    (1, "1024th"),
];

/// What a measure holds, in order.
enum Event<'a> {
    Harmony(&'a str),
    KeyChange(Key),
    Note { note: Option<&'a Note>, length: Ticks, value: &'static str, dots: u8, tie_stop: bool, tie_start: bool },
    MeasureRest(Ticks),
}

/// A stretch of a bar: a piece of a note, or a rest.
#[derive(Clone, Copy)]
struct Segment<'a> {
    from: Ticks,
    to: Ticks,
    note: Option<&'a Note>,
    tie_stop: bool,
    tie_start: bool,
}

pub(super) fn write(score: &Score) -> String {
    let parts = [(Voice::Vocal, &score.vocal), (Voice::Ins, &score.ins)];
    let measures: Vec<Vec<Vec<Event>>> =
        parts.iter().map(|&(voice, track)| measures(track, voice == Voice::Vocal)).collect();
    // The divisions: the coarsest that writes `L:`'s unit, every bar and
    // every note value used (L:1/16 gives 4 to the quarter note).
    let unit = TICKS_PER_WHOLE / Ticks::from(score.unit_denominator.max(1));
    let mut grain = gcd(TICKS_PER_QUARTER as u64, unit as u64);
    for bar in &score.vocal.bars {
        grain = gcd(grain, bar.length as u64);
    }
    for event in measures.iter().flatten().flatten() {
        if let Event::Note { length, .. } | Event::MeasureRest(length) = event {
            grain = gcd(grain, *length as u64);
        }
    }
    let grain = grain.max(1) as Ticks;
    let divisions = TICKS_PER_QUARTER / grain;

    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \"http://www.musicxml.org/dtds/partwise.dtd\">\n\
         <score-partwise version=\"4.0\">\n<part-list>\n",
    );
    // Name, abbreviation (the header's snm), instrument, MIDI channel and
    // program (1-based: 54 Voice Oohs, 1 Acoustic Grand Piano).
    for (id, name, short, instrument, channel, program) in
        [("P1", "Vocal", "Vocal", "Vocal Melody", 1, 54), ("P2", "Ins", "Inst.", "Ins Melody", 2, 1)]
    {
        out.push_str(&format!(
            "<score-part id=\"{id}\"><part-name>{name}</part-name><part-abbreviation>{short}</part-abbreviation>\
             <score-instrument id=\"{id}-I1\"><instrument-name>{instrument}</instrument-name></score-instrument>\
             <midi-instrument id=\"{id}-I1\"><midi-channel>{channel}</midi-channel><midi-program>{program}</midi-program></midi-instrument>\
             </score-part>\n"
        ));
    }
    out.push_str("</part-list>\n");
    for (part, ((voice, track), measures)) in parts.iter().zip(&measures).enumerate() {
        out.push_str(&format!("<part id=\"P{}\">\n", part + 1));
        for (index, events) in measures.iter().enumerate() {
            out.push_str(&format!("<measure number=\"{}\">\n", index + 1));
            write_attributes(&mut out, track, index, divisions);
            if *voice == Voice::Vocal {
                if index == 0 {
                    out.push_str(&format!(
                        "<direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit>\
                         <per-minute>{bpm}</per-minute></metronome></direction-type><sound tempo=\"{bpm}\"/></direction>\n",
                        bpm = score.bpm
                    ));
                }
                let sections = &score.sections;
                let here = sections.partition_point(|s| s.first_bar < index);
                for section in sections[here..].iter().take_while(|s| s.first_bar == index) {
                    if let Some(name) = &section.name {
                        out.push_str(&format!(
                            "<direction placement=\"above\"><direction-type><rehearsal>{}</rehearsal></direction-type></direction>\n",
                            escape(&title_case(name))
                        ));
                    }
                }
            }
            for event in events {
                write_event(&mut out, event, grain);
            }
            out.push_str("</measure>\n");
        }
        out.push_str("</part>\n");
    }
    out.push_str("</score-partwise>\n");
    out
}

/// The attributes at a measure's start: all of them in the first, then the
/// key and the time where they change at the barline.
fn write_attributes(out: &mut String, track: &Track, index: usize, divisions: Ticks) {
    let bar = track.bars[index];
    // The key in force at the barline: in the first measure always, later
    // only where it was set at this barline.
    let upto = track.keys.partition_point(|(at, _)| *at <= bar.start);
    let at_start: Option<Key> =
        track.keys[..upto].last().filter(|(at, _)| index == 0 || *at == bar.start).map(|&(_, key)| key);
    let meter_changes = index == 0 || track.bars[index - 1].meter != bar.meter;
    if index > 0 && at_start.is_none() && !meter_changes {
        return;
    }
    out.push_str("<attributes>");
    if index == 0 {
        out.push_str(&format!("<divisions>{divisions}</divisions>"));
    }
    if let Some(key) = at_start {
        out.push_str(&key_xml(key));
    }
    if meter_changes {
        out.push_str(&format!(
            "<time><beats>{}</beats><beat-type>{}</beat-type></time>",
            bar.meter.beats, bar.meter.unit
        ));
    }
    if index == 0 {
        out.push_str("<clef><sign>G</sign><line>2</line></clef>");
    }
    out.push_str("</attributes>\n");
}

fn key_xml(key: Key) -> String {
    format!(
        "<key><fifths>{}</fifths><mode>{}</mode></key>",
        key.fifths,
        if key.minor { "minor" } else { "major" }
    )
}

/// Each bar of a voice as its events.
fn measures(track: &Track, with_chords: bool) -> Vec<Vec<Event<'_>>> {
    let mut first = 0;
    track
        .bars
        .iter()
        .map(|bar| {
            while first < track.notes.len() && track.notes[first].onset + track.notes[first].duration <= bar.start {
                first += 1;
            }
            let notes = track.notes[first..].iter().take_while(|note| note.onset < bar.end());
            let chords = if with_chords { within(&track.chords, bar, |c| c.at) } else { &[] };
            let keys = within(&track.keys, bar, |k| k.0);
            measure(bar, notes, chords, keys)
        })
        .collect()
}

/// The items of a time-ordered list that fall in a bar.
fn within<'a, T>(items: &'a [T], bar: &Bar, at: impl Fn(&T) -> Ticks) -> &'a [T] {
    let low = items.partition_point(|item| at(item) < bar.start);
    let high = items.partition_point(|item| at(item) < bar.end());
    &items[low..high]
}

fn measure<'a>(
    bar: &Bar,
    notes: impl Iterator<Item = &'a Note>,
    chords: &'a [Chord],
    keys: &[(Ticks, Key)],
) -> Vec<Event<'a>> {
    let (start, end) = (bar.start, bar.end());
    let mut segments = Vec::new();
    let mut cursor = start;
    for note in notes {
        let (from, to) = (note.onset.max(start), (note.onset + note.duration).min(end));
        if from > cursor {
            segments.push(Segment { from: cursor, to: from, note: None, tie_stop: false, tie_start: false });
        }
        segments.push(Segment {
            from,
            to,
            note: Some(note),
            tie_stop: note.onset < start,
            tie_start: note.onset + note.duration > end,
        });
        cursor = to;
    }
    if cursor < end {
        segments.push(Segment { from: cursor, to: end, note: None, tie_stop: false, tie_start: false });
    }
    // A chord or a key that changes inside the bar starts a new piece.
    let mut cuts: Vec<Ticks> =
        chords.iter().map(|c| c.at).chain(keys.iter().map(|k| k.0)).filter(|&at| at > start).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut events = Vec::new();
    if cuts.is_empty() && segments.iter().all(|s| s.note.is_none()) {
        events.extend(chords.iter().map(|c| Event::Harmony(&c.symbol)));
        events.push(Event::MeasureRest(bar.length));
        return events;
    }
    for segment in split(segments, &cuts) {
        if segment.from > start {
            events.extend(keys.iter().filter(|k| k.0 == segment.from).map(|k| Event::KeyChange(k.1)));
        }
        events.extend(chords.iter().filter(|c| c.at == segment.from).map(|c| Event::Harmony(&c.symbol)));
        let mut left = segment.to - segment.from;
        let mut first = true;
        while left > 0 {
            let (length, value, dots) = note_value(left);
            left -= length;
            events.push(Event::Note {
                note: segment.note,
                length,
                value,
                dots,
                tie_stop: segment.note.is_some() && (segment.tie_stop || !first),
                tie_start: segment.note.is_some() && (segment.tie_start || left > 0),
            });
            first = false;
        }
    }
    events
}

/// Cuts the segments at the given times; a note cut in two is tied.
fn split<'a>(segments: Vec<Segment<'a>>, cuts: &[Ticks]) -> Vec<Segment<'a>> {
    let mut out = Vec::with_capacity(segments.len() + cuts.len());
    for segment in segments {
        let mut piece = segment;
        for &at in cuts.iter().filter(|&&at| at > segment.from && at < segment.to) {
            out.push(Segment { to: at, tie_start: true, ..piece });
            piece = Segment { from: at, tie_stop: true, ..piece };
        }
        out.push(piece);
    }
    // Rests are cut too, but not tied.
    for segment in out.iter_mut().filter(|s| s.note.is_none()) {
        segment.tie_start = false;
        segment.tie_stop = false;
    }
    out
}

/// The longest note value (with up to two dots) that fits in `left`.
fn note_value(left: Ticks) -> (Ticks, &'static str, u8) {
    for (base, name) in VALUES {
        if base <= left {
            if base % 4 == 0 && base * 7 / 4 <= left {
                return (base * 7 / 4, name, 2);
            }
            if base % 2 == 0 && base * 3 / 2 <= left {
                return (base * 3 / 2, name, 1);
            }
            return (base, name, 0);
        }
    }
    (left, "1024th", 0)
}

fn write_event(out: &mut String, event: &Event, grain: Ticks) {
    match event {
        Event::Harmony(symbol) => out.push_str(&harmony_xml(symbol)),
        Event::KeyChange(key) => out.push_str(&format!("<attributes>{}</attributes>\n", key_xml(*key))),
        Event::MeasureRest(length) => out.push_str(&format!(
            "<note><rest measure=\"yes\"/><duration>{}</duration><voice>1</voice></note>\n",
            length / grain
        )),
        Event::Note { note, length, value, dots, tie_stop, tie_start } => {
            out.push_str("<note>");
            match note {
                Some(note) => {
                    out.push_str(&format!("<pitch><step>{}</step>", char::from(note.step)));
                    if note.alter != 0 {
                        out.push_str(&format!("<alter>{}</alter>", note.alter));
                    }
                    out.push_str(&format!("<octave>{}</octave></pitch>", note.octave));
                }
                None => out.push_str("<rest/>"),
            }
            out.push_str(&format!("<duration>{}</duration>", length / grain));
            if *tie_stop {
                out.push_str("<tie type=\"stop\"/>");
            }
            if *tie_start {
                out.push_str("<tie type=\"start\"/>");
            }
            out.push_str(&format!("<voice>1</voice><type>{value}</type>"));
            for _ in 0..*dots {
                out.push_str("<dot/>");
            }
            if *tie_stop || *tie_start {
                out.push_str("<notations>");
                if *tie_stop {
                    out.push_str("<tied type=\"stop\"/>");
                }
                if *tie_start {
                    out.push_str("<tied type=\"start\"/>");
                }
                out.push_str("</notations>");
            }
            out.push_str("</note>\n");
        }
    }
}

/// A chord symbol as `<harmony>`: the root, the MusicXML kind of its quality
/// (the symbol's own suffix kept as the kind's text) and a slash bass.
fn harmony_xml(symbol: &str) -> String {
    let Some(chord) = parse_chord(symbol) else {
        return String::new();
    };
    let (kind, added_seventh) = match chord.quality {
        "m" => ("minor", false),
        "dim" => ("diminished", false),
        "aug" => ("augmented", false),
        "7" => ("dominant", false),
        "maj7" => ("major-seventh", false),
        "m7" => ("minor-seventh", false),
        "dim7" => ("diminished-seventh", false),
        "m7b5" => ("half-diminished", false),
        "sus4" => ("suspended-fourth", false),
        "sus2" => ("suspended-second", false),
        "6" => ("major-sixth", false),
        "m6" => ("minor-sixth", false),
        // A suspended fourth with the minor seventh added.
        "7sus4" => ("suspended-fourth", true),
        "m(maj7)" => ("major-minor", false),
        _ => ("major", false),
    };
    let mut xml = format!("<harmony>{}", pitch_xml("root", chord.root));
    xml.push_str(&format!("<kind text=\"{}\">{kind}</kind>", escape(chord.quality)));
    if let Some(bass) = chord.bass {
        xml.push_str(&pitch_xml("bass", bass));
    }
    if added_seventh {
        xml.push_str(
            "<degree print-object=\"no\"><degree-value>7</degree-value><degree-alter>0</degree-alter>\
             <degree-type>add</degree-type></degree>",
        );
    }
    xml.push_str("</harmony>\n");
    xml
}

/// `<root>` or `<bass>` with its step and alter.
fn pitch_xml(element: &str, pitch: PitchName) -> String {
    let mut xml = format!("<{element}><{element}-step>{}</{element}-step>", char::from(pitch.letter));
    if pitch.alter != 0 {
        xml.push_str(&format!("<{element}-alter>{}</{element}-alter>", pitch.alter));
    }
    xml.push_str(&format!("</{element}>"));
    xml
}

/// Text for XML content or an attribute: the five special characters
/// escaped, and characters XML 1.0 cannot carry dropped.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c < ' ' || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{header, SCORE};
    use super::super::parse;
    use roxmltree::{Document, Node, ParsingOptions};

    fn document(xml: &str) -> Document<'_> {
        Document::parse_with_options(xml, ParsingOptions { allow_dtd: true, ..ParsingOptions::default() })
            .unwrap_or_else(|error| panic!("{error}\n{xml}"))
    }

    fn part<'a>(doc: &'a Document, id: &str) -> Node<'a, 'a> {
        doc.descendants().find(|n| n.has_tag_name("part") && n.attribute("id") == Some(id)).expect("part")
    }

    fn count(node: Node, tag: &str) -> usize {
        node.descendants().filter(|n| n.has_tag_name(tag)).count()
    }

    fn pitched_notes(node: Node) -> usize {
        node.descendants().filter(|n| n.has_tag_name("note") && n.children().any(|c| c.has_tag_name("pitch"))).count()
    }

    fn text_of<'a>(node: Node<'a, 'a>, tag: &str) -> Vec<&'a str> {
        node.descendants().filter(|n| n.has_tag_name(tag)).filter_map(|n| n.text()).collect()
    }

    fn attribute_of<'a>(node: Node<'a, 'a>, tag: &str, name: &str) -> Vec<&'a str> {
        node.descendants().filter(|n| n.has_tag_name(tag)).filter_map(|n| n.attribute(name)).collect()
    }

    #[test]
    fn the_example_score_is_well_formed_musicxml_with_every_note_and_chord() {
        let xml = parse(SCORE).expect("score").to_musicxml();
        let doc = document(&xml);
        assert_eq!(doc.root_element().tag_name().name(), "score-partwise");
        assert_eq!(doc.root_element().attribute("version"), Some("4.0"));
        let (vocal, ins) = (part(&doc, "P1"), part(&doc, "P2"));
        assert_eq!(count(vocal, "measure"), 8);
        assert_eq!(count(ins, "measure"), 8);
        assert_eq!(pitched_notes(vocal), 56);
        assert_eq!(count(vocal, "harmony"), 8);
        assert_eq!(count(ins, "harmony"), 0);
        assert_eq!(attribute_of(ins, "rest", "measure"), vec!["yes"; 8]);
        assert_eq!(text_of(vocal, "divisions"), vec!["4"]);
        assert_eq!(text_of(vocal, "per-minute"), vec!["88"]);
        assert_eq!(text_of(vocal, "rehearsal"), vec!["Verse", "Chorus"]);
        let kinds = ["major", "major", "minor", "major", "major", "major", "major", "major"];
        assert_eq!(text_of(vocal, "kind"), kinds);
        assert_eq!(text_of(doc.root_element(), "instrument-name"), vec!["Vocal Melody", "Ins Melody"]);
    }

    #[test]
    fn ties_accidentals_and_chord_changes_inside_a_note_are_written() {
        let text = format!(
            "{}% verse & more\nV: Vocal\n\"C\"E16-\"Am7\"E16|\"D7sus4\"^F8F8f8=F8|\"F#m7/C#\"B32-|B32|\nV: Ins\nZ4|\n",
            header("4/4", 32, 120, "C")
        );
        let xml = parse(&text).expect("score").to_musicxml();
        let doc = document(&xml);
        let vocal = part(&doc, "P1");
        // E half tied to E half, the chord change between them.
        assert_eq!(pitched_notes(vocal), 2 + 4 + 2);
        assert_eq!(count(vocal, "harmony"), 4);
        assert_eq!((count(vocal, "tie"), count(vocal, "tied")), (4, 4));
        // F# F# F#5 F: three sharps, the natural without an alter.
        assert_eq!(text_of(vocal, "alter"), vec!["1", "1", "1"]);
        assert_eq!(text_of(vocal, "rehearsal"), vec!["Verse & More"]);
        assert_eq!(text_of(vocal, "bass-step"), vec!["C"]);
        assert_eq!(attribute_of(vocal, "kind", "text"), vec!["", "m7", "7sus4", "m7"]);
        assert_eq!(count(vocal, "degree"), 1);
    }

    #[test]
    fn notes_longer_than_one_value_are_tied_pieces() {
        // 5 eighths then 3 eighths at L:1/8: a half tied to an eighth, then a
        // dotted quarter.
        let text = format!("{}V: Vocal\nC4-C1D3|\nV: Ins\nZ|\n", header("4/4", 8, 100, "Eb"));
        let xml = parse(&text).expect("score").to_musicxml();
        let doc = document(&xml);
        let vocal = part(&doc, "P1");
        assert_eq!(text_of(vocal, "type"), vec!["half", "eighth", "quarter"]);
        assert_eq!(count(vocal, "dot"), 1);
        assert_eq!(text_of(vocal, "divisions"), vec!["2"]);
        assert_eq!(text_of(vocal, "fifths"), vec!["-3"]);
    }

    #[test]
    fn a_meter_and_key_change_restate_the_attributes() {
        let text = format!(
            "{}V: Vocal\nC32|\nV: Ins\nZ|\nV: Vocal\nM:3/4\nK:Am\nA24|\nV: Ins\nM:3/4\nK:Am\nZ|\n",
            header("4/4", 32, 90, "G")
        );
        let xml = parse(&text).expect("score").to_musicxml();
        let doc = document(&xml);
        for id in ["P1", "P2"] {
            let node = part(&doc, id);
            assert_eq!(text_of(node, "beats"), vec!["4", "3"]);
            assert_eq!(text_of(node, "mode"), vec!["major", "minor"]);
        }
    }
}
