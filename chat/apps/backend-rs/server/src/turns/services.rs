//! What a turn's tools ask of AI-Router (chat-product-split-2026-11-07.md section
//! 2 and C3): its services, for the AI-Router token bound to the chat token, through
//! AI-Router's public API alone (`ai-router-client`). The models, the GPUs and
//! their order are AI-Router's; the chat asks and waits.
//!
//! - **What the token may use** is what the round last heard AI-Router say when
//!   the turn began (`GET /v1/capabilities`, `liveness`): a tool of a service the
//!   token may not use, or that AI-Router has not found up, is not offered
//!   (`ChatReach::router_service`).
//! - **Its places.** AI-Router counts the token's calls at once in a class, and a
//!   job's while it runs; a tool's call takes a place among the turns' calls of the
//!   same AI-Router token first (`Turns::router_places`), as a step of the model
//!   does, so none of them is refused in the middle of a turn.
//! - **The files.** AI-Router's temporary store is for the inputs and the outputs
//!   of its jobs and transcriptions only (section 4): a tool puts the
//!   conversation's file there just before the call ([`Lent`]), takes what was made
//!   into the chat's own store, and removes AI-Router's copies (a job is removed
//!   with its outputs, [`JobLease`]). A turn that is stopped drops them, which
//!   removes them too; what removing misses runs out with the token's time there.
//! - **What is said.** The model and the logs are told AI-Router's code alone
//!   ([`RouterFailure`]): never its message, an address, a file's name or what
//!   it holds.

use crate::turns::ports::Scratch;
use ai_contract::lease::LeaseClass;
use ai_router_client::jobs::{Job, JobRequest, JobState};
use ai_router_client::search::{SearchRequest, SearchResult};
use ai_router_client::services::{GeneratedImage, ImageRequest, Transcription, Upload};
use ai_router_client::{Availability, CallOptions, Capabilities, Error, Reach, RouterClient, ServiceKind};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// How long a job is waited for, and how often its state is asked.
pub const JOB_TIMEOUT: Duration = Duration::from_secs(60 * 60);
pub const JOB_POLL: Duration = Duration::from_millis(700);

/// The most outputs of one job that are taken in (a separation's stems, a pair of
/// songs and their scores).
pub const JOB_OUTPUTS_MAX: usize = 16;

/// The most of one generated picture that is taken (AI-Router answers the PNG's
/// bytes in its JSON, which its client reads to 64 MiB in all).
pub const PICTURE_MAX_BYTES: usize = 32 << 20;

/// What a turn's tools reach of AI-Router: its client with the AI-Router token
/// bound to the chat token, what the round last heard AI-Router say the token may
/// use when the turn began, the places of the token's calls and the class the
/// turn asks for.
pub struct RouterSide {
    client: RouterClient,
    capabilities: Arc<Capabilities>,
    places: Arc<Semaphore>,
    class: LeaseClass,
}

// The client carries the AI-Router token: it is not printed.
impl std::fmt::Debug for RouterSide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouterSide").field("class", &self.class).finish_non_exhaustive()
    }
}

/// Why AI-Router did not do what a tool asked, as the model is told it: the code
/// AI-Router gave (`files_full`, `rate_limited`, `engine_failed`, ...), or the
/// chat's own word when no answer came (`router_unavailable`), and whether trying
/// again later may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterFailure {
    pub code: String,
    pub temporary: bool,
}

impl RouterFailure {
    fn of(error: &Error) -> Self {
        let code = match error {
            // AI-Router's code when it is one (`ai_harness::plain_code`), else the status.
            Error::Status { status, code, .. } => ai_harness::plain_code(code).map(str::to_string).unwrap_or_else(|| format!("http_{status}")),
            Error::Unreachable(_) => "router_unavailable".to_string(),
            Error::Unreadable(_) => "unreadable_answer".to_string(),
        };
        // The status and the code: not the error's text, which may name the address.
        tracing::warn!(status = error.status(), code = %code, unreachable = error.is_unreachable(), "AI-Router did not do what a tool asked");
        Self { code, temporary: error.is_temporary() }
    }

    fn own(code: &str, temporary: bool) -> Self {
        Self { code: code.to_string(), temporary }
    }

