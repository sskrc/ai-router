//! The job `video`: a clip with its sound from a prompt and, if given, a first
//! picture, made by a `hyperflow` row (new-backends-2026-11-15.md section 1 (d)).
//!
//! `job_api` calls [`ask_of`] when the job is asked for (what can be checked
//! without waiting is a `400` with a code), and `job_runner` calls [`run`] once
//! the job has its engine's turn.
//!
//! - [`ask_of`]: `params` = `prompt` (required, 2,000 characters), `steps` (4, 6),
//!   `frames`, `res`, `seed`, each against the lists of `ai_service_client::hyperflow`
//!   and the row's `max_duration` (`frames` at most `max_duration * 24`); a value the
//!   engine cannot take is `invalid_prompt`, `invalid_steps`, `invalid_frames`,
//!   `invalid_res` or `invalid_seed`, a misspelt or mistyped field `invalid_params`. The mode is
//!   `i2v` with an input picture, else `t2v`; the engine is never named (`invalid_engine`).
//! - [`run`]: the first picture, made by the picture child (`ai_router_image`), sent as base64; the
//!   engine's job started (a start whose answer is lost is not sent twice, and its job is stopped:
//!   `Hyperflow::submit`), followed once a second, and cancelled when the job is; the video taken
//!   by the one path the client allows, checked to be a WebM that ffprobe reads, and kept as one
//!   output, `video.webm` (`video/webm`, [`Kind::Video`]). The job holds its turn
//!   (the row's slot and the model's use) from its start until the engine's job is over, a cancelled
//!   one until the engine has stopped it. A failure of any of it is `engine_failed`. The licence of
//!   the weights (MiniMax H3 Community License) is the operator's and the caller's, not judged here.

use crate::api::{ApiError, AppState};
use crate::calls::Call;
use crate::chat_request::invalid;
use crate::inputs::Input;
use crate::job_runner::{engine_failed, keep, stage, Done, Failure, Temp};
use crate::jobs;
use crate::sniff::Kind;
use ai_router_core::ai_service_client::hyperflow::{self, Hyperflow, VideoRequest};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How long ffprobe may take to read the video.
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

/// What a `video` job is asked for, as checked when it is asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoAsk {
    pub prompt: String,
    pub steps: u32,
    pub frames: u32,
    pub res: String,
    pub seed: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    prompt: String,
    #[serde(default)]
    steps: Option<u32>,
    #[serde(default)]
    frames: Option<u32>,
    #[serde(default)]
    res: Option<String>,
    #[serde(default)]
    seed: Option<u32>,
}

/// Read and check the job's `params` against what the row's engine takes.
pub(crate) async fn ask_of(_state: &AppState, call: &Call, params: Option<Value>) -> Result<VideoAsk, ApiError> {
    let params: Params = serde_json::from_value(params.unwrap_or_else(|| Value::Object(Default::default()))).map_err(|_| invalid("invalid_params"))?;
    let prompt = params.prompt.trim().to_string();
    if prompt.is_empty() || prompt.chars().count() > hyperflow::PROMPT_MAX_CHARS {
        return Err(invalid("invalid_prompt"));
    }
    let steps = params.steps.unwrap_or(hyperflow::STEPS_DEFAULT);
    if !hyperflow::STEPS.contains(&steps) {
        return Err(invalid("invalid_steps"));
    }
    let frames = params.frames.unwrap_or(hyperflow::FRAMES_DEFAULT);
    if !hyperflow::frames_within(call.row.video_seconds_limit()).contains(&frames) {
        return Err(invalid("invalid_frames"));
    }
    let res = params.res.unwrap_or_else(|| hyperflow::RESOLUTION_DEFAULT.to_string());
    if !hyperflow::RESOLUTIONS.contains(&res.as_str()) {
        return Err(invalid("invalid_res"));
    }
    let seed = match params.seed {
        Some(seed) if seed > hyperflow::SEED_MAX => return Err(invalid("invalid_seed")),
        Some(seed) => seed,
        None => rand::random::<u32>() & hyperflow::SEED_MAX,
    };
    Ok(VideoAsk { prompt, steps, frames, res, seed })
}

