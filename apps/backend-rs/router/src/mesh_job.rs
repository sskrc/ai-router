//! The job `mesh`: a 3D mesh from one picture, made by a `triposr` row
//! (new-backends-2026-11-15.md section 1 (c), new-backends-m1-2026-11-15.md).
//!
//! `job_api` calls [`ask_of`] when the job is asked for (what can be checked
//! without waiting is a `400` with a code), and `job_runner` calls [`run`] once
//! the job has its engine's turn.
//!
//! - **`params`**: `format` (`glb`, the default, or `obj`), `mc_resolution` (32
//!   to 320, 256), `remove_background` (true), `foreground_ratio` (0.5 to 1.0,
//!   0.85). A value the engine cannot take, a misspelt name or a wrong type is
//!   `400 invalid_params`, before the job waits.
//! - **The picture** is never read here: `ai_router_image`, a child, decodes it
//!   and writes it again, upright, at most [`PICTURE_MAX_EDGE`] on its long side
//!   (`Upscaler::copy`, the child's `copy`), and that is what the engine is sent,
//!   never the caller's bytes.
//! - **The held request**: TripoSR has no jobs, only `POST /generate`, held open until the
//!   mesh is made (`triposr::Triposr::generate`). The stages are `uploading`,
//!   `generating` and `receiving`; there is no progress.
//! - **A cancel does not let go of the engine.** The engine goes on with an
//!   inference whose connection is cut, and holds its lock; if the job's turn (the
//!   row's slot, and the model's use on its GPU group: `Engaged`) were let go at a
//!   cancel, the next call, or another model on the same GPU, would start
//!   on top of it. So [`run`] does not give the request up when the job is cancelled:
//!   it returns when the engine's request does (an answer, or a cut, or its
//!   timeout), and only then does the job end, nothing kept. A cancel before
//!   the request is sent sends nothing.
//! - **A 507** is `out_of_memory`; nothing is retried at a lower resolution (the mesh would
//!   not be the one asked for).
//! - **The mesh** is one output, `mesh.glb` (`model/gltf-binary`) or `mesh.obj`
//!   (`model/obj`), of `sniff::Kind::Model`, kept only when its form was checked
//!   (`triposr::check_mesh`) and it is within `min(256 MiB, [files] max_file_mb)`.

use crate::api::{ApiError, AppState};
use crate::calls::Call;
use crate::chat_request::invalid;
use crate::inputs::Input;
use crate::job_runner::{engine_failed, keep, stage, Done, Failure, Temp};
use crate::sniff::Kind;
use crate::upscale::ImageError;
use ai_router_core::ai_service_client::triposr::{
    GenerateError, MeshFormat, MeshRequest, Triposr, FOREGROUND_RATIO_DEFAULT, FOREGROUND_RATIO_MAX, FOREGROUND_RATIO_MIN, GENERATE_TIMEOUT, IMAGE_MAX_BYTES, MC_RESOLUTION_DEFAULT, MC_RESOLUTION_MAX,
    MC_RESOLUTION_MIN, MESH_MAX_BYTES,
};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

/// The longest side of the picture the engine is sent.
pub const PICTURE_MAX_EDGE: u32 = 2_048;

/// What a `mesh` job is asked for, as checked when it is asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshAsk {
    pub format: MeshFormat,
    pub mc_resolution: u32,
    pub remove_background: bool,
    pub foreground_ratio: f64,
}

