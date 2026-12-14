//! The heavy AI services' protocols: speech (`tts`), stems (`separation`),
//! images (`image-gen`) and music (`music-gen`), as docs/ai-service-protocols.md
//! states them (chat-features-2026-10-22.md S).
//!
//! The backend speaks the family's protocol and never looks at the engine:
//! another engine speaking it is another row. Speech is one request; the
//! other three are jobs (made, asked about, their outputs fetched one by
//! one, deleted), so a long run says how far it is and a cancel stops the
//! engine's GPU work.
//!
//! Nothing an engine sends is trusted: every body is read up to a limit,
//! the job and its outputs are checked for their shape, and an output is
//! written to its file only while it stays within its limit and is the kind
//! of bytes it says it is.

use super::AiService;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

// What an engine says of itself and the protocol's limits live in the contract
// (what the app reads of AI-Router's answers).
pub use ai_contract::engine::*;

const JSON_MAX_BYTES: usize = crate::http::AI_STATUS_MAX_BYTES;
const MESSAGE_MAX_CHARS: usize = 1_000;
const STAGE_MAX_CHARS: usize = 80;
const CREDITS_MAX: usize = 32;
const CREDIT_MAX_CHARS: usize = 500;

/// What an `image-gen` engine says it takes (`GET /api/ai/image`, optional): a field it leaves
/// out is not said (not "any"). The engine refuses with a `400` what it does not take; this
/// is what a caller can know before it asks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ImageCapabilities {
    /// The `steps` it takes (a distilled model takes a few); none: any of 1 to 200, or not said.
    #[serde(default)]
    pub steps: Option<Vec<u32>>,
    /// Whether a negative prompt has an effect (it is refused with a `400` when it does not).
    #[serde(default)]
    pub negative: Option<bool>,
    /// The smallest side it makes (a multiple of 16, 64 to 4096).
    #[serde(default)]
    pub min_side: Option<u32>,
    /// Whether it makes pictures from an input picture as well as a prompt (the form of
    /// `POST /api/ai/generate` with an `image` part); not said: it does not.
    #[serde(default)]
    pub image_input: Option<bool>,
}

impl ImageCapabilities {
    /// What the engine said, kept to what the protocol's ranges allow (the rest is not said).
    fn checked(mut self) -> Self {
        self.steps = self.steps.map(|mut steps| {
            steps.retain(|step| (1..=200).contains(step));
            steps.sort_unstable();
            steps.dedup();
            steps
        });
        self.steps = self.steps.filter(|steps| !steps.is_empty());
        self.min_side = self.min_side.filter(|side| (64..=4096).contains(side) && side.is_multiple_of(16));
        self
    }
}

/// One speech request (`POST /api/ai/speech`).
#[derive(Debug, Clone, Serialize)]
pub struct SpeechRequest<'a> {
    pub text: &'a str,
    pub voice: &'a str,
    pub speed: f32,
    pub lang: &'a str,
}

/// What a separation job is asked for; `stems` absent = all of the model's.
#[derive(Debug, Clone, Serialize)]
pub struct SeparationOptions {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stems: Option<Vec<String>>,
}

/// An image generation job (`image-gen`'s `POST /api/ai/generate`).
#[derive(Debug, Clone, Serialize)]
pub struct ImageRequest {
    pub prompt: String,
    pub negative: Option<String>,
    pub width: u32,
    pub height: u32,
    pub count: u32,
    pub seed: Option<u32>,
    pub steps: Option<u32>,
    /// How far the pictures may go from the input picture (0 exclusive to 1: 1 is a new picture), with
    /// one ([`AiService::generate_image_from`]); `None`: the engine's own. Never sent without a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<f32>,
}

/// A music generation job (`music-gen`'s `POST /api/ai/generate`).
#[derive(Debug, Clone, Serialize)]
pub struct MusicRequest {
    pub tags: String,
    /// `None` only to an engine that makes an instrumental of its own.
    pub lyrics: Option<String>,
    /// Seconds, to an engine that makes the length it is asked; `None` to
    /// one whose length follows its lyrics.
    pub duration: Option<u32>,
    pub seed: u32,
    /// How the engine plans the piece; `None`: its own way (and always to an
    /// engine that makes no scores).
    pub plan: Option<super::music::MusicPlan>,
    /// The score to follow instead of writing one.
    pub score: Option<String>,
    /// Only the score, no sound.
    pub only_score: bool,
    /// How much time to spend, to an engine that says it takes it; never sent
    /// otherwise, since an engine refuses a field it does not know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<super::music::MusicQuality>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteJobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

/// A job on an engine, as checked here.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RemoteJob {
    pub id: String,
    pub state: RemoteJobState,
    /// 0 to 1, when the engine knows.
    #[serde(default)]
    pub progress: Option<f32>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub error: Option<RemoteError>,
    #[serde(default)]
    pub outputs: Vec<RemoteOutput>,
    /// What a done job tells the user (a piece cut at its limit:
    /// `truncated`).
    #[serde(default)]
    pub warnings: Vec<RemoteError>,
}

/// The most warnings a job's answer keeps.
const WARNINGS_MAX: usize = 8;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RemoteError {
    pub code: String,
    #[serde(default)]
    pub message: String,
}

/// One output of a finished job.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RemoteOutput {
    /// A stem's name, `image-1`, `music`: a hint for the file's name only.
    pub name: String,
    pub content_type: String,
    pub bytes: u64,
}

fn is_token(text: &str, max: usize, extra: &[char]) -> bool {
    !text.is_empty() && text.len() <= max && text.chars().all(|ch| ch.is_ascii_alphanumeric() || extra.contains(&ch))
}

fn clip(text: &str, max: usize) -> String {
    text.chars().filter(|ch| !ch.is_control()).take(max).collect()
}

fn link(url: Option<String>) -> Option<String> {
    url.filter(|url| (url.starts_with("https://") || url.starts_with("http://")) && url.len() <= 2_000 && !url.chars().any(char::is_whitespace))
}

