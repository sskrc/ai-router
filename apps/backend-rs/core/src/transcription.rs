//! What a transcript is, and how to cut the sound out of a medium for an
//! engine of the router.

use std::path::Path;

use crate::arbiter::media::MediaJobClass;

// The transcript itself is the contract's (AI-Router answers it); how it is cut
// out of a medium is this crate's.
pub use ai_contract::transcription::{TranscriptionChunk, TranscriptionResult, TRANSCRIPTION_SAMPLE_RATE};

/// Longest an audio extraction may run (a few minutes for an hour of audio).
const EXTRACTION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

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
                TranscriptionChunk { text: "こんにちは".to_string(), start: 0.0, end: 1.5, avg_logprob: None, no_speech_prob: None },
                TranscriptionChunk { text: "世界".to_string(), start: 1.5, end: 3.0, avg_logprob: None, no_speech_prob: None },
            ],
            warnings: Vec::new(),
        }
    }

    #[test]
    fn a_section_is_moved_to_where_it_sits_in_the_file() {
        let shifted = sample().shifted(60.0);
        assert_eq!(shifted.chunks[0].start, 60.0);
        assert_eq!(shifted.chunks[1].end, 63.0);
    }
}
