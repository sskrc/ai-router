//! The upscaler: realesrgan-ncnn-vulkan, a program of this machine that the
//! router runs for the jobs of kind `upscale` (ai-router-upscale-job-2026-11-01.md).
//!
//! It is not a row of the endpoint table. The table names servers; this is a
//! program started for one picture at a time, so what names it is the file
//! (`[upscale]`), and the arbiter is told of it the way a calling app's own upscale
//! tells it: a model `upscaler`, with no model name, in the group of this
//! machine's GPU (`row`). A job waits for the class and the tokens' turns at the
//! row's slot, and for the model on the group, like any call.
//!
//! The router never reads the picture itself. Everything that decodes or
//! encodes a stranger's bytes is `ai_router_image`, a child started as a
//! converter (`ai_router_core::converter`) in a workspace shared by the child, the
//! upscaler and the child again:
//!
//! 1. `prepare`: the picture upright, as 8-bit RGB `input.png`; its alpha, when
//!    it has one that is not opaque everywhere, as `alpha.png`.
//! 2. realesrgan-ncnn-vulkan on `input.png` into `output.png`: the largest tile
//!    first, a smaller one while an attempt fails for want of memory.
//! 3. `merge`, only when there is an alpha: it goes back on `output.png`, as
//!    `final.png`.
//!
//! What the router reads of the workspace is the 24 bytes of the PNG header of
//! the result (its sides) and the file, copied out without following links.

use crate::config::UpscaleConfig;
use ai_router_core::config::AiEndpoint;
use ai_router_core::converter::{Converter, Workspace};
use crate::upscale_models::{ImageUpscaleModelSpec, DEFAULT_BINARY};
use ai_router_core::process::{for_each_line, GroupedChild};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// The name the upscaler goes by in the table of the arbiter and in the row
/// that stands for it. A calling app's own upscale takes the same name.
pub const SERVICE: &str = "upscaler";
/// The id a job's `model` may name it by.
pub const ROW_ID: &str = "upscale";
/// Where the row says it is: this machine. It is never called; the arbiter
/// takes a use of the group's GPU for the URL's reach (`takes_gpu`).
const ROW_URL: &str = "http://127.0.0.1/upscaler";

const INPUT: &str = "input.png";
const ALPHA: &str = "alpha.png";
const OUTPUT: &str = "output.png";
const FINAL: &str = "final.png";
const COPY: &str = "copy.jpg";
const COPY_PNG: &str = "copy.png";

/// How long the child may take to look at a header, and to read or write a
/// whole picture.
const SIZE_LIMIT: Duration = Duration::from_secs(60);
const PICTURE_LIMIT: Duration = Duration::from_secs(10 * 60);
/// The address space a child of the picture may map: its decode is limited to
/// 2 GiB, and the model's output to 6 (`ai_router_image`).
const PREPARE_ADDRESS_SPACE: u64 = 8 * 1024 * 1024 * 1024;
const MERGE_ADDRESS_SPACE: u64 = 16 * 1024 * 1024 * 1024;
/// How long one run of the model may take.
const ATTEMPT_LIMIT: Duration = Duration::from_secs(30 * 60);
/// What the child says on stdout is a line of JSON.
const ANSWER_MAX: usize = 4096;

/// The row that stands for the upscaler in `group` (the group of this
/// machine's GPU): what `Call::engage` queues at and takes the model of.
pub fn row(group: &str) -> AiEndpoint {
    AiEndpoint { id: Some(ROW_ID.to_string()), ..AiEndpoint::new(SERVICE, ROW_URL, group) }
}

/// Why a picture was not taken in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    /// The bytes are not a picture the child reads.
    Unreadable,
    /// More pixels than `max_megapixels`, or than the child will decode.
    TooLarge,
    /// The child could not run, or failed in a way that is not the picture's.
    Failed,
}

/// Why a job's work did not make its picture.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The job was deleted.
    Cancelled,
    /// The code the job fails with.
    Code(&'static str),
}

/// What the child says of a picture it prepared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Prepared {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub alpha: bool,
}

/// The upscaler as the file sets it.
#[derive(Debug, Clone)]
pub struct Upscaler {
    binary: PathBuf,
    model_dir: PathBuf,
    helper: PathBuf,
    tile_sizes: Vec<u32>,
    max_pixels: u64,
}

