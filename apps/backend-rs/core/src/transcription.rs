//! What a transcript is, and how to get one from the whisper service.
//!
//! Shared by the RAG index worker (which transcribes every audio / video file
//! it indexes) and the AI chat's media tools (which read those transcripts
//! back, and make one when the index has not). Both write the same stored
//! shape, so a transcript made from the chat is reused by the index and the
//! other way round (chat-media-input-2026-09-25.md).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

use crate::arbiter::media::MediaJobClass;

/// whisper.cpp wants 16 kHz mono; every audio path normalizes to it.
pub const TRANSCRIPTION_SAMPLE_RATE: u32 = 16_000;

/// One timed segment. `start` / `end` are seconds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TranscriptionChunk {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// A whole transcript as the whisper service returns it and the RDB stores
/// it. The fields other than `text` and `chunks` default so that an older
/// stored payload still reads back.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptionResult {
    pub text: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub chunks: Vec<TranscriptionChunk>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

impl TranscriptionResult {
    /// Move every timestamp by `offset` seconds: a transcript of a cut-out
    /// section says when things were said in the section, and the caller
    /// wants when they were said in the file.
    pub fn shifted(mut self, offset: f64) -> Self {
        if offset != 0.0 {
            for chunk in &mut self.chunks {
                chunk.start += offset;
                chunk.end += offset;
            }
        }
        self
    }
}

/// The JSON written to `media_transcriptions.transcription_json`.
///
/// `mode: full_file` is a promise the index relies on when it reuses the row
/// instead of running whisper: this is the whole file, not a section of it.
pub fn media_transcription_payload(transcription: &TranscriptionResult) -> Value {
    json!({
        "text": transcription.text.clone(),
        "language": transcription.language.clone(),
        "provider": transcription.provider.clone(),
        "model": transcription.model.clone(),
        "device": transcription.device.clone(),
        "warnings": transcription.warnings.clone(),
        "sample_rate": TRANSCRIPTION_SAMPLE_RATE,
        "mode": "full_file",
        "chunk_count": transcription.chunks.len(),
        "chunks": transcription
            .chunks
            .iter()
            .map(|chunk| {
                json!({
                    "text": chunk.text,
                    "start": chunk.start,
                    "end": chunk.end,
                })
            })
            .collect::<Vec<_>>(),
    })
}

/// A stored payload back as a transcript, when it is one worth using: an
/// empty transcript cannot be told apart from "never ran", and a section is
/// not the whole file.
pub fn transcription_from_stored(payload: &Value) -> Option<TranscriptionResult> {
    if payload
        .get("mode")
        .and_then(Value::as_str)
        .is_some_and(|mode| mode != "full_file")
    {
        return None;
    }
    let result: TranscriptionResult = serde_json::from_value(payload.clone()).ok()?;
    if result.text.trim().is_empty() {
        return None;
    }
    Some(result)
}

/// The most query tokens a moment is looked for with. The scan is (tokens x
/// segments) for each of up to 60 videos, on a shared worker thread; the
/// search door refuses queries past `QUERY_TOKENS_MAX` (`search::photos`), and
/// this keeps the cost of any other caller to the same order (SE-55).
pub const MOMENT_TOKENS_MAX: usize = 64;

