//! TripoSR's own API (`triposr`, new-backends-2026-11-15.md section 1 (c)):
//! `GET /status`, `POST /generate` (one request held open until the mesh is
//! made), `POST /unload`. A mesh from one picture, for the kind `mesh-gen`; the
//! job of `kind: "mesh"` wraps the held request (`router::mesh_job`).
//!
//! What the engine sends is not believed (new-backends-m1-2026-11-15.md):
//!
//! - The status is read up to a limit; `vram_reserved_mb` is a size only while
//!   `model_on_gpu` is true, and only a sane one.
//! - The mesh is read up to `max_bytes` and no further off the wire (what the
//!   engine's `Content-Length` says is not trusted, only checked against what
//!   came), its `Content-Type` has to be the engine's documented one for the
//!   format asked, and the bytes have to be that format ([`check_mesh`]: a glb
//!   is `glTF`, version 2, with the header's length the file's; an obj is
//!   UTF-8 with no NUL and nothing but the lines of an obj). A file that is
//!   not is removed.
//! - A 507 is the engine's CUDA memory: [`GenerateError::OutOfMemory`], and the
//!   caller says so. Nothing is retried at a lower resolution (the mesh would
//!   not be what was asked).
//!
//! The values below are the engine's documented bounds, which it does not answer
//! (`GET /v1/engines` is made from them, `MeshEngines`).

use super::own_api::EngineState;
use crate::http::RowServer;
use serde::Deserialize;
use std::io::{BufRead, Read};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// The formats the engine makes.
pub const FORMATS: [&str; 2] = ["glb", "obj"];
/// The finest marching-cubes grid it takes, and the coarsest, and its default.
pub const MC_RESOLUTION_MIN: u32 = 32;
pub const MC_RESOLUTION_MAX: u32 = 320;
pub const MC_RESOLUTION_DEFAULT: u32 = 256;
/// The share of the picture the foreground takes when the background is
/// removed: the bounds and the default.
pub const FOREGROUND_RATIO_MIN: f64 = 0.5;
pub const FOREGROUND_RATIO_MAX: f64 = 1.0;
pub const FOREGROUND_RATIO_DEFAULT: f64 = 0.85;

/// The most of a mesh read: 256 MiB (the router's `[files] max_file_mb` can lower it).
pub const MESH_MAX_BYTES: u64 = 256 * 1024 * 1024;
/// The most of the picture sent: the router makes it a JPEG of at most 2,048 on
/// its long side, which is a few MiB.
pub const IMAGE_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// How long the held request may take, the inference and the mesh's transfer
/// together (the engine has no queue and no clock of its own).
pub const GENERATE_TIMEOUT: Duration = Duration::from_secs(330);

const STATUS_MAX_BYTES: usize = crate::http::AI_STATUS_MAX_BYTES;
const MESSAGE_MAX_CHARS: usize = 200;
/// What the model's memory can be: a status that says more is not believed.
const VRAM_MAX_MB: f64 = 1024.0 * 1024.0;
/// The most lines an obj may have, and the longest line.
pub const OBJ_LINES_MAX: u64 = 24_000_000;
pub const OBJ_LINE_MAX_BYTES: usize = 64 * 1024;

/// What the mesh is made as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshFormat {
    Glb,
    Obj,
}

impl MeshFormat {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "glb" => Some(MeshFormat::Glb),
            "obj" => Some(MeshFormat::Obj),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            MeshFormat::Glb => "glb",
            MeshFormat::Obj => "obj",
        }
    }

    /// The content type the router keeps the file under (`model/obj` is its own:
    /// the engine says `text/plain`).
    pub fn mime(self) -> &'static str {
        match self {
            MeshFormat::Glb => "model/gltf-binary",
            MeshFormat::Obj => "model/obj",
        }
    }

    /// The name the router keeps the file under.
    pub fn file_name(self) -> &'static str {
        match self {
            MeshFormat::Glb => "mesh.glb",
            MeshFormat::Obj => "mesh.obj",
        }
    }

    /// Whether `content_type` is what the engine documents for this format
    /// (`model/gltf-binary`; `text/plain`, with or without a charset).
    fn is_said_by_the_engine(self, content_type: &str) -> bool {
        let media = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        match self {
            MeshFormat::Glb => media == "model/gltf-binary",
            MeshFormat::Obj => media == "text/plain" || media == "model/obj",
        }
    }
}

