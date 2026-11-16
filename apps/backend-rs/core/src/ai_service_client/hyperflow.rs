//! HyperFlow H3 Flash's own API (`hyperflow`, new-backends-2026-11-15.md
//! section 1 (d)): `POST /api/jobs`, `GET /api/jobs`, `GET /api/jobs/<id>`,
//! `POST /api/jobs/<id>/cancel`, `GET /api/status`, `POST /api/offload`, and
//! the `/out/<id>.webm` of a finished job. A video with its sound for the kind
//! `video-gen`; the job of `kind: "video"` follows the engine's job
//! (`router::video_job`).
//!
//! The row's key goes as `X-API-Key`, to the row's URL only
//! ([`crate::http::RowServer::x_api_key`]). **Nothing the engine sends is
//! believed**: every body is read up to a limit and checked for its shape, the
//! job's id and state are checked, and the output is taken only by the one path
//! [`output_path`] allows (the engine's `url` is a path of the engine's own, never
//! an address to go to: a client that follows what an engine names is a client
//! that can be sent anywhere on the network of the engine's machine). The
//! client follows no redirect.
//!
//! What the engine does not give, and what is done about it:
//!
//! - **No key for a request that is sent again.** An answer of `POST /api/jobs`
//!   that is lost leaves a job on the engine that nobody follows (it runs to its
//!   end, minutes of the GPU). A start is therefore never sent twice after an
//!   answer that is lost: [`Hyperflow::submit`] looks at the engine's last jobs
//!   (`GET /api/jobs`) before and after, and stops the one job that is new if
//!   there is exactly one. When it cannot tell, it stops nothing, says so in
//!   its error (the logs), and the job fails. It is not exact: a job of another
//!   caller that began in the same moment makes it unsure.
//! - **A finished job's file is removed after it is taken**, by `DELETE /api/jobs/<id>`
//!   ([`Hyperflow::delete_job`]): the engine (backend-contract-followup-2026-11-16.md) has the route, and
//!   an older one has not (`404`/`405`: ignored, its `out/<id>.webm` stays on the engine's machine for
//!   the operator to clear). A failed delete never fails the clip.
//! - **No list of what it takes.** The values below are the documented ones
//!   (`GET /v1/engines` is made from them, `VideoEngines`).
//!
//! The wire is read as the engine's README has it ("AI-Router から呼ぶときの API" of
//! `sskrc/HyperFlow-H3-Flash-V100`, its pull request 1): the state from `state` (or `status`),
//! the progress from `progress` (a fraction), the failure from `error` (a line; an object with a
//! `message` is read too) and its `code` (`out_of_memory`, `timeout`, `invalid_input`, `failed`),
//! the file from `url`, and a refused request's `{"error": {"code", "message"}}`.
//! Not seen against the real engine.

use super::own_api::EngineState;
use crate::http::RowServer;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

/// `i2v` when a picture is given, `t2v` when not (`flf2v` and `ref` are not asked: a
/// job has one input file).
pub const MODES: [&str; 2] = ["t2v", "i2v"];
pub const STEPS: [u32; 2] = [4, 6];
pub const STEPS_DEFAULT: u32 = 4;
/// The frame counts the engine takes (17 n + 5), at [`FPS`].
pub const FRAMES: [u32; 5] = [56, 73, 90, 107, 124];
pub const FRAMES_DEFAULT: u32 = 56;
pub const FPS: u32 = 24;
pub const RESOLUTIONS: [&str; 5] = ["640x352", "704x384", "864x480", "1056x576", "1344x768"];
pub const RESOLUTION_DEFAULT: &str = "864x480";
/// The longest prompt it takes, in characters.
pub const PROMPT_MAX_CHARS: usize = 2000;
/// The largest seed it takes.
pub const SEED_MAX: u32 = 2_147_483_647;
/// The most the first picture may be, in bytes, as it is sent (it goes as base64 in the JSON).
pub const FIRST_PICTURE_MAX_BYTES: u64 = 8 * 1024 * 1024;
/// The most a finished video may be, in bytes.
pub const OUTPUT_MAX_BYTES: u64 = 512 * 1024 * 1024;
/// How long a job may take in all, from the first request to the video being taken: the
/// waits for a full engine (429, 503), the engine's queue (at most 8 jobs of minutes) and its
/// own work (a few minutes on one clip) are all in it, as one deadline (`submit` and `await_job`
/// are given the same instant).
pub const JOB_MAX_WAIT: Duration = Duration::from_secs(30 * 60);
/// The shortest wait before a refused start is sent again (a `Retry-After: 0` does not make a fast loop),
/// the longest taken as it is, and the wait when there is none.
pub const RETRY_AFTER_MIN: Duration = Duration::from_secs(1);
pub const RETRY_AFTER_MAX: Duration = Duration::from_secs(60);
pub const RETRY_AFTER_DEFAULT: Duration = Duration::from_secs(10);
/// How long a cancelled job is waited for to stop (the engine ends its `sd-cli` process).
const CANCEL_SETTLE: Duration = Duration::from_secs(60);