impl RemoteJob {
    /// The job as an engine sent it, kept only when it has the protocol's
    /// shape; the texts it carries for people are cut to their lengths.
    fn checked(mut self) -> Result<Self, String> {
        if !is_token(&self.id, 64, &['_', '-']) {
            return Err("the engine sent a job id outside the protocol".to_string());
        }
        if let Some(progress) = self.progress {
            if !progress.is_finite() {
                return Err("the engine sent a progress that is not a number".to_string());
            }
            self.progress = Some(progress.clamp(0.0, 1.0));
        }
        self.stage = self.stage.map(|stage| clip(&stage, STAGE_MAX_CHARS)).filter(|stage| !stage.is_empty());
        if let Some(error) = self.error.as_mut() {
            error.code = clip(&error.code, 32);
            error.message = clip(&error.message, MESSAGE_MAX_CHARS);
        }
        self.warnings.truncate(WARNINGS_MAX);
        for warning in &mut self.warnings {
            warning.code = clip(&warning.code, 32);
            warning.message = clip(&warning.message, MESSAGE_MAX_CHARS);
        }
        if self.outputs.len() > JOB_OUTPUTS_MAX {
            return Err(format!("the engine sent {} outputs (at most {JOB_OUTPUTS_MAX})", self.outputs.len()));
        }
        if self.state != RemoteJobState::Done && !self.outputs.is_empty() {
            return Err("the engine sent outputs of a job that is not done".to_string());
        }
        for output in &self.outputs {
            if !is_token(&output.name, 32, &['_', '-']) || output.name.chars().any(|ch| ch.is_ascii_uppercase()) {
                return Err("the engine named an output outside the protocol".to_string());
            }
        }
        Ok(self)
    }

    /// Why it failed, as the logs and the job's row say it.
    pub fn failure(&self) -> String {
        match &self.error {
            Some(error) if error.message.is_empty() => format!("the engine failed ({})", error.code),
            Some(error) => format!("the engine failed ({}): {}", error.code, error.message),
            None => "the engine failed".to_string(),
        }
    }
}

#[derive(Deserialize)]
struct JobReply {
    job: RemoteJob,
}

#[derive(Deserialize)]
struct Voices {
    voices: Vec<Voice>,
}

#[derive(Deserialize)]
struct Models {
    models: Vec<SeparationModel>,
}

/// What a background-removal engine takes (`GET /api/ai/background-removal`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct BackgroundRemovalCapabilities {
    #[serde(default)]
    pub models: Vec<BackgroundRemovalModel>,
    /// The most pixels a picture may have; none: not said.
    #[serde(default)]
    pub max_pixels: Option<u64>,
}

/// The largest PNG a background-removal engine may answer with: the RGBA of
/// the largest picture BiRefNet's worker takes (36 megapixels, 144 MB raw),
/// with room for PNG's own bytes.
pub const BACKGROUND_REMOVAL_MAX_BYTES: usize = 160 << 20;

#[derive(Deserialize)]
struct ErrorBody {
    error: RemoteError,
}

/// A failed reply as one line: the status and the protocol's `{code,
/// message}` when the body has it.
async fn failure(response: reqwest::Response) -> String {
    let status = response.status().as_u16();
    let body = crate::http::read_error_body(response).await;
    match serde_json::from_str::<ErrorBody>(&body) {
        Ok(ErrorBody { error }) if error.message.is_empty() => format!("HTTP {status} {}", clip(&error.code, 32)),
        Ok(ErrorBody { error }) => format!("HTTP {status} {}: {}", clip(&error.code, 32), clip(&error.message, MESSAGE_MAX_CHARS)),
        Err(_) if body.trim().is_empty() => format!("HTTP {status}"),
        Err(_) => format!("HTTP {status}: {}", clip(body.trim(), MESSAGE_MAX_CHARS)),
    }
}

/// An engine's refusal of a request as the line [`failure`] wrote it
/// (`HTTP 400 invalid_request: steps must be 2, 3 or 4`): the status, the protocol's `code` and
/// its `message`. Only a `400` or `422` that has a `code` is one: a line of any other shape (a
/// body that is not the protocol's, another status) is a failure of the engine, not a
/// refusal of what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl Refusal {
    /// What `said` is, if it is a refusal.
    pub fn of(said: &str) -> Option<Self> {
        let rest = said.strip_prefix("HTTP ")?;
        let (status, rest) = rest.split_once(' ')?;
        let status: u16 = status.parse().ok().filter(|status| matches!(status, 400 | 422))?;
        let (code, message) = match rest.split_once(": ") {
            Some((code, message)) => (code, message),
            None => (rest, ""),
        };
        is_token(code, 32, &['_', '-']).then(|| Self { status, code: code.to_string(), message: message.to_string() })
    }
}

async fn json<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> Result<T, String> {
    if !response.status().is_success() {
        return Err(failure(response).await);
    }
    crate::http::read_json_as_capped(response, JSON_MAX_BYTES).await.map_err(|error| format!("unexpected reply: {error}"))
}

fn send_error(error: reqwest::Error) -> String {
    // reqwest's text names the URL: the caller's message goes to the logs
    // and may reach a user (SR-51).
    let error = error.without_url();
    format!("the AI service did not answer: {error}")
}

impl AiService {
    /// `GET /api/ai/about`: the engine, its license and the credits the
    /// screens show.
    pub async fn about(&self, timeout: Duration) -> Result<EngineAbout, String> {
        let response = self.request(reqwest::Method::GET, "api/ai/about").timeout(timeout).send().await.map_err(send_error)?;
        let mut about: EngineAbout = json(response).await?;
        about.engine = clip(&about.engine, 64);
        about.version = about.version.map(|text| clip(&text, 64));
        about.model = about.model.map(|text| clip(&text, 200));
        about.license = about.license.map(|text| clip(&text, 200));
        about.credits.truncate(CREDITS_MAX);
        for credit in &mut about.credits {
            credit.text = clip(&credit.text, CREDIT_MAX_CHARS);
            credit.url = link(credit.url.take());
        }
        Ok(about)
    }

    /// `GET /api/ai/voices` (`tts`): the voices, those outside the protocol
    /// left out.
    pub async fn voices(&self, timeout: Duration) -> Result<Vec<Voice>, String> {
        let response = self.request(reqwest::Method::GET, "api/ai/voices").timeout(timeout).send().await.map_err(send_error)?;
        let Voices { voices } = json(response).await?;
        Ok(voices
            .into_iter()
            .filter(|voice| is_token(&voice.id, 64, &['_', '-', '.']) && is_token(&voice.lang, 16, &['-']))
            // A character's fields are the wrapper's: what a protocol engine says of them is not taken.
            .map(|voice| Voice::plain(voice.id, clip(&voice.name, 64), voice.lang))
            .collect())
    }

