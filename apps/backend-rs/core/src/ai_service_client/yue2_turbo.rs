//! The client of YuE2-Turbo's own API (NoizAI/YuE2-Turbo at 7c88813b): the
//! family `yue2-turbo` (yue2-music-backends-2026-10-29.md, the API as its
//! source has it in yue2-capabilities-2026-10-29.md 9).
//!
//! Turbo is not an engine of docs/ai-service-protocols.md's jobs: its jobs
//! are made at `/v1/jobs` (or `/v1/covers` from a recording), asked about
//! until their `status` ends, stopped by `POST .../cancel` and never deleted,
//! and their artifacts are a FLAC and the score. A full queue answers 429
//! with `Retry-After`. As with the other engines, nothing it sends is
//! trusted: every body is read up to a limit and checked for its shape.

use super::music::MusicPlan;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

/// The most a recording sent for a cover may be (Turbo's body limit).
pub const COVER_MAX_BYTES: u64 = 40 * 1024 * 1024;
/// The most candidates one request makes (`n`).
pub const MAX_CANDIDATES: u8 = 2;

const JSON_MAX_BYTES: usize = crate::http::AI_STATUS_MAX_BYTES;
const MESSAGE_MAX_CHARS: usize = 1_000;
const STAGE_MAX_CHARS: usize = 80;
/// How long a full or starting server is waited for before the job gives
/// up on it.
const REFUSED_MAX_WAIT: Duration = Duration::from_secs(1_800);
/// The longest `Retry-After` taken as it is.
const RETRY_AFTER_MAX: Duration = Duration::from_secs(60);

/// A song (`POST /v1/jobs`).
#[derive(Debug, Clone, Serialize)]
pub struct TurboRequest {
    pub n: u8,
    pub style: String,
    pub lyrics: String,
    pub cot: MusicPlan,
    pub seed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abc: Option<String>,
}

/// A cover of a recording (`POST /v1/covers`): Turbo transcribes its melody
/// and sings it in `style` with `lyrics`.
#[derive(Debug, Clone)]
pub struct TurboCover {
    pub style: String,
    pub lyrics: String,
    pub seed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurboStatus {
    Queued,
    Running,
    Succeeded,
    /// Done, cut at a token limit: the audio is there and may end early.
    Truncated,
    Failed,
    Cancelled,
    /// A pair with one candidate made and one not.
    PartialFailed,
}

impl TurboStatus {
    fn is_over(self) -> bool {
        !matches!(self, TurboStatus::Queued | TurboStatus::Running)
    }

