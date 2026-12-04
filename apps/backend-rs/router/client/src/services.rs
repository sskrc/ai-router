//! The calls of the AI services (ai-router-2026-11-01.md section 6): embeddings, chat,
//! transcription, speech, pictures, OCR, faces and CLIP. Each goes through the
//! token's policy, class and window; a background call is made under
//! [`CallOptions::in_window`].
//!
//! A picture or a recording is sent with the call (`Upload::Bytes`): the router keeps no file
//! of a caller's, so there is no id to name one by.

use crate::client::{CallOptions, RouterClient, JSON_MAX_BYTES, WORK_TIMEOUT};
pub use ai_contract::engine::CutOutput;

/// The largest cut-out the router answers with (its engine's limit,
/// `BACKGROUND_REMOVAL_MAX_BYTES`): the RGBA of a picture of 36 megapixels.
const CUT_OUT_MAX_BYTES: usize = 160 << 20;
use crate::error::{Error, Result};
use base64::Engine;
use bytes::Bytes;
use reqwest::multipart::{Form, Part};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use ai_contract::accent::{AccentPhrase, Mora, ReadingWarning};
pub use ai_contract::engine::EncodedTexts;

/// How long a transcription is waited for: what the router waits for the speech service.
const TRANSCRIBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3600);

/// What a call reads: the bytes it brings.
#[derive(Debug, Clone)]
pub enum Upload {
    Bytes { name: String, bytes: Bytes },
}

impl Upload {
    pub fn bytes(name: &str, bytes: impl Into<Bytes>) -> Self {
        Upload::Bytes { name: name.to_string(), bytes: bytes.into() }
    }
}

/// The part of a multipart form a file travels in.
fn part_of(name: &str, bytes: Bytes) -> Part {
    Part::stream(bytes).file_name(name.to_string())
}

