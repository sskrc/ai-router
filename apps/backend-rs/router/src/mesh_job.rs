//! The job `mesh`: a 3D mesh from one picture, made by a `triposr` row
//! (new-backends-2026-11-15.md section 1 (c), new-backends-m1-2026-11-15.md) or a
//! `trellis2` row (trellis2-mesh-2026-11-30.md). The row's family says which API is spoken
//! and which `params` are taken; what follows down to "TRELLIS.2" is TripoSR's.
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
//!   and writes it again as a PNG, upright, at most [`PICTURE_MAX_EDGE`] on its long
//!   side (`Upscaler::copy_png`, the child's `copy --format png`), and that is what the engine is sent,
//!   never the caller's bytes. With `remove_background` the engine's rembg can use a transparency,
//!   so the alpha stays (RGBA; an alpha opaque everywhere is not sent, as it says nothing); without it the engine would read a transparent area as whatever
//!   colour lies under it, so the picture is laid on a grey of [`MATTE_GREY`] (128, the colour TripoSR
//!   itself fills a background with) as 8-bit RGB. The engine's documentation does not say how it
//!   reads an alpha, so this is the reasoning, to be confirmed on a real engine. The pixels, sides and
//!   memory limits are the child's. A picture that cannot be read, or is too large, is refused when the job is
//!   asked for ([`check_picture`], `400`), before it waits for anything.
//! - **What is not done before the turn**: the child's conversion runs once the job has its engine's
//!   turn (`Engaged`), a few seconds that another job waits for. Moving it before the turn would
//!   change `job_runner::execute` for every kind; [`check_picture`] has already refused what the child
//!   cannot read, so what is left is only its time.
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
//! - **A request that gets no answer** (it times out at 330 s, or the connection dies, before the
//!   engine's response began) does not mean the engine is idle: it may be inferring still,
//!   with its lock. The job does not let go of its turn then either: it waits for the engine to be free
//!   (`Triposr::settle_after_timeout`, a `POST /unload`, which comes when the lock is free; at most
//!   [`SETTLE_TIMEOUT`]) and only then ends `engine_failed`. An engine that is still busy after that is
//!   given up on, and the log says so. Once the engine's response has begun it is done with the
//!   inference, so a body that is slow or cut is not waited for (its model is not sent to RAM for
//!   a slow transfer); nor is an HTTP error, nor a connection that could not be made.
//! - **While the request is held** the router does not find the row down if the engine's `/status`
//!   waits for its lock: `Liveness::hold` makes a row that did not answer up and busy for as long as
//!   the router's own request to it is open (a new job then waits at the row's slot instead of
//!   being refused `model_down`).
//! - **A 507** is `out_of_memory`; nothing is retried at a lower resolution (the mesh would
//!   not be the one asked for).
//! - **The mesh** is one output, `mesh.glb` (`model/gltf-binary`) or `mesh.obj`
//!   (`model/obj`), of `sniff::Kind::Model`, kept only when its form was checked
//!   (`triposr::check_mesh`) and it is within `min(256 MiB, [files] max_file_mb)`.
//!
//! **TRELLIS.2** (a `trellis2` row) is a job of the engine's own, followed to its end:
//!
//! - **`params`**: `format`, `pipeline` (one the engine's `/api/info` lists; the documented
//!   `512` and `1024_cascade` when it does not answer), `seed`, `ss_steps`/`shape_steps`/`tex_steps`
//!   (1 to 50), `ss_guidance`/`shape_guidance`/`tex_guidance` (0 to 20), `decimation_target`
//!   (10,000 to 2,000,000), `texture_size` (512, 1024, 2048, 4096), `texture_format` (`webp`,
//!   `png`), `remesh`, `remove_background`, `foreground_ratio` (0.5 to 1.0, 1.0). TripoSR's
//!   `mc_resolution` is `400 invalid_params` here, as TRELLIS.2's fields are on a `triposr` row.
//! - **The picture** is the child's PNG as for TripoSR, but **its transparency is always kept**:
//!   TRELLIS.2 reads it as the object's outline, and a grey under it would be taken for the object. An
//!   alpha opaque everywhere is not sent: the engine would take it for a picture cut out already and skip
//!   its own background removal (trellis2-remove-background-2026-11-30.md).
//! - **The job's id is the router's** (`Run::id`), so a start whose answer is lost is sent again
//!   without making a second job. The engine's `stage` and `progress` are the job's own.
//! - **30 minutes in all** (`trellis2::JOB_MAX_WAIT`): the engine's queue and its own minutes.
//! - **A cancel, the deadline, a lost engine** stop the job on the engine and wait until it is over
//!   (`Trellis2::stop`, at most 10 minutes: a decode and a bake are not stopped) before the job ends
//!   and its turn is let go. A job seen done has its mesh taken and is let go on the engine
//!   (`DELETE`), whatever came of the mesh.
//! - `out_of_memory` is `out_of_memory`; the engine's `invalid_input` is `unreadable_image`.
//!
//! **A caller that names neither an engine nor a row** has its job made by the family its
//! `params` are of ([`family_of_params`]): TripoSR's `mc_resolution` is a `triposr` row's, any
//! of TRELLIS.2's own fields a `trellis2` row's, and the common ones (`format`,
//! `remove_background`, `foreground_ratio`) either's. A caller of before, who sends
//! `mc_resolution`, keeps its TripoSR once a `trellis2` row is in the table.

