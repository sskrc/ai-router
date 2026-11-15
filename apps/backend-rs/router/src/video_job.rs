//! The job `video`: a clip with its sound from a prompt and, if given, a first
//! picture, made by a `hyperflow` row (new-backends-2026-11-15.md section 1 (d)).
//!
//! **A skeleton**: step V1 writes it. `job_api` calls [`ask_of`] when the job is
//! asked for (what can be checked without waiting is a `400` with a code),
//! and `job_runner` calls [`run`] once the job has its engine's turn. Until then
//! [`run`] fails the job `engine_failed`, and a row of the family is found down
//! anyway (`own_api::NOT_YET`).
//!
//! What V1 fills, and where:
//!
//! - [`VideoAsk`] and [`ask_of`]: `params` = `prompt` (required, 2,000 characters),
//!   `steps` (4, 6), `frames`, `res`, `seed`, each against the lists of
//!   `ai_service_client::hyperflow` and the row's `max_duration`
//!   (`frames` at most `max_duration * 24`); a value the engine cannot take is
//!   `invalid_params`. The mode is `i2v` with an input picture, else `t2v`.
//! - [`run`]: the start (a picture sent as base64), the engine's job followed once a
//!   second, its cancel, the output taken by a path that is checked
//!   (`/out/<id>.webm` joined to the row's URL, nothing else), the WebM checked (EBML
//!   header, readable by ffmpeg) and kept as one output, `video.webm`; a start whose
//!   answer was lost is looked for among the engine's last jobs; `429` and
//!   `503` are tried again, other failures are `engine_failed`.

use crate::api::{ApiError, AppState};
use crate::calls::Call;
use crate::inputs::Input;
use crate::job_runner::{Done, Failure};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

/// What a `video` job is asked for, as checked when it is asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoAsk {}

/// Read and check the job's `params` against what the row's engine takes.
pub(crate) async fn ask_of(_state: &AppState, _call: &Call, _params: Option<Value>) -> Result<VideoAsk, ApiError> {
    Ok(VideoAsk {})
}

/// Make the video (from `input`, the first picture, if there is one) and keep it.
pub(crate) async fn run(_state: &AppState, call: &Call, _id: &str, _input: Option<&Input>, _ask: &VideoAsk, _cancel: &CancellationToken) -> Result<Done, Failure> {
    tracing::warn!(row = call.row_id, "a video job was given to a row whose client is not written yet");
    Err(Failure::Code("engine_failed"))
}