/// `field` of the form, as the bytes.
fn with_upload(form: Form, field: &'static str, upload: Upload) -> Form {
    match upload {
        Upload::Bytes { name, bytes } => form.part(field, part_of(&name, bytes)),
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
        let mut form = with_upload(Form::new(), "file", recording).text("response_format", "verbose_json");
        if let Some(model) = model {
            form = form.text("model", model.to_string());
        }
        self.call(options.apply(self.request(Method::POST, "/v1/audio/transcriptions").multipart(form)), TRANSCRIBE_TIMEOUT).await
    }

    /// Say `request.input` aloud. A WAV (PCM 16 bit, mono).
    pub async fn speech(&self, request: &SpeechRequest<'_>, options: &CallOptions) -> Result<Vec<u8>> {
        let response = self.send(options.apply(self.request(Method::POST, "/v1/audio/speech").json(request)), WORK_TIMEOUT).await?;
        self.bytes_of(response).await
    }

    /// A success's body, read up to [`JSON_MAX_BYTES`].
    async fn bytes_of(&self, response: reqwest::Response) -> Result<Vec<u8>> {
        let body = crate::body::read_capped(response, JSON_MAX_BYTES).await.map_err(Error::Unreachable)?;
        if body.truncated {
            return Err(Error::Unreadable(crate::body::body_too_large(JSON_MAX_BYTES)));
        }
        Ok(body.bytes)
    }

    // ------------------------------------------------- accents (sskrc/ai-router#23)

    /// What `input` (plain text, 1,000 characters at most) reads as in `voice` (none: the first voice):
    /// its accent phrases, the same as AquesTalk-style kana, and what of it no engine reads
    /// (`POST /v1/audio/accent-phrases`). Only a `tts-wrapper` row has them (another engine's is
    /// `400 accent_not_supported`). A VOICEVOX voice's moras have their pitch and lengths in that voice;
    /// a COEIROINK voice's have none (COEIROINK does not take them). Asking starts the wrapper's VOICEVOX.
    pub async fn accent_phrases(&self, input: &str, voice: Option<&str>, model: Option<&str>, options: &CallOptions) -> Result<AccentReading> {
        let mut body = json!({"input": input});
        if let Some(voice) = voice {
            body["voice"] = json!(voice);
        }
        if let Some(model) = model {
            body["model"] = json!(model);
        }
        self.call(options.apply(self.request(Method::POST, "/v1/audio/accent-phrases").json(&body)), WORK_TIMEOUT).await
    }

    /// Say `request.accent_phrases` (as [`Self::accent_phrases`] gave them, edited) aloud: `POST /v1/audio/speech`
    /// with `accent_phrases` instead of `input`. A WAV. A VOICEVOX voice takes every mora's pitch and lengths
    /// (those not said are VOICEVOX's); a COEIROINK voice takes the accents only, and the router says in
    /// `X-AI-Ignored` that the pitch and lengths were not used.
    pub async fn speech_of_accent_phrases(&self, request: &AccentSpeechRequest<'_>, options: &CallOptions) -> Result<Vec<u8>> {
        let response = self.send(options.apply(self.request(Method::POST, "/v1/audio/speech").json(request)), WORK_TIMEOUT).await?;
        self.bytes_of(response).await
    }

    /// The icon of the voice `voice` (a `tts.voices[].id` of a `tts-wrapper` row): a PNG
    /// (`GET /v1/audio/voices/{id}/icon`). Another engine's voice, or a picture the engine has not, is `404`.
    pub async fn voice_icon(&self, voice: &str, options: &CallOptions) -> Result<Vec<u8>> {
        self.voice_picture(voice, "icon", options).await
    }

    /// The portrait of the character of the voice `voice`: a PNG (`GET /v1/audio/voices/{id}/portrait`).
    pub async fn voice_portrait(&self, voice: &str, options: &CallOptions) -> Result<Vec<u8>> {
        self.voice_picture(voice, "portrait", options).await
    }

    /// The terms of use of the character of the voice `voice`, as its engine says them
    /// (`GET /v1/audio/voices/{id}/policy`). The router does not judge them: the app that uses the sound does.
    pub async fn voice_policy(&self, voice: &str, options: &CallOptions) -> Result<VoicePolicy> {
        let path = voice_path(voice, "policy")?;
        self.call(options.apply(self.request(Method::GET, &path)), WORK_TIMEOUT).await
    }

    async fn voice_picture(&self, voice: &str, what: &str, options: &CallOptions) -> Result<Vec<u8>> {
        let path = voice_path(voice, what)?;
        let response = self.send(options.apply(self.request(Method::GET, &path)), WORK_TIMEOUT).await?;
        let bytes = self.bytes_of(response).await?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(Error::Unreadable("the voice's picture is not a PNG".to_string()));
        }
        Ok(bytes)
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

    /// Make pictures from a prompt, and from `request.picture` when there is one (`POST /v1/images/edits`,
    /// which only a row whose engine takes an input picture serves: `Engines::image_gen`'s `image_input`;
    /// any other refuses with `400 image_input_not_supported`, never making it from the prompt alone).
    pub async fn generate_images(&self, request: &ImageRequest<'_>, options: &CallOptions) -> Result<Vec<GeneratedImage>> {
        let mut body = json!({"prompt": request.prompt, "n": request.count});
        for (field, value) in [
            ("model", request.model.map(Value::from)),
            ("size", request.size.map(|(width, height)| Value::from(format!("{width}x{height}")))),
            ("negative_prompt", request.negative_prompt.map(Value::from)),
            ("seed", request.seed.map(Value::from)),
            ("steps", request.steps.map(Value::from)),
            ("strength", request.strength.map(Value::from)),
        ] {
            if let Some(value) = value {
                body[field] = value;
            }
        }
        let sent = match &request.picture {
            Some(picture) => {
                let mut form = with_upload(Form::new(), "image", picture.clone());
                for (field, value) in body.as_object().into_iter().flatten() {
                    form = form.text(field.clone(), value.as_str().map_or_else(|| value.to_string(), str::to_string));
                }
                self.request(Method::POST, "/v1/images/edits").multipart(form)
            }
            None => self.request(Method::POST, "/v1/images/generations").json(&body),
        };
        #[derive(Deserialize)]
        struct Answer {
            data: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            #[serde(default)]
            b64_json: Option<String>,
        }
        let answer: Answer = self.call(options.apply(sent), WORK_TIMEOUT).await?;
        answer
            .data
            .into_iter()
            .map(|item| match item.b64_json {
                Some(text) => base64::engine::general_purpose::STANDARD.decode(text).map(GeneratedImage::Png).map_err(|error| Error::Unreadable(error.to_string())),
                None => Err(Error::Unreadable("a picture without bytes".to_string())),
            })
            .collect()
    }

    // ------------------------------------------------------------ reading pictures

    /// Read the text of a picture (`device`: `auto`, `cpu` or `cuda:<n>`). The OCR worker's
    /// own answer (`text`, `layout`, `coordinate_space`, `image_size`, ...), whose
    /// coordinates are ratios of the picture sent.
    pub async fn ocr(&self, image: Upload, device: &str, model: Option<&str>, options: &CallOptions) -> Result<Value> {
        let mut form = with_upload(Form::new(), "image", image).text("device", device.to_string());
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

    /// The picture `image` with its background taken away (`POST /v1/images/background-removal`): a PNG
    /// the size of the picture as it is shown, its colours with the foreground's transparency
    /// ([`CutOutput::Rgba`]) or the transparency alone, a grey PNG ([`CutOutput::Mask`]).
    /// `background_removal_model` is one of `GET /v1/engines`' `background-removal.models` (none:
    /// the engine's first), `model` a row (none: any the token may use).
    pub async fn remove_background(
        &self,
        image: Upload,
        background_removal_model: Option<&str>,
        output: CutOutput,
        model: Option<&str>,
        options: &CallOptions,
    ) -> Result<Vec<u8>> {
        let mut form = with_upload(Form::new(), "image", image).text("output", output.as_str());
        if let Some(engine_model) = background_removal_model {
            form = form.text("background_removal_model", engine_model.to_string());
        }
        if let Some(model) = model {
            form = form.text("model", model.to_string());
        }
        let response = self.send(options.apply(self.request(Method::POST, "/v1/images/background-removal").multipart(form)), WORK_TIMEOUT).await?;
        let body = crate::body::read_capped(response, CUT_OUT_MAX_BYTES).await.map_err(Error::Unreachable)?;
        if body.truncated {
            return Err(Error::Unreadable(crate::body::body_too_large(CUT_OUT_MAX_BYTES)));
        }
        if !body.bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(Error::Unreadable("the cut-out is not a PNG".to_string()));
        }
        Ok(body.bytes)
    }

    async fn batch<T: serde::de::DeserializeOwned>(&self, path: &str, images: Vec<Upload>, frame_ms: &[Option<i64>], perceptual_hash: Option<bool>, options: &CallOptions) -> Result<Vec<T>> {
        if !frame_ms.is_empty() && frame_ms.len() != images.len() {
            return Err(Error::Unreadable(format!("{} frame times for {} pictures", frame_ms.len(), images.len())));
        }
        let mut form = Form::new();
        for image in images {
            form = with_upload(form, "images", image);
        }
        if let Some(with) = perceptual_hash {
            form = form.text("include_perceptual_hash", with.to_string());
        }
        if frame_ms.iter().any(Option::is_some) {
            form = form.text("frame_ms", serde_json::to_string(frame_ms).map_err(|error| Error::Unreadable(error.to_string()))?);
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

/// The path of `what` of the voice `voice`: its id goes in the path, so only an id's characters
/// (`[A-Za-z0-9_.-]`, 64 at most) are sent.
fn voice_path(voice: &str, what: &str) -> Result<String> {
    if voice.is_empty() || voice.len() > 64 || !voice.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-')) {
        return Err(Error::Unreadable(format!("{voice:?} is not a voice's id")));
    }
    Ok(format!("/v1/audio/voices/{voice}/{what}"))
}

/// What a text reads as in a voice (`POST /v1/audio/accent-phrases`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AccentReading {
    /// The voice it was read in (the first voice when none was named).
    pub voice: String,
    /// The same reading as AquesTalk-style kana (what a `kana: true` reading takes); empty with `warnings`.
    pub kana: String,
    pub accent_phrases: Vec<AccentPhrase>,
    /// What of the text no engine reads (`unreadable_characters`); the phrases are then none.
    #[serde(default)]
    pub warnings: Vec<ReadingWarning>,
}

/// A reading of accent phrases (`POST /v1/audio/speech` with `accent_phrases`): only a `tts-wrapper` row's.
/// The settings are as [`SpeechRequest`]'s.
#[derive(Debug, Clone, Serialize)]
pub struct AccentSpeechRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<&'a str>,
    pub accent_phrases: &'a [AccentPhrase],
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pre_phoneme_length: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_phoneme_length: Option<f64>,
    pub response_format: &'a str,
}