impl Default for Upscaler {
    fn default() -> Self {
        Self::from_config(&UpscaleConfig::default())
    }
}

/// `ai_router_image`, beside the router's own program (a test is in `deps/`,
/// a level below where cargo puts the programs).
fn default_helper() -> PathBuf {
    const NAME: &str = "ai_router_image";
    let Ok(current) = std::env::current_exe() else {
        return PathBuf::from(NAME);
    };
    let beside = current.with_file_name(NAME);
    #[cfg(test)]
    if !beside.is_file() {
        if let Some(built) = current.parent().and_then(Path::parent) {
            return built.join(NAME);
        }
    }
    beside
}

/// The directory of the models: the one the file names (or the `models` in it),
/// else `models/` beside the program.
fn model_dir_of(binary: &Path, named: Option<&Path>) -> PathBuf {
    let beside = || binary.parent().map(|parent| parent.join("models")).unwrap_or_else(|| PathBuf::from("models"));
    match named {
        Some(dir) if dir.join("models").is_dir() => dir.join("models"),
        Some(dir) => dir.to_path_buf(),
        None => beside(),
    }
}

impl Upscaler {
    pub fn from_config(config: &UpscaleConfig) -> Self {
        let binary = config.binary.clone().unwrap_or_else(|| PathBuf::from(DEFAULT_BINARY));
        let mut tile_sizes = config.tile_sizes.clone().unwrap_or_else(|| vec![128, 96, 64]);
        tile_sizes.sort_unstable_by(|a, b| b.cmp(a));
        tile_sizes.dedup();
        Self {
            model_dir: model_dir_of(&binary, config.model_dir.as_deref()),
            helper: config.helper.clone().unwrap_or_else(default_helper),
            max_pixels: u64::from(config.max_megapixels.unwrap_or(24)) * 1_000_000,
            tile_sizes,
            binary,
        }
    }

    /// Whether this machine can upscale: the program and the child are there.
    /// Where realesrgan has no build (arm64) there is no upscaling, rather than
    /// jobs that fail.
    pub fn offered(&self) -> bool {
        self.binary.is_file() && self.helper.is_file()
    }

    /// The most pixels a picture may have, in millions (`GET /v1/engines`).
    pub fn max_megapixels(&self) -> u32 {
        (self.max_pixels / 1_000_000) as u32
    }

    /// Whether the child that reads pictures is there: a picture can be shown to
    /// a model (`copy`) without the upscaler's program.
    pub fn pictures_offered(&self) -> bool {
        self.helper.is_file()
    }

    /// A copy of the picture at `source` for a model to be shown, written to the
    /// new file `dest` (at most `max_bytes`): decoded and encoded again by the
    /// child, upright, no larger than `max_edge` on its longer side, as a JPEG.
    pub async fn copy(&self, source: &Path, max_edge: u32, dest: &Path, max_bytes: u64) -> Result<(), ImageError> {
        self.copy_as(source, max_edge, &["--out", COPY], COPY, dest, max_bytes).await
    }

    /// [`Self::copy`] as a PNG (what an engine that wants the alpha, or a flat
    /// picture, is sent): with the picture's alpha when it has one, or, with
    /// `matte`, laid on that grey (0 to 255) as 8-bit RGB. The limits on the
    /// pixels, the sides and the memory are the child's, as for the JPEG.
    pub async fn copy_png(&self, source: &Path, max_edge: u32, matte: Option<u8>, dest: &Path, max_bytes: u64) -> Result<(), ImageError> {
        let matte = matte.map(|grey| grey.to_string());
        let mut extra = vec!["--format", "png", "--out", COPY_PNG];
        if let Some(grey) = &matte {
            extra.extend(["--matte", grey.as_str()]);
        }
        self.copy_as(source, max_edge, &extra, COPY_PNG, dest, max_bytes).await
    }