/// What `POST /generate` is asked, as the router checked it.
#[derive(Debug, Clone)]
pub struct MeshRequest<'a> {
    /// The picture: a PNG or a JPEG the router's child made.
    pub image: &'a Path,
    pub format: MeshFormat,
    pub mc_resolution: u32,
    pub remove_background: bool,
    pub foreground_ratio: f64,
}

/// Why a mesh was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerateError {
    /// 507: the engine ran out of CUDA memory (and let its model go).
    OutOfMemory,
    /// Anything else; the text goes to the log with the row, not to a caller.
    Failed(String),
}

impl std::fmt::Display for GenerateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GenerateError::OutOfMemory => f.write_str("the engine is out of memory"),
            GenerateError::Failed(text) => f.write_str(text),
        }
    }
}

fn failed(text: impl Into<String>) -> GenerateError {
    GenerateError::Failed(text.into())
}

fn send_error(error: reqwest::Error) -> String {
    // reqwest's text names the URL: the message goes to the logs and may reach a user (SR-51).
    let error = error.without_url();
    format!("the AI service did not answer: {error}")
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[derive(Deserialize)]
struct Status {
    model_on_gpu: bool,
    #[serde(default)]
    vram_reserved_mb: Option<f64>,
}

/// TripoSR at a row's URL.
#[derive(Debug, Clone)]
pub struct Triposr {
    server: RowServer,
}

impl Triposr {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: RowServer::x_api_key(client, base_url, api_key) }
    }

    pub fn base_url(&self) -> &str {
        self.server.base_url()
    }

    /// `GET /status`: whether the model is on the device (`loaded`) and what it
    /// takes there (`vram_reserved_mb`, in MiB, a guess from the name that a
    /// real engine has to confirm). It loads nothing.
    pub async fn state(&self, timeout: Duration) -> Result<EngineState, String> {
        let response = self.server.request(reqwest::Method::GET, "status").timeout(timeout).send().await.map_err(send_error)?;
        let status = Self::read_status(response).await?;
        let reserved = status.vram_reserved_mb.filter(|mb| mb.is_finite() && *mb > 0.0 && *mb <= VRAM_MAX_MB);
        Ok(EngineState { busy: None, loaded: Some(status.model_on_gpu), vram_bytes: reserved.filter(|_| status.model_on_gpu).map(|mb| (mb * 1024.0 * 1024.0) as u64) })
    }

    async fn read_status(response: reqwest::Response) -> Result<Status, String> {
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status().as_u16()));
        }
        crate::http::read_json_as_capped(response, STATUS_MAX_BYTES).await.map_err(|error| format!("unexpected reply: {error}"))
    }

    /// `POST /unload` (no `full`: the model goes to RAM, where a reload is
    /// quick). The answer comes when an inference in flight is over, which is
    /// why the caller gives a long `timeout`. An answer that says the model is
    /// still on the device is a failure.
    pub async fn unload(&self, timeout: Duration) -> Result<(), String> {
        let response = self.server.request(reqwest::Method::POST, "unload").timeout(timeout).send().await.map_err(send_error)?;
        let status = Self::read_status(response).await?;
        if status.model_on_gpu {
            return Err("the engine says its model is still on the device".to_string());
        }
        Ok(())
    }

    /// `POST /generate`: the mesh of `request`, written to the new file `dest`
    /// (removed on any failure), and its size. The one request is held until
    /// the engine is done, and **is not given up on** by the caller's cancel:
    /// the engine goes on with an inference whose connection is cut, so the
    /// caller waits for this to return (or for `timeout`) before it lets go of
    /// the engine's turn. `on_stage` is told `uploading`, `generating` (the
    /// request is sent and waited for) and `receiving` (the engine has answered).
    pub async fn generate(&self, request: &MeshRequest<'_>, dest: &Path, max_bytes: u64, timeout: Duration, on_stage: impl Fn(&'static str)) -> Result<u64, GenerateError> {
        let made = self.generate_into(request, dest, max_bytes, timeout, on_stage).await;
        if made.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        made
    }

    async fn generate_into(&self, request: &MeshRequest<'_>, dest: &Path, max_bytes: u64, timeout: Duration, on_stage: impl Fn(&'static str)) -> Result<u64, GenerateError> {
        if !(MC_RESOLUTION_MIN..=MC_RESOLUTION_MAX).contains(&request.mc_resolution) || !(FOREGROUND_RATIO_MIN..=FOREGROUND_RATIO_MAX).contains(&request.foreground_ratio) {
            return Err(failed("the request is outside what the engine takes"));
        }
        on_stage("uploading");
        let picture = read_picture(request.image).await.map_err(failed)?;
        let form = reqwest::multipart::Form::new()
            .part("image", reqwest::multipart::Part::bytes(picture.bytes).file_name("image").mime_str(picture.mime).map_err(|error| failed(error.to_string()))?)
            .text("format", request.format.as_str())
            .text("mc_resolution", request.mc_resolution.to_string())
            .text("remove_background", request.remove_background.to_string())
            .text("foreground_ratio", request.foreground_ratio.to_string());
        on_stage("generating");
        let mut response = self.server.request(reqwest::Method::POST, "generate").multipart(form).timeout(timeout).send().await.map_err(|error| failed(send_error(error)))?;
        on_stage("receiving");
        let status = response.status();
        if status.as_u16() == 507 {
            return Err(GenerateError::OutOfMemory);
        }
        if !status.is_success() {
            let body = crate::http::read_error_body(response).await;
            return Err(failed(format!("HTTP {}: {}", status.as_u16(), clip(body.trim(), MESSAGE_MAX_CHARS))));
        }
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
        if !request.format.is_said_by_the_engine(&content_type) {
            return Err(failed("the mesh is not the content type the engine documents"));
        }
        let declared = response.content_length();
        if declared.is_some_and(|length| length > max_bytes) {
            return Err(failed("the mesh is larger than its limit"));
        }
        let mut file = create_new(dest).await.map_err(|error| failed(format!("failed to write the mesh: {error}")))?;
        let mut written = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|error| failed(send_error(error)))? {
            written += chunk.len() as u64;
            if written > max_bytes {
                return Err(failed("the mesh is larger than its limit"));
            }
            file.write_all(&chunk).await.map_err(|error| failed(format!("failed to write the mesh: {error}")))?;
        }
        file.flush().await.map_err(|error| failed(format!("failed to write the mesh: {error}")))?;
        drop(file);
        if declared.is_some_and(|length| length != written) {
            return Err(failed("the mesh is not the size the engine said"));
        }
        let (path, format) = (dest.to_path_buf(), request.format);
        tokio::task::spawn_blocking(move || check_mesh(&path, format, written)).await.map_err(|error| failed(error.to_string()))?.map_err(failed)?;
        Ok(written)
    }
}