    /// What the model reads: the code, and nothing of AI-Router's message.
    pub fn told(&self) -> String {
        format!("AI-Router でできませんでした ({})", self.code)
    }
}

impl RouterSide {
    pub fn new(client: RouterClient, capabilities: Arc<Capabilities>, places: Arc<Semaphore>, class: LeaseClass) -> Self {
        Self { client, capabilities, places, class }
    }

    /// What AI-Router last said the token may use, when the turn began (heard by
    /// the round: nothing here asks it).
    pub fn said(&self) -> &Capabilities {
        &self.capabilities
    }

    /// The places of the token's calls in the class the turn is served in, which
    /// the turn's model steps take too.
    pub fn places(&self) -> Arc<Semaphore> {
        self.places.clone()
    }

    /// Whether the token may use `kind` and AI-Router found a row of it up. One
    /// AI-Router has not asked yet (`unknown`) is not offered: what is not known is
    /// not offered (C6), where AI-Router's own reading would try it
    /// (`Availability::answers`).
    pub fn answers(&self, kind: ServiceKind) -> bool {
        self.capabilities.service(kind).is_some_and(|service| service.state == Availability::Up)
    }

    /// Whether AI-Router found a row of the engine `service` (`music-gen`,
    /// `yue2-turbo`) the token may use up (not merely not found down, as
    /// `Capabilities::engine_answers` reads it).
    pub fn engine_answers(&self, service: &str) -> bool {
        self.capabilities.rows.iter().any(|row| row.service == service && row.state == Reach::Up)
    }

    /// Whether the token may keep files in AI-Router's temporary store, which the
    /// inputs and the outputs of its jobs and transcriptions go through.
    pub fn keeps_files(&self) -> bool {
        self.capabilities.token.files_bytes > 0
    }

    /// A place among the calls of the token in the turn's class, waited for. A turn
    /// stopped meanwhile drops the wait and sends nothing.
    async fn place(&self) -> OwnedSemaphorePermit {
        // The semaphore is never closed: an error would be a place for nobody.
        self.places.clone().acquire_owned().await.expect("the places of an AI-Router token are never closed")
    }

    fn options(&self) -> CallOptions {
        CallOptions::class(self.class)
    }

