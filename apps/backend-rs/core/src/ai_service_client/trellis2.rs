//! TRELLIS.2's own API (`trellis2`, trellis2-mesh-2026-11-30.md, sskrc/ai-router#22): a 3D
//! mesh with PBR textures from one picture, for the kind `mesh-gen`, in jobs the engine
//! runs and the router follows (`router::mesh_job`). The engine keeps TripoSR's API on the
//! same port too; a `trellis2` row speaks only this one (docs/backends/trellis2.md).
//!
//! `GET /api/status`, `GET /api/info`, `POST /api/jobs`, `GET /api/jobs/<id>`,
//! `POST /api/jobs/<id>/cancel`, `DELETE /api/jobs/<id>`, `GET /out/<id>.<glb|obj>` and
//! `POST /api/offload`, shaped as HyperFlow's (`super::hyperflow`). The row's key goes as
//! `X-API-Key`, to the row's URL only. **Nothing the engine sends is believed**: every body
//! is read up to a limit and checked, the job's id has to be the one asked, and the mesh is
//! taken only by the one path [`output_path`] allows and kept only when its form is a mesh's
//! (`triposr::check_mesh`). The client follows no redirect.
//!
//! - **The job's id is the router's** (`id` of `POST /api/jobs`, which the engine takes): a start
//!   whose answer is lost is sent again with the same id, and the engine answers with the job
//!   it already has. No job is left that nobody follows, and no list is compared.
//! - **A cancel is waited for**: the engine stops at its sampler's next step, or after its
//!   decode and bake, which cannot be stopped (30 to 40 s for `1024_cascade`). The GPU is the
//!   engine's until the job is over, so [`Trellis2::stop`] waits for that, at most
//!   [`SETTLE_MAX`], before the caller lets its turn go.
//! - **The sizes**: the engine loads its models stage by stage (`low_vram`), so it holds almost
//!   nothing between jobs and its peak depends on the pipeline. [`Trellis2::info`] reads each
//!   pipeline's measured peak (`pipelines.<name>.measured_peak_vram_mb`), which the router
//!   reserves for a job of that pipeline. [`Trellis2::state`] says no size: the status's
//!   `vram_reserved_mb` is what one stage holds at that moment.

use super::own_api::EngineState;
use super::triposr::MeshFormat;
use crate::http::RowServer;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

/// The pipelines the engine's documentation names; an engine may be started with more
/// (`1024`, `1536_cascade`), which its `/api/info` lists.
pub const PIPELINES_DOCUMENTED: [&str; 2] = ["512", "1024_cascade"];
pub const PIPELINE_DEFAULT: &str = "512";
pub const SEED_MAX: u32 = 2_147_483_647;
/// Each sampler stage's steps (`ss_steps`, `shape_steps`, `tex_steps`).
pub const STEPS_MIN: u32 = 1;
pub const STEPS_MAX: u32 = 50;
pub const STEPS_DEFAULT: u32 = 12;
/// Each stage's classifier-free guidance.
pub const GUIDANCE_MIN: f64 = 0.0;
pub const GUIDANCE_MAX: f64 = 20.0;
pub const SS_GUIDANCE_DEFAULT: f64 = 7.5;
pub const SHAPE_GUIDANCE_DEFAULT: f64 = 7.5;
pub const TEX_GUIDANCE_DEFAULT: f64 = 1.0;
/// The faces the mesh is brought down to.
pub const DECIMATION_MIN: u32 = 10_000;
pub const DECIMATION_MAX: u32 = 2_000_000;
pub const DECIMATION_DEFAULT: u32 = 500_000;
pub const TEXTURE_SIZES: [u32; 4] = [512, 1024, 2048, 4096];
pub const TEXTURE_SIZE_DEFAULT: u32 = 2048;
/// The texture's image format inside a glb (`webp` needs `EXT_texture_webp` of the viewer).
pub const TEXTURE_FORMATS: [&str; 2] = ["webp", "png"];
pub const TEXTURE_FORMAT_DEFAULT: &str = "webp";
pub const FOREGROUND_RATIO_MIN: f64 = 0.5;
pub const FOREGROUND_RATIO_MAX: f64 = 1.0;
/// TRELLIS.2's own crop: the object fills the picture (TripoSR's 0.85 makes it smaller).
pub const FOREGROUND_RATIO_DEFAULT: f64 = 1.0;
/// The most of the picture sent, as the router made it (a PNG of at most 2,048 on its long side);
/// it goes as base64 in the JSON, under the engine's 80 MiB.
pub const IMAGE_MAX_BYTES: u64 = 56 * 1024 * 1024;
/// The most of a mesh read (the router's `[files] max_file_mb` can lower it): a glb of the
/// defaults is some 20 MiB, an obj some 50 MiB.
pub const MESH_MAX_BYTES: u64 = 256 * 1024 * 1024;
/// How long a job may take in all, from the first request to the mesh being taken: the waits for a
/// full queue (`429`), the engine's queue of 8 and its own minutes (`1024_cascade` is 4 to 5).
pub const JOB_MAX_WAIT: Duration = Duration::from_secs(30 * 60);
/// The most a stopped job is waited for to be over (a decode and a bake are not stopped).
pub const SETTLE_MAX: Duration = Duration::from_secs(600);
/// The waits a refused start (`429`, `503`) is sent again after: its `Retry-After`, within these.
pub const RETRY_AFTER_MIN: Duration = Duration::from_secs(1);
pub const RETRY_AFTER_MAX: Duration = Duration::from_secs(60);
pub const RETRY_AFTER_DEFAULT: Duration = Duration::from_secs(30);