impl<'a> AccentSpeechRequest<'a> {
    pub fn new(accent_phrases: &'a [AccentPhrase]) -> Self {
        Self { model: None, accent_phrases, voice: None, speed: None, pitch: None, intonation: None, volume: None, pre_phoneme_length: None, post_phoneme_length: None, response_format: "wav" }
    }
}

/// A voice's character's terms of use (`GET /v1/audio/voices/{id}/policy`): VOICEVOX's Markdown, COEIROINK's
/// text and the name of its licence; what the engine does not say is none.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct VoicePolicy {
    pub voice: String,
    #[serde(default)]
    pub policy: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
}

/// A reading aloud. `voice` is the engine's voice id (none: its first); `speed` 0.5 to 2.0.
/// The rest are a wrapper row's settings (pitch −1 to 1, intonation and volume 0 to 4, the silence
/// before and after the voice 0 to 5 seconds, and `kana`: the input is AquesTalk-style kana notation);
/// another engine leaves them out (`X-AI-Ignored`).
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pre_phoneme_length: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_phoneme_length: Option<f64>,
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
        Self { model: None, input, voice: None, speed: None, pitch: None, intonation: None, volume: None, pre_phoneme_length: None, post_phoneme_length: None, kana: false, response_format: "wav" }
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
    /// The input picture the pictures are made from (img2img); none: from the prompt alone.
    pub picture: Option<Upload>,
    /// How far the pictures may go from `picture` (more than 0, at most 1: a new picture); none: the engine's own.
    pub strength: Option<f32>,
}

