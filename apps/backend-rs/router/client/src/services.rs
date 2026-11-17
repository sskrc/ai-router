//! The calls of the AI services (ai-router-2026-11-01.md section 6): embeddings, chat,
//! transcription, speech, pictures, OCR, faces and CLIP. Each goes through the
//! token's policy, class and window; a background call is made under
//! [`CallOptions::in_window`].
//!
//! A picture or a recording is sent with the call (`Upload::Bytes`) or by the id
//! of a file already in the store (`Upload::Stored`).

use crate::client::{CallOptions, RouterClient, JSON_MAX_BYTES, WORK_TIMEOUT};
use crate::error::{Error, Result};
use base64::Engine;
use bytes::Bytes;
use reqwest::multipart::{Form, Part};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use ai_contract::engine::EncodedTexts;

/// How long a transcription is waited for: what the router waits for the speech service.
const TRANSCRIBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3600);

/// What a call reads: the bytes it brings, or a file of the store.
#[derive(Debug, Clone)]
pub enum Upload {
    Bytes { name: String, bytes: Bytes },
    Stored(String),
}

impl Upload {
    pub fn bytes(name: &str, bytes: impl Into<Bytes>) -> Self {
        Upload::Bytes { name: name.to_string(), bytes: bytes.into() }
    }

    pub fn stored(file_id: &str) -> Self {
        Upload::Stored(file_id.to_string())
    }
}

/// The part of a multipart form a file travels in.
fn part_of(name: &str, bytes: Bytes) -> Part {
    Part::stream(bytes).file_name(name.to_string())
}

/// `field` of the form, as the bytes or as the file's id (`id_field`).
fn with_upload(form: Form, field: &'static str, id_field: &'static str, upload: Upload) -> Form {
    match upload {
        Upload::Bytes { name, bytes } => form.part(field, part_of(&name, bytes)),
        Upload::Stored(id) => form.text(id_field, id),
    }
}

// ----------------------------------------------------------------- embeddings

/// What `POST /v1/embeddings` answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Embedded {
    /// The model the row names (`bge-m3`): what the vectors are of. An app records it with
    /// them, and stops using vectors made by another.
    pub model: String,
    /// One vector for each input, in order.
    pub vectors: Vec<Vec<f32>>,
    pub prompt_tokens: u64,
}

#[derive(Deserialize)]
struct EmbeddingAnswer {
    model: String,
    data: Vec<EmbeddingItem>,
    #[serde(default)]
    usage: Option<EmbeddingUsage>,
}

#[derive(Deserialize)]
struct EmbeddingItem {
    index: usize,
    embedding: String,
}

#[derive(Deserialize)]
struct EmbeddingUsage {
    prompt_tokens: u64,
}

impl RouterClient {
    /// Embed `inputs` with the row `model` (a row's id, or its model's name). They are
    /// vectors of the server's normalised kind (L2), the same for every caller.
    pub async fn embed(&self, model: &str, inputs: &[String], options: &CallOptions) -> Result<Embedded> {
        let body = json!({"model": model, "input": inputs, "encoding_format": "base64"});
        let answer: EmbeddingAnswer = self.call(options.apply(self.request(Method::POST, "/v1/embeddings").json(&body)), WORK_TIMEOUT).await?;
        if answer.data.len() != inputs.len() {
            return Err(Error::Unreadable(format!("{} vectors for {} inputs", answer.data.len(), inputs.len())));
        }
        let mut vectors = vec![Vec::new(); inputs.len()];
        for item in answer.data {
            let bytes = base64::engine::general_purpose::STANDARD.decode(item.embedding).map_err(|error| Error::Unreadable(error.to_string()))?;
            if bytes.len() % 4 != 0 {
                return Err(Error::Unreadable("a vector is not a whole number of floats".to_string()));
            }
            let slot = vectors.get_mut(item.index).ok_or_else(|| Error::Unreadable("a vector has an index past the inputs".to_string()))?;
            *slot = bytes.chunks_exact(4).map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect();
        }
        Ok(Embedded { model: answer.model, vectors, prompt_tokens: answer.usage.map_or(0, |usage| usage.prompt_tokens) })
    }

    // ------------------------------------------------------------ transcription

    /// Transcribe a recording or a video's sound with the row `model` (none: the first usable one),
    /// with the times of its parts. A long recording is cut into parts by the speech service itself
    /// (ai-router-services-api-2026-11-01.md), so it is sent whole; the wait is the router's own for
    /// it, an hour.
    pub async fn transcribe(&self, recording: Upload, model: Option<&str>, options: &CallOptions) -> Result<Transcription> {
        let mut form = with_upload(Form::new(), "file", "file_id", recording).text("response_format", "verbose_json");
        if let Some(model) = model {
            form = form.text("model", model.to_string());
        }
        self.call(options.apply(self.request(Method::POST, "/v1/audio/transcriptions").multipart(form)), TRANSCRIBE_TIMEOUT).await
    }