const JSON_MAX_BYTES: usize = crate::http::AI_STATUS_MAX_BYTES;
const MESSAGE_MAX_CHARS: usize = 1_000;
/// How many times a start whose answer was lost is sent again (with the same id).
const LOST_RETRIES: u32 = 3;
/// A body of 56 MiB as base64 goes over a slow link in minutes.
const SEND_TIMEOUT: Duration = Duration::from_secs(300);
const ASK_TIMEOUT: Duration = Duration::from_secs(30);
const FETCH_TIMEOUT: Duration = Duration::from_secs(600);
/// What a pipeline's measured peak can be: a number above it is not believed.
const VRAM_MAX_MB: f64 = 1024.0 * 1024.0;
/// How often a job is asked about.
const POLL: Duration = Duration::from_secs(1);

/// What `POST /api/jobs` is asked, as the router checked it.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshJobRequest {
    /// The router's id of the job (`[A-Za-z0-9_-]{1,64}`): the engine's id of it too.
    pub id: String,
    pub format: MeshFormat,
    pub pipeline: String,
    pub seed: u32,
    pub ss_steps: u32,
    pub shape_steps: u32,
    pub tex_steps: u32,
    pub ss_guidance: f64,
    pub shape_guidance: f64,
    pub tex_guidance: f64,
    pub decimation_target: u32,
    pub texture_size: u32,
    pub texture_format: String,
    pub remesh: bool,
    pub remove_background: bool,
    pub foreground_ratio: f64,
}

