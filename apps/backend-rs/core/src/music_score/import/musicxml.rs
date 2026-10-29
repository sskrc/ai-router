//! MusicXML to the import's [`Source`]: `.musicxml` and `.xml` text (UTF-8
//! or UTF-16, Latin-1 where it says so) and `.mxl`, the zip whose
//! `META-INF/container.xml` names the score inside. Partwise and timewise
//! scores are read alike, each part as its measures in order.
//!
//! - The melody is the first part with lyrics, else the first part with
//!   notes; its notes in every voice and staff, tied notes merged, go to the
//!   top line. Grace and cue notes are not sounded.
//! - Chord symbols (`<harmony>`) are that part's, else the first part's that
//!   has any. A ninth, eleventh or thirteenth is its seventh chord; a chord
//!   the dialect has no core for is left out.
//! - The key, the time signature and their changes are the part's. A mode
//!   other than major and minor keeps its signature as a major or minor key.
//! - The tempo is the first `<sound tempo>` or metronome mark of any part;
//!   later changes are not kept.
//! - A section starts at a rehearsal mark, at words that name a section
//!   (`Chorus`, `サビ`) and after a double or final barline.
//! - A measure that does not fill its time signature: the first is a pickup
//!   and gets rests before it, the last gets rests after it, and any other is
//!   written in a meter of its own length (a 2/4 bar in 4/4), so no beat
//!   moves.
//! - Repeats are read once, as written.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use roxmltree::{Document, Node, ParsingOptions};

use crate::xml_depth::{nesting_within, MAX_XML_NESTING};
use crate::zip_open;

use super::super::notation::{letter_index, parse_chord, Key, Meter, TICKS_PER_QUARTER, NATURAL};
use super::super::Problem;
use super::{
    check_length, check_size, finish, known_section, refused, snap, tempo, track_info, Imported, RawNote, Source,
    SourceBar, Syllable, TrackInfo, COMMON_TIME, C_MAJOR,
};

/// The most the score in an `.mxl` may unpack to.
const MAX_UNPACKED_BYTES: usize = 16 << 20;

/// The most `META-INF/container.xml` may unpack to.
const MAX_CONTAINER_BYTES: usize = 1 << 20;

/// The longest duration one element is taken at, in quarter notes: past it
/// the music is far over the length limit anyway, and the sums stay finite.
const MAX_DURATION: f64 = 1e6;

/// Reads a MusicXML score (`.musicxml`, `.xml` or `.mxl`) and makes its
/// melody a dialect score.
pub fn import_musicxml(bytes: &[u8]) -> Result<Imported, Vec<Problem>> {
    check_size(bytes)?;
    let text = if bytes.starts_with(b"PK\x03\x04") { unpack(bytes)? } else { decode(bytes)? };
    let document = parse_xml(&text)?;
    let parts = parts(document.root_element())?;
    let readings: Vec<PartReading> = parts.iter().map(|part| read_part(&part.measures)).collect();
    let plain: Vec<Vec<RawNote>> =
        readings.iter().map(|reading| sounding(reading, &plain_origins(reading)).0).collect();
    let tracks: Vec<TrackInfo> = parts
        .iter()
        .zip(&readings)
        .zip(&plain)
        .enumerate()
        .map(|(index, ((part, reading), notes))| track_info(index, part.name.clone(), notes, reading.percussion()))
        .collect();

    let mut warnings = Vec::new();
    let lyrical: Vec<usize> = (0..readings.len()).filter(|&index| readings[index].has_lyrics()).collect();
    let chosen = match lyrical.first() {
        Some(&index) => index,
        None => plain.iter().position(|notes| !notes.is_empty()).ok_or_else(|| refused("the score has no notes"))?,
    };
    if lyrical.len() > 1 {
        warnings.push(format!("{} parts have lyrics; the first, {}, is the melody", lyrical.len(), parts[chosen].name));
    }
    let reading = &readings[chosen];

    let order: Vec<usize> =
        std::iter::once(chosen).chain((0..readings.len()).filter(|&index| index != chosen)).collect();
    let first_tempo = order
        .iter()
        .filter_map(|&index| {
            readings[index].measures.iter().enumerate().find_map(|(at, m)| m.tempos.first().map(|&bpm| (at, bpm)))
        })
        .min_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, bpm)| bpm);
    let bpm = tempo(first_tempo, &mut warnings)?;
    let mut tempos = readings.iter().flat_map(|r| &r.measures).flat_map(|m| &m.tempos);
    if tempos.any(|t| t.round() != f64::from(bpm)) {
        warnings.push(format!("the tempo changes in the file; the score keeps {bpm} BPM throughout"));
    }

    let layout = layout(reading, bpm, &mut warnings)?;
    let (notes, tuplets) = sounding(reading, &layout.origins);
    let chords = chords(&readings, chosen, &layout, &mut warnings);
    let sections = sections(&readings, &order, &layout);
    let syllables = syllables(reading, &layout, &mut warnings);
    if tuplets > 0 {
        warnings.push(format!("{tuplets} notes in tuplets were made straight on the 1/32-note grid"));
    }
    if reading.graces > 0 {
        warnings.push(format!("{} grace notes were left out", reading.graces));
    }
    if reading.out_of_range > 0 {
        warnings.push(format!("{} notes outside the MIDI range were left out", reading.out_of_range));
    }
    if reading.repeats {
        warnings.push("repeats and endings are read once, as written".into());
    }
    for mode in &reading.modes {
        warnings.push(format!("the {mode} mode is written as the major or minor key of its signature"));
    }
    if reading.odd_keys > 0 {
        warnings.push("a key signature outside the standard ones was read as C major".into());
    }
    if reading.odd_meters > 0 {
        warnings.push(format!("{} time signatures the dialect cannot write were left out", reading.odd_meters));
    }
    let source = Source { bpm, bars: layout.bars, sections, notes, chords, syllables, warnings };
    finish(source, parts[chosen].name.clone(), tracks)
}

/// The text of an XML file: UTF-8, UTF-16 by its byte order mark or its
/// first character, or Latin-1 where the declaration says so.
fn decode(bytes: &[u8]) -> Result<String, Vec<Problem>> {
    let utf16 = |rest: &[u8], little: bool| -> Result<String, Vec<Problem>> {
        let units = rest.as_chunks::<2>().0.iter().map(|&pair| {
            if little {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            }
        });
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|_| refused("the file is not valid UTF-16 text"))
    };
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8(rest.to_vec()).map_err(|_| refused("the file is not valid UTF-8 text"));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return utf16(rest, false);
    }
    if bytes.starts_with(b"<\0") {
        return utf16(bytes, true);
    }
    if bytes.starts_with(b"\0<") {
        return utf16(bytes, false);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_string());
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_ascii_lowercase();
    if ["iso-8859-1", "latin1", "latin-1", "windows-1252"].iter().any(|name| head.contains(name)) {
        return Ok(bytes.iter().map(|&byte| char::from(byte)).collect());
    }
    Err(refused("the file is not UTF-8 or UTF-16 text"))
}

/// The score in an `.mxl`: the first rootfile `META-INF/container.xml`
/// names, or without one the first `.xml` or `.musicxml` file.
fn unpack(bytes: &[u8]) -> Result<String, Vec<Problem>> {
    let mut archive =
        zip_open::open(Cursor::new(bytes)).map_err(|error| refused(format!("the .mxl archive cannot be read: {error}")))?;
    let root = match entry(&mut archive, "META-INF/container.xml", MAX_CONTAINER_BYTES)? {
        Some(container) => {
            let text = decode(&container)?;
            let document = parse_xml(&text)?;
            document
                .descendants()
                .find(|node| node.has_tag_name("rootfile"))
                .and_then(|node| node.attribute("full-path"))
                .map(str::to_string)
                .ok_or_else(|| refused("META-INF/container.xml in the .mxl names no rootfile"))?
        }
        None => archive
            .file_names()
            .find(|name| !name.starts_with("META-INF/") && (name.ends_with(".xml") || name.ends_with(".musicxml")))
            .map(str::to_string)
            .ok_or_else(|| refused("the .mxl has neither META-INF/container.xml nor a score"))?,
    };
    let data = entry(&mut archive, &root, MAX_UNPACKED_BYTES)?
        .ok_or_else(|| refused(format!("the .mxl does not hold {root:?}, the score its container names")))?;
    decode(&data)
}