    /// It has artifacts to fetch.
    pub fn made(self) -> bool {
        matches!(self, TurboStatus::Succeeded | TurboStatus::Truncated)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TurboTokens {
    #[serde(default)]
    pub abc: u64,
    #[serde(default)]
    pub semantic: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TurboTruncated {
    #[serde(default)]
    pub abc: bool,
    #[serde(default)]
    pub semantic: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct TurboResult {
    #[serde(default)]
    pub audio_seconds: Option<f64>,
    /// `None` for a song made without a score (`cot: off`).
    #[serde(default)]
    pub score_url: Option<String>,
    #[serde(default)]
    pub truncated: TurboTruncated,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TurboError {
    pub code: String,
    #[serde(default)]
    pub message: String,
}

/// A job as Turbo says it, checked here: a song of its own, or the group of
/// an `n: 2` request with its two candidates.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TurboJob {
    pub id: String,
    pub status: TurboStatus,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub tokens: Option<TurboTokens>,
    #[serde(default)]
    pub result: Option<TurboResult>,
    #[serde(default)]
    pub error: Option<TurboError>,
    /// `group` for a pair.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub candidates: Vec<TurboJob>,
    /// A candidate's seed.
    #[serde(default)]
    pub seed: Option<u64>,
}

fn is_token(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn clip(text: &str, max: usize) -> String {
    text.chars().filter(|ch| !ch.is_control()).take(max).collect()
}

impl TurboJob {
    fn checked(mut self) -> Result<Self, String> {
        if !is_token(&self.id) {
            return Err("YuE2-Turbo sent a job id outside its API".to_string());
        }
        self.stage = self.stage.map(|stage| clip(&stage, STAGE_MAX_CHARS)).filter(|stage| !stage.is_empty());
        if let Some(error) = self.error.as_mut() {
            error.code = clip(&error.code, 32);
            error.message = clip(&error.message, MESSAGE_MAX_CHARS);
        }
        if self.candidates.len() > usize::from(MAX_CANDIDATES) {
            return Err("YuE2-Turbo sent more candidates than were asked".to_string());
        }
        self.candidates = self.candidates.into_iter().map(TurboJob::checked).collect::<Result<_, _>>()?;
        Ok(self)
    }

    /// The songs it is: the candidates of a pair, or itself.
    pub fn songs(&self) -> Vec<&TurboJob> {
        if self.kind.as_deref() == Some("group") {
            self.candidates.iter().collect()
        } else {
            vec![self]
        }
    }

    /// Whether this song was cut at a token limit.
    pub fn truncated(&self) -> bool {
        self.status == TurboStatus::Truncated || self.result.as_ref().is_some_and(|result| result.truncated.abc || result.truncated.semantic)
    }

    /// Why it failed, in words (Turbo's codes: `timeout`, `invalid_generation`,
    /// `inference_failed`, `worker_interrupted`).
    pub fn failure(&self) -> String {
        let Some(error) = &self.error else { return "YuE2-Turbo failed the job".to_string() };
        let what = match error.code.as_str() {
            "timeout" => "YuE2-Turbo did not finish within its own time limit",
            "invalid_generation" => "YuE2-Turbo could not generate from the input (check the score and the length of the lyrics)",
            "worker_interrupted" => "YuE2-Turbo restarted during the job",
            _ => "YuE2-Turbo failed the job",
        };
        if error.message.is_empty() {
            format!("{what} ({})", error.code)
        } else {
            format!("{what} ({}): {}", error.code, error.message)
        }
    }
}

/// What `/internal/load` says.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TurboLoad {
    pub ready: bool,
    #[serde(default)]
    pub active_requests: u64,
    #[serde(default)]
    pub queue_depth: u64,
}

#[derive(Deserialize)]
struct Detail {
    detail: Value,
}

/// A failed reply as one line: the status and FastAPI's `detail` (a
/// message, or the first of a validation's errors).
async fn failure(response: reqwest::Response) -> String {
    let status = response.status().as_u16();
    let body = crate::http::read_error_body(response).await;
    let detail = serde_json::from_str::<Detail>(&body).ok().map(|Detail { detail }| match detail {
        Value::String(text) => text,
        Value::Array(errors) => errors.first().and_then(|error| error.get("msg")).and_then(Value::as_str).unwrap_or_default().to_string(),
        _ => String::new(),
    });
    match detail.filter(|text| !text.trim().is_empty()) {
        Some(text) => format!("HTTP {status}: {}", clip(&text, MESSAGE_MAX_CHARS)),
        None if body.trim().is_empty() => format!("HTTP {status}"),
        None => format!("HTTP {status}: {}", clip(body.trim(), MESSAGE_MAX_CHARS)),
    }
}

/// A 2xx's JSON, read up to its limit; a refusal as [`failure`] says it.
async fn json<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> Result<T, String> {
    match response.status().is_success() {
        true => crate::http::read_json_as_capped(response, JSON_MAX_BYTES).await.map_err(|error| format!("unexpected reply from YuE2-Turbo: {error}")),
        false => Err(failure(response).await),
    }
}

fn send_error(error: reqwest::Error) -> String {
    format!("YuE2-Turbo did not answer: {}", error.without_url())
}

/// How long a refusal asks to be waited: its `Retry-After`, at most a
/// minute; five seconds when it says nothing.
fn retry_after(response: &reqwest::Response) -> Duration {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map_or(Duration::from_secs(5), |seconds| Duration::from_secs(seconds).min(RETRY_AFTER_MAX))
}

/// The YuE2-Turbo server of an endpoint row: its URL and its key.
#[derive(Debug, Clone)]
pub struct Yue2Turbo {
    server: crate::http::RowServer,
}

impl Yue2Turbo {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: crate::http::RowServer::new(client, base_url, api_key) }
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.server.request(method, path)
    }

    /// `GET /internal/load` (with the key): whether it takes work, and how
    /// much it has. A wrong key answers 401 here, as it would on a job.
    pub async fn load(&self, timeout: Duration) -> Result<TurboLoad, String> {
        let response = self.request(reqwest::Method::GET, "internal/load").timeout(timeout).send().await.map_err(send_error)?;
        json(response).await
    }

    /// `POST /v1/jobs`: a song (two for `n: 2`). A full queue or a server
    /// still loading is waited out as its `Retry-After` says, until
    /// `cancel`. `key` is the `Idempotency-Key`: a request sent again is the
    /// same job.
    pub async fn submit(&self, request: &TurboRequest, key: &str, cancel: &CancellationToken) -> Result<TurboJob, String> {
        if !(1..=MAX_CANDIDATES).contains(&request.n) {
            return Err(format!("a request makes 1 to {MAX_CANDIDATES} songs"));
        }
        if request.abc.is_some() && request.cot == MusicPlan::Off {
            return Err("a score needs a plan (cot full or melody)".to_string());
        }
        self.admitted(cancel, || self.request(reqwest::Method::POST, "v1/jobs").header("Idempotency-Key", key).json(request)).await
    }

    /// `POST /v1/covers`: the recording at `audio` (made by the backend's
    /// ffmpeg; the user's file is never sent) covered as `cover` says.
    pub async fn cover(&self, audio: &Path, cover: &TurboCover, key: &str, cancel: &CancellationToken) -> Result<TurboJob, String> {
        let bytes = tokio::fs::metadata(audio).await.map_err(|error| format!("failed to read the recording: {error}"))?.len();
        if bytes == 0 || bytes > COVER_MAX_BYTES {
            return Err(format!("the recording sent for a cover is 1 byte to {} MiB", COVER_MAX_BYTES / 1024 / 1024));
        }
        self.admitted(cancel, || {
            // A new form for each try: a sent body is spent.
            let file = std::fs::File::open(audio).map(tokio::fs::File::from_std);
            let mut form = reqwest::multipart::Form::new()
                .text("style", cover.style.clone())
                .text("lyrics", cover.lyrics.clone())
                .text("seed", cover.seed.to_string());
            if let Ok(file) = file {
                let part = reqwest::multipart::Part::stream_with_length(reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file)), bytes)
                    .file_name("audio.flac");
                if let Ok(part) = part.mime_str("audio/flac") {
                    form = form.part("audio", part);
                }
            }
            self.request(reqwest::Method::POST, "v1/covers").header("Idempotency-Key", key).multipart(form)
        })
        .await
    }

