//! The few materials the tests of the callers make by: a silent WAV, a grey
//! PNG, a score in YuE2's dialect and what a YuE2 engine says it does. The
//! engines that speak the protocols (fakes of the AI services) are ai-router-core's.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Where the workspace package `apps/ai-types` keeps its generated TypeScript:
/// the files the tests of the crates that own the AI's agreements write.
pub fn ai_types_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ai-types/src")
}

/// A generated TypeScript file is what its test makes: with
/// `AI_ROUTER_WRITE_GENERATED` set the test writes it into `dir`, and either way it
/// fails when the file on disk is not `text`. The one writer the crates that
/// own a generated file share (ai-router-core's `settle_generated` calls it).
// The scans of production code (ai-router-core's `source_scan`) skip what carries this attribute.
#[cfg(any(test, feature = "test-support"))]
pub fn settle_generated(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    if std::env::var_os("AI_ROUTER_WRITE_GENERATED").is_some() {
        std::fs::write(&path, text).unwrap();
    }
    let written = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(written == text, "{file} is not what its test makes: write it again with AI_ROUTER_WRITE_GENERATED=1 and commit it");
}

/// What a YuE2 engine says it does (`GET /api/ai/music`): the length from
/// the lyrics, scores in its ABC dialect, no instrumental of its own, no
/// recording taken.
pub fn yue2_music() -> Value {
    json!({ "length": "lyrics", "max_seconds": 360, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": false, "audio_input": false })
}

/// A short score in YuE2's dialect, with chords: what the mocks write when
/// they are not given one.
pub const SAMPLE_SCORE: &str = "X:1\nT:\nM:4/4\nL:1/16\nQ:1/4=96\nV: Vocal clef=treble name=\"Vocal Melody\" snm=\"Vocal\"\nV: Ins clef=treble name=\"Ins Melody\" snm=\"Inst.\"\nK:C\n% verse\nV: Vocal\n\"C\"C4E4G4E4|\"G\"D4F4G8|\nV: Ins\nZ2|\n% chorus\nV: Vocal\n\"F\"A4G4F4E4|\"C\"C16|\nV: Ins\nZ2|\n";

/// A PCM WAV of `samples` silent 16-bit mono samples at 24 kHz.
pub fn wav_bytes(samples: u32) -> Vec<u8> {
    let data = samples * 2;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&24_000u32.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav.resize(44 + data as usize, 0);
    wav
}

/// A grey `width` × `height` RGB PNG (its pixels stored, not compressed).
pub fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    }
    let mut raw = Vec::new();
    for _ in 0..height {
        raw.push(0);
        raw.extend(std::iter::repeat_n(0x80u8, width as usize * 3));
    }
    // zlib with stored deflate blocks of at most 65535 bytes.
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (index, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(index + 1 == blocks.len()));
        let length = block.len() as u16;
        zlib.extend_from_slice(&length.to_le_bytes());
        zlib.extend_from_slice(&(!length).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}