    /// Say `request.input` aloud. A WAV (PCM 16 bit, mono).
    pub async fn speech(&self, request: &SpeechRequest<'_>, options: &CallOptions) -> Result<Vec<u8>> {
        let response = self.send(options.apply(self.request(Method::POST, "/v1/audio/speech").json(request)), WORK_TIMEOUT).await?;
        let body = crate::body::read_capped(response, JSON_MAX_BYTES).await.map_err(Error::Unreachable)?;
        if body.truncated {
            return Err(Error::Unreadable(crate::body::body_too_large(JSON_MAX_BYTES)));
        }
        Ok(body.bytes)
    }

    // ------------------------------------------------------------------- chat

    /// One reply of the row or bundle `model` to `messages` (OpenAI's chat form, no tools, no
    /// stream): its text. `thinking` false asks the model not to think where it can stop.
    /// The class is the call's (`options`): a task a user waits for is `user_job`.
    pub async fn chat(&self, model: &str, messages: &[Value], thinking: bool, temperature: Option<f64>, options: &CallOptions) -> Result<String> {
        let mut body = json!({"model": model, "messages": messages, "stream": false});
        if !thinking {
            body["reasoning_effort"] = json!("none");
        }
        if let Some(temperature) = temperature {
            body["temperature"] = json!(temperature);
        }
        #[derive(Deserialize)]
        struct Answer {
            choices: Vec<Choice>,
        }
        #[derive(Deserialize)]
        struct Choice {
            message: Message,
        }
        #[derive(Deserialize)]
        struct Message {
            #[serde(default)]
            content: Option<String>,
        }
        let answer: Answer = self.call(options.apply(self.request(Method::POST, "/v1/chat/completions").json(&body)), WORK_TIMEOUT).await?;
        answer.choices.into_iter().next().and_then(|choice| choice.message.content).ok_or_else(|| Error::Unreadable("a reply without text".to_string()))
    }

    // --------------------------------------------------------------- pictures

    /// Make pictures from a prompt.
    pub async fn generate_images(&self, request: &ImageRequest<'_>, options: &CallOptions) -> Result<Vec<GeneratedImage>> {
        let mut body = json!({"prompt": request.prompt, "n": request.count});
        for (field, value) in [
            ("model", request.model.map(Value::from)),
            ("size", request.size.map(|(width, height)| Value::from(format!("{width}x{height}")))),
            ("negative_prompt", request.negative_prompt.map(Value::from)),
            ("seed", request.seed.map(Value::from)),
            ("steps", request.steps.map(Value::from)),
        ] {
            if let Some(value) = value {
                body[field] = value;
            }
        }
        if request.keep {
            body["response_format"] = json!("url");
        }
        #[derive(Deserialize)]
        struct Answer {
            data: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            #[serde(default)]
            b64_json: Option<String>,
            #[serde(default)]
            file_id: Option<String>,
        }
        let answer: Answer = self.call(options.apply(self.request(Method::POST, "/v1/images/generations").json(&body)), WORK_TIMEOUT).await?;
        answer
            .data
            .into_iter()
            .map(|item| match (item.b64_json, item.file_id) {
                (Some(text), _) => base64::engine::general_purpose::STANDARD
                    .decode(text)
                    .map(GeneratedImage::Png)
                    .map_err(|error| Error::Unreadable(error.to_string())),
                (None, Some(id)) => Ok(GeneratedImage::Stored(id)),
                (None, None) => Err(Error::Unreadable("a picture without bytes or a file".to_string())),
            })
            .collect()
    }

    // ------------------------------------------------------------ reading pictures

    /// Read the text of a picture (`device`: `auto`, `cpu` or `cuda:<n>`). The OCR worker's
    /// own answer (`text`, `layout`, `coordinate_space`, `image_size`, ...), whose
    /// coordinates are ratios of the picture sent.
    pub async fn ocr(&self, image: Upload, device: &str, model: Option<&str>, options: &CallOptions) -> Result<Value> {
        let mut form = with_upload(Form::new(), "image", "file_id", image).text("device", device.to_string());
        if let Some(model) = model {
            form = form.text("model", model.to_string());
        }
        self.call(options.apply(self.request(Method::POST, "/v1/ocr").multipart(form)), WORK_TIMEOUT).await
    }

    /// The faces of pictures: one answer for each, in the order given. `frame_ms` names, for
    /// each picture, the moment of a video it was cut at (milliseconds; none for a still):
    /// what the worker dates a face by. An empty list is all stills.
    pub async fn faces<T: serde::de::DeserializeOwned>(&self, images: Vec<Upload>, frame_ms: &[Option<i64>], options: &CallOptions) -> Result<Vec<T>> {
        self.batch("/v1/faces", images, frame_ms, None, options).await
    }

