//! Standard MIDI files (format 0 and 1) to the import's [`Source`].
//!
//! - The file is read here: the header's ticks per quarter note (SMPTE
//!   frames are refused), each `MTrk` chunk's events with running status,
//!   note-on at velocity 0 as note-off, meta and system-exclusive events
//!   skipped by their lengths. A note still sounding at the end of its track
//!   ends there. A file cut short is refused, not read in part.
//! - A track is one channel of one `MTrk` chunk, so a format 0 file is as
//!   many tracks as it has channels. Track and instrument names are read as
//!   UTF-8 where they are (others are shown with replacement characters).
//! - The melody is the track asked for, else of the tracks off the
//!   percussion channel that play one note at a time, the one with the most
//!   notes among those named for a voice or a melody (`Vocal`, `Melody`,
//!   `Lead`, `歌`, `メロ` …), else among those not in the bass register
//!   (their middle note from C3 up), else among them all. With none playing
//!   one note at a time, the track with the most notes, its top notes.
//! - The tempo is the first set-tempo event; the time signatures and key
//!   signatures make the bars, a change inside a bar taking effect at the
//!   next barline. Markers that name a section start one.

use std::collections::{HashMap, VecDeque};

use super::super::notation::{Key, Meter, Ticks, TICKS_PER_QUARTER};
use super::super::Problem;
use super::{
    check_length, check_size, finish, known_section, refused, tempo, track_info, Imported, RawNote, Source,
    SourceBar, TrackInfo, COMMON_TIME, C_MAJOR,
};

/// The percussion channel (channel 10, from 0).
const DRUMS: u8 = 9;

/// The lowest middle note of a track taken for a melody without a name that
/// says so: C3. A bass line sits below it.
const LOWEST_MELODY: u8 = 48;

/// Reads a standard MIDI file and makes the melody of `track` (an index of
/// [`Imported::tracks`]), or of the track it picks, a dialect score.
pub fn import_midi(bytes: &[u8], track: Option<usize>) -> Result<Imported, Vec<Problem>> {
    check_size(bytes)?;
    let file = read_smf(bytes).map_err(refused)?;
    let scale = TICKS_PER_QUARTER as f64 / f64::from(file.ppq);
    let raw: Vec<Vec<RawNote>> = file
        .voices
        .iter()
        .map(|voice| {
            voice
                .notes
                .iter()
                .map(|&(on, off, pitch)| RawNote { onset: on as f64 * scale, end: off as f64 * scale, pitch })
                .collect()
        })
        .collect();
    let tracks: Vec<TrackInfo> = file
        .voices
        .iter()
        .zip(&raw)
        .enumerate()
        .map(|(index, (voice, notes))| track_info(index, voice.name.clone(), notes, voice.channel == DRUMS))
        .collect();
    let mut warnings = Vec::new();
    let chosen = choose(&tracks, &raw, track, &mut warnings)?;

    let mut tempos: Vec<(u64, u32)> = file.tempos.iter().copied().filter(|&(_, micros)| micros > 0).collect();
    tempos.sort_by_key(|&(tick, _)| tick);
    let bpm = tempo(tempos.first().map(|&(_, micros)| 60e6 / f64::from(micros)), &mut warnings)?;
    if tempos.iter().any(|&(_, micros)| (60e6 / f64::from(micros)).round() != f64::from(bpm)) {
        warnings.push(format!("the tempo changes in the file; the score keeps {bpm} BPM throughout"));
    }
    // The music ends with the last note of any track.
    let end = raw.iter().flatten().map(|note| note.end).fold(0.0, f64::max);
    check_length(end / TICKS_PER_QUARTER as f64, bpm)?;
    let (bars, starts) = bars(&file, scale, end, &mut warnings);
    let sections = file
        .markers
        .iter()
        .filter(|(_, text)| known_section(text).is_some())
        .map(|(tick, text)| {
            let at = *tick as f64 * scale;
            (starts.partition_point(|&start| start as f64 <= at + 0.5).saturating_sub(1), Some(text.clone()))
        })
        .collect();
    let source = Source {
        bpm,
        bars,
        sections,
        notes: raw[chosen].clone(),
        chords: Vec::new(),
        syllables: Vec::new(),
        warnings,
    };
    finish(source, file.voices[chosen].name.clone(), tracks)
}