/// When the words of `query` are spoken: the start, in milliseconds, of the
/// segment that holds the most of them.
///
/// A picture match says which frame matched; a caption or transcript match
/// says nothing about when. The stored segments do, and the query's own
/// tokens (the ones the lexical index is built from) are the cheapest honest
/// way to pick one — the search already paid for the vectors once.
///
/// Tokens are looked for as substrings, not as tokens of the segment: a lone
/// kanji query ("海") is one token, but the segment "海の近く" splits into
/// bi-grams and would never contain it as one.
///
/// Whisper cuts sentences mid-phrase, so each segment is also read run on into
/// the next ("東京" + "タワー" holds the bi-gram "京タ" that neither holds
/// alone). That run-on count decides first; among segments that tie on it,
/// the one that says more of the query itself wins, so a segment is not
/// credited for words only its successor speaks; then the earliest. A segment
/// has to reach half of the query's tokens: one shared particle is not a
/// moment, and no badge is better than a wrong one.
pub fn moment_for_query_ms(transcription: &TranscriptionResult, query: &str) -> Option<i64> {
    let mut wanted = crate::text_tokens::unique_tokens(query);
    wanted.truncate(MOMENT_TOKENS_MAX);
    if wanted.is_empty() {
        return None;
    }
    let needed = wanted.len().div_ceil(2);
    let count_in = |text: &str| wanted.iter().filter(|token| text.contains(token.as_str())).count();
    let mut best: Option<((usize, usize), f64)> = None;
    for (index, chunk) in transcription.chunks.iter().enumerate() {
        let own = chunk.text.to_lowercase();
        let mut run_on = own.clone();
        if let Some(next) = transcription.chunks.get(index + 1) {
            run_on.push_str(&next.text.to_lowercase());
        }
        let key = (count_in(&run_on), count_in(&own));
        // Strictly greater: the earliest of equally good segments wins, which
        // is where the viewer would want to start watching.
        if key.0 >= needed && best.is_none_or(|(best_key, _)| key > best_key) {
            best = Some((key, chunk.start));
        }
    }
    best.and_then(|(_, start)| {
        (start.is_finite() && start >= 0.0).then(|| (start * 1000.0).round() as i64)
    })
}

/// Send one media file to the standalone whisper service, through the AI
/// client (`Clients::ai`), which carries the AI token.
pub async fn transcribe_via_whisper_service(
    http: &reqwest::Client,
    service_url: &str,
    media_path: &Path,
    filename: &str,
) -> Result<TranscriptionResult, String> {
    crate::ai_service_client::AiService::new(http.clone(), service_url)
        .transcribe(media_path, filename, Duration::from_secs(3600))
        .await
        .map_err(|error| format!("whisper service failed: {error}"))
}

/// Cut the audio out of `source` into a 16 kHz mono FLAC at `target`,
/// optionally only `[start, start + duration)`.
///
/// The whisper service would accept the video itself, but it may sit on
/// another machine: 30 minutes of speech is tens of megabytes as FLAC and
/// can be gigabytes as the video it came in.
/// Longest an audio extraction may run (a few minutes for an hour of audio).
const EXTRACTION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

pub async fn extract_audio_for_transcription(
    source: &Path,
    target: &Path,
    section: Option<(f64, f64)>,
    class: MediaJobClass,
) -> Result<(), String> {
    // `target` is made here and handed to ffmpeg open: the converter user
    // cannot write where the caller keeps it (security-review-2026-10-06.md
    // SR-44).
    let target_file = crate::converter::create_output(target)
        .map_err(|error| format!("could not create {}: {error}", target.display()))?;
    let mut command = crate::ffmpeg::ffmpeg();
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if let Some((start, _)) = section {
        command.args(["-ss", &format!("{:.3}", start.max(0.0))]);
    }
    command.ffmpeg_input(source);
    if let Some((_, duration)) = section {
        command.args(["-t", &format!("{:.3}", duration.max(0.0))]);
    }
    command
        .args(["-vn", "-ac", "1", "-ar"])
        .arg(TRANSCRIPTION_SAMPLE_RATE.to_string())
        .args(["-c:a", "flac"])
        .ffmpeg_output(&target_file, &["-f", "flac"]);
    // With the gate held until ffmpeg is gone, and killed if it hangs, like
    // every other media command (common::process).
    let output = command
        .run_media(EXTRACTION_TIMEOUT, class)
        .await
        .map_err(|error| format!("ffmpeg execution failed: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "ffmpeg could not extract the audio".to_string()
        } else {
            format!("ffmpeg could not extract the audio: {stderr}")
        });
    }
    Ok(())
}