impl Default for MeshAsk {
    fn default() -> Self {
        Self { format: MeshFormat::Glb, mc_resolution: MC_RESOLUTION_DEFAULT, remove_background: true, foreground_ratio: FOREGROUND_RATIO_DEFAULT }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct MeshParams {
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    mc_resolution: Option<u32>,
    #[serde(default)]
    remove_background: Option<bool>,
    #[serde(default)]
    foreground_ratio: Option<f64>,
}

/// The ask the `params` make, or the code they are refused with: only what the engine takes.
fn ask_from(params: Option<Value>) -> Result<MeshAsk, ApiError> {
    let params: MeshParams = serde_json::from_value(params.unwrap_or_else(|| Value::Object(Default::default()))).map_err(|_| invalid("invalid_params"))?;
    let defaults = MeshAsk::default();
    let format = match params.format.as_deref().map(str::trim) {
        None => defaults.format,
        Some(text) => MeshFormat::parse(text).ok_or_else(|| invalid("invalid_params"))?,
    };
    let mc_resolution = params.mc_resolution.unwrap_or(defaults.mc_resolution);
    if !(MC_RESOLUTION_MIN..=MC_RESOLUTION_MAX).contains(&mc_resolution) {
        return Err(invalid("invalid_params"));
    }
    let foreground_ratio = params.foreground_ratio.unwrap_or(defaults.foreground_ratio);
    if !(FOREGROUND_RATIO_MIN..=FOREGROUND_RATIO_MAX).contains(&foreground_ratio) {
        return Err(invalid("invalid_params"));
    }
    Ok(MeshAsk { format, mc_resolution, remove_background: params.remove_background.unwrap_or(defaults.remove_background), foreground_ratio })
}

/// Read and check the job's `params` against what the row's engine takes, and that
/// the child that reads pictures is there (a machine without it cannot make one: `503 model_down`).
pub(crate) async fn ask_of(state: &AppState, _call: &Call, params: Option<Value>) -> Result<MeshAsk, ApiError> {
    let ask = ask_from(params)?;
    if !state.serving.upscale.pictures_offered() {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down"));
    }
    Ok(ask)
}

/// The most of a mesh kept: the engine's own limit, or the store's, whichever is less.
fn mesh_limit(files_max_bytes: u64) -> u64 {
    MESH_MAX_BYTES.min(files_max_bytes)
}

/// Make the mesh from `input` and keep it.
pub(crate) async fn run(state: &AppState, call: &Call, id: &str, input: &Input, ask: &MeshAsk, cancel: &CancellationToken) -> Result<Done, Failure> {
    stage(state, id, None, "uploading");
    // The caller's picture is read by the child, which writes the one the engine is sent.
    let picture = Temp::new(state)?;
    state.serving.upscale.copy(&input.path, PICTURE_MAX_EDGE, picture.path(), IMAGE_MAX_BYTES).await.map_err(|error| match error {
        ImageError::Unreadable => Failure::Code("unreadable_image"),
        ImageError::TooLarge => Failure::Code("image_too_large"),
        ImageError::Failed => Failure::Code("conversion_failed"),
    })?;
    // Nothing is sent for a job that was cancelled before the engine was asked.
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    let mesh = Temp::new(state)?;
    let triposr = Triposr::for_row(state.serving.http.ai.clone(), &call.row);
    let request = MeshRequest { image: picture.path(), format: ask.format, mc_resolution: ask.mc_resolution, remove_background: ask.remove_background, foreground_ratio: ask.foreground_ratio };
    // Not raced against `cancel`: the engine's request is waited for, so that the turn this job holds
    // (`Engaged`, in `job_runner::execute`) is let go only when the engine is free again.
    let made = triposr.generate(&request, mesh.path(), mesh_limit(state.files.config().max_file_bytes()), GENERATE_TIMEOUT, |name| stage(state, id, None, name)).await;
    drop(picture);
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    match made {
        Ok(_) => {}
        Err(GenerateError::OutOfMemory) => return Err(Failure::Code("out_of_memory")),
        Err(GenerateError::Failed(text)) => return Err(engine_failed(call, &text)),
    }
    let path = mesh.path().to_path_buf();
    let output = keep(state, call, id, path, ask.format.file_name(), Kind::Model, ask.format.mime(), cancel).await;
    // `keep` moved the file when it took it; what it did not take goes.
    drop(mesh);
    Ok(Done { outputs: vec![output?], warnings: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn made(params: Option<Value>) -> MeshAsk {
        ask_from(params).ok().expect("the params are taken")
    }

    fn refused(params: Value) -> bool {
        ask_from(Some(params)).is_err()
    }

    /// No params is the engine's own defaults; each value is taken only inside what the engine takes.
    #[test]
    fn the_params_are_checked_against_what_the_engine_takes() {
        assert_eq!(made(None), MeshAsk::default());
        assert_eq!(made(Some(json!({}))), MeshAsk { format: MeshFormat::Glb, mc_resolution: 256, remove_background: true, foreground_ratio: 0.85 });
        let all = made(Some(json!({"format": "obj", "mc_resolution": 32, "remove_background": false, "foreground_ratio": 0.5})));
        assert_eq!(all, MeshAsk { format: MeshFormat::Obj, mc_resolution: 32, remove_background: false, foreground_ratio: 0.5 });
        assert_eq!(made(Some(json!({"mc_resolution": 320, "foreground_ratio": 1}))).mc_resolution, 320);
        for bad in [
            json!({"format": "stl"}),
            json!({"format": 3}),
            json!({"mc_resolution": 31}),
            json!({"mc_resolution": 321}),
            json!({"mc_resolution": -1}),
            json!({"mc_resolution": 256.5}),
            json!({"mc_resolution": "256"}),
            json!({"foreground_ratio": 0.49}),
            json!({"foreground_ratio": 1.01}),
            json!({"foreground_ratio": "0.8"}),
            json!({"remove_background": "yes"}),
            json!({"remove_bg": true}),
            json!([1]),
            json!("glb"),
        ] {
            assert!(refused(bad.clone()), "{bad}");
        }
    }

    #[test]
    fn the_store_can_lower_the_limit_but_not_raise_it() {
        assert_eq!(mesh_limit(10 << 20), 10 << 20);
        assert_eq!(mesh_limit(u64::MAX), MESH_MAX_BYTES);
    }
}