    /// Send what `build` makes until it is admitted: a 429 or 503 is
    /// tried again after its `Retry-After`, up to [`REFUSED_MAX_WAIT`].
    ///
    /// `cancel` is looked at before a request is sent and in the wait, never
    /// in a request that is on its way: Turbo may have made the job already,
    /// and its id is in the answer, so a request dropped there would leave a
    /// job nobody can stop. A cancel that comes in a request is seen when its
    /// answer is in, and the job it made is stopped by its id
    /// (yue2-turbo-cancel-race-2026-11-01.md).
    async fn admitted(&self, cancel: &CancellationToken, build: impl Fn() -> reqwest::RequestBuilder) -> Result<TurboJob, String> {
        const SEND_TIMEOUT: Duration = Duration::from_secs(600);
        const CANCEL_TIMEOUT: Duration = Duration::from_secs(30);
        let started = tokio::time::Instant::now();
        loop {
            if cancel.is_cancelled() {
                return Err("cancelled".to_string());
            }
            let sent = build().timeout(SEND_TIMEOUT).send().await.map_err(send_error)?;
            let status = sent.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                if started.elapsed() > REFUSED_MAX_WAIT {
                    return Err(failure(sent).await);
                }
                let wait = retry_after(&sent);
                tokio::select! {
                    _ = tokio::time::sleep(wait) => continue,
                    _ = cancel.cancelled() => return Err("cancelled".to_string()),
                }
            }
            let job: TurboJob = json(sent).await?;
            let job = job.checked()?;
            if cancel.is_cancelled() {
                let _ = self.cancel(&job.id, CANCEL_TIMEOUT).await;
                return Err("cancelled".to_string());
            }
            return Ok(job);
        }
    }