use crate::api::{ApiError, AppState};
use crate::calls::Call;
use crate::chat_request::invalid;
use crate::inputs::Input;
use crate::job_runner::{engine_failed, keep, stage, Done, Failure, Temp};
use crate::jobs::Run;
use crate::upscale::ImageError;
use ai_router_core::ai_service_client::trellis2::{self, JobEnd, MeshJobRequest, Trellis2, Trellis2Info};
use ai_router_core::ai_service_client::triposr::{
    GenerateError, MeshFormat, MeshRequest, Triposr, FOREGROUND_RATIO_DEFAULT, FOREGROUND_RATIO_MAX, FOREGROUND_RATIO_MIN, GENERATE_TIMEOUT, IMAGE_MAX_BYTES, MC_RESOLUTION_DEFAULT, MC_RESOLUTION_MAX,
    MC_RESOLUTION_MIN, MESH_MAX_BYTES, SETTLE_TIMEOUT,
};
use ai_router_core::ai_services::{family_of, Family};
use ai_router_core::arbiter::models::ModelKey;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

/// The longest side of the picture the engine is sent.
pub const PICTURE_MAX_EDGE: u32 = 2_048;
/// The grey a transparent picture is laid on when the engine is not to remove the background.
pub const MATTE_GREY: u8 = 128;

/// What a `mesh` job is asked for, as checked when it is asked for: by the row's family.
#[derive(Debug, Clone, PartialEq)]
pub enum MeshAsk {
    Triposr(TriposrAsk),
    Trellis2(Trellis2Ask),
}

/// What a `triposr` row is asked.
#[derive(Debug, Clone, PartialEq)]
pub struct TriposrAsk {
    pub format: MeshFormat,
    pub mc_resolution: u32,
    pub remove_background: bool,
    pub foreground_ratio: f64,
}