    /// The file at `path` (`bytes` long, the conversation's) put in AI-Router's
    /// temporary store as `name`, streamed from the disk: it is removed there when
    /// the [`Lent`] is dropped.
    pub async fn lend(&self, name: &str, path: &Path, bytes: u64) -> Result<Lent, RouterFailure> {
        let file = tokio::fs::File::open(path).await.map_err(|_| RouterFailure::own("file_unreadable", false))?;
        let body = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file));
        let stored = self.client.upload_file_body(name, bytes, body).await.map_err(|error| RouterFailure::of(&error))?;
        Ok(Lent { client: self.client.clone(), id: stored.id })
    }

    /// The transcription of a file put in AI-Router's store (`POST
    /// /v1/audio/transcriptions`), with the times of its parts. AI-Router keeps
    /// what it made of the same content and does not make it again.
    pub async fn transcribe(&self, file: &Lent) -> Result<Transcription, RouterFailure> {
        let _place = self.place().await;
        self.client.transcribe(Upload::stored(&file.id), None, &self.options()).await.map_err(|error| RouterFailure::of(&error))
    }

    /// Pictures made from `request` (`POST /v1/images/generations`), as their PNG
    /// bytes: AI-Router keeps nothing of them.
    pub async fn pictures(&self, request: &ImageRequest<'_>) -> Result<Vec<Vec<u8>>, RouterFailure> {
        let _place = self.place().await;
        let made = self.client.generate_images(request, &self.options()).await.map_err(|error| RouterFailure::of(&error))?;
        // No more than were asked for, whatever AI-Router answers.
        made.into_iter()
            .take(request.count as usize)
            .map(|picture| match picture {
                GeneratedImage::Png(bytes) if bytes.len() <= PICTURE_MAX_BYTES => Ok(bytes),
                GeneratedImage::Png(_) => Err(RouterFailure::own("picture_too_large", false)),
                // Not asked for (`keep` is false): a file of AI-Router's the chat does not take.
                GeneratedImage::Stored(_) => Err(RouterFailure::own("unreadable_answer", false)),
            })
            .collect()
    }

    /// A job (`POST /v1/jobs`) asked for in the turn's class and waited for until
    /// it is done, or [`JOB_TIMEOUT`]. Its place is held while it runs: AI-Router
    /// counts a running job among the token's calls. What it made is AI-Router's
    /// until the [`JobLease`] is dropped, which removes the job and its outputs.
    pub async fn run_job(&self, mut request: JobRequest) -> Result<(Job, JobLease), RouterFailure> {
        request.class = Some(self.class);
        let _place = self.place().await;
        let job = self.client.create_job(&request).await.map_err(|error| RouterFailure::of(&error))?;
        let lease = JobLease { client: self.client.clone(), id: job.id.clone() };
        let started = Instant::now();
        let mut job = job;
        loop {
            match job.state {
                JobState::Done => return Ok((job, lease)),
                JobState::Failed => {
                    let code = job.error.as_ref().and_then(|error| ai_harness::plain_code(&error.code)).unwrap_or("job_failed").to_string();
                    tracing::warn!(code = %code, "a job of AI-Router's failed");
                    return Err(RouterFailure::own(&code, false));
                }
                JobState::Queued | JobState::Running => {}
            }
            if started.elapsed() > JOB_TIMEOUT {
                return Err(RouterFailure::own("job_timed_out", false));
            }
            tokio::time::sleep(JOB_POLL).await;
            job = match self.client.job(&lease.id).await {
                Ok(job) => job,
                // AI-Router away for a moment: asked again at the next poll.
                Err(error) if error.is_temporary() => continue,
                Err(error) => return Err(RouterFailure::of(&error)),
            };
        }
    }

    /// AI-Router's file `id` (a job's output) written into `scratch`, streamed,
    /// and refused past the scratch's room.
    pub async fn fetch(&self, id: &str, scratch: &Scratch) -> Result<u64, RouterFailure> {
        use tokio::io::AsyncWriteExt;
        let mut response = self.client.file_content_response(id).await.map_err(|error| RouterFailure::of(&error))?;
        if response.content_length().is_some_and(|length| length > scratch.cap()) {
            return Err(RouterFailure::own("output_too_large", false));
        }
        let file = ai_router_core::converter::create_output(scratch.path()).map_err(|_| RouterFailure::own("no_room_to_write", false))?;
        let mut file = tokio::fs::File::from_std(file);
        let mut written = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|_| RouterFailure::own("router_unavailable", true))? {
            written += chunk.len() as u64;
            if written > scratch.cap() {
                return Err(RouterFailure::own("output_too_large", false));
            }
            file.write_all(&chunk).await.map_err(|_| RouterFailure::own("no_room_to_write", false))?;
        }
        file.flush().await.map_err(|_| RouterFailure::own("no_room_to_write", false))?;
        Ok(written)
    }
}

#[async_trait::async_trait]
impl ai_harness::RouterSearch for RouterSide {
    async fn search(&self, request: &SearchRequest) -> Result<Vec<SearchResult>, String> {
        let _place = self.place().await;
        self.client.search(request, &self.options()).await.map_err(|error| RouterFailure::of(&error).code)
    }
}

/// A file of the conversation's put in AI-Router's temporary store for one call:
/// removed there when dropped, whether the call ended, failed or was stopped.
pub struct Lent {
    client: RouterClient,
    pub id: String,
}

impl Drop for Lent {
    fn drop(&mut self) {
        let (client, id) = (self.client.clone(), std::mem::take(&mut self.id));
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if let Err(error) = client.delete_file(&id).await {
                    tracing::debug!(status = error.status(), code = error.code(), "a file lent to AI-Router was not removed there (it runs out)");
                }
            });
        }
    }
}

/// A job of AI-Router's a tool asked for: stopped (when it runs) and removed with
/// what it made when dropped, so a turn that was stopped leaves no engine busy
/// with what nobody waits for, and AI-Router keeps none of its outputs.
pub struct JobLease {
    client: RouterClient,
    id: String,
}

impl Drop for JobLease {
    fn drop(&mut self) {
        let (client, id) = (self.client.clone(), std::mem::take(&mut self.id));
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if let Err(error) = client.delete_job(&id).await {
                    tracing::debug!(status = error.status(), code = error.code(), "a job of AI-Router's was not removed (its outputs run out)");
                }
            });
        }
    }
}
