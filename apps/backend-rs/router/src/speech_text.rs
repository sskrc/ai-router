//! A text read aloud in pieces, and the pieces joined (the router's copy of
//! the backend's `services/speech/{split,wav}.rs`: the backend's goes when its
//! AI parts are removed, step C5 of ai-router-2026-11-01.md).
//!
//! The engine takes at most `SPEECH_TEXT_MAX_CHARS` characters a request, so a
//! long text is cut at the ends of sentences where it can be (`pieces`), each
//! piece is read, and the sounds are one WAV again (`join`). Only PCM is joined,
//! and only pieces of one format; the engine's WAVs were checked to be WAVs
//! (`OutputShape`), what is read here is their header.

/// Characters a sentence ends at.
const STOPS: &[char] = &['。', '！', '？', '.', '!', '?', '\n', '…'];
/// Characters a clause ends at, the second choice for a sentence longer than `max`.
const PAUSES: &[char] = &['、', ',', ';', '；', ':', '：', ' ', '　'];

/// The pieces of `text`, in order, each of 1 to `max` characters, none of
/// them only white space. Nothing is dropped but the white space around a
/// piece.
pub fn pieces(text: &str, max: usize) -> Vec<String> {
    assert!(max > 0);
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let end = (start + max).min(chars.len());
        let cut = if end == chars.len() {
            end
        } else {
            let window = &chars[start..end];
            // The last sentence end in the window, then the last pause, else
            // the window's own end. A stop closes over the characters that
            // follow it as a run (`?!`, `…」`).
            let at = |marks: &[char]| window.iter().rposition(|ch| marks.contains(ch)).map(|position| start + position + 1);
            at(STOPS).or_else(|| at(PAUSES)).unwrap_or(end)
        };
        let piece: String = chars[start..cut].iter().collect();
        let piece = piece.trim();
        if !piece.is_empty() {
            out.push(piece.to_string());
        }
        start = cut;
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Format {
    /// The `fmt ` chunk's first 16 bytes: the tag, channels, rate, bytes per
    /// second, block size and bits.
    bytes: [u8; 16],
}

impl Format {
    fn channels(&self) -> u16 {
        u16::from_le_bytes([self.bytes[2], self.bytes[3]])
    }
    fn rate(&self) -> u32 {
        u32::from_le_bytes([self.bytes[4], self.bytes[5], self.bytes[6], self.bytes[7]])
    }
    fn bits(&self) -> u16 {
        u16::from_le_bytes([self.bytes[14], self.bytes[15]])
    }
    fn is_pcm(&self) -> bool {
        u16::from_le_bytes([self.bytes[0], self.bytes[1]]) == 1
    }
}

/// The format and the sample bytes of a PCM WAV.
fn parse(wav: &[u8]) -> Result<(Format, &[u8]), String> {
    if wav.len() < 12 || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("not a WAV".to_string());
    }
    let (mut format, mut at) = (None, 12);
    while at + 8 <= wav.len() {
        let id = &wav[at..at + 4];
        let size = u32::from_le_bytes([wav[at + 4], wav[at + 5], wav[at + 6], wav[at + 7]]) as usize;
        let body = at + 8;
        // A `data` chunk of a stream may claim more than there is: take what is there.
        let end = body.saturating_add(size).min(wav.len());
        match id {
            b"fmt " if end - body >= 16 => {
                let mut bytes = [0u8; 16];
                bytes.copy_from_slice(&wav[body..body + 16]);
                format = Some(Format { bytes });
            }
            b"data" => {
                let format = format.ok_or("the samples come before the format")?;
                if !format.is_pcm() || format.bits() == 0 || format.channels() == 0 {
                    return Err("not PCM".to_string());
                }
                let frame = usize::from(format.channels()) * usize::from(format.bits().div_ceil(8));
                let usable = (end - body) / frame * frame;
                return Ok((format, &wav[body..body + usable]));
            }
            _ => {}
        }
        at = end + (size & 1);
    }
    Err("no samples".to_string())
}

/// `pieces` as one WAV of their format, in order. An error when one is not
/// a PCM WAV or its format differs from the first's.
pub fn join(pieces: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let mut parsed = pieces.iter().map(|piece| parse(piece));
    let Some(first) = parsed.next() else {
        return Err("nothing to join".to_string());
    };
    let (format, first_samples) = first?;
    let mut samples = first_samples.to_vec();
    for piece in parsed {
        let (other, more) = piece?;
        if other != format {
            return Err("the pieces are not of one format".to_string());
        }
        samples.extend_from_slice(more);
    }
    let size = u32::try_from(samples.len()).map_err(|_| "the sound is too long".to_string())?;
    let mut out = Vec::with_capacity(44 + samples.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&size.saturating_add(36).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format.bytes);
    out.extend_from_slice(b"data");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&samples);
    Ok(out)
}