struct Picture {
    bytes: Vec<u8>,
    mime: &'static str,
}

/// The picture to send: a PNG or a JPEG (what the router's child writes) of
/// at most [`IMAGE_MAX_BYTES`]; nothing else is sent to the engine.
async fn read_picture(path: &Path) -> Result<Picture, String> {
    use tokio::io::AsyncReadExt;
    let file = tokio::fs::File::open(path).await.map_err(|error| format!("failed to open the picture: {error}"))?;
    let mut bytes = Vec::new();
    file.take(IMAGE_MAX_BYTES + 1).read_to_end(&mut bytes).await.map_err(|error| format!("failed to read the picture: {error}"))?;
    if bytes.len() as u64 > IMAGE_MAX_BYTES {
        return Err("the picture is larger than its limit".to_string());
    }
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else {
        return Err("the picture is not a PNG or a JPEG".to_string());
    };
    Ok(Picture { bytes, mime })
}

async fn create_new(path: &Path) -> std::io::Result<tokio::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    Ok(tokio::fs::File::from_std(options.open(path)?))
}

/// Whether the file at `path` (`total` bytes) is a mesh of `format`.
///
/// - glb: `glTF`, version 2, the header's length is the file's, and the first
///   chunk is the JSON chunk, which fits and is a multiple of 4.
/// - obj: UTF-8, no NUL, at most [`OBJ_LINES_MAX`] lines of at most
///   [`OBJ_LINE_MAX_BYTES`], each a comment, a blank or one of an obj's
///   statements with the operands that statement takes, and at least one
///   vertex and one face.
pub fn check_mesh(path: &Path, format: MeshFormat, total: u64) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|error| format!("failed to read the mesh: {error}"))?;
    match format {
        MeshFormat::Glb => check_glb(file, total),
        MeshFormat::Obj => check_obj(std::io::BufReader::new(file)),
    }
}

