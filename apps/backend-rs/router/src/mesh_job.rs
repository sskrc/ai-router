//! The job `mesh`: a 3D mesh from one picture, made by a `triposr` row
//! (new-backends-2026-11-15.md section 1 (c)).
//!
//! **A skeleton**: step M1 writes it. `job_api` calls [`ask_of`] when the job is
//! asked for (what can be checked without waiting is a `400` with a code),
//! and `job_runner` calls [`run`] once the job has its engine's turn. Until then
//! [`run`] fails the job `engine_failed`, and a row of the family is found down
//! anyway (`own_api::NOT_YET`).
//!
//! What M1 fills, and where:
//!
//! - [`MeshAsk`] and [`ask_of`]: `params` = `format` (`glb`, `obj`),
//!   `mc_resolution` (32 to 320), `remove_background`, `foreground_ratio`
//!   (0.5 to 1.0); a value the engine cannot take is `invalid_params`
//!   (`ai_service_client::triposr` has the bounds).
//! - [`run`]: the picture made 8-bit RGB PNG and at most 2,048 on the long side by
//!   a child (`ai_router_image`, never read here); the held `POST /generate`
//!   (stages `uploading`, `generating`, `receiving`; no progress); the mesh checked in
//!   its form and kept as one output, `mesh.glb` (`model/gltf-binary`) or
//!   `mesh.obj` (`model/obj`), of `sniff::Kind::Model`; a 507 is `out_of_memory`; and a job that
//!   is cancelled keeps its row's slot and the model's use until the engine's
//!   request returns (the engine goes on with an inference whose connection is cut).

use crate::api::{ApiError, AppState};
use crate::calls::Call;
use crate::inputs::Input;
use crate::job_runner::{Done, Failure};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

/// What a `mesh` job is asked for, as checked when it is asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeshAsk {}

/// Read and check the job's `params` against what the row's engine takes.
pub(crate) async fn ask_of(_state: &AppState, _call: &Call, _params: Option<Value>) -> Result<MeshAsk, ApiError> {
    Ok(MeshAsk {})
}

/// Make the mesh from `input` and keep it.
pub(crate) async fn run(_state: &AppState, call: &Call, _id: &str, _input: &Input, _ask: &MeshAsk, _cancel: &CancellationToken) -> Result<Done, Failure> {
    tracing::warn!(row = call.row_id, "a mesh job was given to a row whose client is not written yet");
    Err(Failure::Code("engine_failed"))
}