    /// `POST /api/ai/speech` (`tts`): the WAV of `request`, which this
    /// checks first (the text's length, the speed).
    pub async fn speech(&self, request: &SpeechRequest<'_>, timeout: Duration) -> Result<Vec<u8>, String> {
        let chars = request.text.chars().count();
        if chars == 0 || chars > SPEECH_TEXT_MAX_CHARS {
            return Err(format!("a speech request takes 1 to {SPEECH_TEXT_MAX_CHARS} characters, not {chars}"));
        }
        if !(0.5..=2.0).contains(&request.speed) {
            return Err("the speech speed is 0.5 to 2.0".to_string());
        }
        let response =
            self.request(reqwest::Method::POST, "api/ai/speech").json(request).timeout(timeout).send().await.map_err(send_error)?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        if response.content_length().is_some_and(|length| length > SPEECH_MAX_BYTES) {
            return Err("the speech is larger than its limit".to_string());
        }
        let content_type = content_type(&response);
        let body = crate::http::read_capped(response, SPEECH_MAX_BYTES as usize).await?;
        if body.truncated {
            return Err("the speech is larger than its limit".to_string());
        }
        if !OutputShape::Wav.accepts(&content_type, &body.bytes) {
            return Err("the engine's speech is not a WAV".to_string());
        }
        Ok(body.bytes)
    }

    /// `GET /api/ai/models` (`separation`).
    pub async fn separation_models(&self, timeout: Duration) -> Result<Vec<SeparationModel>, String> {
        let response = self.request(reqwest::Method::GET, "api/ai/models").timeout(timeout).send().await.map_err(send_error)?;
        let Models { models } = json(response).await?;
        Ok(models
            .into_iter()
            .filter(|model| is_token(&model.id, 128, &['_', '-', '.']) && model.stems.iter().all(|stem| is_token(stem, 32, &['_', '-'])))
            .map(|model| SeparationModel { label: model.label.map(|label| clip(&label, 128)), ..model })
            .collect())
    }

    /// `GET /api/ai/background-removal` (`background-removal`): the models
    /// (those outside the protocol left out) and the most pixels a picture may
    /// have, when the engine says it.
    pub async fn background_removal(&self, timeout: Duration) -> Result<BackgroundRemovalCapabilities, String> {
        let response = self.request(reqwest::Method::GET, "api/ai/background-removal").timeout(timeout).send().await.map_err(send_error)?;
        let said: BackgroundRemovalCapabilities = json(response).await?;
        Ok(BackgroundRemovalCapabilities {
            models: said
                .models
                .into_iter()
                .filter(|model| is_token(&model.id, 64, &['_', '-', '.']))
                .map(|model| BackgroundRemovalModel {
                    label: model.label.map(|label| clip(&label, 128)),
                    description: model.description.map(|text| clip(&text, 300)),
                    ..model
                })
                .collect(),
            max_pixels: said.max_pixels.filter(|pixels| *pixels > 0),
        })
    }

    /// `POST /api/ai/remove-background` (`background-removal`): the PNG of
    /// `image` with its background taken away (`output`), by the engine's
    /// `model` (its first when none). A refusal is the engine's line
    /// (`HTTP 413 too_large: …`, `HTTP 415 unsupported_media: …`), which the
    /// caller tells apart by its status.
    pub async fn remove_background(
        &self,
        image: &[u8],
        filename: &str,
        mime: &str,
        model: Option<&str>,
        output: CutOutput,
        timeout: Duration,
    ) -> Result<Vec<u8>, String> {
        let part = reqwest::multipart::Part::bytes(image.to_vec()).file_name(filename.to_string());
        let part = part.mime_str(mime).unwrap_or_else(|_| reqwest::multipart::Part::bytes(image.to_vec()).file_name(filename.to_string()));
        let mut options = serde_json::json!({"output": output.as_str()});
        if let Some(model) = model {
            options["model"] = serde_json::Value::from(model);
        }
        let form = reqwest::multipart::Form::new().part("image", part).text("options", options.to_string());
        let response =
            self.request(reqwest::Method::POST, "api/ai/remove-background").multipart(form).timeout(timeout).send().await.map_err(send_error)?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        if response.content_length().is_some_and(|length| length > BACKGROUND_REMOVAL_MAX_BYTES as u64) {
            return Err("the picture the engine made is larger than its limit".to_string());
        }
        let content_type = content_type(&response);
        let body = crate::http::read_capped(response, BACKGROUND_REMOVAL_MAX_BYTES).await?;
        if body.truncated {
            return Err("the picture the engine made is larger than its limit".to_string());
        }
        if !OutputShape::Png.accepts(&content_type, &body.bytes) {
            return Err("the engine's picture is not a PNG".to_string());
        }
        Ok(body.bytes)
    }