/// The sound of `source` from `start` for `duration` seconds as a 16-bit
/// stereo WAV at 44.1 kHz in `target`: what a separation engine is given
/// (docs/ai-service-protocols.md). The user's file, with its container, never
/// reaches the engine: ffmpeg reads it here and the engine gets this.
pub async fn extract_audio_section_wav(
    source: &Path,
    target: &Path,
    start: f64,
    duration: f64,
    class: MediaJobClass,
) -> Result<(), String> {
    let target_file = crate::converter::create_output(target)
        .map_err(|error| format!("could not create {}: {error}", target.display()))?;
    let mut command = crate::ffmpeg::ffmpeg();
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", &format!("{:.3}", start.max(0.0))]);
    command.ffmpeg_input(source);
    command
        .args(["-t", &format!("{:.3}", duration.max(0.0)), "-vn", "-ac", "2", "-ar", "44100", "-c:a", "pcm_s16le"])
        .ffmpeg_output(&target_file, &["-f", "wav"]);
    let output = command
        .run_media(EXTRACTION_TIMEOUT, class)
        .await
        .map_err(|error| format!("ffmpeg execution failed: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if stderr.is_empty() { "ffmpeg could not extract the audio".to_string() } else { format!("ffmpeg could not extract the audio: {stderr}") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TranscriptionResult {
        TranscriptionResult {
            text: "こんにちは 世界".to_string(),
            language: "ja".to_string(),
            provider: "whisper.cpp".to_string(),
            model: "large-v3-turbo".to_string(),
            device: "cuda".to_string(),
            chunks: vec![
                TranscriptionChunk { text: "こんにちは".to_string(), start: 0.0, end: 1.5 },
                TranscriptionChunk { text: "世界".to_string(), start: 1.5, end: 3.0 },
            ],
            warnings: Vec::new(),
        }
    }

    fn spoken(segments: &[(&str, f64)]) -> TranscriptionResult {
        TranscriptionResult {
            chunks: segments
                .iter()
                .map(|(text, start)| TranscriptionChunk {
                    text: text.to_string(),
                    start: *start,
                    end: start + 5.0,
                })
                .collect(),
            ..sample()
        }
    }

    #[test]
    fn the_moment_is_the_segment_that_says_the_query() {
        let transcript = spoken(&[
            ("今日はいい天気ですね", 0.0),
            ("では鉄道路線を見ていきましょう", 12.5),
            ("最後に道路網の話をします", 40.0),
        ]);
        assert_eq!(moment_for_query_ms(&transcript, "鉄道路線"), Some(12_500));
        assert_eq!(moment_for_query_ms(&transcript, "道路網"), Some(40_000));
    }

    #[test]
    fn a_lone_kanji_and_a_latin_word_are_found_inside_longer_text() {
        let transcript = spoken(&[("街の話", 0.0), ("海の近くで", 3.0), ("Google Maps を開く", 9.0)]);
        assert_eq!(moment_for_query_ms(&transcript, "海"), Some(3_000));
        assert_eq!(moment_for_query_ms(&transcript, "google"), Some(9_000));
    }

    #[test]
    fn a_phrase_cut_between_two_segments_still_matches_the_first() {
        let transcript = spoken(&[("それでは東京", 20.0), ("タワーに登ります", 24.0)]);
        assert_eq!(moment_for_query_ms(&transcript, "東京タワー"), Some(20_000));
    }

    #[test]
    fn no_moment_when_the_words_are_not_spoken() {
        let transcript = spoken(&[("今日はいい天気ですね", 0.0), ("また明日", 5.0)]);
        assert_eq!(moment_for_query_ms(&transcript, "鉄道路線"), None);
        // One shared bi-gram out of five is a coincidence, not the moment.
        assert_eq!(moment_for_query_ms(&transcript, "今日の東京タワー"), None);
        assert_eq!(moment_for_query_ms(&transcript, "の"), None);
    }

    /// SE-55: the scan is (tokens x segments) per video, so a query that
    /// is all tokens may not make it grow past `MOMENT_TOKENS_MAX`. Only the
    /// first ones are looked for: a segment that holds all of them holds
    /// "half of the query" as well, instead of the moment being lost because
    /// the tail of a long query is not spoken.
    #[test]
    fn a_long_query_is_scanned_by_its_first_tokens_only() {
        let words: Vec<String> = (0..MOMENT_TOKENS_MAX * 3).map(|n| format!("word{n}x")).collect();
        let query = words.join(" ");
        let spoken_part = words[..MOMENT_TOKENS_MAX].join(" ");
        let transcript = spoken(&[("nothing here", 0.0), (spoken_part.as_str(), 7.0)]);
        assert_eq!(moment_for_query_ms(&transcript, &query), Some(7_000));
    }

    #[test]
    fn equally_good_segments_resolve_to_the_earliest() {
        let transcript = spoken(&[("猫がいる", 1.0), ("また猫がいる", 8.0)]);
        assert_eq!(moment_for_query_ms(&transcript, "猫"), Some(1_000));
    }

    #[test]
    fn a_stored_payload_reads_back_as_the_same_transcript() {
        let payload = media_transcription_payload(&sample());
        let back = transcription_from_stored(&payload).unwrap();
        assert_eq!(back.text, "こんにちは 世界");
        assert_eq!(back.chunks, sample().chunks);
        assert_eq!(back.provider, "whisper.cpp");
    }

    #[test]
    fn empty_text_and_sections_are_not_reusable() {
        let mut empty = sample();
        empty.text = "  ".to_string();
        assert!(transcription_from_stored(&media_transcription_payload(&empty)).is_none());
        let mut section = media_transcription_payload(&sample());
        section["mode"] = json!("section");
        assert!(transcription_from_stored(&section).is_none());
        // An older row with only text and chunks is still a transcript.
        let minimal = json!({"text": "a", "chunks": [{"text": "a", "start": 0.0, "end": 1.0}]});
        assert_eq!(transcription_from_stored(&minimal).unwrap().chunks.len(), 1);
    }

    #[test]
    fn a_section_is_moved_to_where_it_sits_in_the_file() {
        let shifted = sample().shifted(60.0);
        assert_eq!(shifted.chunks[0].start, 60.0);
        assert_eq!(shifted.chunks[1].end, 63.0);
    }
}

#[cfg(test)]
mod se60_tests {
    use super::*;
    use crate::http::{endless_server, AI_RESPONSE_MAX_BYTES, ERROR_BODY_MAX_BYTES};

    /// SE-60: the whisper service's reply, success or failure, is read up to
    /// a limit; the wait for it is an hour, so the limit is the only stop.
    #[tokio::test]
    async fn an_endless_whisper_reply_is_cut_at_the_limit() {
        let media = std::env::temp_dir().join(format!("se60-clip-{}.flac", std::process::id()));
        std::fs::write(&media, b"audio").unwrap();
        let client = reqwest::Client::new();

        let server = endless_server::serve().await;
        let result = endless_server::within(transcribe_via_whisper_service(
            &client, &server.url, &media, "clip.flac",
        ))
        .await;
        assert!(result.unwrap_err().contains("larger than"));
        server.assert_read_at_most(AI_RESPONSE_MAX_BYTES);

        let server = endless_server::serve_with_status("500 Internal Server Error").await;
        let result = endless_server::within(transcribe_via_whisper_service(
            &client, &server.url, &media, "clip.flac",
        ))
        .await;
        assert!(result.unwrap_err().starts_with("whisper service failed: HTTP 500"));
        server.assert_read_at_most(ERROR_BODY_MAX_BYTES);
        let _ = std::fs::remove_file(&media);
    }
}