/// The track that becomes the melody.
fn choose(
    tracks: &[TrackInfo],
    raw: &[Vec<RawNote>],
    asked: Option<usize>,
    warnings: &mut Vec<String>,
) -> Result<usize, Vec<Problem>> {
    if tracks.is_empty() {
        return Err(refused("the file has no notes"));
    }
    if let Some(index) = asked {
        let Some(track) = tracks.get(index) else {
            return Err(refused(format!(
                "there is no track {index}: the file has {} tracks with notes, 0 to {}",
                tracks.len(),
                tracks.len() - 1
            )));
        };
        if track.percussion {
            warnings.push(format!("track {index} is on the percussion channel; its notes are drum sounds"));
        }
        if track.polyphonic {
            warnings.push(format!("track {index} plays several notes at once; its top notes are the melody"));
        }
        return Ok(index);
    }
    let pitched: Vec<usize> = (0..tracks.len()).filter(|&index| !tracks[index].percussion).collect();
    if pitched.is_empty() {
        return Err(refused("the file has notes only on the percussion channel"));
    }
    let melodic: Vec<usize> = pitched.iter().copied().filter(|&index| !tracks[index].polyphonic).collect();
    let named: Vec<usize> = melodic.iter().copied().filter(|&index| sung(&tracks[index].name)).collect();
    let upper: Vec<usize> =
        melodic.iter().copied().filter(|&index| middle_pitch(&raw[index]) >= LOWEST_MELODY).collect();
    let candidates = [&named, &upper, &melodic, &pitched].into_iter().find(|list| !list.is_empty()).unwrap_or(&pitched);
    let chosen = candidates
        .iter()
        .copied()
        .max_by_key(|&index| (tracks[index].notes, std::cmp::Reverse(index)))
        .unwrap_or(pitched[0]);
    if melodic.is_empty() {
        warnings.push(format!(
            "every track plays several notes at once; the top notes of track {chosen} are the melody"
        ));
    }
    if pitched.len() > 1 {
        warnings.push(format!(
            "track {chosen} ({}) of the {} tracks with notes was taken as the melody; ask for another by its index",
            tracks[chosen].name,
            tracks.len()
        ));
    }
    Ok(chosen)
}

/// A track name that says it is sung or carries the melody.
fn sung(name: &str) -> bool {
    let name = name.to_lowercase();
    ["vocal", "voice", "vox", "melody", "lead", "sing", "歌", "メロ", "ボーカル", "ヴォーカル", "主旋律"]
        .iter()
        .any(|word| name.contains(word))
}

/// The middle pitch of a track's notes.
fn middle_pitch(notes: &[RawNote]) -> u8 {
    let mut pitches: Vec<u8> = notes.iter().map(|note| note.pitch).collect();
    pitches.sort_unstable();
    pitches.get(pitches.len() / 2).copied().unwrap_or(0)
}

/// The bars to `end` (ticks of the score) and where each starts: 4/4 in C
/// until the file says otherwise.
fn bars(file: &Smf, scale: f64, end: f64, warnings: &mut Vec<String>) -> (Vec<SourceBar>, Vec<Ticks>) {
    let mut odd = 0;
    let mut meters: Vec<(f64, Meter)> = Vec::new();
    for &(tick, beats, power) in &file.meters {
        // A sixty-fourth note at most: finer is no song's meter.
        if beats == 0 || power > 6 {
            odd += 1;
            continue;
        }
        meters.push((tick as f64 * scale, Meter { beats: u32::from(beats), unit: 1 << power }));
    }
    meters.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut keys: Vec<(f64, Key)> = Vec::new();
    for &(tick, fifths, minor) in &file.keys {
        match Key::from_fifths(fifths, minor) {
            Some(key) => keys.push((tick as f64 * scale, key)),
            None => odd += 1,
        }
    }
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut meter, mut key) = (COMMON_TIME, C_MAJOR);
    let (mut next_meter, mut next_key) = (0, 0);
    let mut bars = Vec::new();
    let mut starts = Vec::new();
    let mut at: Ticks = 0;
    let mut previous: Ticks = 0;
    let mut moved = false;
    while bars.is_empty() || (at as f64) < end {
        let here = at as f64 + 0.5;
        while let Some(&(time, next)) = meters.get(next_meter).filter(|(time, _)| *time <= here) {
            moved |= time > previous as f64 + 0.5 && time < at as f64 - 0.5;
            meter = next;
            next_meter += 1;
        }
        while let Some(&(_, next)) = keys.get(next_key).filter(|(time, _)| *time <= here) {
            key = next;
            next_key += 1;
        }
        bars.push(SourceBar { meter, key });
        starts.push(at);
        previous = at;
        at += meter.ticks();
    }
    if moved {
        warnings.push("a time signature change inside a bar takes effect at the next barline".into());
    }
    if odd > 0 {
        warnings.push(format!("{odd} time or key signatures the dialect cannot write were left out"));
    }
    (bars, starts)
}

