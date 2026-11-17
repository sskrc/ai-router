//! What a transcript is: the answer of the whisper service and of AI-Router's
//! `transcribe`, in the shape the callers store.

use serde::{Deserialize, Serialize};

/// whisper.cpp wants 16 kHz mono; every audio path normalizes to it.
pub const TRANSCRIPTION_SAMPLE_RATE: u32 = 16_000;

/// One timed segment. `start` / `end` are seconds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TranscriptionChunk {
    pub text: String,
    pub start: f64,
    pub end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_logprob: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_speech_prob: Option<f64>,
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