impl<'a> ImageRequest<'a> {
    pub fn new(prompt: &'a str) -> Self {
        Self { model: None, prompt, count: 1, size: None, negative_prompt: None, seed: None, steps: None, picture: None, strength: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeneratedImage {
    /// The PNG's bytes.
    Png(Vec<u8>),
}

// ------------------------------------------------------------------ streams

/// How long the stream of a reading may be silent between two pieces of sound.
const SPEECH_IDLE: std::time::Duration = std::time::Duration::from_secs(120);
/// How long the stream of a transcription may be silent (a window of a long recording takes a while).
const TRANSCRIPT_IDLE: std::time::Duration = std::time::Duration::from_secs(300);

/// What a streamed transcription says, in the order it comes.
#[derive(Debug, Clone, PartialEq)]
pub enum TranscriptEvent {
    /// The next words (`transcript.text.delta`): a window of a long recording as it is heard, or all of a short
    /// one (the router says each part of a transcript this way, so a short one comes at once).
    Delta(String),
    /// The whole transcript, its times too (`transcript.text.done`); the last event.
    Done(Transcription),
}

impl RouterClient {
    /// Say `request.input` aloud, the sound handed over as it is made (`stream: true`): the content type of
    /// the sound (`audio/wav`) and its pieces, which a caller plays or writes as they come. A WAV whose
    /// length is not known when it begins (a reading of several pieces) has `0xFFFFFFFF` in its length
    /// fields; a player that streams takes it, one that wants the length reads to the end first. Only an engine
    /// that makes sound as it goes (a `tts-wrapper` row) makes the first piece sooner: another engine's
    /// reading comes as one piece when it is whole. What the router refuses before it starts is the `Err`;
    /// a stream that is cut (or silent for two minutes) ends with an `Err` item.
    pub async fn speech_stream(&self, request: &SpeechRequest<'_>, options: &CallOptions) -> Result<(String, impl futures_util::Stream<Item = Result<Bytes>> + Send + Unpin + 'static)> {
        let mut body = serde_json::to_value(request).map_err(|error| Error::Unreadable(error.to_string()))?;
        body["stream"] = json!(true);
        let response = self.send_streaming(options.apply(self.request(Method::POST, "/v1/audio/speech").json(&body)), WORK_TIMEOUT).await?;
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("audio/wav").to_string();
        let pieces = futures_util::stream::unfold(Some(response), |state| async move {
            let mut response = state?;
            match tokio::time::timeout(SPEECH_IDLE, response.chunk()).await {
                Ok(Ok(Some(piece))) => Some((Ok(piece), Some(response))),
                Ok(Ok(None)) => None,
                Ok(Err(error)) => Some((Err(Error::Unreachable(error.without_url().to_string())), None)),
                Err(_) => Some((Err(Error::Unreachable("the router said nothing for 120 seconds".to_string())), None)),
            }
        });
        Ok((content_type, Box::pin(pieces)))
    }

    /// Transcribe a recording, the words handed over as they are heard (`stream=true`, `verbose_json`):
    /// `Delta`s, then `Done` with the whole transcript. The recording is sent when the stream is first read;
    /// what the router refuses before it starts is the first item, an `Err`. A recording of 16 kHz mono PCM
    /// WAV longer than 15 seconds is heard window by window; any other is heard whole, and its deltas come
    /// together at the end. A stream that ends before `Done` is an `Err`.
    pub fn transcribe_stream(&self, recording: Upload, model: Option<&str>, options: &CallOptions) -> impl futures_util::Stream<Item = Result<TranscriptEvent>> + Send + Unpin + 'static {
        let client = self.clone();
        let mut form = with_upload(Form::new(), "file", recording).text("response_format", "verbose_json").text("stream", "true");
        if let Some(model) = model {
            form = form.text("model", model.to_string());
        }
        let request = options.apply(self.request(Method::POST, "/v1/audio/transcriptions").multipart(form));
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        tokio::spawn(async move {
            let sent = client.send_streaming(request, TRANSCRIBE_TIMEOUT);
            let response = tokio::select! {
                _ = tx.closed() => return,
                response = sent => response,
            };
            let mut response = match response {
                Ok(response) => response,
                Err(error) => {
                    let _ = tx.send(Err(error)).await;
                    return;
                }
            };
            let mut sse = crate::sse::Sse::default();
            let mut done = false;
            loop {
                let chunk = tokio::select! {
                    _ = tx.closed() => return,
                    chunk = tokio::time::timeout(TRANSCRIPT_IDLE, response.chunk()) => chunk,
                };
                let bytes = match chunk {
                    Err(_) => {
                        let _ = tx.send(Err(Error::Unreachable("the router said nothing for 300 seconds".to_string()))).await;
                        return;
                    }
                    Ok(Err(error)) => {
                        let _ = tx.send(Err(Error::Unreachable(error.without_url().to_string()))).await;
                        return;
                    }
                    Ok(Ok(None)) => break,
                    Ok(Ok(Some(bytes))) => bytes,
                };
                let frames = match sse.push(&bytes) {
                    Ok(frames) => frames,
                    Err(said) => {
                        let _ = tx.send(Err(Error::Unreadable(said))).await;
                        return;
                    }
                };
                for frame in frames {
                    let Ok(data) = serde_json::from_str::<Value>(&frame.data) else { continue };
                    let event = match data.get("type").and_then(Value::as_str) {
                        Some("transcript.text.delta") => data.get("delta").and_then(Value::as_str).map(|text| Ok(TranscriptEvent::Delta(text.to_string()))),
                        Some("transcript.text.done") => {
                            done = true;
                            Some(serde_json::from_value::<Transcription>(data.clone()).map(TranscriptEvent::Done).map_err(|error| Error::Unreadable(error.to_string())))
                        }
                        // The router's error event, or a kind a later router adds.
                        Some("error") => Some(Err(Error::Unreadable("the transcription failed".to_string()))),
                        _ => None,
                    };
                    if let Some(event) = event {
                        if tx.send(event).await.is_err() {
                            return;
                        }
                    }
                }
                if done {
                    return;
                }
            }
            let _ = tx.send(Err(Error::Unreadable("the stream ended before the transcript did".to_string()))).await;
        });
        Box::pin(futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|event| (event, rx)) }))
    }
}
