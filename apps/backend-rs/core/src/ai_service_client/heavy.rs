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

/// The most text one speech request carries (Unicode scalar values); the
/// caller splits a longer text at its sentences.
pub const SPEECH_TEXT_MAX_CHARS: usize = 1_000;
/// The most one speech reply may be.
pub const SPEECH_MAX_BYTES: u64 = 32 * 1024 * 1024;
/// The most one generated image may be.
pub const IMAGE_OUTPUT_MAX_BYTES: u64 = 64 * 1024 * 1024;
/// The most one generated piece of music may be.
pub const MUSIC_OUTPUT_MAX_BYTES: u64 = 512 * 1024 * 1024;
/// The most one score may be: 64,000 characters of four bytes.
pub const SCORE_OUTPUT_MAX_BYTES: u64 = 256 * 1024;
/// The music protocols' text limits (`music-gen` and YuE2-Turbo's alike).
pub const MUSIC_TAGS_MAX_CHARS: usize = 2_000;
pub const MUSIC_LYRICS_MAX_CHARS: usize = 16_000;
pub const SCORE_MAX_CHARS: usize = 64_000;
/// The most outputs one job may have.
pub const JOB_OUTPUTS_MAX: usize = 16;
/// How often a running job is asked about.
pub const JOB_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// The longest a job may take, queued and running, before the backend gives
/// up on the engine and deletes it: a piece of music takes minutes, and an
/// engine that says `running` for ever would hold the GPU group and one of
/// the user's places for as long.
pub const JOB_MAX_WAIT: Duration = Duration::from_secs(3 * 3600);

const JSON_MAX_BYTES: usize = crate::http::AI_STATUS_MAX_BYTES;
const MESSAGE_MAX_CHARS: usize = 1_000;
const STAGE_MAX_CHARS: usize = 80;
const CREDITS_MAX: usize = 32;
const CREDIT_MAX_CHARS: usize = 500;

/// The most one stem of `input_bytes` of WAV may be: a stem is as long as
/// its input, and may come back in 32-bit samples.
pub fn separation_stem_max_bytes(input_bytes: u64) -> u64 {
    input_bytes.saturating_mul(2).saturating_add(1024 * 1024)
}

/// What an engine says of itself (`GET /api/ai/about`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct EngineAbout {
    pub engine: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    /// What the screens must show for it (a training set's attribution).
    #[serde(default)]
    pub credits: Vec<Credit>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct Credit {
    pub text: String,
    /// Only an `http(s)://` link is kept.
    #[serde(default)]
    pub url: Option<String>,
}

/// One voice of a speech engine (`GET /api/ai/voices`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct Voice {
    pub id: String,
    pub name: String,
    /// The language's primary tag (`ja`, `en`).
    pub lang: String,
}

/// One model of a separation engine (`GET /api/ai/models`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct SeparationModel {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    pub stems: Vec<String>,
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

/// The kind of bytes an output must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputShape {
    /// A PCM WAV (speech; the separation's stems may be FLAC too: `Audio`).
    Wav,
    /// WAV, FLAC, MP3 or Ogg.
    Audio,
    Png,
    /// A score: ABC as text (`text/vnd.abc`, or plain text), UTF-8.
    Score,
}

impl OutputShape {
    /// Whether `content_type` and the first bytes agree on a kind this shape
    /// takes.
    pub fn accepts(self, content_type: &str, head: &[u8]) -> bool {
        let essence = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        let wav = matches!(essence.as_str(), "audio/wav" | "audio/x-wav" | "audio/wave") && head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE";
        match self {
            OutputShape::Wav => wav,
            OutputShape::Audio => {
                wav || (essence == "audio/flac" && head.starts_with(b"fLaC"))
                    || (matches!(essence.as_str(), "audio/mpeg" | "audio/mp3")
                        && (head.starts_with(b"ID3") || (head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0)))
                    || (essence == "audio/ogg" && head.starts_with(b"OggS"))
            }
            OutputShape::Png => essence == "image/png" && head.starts_with(b"\x89PNG\r\n\x1a\n"),
            OutputShape::Score => matches!(essence.as_str(), "text/vnd.abc" | "text/plain") && !head.contains(&0),
        }
    }
}

/// The file extension of an audio `content_type` the protocol allows
/// (`OutputShape::Audio`); `None` for any other.
pub fn audio_extension(content_type: &str) -> Option<&'static str> {
    match content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("wav"),
        "audio/flac" => Some("flac"),
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/ogg" => Some("ogg"),
        _ => None,
    }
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
            .map(|voice| Voice { name: clip(&voice.name, 64), ..voice })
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
        let response =
            self.request(reqwest::Method::POST, "api/ai/generate").json(request).timeout(timeout).send().await.map_err(send_error)?;
        Self::started(response).await
    }

    /// `GET /api/ai/music` (`music-gen`): what the engine makes. One that
    /// does not answer it does not speak the protocol.
    pub async fn music_capabilities(&self, timeout: Duration) -> Result<super::music::MusicCapabilities, String> {
        let response = self.request(reqwest::Method::GET, "api/ai/music").timeout(timeout).send().await.map_err(send_error)?;
        let capabilities: super::music::MusicCapabilities = json(response).await?;
        capabilities.checked()
    }

    /// `POST /api/ai/generate` (`music-gen`): a job making one piece of
    /// music or its score, checked against the protocol's ranges first.
    pub async fn generate_music(&self, request: &MusicRequest, timeout: Duration) -> Result<RemoteJob, String> {
        if request.tags.trim().is_empty() || request.tags.chars().count() > MUSIC_TAGS_MAX_CHARS {
            return Err(format!("the tags are 1 to {MUSIC_TAGS_MAX_CHARS} characters"));
        }
        if request.lyrics.as_ref().is_some_and(|text| text.chars().count() > MUSIC_LYRICS_MAX_CHARS) {
            return Err(format!("the lyrics are at most {MUSIC_LYRICS_MAX_CHARS} characters"));
        }
        if request.duration.is_some_and(|seconds| !(5..=3_600).contains(&seconds)) {
            return Err("a piece of music is 5 to 3600 seconds".to_string());
        }
        if request.score.as_ref().is_some_and(|score| score.trim().is_empty() || score.chars().count() > SCORE_MAX_CHARS) {
            return Err(format!("a score is 1 to {SCORE_MAX_CHARS} characters"));
        }
        let response =
            self.request(reqwest::Method::POST, "api/ai/generate").json(request).timeout(timeout).send().await.map_err(send_error)?;
        Self::started(response).await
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
        if content_type.split(';').next().unwrap_or_default().trim() != expected.content_type.trim() {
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
            let dir = std::env::temp_dir().join(format!("rag-heavy-ai-{}", uuid::Uuid::new_v4().simple()));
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
            .generate_image(&ImageRequest { prompt: "x".to_string(), negative: None, width: 64, height: 64, count: 1, seed: None, steps: None }, QUICK)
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
        let request = MusicRequest { tags: "piano".to_string(), lyrics: None, duration: Some(30), seed: 1, plan: None, score: None, only_score: false };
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
}