    /// `POST /api/ai/separate` (`separation`): a job on the WAV at `wav`
    /// (made by the backend's ffmpeg; nothing else is sent).
    pub async fn separate(&self, wav: &Path, options: &SeparationOptions, timeout: Duration) -> Result<RemoteJob, String> {
        let mut head = [0u8; 12];
        {
            use tokio::io::AsyncReadExt;
            let mut file = tokio::fs::File::open(wav).await.map_err(|error| format!("failed to open the audio: {error}"))?;
            file.read_exact(&mut head).await.map_err(|_| "the audio is not a WAV".to_string())?;
        }
        if !OutputShape::Wav.accepts("audio/wav", &head) {
            return Err("the audio is not a WAV".to_string());
        }
        let file = tokio::fs::File::open(wav).await.map_err(|error| format!("failed to open the audio: {error}"))?;
        let audio = reqwest::multipart::Part::stream(reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file)))
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|error| error.to_string())?;
        let options = serde_json::to_string(options).map_err(|error| error.to_string())?;
        let form = reqwest::multipart::Form::new().text("options", options).part("audio", audio);
        let response =
            self.request(reqwest::Method::POST, "api/ai/separate").multipart(form).timeout(timeout).send().await.map_err(send_error)?;
        Self::started(response).await
    }

    /// `POST /api/ai/generate` (`image-gen`): a job making `request.count`
    /// images, which this checks against the protocol's ranges first.
    pub async fn generate_image(&self, request: &ImageRequest, timeout: Duration) -> Result<RemoteJob, String> {
        Self::check_image(request)?;
        if request.strength.is_some() {
            return Err("a strength goes only with an input picture".to_string());
        }
        let response =
            self.request(reqwest::Method::POST, "api/ai/generate").json(request).timeout(timeout).send().await.map_err(send_error)?;
        Self::started(response).await
    }

    /// The ranges of an image request, checked before either form is sent.
    fn check_image(request: &ImageRequest) -> Result<(), String> {
        let size_ok = |side: u32| (64..=4096).contains(&side) && side.is_multiple_of(16);
        if request.prompt.trim().is_empty() || request.prompt.chars().count() > 4_000 {
            return Err("the prompt is 1 to 4000 characters".to_string());
        }
        if request.negative.as_ref().is_some_and(|text| text.chars().count() > 4_000) {
            return Err("the negative prompt is at most 4000 characters".to_string());
        }
        if !size_ok(request.width) || !size_ok(request.height) {
            return Err("an image's sides are 64 to 4096, in steps of 16".to_string());
        }
        if !(1..=8).contains(&request.count) || request.steps.is_some_and(|steps| !(1..=200).contains(&steps)) {
            return Err("an image job makes 1 to 8 images in 1 to 200 steps".to_string());
        }
        Ok(())
    }

    /// `POST /api/ai/generate` (`image-gen`) from an input picture, for an engine that says it takes one
    /// (`image_input`): the request of [`Self::generate_image`] as the form's `options` and the picture at
    /// `picture` (a PNG or JPEG the router's picture child made, `mime`) as its `image` part.
    pub async fn generate_image_from(&self, request: &ImageRequest, picture: &Path, mime: &str, timeout: Duration) -> Result<RemoteJob, String> {
        Self::check_image(request)?;
        if request.strength.is_some_and(|strength| !(strength > 0.0 && strength <= 1.0)) {
            return Err("the strength is more than 0 and at most 1".to_string());
        }
        let name = match mime {
            "image/png" => "image.png",
            "image/jpeg" => "image.jpg",
            _ => return Err("the input picture is a PNG or a JPEG".to_string()),
        };
        let file = tokio::fs::File::open(picture).await.map_err(|error| format!("failed to open the picture: {error}"))?;
        let part = reqwest::multipart::Part::stream(reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file)))
            .file_name(name)
            .mime_str(mime)
            .map_err(|error| error.to_string())?;
        let options = serde_json::to_string(request).map_err(|error| error.to_string())?;
        let form = reqwest::multipart::Form::new().text("options", options).part("image", part);
        let response =
            self.request(reqwest::Method::POST, "api/ai/generate").multipart(form).timeout(timeout).send().await.map_err(send_error)?;
        Self::started(response).await
    }

    /// `GET /api/ai/image` (`image-gen`): what the engine takes besides the sizes the row bounds. It
    /// is optional (the protocol's other engines have no such route): an engine that has
    /// no route (`404`, `405`) or says nothing usable gives `None`, and then nothing is said of it.
    pub async fn image_capabilities(&self, timeout: Duration) -> Result<Option<ImageCapabilities>, String> {
        let response = self.request(reqwest::Method::GET, "api/ai/image").timeout(timeout).send().await.map_err(send_error)?;
        if matches!(response.status(), reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::METHOD_NOT_ALLOWED) {
            return Ok(None);
        }
        let said: ImageCapabilities = json(response).await?;
        Ok(Some(said.checked()))
    }

    /// `GET /api/ai/music` (`music-gen`): what the engine makes. One that
    /// does not answer it does not speak the protocol.
    pub async fn music_capabilities(&self, timeout: Duration) -> Result<super::music::MusicCapabilities, String> {
        let response = self.request(reqwest::Method::GET, "api/ai/music").timeout(timeout).send().await.map_err(send_error)?;
        let mut capabilities: super::music::MusicCapabilities = json(response).await?;
        // What it writes a recording's score as is its way of transcribing's to say, never this answer's.
        capabilities.score_formats = self.score_formats(timeout).await;
        capabilities.checked()
    }

    /// `GET /api/ai/transcribe` (`music-gen`, may be left out): the formats the engine writes a
    /// recording's score as on its own way (music-gen-transcribe-formats-2026-12-14.md). None when
    /// it has no such way, or does not answer it as the protocol has it: it still makes music.
    async fn score_formats(&self, timeout: Duration) -> Vec<ai_contract::music::ScoreFormat> {
        #[derive(serde::Deserialize)]
        struct Said {
            #[serde(default)]
            formats: Vec<String>,
        }
        let Ok(response) = self.request(reqwest::Method::GET, "api/ai/transcribe").timeout(timeout).send().await else {
            return Vec::new();
        };
        if !response.status().is_success() {
            return Vec::new();
        }
        json::<Said>(response).await.map(|said| ai_contract::music::ScoreFormat::read_said(&said.formats)).unwrap_or_default()
    }

    /// `POST /api/ai/transcribe` (`music-gen`, an engine that said it, `score_formats`): a job
    /// writing the score of the recording at `audio` as `format`, its ABC planned as `mode`
    /// (`melody` or `full`; the events and the MIDI are of everything heard). Both always sent:
    /// the engine's own defaults have changed (music-gen-transcribe-formats-2026-12-14.md).
    pub async fn transcribe_recording(&self, audio: &Path, mode: super::music::MusicPlan, format: ai_contract::music::ScoreFormat, timeout: Duration) -> Result<RemoteJob, String> {
        if mode == super::music::MusicPlan::Off {
            return Err("a score is planned as melody or full".to_string());
        }
        let file = tokio::fs::File::open(audio).await.map_err(|error| format!("failed to open the audio: {error}"))?;
        let (name, mime) = audio_part(audio);
        let part = reqwest::multipart::Part::stream(reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file)))
            .file_name(name)
            .mime_str(mime)
            .map_err(|error| error.to_string())?;
        let form = reqwest::multipart::Form::new().part("audio", part).text("mode", mode.as_str()).text("format", format.as_str());
        let response =
            self.request(reqwest::Method::POST, "api/ai/transcribe").multipart(form).timeout(timeout).send().await.map_err(send_error)?;
        Self::started(response).await
    }

    /// `POST /api/ai/generate` (`music-gen`): a job making one piece of
    /// music or its score, checked against the protocol's ranges first.
    pub async fn generate_music(&self, request: &MusicRequest, timeout: Duration) -> Result<RemoteJob, String> {
        Self::check_music(request)?;
        let response =
            self.request(reqwest::Method::POST, "api/ai/generate").json(request).timeout(timeout).send().await.map_err(send_error)?;
        Self::started(response).await
    }

    /// `POST /api/ai/generate` (`music-gen`) with a recording, for an engine
    /// that takes one (`audio_input`): the request of [`Self::generate_music`]
    /// as the form's `options` and the recording at `audio` as its `audio`
    /// part. The engine transcribes the recording and the piece follows the
    /// score it hears in it, so a request with a score of its own is refused
    /// here, as the engine refuses it.
    pub async fn generate_music_with_audio(&self, request: &MusicRequest, audio: &Path, timeout: Duration) -> Result<RemoteJob, String> {
        Self::check_music(request)?;
        if request.score.is_some() {
            return Err("a request with a recording takes no score".to_string());
        }
        let file = tokio::fs::File::open(audio).await.map_err(|error| format!("failed to open the audio: {error}"))?;
        let (name, mime) = audio_part(audio);
        let part = reqwest::multipart::Part::stream(reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file)))
            .file_name(name)
            .mime_str(mime)
            .map_err(|error| error.to_string())?;
        let options = serde_json::to_string(request).map_err(|error| error.to_string())?;
        let form = reqwest::multipart::Form::new().text("options", options).part("audio", part);
        let response =
            self.request(reqwest::Method::POST, "api/ai/generate").multipart(form).timeout(timeout).send().await.map_err(send_error)?;
        Self::started(response).await
    }

    /// The ranges of a music request, checked before either form is sent.
    fn check_music(request: &MusicRequest) -> Result<(), String> {
        if request.tags.trim().is_empty() || request.tags.chars().count() > MUSIC_TAGS_MAX_CHARS {
            return Err(format!("the tags are 1 to {MUSIC_TAGS_MAX_CHARS} characters"));
        }
        if request.lyrics.as_ref().is_some_and(|text| text.chars().count() > MUSIC_LYRICS_MAX_CHARS) {
            return Err(format!("the lyrics are at most {MUSIC_LYRICS_MAX_CHARS} characters"));
        }
        if request.duration.is_some_and(|seconds| !(ai_contract::music::MUSIC_MIN_SECONDS..=3_600).contains(&seconds)) {
            return Err("a piece of music is 5 to 3600 seconds".to_string());
        }
        if request.score.as_ref().is_some_and(|score| score.trim().is_empty() || score.chars().count() > SCORE_MAX_CHARS) {
            return Err(format!("a score is 1 to {SCORE_MAX_CHARS} characters"));
        }
        Ok(())
    }

    async fn started(response: reqwest::Response) -> Result<RemoteJob, String> {
        let JobReply { job } = json(response).await?;
        job.checked()
    }

    /// `GET /api/ai/jobs/{id}`.
    pub async fn job(&self, id: &str, timeout: Duration) -> Result<RemoteJob, String> {
        let response =
            self.request(reqwest::Method::GET, &format!("api/ai/jobs/{id}")).timeout(timeout).send().await.map_err(send_error)?;
        let job: RemoteJob = json(response).await?;
        let job = job.checked()?;
        if job.id != id {
            return Err("the engine answered for another job".to_string());
        }
        Ok(job)
    }

    /// `DELETE /api/ai/jobs/{id}`: a running job stops, a finished one's
    /// outputs go. A job the engine has forgotten is gone already.
    pub async fn delete_job(&self, id: &str, timeout: Duration) -> Result<(), String> {
        let response =
            self.request(reqwest::Method::DELETE, &format!("api/ai/jobs/{id}")).timeout(timeout).send().await.map_err(send_error)?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(failure(response).await)
        }
    }

    /// The job `id` to its end: asked about every [`JOB_POLL_INTERVAL`],
    /// `on_progress` told each answer. A cancel deletes it on the engine,
    /// which stops its work. A failed or cancelled job is an error; the done
    /// job is returned with its outputs (still on the engine: fetch them,
    /// then [`Self::delete_job`]).
    pub async fn await_job(
        &self,
        id: &str,
        cancel: &CancellationToken,
        max_wait: Duration,
        mut on_progress: impl FnMut(&RemoteJob),
    ) -> Result<RemoteJob, String> {
        const ASK_TIMEOUT: Duration = Duration::from_secs(30);
        // A few answers lost in a row (the node restarting its gateway) are
        // waited out; more end the job.
        const MISSES_ALLOWED: u32 = 5;
        let mut misses = 0;
        let started = tokio::time::Instant::now();
        loop {
            if started.elapsed() > max_wait {
                let _ = self.delete_job(id, ASK_TIMEOUT).await;
                return Err(format!("the engine did not finish the job within {} minutes", max_wait.as_secs() / 60));
            }
            let asked = tokio::select! {
                asked = self.job(id, ASK_TIMEOUT) => asked,
                _ = cancel.cancelled() => {
                    let _ = self.delete_job(id, ASK_TIMEOUT).await;
                    return Err("cancelled".to_string());
                }
            };
            match asked {
                Ok(job) => {
                    misses = 0;
                    on_progress(&job);
                    match job.state {
                        RemoteJobState::Done => return Ok(job),
                        RemoteJobState::Failed => {
                            let _ = self.delete_job(id, ASK_TIMEOUT).await;
                            return Err(job.failure());
                        }
                        RemoteJobState::Cancelled => return Err("the engine cancelled the job".to_string()),
                        RemoteJobState::Queued | RemoteJobState::Running => {}
                    }
                }
                Err(error) => {
                    misses += 1;
                    if misses > MISSES_ALLOWED {
                        let _ = self.delete_job(id, ASK_TIMEOUT).await;
                        return Err(error);
                    }
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(JOB_POLL_INTERVAL) => {}
                _ = cancel.cancelled() => {
                    let _ = self.delete_job(id, ASK_TIMEOUT).await;
                    return Err("cancelled".to_string());
                }
            }
        }
    }

    /// The text output `expected` of the done job `id` (a score), read into
    /// memory no further than `max_bytes`, of the kind `shape` takes and
    /// UTF-8.
    pub async fn fetch_job_text(&self, id: &str, index: usize, expected: &RemoteOutput, max_bytes: u64, timeout: Duration) -> Result<String, String> {
        if expected.bytes > max_bytes {
            return Err(format!("the output {} is larger than its limit", expected.name));
        }
        let response = self
            .request(reqwest::Method::GET, &format!("api/ai/jobs/{id}/outputs/{index}"))
            .timeout(timeout)
            .send()
            .await
            .map_err(send_error)?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        let content_type = content_type(&response);
        let body = crate::http::read_capped(response, expected.bytes as usize).await?;
        if body.truncated || body.bytes.len() as u64 != expected.bytes {
            return Err(format!("the output {} is not the size the job said", expected.name));
        }
        if !OutputShape::Score.accepts(&content_type, &body.bytes) {
            return Err(format!("the output {} is not what it says it is", expected.name));
        }
        String::from_utf8(body.bytes).map_err(|_| format!("the output {} is not UTF-8", expected.name))
    }

    /// `GET /api/ai/jobs/{id}/outputs/{index}`: the output `expected` (from
    /// the done job) written to `dest`, read no further than `max_bytes` nor
    /// past what the job said it is, and kept only when it is that many
    /// bytes of the kind `shape` takes. `dest` is removed on any failure.
    pub async fn fetch_job_output(
        &self,
        id: &str,
        index: usize,
        expected: &RemoteOutput,
        shape: OutputShape,
        dest: &Path,
        max_bytes: u64,
        timeout: Duration,
    ) -> Result<u64, String> {
        let fetched = self.fetch_output_into(id, index, expected, shape, dest, max_bytes, timeout).await;
        if fetched.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        fetched
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_output_into(
        &self,
        id: &str,
        index: usize,
        expected: &RemoteOutput,
        shape: OutputShape,
        dest: &Path,
        max_bytes: u64,
        timeout: Duration,
    ) -> Result<u64, String> {
        if expected.bytes > max_bytes {
            return Err(format!("the output {} is larger than its limit", expected.name));
        }
        let mut response = self
            .request(reqwest::Method::GET, &format!("api/ai/jobs/{id}/outputs/{index}"))
            .timeout(timeout)
            .send()
            .await
            .map_err(send_error)?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        if response.content_length().is_some_and(|length| length != expected.bytes) {
            return Err(format!("the output {} is not the size the job said", expected.name));
        }
        let content_type = content_type(&response);
        // Both sides without their parameters (`audio/flac; foo=bar` is `audio/flac`): the job may name
        // the kind with one, and so may the body's header (backend-contract-followup-2026-11-16.md).
        if essence(&content_type) != essence(&expected.content_type) {
            return Err(format!("the output {} is not the kind the job said", expected.name));
        }
        let mut file = tokio::fs::File::create(dest).await.map_err(|error| format!("failed to write the output: {error}"))?;
        let (mut written, mut head) = (0u64, Vec::with_capacity(16));
        while let Some(chunk) = response.chunk().await.map_err(send_error)? {
            written += chunk.len() as u64;
            if written > expected.bytes {
                return Err(format!("the output {} is larger than the job said", expected.name));
            }
            if head.len() < 16 {
                head.extend_from_slice(&chunk[..chunk.len().min(16 - head.len())]);
            }
            file.write_all(&chunk).await.map_err(|error| format!("failed to write the output: {error}"))?;
        }
        file.flush().await.map_err(|error| format!("failed to write the output: {error}"))?;
        if written != expected.bytes {
            return Err(format!("the output {} ended short", expected.name));
        }
        if !shape.accepts(&content_type, &head) {
            return Err(format!("the output {} is not what it says it is", expected.name));
        }
        Ok(written)
    }
}

/// The name and kind a recording is sent under: the file's own, when its
/// extension is one the engines read; a file without one — the backend's
/// cover recording, a FLAC in a temporary file — goes as `audio.flac`.
fn audio_part(audio: &Path) -> (String, &'static str) {
    let mime = match audio.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("wav") => Some("audio/wav"),
        Some("flac") => Some("audio/flac"),
        Some("mp3") => Some("audio/mpeg"),
        Some("ogg" | "opus") => Some("audio/ogg"),
        Some("m4a") => Some("audio/mp4"),
        _ => None,
    };
    match mime {
        Some(mime) => (audio.file_name().and_then(|name| name.to_str()).unwrap_or("audio").to_string(), mime),
        None => ("audio.flac".to_string(), "audio/flac"),
    }
}