/// A standard MIDI file, read.
struct Smf {
    /// Ticks per quarter note.
    ppq: u16,
    voices: Vec<MidiVoice>,
    /// Set-tempo events: tick, microseconds per quarter note.
    tempos: Vec<(u64, u32)>,
    /// Time signatures: tick, numerator, the denominator's power of two.
    meters: Vec<(u64, u8, u8)>,
    /// Key signatures: tick, sharps (or flats, negative), minor.
    keys: Vec<(u64, i8, bool)>,
    markers: Vec<(u64, String)>,
}

/// One channel of one track.
struct MidiVoice {
    name: String,
    channel: u8,
    /// On, off and key number, by onset.
    notes: Vec<(u64, u64, u8)>,
}

/// A cursor over bytes.
struct Bytes<'a> {
    data: &'a [u8],
    at: usize,
}

const CUT: &str = "an event is cut off by the end of the track";

impl<'a> Bytes<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], &'static str> {
        let end = self.at.checked_add(length).ok_or(CUT)?;
        let slice = self.data.get(self.at..end).ok_or(CUT)?;
        self.at = end;
        Ok(slice)
    }

    fn byte(&mut self) -> Result<u8, &'static str> {
        Ok(self.take(1)?[0])
    }

    fn data_byte(&mut self) -> Result<u8, &'static str> {
        let byte = self.byte()?;
        if byte >= 0x80 {
            return Err("a note or controller value is out of range");
        }
        Ok(byte)
    }

    fn u32(&mut self) -> Result<u32, &'static str> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// A variable-length quantity: at most four bytes, seven bits each.
    fn vlq(&mut self) -> Result<u32, &'static str> {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self.byte()?;
            value = (value << 7) | u32::from(byte & 0x7F);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("a variable-length number is longer than four bytes")
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }
}

fn read_smf(bytes: &[u8]) -> Result<Smf, String> {
    let mut reader = Bytes { data: bytes, at: 0 };
    if reader.take(4) != Ok(b"MThd".as_slice()) {
        return Err("the file is not a standard MIDI file (it does not start with MThd)".into());
    }
    let length = reader.u32().map_err(|_| "the file is truncated in its header")? as usize;
    let header = reader.take(length).map_err(|_| "the file is truncated in its header")?;
    if header.len() < 6 {
        return Err("the MIDI header is too short".into());
    }
    let format = u16::from_be_bytes([header[0], header[1]]);
    let declared = usize::from(u16::from_be_bytes([header[2], header[3]]));
    let division = u16::from_be_bytes([header[4], header[5]]);
    match format {
        0 | 1 => {}
        2 => return Err("format 2 MIDI (independent patterns) is not read; export format 0 or 1".into()),
        _ => return Err(format!("MIDI format {format} is not a standard one")),
    }
    if division & 0x8000 != 0 {
        return Err("the file counts time in SMPTE frames; export it with ticks per quarter note".into());
    }
    if division == 0 {
        return Err("the header gives 0 ticks per quarter note".into());
    }
    let mut smf = Smf {
        ppq: division,
        voices: Vec::new(),
        tempos: Vec::new(),
        meters: Vec::new(),
        keys: Vec::new(),
        markers: Vec::new(),
    };
    let mut read = 0;
    while read < declared && reader.remaining() > 0 {
        let cut = |_| format!("the file is truncated: track {read} is cut off");
        let id = reader.take(4).map_err(cut)?;
        let length = reader.u32().map_err(cut)? as usize;
        let data = reader.take(length).map_err(cut)?;
        if id == b"MTrk" {
            read_track(data, &mut smf).map_err(|error| format!("track {read} is damaged: {error}"))?;
            read += 1;
        }
    }
    if read < declared {
        return Err(format!("the file is truncated: the header declares {declared} tracks and {read} are there"));
    }
    Ok(smf)
}