impl MeshJobRequest {
    /// The JSON body with `image` (a PNG the router made) as base64, when every value is one the
    /// engine documents; what it does not take is not sent.
    fn body(&self, image: &[u8]) -> Result<bytes::Bytes, String> {
        use base64::Engine;
        let steps = |steps: u32| (STEPS_MIN..=STEPS_MAX).contains(&steps);
        let guidance = |value: f64| value.is_finite() && (GUIDANCE_MIN..=GUIDANCE_MAX).contains(&value);
        let ok = is_token(&self.id, 64)
            && is_token(&self.pipeline, 32)
            && self.seed <= SEED_MAX
            && [self.ss_steps, self.shape_steps, self.tex_steps].into_iter().all(steps)
            && [self.ss_guidance, self.shape_guidance, self.tex_guidance].into_iter().all(guidance)
            && (DECIMATION_MIN..=DECIMATION_MAX).contains(&self.decimation_target)
            && TEXTURE_SIZES.contains(&self.texture_size)
            && TEXTURE_FORMATS.contains(&self.texture_format.as_str())
            && self.foreground_ratio.is_finite()
            && (FOREGROUND_RATIO_MIN..=FOREGROUND_RATIO_MAX).contains(&self.foreground_ratio);
        if !ok {
            return Err("a value the engine does not take".to_string());
        }
        if image.is_empty() || image.len() as u64 > IMAGE_MAX_BYTES {
            return Err("the picture is empty or too large".to_string());
        }
        let body = json!({
            "id": self.id,
            "image": base64::engine::general_purpose::STANDARD.encode(image),
            "format": self.format.as_str(),
            "pipeline": self.pipeline,
            "seed": self.seed,
            "ss_steps": self.ss_steps,
            "shape_steps": self.shape_steps,
            "tex_steps": self.tex_steps,
            "ss_guidance": self.ss_guidance,
            "shape_guidance": self.shape_guidance,
            "tex_guidance": self.tex_guidance,
            "decimation_target": self.decimation_target,
            "texture_size": self.texture_size,
            "texture_format": self.texture_format,
            "remesh": self.remesh,
            "remove_background": self.remove_background,
            "foreground_ratio": self.foreground_ratio,
        });
        serde_json::to_vec(&body).map(bytes::Bytes::from).map_err(|error| error.to_string())
    }
}

/// One pipeline the engine runs, as its `/api/info` says it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    pub name: String,
    /// The peak the engine measured of a job of it, in bytes, when it says a sane one.
    pub peak_vram_bytes: Option<u64>,
}

/// What `/api/info` says, as it was checked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Trellis2Info {
    pub pipelines: Vec<Pipeline>,
}

impl Trellis2Info {
    pub fn pipeline(&self, name: &str) -> Option<&Pipeline> {
        self.pipelines.iter().find(|pipeline| pipeline.name == name)
    }

    /// What the engine's documentation names, with no size: for an engine whose `/api/info` is not read.
    pub fn documented() -> Self {
        Self { pipelines: PIPELINES_DOCUMENTED.iter().map(|name| Pipeline { name: name.to_string(), peak_vram_bytes: None }).collect() }
    }

    /// Read from `/api/info`'s body: `pipelines` as an object of name to what is known of it, or as
    /// a list of objects that name themselves (`name` or `id`). A name that is not a short token is
    /// left out; a peak is `measured_peak_vram_mb` (or `peak_vram_mb`), a number of 1 MB to 1 TB.
    fn read(body: &Value) -> Result<Self, String> {
        let peak = |fields: &Map<String, Value>| {
            ["measured_peak_vram_mb", "peak_vram_mb"]
                .iter()
                .find_map(|key| fields.get(*key).and_then(Value::as_f64))
                .filter(|mb| mb.is_finite() && *mb >= 1.0 && *mb <= VRAM_MAX_MB)
                .map(|mb| (mb * 1024.0 * 1024.0) as u64)
        };
        let mut pipelines = Vec::new();
        match body.get("pipelines") {
            Some(Value::Object(named)) => {
                for (name, about) in named {
                    if is_token(name, 32) {
                        pipelines.push(Pipeline { name: name.clone(), peak_vram_bytes: about.as_object().and_then(peak) });
                    }
                }
            }
            Some(Value::Array(listed)) => {
                for about in listed {
                    let Some(fields) = about.as_object() else { continue };
                    let name = ["name", "id"].iter().find_map(|key| fields.get(*key).and_then(Value::as_str));
                    if let Some(name) = name.filter(|name| is_token(name, 32)) {
                        pipelines.push(Pipeline { name: name.to_string(), peak_vram_bytes: peak(fields) });
                    }
                }
            }
            _ => return Err("unexpected reply: the info names no pipelines".to_string()),
        }
        pipelines.truncate(16);
        if pipelines.is_empty() {
            return Err("unexpected reply: the info names no pipelines".to_string());
        }
        Ok(Self { pipelines })
    }
}

