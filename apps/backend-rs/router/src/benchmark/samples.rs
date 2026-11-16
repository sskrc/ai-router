//! What a measurement is given to work on, made here when it is needed, so
//! that no sample file is part of the repository (the old benchmark carried a
//! 960x540 photograph, a 1280x810 one and a 33-second MP3 in the other
//! repository's `benchmarks/`). Everything is the same bytes every time, so two
//! rows are given the same work.
//!
//! What this is not: a real photograph, a real face or a real voice. Each engine
//! runs its whole pass over what it is given, so the time it takes is its own,
//! but a picture without a face skips what an engine does for a face it found,
//! and sound that is not speech may be passed over sooner than speech would be
//! (benchmarks-2026-11-16.md, "見られなかったこと").
//!
//! The pictures are PNGs written here with stored (uncompressed) deflate blocks:
//! the router reads no picture itself (`guards`: only `ai_router_image` uses the
//! `image` crate), and these are bytes it made, not a stranger's.

use std::f64::consts::PI;

/// The seconds of sound the transcription is given.
pub const TRANSCRIPTION_SECONDS: u32 = 30;
/// The seconds of sound the separation is given: the old benchmark's.
pub const SEPARATION_SECONDS: u32 = 30;

// ------------------------------------------------------------------- PNG