const JSON_MAX_BYTES: usize = crate::http::AI_STATUS_MAX_BYTES;
const MESSAGE_MAX_CHARS: usize = 1_000;
/// How many of the engine's last jobs are read (it lists 20).
const LIST_MAX: usize = 64;
const SEND_TIMEOUT: Duration = Duration::from_secs(120);
const ASK_TIMEOUT: Duration = Duration::from_secs(30);
const FETCH_TIMEOUT: Duration = Duration::from_secs(600);

/// The frame counts a clip of at most `seconds` may have: the engine's, cut to
/// the row's `max_duration` (`AiEndpoint::video_seconds_limit`).
pub fn frames_within(seconds: u32) -> Vec<u32> {
    FRAMES.iter().copied().filter(|frames| u64::from(*frames) <= u64::from(seconds) * u64::from(FPS)).collect()
}

/// A clip as the engine is asked for it (`POST /api/jobs`).
#[derive(Debug, Clone)]
pub struct VideoRequest {
    pub prompt: String,
    pub steps: u32,
    pub frames: u32,
    pub res: String,
    pub seed: u32,
    /// The first picture, as it is sent (`i2v`); none for `t2v`.
    pub first: Option<Vec<u8>>,
}

impl VideoRequest {
    /// The JSON body, when the request is one the engine takes: what it does not is
    /// not sent.
    fn body(&self) -> Result<bytes::Bytes, String> {
        use base64::Engine;
        if self.prompt.trim().is_empty() || self.prompt.chars().count() > PROMPT_MAX_CHARS {
            return Err(format!("the prompt is 1 to {PROMPT_MAX_CHARS} characters"));
        }
        if !STEPS.contains(&self.steps) || !FRAMES.contains(&self.frames) || !RESOLUTIONS.contains(&self.res.as_str()) || self.seed > SEED_MAX {
            return Err("a value the engine does not take".to_string());
        }
        let mut body = json!({"prompt": self.prompt, "mode": "t2v", "steps": self.steps, "frames": self.frames, "res": self.res, "seed": self.seed});
        if let Some(picture) = &self.first {
            if picture.is_empty() || picture.len() as u64 > FIRST_PICTURE_MAX_BYTES {
                return Err("the first picture is too large".to_string());
            }
            body["mode"] = json!("i2v");
            body["first"] = json!(base64::engine::general_purpose::STANDARD.encode(picture));
        }
        serde_json::to_vec(&body).map(bytes::Bytes::from).map_err(|error| error.to_string())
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

    /// It is not going to change: nothing runs for it any more.
    fn is_over(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// A job of the engine, as it said it and as it was checked.
#[derive(Debug, Clone, PartialEq)]
pub struct HyperflowJob {
    pub id: String,
    pub state: JobState,
    /// A fraction of 0 to 1, when the engine says one.
    pub progress: Option<f64>,
    /// Why it failed, cut to a length.
    pub error: Option<String>,
    /// The engine's word for the kind of failure (`out_of_memory`, `timeout`, `invalid_input`, `failed`),
    /// when it says one that is a token.
    pub code: Option<String>,
    /// What the engine says its output is (a path; not taken as it is: [`output_path`]).
    pub url: Option<String>,
}

/// The `code` of a job that ran out of memory (VRAM or RAM): the engine's word, as `mesh`'s `507` is.
pub const OUT_OF_MEMORY: &str = "out_of_memory";

impl HyperflowJob {
    /// Whether the engine failed the job for want of memory.
    pub fn is_out_of_memory(&self) -> bool {
        self.code.as_deref() == Some(OUT_OF_MEMORY)
    }

    pub fn failure(&self) -> String {
        let code = self.code.as_deref().map(|code| format!(" ({code})")).unwrap_or_default();
        match &self.error {
            Some(error) if !error.is_empty() => format!("the engine failed the job{code}: {error}"),
            _ => format!("the engine failed the job{code}"),
        }
    }
}

/// How [`Hyperflow::await_job`] did not end in a done job: out of memory is its own (the job's
/// `code`, as `mesh`'s `507`), and the rest is a line for the logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobEnd {
    OutOfMemory(String),
    Other(String),
}

impl JobEnd {
    pub fn is_out_of_memory(&self) -> bool {
        matches!(self, Self::OutOfMemory(_))
    }
}

impl std::fmt::Display for JobEnd {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfMemory(said) | Self::Other(said) => formatter.write_str(said),
        }
    }
}