    /// The CLIP vectors of pictures, in the same order, with the same `frame_ms` as
    /// [`RouterClient::faces`].
    pub async fn clip_images<T: serde::de::DeserializeOwned>(&self, images: Vec<Upload>, frame_ms: &[Option<i64>], include_perceptual_hash: bool, options: &CallOptions) -> Result<Vec<T>> {
        self.batch("/v1/clip/image", images, frame_ms, Some(include_perceptual_hash), options).await
    }

    async fn batch<T: serde::de::DeserializeOwned>(&self, path: &str, images: Vec<Upload>, frame_ms: &[Option<i64>], perceptual_hash: Option<bool>, options: &CallOptions) -> Result<Vec<T>> {
        if !frame_ms.is_empty() && frame_ms.len() != images.len() {
            return Err(Error::Unreadable(format!("{} frame times for {} pictures", frame_ms.len(), images.len())));
        }
        // The router takes the pictures brought first and the stored ones after, so the times
        // follow in that order.
        let (mut brought, mut stored) = (Vec::new(), Vec::new());
        let (mut brought_ms, mut stored_ms) = (Vec::new(), Vec::new());
        for (index, image) in images.into_iter().enumerate() {
            let ms = frame_ms.get(index).copied().flatten();
            match image {
                Upload::Bytes { name, bytes } => {
                    brought.push((name, bytes));
                    brought_ms.push(ms);
                }
                Upload::Stored(id) => {
                    stored.push(id);
                    stored_ms.push(ms);
                }
            }
        }
        let mut form = Form::new();
        for (name, bytes) in brought {
            form = form.part("images", part_of(&name, bytes));
        }
        for id in stored {
            form = form.text("file_id", id);
        }
        if let Some(with) = perceptual_hash {
            form = form.text("include_perceptual_hash", with.to_string());
        }
        if frame_ms.iter().any(Option::is_some) {
            brought_ms.extend(stored_ms);
            form = form.text("frame_ms", serde_json::to_string(&brought_ms).map_err(|error| Error::Unreadable(error.to_string()))?);
        }
        #[derive(Deserialize)]
        struct Answer<T> {
            results: Vec<T>,
        }
        let answer: Answer<T> = self.call(options.apply(self.request(Method::POST, path).multipart(form)), WORK_TIMEOUT).await?;
        Ok(answer.results)
    }

    /// The CLIP vectors of search words (`None` for a text the model could not encode).
    pub async fn clip_text(&self, texts: &[String], model: Option<&str>, options: &CallOptions) -> Result<EncodedTexts> {
        let mut body = json!({"texts": texts});
        if let Some(model) = model {
            body["model"] = json!(model);
        }
        self.call(options.apply(self.request(Method::POST, "/v1/clip/text").json(&body)), WORK_TIMEOUT).await
    }
}

/// One part of a transcription.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Segment {
    pub id: u64,
    /// Seconds.
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default)]
    pub avg_logprob: Option<f64>,
    #[serde(default)]
    pub no_speech_prob: Option<f64>,
}

/// What `POST /v1/audio/transcriptions` answered (`verbose_json`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Transcription {
    pub text: String,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// A reading aloud. `voice` is the engine's voice id (none: its first); `speed` 0.5 to 2.0.
/// The rest are a wrapper row's settings (pitch −1 to 1, intonation and volume 0 to 4, and
/// `kana`: the input is AquesTalk-style kana notation); another engine refuses them.
#[derive(Debug, Clone, Serialize)]
pub struct SpeechRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<&'a str>,
    pub input: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pitch: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intonation: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    #[serde(skip_serializing_if = "is_false")]
    pub kana: bool,
    pub response_format: &'a str,
}

/// For `kana`'s `skip_serializing_if`: an unset flag is not sent.
fn is_false(value: &bool) -> bool {
    !*value
}

impl<'a> SpeechRequest<'a> {
    pub fn new(input: &'a str) -> Self {
        Self { model: None, input, voice: None, speed: None, pitch: None, intonation: None, volume: None, kana: false, response_format: "wav" }
    }
}

/// Pictures asked for from a prompt.
#[derive(Debug, Clone)]
pub struct ImageRequest<'a> {
    pub model: Option<&'a str>,
    pub prompt: &'a str,
    pub count: u32,
    /// Width and height.
    pub size: Option<(u32, u32)>,
    pub negative_prompt: Option<&'a str>,
    pub seed: Option<u32>,
    pub steps: Option<u32>,
    /// Keep them in the token's store and answer with their ids (needs room in it)
    /// instead of sending them back.
    pub keep: bool,
}

impl<'a> ImageRequest<'a> {
    pub fn new(prompt: &'a str) -> Self {
        Self { model: None, prompt, count: 1, size: None, negative_prompt: None, seed: None, steps: None, keep: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeneratedImage {
    /// The PNG's bytes.
    Png(Vec<u8>),
    /// A file of the store.
    Stored(String),
}