/// A file in the archive, refused past `limit` bytes unpacked; `None` when
/// the archive does not have it.
fn entry(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    name: &str,
    limit: usize,
) -> Result<Option<Vec<u8>>, Vec<Problem>> {
    let file = match archive.by_name(name) {
        Ok(file) => file,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(refused(format!("{name} in the .mxl cannot be read: {error}"))),
    };
    let mut data = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|error| refused(format!("{name} in the .mxl cannot be unpacked: {error}")))?;
    if data.len() > limit {
        return Err(refused(format!("{name} in the .mxl unpacks to more than {} MiB", limit >> 20)));
    }
    Ok(Some(data))
}

/// A document parsed once it is known to be shallow (`xml_depth.rs`): a
/// deeper one would overflow roxmltree's stack rather than fail.
fn parse_xml(text: &str) -> Result<Document<'_>, Vec<Problem>> {
    if !nesting_within(text, MAX_XML_NESTING) {
        return Err(refused(format!("the XML nests deeper than {MAX_XML_NESTING} elements")));
    }
    if declares_entities(text) {
        return Err(refused("a DTD with an internal subset is not read"));
    }
    // MusicXML names its DTD (`<!DOCTYPE score-partwise PUBLIC …>`), which
    // roxmltree reads only with `allow_dtd`. With no internal subset no
    // entity is declared, so no element nests past the count above.
    Document::parse_with_options(text, ParsingOptions { allow_dtd: true, ..ParsingOptions::default() })
        .map_err(|error| refused(format!("the file is not well-formed XML: {error}")))
}

/// Whether the `<!DOCTYPE` has an internal subset (`[…]`), the one place
/// entities are declared. roxmltree reads a DOCTYPE only in the prolog,
/// after the XML declaration, comments and processing instructions; a `[`
/// inside quotes is part of an identifier.
fn declares_entities(text: &str) -> bool {
    let mut rest = text.trim_start_matches('\u{FEFF}');
    loop {
        rest = rest.trim_start();
        let skipped = [("<?", "?>"), ("<!--", "-->")].iter().find_map(|(open, close)| {
            let after = rest.strip_prefix(open)?;
            Some(after.find(close).map(|end| &after[end + close.len()..]))
        });
        match skipped {
            Some(Some(after)) => rest = after,
            Some(None) => return false,
            None => break,
        }
    }
    let Some(doctype) = rest.strip_prefix("<!DOCTYPE") else {
        return false;
    };
    let mut quote = None;
    for c in doctype.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '[' => return true,
                '>' => return false,
                _ => {}
            },
        }
    }
    false
}

/// A part: its name and its measures (in a timewise score, its `<part>` in
/// each measure).
struct Part<'a, 'input> {
    name: String,
    measures: Vec<Node<'a, 'input>>,
}

fn parts<'a, 'input>(root: Node<'a, 'input>) -> Result<Vec<Part<'a, 'input>>, Vec<Problem>> {
    let listed: Vec<(&str, String)> = root
        .children()
        .filter(|node| node.has_tag_name("part-list"))
        .flat_map(|list| list.children().filter(|node| node.has_tag_name("score-part")))
        .filter_map(|part| {
            let id = part.attribute("id")?;
            let name = child_text(part, "part-name").filter(|name| !name.is_empty()).unwrap_or(id);
            Some((id, name.to_string()))
        })
        .collect();
    let parts: Vec<Part> = match root.tag_name().name() {
        "score-partwise" => root
            .children()
            .filter(|node| node.has_tag_name("part"))
            .enumerate()
            .map(|(index, part)| {
                let id = part.attribute("id").unwrap_or("");
                let name = listed.iter().find(|(listed, _)| *listed == id).map(|(_, name)| name.clone());
                let name = name.or_else(|| Some(id.to_string()).filter(|id| !id.is_empty()));
                Part {
                    name: name.unwrap_or_else(|| format!("part {}", index + 1)),
                    measures: part.children().filter(|node| node.has_tag_name("measure")).collect(),
                }
            })
            .collect(),
        "score-timewise" => listed
            .iter()
            .map(|(id, name)| Part {
                name: name.clone(),
                measures: root
                    .children()
                    .filter(|node| node.has_tag_name("measure"))
                    .filter_map(|measure| {
                        measure.children().find(|node| node.has_tag_name("part") && node.attribute("id") == Some(id))
                    })
                    .collect(),
            })
            .collect(),
        _ => return Err(refused("the file is not a MusicXML score (score-partwise or score-timewise)")),
    };
    if parts.iter().all(|part| part.measures.is_empty()) {
        return Err(refused("the score has no measures"));
    }
    Ok(parts)
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|child| child.has_tag_name(name))
}

fn child_text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)?.text().map(str::trim)
}

fn has(node: Node, name: &str) -> bool {
    child(node, name).is_some()
}

/// The first number in a text (`120`, `c. 120`, `-1.5`).
fn number_in(text: &str) -> Option<f64> {
    let start = text.find(|c: char| c.is_ascii_digit() || c == '-' || c == '.')?;
    let rest = &text[start..];
    let end = rest
        .char_indices()
        .find(|&(at, c)| !(c.is_ascii_digit() || c == '.' || (at == 0 && c == '-')))
        .map_or(rest.len(), |(at, _)| at);
    rest[..end].parse::<f64>().ok().filter(|value| value.is_finite())
}

