//! A job as an app lists and follows it: what kind of work, how far it is, what
//! it made (the app's conversions, upscales, separations, dubs and background removals). The
//! TypeScript is written by this crate's test. The chat does not read it: the
//! rows of the jobs it follows are `ChatJob` of `ai-host-contract`, of the same
//! shape, so an app hands over its own rows as they are.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum JobKind {
    Conversion,
    Upscale,
    /// The stems of a recording (a `separation` engine).
    Separation,
    /// The instrumental of a video's sound, for a dub (`dubbing`).
    Dubbing,
    /// A picture with its background taken away (`background-removal`), beside the original.
    BackgroundRemoval,
}

impl JobKind {
    /// The name its rows of the app's log carry.
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Conversion => "conversion",
            JobKind::Upscale => "upscale",
            JobKind::Separation => "separation",
            JobKind::Dubbing => "dubbing",
            JobKind::BackgroundRemoval => "background-removal",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn is_over(self) -> bool {
        matches!(self, JobState::Completed | JobState::Failed | JobState::Cancelled)
    }
}

/// A job as its owner reads it. It names no server path (SC-37).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct UserJob {
    pub id: String,
    pub kind: JobKind,
    pub state: JobState,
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
    pub outputs: Vec<JobOutput>,
    pub save_to_storage: bool,
    /// What the user is told of a job that completed all the same, as codes
    /// (`truncated`: a piece cut at its engine's limit; `score_unreadable`:
    /// a score the engine wrote that the dialect's reader refuses).
    pub warnings: Vec<String>,
}

impl UserJob {
    /// The name of its first output: the one a kind that makes one file
    /// makes.
    pub fn output_name(&self) -> &str {
        self.outputs.first().map_or("", |output| output.name.as_str())
    }
}

/// One file a job makes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct JobOutput {
    /// The file's name once taken in (the first free one), the download's
    /// otherwise.
    pub name: String,
    /// The file it made, once taken in.
    pub uuid: Option<String>,
    /// The file is whole and may be fetched now (`UserJobManager::download`),
    /// before the job ends: a job that makes its outputs one after another
    /// (a dub's minutes of instrumental) says so as each is done. A kind that
    /// makes them at the end leaves it false until the job completes.
    pub ready: bool,
}