/// Byte offset where the `data` chunk's PCM payload begins in a WAV header, if found.
pub fn wav_data_offset(wav: &[u8]) -> Option<usize> {
    if wav.len() < 12 || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let mut at = 12;
    while at + 8 <= wav.len() {
        let id = &wav[at..at + 4];
        let size = u32::from_le_bytes([wav[at + 4], wav[at + 5], wav[at + 6], wav[at + 7]]) as usize;
        let body = at + 8;
        if id == b"data" {
            return Some(body);
        }
        let next = body.checked_add(size)?.checked_add(size & 1)?;
        at = next;
    }
    None
}

/// Set the RIFF and `data` chunk sizes to `0xFFFFFFFF` so a multi-piece streamed WAV is not
/// truncated by players after the first piece's declared length.
pub fn patch_streaming_wav_header(wav: &mut [u8]) {
    if let Some(offset) = wav_data_offset(wav) {
        let unknown = u32::MAX.to_le_bytes();
        wav[4..8].copy_from_slice(&unknown);
        wav[offset - 4..offset].copy_from_slice(&unknown);
    }
}

/// Seconds of sound in a PCM WAV (the tests', and the benchmark's: a reading's length against the time it took).
pub fn seconds(wav: &[u8]) -> Option<f64> {
    let (format, samples) = parse(wav).ok()?;
    let per_second = f64::from(format.rate()) * f64::from(format.channels()) * f64::from(format.bits().div_ceil(8));
    (per_second > 0.0).then(|| samples.len() as f64 / per_second)
}

#[cfg(test)]
mod split_tests {
    use super::*;

    #[test]
    fn a_short_text_is_one_piece() {
        assert_eq!(pieces("  こんにちは。  ", 1000), ["こんにちは。"]);
        assert!(pieces("  \n ", 1000).is_empty());
    }

    #[test]
    fn a_long_text_is_cut_at_the_last_sentence_end_that_fits() {
        let text = "一つ目の文です。二つ目の文です。三つ目の文です。";
        assert_eq!(pieces(text, 18), ["一つ目の文です。二つ目の文です。", "三つ目の文です。"]);
    }

    #[test]
    fn a_sentence_longer_than_a_piece_is_cut_at_a_pause_then_anywhere() {
        assert_eq!(pieces("あいう、えおかきくけこ", 8), ["あいう、", "えおかきくけこ"]);
        assert_eq!(pieces("あいうえおかきくけこ", 4), ["あいうえ", "おかきく", "けこ"]);
    }

    #[test]
    fn nothing_is_lost_and_no_piece_is_too_long() {
        let text: String = (0..5000).map(|n| if n % 37 == 36 { '。' } else { 'あ' }).collect();
        let cut = pieces(&text, 1000);
        assert!(cut.iter().all(|piece| !piece.is_empty() && piece.chars().count() <= 1000));
        assert_eq!(cut.concat(), text);
        let english = "Hello there. ".repeat(300);
        let cut = pieces(&english, 1000);
        assert!(cut.iter().all(|piece| piece.chars().count() <= 1000));
        assert_eq!(cut.join(" ").split_whitespace().count(), 600);
    }
}

#[cfg(test)]
mod wav_tests {
    use super::*;
    use ai_router_core::ai_service_client::mock::wav_bytes;

    #[test]
    fn pieces_join_into_one_wav_of_their_total_length() {
        let (a, b) = (wav_bytes(2400), wav_bytes(4800));
        let joined = join(&[a.clone(), b.clone()]).unwrap();
        assert_eq!(&joined[..4], b"RIFF");
        let (format, samples) = parse(&joined).unwrap();
        assert_eq!((format.channels(), format.rate(), format.bits()), (1, 24_000, 16));
        assert_eq!(samples.len(), (2400 + 4800) * 2);
        assert!((seconds(&joined).unwrap() - 0.3).abs() < 1e-9);
        assert_eq!(join(std::slice::from_ref(&a)).unwrap(), a, "one piece is itself");
    }

    #[test]
    fn what_is_not_a_pcm_wav_of_the_same_format_is_refused() {
        let good = wav_bytes(100);
        assert!(join(&[]).is_err());
        assert!(join(&[good.clone(), b"ID3 not a wav at all".to_vec()]).is_err());
        let mut other_rate = wav_bytes(100);
        other_rate[24..28].copy_from_slice(&16_000u32.to_le_bytes());
        assert!(join(&[good.clone(), other_rate]).is_err());
        let mut float = wav_bytes(100);
        float[20] = 3;
        assert!(join(&[float]).is_err());
        assert!(join(&[good[..30].to_vec()]).is_err(), "cut inside the header");
    }

    #[test]
    fn a_data_chunk_that_claims_more_than_there_is_gives_what_is_there() {
        let mut wav = wav_bytes(10);
        wav.truncate(44 + 7);
        let (_, samples) = parse(&wav).unwrap();
        assert_eq!(samples.len(), 6, "whole frames only");
    }
}