    /// `GET /v1/jobs/{id}`.
    pub async fn job(&self, id: &str, timeout: Duration) -> Result<TurboJob, String> {
        let response = self.request(reqwest::Method::GET, &format!("v1/jobs/{id}")).timeout(timeout).send().await.map_err(send_error)?;
        let job: TurboJob = json(response).await?;
        let job = job.checked()?;
        if job.id != id {
            return Err("YuE2-Turbo answered for another job".to_string());
        }
        Ok(job)
    }

    /// `POST /v1/jobs/{id}/cancel`: it stops at its next token, ODE step or
    /// decode chunk. A job it has forgotten is over already.
    pub async fn cancel(&self, id: &str, timeout: Duration) -> Result<(), String> {
        let response =
            self.request(reqwest::Method::POST, &format!("v1/jobs/{id}/cancel")).timeout(timeout).send().await.map_err(send_error)?;
        if response.status().is_success() || response.status() == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(failure(response).await)
        }
    }

    /// The job `id` to its end, asked about every
    /// [`super::heavy::JOB_POLL_INTERVAL`] and `on_progress` told each
    /// answer. A cancel, or a job running past `max_wait`, is cancelled on
    /// the server. A job that made at least one song is returned; a failed or
    /// cancelled one is an error.
    pub async fn await_job(&self, id: &str, cancel: &CancellationToken, max_wait: Duration, mut on_progress: impl FnMut(&TurboJob)) -> Result<TurboJob, String> {
        const ASK_TIMEOUT: Duration = Duration::from_secs(30);
        const MISSES_ALLOWED: u32 = 5;
        let mut misses = 0;
        let started = tokio::time::Instant::now();
        loop {
            if started.elapsed() > max_wait {
                let _ = self.cancel(id, ASK_TIMEOUT).await;
                return Err(format!("YuE2-Turbo did not finish the job within {} minutes", max_wait.as_secs() / 60));
            }
            let asked = tokio::select! {
                asked = self.job(id, ASK_TIMEOUT) => asked,
                _ = cancel.cancelled() => {
                    let _ = self.cancel(id, ASK_TIMEOUT).await;
                    return Err("cancelled".to_string());
                }
            };
            match asked {
                Ok(job) => {
                    misses = 0;
                    on_progress(&job);
                    if job.status.is_over() {
                        return match job.status {
                            TurboStatus::Succeeded | TurboStatus::Truncated | TurboStatus::PartialFailed => Ok(job),
                            TurboStatus::Cancelled => Err("YuE2-Turbo cancelled the job".to_string()),
                            _ => Err(job.songs().iter().find(|song| song.error.is_some()).map_or_else(|| job.failure(), |song| song.failure())),
                        };
                    }
                }
                Err(error) => {
                    misses += 1;
                    if misses > MISSES_ALLOWED {
                        let _ = self.cancel(id, ASK_TIMEOUT).await;
                        return Err(error);
                    }
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(super::heavy::JOB_POLL_INTERVAL) => {}
                _ = cancel.cancelled() => {
                    let _ = self.cancel(id, ASK_TIMEOUT).await;
                    return Err("cancelled".to_string());
                }
            }
        }
    }

    /// `GET /v1/jobs/{song}/audio`: the song's FLAC written to `dest`, read no
    /// further than `max_bytes`, and kept only when it is a FLAC. `dest` is
    /// removed on any failure.
    pub async fn fetch_audio(&self, song: &str, dest: &Path, max_bytes: u64, timeout: Duration) -> Result<u64, String> {
        let fetched = self.fetch_audio_into(song, dest, max_bytes, timeout).await;
        if fetched.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        fetched
    }

    async fn fetch_audio_into(&self, song: &str, dest: &Path, max_bytes: u64, timeout: Duration) -> Result<u64, String> {
        let mut response =
            self.request(reqwest::Method::GET, &format!("v1/jobs/{song}/audio")).timeout(timeout).send().await.map_err(send_error)?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        if response.content_length().is_some_and(|length| length > max_bytes) {
            return Err("the song is larger than its limit".to_string());
        }
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
        let mut file = tokio::fs::File::create(dest).await.map_err(|error| format!("failed to write the song: {error}"))?;
        let (mut written, mut head) = (0u64, Vec::with_capacity(16));
        while let Some(chunk) = response.chunk().await.map_err(send_error)? {
            written += chunk.len() as u64;
            if written > max_bytes {
                return Err("the song is larger than its limit".to_string());
            }
            if head.len() < 16 {
                head.extend_from_slice(&chunk[..chunk.len().min(16 - head.len())]);
            }
            file.write_all(&chunk).await.map_err(|error| format!("failed to write the song: {error}"))?;
        }
        file.flush().await.map_err(|error| format!("failed to write the song: {error}"))?;
        let essence = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        if essence != "audio/flac" || !head.starts_with(b"fLaC") {
            return Err("the song is not the FLAC it says it is".to_string());
        }
        Ok(written)
    }

    /// `GET /v1/jobs/{song}/score`: the song's score (UTF-8 text).
    pub async fn fetch_score(&self, song: &str, timeout: Duration) -> Result<String, String> {
        let response =
            self.request(reqwest::Method::GET, &format!("v1/jobs/{song}/score")).timeout(timeout).send().await.map_err(send_error)?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        let body = crate::http::read_capped(response, super::heavy::SCORE_OUTPUT_MAX_BYTES as usize).await?;
        if body.truncated {
            return Err("the score is larger than its limit".to_string());
        }
        if !super::heavy::OutputShape::Score.accepts(&body.content_type, &body.bytes) {
            return Err("the score is not text".to_string());
        }
        String::from_utf8(body.bytes).map_err(|_| "the score is not UTF-8".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::super::mock_turbo::{MockTurbo, TurboBehavior};
    use super::*;

    const QUICK: Duration = Duration::from_secs(5);

    fn song(n: u8) -> TurboRequest {
        TurboRequest { n, style: "piano pop".to_string(), lyrics: "[Verse]\nla la".to_string(), cot: MusicPlan::Full, seed: 7, abc: None }
    }

    fn turbo(server: &MockTurbo) -> Yue2Turbo {
        Yue2Turbo::new(server.client(), &server.url, Some(server.key()))
    }

    /// A directory of the test's own, removed when it ends.
    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("ai-router-turbo-{}", uuid::Uuid::new_v4().simple()));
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

    /// A song runs to its end; its FLAC and its score come back, and the key
    /// goes with every request.
    #[tokio::test]
    async fn a_song_runs_to_its_flac_and_score() {
        let server = MockTurbo::start("a-key-of-sixteen-chars").await;
        let client = turbo(&server);
        assert!(client.load(QUICK).await.unwrap().ready);
        let job = client.submit(&song(1), "job-1", &CancellationToken::new()).await.unwrap();
        let mut stages = Vec::new();
        let done = client.await_job(&job.id, &CancellationToken::new(), Duration::from_secs(60), |job| stages.push(job.status)).await.unwrap();
        assert_eq!(done.status, TurboStatus::Succeeded);
        assert!(stages.contains(&TurboStatus::Running));
        let dir = Dir::new();
        let dest = dir.path().join("song.flac");
        let bytes = client.fetch_audio(&done.id, &dest, 1 << 20, QUICK).await.unwrap();
        assert_eq!(std::fs::metadata(&dest).unwrap().len(), bytes);
        assert!(client.fetch_score(&done.id, QUICK).await.unwrap().starts_with("X:1"));
        assert_eq!(server.last_body("submit").unwrap()["seed"], 7);

        let bare = Yue2Turbo::new(server.client(), &server.url, None);
        assert!(bare.load(QUICK).await.unwrap_err().contains("401"));
    }

    /// A full queue is waited out, and the same key is the same job.
    #[tokio::test]
    async fn a_full_queue_is_waited_out_and_a_key_is_one_job() {
        let server = MockTurbo::start("a-key-of-sixteen-chars").await;
        server.set(TurboBehavior { queue_full: 2, ..TurboBehavior::default() });
        let client = turbo(&server);
        let first = client.submit(&song(1), "same", &CancellationToken::new()).await.unwrap();
        assert_eq!(server.requests("submit"), 3, "two refusals, then admitted");
        let again = client.submit(&song(1), "same", &CancellationToken::new()).await.unwrap();
        assert_eq!(first.id, again.id);
        let other = TurboRequest { seed: 8, ..song(1) };
        assert!(client.submit(&other, "same", &CancellationToken::new()).await.unwrap_err().contains("409"));
    }

    /// A pair is one group of two songs, each with its own seed; a failure
    /// says Turbo's code in words; a cancel stops the job on the server.
    #[tokio::test]
    async fn a_pair_a_failure_and_a_cancel() {
        let server = MockTurbo::start("a-key-of-sixteen-chars").await;
        let client = turbo(&server);
        let job = client.submit(&song(2), "pair", &CancellationToken::new()).await.unwrap();
        let done = client.await_job(&job.id, &CancellationToken::new(), Duration::from_secs(60), |_| {}).await.unwrap();
        let songs = done.songs();
        assert_eq!(songs.len(), 2);
        assert_eq!((songs[0].seed, songs[1].seed), (Some(7), Some(8)));
        assert!(songs.iter().all(|song| song.status.made()));

        server.set(TurboBehavior { fail_with: Some("invalid_generation".to_string()), ..TurboBehavior::default() });
        let job = client.submit(&song(1), "fails", &CancellationToken::new()).await.unwrap();
        let error = client.await_job(&job.id, &CancellationToken::new(), Duration::from_secs(60), |_| {}).await.unwrap_err();
        assert!(error.contains("check the score"), "{error}");

        server.set(TurboBehavior { polls_to_finish: 1_000, ..TurboBehavior::default() });
        let job = client.submit(&song(1), "long", &CancellationToken::new()).await.unwrap();
        let cancel = CancellationToken::new();
        let (result, _) = tokio::join!(client.await_job(&job.id, &cancel, Duration::from_secs(60), |_| {}), async {
            tokio::time::sleep(Duration::from_millis(1_500)).await;
            cancel.cancel();
        });
        assert_eq!(result.unwrap_err(), "cancelled");
        assert!(server.cancelled(&job.id));
    }

    /// A truncated song is made, and says so; audio that is not a FLAC is
    /// not kept; a score with `cot: off` is refused before it is sent.
    #[tokio::test]
    async fn a_truncated_song_and_audio_that_lies() {
        let server = MockTurbo::start("a-key-of-sixteen-chars").await;
        server.set(TurboBehavior { truncated: true, wrong_magic: true, ..TurboBehavior::default() });
        let client = turbo(&server);
        let job = client.submit(&song(1), "cut", &CancellationToken::new()).await.unwrap();
        let done = client.await_job(&job.id, &CancellationToken::new(), Duration::from_secs(60), |_| {}).await.unwrap();
        assert!(done.truncated());
        let dir = Dir::new();
        let dest = dir.path().join("song.flac");
        assert!(client.fetch_audio(&done.id, &dest, 1 << 20, QUICK).await.unwrap_err().contains("FLAC"));
        assert!(!dest.exists());
        let off = TurboRequest { cot: MusicPlan::Off, abc: Some("X:1".to_string()), ..song(1) };
        assert!(client.submit(&off, "off", &CancellationToken::new()).await.is_err());
        assert_eq!(server.requests("submit"), 1);
    }

    /// A cancel in the moment Turbo has made the job, with its answer still
    /// on the way (yue2-turbo-cancel-race-2026-11-01.md): the request is not
    /// dropped, so the job's id is not lost, and the job is stopped by it.
    #[tokio::test]
    async fn a_cancel_while_the_answer_is_held_stops_the_job_it_made() {
        for covering in [false, true] {
            let server = MockTurbo::start("a-key-of-sixteen-chars").await;
            server.hold_answers();
            let client = turbo(&server);
            let dir = Dir::new();
            let audio = dir.path().join("in.flac");
            std::fs::write(&audio, super::super::mock_turbo::flac_bytes(24_000)).unwrap();
            let cancel = CancellationToken::new();
            let sending = async {
                if covering {
                    let cover = TurboCover { style: "jazz".to_string(), lyrics: "[Verse]\nla".to_string(), seed: 3 };
                    client.cover(&audio, &cover, "cover-held", &cancel).await
                } else {
                    client.submit(&song(1), "held", &cancel).await
                }
            };
            let (result, ()) = tokio::join!(sending, async {
                while server.held() == 0 {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                assert_eq!(server.jobs(), 1, "Turbo has the job and the backend has not heard its id");
                cancel.cancel();
                tokio::time::sleep(Duration::from_millis(100)).await;
                server.release();
            });
            assert_eq!(result.unwrap_err(), "cancelled", "covering: {covering}");
            assert_eq!(server.cancelled_jobs(), 1, "the job Turbo made is stopped by its id (covering: {covering})");
        }
    }

    /// A cancel before the first request sends nothing, and one in a full
    /// queue's wait ends it at once.
    #[tokio::test]
    async fn a_cancel_before_sending_or_in_a_wait_sends_no_more() {
        let server = MockTurbo::start("a-key-of-sixteen-chars").await;
        let client = turbo(&server);
        let early = CancellationToken::new();
        early.cancel();
        assert_eq!(client.submit(&song(1), "early", &early).await.unwrap_err(), "cancelled");
        assert_eq!(server.requests("submit"), 0);

        server.set(TurboBehavior { queue_full: 1_000, retry_after: 60, ..TurboBehavior::default() });
        let cancel = CancellationToken::new();
        let full = song(1);
        let (result, ()) = tokio::join!(client.submit(&full, "full", &cancel), async {
            while server.requests("submit") == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            cancel.cancel();
        });
        assert_eq!(result.unwrap_err(), "cancelled");
        assert_eq!(server.requests("submit"), 1);
        assert_eq!(server.jobs(), 0);
    }

    /// A cover sends the recording and its words; Turbo transcribes first.
    #[tokio::test]
    async fn a_cover_sends_the_recording() {
        let server = MockTurbo::start("a-key-of-sixteen-chars").await;
        let client = turbo(&server);
        let dir = Dir::new();
        let audio = dir.path().join("in.flac");
        std::fs::write(&audio, super::super::mock_turbo::flac_bytes(24_000)).unwrap();
        let cover = TurboCover { style: "jazz".to_string(), lyrics: "[Verse]\nla".to_string(), seed: 3 };
        let job = client.cover(&audio, &cover, "cover-1", &CancellationToken::new()).await.unwrap();
        let mut stages = Vec::new();
        let done = client.await_job(&job.id, &CancellationToken::new(), Duration::from_secs(60), |job| stages.push(job.stage.clone())).await.unwrap();
        assert!(stages.contains(&Some("transcribing".to_string())));
        assert_eq!(server.last_body("cover").unwrap()["style"], "jazz");
        assert_eq!(server.cover_audio().unwrap(), std::fs::read(&audio).unwrap());
        assert!(!client.fetch_score(&done.id, QUICK).await.unwrap().contains("\"C\""), "a cover's score is the melody, without chords");
    }
}