impl Default for TriposrAsk {
    fn default() -> Self {
        Self { format: MeshFormat::Glb, mc_resolution: MC_RESOLUTION_DEFAULT, remove_background: true, foreground_ratio: FOREGROUND_RATIO_DEFAULT }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct TriposrParams {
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
fn ask_from(params: Option<Value>) -> Result<TriposrAsk, ApiError> {
    let params: TriposrParams = serde_json::from_value(params.unwrap_or_else(|| Value::Object(Default::default()))).map_err(|_| invalid("invalid_params"))?;
    let defaults = TriposrAsk::default();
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
    Ok(TriposrAsk { format, mc_resolution, remove_background: params.remove_background.unwrap_or(defaults.remove_background), foreground_ratio })
}

/// Read and check the job's `params` against what the row's engine takes, and that
/// the child that reads pictures is there (a machine without it cannot make one: `503 model_down`).
pub(crate) async fn ask_of(state: &AppState, call: &Call, params: Option<Value>) -> Result<MeshAsk, ApiError> {
    let ask = match family_of(&call.row.service) {
        Some(Family::Trellis2) => {
            // The pipelines are the engine's: asked now, the documented ones when it does not say.
            let info = Trellis2::for_row(state.serving.http.ai.clone(), &call.row).info(ASK_TIMEOUT).await.unwrap_or_else(|error| {
                let said: String = error.chars().filter(|ch| !ch.is_control()).take(200).collect();
                tracing::warn!(row = call.row_id, error = %said, "the engine did not say its pipelines: the documented ones are taken");
                Trellis2Info::documented()
            });
            MeshAsk::Trellis2(trellis2_ask_from(params, &info)?)
        }
        _ => MeshAsk::Triposr(ask_from(params)?),
    };
    if !state.serving.upscale.pictures_offered() {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down"));
    }
    Ok(ask)
}

/// How long the engine may take to say its pipelines.
const ASK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The fields only TripoSR takes, and the ones only TRELLIS.2 does.
const TRIPOSR_ONLY: [&str; 1] = ["mc_resolution"];
const TRELLIS2_ONLY: [&str; 11] = ["pipeline", "seed", "ss_steps", "shape_steps", "tex_steps", "ss_guidance", "shape_guidance", "tex_guidance", "decimation_target", "texture_size", "texture_format"];

/// The family a job's `params` are of, for a caller that names neither an engine nor a row: one
/// that has a field only one family takes is that family's; `None` (any row) otherwise, and for
/// `params` with fields of both, which no row takes (its row refuses them, `400 invalid_params`).
pub(crate) fn family_of_params(params: Option<&Value>) -> Option<Family> {
    let fields = params?.as_object()?;
    let has = |names: &[&str]| names.iter().any(|name| fields.contains_key(*name));
    match (has(&TRIPOSR_ONLY), has(&TRELLIS2_ONLY) || fields.contains_key("remesh")) {
        (true, false) => Some(Family::Triposr),
        (false, true) => Some(Family::Trellis2),
        _ => None,
    }
}

/// What a `trellis2` row is asked: the engine's request but its id (the job's), and what the
/// engine says a job of the pipeline takes of the device.
#[derive(Debug, Clone, PartialEq)]
pub struct Trellis2Ask {
    pub request: MeshJobRequest,
    pub peak_vram_bytes: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Trellis2Params {
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    pipeline: Option<String>,
    #[serde(default)]
    seed: Option<u32>,
    #[serde(default)]
    ss_steps: Option<u32>,
    #[serde(default)]
    shape_steps: Option<u32>,
    #[serde(default)]
    tex_steps: Option<u32>,
    #[serde(default)]
    ss_guidance: Option<f64>,
    #[serde(default)]
    shape_guidance: Option<f64>,
    #[serde(default)]
    tex_guidance: Option<f64>,
    #[serde(default)]
    decimation_target: Option<u32>,
    #[serde(default)]
    texture_size: Option<u32>,
    #[serde(default)]
    texture_format: Option<String>,
    #[serde(default)]
    remesh: Option<bool>,
    #[serde(default)]
    remove_background: Option<bool>,
    #[serde(default)]
    foreground_ratio: Option<f64>,
}

/// The ask of a `trellis2` row from the `params`, every value inside what the engine documents and
/// the pipeline one `info` lists; anything else is `400 invalid_params`.
fn trellis2_ask_from(params: Option<Value>, info: &Trellis2Info) -> Result<Trellis2Ask, ApiError> {
    let bad = || invalid("invalid_params");
    let params: Trellis2Params = serde_json::from_value(params.unwrap_or_else(|| Value::Object(Default::default()))).map_err(|_| bad())?;
    let format = match params.format.as_deref().map(str::trim) {
        None => MeshFormat::Glb,
        Some(text) => MeshFormat::parse(text).ok_or_else(bad)?,
    };
    let pipeline = params.pipeline.as_deref().map(str::trim).unwrap_or(trellis2::PIPELINE_DEFAULT).to_string();
    let listed = info.pipeline(&pipeline).ok_or_else(bad)?;
    let within = |value: f64, min: f64, max: f64| value.is_finite() && (min..=max).contains(&value);
    let steps = |value: Option<u32>| {
        let value = value.unwrap_or(trellis2::STEPS_DEFAULT);
        (trellis2::STEPS_MIN..=trellis2::STEPS_MAX).contains(&value).then_some(value).ok_or_else(bad)
    };
    let guidance = |value: Option<f64>, default: f64| {
        let value = value.unwrap_or(default);
        within(value, trellis2::GUIDANCE_MIN, trellis2::GUIDANCE_MAX).then_some(value).ok_or_else(bad)
    };
    let seed = params.seed.unwrap_or_else(|| rand::random::<u32>() % (trellis2::SEED_MAX + 1));
    if seed > trellis2::SEED_MAX {
        return Err(bad());
    }
    let decimation_target = params.decimation_target.unwrap_or(trellis2::DECIMATION_DEFAULT);
    if !(trellis2::DECIMATION_MIN..=trellis2::DECIMATION_MAX).contains(&decimation_target) {
        return Err(bad());
    }
    let texture_size = params.texture_size.unwrap_or(trellis2::TEXTURE_SIZE_DEFAULT);
    if !trellis2::TEXTURE_SIZES.contains(&texture_size) {
        return Err(bad());
    }
    let texture_format = params.texture_format.as_deref().map(str::trim).unwrap_or(trellis2::TEXTURE_FORMAT_DEFAULT).to_string();
    if !trellis2::TEXTURE_FORMATS.contains(&texture_format.as_str()) {
        return Err(bad());
    }
    let foreground_ratio = params.foreground_ratio.unwrap_or(trellis2::FOREGROUND_RATIO_DEFAULT);
    if !within(foreground_ratio, trellis2::FOREGROUND_RATIO_MIN, trellis2::FOREGROUND_RATIO_MAX) {
        return Err(bad());
    }
    let request = MeshJobRequest {
        id: String::new(),
        format,
        pipeline,
        seed,
        ss_steps: steps(params.ss_steps)?,
        shape_steps: steps(params.shape_steps)?,
        tex_steps: steps(params.tex_steps)?,
        ss_guidance: guidance(params.ss_guidance, trellis2::SS_GUIDANCE_DEFAULT)?,
        shape_guidance: guidance(params.shape_guidance, trellis2::SHAPE_GUIDANCE_DEFAULT)?,
        tex_guidance: guidance(params.tex_guidance, trellis2::TEX_GUIDANCE_DEFAULT)?,
        decimation_target,
        texture_size,
        texture_format,
        remesh: params.remesh.unwrap_or(true),
        remove_background: params.remove_background.unwrap_or(true),
        foreground_ratio,
    };
    Ok(Trellis2Ask { request, peak_vram_bytes: listed.peak_vram_bytes })
}

/// Look at the picture before the job waits: one that cannot be read, or has more pixels than the child
/// takes, is a `400` now and not a failure after the queue; a machine without the child cannot make
/// one (`503 model_down`).
pub(crate) async fn check_picture(state: &AppState, input: &Input) -> Result<(), ApiError> {
    state.serving.upscale.check(&input.path).await.map(|_| ()).map_err(|error| match error {
        ImageError::Unreadable => invalid("unreadable_image"),
        ImageError::TooLarge => invalid("image_too_large"),
        ImageError::Failed => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down"),
    })
}

/// The most of a mesh kept: the engine's own limit, or the store's, whichever is less.
fn mesh_limit(files_max_bytes: u64) -> u64 {
    MESH_MAX_BYTES.min(files_max_bytes)
}

/// Make the mesh from `input` and keep it, by the row's engine.
pub(crate) async fn run(state: &AppState, call: &Call, run: &Run, input: &Input, ask: &MeshAsk, cancel: &CancellationToken) -> Result<Done, Failure> {
    match ask {
        MeshAsk::Triposr(ask) => run_triposr(state, call, run, input, ask, cancel).await,
        MeshAsk::Trellis2(ask) => run_trellis2(state, call, run, input, ask, cancel).await,
    }
}

async fn run_triposr(state: &AppState, call: &Call, run: &Run, input: &Input, ask: &TriposrAsk, cancel: &CancellationToken) -> Result<Done, Failure> {
    stage(run, None, "uploading");
    // The caller's picture is read by the child, which writes the one the engine is sent.
    let picture = Temp::new(state)?;
    state.serving.upscale.copy_png(&input.path, PICTURE_MAX_EDGE, (!ask.remove_background).then_some(MATTE_GREY), picture.path(), IMAGE_MAX_BYTES).await.map_err(|error| match error {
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
    let held = state.liveness.hold(&call.row.url);
    let made = triposr.generate(&request, mesh.path(), mesh_limit(state.files.config().max_file_bytes()), GENERATE_TIMEOUT, |name| stage(run, None, name)).await;
    drop(picture);
    // The engine may be inferring still after a timeout; it is waited for before the turn is let go.
    if matches!(made, Err(GenerateError::NoAnswer(_))) {
        if let Err(error) = triposr.settle_after_timeout(SETTLE_TIMEOUT).await {
            let said: String = error.chars().filter(|ch| !ch.is_control()).take(200).collect();
            tracing::warn!(row = call.row_id, error = %said, "an engine that timed out was not found free: its turn is let go while it may still be inferring");
        }
    }
    drop(held);
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    match made {
        Ok(_) => {}
        Err(GenerateError::OutOfMemory) => return Err(Failure::Code("out_of_memory")),
        Err(GenerateError::NoAnswer(text)) => return Err(engine_failed(call, &text)),
        Err(GenerateError::Failed(text)) => return Err(engine_failed(call, &text)),
    }
    let output = keep(state, call, mesh, ask.format.file_name(), ask.format.mime(), cancel).await?;
    Ok(Done { outputs: vec![output], warnings: Vec::new() })
}

/// The model a TRELLIS.2 job takes on its row's GPU group: the row's, named by the pipeline. The size the
/// engine says a job of the pipeline takes (its `/api/info`) is told to the arbiter as the size of it; a
/// pipeline the engine says no size of keeps what was seen of it before, or is loaded alone.
pub(crate) fn pipeline_key(call: &Call, ask: &Trellis2Ask, gpu: &ai_router_core::arbiter::gpu::GpuGroups) -> ModelKey {
    let key = ModelKey::new(&call.row.group, call.row.service.trim(), &ask.request.pipeline);
    if let Some(size) = ask.peak_vram_bytes {
        gpu.observe_size(&key, size);
    }
    key
}

/// After a TRELLIS.2 job's turn is let go: the engine loads its models stage by stage and holds almost
/// nothing between jobs, so when it says its models are off the GPU the pipeline's model leaves the
/// arbiter's table (its size is kept), and the room is the group's again at once. An engine that does not
/// say so (a job of another caller runs) keeps it there until the arbiter needs the room and asks.
pub(crate) async fn forget_if_let_go(state: &AppState, call: &Call, key: &ModelKey) {
    let read_at = tokio::time::Instant::now();
    if let Ok(said) = Trellis2::for_row(state.serving.http.ai.clone(), &call.row).state(ASK_TIMEOUT).await {
        if said.loaded == Some(false) {
            state.serving.gpu.forget_unloaded(key, read_at);
        }
    }
}

async fn run_trellis2(state: &AppState, call: &Call, run: &Run, input: &Input, ask: &Trellis2Ask, cancel: &CancellationToken) -> Result<Done, Failure> {
    let give_up_at = tokio::time::Instant::now() + trellis2::JOB_MAX_WAIT;
    stage(run, None, "uploading");
    // The child's PNG with its transparency kept, whatever `remove_background` says.
    let picture = Temp::new(state)?;
    state.serving.upscale.copy_png(&input.path, PICTURE_MAX_EDGE, None, picture.path(), trellis2::IMAGE_MAX_BYTES).await.map_err(|error| match error {
        ImageError::Unreadable => Failure::Code("unreadable_image"),
        ImageError::TooLarge => Failure::Code("image_too_large"),
        ImageError::Failed => Failure::Code("conversion_failed"),
    })?;
    let image = tokio::fs::read(picture.path()).await.map_err(|_| Failure::Code("internal"))?;
    drop(picture);
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    let engine = Trellis2::for_row(state.serving.http.ai.clone(), &call.row);
    let request = MeshJobRequest { id: run.id.clone(), ..ask.request.clone() };
    engine.submit(&request, &image, cancel, give_up_at).await.map_err(|error| engine_failed(call, &error))?;
    drop(image);
    let told = |job: &trellis2::Trellis2Job| stage(run, job.progress, job.stage.as_deref().unwrap_or("running"));
    let job = match engine.await_job(&request.id, cancel, give_up_at, told).await {
        Ok(job) => job,
        Err(JobEnd::Cancelled) => return Err(Failure::Cancelled),
        Err(JobEnd::OutOfMemory(said)) => {
            tracing::warn!(row = call.row_id, error = %said, "the engine ran out of memory");
            return Err(Failure::Code("out_of_memory"));
        }
        Err(JobEnd::InvalidInput(said)) => {
            tracing::warn!(row = call.row_id, error = %said, "the engine could not use the picture");
            return Err(Failure::Code("unreadable_image"));
        }
        Err(JobEnd::Other(said)) => return Err(engine_failed(call, &said)),
    };
    stage(run, Some(1.0), "receiving");
    let mesh = Temp::new(state)?;
    let fetched = engine.fetch_output(&job, request.format, mesh.path(), mesh_limit(state.files.config().max_file_bytes()), cancel).await;
    // Let go on the engine, whatever came of the mesh (it would be gone in an hour anyway).
    engine.delete_job(&request.id, ASK_TIMEOUT).await;
    if let Err(error) = fetched {
        return Err(engine_failed(call, &error));
    }
    let output = keep(state, call, mesh, request.format.file_name(), request.format.mime(), cancel).await?;
    Ok(Done { outputs: vec![output], warnings: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn made(params: Option<Value>) -> TriposrAsk {
        ask_from(params).ok().expect("the params are taken")
    }

    fn refused(params: Value) -> bool {
        ask_from(Some(params)).is_err()
    }

    /// No params is the engine's own defaults; each value is taken only inside what the engine takes.
    #[test]
    fn the_params_are_checked_against_what_the_engine_takes() {
        assert_eq!(made(None), TriposrAsk::default());
        assert_eq!(made(Some(json!({}))), TriposrAsk { format: MeshFormat::Glb, mc_resolution: 256, remove_background: true, foreground_ratio: 0.85 });
        let all = made(Some(json!({"format": "obj", "mc_resolution": 32, "remove_background": false, "foreground_ratio": 0.5})));
        assert_eq!(all, TriposrAsk { format: MeshFormat::Obj, mc_resolution: 32, remove_background: false, foreground_ratio: 0.5 });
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

    fn trellis2(params: Value) -> Result<Trellis2Ask, ApiError> {
        let info = Trellis2Info {
            pipelines: vec![
                trellis2::Pipeline { name: "512".into(), peak_vram_bytes: Some(4_800 * 1024 * 1024) },
                trellis2::Pipeline { name: "1024_cascade".into(), peak_vram_bytes: None },
            ],
        };
        trellis2_ask_from(Some(params), &info)
    }

    /// TRELLIS.2's fields within what the engine documents, the pipeline one the engine lists, and
    /// its defaults (its own crop, `foreground_ratio` 1.0) when the caller says nothing.
    #[test]
    fn the_params_of_trellis2_are_checked_against_what_the_engine_takes() {
        let ask = trellis2(json!({})).ok().unwrap();
        let request = &ask.request;
        assert_eq!((request.format, request.pipeline.as_str(), request.ss_steps, request.tex_guidance, request.foreground_ratio), (MeshFormat::Glb, "512", 12, 1.0, 1.0));
        assert_eq!((request.decimation_target, request.texture_size, request.texture_format.as_str(), request.remesh, request.remove_background), (500_000, 2048, "webp", true, true));
        assert_eq!(ask.peak_vram_bytes, Some(4_800 * 1024 * 1024));
        let all = trellis2(json!({"format": "obj", "pipeline": "1024_cascade", "seed": 5, "ss_steps": 50, "shape_steps": 1, "tex_steps": 20, "ss_guidance": 0, "shape_guidance": 20, "tex_guidance": 3.5,
            "decimation_target": 10000, "texture_size": 4096, "texture_format": "png", "remesh": false, "remove_background": false, "foreground_ratio": 0.5})).ok().unwrap();
        assert_eq!((all.request.pipeline.as_str(), all.request.seed, all.request.texture_format.as_str(), all.peak_vram_bytes), ("1024_cascade", 5, "png", None));
        for bad in [
            json!({"pipeline": "1536_cascade"}),
            json!({"mc_resolution": 256}),
            json!({"ss_steps": 0}),
            json!({"tex_steps": 51}),
            json!({"shape_guidance": 20.5}),
            json!({"decimation_target": 9_999}),
            json!({"texture_size": 3000}),
            json!({"texture_format": "jpg"}),
            json!({"foreground_ratio": 0.4}),
            json!({"seed": 2_147_483_648u64}),
            json!({"format": "stl"}),
            json!({"remesh": "yes"}),
        ] {
            assert!(trellis2(bad.clone()).is_err(), "{bad}");
        }
    }

    /// A caller that names no engine has its job made by the family of its `params`.
    #[test]
    fn the_params_say_the_family_when_no_engine_is_named() {
        assert_eq!(family_of_params(Some(&json!({"mc_resolution": 128, "format": "obj"}))), Some(Family::Triposr));
        assert_eq!(family_of_params(Some(&json!({"pipeline": "512"}))), Some(Family::Trellis2));
        assert_eq!(family_of_params(Some(&json!({"remesh": false}))), Some(Family::Trellis2));
        for either in [json!({}), json!({"format": "glb", "remove_background": false, "foreground_ratio": 0.9}), json!({"mc_resolution": 1, "seed": 1})] {
            assert_eq!(family_of_params(Some(&either)), None, "{either}");
        }
        assert_eq!(family_of_params(None), None);
    }

    #[test]
    fn the_store_can_lower_the_limit_but_not_raise_it() {
        assert_eq!(mesh_limit(10 << 20), 10 << 20);
        assert_eq!(mesh_limit(u64::MAX), MESH_MAX_BYTES);
    }
}
