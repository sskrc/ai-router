//! An engine's job followed to its end (docs/ai-service-protocols.md), and
//! what it made kept as files of the store's own temporary directory: the
//! picture made for `POST /v1/images/generations`, and the separation of a job.
//!
//! The engine is asked about the job every second until it is done, failed or
//! cancelled; a caller that goes away (`cancel`) ends the engine's job with a
//! delete, so the engine does not go on using the GPU for nobody. Each output
//! is fetched to a file no larger than its limit and of the shape the protocol
//! says (the bytes are looked at, not the name), and the engine is told to let
//! the job go.

use crate::files::FileStore;
use ai_router_core::ai_service_client::heavy::{JOB_MAX_WAIT, JOB_OUTPUTS_MAX};
use ai_router_core::ai_service_client::{AiService, OutputShape, RemoteJob, RemoteOutput};
use std::path::PathBuf;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How long fetching one output may take.
const FETCH_TIMEOUT: Duration = Duration::from_secs(600);
/// How long telling the engine to let a job go may take.
const DELETE_TIMEOUT: Duration = Duration::from_secs(30);

/// What an engine made: a file beside the store's, removed when dropped
/// unless it was taken ([`Self::take`]).
pub struct Made {
    pub name: String,
    pub content_type: String,
    pub bytes: u64,
    path: Option<PathBuf>,
}

impl Made {
    pub fn path(&self) -> &std::path::Path {
        self.path.as_deref().expect("a made file that is not taken has its path")
    }

    /// The file's path, which is the caller's to remove or keep now.
    pub fn take(&mut self) -> PathBuf {
        self.path.take().expect("a made file is taken once")
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// What a finished job gave.
pub struct Finished {
    pub made: Vec<Made>,
    /// What the engine said of how it went (`truncated`), by code.
    pub warnings: Vec<String>,
}

/// The job `started` to its end; every output `shape_of` accepts is fetched.
/// `shape_of` says the shape an output must have and the most bytes it may be,
/// or none to refuse it.
pub async fn finish(
    service: &AiService,
    started: &RemoteJob,
    cancel: &CancellationToken,
    store: &FileStore,
    shape_of: impl Fn(&RemoteOutput) -> Option<(OutputShape, u64)>,
    on_progress: impl FnMut(&RemoteJob),
) -> Result<Finished, String> {
    let done = service.await_job(&started.id, cancel, JOB_MAX_WAIT, on_progress).await?;
    let fetched = fetch_outputs(service, &done, store, shape_of).await;
    // The job is done with, whether its outputs came or not.
    let _ = service.delete_job(&done.id, DELETE_TIMEOUT).await;
    let made = fetched?;
    let warnings = done.warnings.iter().map(|warning| warning.code.clone()).collect();
    Ok(Finished { made, warnings })
}

async fn fetch_outputs(service: &AiService, done: &RemoteJob, store: &FileStore, shape_of: impl Fn(&RemoteOutput) -> Option<(OutputShape, u64)>) -> Result<Vec<Made>, String> {
    if done.outputs.is_empty() || done.outputs.len() > JOB_OUTPUTS_MAX {
        return Err("the engine's job made no output, or too many".to_string());
    }
    let mut made = Vec::with_capacity(done.outputs.len());
    for (index, output) in done.outputs.iter().enumerate() {
        let (shape, max_bytes) = shape_of(output).ok_or_else(|| format!("the engine made an output {} that was not asked for", output.name))?;
        let path = store.temp_path().map_err(|_| "the store could not make a file".to_string())?;
        // The file is Made before it is written, so a failure removes it.
        let mut file = Made { name: output.name.clone(), content_type: output.content_type.clone(), bytes: output.bytes, path: Some(path.clone()) };
        service.fetch_job_output(&done.id, index, output, shape, &path, max_bytes, FETCH_TIMEOUT).await?;
        file.bytes = output.bytes;
        made.push(file);
    }
    Ok(made)
}