/// The first picture as the engine is sent it: a copy made by the picture child (upright, no
/// larger than the clip's long side, a JPEG), never the caller's file as it is. Where the child
/// is not installed, a PNG or JPEG within the limit goes as it is, and any other picture is not taken.
async fn first_picture(state: &AppState, call: &Call, input: &Input, res: &str) -> Result<Vec<u8>, Failure> {
    let max = hyperflow::FIRST_PICTURE_MAX_BYTES;
    let edge = res.split('x').filter_map(|side| side.parse::<u32>().ok()).max().unwrap_or(1344);
    let read = |path: &std::path::Path| std::fs::read(path).map_err(|_| Failure::Code("internal"));
    if state.serving.upscale.pictures_offered() {
        let copy = Temp::new(state)?;
        state.serving.upscale.copy(&input.path, edge, copy.path(), max).await.map_err(|error| match error {
            crate::upscale::ImageError::Unreadable => Failure::Code("unreadable_image"),
            crate::upscale::ImageError::TooLarge => Failure::Code("image_too_large"),
            crate::upscale::ImageError::Failed => {
                tracing::warn!(row = call.row_id, "the first picture of a video could not be copied");
                Failure::Code("conversion_failed")
            }
        })?;
        return read(copy.path());
    }
    if matches!(input.mime.as_str(), "image/png" | "image/jpeg") && input.bytes <= max {
        return read(&input.path);
    }
    Err(Failure::Code("conversion_failed"))
}

/// Whether ffprobe reads the file as a WebM or Matroska with a picture in it: what the engine made is
/// looked at by a program that decodes strangers' files, as a child (the converter), not believed by its name.
async fn readable(call: &Call, path: &std::path::Path) -> Result<(), Failure> {
    let mut probe = ai_router_core::ffmpeg::ffprobe(path);
    probe.args(["-v", "error", "-show_entries", "format=format_name:stream=codec_type", "-of", "json"]).limit_stdout(16 * 1024);
    let output = probe.run(PROBE_TIMEOUT).await.map_err(|error| {
        tracing::error!(row = call.row_id, %error, "ffprobe could not run on a video");
        Failure::Code("internal")
    })?;
    let unreadable = || {
        tracing::warn!(row = call.row_id, "the engine's video is not one ffprobe reads");
        Failure::Code("engine_failed")
    };
    if !output.status.success() {
        return Err(unreadable());
    }
    let report: Value = serde_json::from_slice(&output.stdout).map_err(|_| unreadable())?;
    let format = report.pointer("/format/format_name").and_then(Value::as_str).unwrap_or_default();
    let has_picture = report.get("streams").and_then(Value::as_array).is_some_and(|streams| streams.iter().any(|stream| stream["codec_type"] == "video"));
    if !(format.contains("webm") || format.contains("matroska")) || !has_picture {
        return Err(unreadable());
    }
    Ok(())
}

/// Make the video (from `input`, the first picture, if there is one) and keep it.
pub(crate) async fn run(state: &AppState, call: &Call, id: &str, input: Option<&Input>, ask: &VideoAsk, cancel: &CancellationToken) -> Result<Done, Failure> {
    let engine = Hyperflow::for_row(state.serving.http.ai.clone(), &call.row);
    let first = match input {
        Some(input) => {
            stage(state, id, None, "preparing");
            Some(first_picture(state, call, input, &ask.res).await?)
        }
        None => None,
    };
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    stage(state, id, None, "generating");
    let request = VideoRequest { prompt: ask.prompt.clone(), steps: ask.steps, frames: ask.frames, res: ask.res.clone(), seed: ask.seed, first };
    let engine_id = engine.submit(&request, cancel).await.map_err(|error| engine_failed(call, &error))?;
    let progress = |job: &hyperflow::HyperflowJob| jobs::progress(&state.db, id, job.progress, Some("generating"));
    let done = engine.await_job(&engine_id, cancel, hyperflow::JOB_MAX_WAIT, progress).await.map_err(|error| engine_failed(call, &error))?;
    stage(state, id, Some(1.0), "receiving");
    let video = Temp::new(state)?;
    engine.fetch_output(&done, video.path(), hyperflow::OUTPUT_MAX_BYTES).await.map_err(|error| engine_failed(call, &error))?;
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    readable(call, video.path()).await?;
    let path = video.path().to_path_buf();
    let output = keep(state, call, id, path, "video.webm", Kind::Video, "video/webm", cancel).await;
    // `keep` moved the file when it took it; what it did not take goes.
    drop(video);
    Ok(Done { outputs: vec![output?], warnings: Vec::new() })
}

#[cfg(test)]
mod tests;