impl From<String> for JobEnd {
    fn from(said: String) -> Self {
        Self::Other(said)
    }
}

fn is_token(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && text.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn clip(text: &str, max: usize) -> String {
    text.chars().filter(|ch| !ch.is_control()).take(max).collect()
}

/// The engine's progress as a fraction: a fractional number of 0 to 1 (the spec's unit, as it has
/// it); anything else (an integer, a percent, text) is not one, since what the field means is not
/// seen against the real engine and an `1` is as likely 1 % as all of it.
fn fraction(value: &Value) -> Option<f64> {
    value.as_f64().filter(|_| value.is_f64()).filter(|number| number.is_finite() && (0.0..=1.0).contains(number))
}

/// What the engine says of a job (`GET /api/jobs/<id>` and the entries of the list).
#[derive(serde::Deserialize)]
struct JobWire {
    id: String,
    #[serde(default, alias = "status")]
    state: String,
    #[serde(default)]
    progress: Option<Value>,
    #[serde(default)]
    error: Option<Value>,
    /// The kind of failure (a job that is `error`).
    #[serde(default)]
    code: Option<Value>,
    #[serde(default)]
    url: Option<String>,
    /// What the engine's list says a job was asked (not every engine's does).
    #[serde(default)]
    prompt: Option<Value>,
    #[serde(default)]
    seed: Option<Value>,
}

/// A job of the engine's list: what is read of it to tell a start's job from another caller's.
#[derive(Debug, Clone, PartialEq)]
struct Listed {
    id: String,
    state: String,
    prompt: Option<String>,
    seed: Option<u64>,
}

impl Listed {
    /// Whether the job may be the one `request` made: what the list says it was asked agrees (a list
    /// that says nothing of it agrees with any, and a prompt the list cut is a prefix).
    fn may_be(&self, request: &VideoRequest) -> bool {
        let prompt = self.prompt.as_deref().is_none_or(|said| request.prompt.starts_with(said) || said.starts_with(&request.prompt));
        prompt && self.seed.is_none_or(|seed| seed == u64::from(request.seed))
    }
}

impl JobWire {
    fn checked(self) -> Result<HyperflowJob, String> {
        if !is_token(&self.id, 64) {
            return Err("the engine sent a job id outside what it documents".to_string());
        }
        let state = JobState::parse(&self.state).ok_or_else(|| "the engine sent a job state outside what it documents".to_string())?;
        let token = |value: Option<&Value>| value.and_then(Value::as_str).filter(|code| is_token(code, 32)).map(str::to_string);
        // `error` is a line; an engine that sends the protocol's `{code, message}` there is read too.
        let (error, inner_code) = match self.error.filter(|error| !error.is_null()) {
            Some(Value::String(text)) => (Some(clip(&text, MESSAGE_MAX_CHARS)), None),
            Some(Value::Object(fields)) => (fields.get("message").and_then(Value::as_str).map(|text| clip(text, MESSAGE_MAX_CHARS)), token(fields.get("code"))),
            Some(other) => (Some(clip(&other.to_string(), MESSAGE_MAX_CHARS)), None),
            None => (None, None),
        };
        let code = token(self.code.as_ref()).or(inner_code);
        Ok(HyperflowJob { id: self.id, state, progress: self.progress.as_ref().and_then(fraction), error, code, url: self.url.map(|url| clip(&url, 2_000)) })
    }
}

/// The answer to a start: the job's id.
#[derive(serde::Deserialize)]
struct StartWire {
    id: String,
}

/// A failed reply as one line (the status, and what the body says, cut): for the logs. The engine's
/// `{"error": {"code", "message"}}` is written as `HTTP 429 queue_full: <message>`, the line a
/// refusal is read back from ([`super::heavy::Refusal`]); any other body is cut as it is.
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

async fn json_of<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> Result<T, String> {
    if !response.status().is_success() {
        return Err(failure(response).await);
    }
    crate::http::read_json_as_capped(response, JSON_MAX_BYTES).await.map_err(|error| format!("unexpected reply: {error}"))
}

fn send_error(error: reqwest::Error) -> String {
    // reqwest's text names the URL: the message goes to the logs and may reach a user (SR-51).
    format!("HyperFlow did not answer: {}", error.without_url())
}

/// How long a refusal asks to be waited: its `Retry-After` in seconds, at most
/// [`RETRY_AFTER_MAX`] and at least [`RETRY_AFTER_MIN`]; [`RETRY_AFTER_DEFAULT`] when it says
/// nothing that is one.
pub fn retry_wait(header: Option<&str>) -> Duration {
    header.and_then(|value| value.trim().parse::<u64>().ok()).map_or(RETRY_AFTER_DEFAULT, |seconds| Duration::from_secs(seconds).clamp(RETRY_AFTER_MIN, RETRY_AFTER_MAX))
}

/// The one path a finished job's video is taken by: `/out/<job id>.webm`, of the
/// job that was asked about. What the engine says its `url` is must be this, byte for
/// byte; an address of another host, another scheme, a `..`, a query, another job's file
/// (the engine may be shared, and its other callers' videos are theirs) or anything else is
/// refused. The job's id is the one the router holds and checked, never the engine's
/// word for another.
pub fn output_path(job_id: &str, url: &str) -> Result<String, String> {
    if !is_token(job_id, 64) || url != format!("/out/{job_id}.webm") {
        return Err("the engine named an output that is not its own file of this job".to_string());
    }
    Ok(url.to_string())
}

/// Whether `head` (the first bytes of a file) is a WebM's EBML header: the magic, a header
/// that fits in what is given, and a `DocType` of `webm` (or `matroska`) in it.
pub fn is_webm_head(head: &[u8]) -> bool {
    /// The length of an EBML variable-size integer from its first byte, and its value
    /// (with the length marker kept when `marker` is true: an element's id).
    fn vint(bytes: &[u8], marker: bool) -> Option<(usize, u64)> {
        let first = *bytes.first()?;
        let length = first.leading_zeros() as usize + 1;
        if length > 8 || bytes.len() < length {
            return None;
        }
        let mut value = if marker { u64::from(first) } else { u64::from(first) & ((1u64 << (8 - length)) - 1) };
        for byte in &bytes[1..length] {
            value = (value << 8) | u64::from(*byte);
        }
        Some((length, value))
    }
    if !head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return false;
    }
    let Some((size_length, size)) = vint(&head[4..], false) else { return false };
    let start = 4 + size_length;
    let Some(end) = usize::try_from(size).ok().and_then(|size| start.checked_add(size)).filter(|end| *end <= head.len()) else { return false };
    let mut rest = &head[start..end];
    while !rest.is_empty() {
        let Some((id_length, id)) = vint(rest, true) else { return false };
        let Some((length, size)) = vint(&rest[id_length..], false) else { return false };
        let body = id_length + length;
        let Some(data_end) = usize::try_from(size).ok().and_then(|size| body.checked_add(size)).filter(|end| *end <= rest.len()) else { return false };
        if id == 0x4282 {
            return matches!(&rest[body..data_end], b"webm" | b"matroska");
        }
        rest = &rest[data_end..];
    }
    false
}

