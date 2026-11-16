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
//!   `invalid_res` or `invalid_seed`, a misspelt or mistyped field `invalid_params`; the first
//!   picture is looked at by [`check_picture`] (`unreadable_image`, `image_too_large`, `unsupported_image`). The mode is
//!   `i2v` with an input picture, else `t2v`; the engine is never named (`invalid_engine`).
//! - [`run`]: the first picture, made by the picture child (`ai_router_image`), sent as base64; the
//!   engine's job started (a start whose answer is lost is not sent twice, and its job is stopped:
//!   `Hyperflow::submit`), followed once a second, and cancelled when the job is; the video taken
//!   by the one path the client allows, checked to be a WebM that ffprobe reads, and kept as one
//!   output, `video.webm` (`video/webm`, [`Kind::Video`]). The job holds its turn
//!   (the row's slot and the model's use) from its start until the engine's job is over, a cancelled
//!   one until the engine has stopped it. A failure of any of it is `engine_failed`, but the engine's `code: out_of_memory` is `out_of_memory`
//!   (backend-contract-followup-2026-11-16.md); the taken clip's job is then deleted on the engine (`DELETE`, best effort). The licence of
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
/// How long telling the engine to let a taken clip go may take.
const DELETE_TIMEOUT: Duration = Duration::from_secs(30);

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

/// A picture's sides from its first bytes (what `check_picture` reads where the picture child is not
/// installed: the router decodes no picture itself): a PNG's header, or the first frame header of a
/// JPEG. None for anything else, or a header that is cut or not sensible.
pub(crate) fn picture_size(head: &[u8]) -> Option<(u32, u32)> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        let chunk = head.get(8..24)?;
        let (width, height) = (u32::from_be_bytes(chunk[8..12].try_into().ok()?), u32::from_be_bytes(chunk[12..16].try_into().ok()?));
        return (&chunk[4..8] == b"IHDR" && width > 0 && height > 0).then_some((width, height));
    }
    if !head.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    loop {
        // A marker: 0xFF, then its code (fill bytes of 0xFF may come before).
        while *head.get(at)? == 0xFF && *head.get(at + 1)? == 0xFF {
            at += 1;
        }
        if *head.get(at)? != 0xFF {
            return None;
        }
        let code = *head.get(at + 1)?;
        at += 2;
        match code {
            // Markers with no length (restart, start/end of image, temporary).
            0x01 | 0xD0..=0xD8 => continue,
            // The start of a frame: precision, height, width.
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                let frame = head.get(at + 2..at + 7)?;
                let (height, width) = (u32::from(u16::from_be_bytes([frame[1], frame[2]])), u32::from(u16::from_be_bytes([frame[3], frame[4]])));
                return (width > 0 && height > 0).then_some((width, height));
            }
            // The scan or the end: no frame header came.
            0xD9 | 0xDA => return None,
            _ => {
                let length = usize::from(u16::from_be_bytes([*head.get(at)?, *head.get(at + 1)?]));
                if length < 2 {
                    return None;
                }
                at += length;
            }
        }
    }
}

/// How much of a picture is read to find its sides without the child (the headers of a JPEG are in front of its data).
const HEAD_READ_BYTES: usize = 1024 * 1024;

/// Whether the first picture of a video can be taken, said when the job is asked for (a `400` with a code,
/// not a failure after the queue). With the picture child (`ai_router_image`): what it reads, within
/// the pixels the upscaler allows (the same limit as the `upscale` job's). **Without it**: only a
/// PNG or a JPEG of at most [`hyperflow::FIRST_PICTURE_MAX_BYTES`] bytes and of the pixels that limit
/// allows, read from its header; any other form is `unsupported_image`.
pub(crate) async fn check_picture(state: &AppState, input: &Input) -> Result<(), ApiError> {
    use crate::upscale::ImageError;
    if state.serving.upscale.pictures_offered() {
        return state.serving.upscale.check(&input.path).await.map(|_| ()).map_err(|error| match error {
            ImageError::Unreadable => invalid("unreadable_image"),
            ImageError::TooLarge => invalid("image_too_large"),
            ImageError::Failed => ApiError::new(axum::http::StatusCode::SERVICE_UNAVAILABLE, "model_down"),
        });
    }
    if !matches!(input.mime.as_str(), "image/png" | "image/jpeg") {
        return Err(invalid("unsupported_image"));
    }
    if input.bytes > hyperflow::FIRST_PICTURE_MAX_BYTES {
        return Err(invalid("image_too_large"));
    }
    let path = input.path.clone();
    let head = tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut head = Vec::new();
        std::fs::File::open(path).and_then(|file| file.take(HEAD_READ_BYTES as u64).read_to_end(&mut head)).map(|_| head)
    })
    .await
    .map_err(|_| ApiError::new(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "internal"))?
    .map_err(|_| ApiError::new(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "internal"))?;
    let (width, height) = picture_size(&head).ok_or_else(|| invalid("unreadable_image"))?;
    if u64::from(width) * u64::from(height) > u64::from(state.serving.upscale.max_megapixels()) * 1_000_000 {
        return Err(invalid("image_too_large"));
    }
    Ok(())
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
    // One deadline for the start's waits (a full engine) and the engine's work together.
    let give_up_at = tokio::time::Instant::now() + hyperflow::JOB_MAX_WAIT;
    let engine_id = engine.submit(&request, cancel, give_up_at).await.map_err(|error| engine_failed(call, &error))?;
    let progress = |job: &hyperflow::HyperflowJob| jobs::progress(&state.db, id, job.progress, Some("generating"));
    let done = engine
        .await_job(&engine_id, cancel, give_up_at.saturating_duration_since(tokio::time::Instant::now()), progress)
        .await
        .map_err(|end| match end {
            // Memory is the engine's own word for it (`code`), as a mesh's 507 is: the caller may ask for less.
            hyperflow::JobEnd::OutOfMemory(said) => {
                tracing::warn!(row = call.row_id, error = %said.chars().take(200).collect::<String>(), "an engine ran out of memory for a job");
                Failure::Code("out_of_memory")
            }
            hyperflow::JobEnd::Other(said) => engine_failed(call, &said),
        })?;
    stage(state, id, Some(1.0), "receiving");
    let video = Temp::new(state)?;
    let fetched = engine.fetch_output(&done, video.path(), hyperflow::OUTPUT_MAX_BYTES, cancel).await;
    // The video is taken (or could not be): the engine may let the job and its file go. What it says of that
    // fails nothing (an older engine has no such route).
    engine.delete_job(&done.id, DELETE_TIMEOUT).await;
    fetched.map_err(|error| engine_failed(call, &error))?;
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