    async fn copy_as(&self, source: &Path, max_edge: u32, extra: &[&str], made: &str, dest: &Path, max_bytes: u64) -> Result<(), ImageError> {
        let workspace = Workspace::new().map_err(|error| {
            tracing::error!(%error, "a workspace for a picture's copy could not be made");
            ImageError::Failed
        })?;
        let mut child = Converter::in_workspace(&self.helper, &workspace);
        let fd = child.input(source);
        child.args(["copy", "--fd", &fd.to_string(), "--max-edge", &max_edge.to_string()]).args(extra.iter().copied()).limit_address_space(PREPARE_ADDRESS_SPACE);
        self.ask(child, PICTURE_LIMIT).await?;
        let copied = copy_out(&workspace, made, dest, max_bytes).await;
        copied.map(|_| ()).map_err(|error| {
            tracing::warn!(%error, "a picture's copy could not be copied out");
            ImageError::Failed
        })
    }

    /// The sides of the picture at `source`, if it is one the child reads and
    /// within the pixels it may have: what a job asks before it waits.
    pub async fn check(&self, source: &Path) -> Result<(u32, u32), ImageError> {
        let mut child = Converter::new(&self.helper);
        let fd = child.input(source);
        child.args(["size", "--fd", &fd.to_string()]).limit_address_space(PREPARE_ADDRESS_SPACE);
        let answer = self.describe(child, SIZE_LIMIT).await?;
        let (width, height) = (answer.width, answer.height);
        if width == 0 || height == 0 {
            return Err(ImageError::Unreadable);
        }
        if u64::from(width) * u64::from(height) > self.max_pixels {
            return Err(ImageError::TooLarge);
        }
        Ok((width, height))
    }