/// How a job of the engine stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    Done,
    /// The engine's `error`.
    Failed,
    Cancelled,
}

impl JobState {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "done" => Self::Done,
            "error" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }

    pub fn is_over(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// A job of the engine, as it said it and as it was checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Trellis2Job {
    pub id: String,
    pub state: JobState,
    /// The engine's stage (`waiting_gpu`, `sparse_structure`, `bake`, ...), a short token.
    pub stage: Option<String>,
    /// A fraction of 0 to 1.
    pub progress: Option<f64>,
    pub error: Option<String>,
    /// `out_of_memory`, `invalid_input`, `failed`.
    pub code: Option<String>,
    /// What the engine says its output is (a path; taken only as [`output_path`] allows).
    pub url: Option<String>,
}

pub const OUT_OF_MEMORY: &str = "out_of_memory";
pub const INVALID_INPUT: &str = "invalid_input";

impl Trellis2Job {
    pub fn failure(&self) -> String {
        let code = self.code.as_deref().map(|code| format!(" ({code})")).unwrap_or_default();
        match &self.error {
            Some(error) if !error.is_empty() => format!("the engine failed the job{code}: {error}"),
            _ => format!("the engine failed the job{code}"),
        }
    }
}

/// How [`Trellis2::await_job`] did not end in a done job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobEnd {
    /// It was cancelled (by the caller), and is over on the engine.
    Cancelled,
    /// The engine's `out_of_memory`.
    OutOfMemory(String),
    /// The engine's `invalid_input`: the picture is not one it can make a mesh of.
    InvalidInput(String),
    /// Anything else, a line for the logs.
    Other(String),
}

impl std::fmt::Display for JobEnd {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("cancelled"),
            Self::OutOfMemory(said) | Self::InvalidInput(said) | Self::Other(said) => formatter.write_str(said),
        }
    }
}