fn number(node: Node, name: &str) -> Option<f64> {
    child_text(node, name)?.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// One measure of a part, read.
#[derive(Default)]
struct Measure {
    /// The time signature in force: none before the first or without one
    /// (`senza-misura`).
    meter: Option<Meter>,
    key: Option<Key>,
    /// How far its notes and rests reach, in quarter notes.
    length: f64,
    notes: Vec<XmlNote>,
    /// Chord symbols and where they start, in quarter notes.
    harmonies: Vec<(f64, Harmony)>,
    rehearsal: Option<String>,
    /// Words that name a section (`Chorus`).
    section_words: Option<String>,
    /// Quarter-note tempos, in the order given.
    tempos: Vec<f64>,
    /// A double or final barline on its left, or on its right.
    opens_section: bool,
    closes_section: bool,
}

/// A note or rest; times in quarter notes from the measure's start.
struct XmlNote {
    at: f64,
    length: f64,
    /// `None` for a rest, a cue note or an unpitched note.
    pitch: Option<u8>,
    unpitched: bool,
    /// The staff and voice, which a tie stays in.
    voice: String,
    tie_start: bool,
    tie_stop: bool,
    tuplet: bool,
    lyrics: Vec<XmlLyric>,
}

struct XmlLyric {
    number: String,
    text: String,
    joins_next: bool,
    ends_line: bool,
}

/// A `<harmony>`, in the dialect's vocabulary or not.
enum Harmony {
    Symbol(String),
    /// Its tensions or added notes left out (`Cmaj9` is `Cmaj7`).
    Reduced { symbol: String, from: String },
    /// No core in the dialect, or no chord (`N.C.`).
    Outside(String),
}

#[derive(Default)]
struct PartReading {
    measures: Vec<Measure>,
    graces: usize,
    out_of_range: usize,
    repeats: bool,
    modes: Vec<String>,
    odd_keys: usize,
    odd_meters: usize,
}

impl PartReading {
    fn has_lyrics(&self) -> bool {
        self.measures.iter().flat_map(|m| &m.notes).any(|note| note.pitch.is_some() && !note.lyrics.is_empty())
    }

    /// A drum part: unpitched notes and no pitched ones.
    fn percussion(&self) -> bool {
        let notes = || self.measures.iter().flat_map(|m| &m.notes);
        notes().any(|note| note.unpitched) && !notes().any(|note| note.pitch.is_some())
    }
}

fn read_part(measures: &[Node]) -> PartReading {
    let mut reading = PartReading::default();
    let mut divisions = 1.0f64;
    let mut meter = None;
    let mut key = None;
    for node in measures {
        let mut measure = Measure { meter, key, ..Measure::default() };
        let mut position = 0.0f64;
        let mut chord_onset = 0.0f64;
        for element in node.children().filter(Node::is_element) {
            match element.tag_name().name() {
                "attributes" => {
                    if let Some(value) = number(element, "divisions").filter(|value| *value > 0.0) {
                        divisions = value;
                    }
                    if let Some(node) = child(element, "key") {
                        key = read_key(node, &mut reading).or(key);
                        measure.key = key;
                    }
                    if let Some(node) = child(element, "time") {
                        match read_time(node) {
                            Ok(time) => meter = time,
                            Err(()) => reading.odd_meters += 1,
                        }
                        measure.meter = meter;
                    }
                }
                "note" => {
                    if has(element, "grace") {
                        reading.graces += 1;
                        continue;
                    }
                    let length = duration(element, divisions);
                    let at = if has(element, "chord") {
                        chord_onset
                    } else {
                        chord_onset = position;
                        position += length;
                        chord_onset
                    };
                    measure.length = measure.length.max(at + length);
                    if !has(element, "cue") {
                        if let Some(note) = read_note(element, at, length, &mut reading) {
                            measure.notes.push(note);
                        }
                    }
                }
                "backup" => position = (position - duration(element, divisions)).max(0.0),
                "forward" => {
                    position += duration(element, divisions);
                    measure.length = measure.length.max(position);
                }
                "harmony" => {
                    let offset = number(element, "offset")
                        .map_or(0.0, |value| (value / divisions).clamp(-MAX_DURATION, MAX_DURATION));
                    measure.harmonies.push(((position + offset).max(0.0), read_harmony(element)));
                }
                "direction" => read_direction(element, &mut measure),
                "sound" => measure.tempos.extend(element.attribute("tempo").and_then(number_in).filter(|t| *t > 0.0)),
                "barline" => {
                    let style = child_text(element, "bar-style").unwrap_or("");
                    let double = matches!(style, "light-light" | "light-heavy" | "heavy-light" | "heavy-heavy");
                    if element.attribute("location") == Some("left") {
                        measure.opens_section |= double;
                    } else {
                        measure.closes_section |= double;
                    }
                    reading.repeats |= has(element, "repeat") || has(element, "ending");
                }
                _ => {}
            }
        }
        reading.measures.push(measure);
    }
    reading
}

/// An element's `<duration>` in quarter notes.
fn duration(node: Node, divisions: f64) -> f64 {
    number(node, "duration").map_or(0.0, |value| (value / divisions).clamp(0.0, MAX_DURATION))
}

/// A note's pitch, ties, voice and lyrics; `None` for a rest or an
/// unpitched note that carries nothing.
fn read_note(node: Node, at: f64, length: f64, reading: &mut PartReading) -> Option<XmlNote> {
    let pitch = child(node, "pitch").and_then(|pitch| {
        let midi = midi_pitch(pitch);
        if midi.is_none() {
            reading.out_of_range += 1;
        }
        midi
    });
    let unpitched = has(node, "unpitched");
    if pitch.is_none() && !unpitched {
        return None;
    }
    let ties: Vec<&str> = node
        .descendants()
        .filter(|n| n.has_tag_name("tie") || n.has_tag_name("tied"))
        .filter_map(|n| n.attribute("type"))
        .collect();
    let voice = format!("{}/{}", child_text(node, "staff").unwrap_or("1"), child_text(node, "voice").unwrap_or("1"));
    Some(XmlNote {
        at,
        length,
        pitch,
        unpitched,
        voice,
        tie_start: ties.iter().any(|t| matches!(*t, "start" | "continue")),
        tie_stop: ties.iter().any(|t| matches!(*t, "stop" | "continue")),
        tuplet: has(node, "time-modification"),
        lyrics: if pitch.is_some() {
            node.children().filter(|n| n.has_tag_name("lyric")).filter_map(read_lyric).collect()
        } else {
            Vec::new()
        },
    })
}

/// `<pitch>` as a MIDI note number.
fn midi_pitch(pitch: Node) -> Option<u8> {
    let step = child_text(pitch, "step")?.as_bytes();
    let letter = letter_index(*step.first().filter(|_| step.len() == 1)?)?;
    let alter = number(pitch, "alter").unwrap_or(0.0).round();
    let octave: i64 = child_text(pitch, "octave")?.parse().ok()?;
    if !(-2.0..=2.0).contains(&alter) || !(-1..=10).contains(&octave) {
        return None;
    }
    let midi = (octave + 1) * 12 + NATURAL[letter] + alter as i64;
    u8::try_from(midi).ok().filter(|&midi| midi <= 127)
}

fn read_lyric(node: Node) -> Option<XmlLyric> {
    let texts: Vec<&str> = node.children().filter(|n| n.has_tag_name("text")).filter_map(|n| n.text()).collect();
    let text = texts.join(" ").trim().to_string();
    if text.is_empty() {
        return None;
    }
    // An elided lyric's last syllable says whether the word goes on.
    let syllabic = node.children().filter(|n| n.has_tag_name("syllabic")).filter_map(|n| n.text()).next_back();
    Some(XmlLyric {
        number: node.attribute("number").unwrap_or("1").to_string(),
        text,
        joins_next: matches!(syllabic.map(str::trim), Some("begin" | "middle")),
        ends_line: has(node, "end-line") || has(node, "end-paragraph"),
    })
}

/// `<key>` as a dialect key: `None` when it gives no number of fifths. A
/// mode other than major and minor is the minor or major key of its
/// signature, by its third.
fn read_key(node: Node, reading: &mut PartReading) -> Option<Key> {
    if has(node, "key-step") {
        reading.odd_keys += 1;
        return Some(C_MAJOR);
    }
    let fifths: i8 = child_text(node, "fifths")?.parse().ok()?;
    let mode = child_text(node, "mode").unwrap_or("major").to_ascii_lowercase();
    let minor = match mode.as_str() {
        "major" | "ionian" | "none" | "" => false,
        "minor" | "aeolian" => true,
        other => {
            if !reading.modes.contains(&mode) {
                reading.modes.push(mode.clone());
            }
            matches!(other, "dorian" | "phrygian" | "locrian")
        }
    };
    Key::from_fifths(fifths, minor).or_else(|| {
        reading.odd_keys += 1;
        Some(C_MAJOR)
    })
}

/// `<time>` as a meter: `None` for `senza-misura`; composite signatures
/// (`3+2/8`, `2/4 + 3/8`) as their sum; refused past 255 beats or below
/// sixty-fourth-note units.
fn read_time(node: Node) -> Result<Option<Meter>, ()> {
    if has(node, "senza-misura") {
        return Ok(None);
    }
    let texts = |name: &str| -> Vec<&str> {
        node.children().filter(|n| n.has_tag_name(name)).filter_map(|n| n.text()).map(str::trim).collect()
    };
    let (beats, types) = (texts("beats"), texts("beat-type"));
    if beats.is_empty() || beats.len() != types.len() {
        return Err(());
    }
    let mut pairs = Vec::with_capacity(beats.len());
    for (beats, unit) in beats.iter().zip(&types) {
        let beats = beats.split('+').map(|part| part.trim().parse::<u32>().ok()).sum::<Option<u32>>().ok_or(())?;
        let unit: u32 = unit.parse().map_err(|_| ())?;
        if !unit.is_power_of_two() || unit > 64 {
            return Err(());
        }
        pairs.push((beats, unit));
    }
    let unit = pairs.iter().map(|&(_, unit)| unit).max().ok_or(())?;
    let beats = pairs.iter().map(|&(beats, of)| beats.checked_mul(unit / of)).sum::<Option<u32>>().ok_or(())?;
    if !(1..=255).contains(&beats) {
        return Err(());
    }
    Ok(Some(Meter { beats, unit }))
}

/// `<harmony>` as a dialect chord symbol.
fn read_harmony(node: Node) -> Harmony {
    let pitch_name = |element: &str| -> Option<Result<String, ()>> {
        let node = child(node, element)?;
        let step = child_text(node, &format!("{element}-step"))?;
        let alter = number(node, &format!("{element}-alter")).unwrap_or(0.0);
        let accidental = match alter.round() as i64 {
            -2 => "bb",
            -1 => "b",
            0 => "",
            1 => "#",
            2 => "##",
            _ => return Some(Err(())),
        };
        let valid = step.len() == 1 && step.bytes().all(|b| (b'A'..=b'G').contains(&b));
        Some(if valid { Ok(format!("{step}{accidental}")) } else { Err(()) })
    };
    let kind_node = child(node, "kind");
    let kind = kind_node.and_then(|k| k.text()).map(str::trim).unwrap_or("major");
    // The degrees: (value, alter, type).
    let degrees: Vec<(i64, i64, String)> = node
        .children()
        .filter(|n| n.has_tag_name("degree"))
        .filter_map(|degree| {
            Some((
                number(degree, "degree-value")?.clamp(-99.0, 99.0).round() as i64,
                number(degree, "degree-alter").unwrap_or(0.0).clamp(-9.0, 9.0).round() as i64,
                child_text(degree, "degree-type").unwrap_or("add").to_string(),
            ))
        })
        .collect();
    // How the file writes the chord, for the warnings: its own text, else
    // the usual suffix of its kind, with its degrees.
    let suffix = kind_node.and_then(|k| k.attribute("text")).filter(|t| !t.is_empty()).map_or_else(
        || {
            let usual = match kind {
                "major" => "",
                "minor" => "m",
                "augmented" => "aug",
                "diminished" => "dim",
                "dominant" => "7",
                "major-seventh" => "maj7",
                "minor-seventh" => "m7",
                "diminished-seventh" => "dim7",
                "augmented-seventh" => "aug7",
                "half-diminished" => "m7b5",
                "major-minor" => "m(maj7)",
                "major-sixth" => "6",
                "minor-sixth" => "m6",
                "dominant-ninth" => "9",
                "major-ninth" => "maj9",
                "minor-ninth" => "m9",
                "dominant-11th" => "11",
                "major-11th" => "maj11",
                "minor-11th" => "m11",
                "dominant-13th" => "13",
                "major-13th" => "maj13",
                "minor-13th" => "m13",
                "suspended-second" => "sus2",
                "suspended-fourth" => "sus4",
                "power" => "5",
                other => return format!("({other})"),
            };
            usual.to_string()
        },
        str::to_string,
    );
    let degree_text: String = degrees
        .iter()
        .map(|(value, alter, kind)| {
            let sign = match alter {
                a if *a < 0 => "b",
                a if *a > 0 => "#",
                _ => "",
            };
            match kind.as_str() {
                "subtract" => format!("(no{value})"),
                "alter" => format!("({sign}{value})"),
                _ => format!("(add{sign}{value})"),
            }
        })
        .collect();
    let root = match pitch_name("root") {
        Some(Ok(root)) => root,
        _ => return Harmony::Outside(if kind == "none" { "N.C.".into() } else { format!("{suffix} without a root") }),
    };
    let bass = match pitch_name("bass") {
        Some(Ok(bass)) => Some(bass),
        Some(Err(())) => return Harmony::Outside(format!("{root}{suffix}")),
        None => None,
    };
    let shown = format!("{root}{suffix}{degree_text}{}", bass.as_deref().map(|b| format!("/{b}")).unwrap_or_default());
    let has_degree =
        |value: i64, alter: i64, kind: &str| degrees.iter().any(|d| d.0 == value && d.1 == alter && d.2 == kind);
    let (quality, mut reduced) = match kind {
        "major" => ("", false),
        "minor" => ("m", false),
        "augmented" => ("aug", false),
        "diminished" => ("dim", false),
        "dominant" => ("7", false),
        "major-seventh" => ("maj7", false),
        "minor-seventh" => ("m7", false),
        "diminished-seventh" => ("dim7", false),
        "half-diminished" => ("m7b5", false),
        "major-minor" => ("m(maj7)", false),
        "major-sixth" => ("6", false),
        "minor-sixth" => ("m6", false),
        "suspended-fourth" => ("sus4", false),
        "suspended-second" => ("sus2", false),
        "dominant-ninth" | "dominant-11th" | "dominant-13th" => ("7", true),
        "major-ninth" | "major-11th" | "major-13th" => ("maj7", true),
        "minor-ninth" | "minor-11th" | "minor-13th" => ("m7", true),
        "none" => return Harmony::Outside("N.C.".into()),
        _ => return Harmony::Outside(shown),
    };
    let mut quality = quality;
    let mut used = 0;
    if quality == "m7" && has_degree(5, -1, "alter") {
        (quality, used) = ("m7b5", 1);
    } else if quality == "sus4" && has_degree(7, 0, "add") {
        (quality, used) = ("7sus4", 1);
    } else if quality == "7" && has_degree(4, 0, "add") && has_degree(3, 0, "subtract") {
        (quality, used) = ("7sus4", 2);
    }
    reduced |= degrees.len() > used;
    let symbol = format!("{root}{quality}{}", bass.map(|b| format!("/{b}")).unwrap_or_default());
    match parse_chord(&symbol) {
        None => Harmony::Outside(shown),
        Some(_) if reduced => Harmony::Reduced { symbol, from: shown },
        Some(_) => Harmony::Symbol(symbol),
    }
}

/// A `<direction>`: a rehearsal mark, words that name a section, a tempo.
fn read_direction(node: Node, measure: &mut Measure) {
    for kind in node.descendants().filter(Node::is_element) {
        match kind.tag_name().name() {
            "rehearsal" => {
                if let Some(text) = kind.text().map(str::trim).filter(|t| !t.is_empty()) {
                    measure.rehearsal.get_or_insert_with(|| text.to_string());
                }
            }
            "words" => {
                if let Some(text) = kind.text().map(str::trim).filter(|t| known_section(t).is_some()) {
                    measure.section_words.get_or_insert_with(|| text.to_string());
                }
            }
            _ => {}
        }
    }
    let sound =
        node.descendants().filter(|n| n.has_tag_name("sound")).find_map(|n| n.attribute("tempo").and_then(number_in));
    let metronome = node.descendants().find(|n| n.has_tag_name("metronome")).and_then(|metronome| {
        let unit = match child_text(metronome, "beat-unit")? {
            "breve" => 8.0,
            "whole" => 4.0,
            "half" => 2.0,
            "quarter" => 1.0,
            "eighth" => 0.5,
            "16th" => 0.25,
            "32nd" => 0.125,
            _ => return None,
        };
        let dots = metronome.children().filter(|n| n.has_tag_name("beat-unit-dot")).count();
        let dotted = match dots {
            0 => 1.0,
            1 => 1.5,
            _ => 1.75,
        };
        Some(child_text(metronome, "per-minute").and_then(number_in)? * unit * dotted)
    });
    measure.tempos.extend(sound.or(metronome).filter(|tempo| *tempo > 0.0));
}

/// Where a part's measures go: each one's bar, and the tick its notes'
/// times count from.
struct Layout {
    bars: Vec<SourceBar>,
    origins: Vec<f64>,
}

/// The bars of the melody part, one per measure (see the module's notes on
/// measures that do not fill their time signature), after refusing music
/// longer than YuE2 sings.
fn layout(reading: &PartReading, bpm: u32, warnings: &mut Vec<String>) -> Result<Layout, Vec<Problem>> {
    let count = reading.measures.len();
    let mut bars = Vec::with_capacity(count);
    let mut origins = Vec::with_capacity(count);
    let mut start = 0.0f64;
    let mut irregular = Vec::new();
    let mut pickup = false;
    let mut unmetered = false;
    let quarter = TICKS_PER_QUARTER as f64;
    for (index, measure) in reading.measures.iter().enumerate() {
        let actual = snap(measure.length * quarter) as f64;
        // Past this the music is far over six minutes at any tempo taken;
        // stopping here keeps the meter arithmetic small.
        if actual + start > 1e8 {
            check_length((actual + start) / quarter, bpm)?;
            return Err(refused("the music is too long"));
        }
        let nominal = measure.meter.map(|meter| meter.ticks() as f64);
        let (meter, shift) = match (measure.meter, nominal) {
            (meter, _) if actual == 0.0 => (meter.unwrap_or(COMMON_TIME), 0.0),
            (Some(meter), Some(full)) if actual < full && index == 0 && count > 1 => {
                pickup = true;
                (meter, full - measure.length * quarter)
            }
            (Some(meter), Some(full)) if actual < full && index + 1 == count => (meter, 0.0),
            (Some(meter), Some(full)) if actual == full => (meter, 0.0),
            (Some(meter), _) => {
                irregular.push(index + 1);
                (own_meter(actual as i64, meter.unit), 0.0)
            }
            (None, _) => {
                unmetered = true;
                (own_meter(actual as i64, 4), 0.0)
            }
        };
        bars.push(SourceBar { meter, key: measure.key.unwrap_or(C_MAJOR) });
        origins.push(start + shift);
        start += meter.ticks() as f64;
    }
    check_length(start / quarter, bpm)?;
    if bars.is_empty() {
        return Err(refused("the melody part has no measures"));
    }
    if pickup {
        warnings.push("the pickup bar was filled out with rests before it".into());
    }
    if !irregular.is_empty() {
        let shown: Vec<String> = irregular.iter().take(8).map(usize::to_string).collect();
        let more = if irregular.len() > 8 { " …" } else { "" };
        warnings.push(format!(
            "bars {}{more} do not fill their time signature and are written in meters of their own length",
            shown.join(", ")
        ));
    }
    if unmetered {
        warnings.push("measures without a time signature are written in meters of their own length".into());
    }
    Ok(Layout { bars, origins })
}

/// The meter of a bar `ticks` long (a multiple of the grid), over `unit` if
/// it writes it, else over a finer unit.
fn own_meter(ticks: i64, unit: u32) -> Meter {
    let mut unit = unit.max(1);
    while (ticks * i64::from(unit)) % 1024 != 0 && unit < 1024 {
        unit *= 2;
    }
    let beats = u32::try_from(ticks * i64::from(unit) / 1024).unwrap_or(u32::MAX).max(1);
    Meter { beats, unit }
}

/// Measure origins for the parts' list: one after another at the length
/// they reach or their time signature's, whichever is longer.
fn plain_origins(reading: &PartReading) -> Vec<f64> {
    let mut start = 0.0;
    reading
        .measures
        .iter()
        .map(|measure| {
            let origin = start;
            let nominal = measure.meter.map_or(0.0, |meter| meter.ticks() as f64);
            start += (measure.length * TICKS_PER_QUARTER as f64).max(nominal);
            origin
        })
        .collect()
}

/// A part's sounding notes, tied notes merged, from the measures' origins;
/// and how many of them are in tuplets.
fn sounding(reading: &PartReading, origins: &[f64]) -> (Vec<RawNote>, usize) {
    let quarter = TICKS_PER_QUARTER as f64;
    let mut notes: Vec<RawNote> = Vec::new();
    let mut open: HashMap<(&str, u8), usize> = HashMap::new();
    let mut tuplets = 0;
    for (measure, &origin) in reading.measures.iter().zip(origins) {
        for note in &measure.notes {
            let Some(pitch) = note.pitch else { continue };
            let onset = origin + note.at * quarter;
            let end = onset + note.length * quarter;
            let key = (note.voice.as_str(), pitch);
            if note.tie_stop {
                if let Some(&index) = open.get(&key).filter(|&&index| (notes[index].end - onset).abs() < 1.0) {
                    notes[index].end = notes[index].end.max(end);
                    if !note.tie_start {
                        open.remove(&key);
                    }
                    continue;
                }
            }
            if end <= onset {
                continue;
            }
            tuplets += usize::from(note.tuplet);
            notes.push(RawNote { onset, end, pitch });
            if note.tie_start {
                open.insert(key, notes.len() - 1);
            } else {
                open.remove(&key);
            }
        }
    }
    (notes, tuplets)
}

/// The chord symbols of the melody part, or of the first part that has any.
fn chords(readings: &[PartReading], chosen: usize, layout: &Layout, warnings: &mut Vec<String>) -> Vec<(f64, String)> {
    let has_chords = |reading: &PartReading| reading.measures.iter().any(|m| !m.harmonies.is_empty());
    let mut order = std::iter::once(chosen).chain(0..readings.len());
    let Some(source) = order.find(|&index| has_chords(&readings[index])) else {
        return Vec::new();
    };
    let mut chords = Vec::new();
    let mut reduced: Vec<String> = Vec::new();
    let mut outside: Vec<String> = Vec::new();
    for (measure, &origin) in readings[source].measures.iter().zip(&layout.origins) {
        for (at, harmony) in &measure.harmonies {
            let time = origin + at * TICKS_PER_QUARTER as f64;
            match harmony {
                Harmony::Symbol(symbol) => chords.push((time, symbol.clone())),
                Harmony::Reduced { symbol, from } => {
                    chords.push((time, symbol.clone()));
                    let change = format!("{from} → {symbol}");
                    if !reduced.contains(&change) {
                        reduced.push(change);
                    }
                }
                Harmony::Outside(shown) => {
                    if !outside.contains(shown) {
                        outside.push(shown.clone());
                    }
                }
            }
        }
    }
    let list = |items: &[String]| {
        let shown: Vec<&str> = items.iter().take(6).map(String::as_str).collect();
        shown.join(", ") + if items.len() > 6 { ", …" } else { "" }
    };
    if !reduced.is_empty() {
        warnings.push(format!("chord symbols were reduced to the dialect's: {}", list(&reduced)));
    }
    if !outside.is_empty() {
        warnings.push(format!("chord symbols outside the dialect were left out: {}", list(&outside)));
    }
    chords
}

/// Where sections start: a rehearsal mark or words naming a section in any
/// part (the melody's first), else a double barline of the melody part.
/// A pickup belongs to the section after it.
fn sections(readings: &[PartReading], order: &[usize], layout: &Layout) -> Vec<(usize, Option<String>)> {
    let melody = &readings[order[0]];
    let count = melody.measures.len();
    let mut starts = Vec::new();
    for index in 0..count {
        let label = order.iter().find_map(|&part| {
            let measure = readings[part].measures.get(index)?;
            measure.rehearsal.clone().or_else(|| measure.section_words.clone())
        });
        let barline = melody.measures[index].opens_section
            || (index > 0 && melody.measures[index - 1].closes_section);
        if label.is_some() || barline {
            starts.push((index, label));
        }
    }
    let pickup = layout.origins.first().is_some_and(|&origin| origin > 0.0);
    if pickup && starts.first().is_some_and(|&(index, _)| index == 1) {
        starts[0].0 = 0;
    }
    starts
}

/// The lyrics of the melody part: the lyric line (`number`) its first
/// syllable is in.
fn syllables(reading: &PartReading, layout: &Layout, warnings: &mut Vec<String>) -> Vec<Syllable> {
    let lyrics = || {
        let measures = reading.measures.iter().zip(&layout.origins);
        measures.flat_map(|(measure, &origin)| measure.notes.iter().map(move |note| (origin, note)))
    };
    let Some(line) = lyrics().flat_map(|(_, note)| &note.lyrics).map(|lyric| lyric.number.clone()).next() else {
        return Vec::new();
    };
    let mut others: Vec<&str> = lyrics()
        .flat_map(|(_, note)| &note.lyrics)
        .map(|lyric| lyric.number.as_str())
        .filter(|number| *number != line)
        .collect();
    others.sort_unstable();
    others.dedup();
    if !others.is_empty() {
        warnings.push(format!("the part has {} lines of lyrics; the draft takes the first", others.len() + 1));
    }
    lyrics()
        .filter_map(|(origin, note)| {
            let lyric = note.lyrics.iter().find(|lyric| lyric.number == line)?;
            Some(Syllable {
                at: origin + note.at * TICKS_PER_QUARTER as f64,
                text: lyric.text.clone(),
                joins_next: lyric.joins_next,
                ends_line: lyric.ends_line,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::super::assert_shape;
    use super::*;
    use crate::music_score::fixtures::{header, SCORE_JAZZ};
    use crate::music_score::{parse, strip_chords, ProblemCode, MAX_IMPORT_BYTES};

    /// A partwise score: (part name, its measures' contents).
    fn score(parts: &[(&str, &[String])]) -> String {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
             <!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \"http://www.musicxml.org/dtds/partwise.dtd\">\n\
             <score-partwise version=\"4.0\"><part-list>",
        );
        for (index, (name, _)) in parts.iter().enumerate() {
            xml += &format!("<score-part id=\"P{}\"><part-name>{name}</part-name></score-part>", index + 1);
        }
        xml += "</part-list>";
        for (index, (_, measures)) in parts.iter().enumerate() {
            xml += &format!("<part id=\"P{}\">", index + 1);
            for (number, measure) in measures.iter().enumerate() {
                xml += &format!("<measure number=\"{}\">{measure}</measure>", number + 1);
            }
            xml += "</part>";
        }
        xml + "</score-partwise>\n"
    }

    fn attributes(divisions: u32, fifths: i8, mode: &str, beats: u32, unit: u32) -> String {
        format!(
            "<attributes><divisions>{divisions}</divisions><key><fifths>{fifths}</fifths><mode>{mode}</mode></key>\
             <time><beats>{beats}</beats><beat-type>{unit}</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"
        )
    }

    fn note(step: char, octave: i32, duration: u32, extra: &str) -> String {
        format!(
            "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>{duration}</duration><voice>1</voice>{extra}</note>"
        )
    }

    fn rest(duration: u32) -> String {
        format!("<note><rest/><duration>{duration}</duration><voice>1</voice></note>")
    }

    fn lyric(syllabic: &str, text: &str) -> String {
        format!("<lyric number=\"1\"><syllabic>{syllabic}</syllabic><text>{text}</text></lyric>")
    }

    fn harmony(root: &str, kind: &str) -> String {
        format!("<harmony><root><root-step>{root}</root-step></root><kind>{kind}</kind></harmony>")
    }

    fn tempo_mark(bpm: u32) -> String {
        format!(
            "<direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit>\
             <per-minute>{bpm}</per-minute></metronome></direction-type><sound tempo=\"{bpm}\"/></direction>"
        )
    }

    fn rehearsal(text: &str) -> String {
        format!("<direction placement=\"above\"><direction-type><rehearsal>{text}</rehearsal></direction-type></direction>")
    }

    fn import(xml: &str) -> Imported {
        match import_musicxml(xml.as_bytes()) {
            Ok(imported) => {
                assert!(parse(&imported.abc).is_ok(), "{}", imported.abc);
                imported
            }
            Err(problems) => panic!("{problems:#?}\n{xml}"),
        }
    }

    fn refusal(bytes: &[u8]) -> String {
        match import_musicxml(bytes) {
            Ok(imported) => panic!("imported:\n{}", imported.abc),
            Err(problems) => {
                assert_eq!(problems.len(), 1);
                assert_eq!(problems[0].code, ProblemCode::Import);
                problems[0].message.clone()
            }
        }
    }

    fn vocal_events(abc: &str) -> Vec<(i64, u8, i64)> {
        parse(abc).expect("score").vocal.events()
    }

    /// A verse and a chorus with lyrics and chord symbols, at 96 BPM.
    fn song() -> Vec<String> {
        vec![
            [
                attributes(4, 0, "major", 4, 4),
                tempo_mark(96),
                rehearsal("Verse"),
                harmony("C", "major"),
                note('C', 4, 4, &lyric("begin", "Hel")),
                note('D', 4, 4, &lyric("end", "lo")),
                note('E', 4, 4, &lyric("single", "world")),
                rest(4),
            ]
            .concat(),
            [harmony("A", "minor"), note('F', 4, 4, &lyric("begin", "a")), note('G', 4, 4, &lyric("end", "gain")), rest(8)]
                .concat(),
            [
                rehearsal("Chorus"),
                harmony("F", "major"),
                note('A', 4, 8, &lyric("single", "sing")),
                harmony("G", "dominant"),
                note('C', 5, 8, &lyric("single", "out")),
            ]
            .concat(),
        ]
    }

    #[test]
    fn a_melody_with_lyrics_and_chords_becomes_the_vocal_voice() {
        let imported = import(&score(&[("Voice", &song())]));
        let expected = format!(
            "{}% verse\nV: Vocal\n\"C\"C8D8E8z8|\"Am\"F8G8z16|\nV: Ins\nZ2|\n% chorus\nV: Vocal\n\"F\"A16\"G7\"c16|\nV: Ins\nZ|\n",
            header("4/4", 32, 96, "C")
        );
        assert_eq!(imported.abc, expected);
        assert_eq!(imported.source_part, "Voice");
        assert_eq!(imported.lyrics_draft.as_deref(), Some("[Verse]\nHello world\nagain\n\n[Chorus]\nsing out\n"));
        assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
        assert_eq!(
            imported.tracks,
            vec![TrackInfo { index: 0, name: "Voice".into(), notes: 7, polyphonic: false, percussion: false }]
        );
        assert_shape(&imported, 3, "C", "4/4", 96);
        let read = parse(&imported.abc).expect("score");
        let summary = read.summary();
        assert_eq!(summary.chords, vec!["C", "Am", "F", "G7"]);
        assert_eq!(summary.vocal_notes, 7);
        // The lyric tags are the score's sections, and the chords come off
        // for a melody-only cover.
        assert_eq!(read.section_tags(), "[Verse]\n\n[Chorus]\n");
        let melody = strip_chords(&imported.abc, None).expect("strip");
        assert_eq!(vocal_events(&melody), read.vocal.events());
    }

    #[test]
    fn the_part_with_lyrics_is_the_melody_and_every_part_is_listed() {
        let piano = vec![[
            attributes(4, 0, "major", 4, 4),
            note('C', 4, 16, ""),
            note('E', 4, 16, "<chord/>"),
            note('G', 4, 16, "<chord/>"),
        ]
        .concat()];
        let voice = vec![[
            attributes(4, 0, "major", 4, 4),
            note('E', 5, 4, &lyric("single", "one")),
            note('D', 5, 4, &lyric("single", "two")),
            note('C', 5, 8, &lyric("single", "three")),
        ]
        .concat()];
        let imported = import(&score(&[("Piano", &piano), ("Voice", &voice)]));
        assert_eq!(imported.source_part, "Voice");
        assert_eq!(
            imported.tracks,
            vec![
                TrackInfo { index: 0, name: "Piano".into(), notes: 3, polyphonic: true, percussion: false },
                TrackInfo { index: 1, name: "Voice".into(), notes: 3, polyphonic: false, percussion: false },
            ]
        );
        assert_eq!(vocal_events(&imported.abc), vec![(0, 76, 256), (256, 74, 256), (512, 72, 512)]);
        assert!(imported.warnings.iter().any(|w| w.contains("120 BPM")), "{:?}", imported.warnings);
        assert_shape(&imported, 1, "C", "4/4", 120);
    }

    #[test]
    fn a_polyphonic_piano_part_gives_its_top_notes() {
        // A C major chord over a bass line, then thirds over a held C.
        let measures = vec![
            [
                attributes(4, 0, "major", 4, 4),
                note('C', 4, 16, ""),
                note('E', 4, 16, "<chord/>"),
                note('G', 4, 16, "<chord/>"),
                "<backup><duration>16</duration></backup>".into(),
                note('C', 3, 8, ""),
                note('G', 2, 8, ""),
            ]
            .concat(),
            [
                note('E', 4, 8, ""),
                note('C', 4, 8, "<chord/>"),
                note('D', 4, 8, ""),
                note('B', 3, 8, "<chord/>"),
                "<backup><duration>16</duration></backup>".into(),
                note('C', 3, 16, ""),
            ]
            .concat(),
        ];
        let imported = import(&score(&[("Piano", &measures)]));
        assert_eq!(vocal_events(&imported.abc), vec![(0, 67, 1024), (1024, 64, 512), (1536, 62, 512)]);
        assert!(imported.abc.contains("\nV: Vocal\nG32|E16D16|\n"), "{}", imported.abc);
        assert!(imported.tracks[0].polyphonic);
        assert_eq!(imported.lyrics_draft, None);
        assert_shape(&imported, 2, "C", "4/4", 120);
    }

    #[test]
    fn a_tied_note_across_a_barline_is_one_note() {
        let measures = vec![
            [
                attributes(4, 0, "major", 4, 4),
                note('C', 4, 8, ""),
                note('G', 4, 8, "<tie type=\"start\"/><notations><tied type=\"start\"/></notations>"),
            ]
            .concat(),
            [note('G', 4, 4, "<tie type=\"stop\"/><notations><tied type=\"stop\"/></notations>"), note('A', 4, 4, ""), rest(8)]
                .concat(),
        ];
        let imported = import(&score(&[("Melody", &measures)]));
        assert!(imported.abc.contains("\nV: Vocal\nC16G16-|G8A8z16|\n"), "{}", imported.abc);
        assert_eq!(vocal_events(&imported.abc), vec![(0, 60, 512), (512, 67, 768), (1280, 69, 256)]);
        assert_eq!(imported.tracks[0].notes, 3);
        assert_shape(&imported, 2, "C", "4/4", 120);
    }

    #[test]
    fn a_triplet_is_made_straight_with_a_warning() {
        // Twelve divisions to the quarter: three triplet eighths, then a
        // dotted half.
        let triplet = "<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>";
        let measures = vec![[
            attributes(12, 0, "major", 4, 4),
            note('C', 4, 4, triplet),
            note('D', 4, 4, triplet),
            note('E', 4, 4, triplet),
            note('F', 4, 36, ""),
        ]
        .concat()];
        let imported = import(&score(&[("Melody", &measures)]));
        assert_eq!(vocal_events(&imported.abc), vec![(0, 60, 96), (96, 62, 64), (160, 64, 96), (256, 65, 768)]);
        assert!(imported.abc.contains("\nV: Vocal\nC3D2E3F24|\n"), "{}", imported.abc);
        let warnings = imported.warnings.join("\n");
        assert!(warnings.contains("3 notes in tuplets were made straight"), "{warnings}");
        assert!(warnings.contains("3 of 4 notes were moved to the 1/32-note grid"), "{warnings}");
        assert_shape(&imported, 1, "C", "4/4", 120);
    }

    #[test]
    fn a_pickup_gets_rests_before_it_and_the_last_bar_after_it() {
        let measures = vec![
            [attributes(4, 0, "major", 4, 4), note('G', 4, 4, "")].concat(),
            note('C', 5, 16, ""),
            note('B', 4, 8, ""),
        ];
        let imported = import(&score(&[("Melody", &measures)]));
        assert!(imported.abc.contains("\nV: Vocal\nz24G8|c32|B16z16|\n"), "{}", imported.abc);
        assert!(imported.warnings.iter().any(|w| w.contains("pickup")), "{:?}", imported.warnings);
        assert_shape(&imported, 3, "C", "4/4", 120);
    }

    #[test]
    fn an_irregular_bar_in_the_middle_keeps_its_length() {
        let measures = vec![
            [attributes(4, 0, "major", 4, 4), note('C', 4, 16, "")].concat(),
            note('D', 4, 8, ""),
            note('E', 4, 16, ""),
        ];
        let imported = import(&score(&[("Melody", &measures)]));
        assert_eq!(vocal_events(&imported.abc), vec![(0, 60, 1024), (1024, 62, 512), (1536, 64, 1024)]);
        assert!(imported.abc.contains("\nV: Vocal\nM:2/4\nD16|\nV: Ins\nM:2/4\nZ|\n"), "{}", imported.abc);
        assert!(imported.warnings.iter().any(|w| w.contains("bars 2 do not fill")), "{:?}", imported.warnings);
        assert_shape(&imported, 3, "C", "4/4", 120);
    }

    #[test]
    fn key_and_meter_changes_are_written_in_both_voices() {
        let measures = vec![
            [attributes(4, -3, "minor", 3, 4), note('C', 4, 12, "")].concat(),
            [attributes(4, 2, "major", 4, 4), note('D', 4, 16, "")].concat(),
        ];
        let imported = import(&score(&[("Melody", &measures)]));
        assert_shape(&imported, 2, "Cm", "3/4", 120);
        assert!(imported.abc.contains("\nV: Vocal\nM:4/4\nK:D\nD32|\nV: Ins\nM:4/4\nK:D\nZ|\n"), "{}", imported.abc);
        // A mode keeps its signature.
        let dorian = vec![[attributes(4, 0, "dorian", 4, 4), note('D', 4, 16, "")].concat()];
        let imported = import(&score(&[("Melody", &dorian)]));
        assert_shape(&imported, 1, "Am", "4/4", 120);
        assert!(imported.warnings.iter().any(|w| w.contains("dorian")), "{:?}", imported.warnings);
    }

    #[test]
    fn section_words_double_barlines_and_japanese_lyrics() {
        let measures = vec![
            [
                attributes(4, 0, "major", 4, 4),
                note('C', 4, 8, &lyric("single", "は")),
                note('D', 4, 8, &lyric("single", "る")),
                "<barline location=\"right\"><bar-style>light-light</bar-style></barline>".into(),
            ]
            .concat(),
            [note('E', 4, 8, &lyric("single", "が")), note('F', 4, 8, &lyric("single", "き"))].concat(),
            [
                "<direction><direction-type><words>サビ</words></direction-type></direction>".to_string(),
                note('G', 4, 8, &lyric("single", "た")),
                rest(8),
            ]
            .concat(),
        ];
        let imported = import(&score(&[("歌", &measures)]));
        let read = parse(&imported.abc).expect("score");
        let names: Vec<_> = read.summary().sections.into_iter().map(|s| s.name).collect();
        assert_eq!(names, vec![Some("verse".into()), Some("chorus".into())]);
        // The double barline starts a section the file does not name: after
        // a verse it is a chorus, and the words name the next one a chorus
        // too, so the two are one.
        assert_eq!(imported.lyrics_draft.as_deref(), Some("[Verse]\nはる\n\n[Chorus]\nがきた\n"));
        assert!(imported.warnings.iter().any(|w| w.contains("by their place")), "{:?}", imported.warnings);
        assert_shape(&imported, 3, "C", "4/4", 120);
    }

    #[test]
    fn chord_kinds_are_mapped_reduced_or_left_out() {
        let read = |xml: &str| {
            let document = Document::parse(xml).expect("xml");
            match read_harmony(document.root_element()) {
                Harmony::Symbol(symbol) => format!("= {symbol}"),
                Harmony::Reduced { symbol, from } => format!("{from} → {symbol}"),
                Harmony::Outside(shown) => format!("out {shown}"),
            }
        };
        let chord = |root: &str, kind: &str, rest: &str| {
            format!("<harmony><root><root-step>{root}</root-step>{rest}</root><kind>{kind}</kind></harmony>")
        };
        assert_eq!(read(&chord("B", "minor-seventh", "<root-alter>-1</root-alter>")), "= Bbm7");
        assert_eq!(read(&chord("C", "dominant-ninth", "")), "C9 → C7");
        assert_eq!(read(&chord("C", "augmented-seventh", "")), "out Caug7");
        assert_eq!(read(&chord("C", "power", "")), "out C5");
        assert_eq!(read("<harmony><kind>none</kind></harmony>"), "out N.C.");
        let half_diminished = "<harmony><root><root-step>B</root-step></root><kind>minor-seventh</kind>\
             <degree><degree-value>5</degree-value><degree-alter>-1</degree-alter><degree-type>alter</degree-type></degree></harmony>";
        assert_eq!(read(half_diminished), "= Bm7b5");
        let seventh_sus = "<harmony><root><root-step>D</root-step></root><kind text=\"7sus4\">suspended-fourth</kind>\
             <degree><degree-value>7</degree-value><degree-alter>0</degree-alter><degree-type>add</degree-type></degree></harmony>";
        assert_eq!(read(seventh_sus), "= D7sus4");
        let added_ninth = "<harmony><root><root-step>F</root-step></root><kind>major</kind>\
             <degree><degree-value>9</degree-value><degree-alter>0</degree-alter><degree-type>add</degree-type></degree>\
             <bass><bass-step>A</bass-step></bass></harmony>";
        assert_eq!(read(added_ninth), "F(add9)/A → F/A");
    }

    #[test]
    fn the_dialects_own_musicxml_comes_back_as_the_same_score() {
        // The viewer's MusicXML of a score: P1 has the melody and chords.
        let jazz = parse(SCORE_JAZZ).expect("jazz");
        let imported = import(&jazz.to_musicxml());
        let again = parse(&imported.abc).expect("score");
        assert_eq!(again.vocal.events(), jazz.vocal.events());
        assert_eq!(again.vocal.harmony(), jazz.vocal.harmony());
        assert_eq!(again.summary().sections, jazz.summary().sections);
        assert_shape(&imported, 8, "C", "4/4", 88);
        assert_eq!(imported.source_part, "Vocal");
    }

    #[test]
    fn an_mxl_archive_is_unpacked_by_its_container() {
        let xml = score(&[("Voice", &song())]);
        let container = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><container><rootfiles>\
             <rootfile full-path=\"score/song.musicxml\" media-type=\"application/vnd.recordare.musicxml+xml\"/>\
             </rootfiles></container>";
        let archive = |files: &[(&str, &str)]| {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let options =
                zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            for (name, text) in files {
                writer.start_file(*name, options).expect("start");
                writer.write_all(text.as_bytes()).expect("write");
            }
            writer.finish().expect("finish").into_inner()
        };
        let mxl = archive(&[
            ("mimetype", "application/vnd.recordare.musicxml"),
            ("META-INF/container.xml", container),
            ("score/song.musicxml", &xml),
        ]);
        let imported = import_musicxml(&mxl).expect("mxl");
        assert_eq!(imported, import(&xml));
        assert_shape(&imported, 3, "C", "4/4", 96);
        // Without a container, the one score in it.
        assert_eq!(import_musicxml(&archive(&[("song.xml", &xml)])).expect("bare").abc, imported.abc);
        let message = refusal(&archive(&[("META-INF/container.xml", container)]));
        assert!(message.contains("does not hold \"score/song.musicxml\""), "{message}");
        let message = refusal(&mxl[..mxl.len() / 2]);
        assert!(message.contains(".mxl"), "{message}");
    }

    #[test]
    fn utf16_text_is_read() {
        let xml = score(&[("Voice", &song())]);
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(import_musicxml(&bytes).expect("utf-16").abc, import(&xml).abc);
    }

    #[test]
    fn unreadable_long_and_empty_files_are_refused() {
        assert!(refusal(b"").contains("empty"));
        assert!(refusal(b"hello").contains("not well-formed"));
        assert!(refusal(b"<html><body/></html>").contains("not a MusicXML score"));
        assert!(refusal(&[0xC3, 0x28, 0x3C]).contains("not UTF-8"));
        let deep = format!("<score-partwise>{}{}</score-partwise>", "<a>".repeat(100_000), "</a>".repeat(100_000));
        assert!(refusal(deep.as_bytes()).contains("nests deeper"));
        let entities =
            "<?xml version=\"1.0\"?><!DOCTYPE score-partwise [<!ENTITY a \"<x/>\">]><score-partwise>&a;</score-partwise>";
        assert!(refusal(entities.as_bytes()).contains("internal subset"));
        assert!(refusal(&vec![b' '; MAX_IMPORT_BYTES + 1]).contains("at most 8 MiB"));
        let rests = vec![[attributes(4, 0, "major", 4, 4), rest(16)].concat()];
        assert!(refusal(score(&[("Melody", &rests)]).as_bytes()).contains("no notes"));
        // 31 bars of 4/4 at 20 BPM: 124 quarter notes, 6:12.
        let mut long = vec![[attributes(4, 0, "major", 4, 4), tempo_mark(20), note('C', 4, 16, "")].concat()];
        long.extend(std::iter::repeat_n(note('C', 4, 16, ""), 30));
        let message = refusal(score(&[("Melody", &long)]).as_bytes());
        assert!(message.contains("lasts 6:12 at 20 BPM"), "{message}");
        let fast = vec![[attributes(4, 0, "major", 4, 4), tempo_mark(999), note('C', 4, 16, "")].concat()];
        assert!(refusal(score(&[("Melody", &fast)]).as_bytes()).contains("999 BPM"));
    }

    #[test]
    fn only_a_doctype_with_an_internal_subset_is_refused() {
        let named = "<?xml version=\"1.0\"?>\n<!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \
             \"http://www.musicxml.org/dtds/partwise.dtd\">\n<score-partwise/>";
        assert!(!declares_entities(named));
        assert!(declares_entities("\u{FEFF}<?xml version=\"1.0\"?><!-- x --><!DOCTYPE a [<!ENTITY e \"<b/>\">]><a/>"));
        assert!(!declares_entities("<!DOCTYPE a SYSTEM \"x[y\"><a>[</a>"));
        assert!(!declares_entities("<a><!DOCTYPE b [ ]></a>"));
        assert!(!declares_entities("<!-- never closed <!DOCTYPE a ["));
    }

    #[test]
    fn hostile_numbers_are_problems_not_panics() {
        for attributes in [
            "<attributes><divisions>0</divisions></attributes>",
            "<attributes><divisions>1e-300</divisions></attributes>",
            "<attributes><divisions>-4</divisions><time><beats>4000000000</beats><beat-type>4</beat-type></time></attributes>",
            "<attributes><key><fifths>99</fifths></key><time><beats>3+x</beats><beat-type>3</beat-type></time></attributes>",
        ] {
            for duration in ["1e308", "-5", "NaN", "99999999999999999999", "4"] {
                let measure = format!(
                    "{attributes}<note><pitch><step>H</step><octave>4</octave></pitch><duration>4</duration></note>\
                     <note><pitch><step>C</step><alter>1e9</alter><octave>99</octave></pitch><duration>4</duration></note>\
                     <note><pitch><step>C</step><octave>4</octave></pitch><duration>{duration}</duration></note>\
                     <backup><duration>1e308</duration></backup>\
                     <harmony><offset>-1e308</offset><root><root-step>C</root-step></root><kind>major</kind></harmony>"
                );
                let _ = import_musicxml(score(&[("Melody", &[measure])]).as_bytes());
            }
        }
    }
}