/// A media type without its parameters (after `;`), trimmed and in lower case.
fn essence(content_type: &str) -> String {
    content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase()
}

fn content_type(response: &reqwest::Response) -> String {
    response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::super::mock::{Behavior, MockEngine};
    use super::*;

    const QUICK: Duration = Duration::from_secs(5);

    /// A directory of the test's own, removed when it ends.
    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("ai-router-heavy-ai-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn service(engine: &MockEngine) -> AiService {
        AiService::new(engine.client(), &engine.url, engine.key())
    }

    /// An engine that says `running` for ever does not hold the job for
    /// ever: past the wait it is deleted and the job fails.
    #[tokio::test]
    async fn a_job_that_never_finishes_is_given_up_on() {
        let engine = MockEngine::start().await;
        engine.set(Behavior { polls_to_finish: 100_000, ..Behavior::default() });
        let service = service(&engine);
        let job = service
            .generate_image(&ImageRequest { prompt: "x".to_string(), negative: None, width: 64, height: 64, count: 1, seed: None, steps: None, strength: None }, QUICK)
            .await
            .unwrap();
        let error = service.await_job(&job.id, &CancellationToken::new(), Duration::from_secs(2), |_| {}).await.unwrap_err();
        assert!(error.contains("did not finish"), "{error}");
        assert_eq!(engine.jobs(), 0, "the engine's job was deleted");
    }

    #[test]
    fn an_audio_kind_has_its_extension() {
        assert_eq!(audio_extension("audio/wav"), Some("wav"));
        assert_eq!(audio_extension("Audio/FLAC; charset=x"), Some("flac"));
        assert_eq!(audio_extension("audio/mpeg"), Some("mp3"));
        assert_eq!(audio_extension("audio/ogg"), Some("ogg"));
        assert_eq!(audio_extension("image/png"), None);
        assert_eq!(audio_extension("audio/midi"), None);
    }

    #[tokio::test]
    async fn speech_comes_back_as_a_wav_and_bad_requests_are_not_sent() {
        let engine = MockEngine::start().await;
        let service = service(&engine);
        let voices = service.voices(QUICK).await.unwrap();
        assert_eq!(voices[0].lang, "ja");
        let request = SpeechRequest { text: "こんにちは。", voice: &voices[0].id, speed: 1.0, lang: "ja" };
        let wav = service.speech(&request, QUICK).await.unwrap();
        assert!(OutputShape::Wav.accepts("audio/wav", &wav));

        let long = "あ".repeat(SPEECH_TEXT_MAX_CHARS + 1);
        let too_long = SpeechRequest { text: &long, ..request.clone() };
        assert!(service.speech(&too_long, QUICK).await.is_err());
        assert!(service.speech(&SpeechRequest { speed: 3.0, ..request.clone() }, QUICK).await.is_err());
        assert_eq!(engine.requests("speech"), 1, "the refused ones were not sent");

        let refused = service.speech(&SpeechRequest { voice: "nobody", ..request.clone() }, QUICK).await.unwrap_err();
        assert!(refused.contains("422 unsupported"), "{refused}");

        engine.set(Behavior { wrong_magic: true, ..Behavior::default() });
        assert!(service.speech(&request, QUICK).await.unwrap_err().contains("not a WAV"));
        let about = service.about(QUICK).await.unwrap();
        assert_eq!(about.engine, "mock");
        assert_eq!(about.credits[0].url, None, "a link that is not http(s) is dropped");
    }

    #[tokio::test]
    async fn a_job_runs_to_its_outputs_which_are_checked() {
        let engine = MockEngine::start().await;
        let service = service(&engine);
        let request = ImageRequest {
            prompt: "a lighthouse".to_string(),
            negative: None,
            width: 64,
            height: 48,
            count: 2,
            seed: None,
            steps: None,
            strength: None,
        };
        assert!(service.generate_image(&request, QUICK).await.unwrap_err().contains("steps of 16"));
        let job = service.generate_image(&ImageRequest { height: 64, ..request }, QUICK).await.unwrap();
        let mut seen = Vec::new();
        let done = service.await_job(&job.id, &CancellationToken::new(), JOB_MAX_WAIT, |job| seen.push(job.state)).await.unwrap();
        assert_eq!(seen.first(), Some(&RemoteJobState::Running));
        assert_eq!(done.outputs.len(), 2);
        let dir = Dir::new();
        for (index, output) in done.outputs.iter().enumerate() {
            let dest = dir.path().join(format!("{index}.png"));
            let bytes = service.fetch_job_output(&job.id, index, output, OutputShape::Png, &dest, IMAGE_OUTPUT_MAX_BYTES, QUICK).await.unwrap();
            assert_eq!(std::fs::metadata(&dest).unwrap().len(), bytes);
        }
        // Past the caller's limit: refused before a byte is read, nothing left.
        let dest = dir.path().join("small.png");
        assert!(service.fetch_job_output(&job.id, 0, &done.outputs[0], OutputShape::Png, &dest, 10, QUICK).await.is_err());
        assert!(!dest.exists());
        // Not the kind it says: refused, nothing left.
        assert!(service.fetch_job_output(&job.id, 0, &done.outputs[0], OutputShape::Wav, &dest, IMAGE_OUTPUT_MAX_BYTES, QUICK).await.is_err());
        assert!(!dest.exists());
        service.delete_job(&job.id, QUICK).await.unwrap();
        assert!(engine.deleted(&job.id));
    }

    #[tokio::test]
    async fn an_engine_that_lies_about_an_output_is_not_believed() {
        let engine = MockEngine::start().await;
        let service = service(&engine);
        engine.set(Behavior { longer_than_said: true, music: Some(super::super::mock::timed_music()), ..Behavior::default() });
        let request = MusicRequest { tags: "piano".to_string(), lyrics: None, duration: Some(30), seed: 1, plan: None, score: None, only_score: false, quality: None };
        let job = service.generate_music(&request, QUICK).await.unwrap();
        let done = service.await_job(&job.id, &CancellationToken::new(), JOB_MAX_WAIT, |_| {}).await.unwrap();
        let dir = Dir::new();
        let dest = dir.path().join("music.wav");
        let error = service.fetch_job_output(&job.id, 0, &done.outputs[0], OutputShape::Audio, &dest, MUSIC_OUTPUT_MAX_BYTES, QUICK).await.unwrap_err();
        assert!(error.contains("size") || error.contains("larger"), "{error}");
        assert!(!dest.exists());

        engine.set(Behavior { bad_job_id: true, ..Behavior::default() });
        assert!(service.job(&job.id, QUICK).await.unwrap_err().contains("outside the protocol"));
    }

    #[tokio::test]
    async fn a_cancel_deletes_the_job_on_the_engine_and_a_failure_is_said() {
        let engine = MockEngine::start().await;
        let service = service(&engine);
        engine.set(Behavior { polls_to_finish: 1_000, ..Behavior::default() });
        let dir = Dir::new();
        let wav = dir.path().join("in.wav");
        std::fs::write(&wav, super::super::mock::wav_bytes(4_000)).unwrap();
        let job = service.separate(&wav, &SeparationOptions { model: "two-stems".to_string(), stems: None }, QUICK).await.unwrap();
        let cancel = CancellationToken::new();
        let waiting = service.await_job(&job.id, &cancel, JOB_MAX_WAIT, |_| {});
        let (result, _) = tokio::join!(waiting, async {
            tokio::time::sleep(Duration::from_millis(1_500)).await;
            cancel.cancel();
        });
        assert_eq!(result.unwrap_err(), "cancelled");
        assert!(engine.deleted(&job.id), "the engine was told to stop");

        engine.set(Behavior { fail_jobs: true, ..Behavior::default() });
        let job = service.separate(&wav, &SeparationOptions { model: "two-stems".to_string(), stems: None }, QUICK).await.unwrap();
        let error = service.await_job(&job.id, &CancellationToken::new(), JOB_MAX_WAIT, |_| {}).await.unwrap_err();
        assert!(error.contains("failed"), "{error}");

        // Not a WAV: not sent.
        std::fs::write(&wav, b"ftypisom0000").unwrap();
        assert!(service.separate(&wav, &SeparationOptions { model: "two-stems".to_string(), stems: None }, QUICK).await.is_err());
        assert_eq!(service.separation_models(QUICK).await.unwrap()[0].stems, ["vocals", "instrumental"]);
    }

    #[tokio::test]
    async fn the_rows_key_goes_with_every_request() {
        let engine = MockEngine::start_with_key("secret").await;
        let service = service(&engine);
        assert!(service.about(QUICK).await.is_ok());
        let row = crate::config::AiEndpoint { api_key: Some("secret".to_string()), ..crate::config::AiEndpoint::new("kokoro", &engine.url, "gpu1") };
        assert!(AiService::for_row(engine.client(), &row).about(QUICK).await.is_ok());
        let bare = AiService::new(reqwest::Client::new(), &engine.url, None);
        assert!(bare.about(QUICK).await.unwrap_err().contains("401"));
        let wrong = AiService::new(reqwest::Client::new(), &engine.url, Some("other"));
        assert!(wrong.about(QUICK).await.unwrap_err().contains("401"));
    }

    #[test]
    fn shapes_need_the_type_and_the_bytes_to_agree() {
        let wav = super::super::mock::wav_bytes(10);
        assert!(OutputShape::Wav.accepts("audio/wav; charset=binary", &wav));
        assert!(OutputShape::Audio.accepts("audio/x-wav", &wav));
        assert!(!OutputShape::Wav.accepts("audio/flac", &wav));
        assert!(OutputShape::Audio.accepts("audio/flac", b"fLaC\0\0\0\x22"));
        assert!(OutputShape::Audio.accepts("audio/mpeg", b"ID3\x04"));
        assert!(OutputShape::Audio.accepts("audio/mpeg", &[0xFF, 0xFB, 0x90]));
        assert!(!OutputShape::Audio.accepts("audio/mpeg", b"<html>"));
        assert!(OutputShape::Audio.accepts("audio/ogg", b"OggS\0"));
        assert!(!OutputShape::Png.accepts("image/png", b"GIF89a"));
        assert_eq!(separation_stem_max_bytes(10), 20 + 1024 * 1024);
    }

    /// The output's kind is compared without its parameters on both sides: the job may say `audio/wav; foo=bar`, and so
    /// may the body's header; one side with a parameter and the other without is the same kind, and a different kind is not.
    #[tokio::test]
    async fn an_outputs_kind_is_compared_without_its_parameters() {
        let engine = MockEngine::start().await;
        engine.set(Behavior { polls_to_finish: 1, type_parameters: true, ..Behavior::default() });
        let service = service(&engine);
        let dir = Dir::new();
        let dest = dir.0.join("music.wav");
        let job = service
            .generate_music(&MusicRequest { tags: "calm".to_string(), lyrics: Some("la".to_string()), duration: None, seed: 1, plan: None, score: None, only_score: false, quality: None }, QUICK)
            .await
            .unwrap();
        let done = service.await_job(&job.id, &CancellationToken::new(), JOB_MAX_WAIT, |_| {}).await.unwrap();
        assert!(done.outputs[0].content_type.contains(';'), "{:?}", done.outputs[0]);
        let bytes = service.fetch_job_output(&job.id, 0, &done.outputs[0], OutputShape::Audio, &dest, MUSIC_OUTPUT_MAX_BYTES, QUICK).await.unwrap();
        assert!(bytes > 0);
        // The job names it without a parameter and the header has one (and the reverse): the same kind.
        let plain = RemoteOutput { content_type: "AUDIO/wav".to_string(), ..done.outputs[0].clone() };
        assert!(service.fetch_job_output(&job.id, 0, &plain, OutputShape::Audio, &dest, MUSIC_OUTPUT_MAX_BYTES, QUICK).await.is_ok());
        // Another kind is not.
        let other = RemoteOutput { content_type: "audio/flac".to_string(), ..done.outputs[0].clone() };
        let error = service.fetch_job_output(&job.id, 0, &other, OutputShape::Audio, &dest, MUSIC_OUTPUT_MAX_BYTES, QUICK).await.unwrap_err();
        assert!(error.contains("not the kind the job said"), "{error}");
    }

    /// `GET /api/ai/image` is optional: no route says nothing, and what is said is kept to the protocol's ranges.
    #[tokio::test]
    async fn what_a_picture_engine_takes_is_asked_and_kept_to_the_ranges() {
        let engine = MockEngine::start().await;
        let service = service(&engine);
        assert_eq!(service.image_capabilities(QUICK).await.unwrap(), None, "an engine with no such route");
        engine.set(Behavior { image: Some(serde_json::json!({"steps": [4, 2, 3, 3, 0, 500], "negative": false, "min_side": 64})), ..Behavior::default() });
        let said = service.image_capabilities(QUICK).await.unwrap().unwrap();
        assert_eq!((said.steps, said.negative, said.min_side), (Some(vec![2, 3, 4]), Some(false), Some(64)));
        // What is outside the ranges (a side that is not a multiple of 16, no step at all) is not said.
        engine.set(Behavior { image: Some(serde_json::json!({"steps": [], "min_side": 100})), ..Behavior::default() });
        assert_eq!(service.image_capabilities(QUICK).await.unwrap().unwrap(), ImageCapabilities::default());
        // A refusal of the engine's own is an error, not "says nothing".
        let keyed = MockEngine::start_with_key("a-key").await;
        let bare = AiService::new(reqwest::Client::new(), &keyed.url, None);
        assert!(bare.image_capabilities(QUICK).await.unwrap_err().contains("401"));
    }

    /// A line is an engine's refusal only when it is a `400`/`422` that says a code.
    #[test]
    fn a_refusal_is_a_400_or_a_422_that_says_its_code() {
        let refusal = Refusal::of("HTTP 400 invalid_request: steps 25 is not one of 2, 3, 4").unwrap();
        assert_eq!((refusal.status, refusal.code.as_str(), refusal.message.as_str()), (400, "invalid_request", "steps 25 is not one of 2, 3, 4"));
        assert_eq!(Refusal::of("HTTP 422 unsupported").unwrap().message, "");
        for not in ["HTTP 400: a body that is not the protocol's", "HTTP 400", "HTTP 401 unauthorized: no key", "HTTP 404 not_found: x", "HTTP 413 too_large: x", "HTTP 500 failed: x", "the AI service did not answer: x", "HTTP 400 Bad Request: x", "HTTP 400 a b: c"] {
            assert_eq!(Refusal::of(not), None, "{not}");
        }
    }
}