fn check_glb(mut file: std::fs::File, total: u64) -> Result<(), String> {
    let mut head = [0u8; 20];
    file.read_exact(&mut head).map_err(|_| "the mesh is not a glb".to_string())?;
    let word = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    if &head[..4] != b"glTF" || word(4) != 2 {
        return Err("the mesh is not a glb of version 2".to_string());
    }
    if u64::from(word(8)) != total {
        return Err("the glb's length is not the file's".to_string());
    }
    let (chunk_length, chunk_type) = (u64::from(word(12)), word(16));
    // `JSON`, little-endian.
    if chunk_type != 0x4E4F_534A || chunk_length % 4 != 0 || 20 + chunk_length > total {
        return Err("the glb has no JSON chunk that fits".to_string());
    }
    Ok(())
}

fn check_obj(mut reader: impl BufRead) -> Result<(), String> {
    let (mut lines, mut vertices, mut faces) = (0u64, 0u64, 0u64);
    let mut line = Vec::new();
    loop {
        line.clear();
        // One byte more than the longest line allowed, so that a line that is longer is seen.
        let read = (&mut reader).take(OBJ_LINE_MAX_BYTES as u64 + 1).read_until(b'\n', &mut line).map_err(|error| format!("failed to read the mesh: {error}"))?;
        if read == 0 {
            break;
        }
        if line.len() > OBJ_LINE_MAX_BYTES && line.last() != Some(&b'\n') {
            return Err("the obj has a line that is too long".to_string());
        }
        lines += 1;
        if lines > OBJ_LINES_MAX {
            return Err("the obj has too many lines".to_string());
        }
        if line.contains(&0) {
            return Err("the obj has a NUL".to_string());
        }
        let text = std::str::from_utf8(&line).map_err(|_| "the obj is not UTF-8".to_string())?.trim();
        match obj_statement(text)? {
            Statement::Vertex => vertices += 1,
            Statement::Face => faces += 1,
            Statement::Other => {}
        }
    }
    if vertices == 0 || faces == 0 {
        return Err("the obj has no vertex or no face".to_string());
    }
    Ok(())
}

enum Statement {
    Vertex,
    Face,
    Other,
}

fn is_number(text: &str) -> bool {
    text.parse::<f64>().is_ok_and(f64::is_finite)
}

/// One index of a face: `7`, `7/1`, `7//2`, `7/1/2`, or a negative one.
fn is_face_index(text: &str) -> bool {
    let mut parts = text.split('/');
    let is_index = |part: &str| part.strip_prefix('-').unwrap_or(part).parse::<u32>().is_ok_and(|number| number != 0);
    let first = parts.next().is_some_and(is_index);
    let (second, third) = (parts.next(), parts.next());
    first && parts.next().is_none() && second.is_none_or(|part| part.is_empty() || is_index(part)) && third.is_none_or(is_index)
}

fn obj_statement(line: &str) -> Result<Statement, String> {
    if line.is_empty() || line.starts_with('#') {
        return Ok(Statement::Other);
    }
    let mut words = line.split_whitespace();
    let keyword = words.next().unwrap_or_default();
    let operands: Vec<&str> = words.collect();
    let shape = |ok: bool| if ok { Ok(()) } else { Err(format!("the obj has a `{}` line that is not one", clip(keyword, 8))) };
    match keyword {
        // x y z, a w or a colour after them.
        "v" => {
            shape((3..=7).contains(&operands.len()) && operands.iter().all(|word| is_number(word)))?;
            Ok(Statement::Vertex)
        }
        "vn" => shape(operands.len() == 3 && operands.iter().all(|word| is_number(word))).map(|()| Statement::Other),
        "vt" => shape((1..=3).contains(&operands.len()) && operands.iter().all(|word| is_number(word))).map(|()| Statement::Other),
        "f" => {
            shape(operands.len() >= 3 && operands.iter().all(|word| is_face_index(word)))?;
            Ok(Statement::Face)
        }
        "l" => shape(operands.len() >= 2 && operands.iter().all(|word| is_face_index(word))).map(|()| Statement::Other),
        "p" => shape(!operands.is_empty() && operands.iter().all(|word| is_face_index(word))).map(|()| Statement::Other),
        // A name, a group, a smoothing group, a material and its library: words, never code.
        "o" | "g" | "s" | "usemtl" | "mtllib" => Ok(Statement::Other),
        _ => Err(format!("the obj has a `{}` line that is not an obj's", clip(keyword, 8))),
    }
}

#[cfg(test)]
mod tests;