/// What was found of a start whose answer was lost.
enum Lost {
    /// Nothing new on the engine.
    Nothing,
    /// The one job that was new, stopped.
    Stopped(String),
    /// It could not be told, and nothing was stopped.
    Unsure(&'static str),
}

/// HyperFlow at a row's URL.
#[derive(Debug, Clone)]
pub struct Hyperflow {
    server: RowServer,
}

impl Hyperflow {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: RowServer::x_api_key(client, base_url, api_key) }
    }

    pub fn base_url(&self) -> &str {
        self.server.base_url()
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.server.request(method, path)
    }

    /// How it is: `GET /api/status` (which loads nothing). The model is not resident
    /// (one `sd-cli` per job), so the engine is loaded exactly while a job runs
    /// or waits, and there is no size of it to say. Whether it works is read from
    /// `running` and `queue` when it names them; the rest of its answer is not read.
    pub async fn state(&self, timeout: Duration) -> Result<EngineState, String> {
        let response = self.request(reqwest::Method::GET, "api/status").timeout(timeout).send().await.map_err(send_error)?;
        let status: Value = json_of(response).await?;
        let Some(fields) = status.as_object() else {
            return Err("unexpected reply: the status is not an object".to_string());
        };
        let working = |value: &Value| match value {
            Value::Bool(flag) => *flag,
            Value::Number(number) => number.as_f64().is_some_and(|number| number > 0.0),
            Value::Array(items) => !items.is_empty(),
            Value::Object(items) => !items.is_empty(),
            _ => false,
        };
        let busy = ["running", "queue"].iter().filter_map(|key| fields.get(*key)).map(working).reduce(|a, b| a || b);
        Ok(EngineState { busy, loaded: busy, vram_bytes: None })
    }

    /// Let the device go (`POST /api/offload`, the GPU only, not forced). A job that runs
    /// is the engine's answer `409`: it is not let go, which is no failure. `ram` is never
    /// asked (it drops the page cache of the weights, and the next job reads them again).
    pub async fn unload(&self, timeout: Duration) -> Result<(), String> {
        let response = self.request(reqwest::Method::POST, "api/offload").json(&json!({"target": "gpu", "force": false})).timeout(timeout).send().await.map_err(send_error)?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::CONFLICT {
            Ok(())
        } else {
            Err(failure(response).await)
        }
    }

    /// `GET /api/jobs`: the engine's last jobs.
    async fn recent(&self, timeout: Duration) -> Result<Vec<Listed>, String> {
        let response = self.request(reqwest::Method::GET, "api/jobs").timeout(timeout).send().await.map_err(send_error)?;
        let listed: Value = json_of(response).await?;
        let entries = match &listed {
            Value::Array(entries) => entries,
            Value::Object(fields) => fields.get("jobs").and_then(Value::as_array).ok_or_else(|| "unexpected reply: no list of jobs".to_string())?,
            _ => return Err("unexpected reply: no list of jobs".to_string()),
        };
        let mut jobs = Vec::new();
        for entry in entries.iter().take(LIST_MAX) {
            let wire: JobWire = serde_json::from_value(entry.clone()).map_err(|error| format!("unexpected reply: {error}"))?;
            if is_token(&wire.id, 64) {
                let prompt = wire.prompt.as_ref().and_then(Value::as_str).map(str::to_string);
                jobs.push(Listed { id: wire.id, state: wire.state, prompt, seed: wire.seed.as_ref().and_then(Value::as_u64) });
            }
        }
        Ok(jobs)
    }

    /// A start whose answer did not come in whole (the request may have been taken): the jobs the
    /// engine has that it did not have before (`before`, read just before the request) and that
    /// may be this request's (`Listed::may_be`). Exactly one that is waiting or running is taken
    /// to be this start's, and stopped, and waited for until it is; none is nothing; anything else,
    /// or no `before`, is not told and **stops nothing**: a job of another caller that began in
    /// the same moment is not ours to stop.
    async fn find_lost(&self, before: Option<&[Listed]>, request: &VideoRequest) -> Lost {
        let Some(before) = before else { return Lost::Unsure("the engine's jobs were not read before the start") };
        let Ok(now) = self.recent(ASK_TIMEOUT).await else { return Lost::Unsure("the engine's jobs could not be read after the start") };
        let new: Vec<&Listed> = now.iter().filter(|job| !before.iter().any(|seen| seen.id == job.id) && matches!(job.state.as_str(), "queued" | "running") && job.may_be(request)).collect();
        match new.as_slice() {
            [] => Lost::Nothing,
            [job] => {
                let id = job.id.clone();
                match self.cancel(&id, ASK_TIMEOUT).await {
                    Ok(()) => {
                        self.settle(&id).await;
                        Lost::Stopped(id)
                    }
                    Err(_) => Lost::Unsure("the one new job could not be stopped"),
                }
            }
            _ => Lost::Unsure("more than one new job"),
        }
    }

    /// `said` (what went wrong with a start) with what was done about the job it may have made.
    async fn lost(&self, before: Option<&[Listed]>, request: &VideoRequest, said: String) -> String {
        match self.find_lost(before, request).await {
            Lost::Nothing => said,
            Lost::Stopped(id) => format!("{said}; stopped the job {id} that appeared on the engine"),
            Lost::Unsure(why) => format!("{said}; a job of the engine may be left running ({why})"),
        }
    }

    /// `POST /api/jobs`: the clip, and the job's id. The start is **never sent twice** after
    /// an answer that did not come in whole (see the module's words). What says the job was not
    /// made is not looked into: no connection, a request that could not be built, `3xx`, `4xx`
    /// (the engine's no), `5xx`; `429` and `503` are tried again after their `Retry-After` (one second
    /// at least, a minute at most) until `give_up_at`. What may have made the job and did not say its
    /// id (the connection broke or timed out after the request went, a success with no id) is looked
    /// into (`find_lost`), and ends the start.
    ///
    /// `cancel` is looked at before a request is sent and in the wait, never in a request that
    /// is on its way: the engine may have made the job already, and its id is in the answer,
    /// so a request dropped there would leave a job nobody can stop. A cancel that comes in a
    /// request is seen when its answer is in, and the job it made is stopped by its id and
    /// waited for until it has stopped (yue2-turbo-cancel-race-2026-11-01.md).
    pub async fn submit(&self, request: &VideoRequest, cancel: &CancellationToken, give_up_at: tokio::time::Instant) -> Result<String, String> {
        let body = request.body()?;
        loop {
            if cancel.is_cancelled() {
                return Err("cancelled".to_string());
            }
            let before = self.recent(ASK_TIMEOUT).await.ok();
            let sent = self
                .request(reqwest::Method::POST, "api/jobs")
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.clone())
                .timeout(SEND_TIMEOUT)
                .send()
                .await;
            let sent = match sent {
                Ok(sent) => sent,
                // Nothing went: the connection was not made, or the request could not be built.
                Err(error) if error.is_connect() || error.is_builder() => return Err(send_error(error)),
                Err(error) => return Err(self.lost(before.as_deref(), request, send_error(error)).await),
            };
            let status = sent.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                if tokio::time::Instant::now() >= give_up_at {
                    return Err(failure(sent).await);
                }
                let wait = retry_wait(sent.headers().get(reqwest::header::RETRY_AFTER).and_then(|value| value.to_str().ok()));
                tokio::select! {
                    _ = tokio::time::sleep(wait) => continue,
                    _ = cancel.cancelled() => return Err("cancelled".to_string()),
                }
            }
            if !status.is_success() {
                return Err(failure(sent).await);
            }
            let id = json_of::<StartWire>(sent).await.and_then(|start| if is_token(&start.id, 64) { Ok(start.id) } else { Err("the engine sent a job id outside what it documents".to_string()) });
            let id = match id {
                Ok(id) => id,
                Err(said) => return Err(self.lost(before.as_deref(), request, said).await),
            };
            if cancel.is_cancelled() {
                self.stop(&id).await;
                return Err("cancelled".to_string());
            }
            return Ok(id);
        }
    }

    /// `GET /api/jobs/<id>`.
    pub async fn job(&self, id: &str, timeout: Duration) -> Result<HyperflowJob, String> {
        self.job_if_known(id, timeout).await?.ok_or_else(|| "HTTP 404".to_string())
    }

    /// [`Self::job`], with a job the engine does not know (`404`: it has forgotten it, or it never was) as `None`.
    async fn job_if_known(&self, id: &str, timeout: Duration) -> Result<Option<HyperflowJob>, String> {
        if !is_token(id, 64) {
            return Err("not a job id".to_string());
        }
        let response = self.request(reqwest::Method::GET, &format!("api/jobs/{id}")).timeout(timeout).send().await.map_err(send_error)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let wire: JobWire = json_of(response).await?;
        let job = wire.checked()?;
        if job.id != id {
            return Err("the engine answered for another job".to_string());
        }
        Ok(Some(job))
    }

    /// `POST /api/jobs/<id>/cancel`: a running job's `sd-cli` ends. A job the engine has
    /// forgotten (404) or that is over (409) needs nothing.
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

    /// The job `id` stopped (a failed request to stop it is not waited on: the caller is giving
    /// up the job), and waited for until it is over ([`Self::settle`]).
    async fn stop(&self, id: &str) {
        let _ = self.cancel(id, ASK_TIMEOUT).await;
        self.settle(id).await;
    }

    /// Waited for, at most [`CANCEL_SETTLE`], until the job `id` is over or the engine does not know it
    /// (`404`: it has forgotten it, so nothing runs for it): the GPU is the engine's until its
    /// process is gone, so the caller does not give the device back before.
    async fn settle(&self, id: &str) {
        let _ = tokio::time::timeout(CANCEL_SETTLE, async {
            loop {
                match self.job_if_known(id, ASK_TIMEOUT).await {
                    Ok(None) => return,
                    Ok(Some(job)) if job.state.is_over() => return,
                    Ok(Some(_)) => {
                        let _ = self.cancel(id, ASK_TIMEOUT).await;
                    }
                    Err(_) => {}
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        })
        .await;
    }

    /// The job `id` to its end: asked about every second, `on_progress` told each answer.
    /// A cancel stops it on the engine and waits for that. A failed or cancelled job is an
    /// error (a job that ran out of memory, by its `code`, is [`JobEnd::OutOfMemory`]); the done job
    /// is returned, its video still on the engine ([`Self::fetch_output`]).
    pub async fn await_job(&self, id: &str, cancel: &CancellationToken, max_wait: Duration, mut on_progress: impl FnMut(&HyperflowJob)) -> Result<HyperflowJob, JobEnd> {
        // A few answers lost in a row are waited out; more end the job.
        const MISSES_ALLOWED: u32 = 5;
        let mut misses = 0;
        let started = tokio::time::Instant::now();
        loop {
            if started.elapsed() > max_wait {
                self.stop(id).await;
                return Err(format!("the engine did not finish the job within {} minutes", max_wait.as_secs() / 60).into());
            }
            let asked = tokio::select! {
                asked = self.job(id, ASK_TIMEOUT) => asked,
                _ = cancel.cancelled() => {
                    self.stop(id).await;
                    return Err("cancelled".to_string().into());
                }
            };
            match asked {
                Ok(job) => {
                    misses = 0;
                    on_progress(&job);
                    match job.state {
                        JobState::Done => return Ok(job),
                        JobState::Failed if job.is_out_of_memory() => return Err(JobEnd::OutOfMemory(job.failure())),
                        JobState::Failed => return Err(job.failure().into()),
                        JobState::Cancelled => return Err("the engine cancelled the job".to_string().into()),
                        JobState::Queued | JobState::Running => {}
                    }
                }
                Err(error) => {
                    misses += 1;
                    if misses > MISSES_ALLOWED {
                        self.stop(id).await;
                        return Err(error.into());
                    }
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                _ = cancel.cancelled() => {
                    self.stop(id).await;
                    return Err("cancelled".to_string().into());
                }
            }
        }
    }

    /// `DELETE /api/jobs/<id>`: the engine lets the job go, its record and its `out/<id>.webm`. Called
    /// when the video has been taken (or could not be); **no answer fails anything**: an engine
    /// that has not the route (`404`, `405`), a job that is not over (`409`) and a failure all leave the
    /// file on the engine for its operator, and the clip is made all the same. Whether it was
    /// let go is what is returned, for a test and the logs.
    pub async fn delete_job(&self, id: &str, timeout: Duration) -> bool {
        if !is_token(id, 64) {
            return false;
        }
        match self.request(reqwest::Method::DELETE, &format!("api/jobs/{id}")).timeout(timeout).send().await {
            Ok(response) => response.status().is_success(),
            Err(_) => false,
        }
    }

    /// The video of the done `job` written to `dest`: taken by the one path [`output_path`]
    /// allows, with a `200` that gives its length (no more than `max_bytes`), read no further
    /// than that and no shorter, and kept only when it begins as a WebM does. `dest` is
    /// removed on any failure, and on a `cancel` (the engine runs nothing for the job any more,
    /// so the caller is let go at once: the answer is `cancelled`).
    pub async fn fetch_output(&self, job: &HyperflowJob, dest: &Path, max_bytes: u64, cancel: &CancellationToken) -> Result<u64, String> {
        let fetched = tokio::select! {
            fetched = self.fetch_into(job, dest, max_bytes) => fetched,
            _ = cancel.cancelled() => Err("cancelled".to_string()),
        };
        if fetched.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        fetched
    }

    async fn fetch_into(&self, job: &HyperflowJob, dest: &Path, max_bytes: u64) -> Result<u64, String> {
        if job.state != JobState::Done {
            return Err("the job is not done".to_string());
        }
        let path = output_path(&job.id, job.url.as_deref().ok_or_else(|| "the done job names no output".to_string())?)?;
        let mut response = self.request(reqwest::Method::GET, &path).timeout(FETCH_TIMEOUT).send().await.map_err(send_error)?;
        // The client follows no redirect: a 3xx is a refusal here, and a 206 is not the whole file.
        if response.status() != reqwest::StatusCode::OK {
            return Err(failure(response).await);
        }
        let Some(length) = response.content_length() else {
            return Err("the output does not say how long it is".to_string());
        };
        if length == 0 || length > max_bytes {
            return Err("the output is empty or larger than its limit".to_string());
        }
        let mut file = tokio::fs::File::create(dest).await.map_err(|error| format!("failed to write the output: {error}"))?;
        let (mut written, mut head) = (0u64, Vec::with_capacity(64));
        while let Some(chunk) = response.chunk().await.map_err(send_error)? {
            written += chunk.len() as u64;
            if written > length {
                return Err("the output is longer than it said".to_string());
            }
            if head.len() < 64 {
                head.extend_from_slice(&chunk[..chunk.len().min(64 - head.len())]);
            }
            file.write_all(&chunk).await.map_err(|error| format!("failed to write the output: {error}"))?;
        }
        file.flush().await.map_err(|error| format!("failed to write the output: {error}"))?;
        if written != length {
            return Err("the output ended short".to_string());
        }
        if !is_webm_head(&head) {
            return Err("the output is not a WebM".to_string());
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests;