/// One `MTrk` chunk's events.
fn read_track(data: &[u8], smf: &mut Smf) -> Result<(), &'static str> {
    let mut reader = Bytes { data, at: 0 };
    let mut tick: u64 = 0;
    let mut running: Option<u8> = None;
    let mut open: HashMap<(u8, u8), VecDeque<u64>> = HashMap::new();
    let mut notes: [Vec<(u64, u64, u8)>; 16] = Default::default();
    let mut name: Option<String> = None;
    let mut instrument: Option<String> = None;
    while reader.remaining() > 0 {
        tick += u64::from(reader.vlq()?);
        let status = match reader.data.get(reader.at) {
            Some(&byte) if byte >= 0x80 => {
                reader.at += 1;
                byte
            }
            Some(_) => running.ok_or("a data byte comes without a status")?,
            None => return Err(CUT),
        };
        match status {
            0xFF => {
                let kind = reader.byte()?;
                let length = reader.vlq()? as usize;
                let payload = reader.take(length)?;
                match kind {
                    0x2F => break,
                    0x51 if payload.len() >= 3 => {
                        smf.tempos.push((tick, u32::from_be_bytes([0, payload[0], payload[1], payload[2]])));
                    }
                    0x58 if payload.len() >= 2 => smf.meters.push((tick, payload[0], payload[1])),
                    0x59 if payload.len() >= 2 => smf.keys.push((tick, payload[0] as i8, payload[1] == 1)),
                    0x03 if name.is_none() => name = Some(text(payload)),
                    0x04 if instrument.is_none() => instrument = Some(text(payload)),
                    0x06 => smf.markers.push((tick, text(payload))),
                    _ => {}
                }
            }
            0xF0 | 0xF7 => {
                let length = reader.vlq()? as usize;
                reader.take(length)?;
            }
            0x80..=0xEF => {
                running = Some(status);
                let channel = status & 0x0F;
                let key = reader.data_byte()?;
                let value = if matches!(status & 0xF0, 0xC0 | 0xD0) { 0 } else { reader.data_byte()? };
                match status & 0xF0 {
                    0x90 if value > 0 => open.entry((channel, key)).or_default().push_back(tick),
                    0x80 | 0x90 => {
                        if let Some(on) = open.get_mut(&(channel, key)).and_then(VecDeque::pop_front) {
                            if tick > on {
                                notes[usize::from(channel)].push((on, tick, key));
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => return Err("a status byte that is not a MIDI file event"),
        }
    }
    // Notes still sounding end with the track.
    for ((channel, key), ons) in open {
        for on in ons.into_iter().filter(|&on| tick > on) {
            notes[usize::from(channel)].push((on, tick, key));
        }
    }
    let name = name.or(instrument).filter(|name| !name.is_empty());
    let channels = notes.iter().filter(|notes| !notes.is_empty()).count();
    for (channel, mut notes) in notes.into_iter().enumerate().filter(|(_, notes)| !notes.is_empty()) {
        notes.sort_unstable();
        let number = channel + 1;
        let name = match &name {
            Some(name) if channels > 1 => format!("{name} (channel {number})"),
            Some(name) => name.clone(),
            None => format!("channel {number}"),
        };
        smf.voices.push(MidiVoice { name, channel: channel as u8, notes });
    }
    Ok(())
}

/// A meta event's text, its control characters dropped.
fn text(payload: &[u8]) -> String {
    String::from_utf8_lossy(payload).chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::super::assert_shape;
    use super::*;
    use crate::music_score::fixtures::header;
    use crate::music_score::{parse, ProblemCode};

    fn vlq(value: u32) -> Vec<u8> {
        let mut bytes = vec![(value & 0x7F) as u8];
        let mut rest = value >> 7;
        while rest > 0 {
            bytes.insert(0, (rest & 0x7F) as u8 | 0x80);
            rest >>= 7;
        }
        bytes
    }

    /// An `MTrk` chunk of (delta, event bytes), ended with End of Track.
    fn track(events: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (delta, event) in events {
            body.extend(vlq(*delta));
            body.extend(event);
        }
        body.extend([0x00, 0xFF, 0x2F, 0x00]);
        let mut chunk = b"MTrk".to_vec();
        chunk.extend(u32::try_from(body.len()).expect("length").to_be_bytes());
        chunk.extend(body);
        chunk
    }

    fn smf(format: u16, division: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = b"MThd\x00\x00\x00\x06".to_vec();
        bytes.extend(format.to_be_bytes());
        bytes.extend(u16::try_from(tracks.len()).expect("tracks").to_be_bytes());
        bytes.extend(division.to_be_bytes());
        for track in tracks {
            bytes.extend(track);
        }
        bytes
    }

    fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
        let mut event = vec![0xFF, kind];
        event.extend(vlq(u32::try_from(data.len()).expect("length")));
        event.extend(data);
        event
    }

    fn set_tempo(bpm: u32) -> Vec<u8> {
        let micros = 60_000_000 / bpm;
        meta(0x51, &micros.to_be_bytes()[1..])
    }

    /// One quarter note after another on channel 0, note-off by note-off.
    fn line(pitches: &[u8], ppq: u32) -> Vec<(u32, Vec<u8>)> {
        pitches.iter().flat_map(|&pitch| [(0, vec![0x90, pitch, 100]), (ppq, vec![0x80, pitch, 64])]).collect()
    }

    fn import(bytes: &[u8], track: Option<usize>) -> Imported {
        match import_midi(bytes, track) {
            Ok(imported) => {
                assert!(parse(&imported.abc).is_ok(), "{}", imported.abc);
                imported
            }
            Err(problems) => panic!("{problems:#?}"),
        }
    }

    fn refusal(bytes: &[u8], track: Option<usize>) -> String {
        match import_midi(bytes, track) {
            Ok(imported) => panic!("imported:\n{}", imported.abc),
            Err(problems) => {
                assert_eq!((problems.len(), problems[0].code), (1, ProblemCode::Import));
                problems[0].message.clone()
            }
        }
    }

    /// Format 0 at 480 ticks a quarter, 100 BPM, 3/4 in G: a melody on
    /// channel 1 with velocity-0 note-offs and running status, a G major
    /// chord held on channel 2 for each bar.
    fn waltz() -> Vec<u8> {
        let chord_on = |status: u8| vec![(0, vec![status, 43, 90]), (0, vec![47, 90]), (0, vec![50, 90])];
        let chord_off = vec![(0, vec![0x81, 43, 64]), (0, vec![47, 64]), (0, vec![50, 64])];
        let mut events = vec![
            (0, meta(0x03, b"Song")),
            (0, set_tempo(100)),
            (0, meta(0x58, &[3, 2, 24, 8])),
            (0, meta(0x59, &[1, 0])),
        ];
        events.extend(chord_on(0x91));
        events.extend([
            (0, vec![0x90, 74, 100]),
            (480, vec![74, 0]),
            (0, vec![76, 100]),
            (480, vec![0x80, 76, 64]),
            (0, vec![0x90, 78, 100]),
            (480, vec![78, 0]),
        ]);
        events.extend(chord_off.clone());
        events.extend(chord_on(0x91));
        events.extend([(0, vec![0x90, 79, 100]), (1440, vec![79, 0])]);
        events.extend(chord_off);
        smf(0, 480, &[track(&events)])
    }

    #[test]
    fn a_format_0_file_is_one_track_per_channel() {
        let imported = import(&waltz(), None);
        let expected = format!("{}% verse\nV: Vocal\nd8e8f8|g24|\nV: Ins\nZ2|\n", header("3/4", 32, 100, "G"));
        assert_eq!(imported.abc, expected);
        assert_eq!(imported.source_part, "Song (channel 1)");
        assert_eq!(
            imported.tracks,
            vec![
                TrackInfo { index: 0, name: "Song (channel 1)".into(), notes: 4, polyphonic: false, percussion: false },
                TrackInfo { index: 1, name: "Song (channel 2)".into(), notes: 6, polyphonic: true, percussion: false },
            ]
        );
        assert_shape(&imported, 2, "G", "3/4", 100);
        assert_eq!(imported.lyrics_draft, None);
        assert_eq!(imported.warnings.len(), 1, "{:?}", imported.warnings);
        assert!(imported.warnings[0].contains("track 0 (Song (channel 1)) of the 2 tracks"));
    }

    #[test]
    fn a_chord_track_asked_for_gives_its_top_notes() {
        let imported = import(&waltz(), Some(1));
        assert_eq!(parse(&imported.abc).expect("score").vocal.events(), vec![(0, 50, 768), (768, 50, 768)]);
        assert!(imported.warnings.iter().any(|w| w.contains("several notes at once")), "{:?}", imported.warnings);
        assert_shape(&imported, 2, "G", "3/4", 100);
        let message = refusal(&waltz(), Some(5));
        assert_eq!(message, "there is no track 5: the file has 2 tracks with notes, 0 to 1");
    }

    /// Format 1 at 96 ticks a quarter: a conductor track, a bass line with
    /// more notes, the lead vocal and drums.
    fn band() -> Vec<u8> {
        band_named("Bass", "Lead Vocal")
    }

    fn conductor() -> Vec<u8> {
        track(&[(0, set_tempo(120)), (0, meta(0x58, &[4, 2, 24, 8])), (0, meta(0x06, b"Chorus"))])
    }

    fn band_named(bass_name: &str, vocal_name: &str) -> Vec<u8> {
        let mut bass = vec![(0, meta(0x03, bass_name.as_bytes()))];
        bass.extend(line(&[36, 36, 43, 43, 41, 41, 43, 43], 96));
        let mut vocal = vec![(0, meta(0x03, vocal_name.as_bytes()))];
        vocal.extend(line(&[72, 74, 76, 77], 96));
        let drums: Vec<(u32, Vec<u8>)> =
            (0..12).flat_map(|_| [(0, vec![0x99, 36, 100]), (32, vec![0x89, 36, 0])]).collect();
        smf(1, 96, &[conductor(), track(&bass), track(&vocal), track(&drums)])
    }

    #[test]
    fn the_melody_is_the_track_named_for_it_before_the_one_with_more_notes() {
        let imported = import(&band(), None);
        assert_eq!(imported.source_part, "Lead Vocal");
        let names: Vec<_> = imported.tracks.iter().map(|t| (t.name.as_str(), t.notes, t.percussion)).collect();
        assert_eq!(names, vec![("Bass", 8, false), ("Lead Vocal", 4, false), ("channel 10", 12, true)]);
        assert!(imported.abc.contains("% chorus\nV: Vocal\nc8d8e8f8|Z|\n"), "{}", imported.abc);
        assert_shape(&imported, 2, "C", "4/4", 120);
        // Asked for, the bass line it is.
        let bass = import(&band(), Some(0));
        assert_eq!(parse(&bass.abc).expect("score").vocal.notes.len(), 8);
        assert_shape(&bass, 2, "C", "4/4", 120);
        // Unnamed, the bass line is passed over for its register.
        let imported = import(&band_named("Low", "Track 2"), None);
        assert_eq!(imported.source_part, "Track 2");
        assert_shape(&imported, 2, "C", "4/4", 120);
    }

    #[test]
    fn overlapping_notes_in_one_track_give_the_top_note() {
        // C-E-G struck together, then a legato line whose notes overlap by
        // a little.
        let events = vec![
            (0, vec![0x90, 60, 90]),
            (0, vec![64, 90]),
            (0, vec![67, 90]),
            (480, vec![60, 0]),
            (0, vec![64, 0]),
            (0, vec![67, 0]),
            (0, vec![0x90, 65, 90]),
            (470, vec![0x90, 64, 90]),
            (10, vec![0x80, 65, 0]),
            (470, vec![0x90, 62, 90]),
            (10, vec![0x80, 64, 0]),
            (470, vec![0x80, 62, 0]),
        ];
        let imported = import(&smf(0, 480, &[track(&events)]), None);
        assert_eq!(
            parse(&imported.abc).expect("score").vocal.events(),
            vec![(0, 67, 256), (256, 65, 256), (512, 64, 256), (768, 62, 256)]
        );
        assert!(imported.warnings.iter().any(|w| w.contains("no tempo")), "{:?}", imported.warnings);
        assert_shape(&imported, 1, "C", "4/4", 120);
    }

    #[test]
    fn time_and_key_signature_changes_start_new_groups() {
        let events = vec![
            (0, meta(0x58, &[4, 2, 24, 8])),
            (0, vec![0x90, 60, 100]),
            (384, vec![0x80, 60, 0]),
            (0, meta(0x58, &[3, 2, 24, 8])),
            (0, meta(0x59, &[0xFF, 0])),
            (0, vec![0x90, 70, 100]),
            (288, vec![0x80, 70, 0]),
            (0, vec![0x90, 65, 100]),
            // 2/4 in the middle of a 3/4 bar: from the next barline.
            (96, meta(0x58, &[2, 2, 24, 8])),
            (192, vec![0x80, 65, 0]),
            (0, vec![0x90, 67, 100]),
            (192, vec![0x80, 67, 0]),
        ];
        let imported = import(&smf(0, 96, &[track(&events)]), None);
        assert_shape(&imported, 4, "C", "4/4", 120);
        assert!(imported.abc.contains("\nV: Vocal\nC32|\nV: Ins\nZ|\n"), "{}", imported.abc);
        assert!(imported.abc.contains("\nV: Vocal\nM:3/4\nK:F\nB24|F24|\nV: Ins\nM:3/4\nK:F\nZ2|\n"), "{}", imported.abc);
        assert!(imported.abc.contains("\nV: Vocal\nM:2/4\nG16|\nV: Ins\nM:2/4\nZ|\n"), "{}", imported.abc);
        assert!(imported.warnings.iter().any(|w| w.contains("next barline")), "{:?}", imported.warnings);
    }

    #[test]
    fn smpte_truncated_and_odd_files_are_refused() {
        let mut smpte = waltz();
        smpte[12..14].copy_from_slice(&0xE728u16.to_be_bytes());
        assert!(refusal(&smpte, None).contains("SMPTE"));
        let file = waltz();
        assert!(refusal(&file[..file.len() - 10], None).contains("truncated"));
        let mut missing = band();
        missing.truncate(14 + conductor().len());
        assert!(refusal(&missing, None).contains("declares 4 tracks and 1 are there"));
        let mut format_2 = waltz();
        format_2[9] = 2;
        assert!(refusal(&format_2, None).contains("format 2"));
        assert!(refusal(b"RIFF0000RMID", None).contains("not a standard MIDI file"));
        assert!(refusal(b"", None).contains("empty"));
        let drums = smf(0, 96, &[track(&[(0, vec![0x99, 36, 100]), (96, vec![0x89, 36, 0])])]);
        assert!(refusal(&drums, None).contains("only on the percussion channel"));
        assert!(refusal(&smf(1, 96, &[track(&[(0, set_tempo(120))])]), None).contains("no notes"));
        // A data byte before any status.
        assert!(refusal(&smf(0, 96, &[track(&[(0, vec![60, 100])])]), None).contains("without a status"));
    }

    #[test]
    fn music_longer_than_six_minutes_is_refused_with_its_length() {
        // One note of 400 quarter notes at 60 BPM.
        let events = vec![(0, set_tempo(60)), (0, vec![0x90, 60, 100]), (400 * 96, vec![0x80, 60, 0])];
        let message = refusal(&smf(0, 96, &[track(&events)]), None);
        assert!(message.contains("lasts 6:40 at 60 BPM"), "{message}");
        // A note left on to a far end of the track.
        let events = vec![(0, vec![0x90, 60, 100]), (0x0FFF_FFFF, meta(0x01, b"end"))];
        assert!(refusal(&smf(0, 1, &[track(&events)]), None).contains("over 100 hours"));
    }

    #[test]
    fn hostile_bytes_are_problems_not_panics() {
        let file = band();
        for cut in 0..file.len() {
            let _ = import_midi(&file[..cut], None);
        }
        let mut flipped = band();
        for at in (14..flipped.len()).step_by(7) {
            flipped[at] ^= 0xA5;
            let _ = import_midi(&flipped, None);
        }
        // A meta length past the end, a huge variable-length number.
        let _ = import_midi(&smf(0, 96, &[track(&[(0, vec![0xFF, 0x03, 0x8F, 0xFF, 0xFF, 0x7F])])]), None);
        let _ = import_midi(&smf(0, 96, &[track(&[(0, vec![0xFF, 0x58, 4, 0, 255, 0, 0])])]), None);
        let mut header = b"MThd\xFF\xFF\xFF\xFF".to_vec();
        header.extend([0; 6]);
        let _ = import_midi(&header, None);
    }
}
