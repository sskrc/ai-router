//! A job as the chat lists and follows it (`ChatHost.jobs` of `chat/apps/chat-ui`):
//! what kind of work a tool started, how far it is, what it made. An app that
//! hosts the chat answers it for the jobs it runs for the chat (conversions,
//! upscales, separations, dubs); the TypeScript is written by this crate's test
//! (`chatJobs.generated.ts` of `chat/apps/chat-types`), so the chat owns the
//! shape. An app that lists such jobs of its own for its users hands over its
//! rows as they are when they have these fields; the chat reads no type of the
//! app's.

use serde::Serialize;

/// What a job does, as the tool that started it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum ChatJobKind {
    Conversion,
    Upscale,
    /// The stems of a recording.
    Separation,
    /// The instrumental of a video's sound, for a dub.
    Dubbing,
}

/// Where a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ChatJobState {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl ChatJobState {
    /// Whether it has ended, one way or another.
    pub fn is_over(self) -> bool {
        matches!(self, ChatJobState::Completed | ChatJobState::Failed | ChatJobState::Cancelled)
    }
}

/// A job as its owner reads it. It names no path of the server's.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ChatJob {
    pub id: String,
    pub kind: ChatJobKind,
    pub state: ChatJobState,
    /// Why it failed.
    pub error: Option<String>,
    /// 0 to 100.
    pub progress: f32,
    /// What it is doing now, as its work says it ("queued", "upscaling").
    pub stage: Option<String>,
    /// Unix seconds.
    pub created_at: u64,
    /// The source file's name; none for a job that reads no file (a
    /// generation).
    pub source_name: Option<String>,
    /// What it makes, in order: one file, or several (a separation's stems,
    /// a generation's images).
    pub outputs: Vec<ChatJobOutput>,
    /// Whether what it makes goes into the app, or is a download only.
    pub save_to_app: bool,
    /// What the user is told of a job that completed all the same, as codes
    /// (`truncated`: a piece cut at its engine's limit; `score_unreadable`:
    /// a score the engine wrote that the dialect's reader refuses).
    pub warnings: Vec<String>,
}

/// One file a job makes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ChatJobOutput {
    /// The file's name once the app has taken it in, the download's otherwise.
    pub name: String,
    /// The app's id of the file it made, once taken in (what
    /// `ChatTransport.fileUrl` reads, as `AppFile.id`).
    pub id: Option<String>,
    /// The file is whole and may be fetched now, before the job ends: a job that
    /// makes its outputs one after another says so as each is done. A kind that
    /// makes them at the end leaves it false until the job completes.
    pub ready: bool,
}