fn is_token(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && text.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn clip(text: &str, max: usize) -> String {
    text.chars().filter(|ch| !ch.is_control()).take(max).collect()
}

/// A fraction of 0 to 1 (the engine's unit); an integer or anything else is not taken as one.
fn fraction(value: &Value) -> Option<f64> {
    value.as_f64().filter(|_| value.is_f64() || value.as_u64() == Some(0)).filter(|number| number.is_finite() && (0.0..=1.0).contains(number))
}

#[derive(serde::Deserialize)]
struct JobWire {
    id: String,
    #[serde(default, alias = "status")]
    state: String,
    #[serde(default)]
    stage: Option<Value>,
    #[serde(default)]
    progress: Option<Value>,
    #[serde(default)]
    error: Option<Value>,
    #[serde(default)]
    code: Option<Value>,
    #[serde(default)]
    url: Option<Value>,
}

impl JobWire {
    fn checked(self) -> Result<Trellis2Job, String> {
        if !is_token(&self.id, 64) {
            return Err("the engine sent a job id outside what it documents".to_string());
        }
        let state = JobState::parse(&self.state).ok_or_else(|| "the engine sent a job state outside what it documents".to_string())?;
        let token = |value: Option<&Value>, max: usize| value.and_then(Value::as_str).filter(|text| is_token(text, max)).map(str::to_string);
        let (error, inner_code) = match self.error.filter(|error| !error.is_null()) {
            Some(Value::String(text)) => (Some(clip(&text, MESSAGE_MAX_CHARS)), None),
            Some(Value::Object(fields)) => (fields.get("message").and_then(Value::as_str).map(|text| clip(text, MESSAGE_MAX_CHARS)), token(fields.get("code"), 32)),
            Some(other) => (Some(clip(&other.to_string(), MESSAGE_MAX_CHARS)), None),
            None => (None, None),
        };
        Ok(Trellis2Job {
            id: self.id,
            state,
            stage: token(self.stage.as_ref(), 32),
            progress: self.progress.as_ref().and_then(fraction),
            error,
            code: token(self.code.as_ref(), 32).or(inner_code),
            url: self.url.as_ref().and_then(Value::as_str).map(|url| clip(url, 2_000)),
        })
    }
}

/// A failed reply as one line: `HTTP 429 queue_full: <message>` for the engine's
/// `{"error": {"code", "message"}}`, the line a refusal is read back from (`heavy::Refusal`).
async fn failure(response: reqwest::Response) -> String {
    let status = response.status().as_u16();
    let body = crate::http::read_error_body(response).await;
    let said = serde_json::from_str::<Value>(&body).ok().and_then(|value| {
        let error = value.get("error")?;
        let code = error.get("code")?.as_str().filter(|code| is_token(code, 32))?;
        let message = error.get("message").and_then(Value::as_str).map(|text| clip(text, MESSAGE_MAX_CHARS)).unwrap_or_default();
        Some(if message.is_empty() { format!("HTTP {status} {code}") } else { format!("HTTP {status} {code}: {message}") })
    });
    match said {
        Some(said) => said,
        None => match clip(body.trim(), MESSAGE_MAX_CHARS) {
            said if said.is_empty() => format!("HTTP {status}"),
            said => format!("HTTP {status}: {said}"),
        },
    }
}

async fn json_of(response: reqwest::Response) -> Result<Value, String> {
    if !response.status().is_success() {
        return Err(failure(response).await);
    }
    crate::http::read_json_as_capped(response, JSON_MAX_BYTES).await.map_err(|error| format!("unexpected reply: {error}"))
}

fn send_error(error: reqwest::Error) -> String {
    // reqwest's text names the URL: the message goes to the logs (SR-51).
    format!("TRELLIS.2 did not answer: {}", error.without_url())
}

/// How long a refusal asks to be waited: its `Retry-After` in seconds, within
/// [`RETRY_AFTER_MIN`] and [`RETRY_AFTER_MAX`]; [`RETRY_AFTER_DEFAULT`] when it says none.
pub fn retry_wait(header: Option<&str>) -> Duration {
    header.and_then(|value| value.trim().parse::<u64>().ok()).map_or(RETRY_AFTER_DEFAULT, |seconds| Duration::from_secs(seconds).clamp(RETRY_AFTER_MIN, RETRY_AFTER_MAX))
}

/// The one path a done job's mesh is taken by: `/out/<job id>.<format>`, of the job that was asked
/// about, byte for byte. Another host, a `..`, a query, another job's file, another format: refused.
pub fn output_path(job_id: &str, format: MeshFormat, url: &str) -> Result<String, String> {
    if !is_token(job_id, 64) || url != format!("/out/{job_id}.{}", format.as_str()) {
        return Err("the engine named an output that is not its own file of this job".to_string());
    }
    Ok(url.to_string())
}

/// TRELLIS.2 at a row's URL.
#[derive(Debug, Clone)]
pub struct Trellis2 {
    server: RowServer,
}

impl Trellis2 {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: RowServer::x_api_key(client, base_url, api_key) }
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.server.request(method, path)
    }

    /// How it is: `GET /api/status` (light: it asks CUDA nothing). `running` and `queue` say it
    /// works, `model_on_gpu` that its models hold the device. No size (see the module's words).
    pub async fn state(&self, timeout: Duration) -> Result<EngineState, String> {
        let response = self.request(reqwest::Method::GET, "api/status").timeout(timeout).send().await.map_err(send_error)?;
        let status = json_of(response).await?;
        let Some(fields) = status.as_object() else {
            return Err("unexpected reply: the status is not an object".to_string());
        };
        let working = |value: &Value| match value {
            Value::Bool(flag) => *flag,
            Value::Number(number) => number.as_f64().is_some_and(|number| number > 0.0),
            _ => false,
        };
        let busy = ["running", "queue"].iter().filter_map(|key| fields.get(*key)).map(working).reduce(|a, b| a || b);
        let loaded = fields.get("model_on_gpu").and_then(Value::as_bool);
        Ok(EngineState { busy, loaded, vram_bytes: None })
    }

    /// Whether the engine's models are in its memory (`model_in_memory` of `GET /api/status`): an engine
    /// left idle for 10 minutes lets its child process go, and its next job reads the models from the disk
    /// first (some 150 to 180 s on the V100). `None` when it does not say.
    pub async fn models_in_memory(&self, timeout: Duration) -> Option<bool> {
        let response = self.request(reqwest::Method::GET, "api/status").timeout(timeout).send().await.ok()?;
        json_of(response).await.ok()?.get("model_in_memory").and_then(Value::as_bool)
    }

    /// `GET /api/info`: the pipelines and what a job of each took.
    pub async fn info(&self, timeout: Duration) -> Result<Trellis2Info, String> {
        let response = self.request(reqwest::Method::GET, "api/info").timeout(timeout).send().await.map_err(send_error)?;
        Trellis2Info::read(&json_of(response).await?)
    }

    /// Let the device go (`POST /api/offload`, the GPU only). A job that runs is the engine's `409`:
    /// nothing is let go, which is no failure (the job is using it).
    pub async fn unload(&self, timeout: Duration) -> Result<(), String> {
        let response = self.request(reqwest::Method::POST, "api/offload").json(&json!({"target": "gpu"})).timeout(timeout).send().await.map_err(send_error)?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::CONFLICT {
            Ok(())
        } else {
            Err(failure(response).await)
        }
    }

    /// `POST /api/jobs` with the router's id: the job is made, or the engine's job of that id is
    /// answered. A start whose answer is lost (the request may have been taken) is sent again
    /// with the same id, a few times; `429`/`503` after their `Retry-After`, until `give_up_at`; any
    /// other refusal is an error. A cancel is looked at between requests, never in one that is on
    /// its way: a job made by then is stopped by its id and waited for.
    pub async fn submit(&self, request: &MeshJobRequest, image: &[u8], cancel: &CancellationToken, give_up_at: tokio::time::Instant) -> Result<(), String> {
        let body = request.body(image)?;
        let mut lost = 0;
        // Whether a request may have made the job (it went, and its answer was not read).
        let mut may_exist = false;
        loop {
            if cancel.is_cancelled() {
                if may_exist {
                    self.stop(&request.id).await;
                }
                return Err("cancelled".to_string());
            }
            let sent = self
                .request(reqwest::Method::POST, "api/jobs")
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.clone())
                .timeout(SEND_TIMEOUT)
                .send()
                .await;
            let sent = match sent {
                Ok(sent) => sent,
                Err(error) if (error.is_connect() || error.is_builder()) && !may_exist => return Err(send_error(error)),
                Err(error) => {
                    may_exist = true;
                    lost += 1;
                    if lost > LOST_RETRIES || tokio::time::Instant::now() >= give_up_at {
                        self.stop(&request.id).await;
                        return Err(format!("{}; the start was sent {lost} times", send_error(error)));
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
            };
            let status = sent.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                if tokio::time::Instant::now() >= give_up_at {
                    return Err(failure(sent).await);
                }
                let wait = retry_wait(sent.headers().get(reqwest::header::RETRY_AFTER).and_then(|value| value.to_str().ok()));
                tokio::select! {
                    _ = tokio::time::sleep(wait) => continue,
                    _ = cancel.cancelled() => continue,
                }
            }
            if !status.is_success() {
                return Err(failure(sent).await);
            }
            let said = json_of(sent).await;
            let id = said.as_ref().ok().and_then(|value| value.get("id")).and_then(Value::as_str).map(str::to_string);
            match id {
                Some(id) if id == request.id => {}
                // A success that is not read whole, or names another job: the request's job may be
                // there; asked again by the same id.
                _ => {
                    may_exist = true;
                    lost += 1;
                    if lost > LOST_RETRIES {
                        self.stop(&request.id).await;
                        return Err("the engine's answer to the start did not name the job".to_string());
                    }
                    continue;
                }
            }
            if cancel.is_cancelled() {
                self.stop(&request.id).await;
                return Err("cancelled".to_string());
            }
            return Ok(());
        }
    }

    /// `GET /api/jobs/<id>`; a job the engine does not know (`404`) is `None`.
    pub async fn job(&self, id: &str, timeout: Duration) -> Result<Option<Trellis2Job>, String> {
        if !is_token(id, 64) {
            return Err("not a job id".to_string());
        }
        let response = self.request(reqwest::Method::GET, &format!("api/jobs/{id}")).timeout(timeout).send().await.map_err(send_error)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let wire: JobWire = serde_json::from_value(json_of(response).await?).map_err(|error| format!("unexpected reply: {error}"))?;
        let job = wire.checked()?;
        if job.id != id {
            return Err("the engine answered for another job".to_string());
        }
        Ok(Some(job))
    }

    /// `POST /api/jobs/<id>/cancel`. A job the engine does not know (`404`) or that is over (`409`)
    /// needs nothing.
    pub async fn cancel(&self, id: &str, timeout: Duration) -> Result<(), String> {
        if !is_token(id, 64) {
            return Err("not a job id".to_string());
        }
        let response = self.request(reqwest::Method::POST, &format!("api/jobs/{id}/cancel")).timeout(timeout).send().await.map_err(send_error)?;
        let status = response.status();
        if status.is_success() || status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::CONFLICT {
            Ok(())
        } else {
            Err(failure(response).await)
        }
    }

    /// The job `id` stopped and waited for until it is over or forgotten, at most [`SETTLE_MAX`]
    /// (the cancel is sent again while it is not seen asked). Whether it was seen over; one that is
    /// not is logged by the caller, whose turn is let go while the engine may still run it.
    pub async fn stop(&self, id: &str) -> bool {
        let _ = self.cancel(id, ASK_TIMEOUT).await;
        self.settle(id, SETTLE_MAX).await
    }

    async fn settle(&self, id: &str, limit: Duration) -> bool {
        tokio::time::timeout(limit, async {
            loop {
                match self.job(id, ASK_TIMEOUT).await {
                    Ok(None) => return,
                    Ok(Some(job)) if job.state.is_over() => return,
                    Ok(Some(_)) => {
                        let _ = self.cancel(id, ASK_TIMEOUT).await;
                    }
                    Err(_) => {}
                }
                tokio::time::sleep(POLL).await;
            }
        })
        .await
        .is_ok()
    }

    /// The job `id` to its end: asked about every second, `on_progress` told each answer, until
    /// `give_up_at`. A cancel, the deadline or too many lost answers stop it on the engine and wait
    /// for that ([`Self::stop`]) before returning: when this returns, nothing of the job runs (or
    /// the stop's wait ran out, which the error says).
    pub async fn await_job(&self, id: &str, cancel: &CancellationToken, give_up_at: tokio::time::Instant, mut on_progress: impl FnMut(&Trellis2Job)) -> Result<Trellis2Job, JobEnd> {
        const MISSES_ALLOWED: u32 = 5;
        let mut misses = 0;
        let stopped = |said: String, settled: bool| if settled { said } else { format!("{said}; the engine was still running it when the router gave up waiting") };
        loop {
            if tokio::time::Instant::now() >= give_up_at {
                let settled = self.stop(id).await;
                return Err(JobEnd::Other(stopped(format!("the engine did not finish the job within {} minutes", JOB_MAX_WAIT.as_secs() / 60), settled)));
            }
            let asked = tokio::select! {
                asked = self.job(id, ASK_TIMEOUT) => asked,
                _ = cancel.cancelled() => {
                    self.stop(id).await;
                    return Err(JobEnd::Cancelled);
                }
            };
            match asked {
                Ok(Some(job)) => {
                    misses = 0;
                    on_progress(&job);
                    match job.state {
                        JobState::Done => return Ok(job),
                        JobState::Failed if job.code.as_deref() == Some(OUT_OF_MEMORY) => return Err(JobEnd::OutOfMemory(job.failure())),
                        JobState::Failed if job.code.as_deref() == Some(INVALID_INPUT) => return Err(JobEnd::InvalidInput(job.failure())),
                        JobState::Failed => return Err(JobEnd::Other(job.failure())),
                        JobState::Cancelled => return Err(JobEnd::Other("the engine cancelled the job".to_string())),
                        JobState::Queued | JobState::Running => {}
                    }
                }
                // Forgotten: nothing runs for it.
                Ok(None) => return Err(JobEnd::Other("the engine does not know the job any more".to_string())),
                Err(error) => {
                    misses += 1;
                    if misses > MISSES_ALLOWED {
                        let settled = self.stop(id).await;
                        return Err(JobEnd::Other(stopped(error, settled)));
                    }
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(POLL) => {}
                _ = cancel.cancelled() => {
                    self.stop(id).await;
                    return Err(JobEnd::Cancelled);
                }
            }
        }
    }

    /// `DELETE /api/jobs/<id>`: the engine lets the job and its file go. No answer fails anything (it
    /// would be gone in an hour anyway); whether it was let go is returned, for a test.
    pub async fn delete_job(&self, id: &str, timeout: Duration) -> bool {
        if !is_token(id, 64) {
            return false;
        }
        match self.request(reqwest::Method::DELETE, &format!("api/jobs/{id}")).timeout(timeout).send().await {
            Ok(response) => response.status().is_success(),
            Err(_) => false,
        }
    }

    /// The mesh of the done `job` written to `dest`: by the one path [`output_path`] allows, a `200`
    /// with the content type the engine documents for `format` and a length within `max_bytes`, read
    /// no further than that and no shorter, and kept only when its form is a mesh's
    /// (`triposr::check_mesh`). `dest` is removed on any failure and on a cancel.
    pub async fn fetch_output(&self, job: &Trellis2Job, format: MeshFormat, dest: &Path, max_bytes: u64, cancel: &CancellationToken) -> Result<u64, String> {
        let fetched = tokio::select! {
            fetched = self.fetch_into(job, format, dest, max_bytes) => fetched,
            _ = cancel.cancelled() => Err("cancelled".to_string()),
        };
        if fetched.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        fetched
    }

    async fn fetch_into(&self, job: &Trellis2Job, format: MeshFormat, dest: &Path, max_bytes: u64) -> Result<u64, String> {
        if job.state != JobState::Done {
            return Err("the job is not done".to_string());
        }
        let path = output_path(&job.id, format, job.url.as_deref().ok_or_else(|| "the done job names no output".to_string())?)?;
        let mut response = self.request(reqwest::Method::GET, &path).timeout(FETCH_TIMEOUT).send().await.map_err(send_error)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(failure(response).await);
        }
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or_default();
        if !format.is_said_by_the_engine(content_type) {
            return Err("the output is not of the content type the engine documents".to_string());
        }
        let Some(length) = response.content_length() else {
            return Err("the output does not say how long it is".to_string());
        };
        if length == 0 || length > max_bytes {
            return Err("the output is empty or larger than its limit".to_string());
        }
        let mut file = tokio::fs::File::create(dest).await.map_err(|error| format!("failed to write the output: {error}"))?;
        let mut written = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(send_error)? {
            written += chunk.len() as u64;
            if written > length {
                return Err("the output is longer than it said".to_string());
            }
            file.write_all(&chunk).await.map_err(|error| format!("failed to write the output: {error}"))?;
        }
        file.flush().await.map_err(|error| format!("failed to write the output: {error}"))?;
        drop(file);
        if written != length {
            return Err("the output ended short".to_string());
        }
        let dest = dest.to_path_buf();
        tokio::task::spawn_blocking(move || super::triposr::check_mesh(&dest, format, written)).await.map_err(|error| error.to_string())??;
        Ok(written)
    }
}

#[cfg(test)]
mod tests;
