//! What a job does once it is admitted (ai-router-2026-11-01.md sections 6
//! and 8): wait for its engine's turn, make what the engine is given from the
//! file the token kept, follow the engine's job to its end, and keep what it
//! made as files of the token's.
//!
//! - **Separation**: the sound of the file as a 16-bit stereo 44.1 kHz WAV made by
//!   ffmpeg (the engine never reads the caller's container, and takes only this
//!   form, docs/ai-service-protocols.md), then the engine's job; each stem is a
//!   file. The engine serves one job at a time; a second one waits here for the
//!   row's slot instead of being refused by the engine with a 409.
//! - **Music**: the engine of the row (a `music-gen` one, or YuE2-Turbo,
//!   `MusicEngine`); the sound and the score of each song are files.
//! - **Upscale**: the picture enlarged by realesrgan (`upscale`), a program of this
//!   machine; the picture is read by a child, not here. One PNG, which is a file.
//! - **Cover**: the first ten minutes of the recording as 24 kHz mono FLAC (at
//!   most 40 MiB), made by ffmpeg, to YuE2-Turbo.
//! - **Mesh** and **Video**: the engines of their own API (`triposr`, `hyperflow`),
//!   which run on another machine; `mesh_job` and `video_job` do the work (the
//!   steps M1 and V1 of new-backends-2026-11-15.md), and each keeps its one file
//!   (`mesh.glb`/`mesh.obj`, `video.webm`).
//!
//! A job that is deleted (`cancel`) stops where it is: the engine's job is
//! deleted, so it stops using the GPU, and nothing it made is kept.

use crate::api::AppState;
use crate::calls::Call;
use crate::inputs::Input;
use crate::jobs::Run;
use ai_router_core::arbiter::models::ModelWait;
use ai_router_core::ai_service_client::heavy::{audio_extension, separation_stem_max_bytes, IMAGE_OUTPUT_MAX_BYTES, MUSIC_OUTPUT_MAX_BYTES, SCORE_OUTPUT_MAX_BYTES};
use ai_router_core::ai_service_client::music::{MusicAskWire, MusicEngine};
use ai_router_core::ai_service_client::yue2_turbo::COVER_MAX_BYTES;
use ai_router_core::ai_service_client::{AiService, ImageRequest, OutputShape, RemoteJob, SeparationOptions};
use ai_router_core::arbiter::media::MediaJobClass;
use crate::upscale_models::ImageUpscaleModelSpec;
use std::path::{Path, PathBuf};
use futures::FutureExt as _;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How long a job waits for its engine's turn (and its model's).
pub const JOB_WAIT: Duration = Duration::from_secs(30 * 60);
/// How long the engine may take to take a job.
const START_TIMEOUT: Duration = Duration::from_secs(120);
/// How long ffmpeg may take on a recording.
const CONVERT_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// The most of a recording a separation takes, in seconds: the engine's WAV is
/// 10.5 MB a minute.
pub const SEPARATION_MAX_SECONDS: f64 = 20.0 * 60.0;
/// The most of a recording a cover is made from, in seconds.
pub const COVER_MAX_SECONDS: f64 = 10.0 * 60.0;
const COVER_RATE: u32 = 24_000;

/// What a job is made of, as admitted.
pub enum Work {
    Separation { input: Input, options: SeparationOptions },
    Music { ask: MusicAskWire },
    Cover { input: Input, ask: MusicAskWire },
    Upscale { input: Input, spec: &'static ImageUpscaleModelSpec },
    /// Pictures from a prompt (`image-gen`).
    Image { request: ImageRequest },
    /// A 3D mesh from the picture (`mesh_job`).
    Mesh { input: Input, ask: crate::mesh_job::MeshAsk },
    /// A video, from the first picture if there is one (`video_job`).
    Video { input: Option<Input>, ask: crate::video_job::VideoAsk },
}

/// How a job ended when it did not make what was asked.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// It was deleted: nothing is written of it.
    Cancelled,
    Code(&'static str),
}

pub(crate) struct Done {
    pub(crate) outputs: Vec<Output>,
    pub(crate) warnings: Vec<String>,
}

/// A file a job made: its place, and what the answer says of it.
pub(crate) struct Output {
    pub(crate) file: Temp,
    pub(crate) name: String,
    pub(crate) mime: String,
    pub(crate) bytes: u64,
}

/// A file of the store's temporary directory, removed when dropped.
pub(crate) struct Temp(PathBuf);

impl Temp {
    pub(crate) fn new(state: &AppState) -> Result<Self, Failure> {
        state.files.temp_path().map(Temp).map_err(|_| Failure::Code("internal"))
    }