    /// Run a child of the picture and read what it says: a line of JSON, or on
    /// failure the code on the last line of its stderr.
    async fn ask(&self, mut child: Converter, limit: Duration) -> Result<Vec<u8>, ImageError> {
        child.limit_stdout(ANSWER_MAX);
        let output = child.run(limit).await.map_err(|error| {
            tracing::warn!(%error, "the picture child could not run");
            ImageError::Failed
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let said = stderr.lines().rev().find(|line| !line.trim().is_empty()).map(str::trim);
            return Err(match said {
                Some("unreadable") => ImageError::Unreadable,
                Some("too_large") => ImageError::TooLarge,
                other => {
                    tracing::warn!(status = %output.status, said = other.unwrap_or_default().chars().take(200).collect::<String>(), "the picture child failed");
                    ImageError::Failed
                }
            });
        }
        Ok(output.stdout)
    }

    /// What a child that reads a picture says of it: its sides, and whether it has an alpha.
    async fn describe(&self, child: Converter, limit: Duration) -> Result<Prepared, ImageError> {
        serde_json::from_slice(&self.ask(child, limit).await?).map_err(|_| ImageError::Failed)
    }

    async fn prepare(&self, workspace: &Arc<Workspace>, source: &Path) -> Result<Prepared, ImageError> {
        let mut child = Converter::in_workspace(&self.helper, workspace);
        let fd = child.input(source);
        child
            .args(["prepare", "--fd", &fd.to_string(), "--max-pixels", &self.max_pixels.to_string(), "--out", INPUT, "--alpha", ALPHA])
            .limit_address_space(PREPARE_ADDRESS_SPACE);
        let prepared = self.describe(child, PICTURE_LIMIT).await?;
        if prepared.width == 0 || prepared.height == 0 {
            return Err(ImageError::Unreadable);
        }
        Ok(prepared)
    }

    async fn merge(&self, workspace: &Arc<Workspace>) -> Result<(), ImageError> {
        let mut child = Converter::in_workspace(&self.helper, workspace);
        child.args(["merge", "--image", OUTPUT, "--alpha", ALPHA, "--out", FINAL]).limit_address_space(MERGE_ADDRESS_SPACE);
        self.ask(child, PICTURE_LIMIT).await.map(|_| ())
    }

    /// One run of the model on `input.png` into `output.png`, with tiles of
    /// `tile` pixels. Killed and waited for when the job is cancelled.
    async fn attempt(&self, workspace: &Arc<Workspace>, spec: &ImageUpscaleModelSpec, tile: u32, report: &Report<'_>, cancel: &CancellationToken) -> Result<(), Attempt> {
        let mut command = Converter::in_workspace(&self.binary, workspace);
        // The one converter that keeps the container's `/dev`, and the groups that open the GPU.
        command.with_gpu();
        command
            .args(["-v", "-i", INPUT, "-o", OUTPUT, "-s", &spec.scale.to_string()])
            .arg("-m")
            .arg(&self.model_dir)
            .args(["-n", spec.native_model_name, "-t", &tile.to_string()])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let start_failed = |error: std::io::Error| Attempt::Failed(format!("realesrgan-ncnn-vulkan could not start: {error}"));
        let (command, _workspace) = command.into_command().map_err(start_failed)?;
        // Its own process group, killed when the attempt ends or is cancelled.
        let mut child = GroupedChild::spawn(tokio::process::Command::from(command)).map_err(start_failed)?;
        let stdout = child.take_stdout().ok_or_else(|| Attempt::Failed("no stdout".to_string()))?;
        let stderr = child.take_stderr();
        // A percent a line, which is a lot of lines: the job's record is written
        // when the whole percent changes. Which of its two streams the program
        // prints them to is not relied on; the last other line is what it says
        // when it fails.
        let last = AtomicU32::new(u32::MAX);
        let said = parking_lot::Mutex::new(String::new());
        let note = |line: &str| {
            if let Some(percent) = parse_progress_percent(line) {
                let whole = percent.clamp(0.0, 100.0) as u32;
                if last.swap(whole, Ordering::Relaxed) != whole {
                    report(PREPARED_AT + f64::from(whole) / 100.0 * (MODEL_DONE_AT - PREPARED_AT), "upscaling");
                }
            } else if !line.trim().is_empty() {
                *said.lock() = line.trim().chars().take(200).collect();
            }
        };
        let lines = async {
            let errors = async {
                if let Some(stderr) = stderr {
                    for_each_line(stderr, 4096, &note).await;
                }
            };
            tokio::join!(for_each_line(stdout, 4096, &note), errors)
        };
        let status = tokio::select! {
            (_, status) = async { tokio::join!(lines, child.wait()) } => status.map_err(|error| Attempt::Failed(format!("realesrgan could not be waited for: {error}")))?,
            _ = cancel.cancelled() => {
                child.kill().await;
                return Err(Attempt::Cancelled);
            }
            _ = tokio::time::sleep(ATTEMPT_LIMIT) => {
                child.kill().await;
                return Err(Attempt::Failed(format!("realesrgan ran longer than {}s", ATTEMPT_LIMIT.as_secs())));
            }
        };
        if status.success() {
            return Ok(());
        }
        let said = said.lock().clone();
        Err(Attempt::Failed(format!("realesrgan exited with {status}: {said}")))
    }

    /// The picture at `source`, enlarged by `spec`, written to the new file
    /// `dest` (at most `max_bytes`); the program and the child are the ones
    /// the file names. `report` says how far it is, from 0 to 1.
    pub async fn make(&self, source: &Path, spec: &ImageUpscaleModelSpec, dest: &Path, max_bytes: u64, report: &Report<'_>, cancel: &CancellationToken) -> Result<(), Failure> {
        let workspace = Workspace::new().map_err(|error| {
            tracing::error!(%error, "a workspace for the upscale could not be made");
            Failure::Code("internal")
        })?;
        report(0.02, "reading");
        let prepared = tokio::select! {
            prepared = self.prepare(&workspace, source) => prepared.map_err(|error| match error {
                ImageError::Unreadable => Failure::Code("unreadable_image"),
                ImageError::TooLarge => Failure::Code("image_too_large"),
                ImageError::Failed => Failure::Code("conversion_failed"),
            })?,
            _ = cancel.cancelled() => return Err(Failure::Cancelled),
        };
        report(PREPARED_AT, "upscaling");
        let mut failed = None;
        for (index, tile) in self.tile_sizes.iter().copied().enumerate() {
            match self.attempt(&workspace, spec, tile, report, cancel).await {
                Ok(()) => {
                    failed = None;
                    break;
                }
                Err(Attempt::Cancelled) => return Err(Failure::Cancelled),
                Err(Attempt::Failed(said)) => {
                    let said: String = said.chars().take(200).collect();
                    tracing::warn!(tile, error = %said, "an attempt of the upscaler failed");
                    let retry = retry_with_smaller_tile(&said) && index + 1 < self.tile_sizes.len();
                    failed = Some(said);
                    if !retry {
                        break;
                    }
                    report(PREPARED_AT, "retrying with smaller tiles");
                }
            }
        }
        if failed.is_some() {
            return Err(Failure::Code("engine_failed"));
        }
        let made = if prepared.alpha {
            report(MODEL_DONE_AT, "finishing");
            tokio::select! {
                merged = self.merge(&workspace) => merged.map_err(|_| Failure::Code("conversion_failed"))?,
                _ = cancel.cancelled() => return Err(Failure::Cancelled),
            }
            FINAL
        } else {
            OUTPUT
        };
        // What the program (and the child) made is looked at before it is kept:
        // a PNG, no smaller than the picture and no more than 4 times a side.
        let sides = png_sides(&workspace, made).ok_or(Failure::Code("engine_failed"))?;
        if sides.0 < prepared.width || sides.1 < prepared.height || u64::from(sides.0) > u64::from(prepared.width) * 4 || u64::from(sides.1) > u64::from(prepared.height) * 4 {
            tracing::warn!(?sides, ?prepared, "the upscaler's picture is not the size of what was asked");
            return Err(Failure::Code("engine_failed"));
        }
        if cancel.is_cancelled() {
            return Err(Failure::Cancelled);
        }
        report(0.98, "saving");
        let copied = copy_out(&workspace, made, dest, max_bytes).await;
        match copied {
            Ok(_) => Ok(()),
            Err(error) => {
                if error.kind() == std::io::ErrorKind::InvalidData && error.to_string().contains("past the") {
                    Err(Failure::Code("file_too_large"))
                } else {
                    tracing::warn!(%error, "the upscaler's picture could not be copied out");
                    Err(Failure::Code("engine_failed"))
                }
            }
        }
    }
}

/// How far a job is, 0 to 1, and the stage it is in.
pub type Report<'a> = dyn Fn(f64, &str) + Send + Sync + 'a;

/// Where the work stands when the picture is prepared, and when the model is
/// done: the model's own percent fills the part between.
const PREPARED_AT: f64 = 0.15;
const MODEL_DONE_AT: f64 = 0.93;

enum Attempt {
    Cancelled,
    Failed(String),
}

/// The percent realesrgan prints a line at a time (`12.50%`).
fn parse_progress_percent(line: &str) -> Option<f32> {
    line.trim().strip_suffix('%')?.trim().parse::<f32>().ok()
}

/// Whether what the attempt said is a want of memory, for which a smaller tile
/// is tried (a calling app's own upscale reads it the same way).
fn retry_with_smaller_tile(error: &str) -> bool {
    let lowered = error.to_ascii_lowercase();
    ["out of memory", "cannot allocate", "memory", "vk", "tile"].iter().any(|word| lowered.contains(word))
}

/// Copy `made` out of the workspace into a new file `dest` (at most `max_bytes`), on a
/// blocking thread: an upscaled picture can be hundreds of MB, and the async workers are
/// not held while it is written (issue-audit-fixes-2026-11-24.md). On a failure `dest` is removed.
async fn copy_out(workspace: &Arc<Workspace>, made: &str, dest: &Path, max_bytes: u64) -> std::io::Result<u64> {
    let (workspace, made, dest) = (Arc::clone(workspace), made.to_string(), dest.to_path_buf());
    tokio::task::spawn_blocking(move || {
        let copied = ai_router_core::converter::create_output(&dest).and_then(|mut file| workspace.copy_out(&made, &mut file, max_bytes));
        if copied.is_err() {
            let _ = std::fs::remove_file(&dest);
        }
        copied
    })
    .await
    .unwrap_or_else(|error| Err(std::io::Error::other(error)))
}

/// The sides of the PNG `name` in the workspace, from its header (the 8-byte
/// signature, then the `IHDR` chunk): the file is a regular file of the
/// converter's own, opened without following links.
fn png_sides(workspace: &Workspace, name: &str) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = [0u8; 24];
    workspace.open(name).ok()?.read_exact(&mut head).ok()?;
    if &head[..8] != b"\x89PNG\r\n\x1a\n" || &head[12..16] != b"IHDR" {
        return None;
    }
    let side = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    Some((side(16), side(20))).filter(|(width, height)| *width > 0 && *height > 0)
}

#[cfg(test)]
pub(crate) mod tests;