fn crc32(bytes: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|n| {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        c
    });
    !bytes.iter().fold(!0u32, |crc, byte| table[((crc ^ u32::from(*byte)) & 0xFF) as usize] ^ (crc >> 8))
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in bytes.chunks(5_552) {
        for byte in chunk {
            a += u32::from(*byte);
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// An 8-bit PNG: `channels` 1 (grey) or 3 (RGB), `pixels` row by row.
fn png(width: u32, height: u32, channels: usize, pixels: &[u8]) -> Vec<u8> {
    debug_assert_eq!(pixels.len(), width as usize * height as usize * channels);
    let mut raw = Vec::with_capacity(pixels.len() + height as usize);
    for row in pixels.chunks(width as usize * channels) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (index, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(index + 1 == blocks.len()));
        zlib.extend_from_slice(&(block.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, if channels == 1 { 0 } else { 2 }, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

// ------------------------------------------------------------------ text

/// A 5x7 face for the letters and digits of the sample's two lines.
fn glyph(ch: char) -> [&'static str; 7] {
    match ch {
        'A' => [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'B' => ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
        'C' => [".###.", "#...#", "#....", "#....", "#....", "#...#", ".###."],
        'E' => ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
        'H' => ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'I' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "#####"],
        'K' => ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"],
        'M' => ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
        'N' => ["#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#"],
        'O' => [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'R' => ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
        'S' => [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
        'T' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
        'U' => ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        '0' => [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
        '2' => [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
        '6' => ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."],
        _ => ["....."; 7],
    }
}

const TEXT_SCALE: usize = 8;
const TEXT_LINES: [&str; 2] = ["AI ROUTER BENCHMARK", "OCR TEST 2026"];

/// The OCR's picture: 960x540, two lines of large black capitals on white.
pub fn ocr_png() -> Vec<u8> {
    let (width, height) = (960usize, 540usize);
    let mut pixels = vec![255u8; width * height];
    for (line, text) in TEXT_LINES.iter().enumerate() {
        let advance = 6 * TEXT_SCALE;
        let left = (width - text.chars().count() * advance + TEXT_SCALE) / 2;
        let top = 150 + line * 150;
        for (position, ch) in text.chars().enumerate() {
            for (row, bits) in glyph(ch).iter().enumerate() {
                for (column, bit) in bits.bytes().enumerate() {
                    if bit != b'#' {
                        continue;
                    }
                    for dy in 0..TEXT_SCALE {
                        let y = top + row * TEXT_SCALE + dy;
                        let x = left + position * advance + column * TEXT_SCALE;
                        pixels[y * width + x..y * width + x + TEXT_SCALE].fill(0);
                    }
                }
            }
        }
    }
    png(width as u32, height as u32, 1, &pixels)
}

// -------------------------------------------------------------- pictures

/// The faces' picture: 640x640, a drawn face on a pale ground. It is not a
/// photograph: a detector may find nothing in it, and the time is the
/// detector's pass over a picture all the same.
pub fn face_png() -> Vec<u8> {
    let size = 640usize;
    let mut pixels = vec![0u8; size * size * 3];
    let inside = |x: f64, y: f64, cx: f64, cy: f64, rx: f64, ry: f64| ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0;
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f64, y as f64);
            let mut color = [196u8, 218, 236];
            if inside(fx, fy, 320.0, 330.0, 190.0, 240.0) {
                color = [233, 190, 160];
            }
            if inside(fx, fy, 245.0, 270.0, 30.0, 18.0) || inside(fx, fy, 395.0, 270.0, 30.0, 18.0) {
                color = [250, 250, 250];
            }
            if inside(fx, fy, 245.0, 270.0, 12.0, 12.0) || inside(fx, fy, 395.0, 270.0, 12.0, 12.0) {
                color = [40, 30, 25];
            }
            if inside(fx, fy, 320.0, 420.0, 70.0, 22.0) && fy >= 420.0 {
                color = [150, 60, 60];
            }
            if inside(fx, fy, 320.0, 340.0, 12.0, 38.0) {
                color = [205, 160, 132];
            }
            pixels[(y * size + x) * 3..(y * size + x) * 3 + 3].copy_from_slice(&color);
        }
    }
    png(size as u32, size as u32, 3, &pixels)
}

/// The mesh's picture: 512x512, one lit sphere on a grey ground, the kind of
/// picture of a single object a 3D engine is given.
pub fn mesh_png() -> Vec<u8> {
    let size = 512usize;
    let mut pixels = vec![128u8; size * size * 3];
    let (center, radius) = (256.0f64, 170.0f64);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = ((x as f64 - center) / radius, (y as f64 - center) / radius);
            let flat = dx * dx + dy * dy;
            if flat > 1.0 {
                continue;
            }
            let dz = (1.0 - flat).sqrt();
            let light = ((-0.4 * dx - 0.5 * dy + 0.77 * dz).max(0.0) * 0.8 + 0.2).min(1.0);
            let color = [(220.0 * light) as u8, (70.0 * light) as u8, (60.0 * light) as u8];
            pixels[(y * size + x) * 3..(y * size + x) * 3 + 3].copy_from_slice(&color);
        }
    }
    png(size as u32, size as u32, 3, &pixels)
}

// ----------------------------------------------------------------- sound

/// A 16-bit PCM WAV of `samples` (interleaved when there are two channels).
fn wav(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// A cheap noise that is the same every time: -1 to 1.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as f64 / f64::from(1u32 << 31)) * 2.0 - 1.0
    }
}

/// The transcription's sound: [`TRANSCRIPTION_SECONDS`] of 16 kHz mono, a
/// voice-like buzz (a 120 Hz tone with its overtones) that swells and falls
/// about four times a second like syllables, with a little noise. It is not
/// speech: an engine may say nothing for it.
pub fn transcription_wav() -> Vec<u8> {
    let rate = 16_000u32;
    let mut noise = Noise(7);
    let samples: Vec<i16> = (0..rate * TRANSCRIPTION_SECONDS)
        .map(|n| {
            let t = f64::from(n) / f64::from(rate);
            let voice: f64 = (1..=6).map(|harmonic| (2.0 * PI * 120.0 * f64::from(harmonic) * t).sin() / f64::from(harmonic)).sum();
            let syllable = 0.5 + 0.5 * (2.0 * PI * 4.0 * t).sin();
            ((voice * syllable * 0.25 + noise.next() * 0.02) * f64::from(i16::MAX)) as i16
        })
        .collect();
    wav(1, rate, &samples)
}

/// The separation's sound: [`SEPARATION_SECONDS`] of 44.1 kHz stereo (the form the engine takes,
/// docs/ai-service-protocols.md), a 220 Hz tone and a 330 Hz tone with a little noise, as the old
/// benchmark made it.
pub fn separation_wav() -> Vec<u8> {
    let rate = 44_100u32;
    let mut noise = Noise(11);
    let mut samples = Vec::with_capacity((rate * SEPARATION_SECONDS * 2) as usize);
    for n in 0..rate * SEPARATION_SECONDS {
        let t = f64::from(n) / f64::from(rate);
        let (low, high) = ((2.0 * PI * 220.0 * t).sin(), (2.0 * PI * 330.0 * t).sin());
        let hiss = noise.next() * 0.02;
        samples.push(((0.6 * low + 0.3 * high + hiss) * 0.5 * f64::from(i16::MAX)) as i16);
        samples.push(((0.3 * low + 0.6 * high + hiss) * 0.5 * f64::from(i16::MAX)) as i16);
    }
    wav(2, rate, &samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every chunk of a PNG has the CRC the format says, the sides are the ones asked for, and
    /// the image data inflates to what was drawn (the stored blocks and the Adler sum).
    fn check_png(bytes: &[u8], width: u32, height: u32, channels: usize) {
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let mut at = 8;
        let mut data = Vec::new();
        let mut seen = Vec::new();
        while at < bytes.len() {
            let length = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            let body = &bytes[at + 4..at + 8 + length];
            let crc = u32::from_be_bytes(bytes[at + 8 + length..at + 12 + length].try_into().unwrap());
            assert_eq!(crc32(body), crc, "the CRC of {}", String::from_utf8_lossy(&body[..4]));
            seen.push(String::from_utf8_lossy(&body[..4]).to_string());
            if &body[..4] == b"IHDR" {
                assert_eq!((u32::from_be_bytes(body[4..8].try_into().unwrap()), u32::from_be_bytes(body[8..12].try_into().unwrap())), (width, height));
            }
            if &body[..4] == b"IDAT" {
                data.extend_from_slice(&body[4..]);
            }
            at += 12 + length;
        }
        assert_eq!(seen, ["IHDR", "IDAT", "IEND"]);
        // Unwrap the zlib stream of stored blocks.
        assert_eq!(&data[..2], &[0x78, 0x01]);
        let (mut at, mut raw) = (2, Vec::new());
        loop {
            let last = data[at] == 1;
            let length = u16::from_le_bytes([data[at + 1], data[at + 2]]) as usize;
            assert_eq!(u16::from_le_bytes([data[at + 3], data[at + 4]]), !(length as u16));
            raw.extend_from_slice(&data[at + 5..at + 5 + length]);
            at += 5 + length;
            if last {
                break;
            }
        }
        assert_eq!(u32::from_be_bytes(data[at..at + 4].try_into().unwrap()), adler32(&raw));
        assert_eq!(raw.len(), (width as usize * channels + 1) * height as usize);
    }

    #[test]
    fn the_pictures_are_well_formed_pngs() {
        check_png(&ocr_png(), 960, 540, 1);
        check_png(&face_png(), 640, 640, 3);
        check_png(&mesh_png(), 512, 512, 3);
    }

    /// The known values of the two sums, so the PNGs above are not checked against themselves only.
    #[test]
    fn the_sums_are_the_formats() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn the_text_is_drawn_black_on_white() {
        let bytes = ocr_png();
        let text_ink = bytes.len();
        assert!(text_ink > 500_000, "stored, not compressed");
        // The first line has ink in it: count the black pixels of the raw data.
        let blank = png(960, 540, 1, &vec![255u8; 960 * 540]);
        assert_eq!(bytes.len(), blank.len(), "the same size, only other bytes");
        assert_ne!(bytes, blank);
    }

    #[test]
    fn the_sounds_are_the_lengths_asked_for_and_the_same_every_time() {
        let speech = transcription_wav();
        assert_eq!(&speech[..4], b"RIFF");
        assert_eq!(crate::speech_text::seconds(&speech), Some(f64::from(TRANSCRIPTION_SECONDS)));
        let stems = separation_wav();
        assert_eq!(crate::speech_text::seconds(&stems), Some(f64::from(SEPARATION_SECONDS)));
        assert_eq!(u16::from_le_bytes([stems[22], stems[23]]), 2, "stereo");
        assert_eq!(u32::from_le_bytes(stems[24..28].try_into().unwrap()), 44_100);
        assert_eq!(transcription_wav(), speech);
    }
}