    /// A file made elsewhere in the work directory, which this owns from now.
    pub(crate) fn from_path(path: PathBuf) -> Self {
        Temp(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What the engine's error came to: a stop is not a failure. The engine's
/// words go to the log with the row, not to the caller.
pub(crate) fn engine_failed(call: &Call, error: &str) -> Failure {
    if error == "cancelled" {
        return Failure::Cancelled;
    }
    let said: String = error.chars().take(200).collect();
    tracing::warn!(row = call.row_id, error = %said, "an engine failed a job");
    Failure::Code("engine_failed")
}

pub(crate) fn stage(run: &Run, progress: Option<f64>, stage: &str) {
    run.progress(progress, Some(stage));
}

/// What a job made, and says: the files (in the work directory, removed when
/// dropped) the answer streams, and the codes of how it went.
pub(crate) async fn execute(state: &AppState, call: &Call, run: &Run, work: Work, cancel: &CancellationToken) -> Result<Done, Failure> {
    // The slot, the GPU group's turn and the model's loading are told as `queued` and `loading`
    // (router-holds-no-files-2026-11-20.md W1); a job that is given its turn is `running`.
    let told = |wait: ModelWait| match wait {
        ModelWait::Queued { ahead } => run.waiting("queued", Some(ahead)),
        ModelWait::Loading => run.waiting("loading", None),
    };
    // A TRELLIS.2 job takes the model of its pipeline, as large as the engine says a job of it is
    // (trellis2-mesh-2026-11-30.md): a `512` job does not hold the room of a `1024_cascade` one.
    let pipeline = match &work {
        Work::Mesh { ask: crate::mesh_job::MeshAsk::Trellis2(ask), .. } => Some(crate::mesh_job::pipeline_key(call, ask, state.serving.gpu)),
        _ => None,
    };
    let engaged = match &pipeline {
        Some(key) => call.engage_noting_as(state, JOB_WAIT, key, told).boxed(),
        None => call.engage_noting(state, JOB_WAIT, told).boxed(),
    };
    let _turn = tokio::select! {
        turn = engaged => turn.map_err(|_| Failure::Code("model_busy"))?,
        _ = cancel.cancelled() => return Err(Failure::Cancelled),
    };
    // A model that was not loaded is loaded by the work that follows: `loading` until the work says its first stage.
    if _turn.model_is_fresh() {
        run.waiting("loading", None);
    } else {
        stage(run, None, "starting");
    }
    match work {
        Work::Separation { input, options } => separate(state, call, run, &input, &options, cancel).await,
        Work::Music { ask } => compose(state, call, run, &ask, None, cancel).await,
        Work::Cover { input, ask } => compose(state, call, run, &ask, Some(&input), cancel).await,
        Work::Upscale { input, spec } => upscale(state, call, run, &input, spec, cancel).await,
        Work::Image { request } => generate_image(state, call, run, &request, cancel).await,
        Work::Mesh { input, ask } => {
            let made = crate::mesh_job::run(state, call, run, &input, &ask, cancel).await;
            drop(_turn);
            if let Some(key) = &pipeline {
                crate::mesh_job::forget_if_let_go(state, call, key).await;
            }
            made
        }
        Work::Video { input, ask } => crate::video_job::run(state, call, run, input.as_ref(), &ask, cancel).await,
    }
}

/// A file the job made, to be streamed to the caller: it is checked against
/// the one-file limit, and stays where it is made (the work directory).
pub(crate) async fn keep(state: &AppState, call: &Call, temp: Temp, name: &str, mime: &str, cancel: &CancellationToken) -> Result<Output, Failure> {
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    let bytes = std::fs::metadata(temp.path()).map(|meta| meta.len()).map_err(|_| Failure::Code("internal"))?;
    if bytes > state.files.config().max_file_bytes() {
        tracing::warn!(row = call.row_id, "a job's output is larger than a file may be");
        return Err(Failure::Code("file_too_large"));
    }
    Ok(Output { file: temp, name: crate::files::clean_name(name), mime: mime.to_string(), bytes })
}

// ----------------------------------------------------------------- upscale

/// The name the enlarged picture is kept under: the picture's own, and the
/// factor.
fn upscaled_name(input: &Input, scale: u32) -> String {
    let stem = Path::new(&input.name).file_stem().and_then(|stem| stem.to_str()).filter(|stem| !stem.is_empty()).unwrap_or("image");
    format!("{stem}-x{scale}.png")
}

async fn upscale(state: &AppState, call: &Call, run: &Run, input: &Input, spec: &ImageUpscaleModelSpec, cancel: &CancellationToken) -> Result<Done, Failure> {
    let dest = Temp::new(state)?;
    let report = |fraction: f64, stage: &str| run.progress(Some(fraction), Some(stage));
    let max_bytes = state.files.config().max_file_bytes();
    state.serving.upscale.make(&input.path, spec, dest.path(), max_bytes, &report, cancel).await.map_err(|failure| match failure {
        crate::upscale::Failure::Cancelled => Failure::Cancelled,
        crate::upscale::Failure::Code(code) => Failure::Code(code),
    })?;
    let output = keep(state, call, dest, &upscaled_name(input, spec.scale), "image/png", cancel).await?;
    Ok(Done { outputs: vec![output], warnings: Vec::new() })
}

// ------------------------------------------------------------------- image

async fn generate_image(state: &AppState, call: &Call, run: &Run, request: &ImageRequest, cancel: &CancellationToken) -> Result<Done, Failure> {
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    stage(run, None, "generating");
    let started = service.generate_image(request, START_TIMEOUT).await.map_err(|error| engine_failed(call, &error))?;
    let progress = |job: &RemoteJob| run.progress(job.progress.map(f64::from), job.stage.as_deref().or(Some("generating")));
    let shape = |output: &ai_router_core::ai_service_client::RemoteOutput| output.name.starts_with("image-").then_some((OutputShape::Png, IMAGE_OUTPUT_MAX_BYTES));
    let mut finished = crate::engine_jobs::finish(&service, &started, cancel, &state.files, shape, progress).await.map_err(|error| engine_failed(call, &error))?;
    if finished.made.len() != request.count as usize {
        return Err(engine_failed(call, "the engine made another number of pictures than asked"));
    }
    stage(run, Some(1.0), "receiving");
    let mut outputs = Vec::new();
    for made in &mut finished.made {
        outputs.push(keep(state, call, Temp::from_path(made.take()), &format!("{}.png", made.name), "image/png", cancel).await?);
    }
    Ok(Done { outputs, warnings: finished.warnings })
}

// -------------------------------------------------------------- separation

async fn separate(state: &AppState, call: &Call, run: &Run, input: &Input, options: &SeparationOptions, cancel: &CancellationToken) -> Result<Done, Failure> {
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    stage(run, None, "extracting");
    let wav = Temp::new(state)?;
    ai_router_core::transcription::extract_audio_section_wav(&input.path, wav.path(), 0.0, SEPARATION_MAX_SECONDS, MediaJobClass::ConvertMedia).await.map_err(|error| {
        let said: String = error.chars().take(200).collect();
        tracing::warn!(row = call.row_id, error = %said, "a recording could not be made into the engine's WAV");
        Failure::Code("conversion_failed")
    })?;
    if cancel.is_cancelled() {
        return Err(Failure::Cancelled);
    }
    let wav_bytes = std::fs::metadata(wav.path()).map(|meta| meta.len()).map_err(|_| Failure::Code("conversion_failed"))?;
    stage(run, None, "separating");
    // The request is not given up on a cancel (ai-router-job-cancel-race-2026-11-01.md): the engine may have taken
    // the job already, and its id is in the answer that would be dropped. It is waited for (at most START_TIMEOUT), and the cancel is
    // seen by `finish`, which deletes the engine's job by that id.
    let started = service.separate(wav.path(), options, START_TIMEOUT).await.map_err(|error| engine_failed(call, &error))?;
    let progress = |job: &RemoteJob| run.progress(job.progress.map(f64::from), Some("separating"));
    let shape = |_: &ai_router_core::ai_service_client::RemoteOutput| Some((OutputShape::Audio, separation_stem_max_bytes(wav_bytes)));
    let mut finished = crate::engine_jobs::finish(&service, &started, cancel, &state.files, shape, progress).await.map_err(|error| engine_failed(call, &error))?;
    drop(wav);
    stage(run, Some(1.0), "receiving");
    let mut outputs = Vec::new();
    for made in &mut finished.made {
        let extension = audio_extension(&made.content_type).ok_or(Failure::Code("engine_failed"))?;
        let mime = made.content_type.split(';').next().unwrap_or_default().trim().to_string();
        outputs.push(keep(state, call, Temp::from_path(made.take()), &format!("{}.{extension}", made.name), &mime, cancel).await?);
    }
    let mut warnings = finished.warnings;
    // A recording longer than the engine is given is cut at the limit.
    if wav_bytes >= (SEPARATION_MAX_SECONDS * 44_100.0 * 4.0) as u64 {
        warnings.push("truncated".to_string());
    }
    Ok(Done { outputs, warnings })
}

// ------------------------------------------------------------------- music

/// A cover's part of its recording as the FLAC the engine is sent: made by
/// ffmpeg, the engine is never given the caller's file.
async fn cover_flac(call: &Call, source: &Path, dest: &Path) -> Result<(), Failure> {
    let failed = |what: &str| {
        tracing::warn!(row = call.row_id, what, "a recording could not be made into the cover's FLAC");
        Failure::Code("conversion_failed")
    };
    let file = ai_router_core::converter::create_output(dest).map_err(|_| failed("create"))?;
    let mut command = ai_router_core::ffmpeg::ffmpeg();
    command.args(["-hide_banner", "-loglevel", "error", "-nostats", "-nostdin"]);
    command.ffmpeg_input(source);
    command.args(["-t", &format!("{COVER_MAX_SECONDS:.3}"), "-map", "0:a:0", "-vn", "-sn", "-dn", "-ac", "1", "-ar", &COVER_RATE.to_string(), "-c:a", "flac"]);
    let format = ai_router_core::ffmpeg::output_format_args("flac").ok_or_else(|| failed("format"))?;
    command.ffmpeg_output(&file, format);
    let output = command.run_media(CONVERT_TIMEOUT, MediaJobClass::ConvertMedia).await.map_err(|_| failed("run"))?;
    if !output.status.success() {
        return Err(failed("ffmpeg"));
    }
    if std::fs::metadata(dest).map(|meta| meta.len() > COVER_MAX_BYTES).unwrap_or(true) {
        return Err(Failure::Code("audio_too_long"));
    }
    Ok(())
}

fn mime_of_extension(extension: &str) -> &'static str {
    match extension {
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

/// The token a job's start is made with. A `music-gen` engine's start is one
/// request: given up on a cancel, the engine may have taken the job already
/// and its id is lost, so the request is waited for (at most its own timeout)
/// and `await_done` sees the cancel and deletes the job by that id. YuE2-Turbo's
/// start retries a full queue for up to half an hour, which a cancel has to end,
/// so it keeps the job's token: it looks at the cancel only before a request
/// and in the wait, and a cancel that comes in a request stops the job that
/// request made, by its id (yue2-turbo-cancel-race-2026-11-01.md).
fn start_token(engine: &MusicEngine, cancel: &CancellationToken) -> CancellationToken {
    if engine.loadable().is_some() {
        CancellationToken::new()
    } else {
        cancel.clone()
    }
}

/// A piece of music (or a cover of `source`) made by the row's engine; each
/// song's sound and score are kept.
async fn compose(state: &AppState, call: &Call, run: &Run, ask: &MusicAskWire, source: Option<&Input>, cancel: &CancellationToken) -> Result<Done, Failure> {
    let engine = MusicEngine::for_row(state.serving.http.ai.clone(), &call.row).ok_or(Failure::Code("engine_failed"))?;
    let started = match source {
        Some(input) => {
            stage(run, None, "extracting");
            let flac = Temp::new(state)?;
            cover_flac(call, &input.path, flac.path()).await?;
            if cancel.is_cancelled() {
                return Err(Failure::Cancelled);
            }
            stage(run, None, "composing");
            engine.start_cover(flac.path(), ask, &run.id, &start_token(&engine, cancel)).await
        }
        None => {
            stage(run, None, "composing");
            engine.start(ask, &run.id, &start_token(&engine, cancel)).await
        }
    };
    let engine_id = started.map_err(|error| engine_failed(call, &error))?;
    let outcome = songs_of(state, call, run, &engine, &engine_id, cancel).await;
    // The engine lets its outputs go (YuE2-Turbo keeps its own until they expire).
    engine.finish(&engine_id).await;
    outcome
}

async fn songs_of(state: &AppState, call: &Call, run: &Run, engine: &MusicEngine, engine_id: &str, cancel: &CancellationToken) -> Result<Done, Failure> {
    let done = engine
        .await_done(engine_id, cancel, |progress| run.progress(progress.fraction.map(f64::from), progress.stage.as_deref().or(Some("composing"))))
        .await
        .map_err(|error| engine_failed(call, &error))?;
    if done.songs.is_empty() {
        let said = done.failures.first().cloned().unwrap_or_default();
        return Err(engine_failed(call, &said));
    }
    stage(run, Some(1.0), "receiving");
    let (mut outputs, mut warnings) = (Vec::new(), Vec::new());
    for (number, song) in done.songs.iter().enumerate() {
        let number = number + 1;
        if let Some(part) = &song.audio {
            let temp = Temp::new(state)?;
            let extension = engine.fetch_audio(part, temp.path(), MUSIC_OUTPUT_MAX_BYTES).await.map_err(|error| engine_failed(call, &error))?;
            outputs.push(keep(state, call, temp, &format!("music-{number}.{extension}"), mime_of_extension(extension), cancel).await?);
        }
        if let Some(part) = &song.score {
            let text = engine.fetch_score(part).await.map_err(|error| engine_failed(call, &error))?;
            if text.len() as u64 > SCORE_OUTPUT_MAX_BYTES {
                return Err(Failure::Code("engine_failed"));
            }
            let temp = Temp::new(state)?;
            std::fs::write(temp.path(), text.as_bytes()).map_err(|_| Failure::Code("internal"))?;
            outputs.push(keep(state, call, temp, &format!("score-{number}.abc"), "text/vnd.abc", cancel).await?);
        }
        // What a recording was heard as, and its MIDI file (music-gen-transcribe-formats-2026-12-14.md).
        if let Some(part) = &song.events {
            let temp = Temp::new(state)?;
            engine.fetch_events(part, temp.path()).await.map_err(|error| engine_failed(call, &error))?;
            outputs.push(keep(state, call, temp, &format!("score-{number}.json"), "application/json", cancel).await?);
        }
        if let Some(part) = &song.midi {
            let temp = Temp::new(state)?;
            engine.fetch_midi(part, temp.path()).await.map_err(|error| engine_failed(call, &error))?;
            outputs.push(keep(state, call, temp, &format!("score-{number}.mid"), "audio/midi", cancel).await?);
        }
        if song.truncated && !warnings.iter().any(|code| code == "truncated") {
            warnings.push("truncated".to_string());
        }
    }
    if !done.failures.is_empty() {
        warnings.push("partial_failed".to_string());
    }
    Ok(Done { outputs, warnings })
}
