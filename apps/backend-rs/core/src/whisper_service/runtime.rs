//! The whisper runtime the Whisper service runs: whisper-server children,
//! the whisper.cpp CLI, and transcript parsing. It was the index worker's,
//! which ran it inline and lent it to this service (AR-44); the index
//! worker now only calls this service over HTTP.

use super::WORK_KIND;
use crate::backend_runtime;
use crate::process::contained;
use crate::transcription::TRANSCRIPTION_SAMPLE_RATE;
use chrono::Utc;
use regex::Regex;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use uuid::Uuid;

/// Size at which the whisper.cpp run log is rotated.
const WHISPER_LOG_MAX_BYTES: u64 = 10 * 1024 * 1024;

pub(super) async fn persist_whisper_run_log(
    source_path: &Path,
    wav_path: &Path,
    json_prefix: &Path,
    binary: &str,
    backend: &str,
    model: &str,
    threads: usize,
    max_len: usize,
    device: &str,
    status: &ExitStatus,
    stdout: &str,
    stderr: &str,
) {
    let log_dir = crate::data_dir::native_logs().join("whisper-cpp");
    if let Err(error) = fs::create_dir_all(&log_dir).await {
        tracing::warn!(dir = ?log_dir, %error, "failed to create the whisper.cpp log directory");
        return;
    }

    let timestamp = Utc::now();
    // One file, appended to, set aside once it passes WHISPER_LOG_MAX_BYTES
    // (keeping one previous generation). A file per run piled up without
    // bound (PA-141).
    let log_path = log_dir.join("whisper-cpp.log");
    if fs::metadata(&log_path)
        .await
        .is_ok_and(|meta| meta.len() > WHISPER_LOG_MAX_BYTES)
    {
        let _ = fs::rename(&log_path, log_dir.join("whisper-cpp.log.1")).await;
    }
    let mut file = match fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .await
    {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!(path = ?log_path, %error, "failed to open the whisper.cpp log file");
            return;
        }
    };

    let mut body = String::new();
    body.push_str("---\n");
    body.push_str(&format!("timestamp: {}\n", timestamp.to_rfc3339()));
    body.push_str("component: whisper.cpp\n");
    body.push_str(&format!("source_path: {}\n", source_path.display()));
    body.push_str(&format!("wav_path: {}\n", wav_path.display()));
    body.push_str(&format!("json_prefix: {}\n", json_prefix.display()));
    body.push_str(&format!("binary: {}\n", binary));
    body.push_str(&format!("backend: {}\n", backend));
    body.push_str(&format!("model: {}\n", model));
    body.push_str(&format!("threads: {}\n", threads));
    body.push_str(&format!("max_len: {}\n", max_len));
    body.push_str(&format!("device: {}\n", device));
    body.push_str(&format!("status: {}\n\n", status));
    body.push_str("stdout:\n");
    if stdout.trim().is_empty() {
        body.push_str("<empty>\n");
    } else {
        body.push_str(stdout);
        if !stdout.ends_with('\n') {
            body.push('\n');
        }
    }
    body.push_str("\nstderr:\n");
    if stderr.trim().is_empty() {
        body.push_str("<empty>\n");
    } else {
        body.push_str(stderr);
        if !stderr.ends_with('\n') {
            body.push('\n');
        }
    }
    body.push('\n');

    if let Err(error) = file.write_all(body.as_bytes()).await {
        tracing::warn!(path = ?log_path, %error, "failed to write the whisper.cpp log file");
        return;
    }
    let _ = file.flush().await;
    tracing::info!(path = %log_path.display(), "whisper.cpp run log written");
}

pub(super) use crate::whisper_cpp::WhisperCandidate;

#[derive(Debug, Clone)]
pub(crate) struct WhisperRuntime {
    pub(super) enabled: bool,
    pub(super) candidates: Vec<WhisperCandidate>,
    pub(super) model: Option<String>,
    pub(super) threads: usize,
    pub(super) max_len: usize,
    pub(super) beam_size: usize,
    pub(super) no_gpu: bool,
    pub(super) backend_state_dir: Option<PathBuf>,
    /// The client of the whisper-server children this runtime starts on the
    /// loopback (the owner's AI client).
    pub(super) http: reqwest::Client,
}

pub(crate) use crate::transcription::{TranscriptionChunk, TranscriptionResult};

/// Per-request transcription options forwarded to `whisper-server` / `whisper-cli`.
#[derive(Debug, Clone, Default)]
pub(crate) struct WhisperTranscribeOptions<'a> {
    pub language: Option<&'a str>,
    pub prompt: Option<&'a str>,
}

/// Byte range of PCM samples inside a 16 kHz, mono, 16-bit (`pcm_s16le`) RIFF/WAVE file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WavInfo {
    pub data_offset: u64,
    pub data_len: u64,
}

/// Returns `Some(WavInfo)` when `path` is already a 16 kHz, mono, 16-bit PCM WAV
/// so `whisper-server` / `whisper-cli` can read it directly without running `ffmpeg`.
pub(crate) fn inspect_pcm_wav(path: &Path) -> Option<WavInfo> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = std::fs::File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    let mut header = [0u8; 12];
    file.read_exact(&mut header).ok()?;
    if &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return None;
    }

    let mut found_fmt = false;
    let mut pos: u64 = 12;
    for _ in 0..64 {
        if pos.checked_add(8)? > file_len {
            break;
        }
        file.seek(SeekFrom::Start(pos)).ok()?;
        let mut chunk_hdr = [0u8; 8];
        file.read_exact(&mut chunk_hdr).ok()?;
        let chunk_id = &chunk_hdr[0..4];
        let chunk_size = u32::from_le_bytes([chunk_hdr[4], chunk_hdr[5], chunk_hdr[6], chunk_hdr[7]]) as u64;
        let data_pos = pos.checked_add(8)?;
        if data_pos.checked_add(chunk_size)? > file_len {
            return None;
        }
        if chunk_id == b"fmt " {
            if chunk_size < 16 {
                return None;
            }
            let mut fmt = [0u8; 16];
            file.read_exact(&mut fmt).ok()?;
            let audio_format = u16::from_le_bytes([fmt[0], fmt[1]]);
            let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
            let sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            let bits_per_sample = u16::from_le_bytes([fmt[14], fmt[15]]);
            if audio_format != 1 || channels != 1 || sample_rate != TRANSCRIPTION_SAMPLE_RATE || bits_per_sample != 16 {
                return None;
            }
            found_fmt = true;
        } else if chunk_id == b"data" && found_fmt {
            return Some(WavInfo { data_offset: data_pos, data_len: chunk_size });
        }
        // RIFF chunks are word-aligned (padded to an even byte boundary).
        let padded = chunk_size.checked_add(chunk_size & 1)?;
        pos = data_pos.checked_add(padded)?;
    }
    None
}

/// Builds a canonical 44-byte 16 kHz mono 16-bit PCM RIFF/WAVE header for `data_len` bytes of samples.
pub(crate) fn build_pcm_wav_header(data_len: u32) -> [u8; 44] {
    let mut hdr = [0u8; 44];
    hdr[0..4].copy_from_slice(b"RIFF");
    hdr[4..8].copy_from_slice(&(36u32.saturating_add(data_len)).to_le_bytes());
    hdr[8..12].copy_from_slice(b"WAVE");
    hdr[12..16].copy_from_slice(b"fmt ");
    hdr[16..20].copy_from_slice(&16u32.to_le_bytes());
    hdr[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    hdr[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    hdr[24..28].copy_from_slice(&TRANSCRIPTION_SAMPLE_RATE.to_le_bytes());
    hdr[28..32].copy_from_slice(&(TRANSCRIPTION_SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    hdr[32..34].copy_from_slice(&2u16.to_le_bytes()); // block align
    hdr[34..36].copy_from_slice(&16u16.to_le_bytes()); // bits per sample
    hdr[36..40].copy_from_slice(b"data");
    hdr[40..44].copy_from_slice(&data_len.to_le_bytes());
    hdr
}

/// Normalize any input media into the mono 16 kHz wav whisper.cpp expects.
/// The most whisper.cpp's CLI may write to stdout: the transcript, a few
/// hundred KiB for a long talk. Past it the run is killed (SD-63).
const WHISPER_STDOUT_MAX: usize = 64 * 1024 * 1024;

/// How long whisper.cpp may run on `wav` (16 kHz, mono, 16-bit, so 32 KB a
/// second): an hour, and six times the length of the sound. A CPU build is
/// slower than the sound it hears; one that runs past that has stopped.
fn whisper_time_limit(wav: &Path) -> Duration {
    let bytes = std::fs::metadata(wav).map(|meta| meta.len()).unwrap_or(0);
    let seconds = bytes / (TRANSCRIPTION_SAMPLE_RATE as u64 * 2);
    Duration::from_secs(3600 + seconds.saturating_mul(6)).min(Duration::from_secs(24 * 3600))
}

/// whisper.cpp's CLI as the other converters run: as the leader of a process
/// group that is killed with it, past a time limit, with stdout capped and
/// stderr (its banner, the timings, the error) kept by its end
/// (security-review-fixes-2026-10-10.md SD-63). A request or task that goes away
/// takes it with it (PA-104).
async fn run_whisper_cli(command: Command, limit: Duration) -> Result<std::process::Output, String> {
    crate::process::run_capped(command, limit, WHISPER_STDOUT_MAX)
        .await
        .map_err(|error| format!("whisper.cpp {error}"))
}

/// The callers send 16 kHz mono FLAC, cut out of the media on their side:
/// what is left here is decoding it, which takes no media slot.
pub(super) async fn resample_to_transcription_wav(source_path: &Path, wav_path: &Path) -> Result<(), String> {
    // Through the converter launcher, which empties the environment as
    // `contained` does; the WAV is made here and handed over open
    // (security-review-2026-10-06.md SR-38, SR-44).
    let wav = crate::converter::create_output(wav_path)
        .map_err(|error| format!("could not create {}: {error}", wav_path.display()))?;
    let mut ffmpeg = crate::ffmpeg::ffmpeg();
    ffmpeg
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .ffmpeg_input(source_path)
        .arg("-ar")
        .arg(TRANSCRIPTION_SAMPLE_RATE.to_string())
        .args(["-ac", "1", "-c:a", "pcm_s16le"])
        .ffmpeg_output(&wav, &["-f", "wav"]);
    // Killed at the limit, and when the caller goes away.
    let ffmpeg_output = ffmpeg
        .run(Duration::from_secs(3600))
        .await
        .map_err(|error| format!("ffmpeg {error}"))?;

    if !ffmpeg_output.status.success() {
        let stderr = String::from_utf8_lossy(&ffmpeg_output.stderr)
            .trim()
            .to_string();
        return Err(if stderr.is_empty() {
            "ffmpeg did not produce a normalized wav".to_string()
        } else {
            format!("ffmpeg failed: {stderr}")
        });
    }
    Ok(())
}

/// A running whisper-server child holding the model for one batch.
pub(crate) struct WhisperServerSession {
    pub(super) child: tokio::process::Child,
    pub(super) base_url: String,
    pub(super) device_label: String,
    pub(super) client: reqwest::Client,
}

impl WhisperServerSession {
    pub(crate) async fn shutdown(mut self) {
        crate::child_service::kill_and_reap(&mut self.child).await;
    }
}

/// The answer of whisper-server's `/inference`: its JSON, or what it failed
/// with.
async fn read_inference_reply(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    if !status.is_success() {
        let body = crate::http::read_error_body(response).await;
        return Err(format!("whisper-server failed: HTTP {status}: {body}"));
    }
    // Half an hour is the wait; the limit is what stops a server that never
    // ends its answer (SE-62).
    let payload = crate::http::read_json_capped(response, crate::http::AI_RESPONSE_MAX_BYTES)
        .await
        .map_err(|error| format!("whisper-server returned invalid JSON: {error}"))?;
    if let Some(error) = payload.get("error").and_then(Value::as_str) {
        return Err(format!("whisper-server failed: {error}"));
    }
    Ok(payload)
}

impl WhisperRuntime {
    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn model_path(&self) -> Option<String> {
        self.model.clone()
    }

    pub(crate) fn from_env(http: reqwest::Client) -> Self {
        let params = crate::whisper_cpp::WhisperCppParams::from_env();
        Self {
            enabled: params.model.is_some(),
            candidates: params.candidates,
            model: params.model,
            threads: params.threads,
            max_len: params.max_len,
            beam_size: params.beam_size,
            no_gpu: params.no_gpu,
            backend_state_dir: params.backend_state_dir,
            http,
        }
    }

    /// A scratch directory `<prefix>-<uuid>` in the service's own work
    /// directory (`$AI_ROUTER_DATA_DIR/tmp/whisper`, emptied when it starts, not
    /// when another process does, PA-330), gone when dropped.
    fn workspace(&self, prefix: &str) -> crate::scratch::ScratchPath {
        let dir = crate::scratch::work_dir(WORK_KIND)
            .join(format!("{prefix}-{}", Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&dir);
        crate::scratch::ScratchPath::new(dir)
    }

    /// Start a whisper-server next to the first usable candidate binary so
    /// the model is loaded once for a whole batch instead of once per file.
    pub(crate) async fn start_server(&self) -> Option<WhisperServerSession> {
        let model = self.model.clone()?;
        if !Path::new(&model).exists() {
            return None;
        }
        for candidate in &self.candidates {
            let server_bin = Path::new(&candidate.bin).parent()?.join("whisper-server");
            if !server_bin.is_file() {
                continue;
            }
            let port = crate::child_service::pick_free_port()?;
            // A path of this start's own in front of every route: the
            // server takes no key, and anything on this host could load
            // another model or send it requests (SC-16). The version in use
            // has neither a key nor a UNIX socket; the path does what a key
            // would, for whoever cannot read the child's command line.
            let route = format!("/{}", Uuid::new_v4().simple());
            let mut command = contained(Command::new(&server_bin));
            command.args([
                "-m",
                &model,
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--request-path",
                &route,
                "-l",
                "auto",
                "-ml",
                &self.max_len.to_string(),
                "-bs",
                &self.beam_size.to_string(),
                "-t",
                &self.threads.to_string(),
            ]);
            if self.no_gpu {
                command.arg("-ng");
            }
            if let Some(state_dir) = self.backend_state_dir.as_ref() {
                command.env("GGML_BACKEND_STATE_DIR", state_dir);
            }
            command
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            let mut child = match command.spawn() {
                Ok(child) => child,
                Err(error) => {
                    tracing::warn!(
                        candidate = %candidate.display_label(),
                        %error,
                        "whisper-server failed to start; trying the next backend"
                    );
                    continue;
                }
            };
            let client = self.http.clone();
            let base_url = format!("http://127.0.0.1:{port}{route}");
            // The page under the start's own path: only this server answers
            // it with a 200 (SC-16).
            let wait = crate::child_service::ReadyWait { program: "whisper-server", candidate: &candidate.display_label(), attempts: 240, poll: Duration::from_millis(500), deadline: std::time::Instant::now() + Duration::from_secs(120), cancelled: None };
            let ready = crate::child_service::wait_until_ready(&mut child, &client, &format!("{base_url}/"), port, &wait).await;
            if ready {
                // The port, not the URL: its path is the key.
                tracing::info!(
                    port,
                    candidate = %candidate.display_label(),
                    "whisper-server ready"
                );
                return Some(WhisperServerSession {
                    child,
                    base_url,
                    device_label: candidate.display_label(),
                    client,
                });
            }
            crate::child_service::kill_and_reap(&mut child).await;
        }
        None
    }

    fn build_inference_form(
        &self,
        part: reqwest::multipart::Part,
        options: &WhisperTranscribeOptions<'_>,
    ) -> reqwest::multipart::Form {
        let mut form = reqwest::multipart::Form::new()
            .part("file", part)
            .text("response_format", "verbose_json")
            .text("temperature", "0.0")
            .text("beam_size", self.beam_size.to_string())
            .text("best_of", self.beam_size.to_string());
        if let Some(language) = options.language.map(str::trim).filter(|s| !s.is_empty()) {
            form = form.text("language", language.to_string());
        }
        if let Some(prompt) = options.prompt.map(str::trim).filter(|s| !s.is_empty()) {
            form = form.text("prompt", prompt.to_string());
        }
        form
    }

    fn parse_server_payload(
        &self,
        session: &WhisperServerSession,
        payload: Value,
        model: String,
    ) -> TranscriptionResult {
        let chunks = extract_transcription_chunks(&payload);
        let language = payload
            .get("language")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let text = extract_transcription_text(&payload, &chunks, &language);
        TranscriptionResult {
            text,
            language,
            provider: "whisper.cpp".to_string(),
            model,
            device: session.device_label.clone(),
            chunks,
            warnings: Vec::new(),
        }
    }

    pub(crate) async fn transcribe_via_server(
        &self,
        session: &WhisperServerSession,
        source_path: &Path,
        options: &WhisperTranscribeOptions<'_>,
    ) -> Result<TranscriptionResult, String> {
        let model = self
            .model
            .clone()
            .ok_or_else(|| "whisper.cpp model is not configured".to_string())?;
        // Skip ffmpeg when the caller already sent 16 kHz mono 16-bit PCM WAV.
        let mut _workspace: Option<crate::scratch::ScratchPath> = None;
        let wav_path = if inspect_pcm_wav(source_path).is_some() {
            source_path.to_path_buf()
        } else {
            let workspace = self.workspace("ai-router-whisper-srv");
            let resampled = workspace.path().join("input.wav");
            resample_to_transcription_wav(source_path, &resampled).await?;
            _workspace = Some(workspace);
            resampled
        };
        // Stream the WAV from disk instead of holding it in memory: a two-hour
        // recording is ~230 MB at 16 kHz mono. The workspace stays alive until
        // the response has been read (efficiency-fixes-2026-09-19.md 段 5).
        let wav_file = fs::File::open(&wav_path)
            .await
            .map_err(|error| format!("failed to open normalized wav: {error}"))?;
        let wav_len = wav_file
            .metadata()
            .await
            .map(|meta| meta.len())
            .map_err(|error| format!("failed to stat normalized wav: {error}"))?;
        let wav_stream = tokio_util::io::ReaderStream::new(wav_file);

        let part = reqwest::multipart::Part::stream_with_length(
            reqwest::Body::wrap_stream(wav_stream),
            wav_len,
        )
        .file_name("input.wav")
        .mime_str("audio/wav")
        .map_err(|error| error.to_string())?;
        let form = self.build_inference_form(part, options);
        let response = session
            .client
            .post(format!("{}/inference", session.base_url))
            .multipart(form)
            .timeout(Duration::from_secs(1800))
            .send()
            .await
            .map_err(|error| format!("whisper-server request failed: {error}"))?;
        let payload = read_inference_reply(response).await?;
        Ok(self.parse_server_payload(session, payload, model))
    }

    pub(crate) async fn transcribe_wav_bytes_via_server(
        &self,
        session: &WhisperServerSession,
        wav_bytes: Vec<u8>,
        options: &WhisperTranscribeOptions<'_>,
    ) -> Result<TranscriptionResult, String> {
        let model = self
            .model
            .clone()
            .ok_or_else(|| "whisper.cpp model is not configured".to_string())?;
        let part = reqwest::multipart::Part::bytes(wav_bytes)
            .file_name("input.wav")
            .mime_str("audio/wav")
            .map_err(|error| error.to_string())?;
        let form = self.build_inference_form(part, options);
        let response = session
            .client
            .post(format!("{}/inference", session.base_url))
            .multipart(form)
            .timeout(Duration::from_secs(1800))
            .send()
            .await
            .map_err(|error| format!("whisper-server request failed: {error}"))?;
        let payload = read_inference_reply(response).await?;
        Ok(self.parse_server_payload(session, payload, model))
    }

    /// Device the given run actually used. The process output is the most
    /// reliable signal (ggml prints which backend devices it initialized);
    /// the state dir works when the binaries were built with the backend
    /// state patch. A GPU bundle whose run shows no GPU marker fell back to
    /// CPU inside ggml.
    pub(super) fn runtime_device(&self, run_output: &str) -> String {
        if self.no_gpu {
            return "cpu".to_string();
        }

        if let Some(label) = backend_runtime::backend_label_from_process_output(run_output) {
            return label;
        }

        if let Some(state_dir) = self.backend_state_dir.as_ref() {
            if let Some(label) = backend_runtime::selected_backend_label_from_state_dir(state_dir) {
                return label;
            }
        }

        "cpu".to_string()
    }

    pub(crate) async fn transcribe_media_file(
        &self,
        source_path: &Path,
        _filename: &str,
        _media_kind: &str,
        options: &WhisperTranscribeOptions<'_>,
    ) -> Result<TranscriptionResult, String> {
        if !self.enabled {
            return Err("whisper.cpp model is not configured".to_string());
        }

        let model = self
            .model
            .clone()
            .ok_or_else(|| "whisper.cpp model is not configured".to_string())?;
        if !Path::new(&model).exists() {
            return Err(format!("whisper.cpp model not found: {model}"));
        }

        let workspace = self.workspace("ai-router-whisper");
        let json_prefix = workspace.path().join("transcript");
        let wav_path = if inspect_pcm_wav(source_path).is_some() {
            source_path.to_path_buf()
        } else {
            let resampled = workspace.path().join("input.wav");
            resample_to_transcription_wav(source_path, &resampled).await?;
            resampled
        };

        let lang = options
            .language
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("auto");
        let mut whisper_args = vec![
            "-m".to_string(),
            model.clone(),
            "-f".to_string(),
            wav_path.to_string_lossy().to_string(),
            "-l".to_string(),
            lang.to_string(),
            "-ojf".to_string(),
            "-of".to_string(),
            json_prefix.to_string_lossy().to_string(),
            "-ml".to_string(),
            self.max_len.to_string(),
            "-bs".to_string(),
            self.beam_size.to_string(),
            "-t".to_string(),
            self.threads.to_string(),
        ];
        if let Some(prompt) = options.prompt.map(str::trim).filter(|s| !s.is_empty()) {
            whisper_args.push("--prompt".to_string());
            whisper_args.push(prompt.to_string());
        }

        // Try each candidate binary in fallback order
        // (CUDA/HIP -> Vulkan -> CPU); a broken GPU stack must not make
        // transcription fail while a CPU build is available.
        let mut errors: Vec<String> = Vec::new();
        let mut succeeded: Option<(WhisperCandidate, String)> = None;
        for candidate in &self.candidates {
            let mut command = contained(Command::new(&candidate.bin));
            command.args(&whisper_args);
            if let Some(state_dir) = self.backend_state_dir.as_ref() {
                command.env("GGML_BACKEND_STATE_DIR", state_dir);
            }
            if self.no_gpu {
                command.arg("-ng");
            }
            let completed = match run_whisper_cli(command, whisper_time_limit(&wav_path)).await {
                Ok(completed) => completed,
                Err(error) => {
                    tracing::warn!(
                        candidate = %candidate.display_label(),
                        %error,
                        "whisper.cpp failed to start; trying the next backend"
                    );
                    errors.push(format!("{}: {error}", candidate.display_label()));
                    continue;
                }
            };
            let stdout_text = String::from_utf8_lossy(&completed.stdout).to_string();
            let stderr_text = String::from_utf8_lossy(&completed.stderr).to_string();
            let run_output = format!("{stdout_text}\n{stderr_text}");
            let backend_label = self.runtime_device(&run_output);
            persist_whisper_run_log(
                source_path,
                &wav_path,
                &json_prefix,
                &candidate.display_label(),
                &backend_label,
                &model,
                self.threads,
                self.max_len,
                &backend_label,
                &completed.status,
                &stdout_text,
                &stderr_text,
            )
            .await;

            if completed.status.success() {
                succeeded = Some((candidate.clone(), run_output));
                break;
            }

            let stderr = stderr_text.trim().to_string();
            let stdout = stdout_text.trim().to_string();
            let detail = if !stderr.is_empty() {
                stderr
            } else if !stdout.is_empty() {
                stdout
            } else {
                format!("whisper.cpp exited with {}", completed.status)
            };
            tracing::warn!(
                candidate = %candidate.display_label(),
                detail = %detail.chars().take(300).collect::<String>(),
                "whisper.cpp failed; trying the next backend"
            );
            errors.push(format!("{}: {detail}", candidate.display_label()));
        }

        let Some((_used_candidate, run_output)) = succeeded else {
            return Err(if errors.is_empty() {
                "whisper.cpp did not run".to_string()
            } else {
                format!(
                    "whisper.cpp failed on every backend: {}",
                    errors.join(" | ")
                )
            });
        };

        let json_path = json_prefix.with_extension("json");
        let raw = fs::read_to_string(&json_path)
            .await
            .map_err(|error| format!("whisper.cpp JSON output missing: {error}"))?;
        let payload: Value = serde_json::from_str(&raw)
            .map_err(|error| format!("failed to parse whisper.cpp JSON: {error}"))?;
        let chunks = extract_transcription_chunks(&payload);
        let language = payload
            .get("language")
            .and_then(Value::as_str)
            .or_else(|| {
                payload
                    .get("result")
                    .and_then(Value::as_object)
                    .and_then(|result| result.get("language"))
                    .and_then(Value::as_str)
            })
            .unwrap_or("")
            .trim()
            .to_string();
        let text = extract_transcription_text(&payload, &chunks, &language);

        drop(workspace);
        Ok(TranscriptionResult {
            text,
            language,
            provider: "whisper.cpp".to_string(),
            model,
            device: self.runtime_device(&run_output),
            chunks,
            warnings: Vec::new(),
        })
    }
}

pub(super) fn parse_timestamp_string(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = trimmed.parse::<f64>() {
        return Some(parsed);
    }

    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^(?:(\d+):)?(\d+):(\d+)(?:[.,](\d+))?$").expect("valid timestamp regex")
    });
    let caps = re.captures(trimmed)?;
    let hours = caps
        .get(1)
        .and_then(|m| m.as_str().parse::<u64>().ok())
        .unwrap_or(0);
    let minutes = caps.get(2)?.as_str().parse::<u64>().ok()?;
    let seconds = caps.get(3)?.as_str().parse::<u64>().ok()?;
    let fraction = caps.get(4).map(|m| m.as_str()).unwrap_or("");
    let frac = if fraction.is_empty() {
        0.0
    } else {
        format!("0.{fraction}").parse::<f64>().ok()?
    };
    Some((hours * 3600 + minutes * 60 + seconds) as f64 + frac)
}

pub(super) fn parse_timestamp_value(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => parse_timestamp_string(text),
        _ => None,
    }
}

pub(super) fn parse_offset_value(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64().map(|value| value / 1000.0),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return None;
            }
            if let Ok(parsed) = trimmed.parse::<f64>() {
                return Some(if parsed > 1000.0 {
                    parsed / 1000.0
                } else {
                    parsed
                });
            }
            parse_timestamp_string(trimmed)
        }
        _ => None,
    }
}

pub(super) fn extract_transcription_chunks(payload: &Value) -> Vec<TranscriptionChunk> {
    let entries = payload
        .get("transcription")
        .and_then(Value::as_array)
        .or_else(|| payload.get("segments").and_then(Value::as_array))
        .or_else(|| payload.get("chunks").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default();

    let mut chunks = Vec::new();
    for entry in entries {
        let Some(entry_obj) = entry.as_object() else {
            continue;
        };
        let text = entry_obj
            .get("text")
            .or_else(|| entry_obj.get("word"))
            .or_else(|| entry_obj.get("token"))
            .or_else(|| entry_obj.get("segment"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if text.is_empty() {
            continue;
        }
        let mut start = None;
        let mut end = None;
        if let Some(timestamps) = entry_obj.get("timestamps").and_then(Value::as_object) {
            start = timestamps
                .get("from")
                .or_else(|| timestamps.get("start"))
                .and_then(parse_timestamp_value);
            end = timestamps
                .get("to")
                .or_else(|| timestamps.get("end"))
                .and_then(parse_timestamp_value);
        }
        if start.is_none() || end.is_none() {
            if let Some(offsets) = entry_obj.get("offsets").and_then(Value::as_object) {
                if start.is_none() {
                    start = offsets
                        .get("from")
                        .or_else(|| offsets.get("start"))
                        .and_then(parse_offset_value);
                }
                if end.is_none() {
                    end = offsets
                        .get("to")
                        .or_else(|| offsets.get("end"))
                        .and_then(parse_offset_value);
                }
            }
        }
        // HF-style "timestamp" arrays and top-level "start"/"end" (e.g.
        // whisper-server verbose_json segments) are in seconds, not
        // milliseconds — parse_offset_value would divide them by 1000.
        if start.is_none() || end.is_none() {
            if let Some(timestamp) = entry_obj.get("timestamp").and_then(Value::as_array) {
                if timestamp.len() >= 2 {
                    if start.is_none() {
                        start = timestamp.first().and_then(parse_timestamp_value);
                    }
                    if end.is_none() {
                        end = timestamp.get(1).and_then(parse_timestamp_value);
                    }
                }
            }
        }
        if start.is_none() || end.is_none() {
            if start.is_none() {
                start = entry_obj.get("start").and_then(parse_timestamp_value);
            }
            if end.is_none() {
                end = entry_obj.get("end").and_then(parse_timestamp_value);
            }
        }
        let Some(mut start) = start else {
            continue;
        };
        let Some(mut end) = end else {
            continue;
        };
        if end < start {
            std::mem::swap(&mut start, &mut end);
        }
        let avg_logprob = entry_obj.get("avg_logprob").and_then(Value::as_f64);
        let no_speech_prob = entry_obj.get("no_speech_prob").and_then(Value::as_f64);
        chunks.push(TranscriptionChunk {
            text,
            start,
            end,
            avg_logprob,
            no_speech_prob,
        });
    }
    chunks
}

/// True when a decode collapsed into a repetition loop (e.g. whisper-server
/// hallucinating the same phrase for every window of a song): many chunks
/// but almost no distinct texts. Choruses legitimately repeat lines, so the
/// threshold is deliberately low.
pub(crate) fn transcription_looks_degenerate(result: &TranscriptionResult) -> bool {
    let texts: Vec<&str> = result
        .chunks
        .iter()
        .map(|chunk| chunk.text.trim())
        .filter(|text| !text.is_empty())
        .collect();
    if texts.len() < 8 {
        return false;
    }
    let unique: std::collections::HashSet<&str> = texts.iter().copied().collect();
    (unique.len() as f64) < (texts.len() as f64) * 0.3
}

pub(super) fn is_cjk_language(language: &str) -> bool {
    matches!(
        language.trim().to_ascii_lowercase().as_str(),
        "ja" | "zh" | "zh-cn" | "zh-tw" | "zh-hans" | "zh-hant" | "ko"
    )
}

pub(super) fn extract_transcription_text(
    payload: &Value,
    chunks: &[TranscriptionChunk],
    language: &str,
) -> String {
    for key in ["text", "transcript"] {
        if let Some(text) = payload.get(key).and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    if let Some(result) = payload.get("result").and_then(Value::as_object) {
        if let Some(text) = result.get("text").and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }

    for key in ["transcription", "segments", "chunks"] {
        if let Some(entries) = payload.get(key).and_then(Value::as_array) {
            let texts = entries
                .iter()
                .filter_map(|entry| entry.as_object())
                .map(|entry| {
                    entry
                        .get("text")
                        .or_else(|| entry.get("word"))
                        .or_else(|| entry.get("token"))
                        .or_else(|| entry.get("segment"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string()
                })
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>();
            if !texts.is_empty() {
                if is_cjk_language(language) {
                    return texts.join("");
                }
                let combined = texts.join("");
                if combined.chars().any(|ch| {
                    matches!(ch, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
                }) && texts.iter().all(|text| !text.chars().any(char::is_whitespace))
                {
                    return combined;
                }
                return texts.join(" ");
            }
        }
    }

    let texts = chunks
        .iter()
        .map(|chunk| chunk.text.trim().to_string())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>();
    if texts.is_empty() {
        return String::new();
    }

    if is_cjk_language(language) {
        return texts.join("");
    }

    let combined = texts.join("");
    if combined.chars().any(|ch| {
        matches!(ch, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
    }) && texts.iter().all(|text| !text.chars().any(char::is_whitespace))
    {
        return combined;
    }

    texts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SD-63: the CLI's run has a time limit that follows the length of the
    /// sound, and no more than a day.
    #[test]
    fn the_cli_is_given_time_for_the_sound_it_hears() {
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-router-sd63").unwrap();
        let wav = dir.path().join("input.wav");
        assert_eq!(whisper_time_limit(&wav), Duration::from_secs(3600), "no file: the base");
        // Ten minutes of 16 kHz mono 16-bit.
        std::fs::File::create(&wav).unwrap().set_len(600 * 32_000).unwrap();
        assert_eq!(whisper_time_limit(&wav), Duration::from_secs(3600 + 600 * 6));
        std::fs::File::create(&wav).unwrap().set_len(100 * 3600 * 32_000).unwrap();
        assert_eq!(whisper_time_limit(&wav), Duration::from_secs(24 * 3600));
    }

    /// SD-63: whisper.cpp's CLI is run with a time limit, a cap on stdout,
    /// stderr kept by its end and its whole process group stopped with it:
    /// not waited on without end, nor read into memory whole.
    #[tokio::test]
    async fn the_cli_is_run_with_a_limit_a_cap_and_its_group() {
        let sh = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            command
        };
        // A run that writes past the cap is killed.
        let started = std::time::Instant::now();
        let error = run_whisper_cli(sh("head -c 100000000 /dev/zero"), Duration::from_secs(60)).await.unwrap_err();
        assert!(error.contains("wrote more than"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(20));
        // One that does not end is killed at its limit, with what it started.
        let pid_file = std::env::temp_dir().join(format!("ai-router-sd63-{}", uuid::Uuid::new_v4()));
        let script = format!("sleep 60 & echo $! > {}; wait", pid_file.display());
        let started = std::time::Instant::now();
        let error = run_whisper_cli(sh(&script), Duration::from_millis(500)).await.unwrap_err();
        assert!(error.contains("timed out"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        // SAFETY: signal 0 only asks whether the process exists.
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "the child it started is gone");
        let _ = std::fs::remove_file(&pid_file);
        // The stderr of one that runs through is its end only.
        let output = run_whisper_cli(
            sh("head -c 1000000 /dev/zero >&2; printf 'the error' >&2; printf 'the text'"),
            Duration::from_secs(60),
        )
        .await
        .unwrap();
        assert_eq!(output.stdout, b"the text");
        assert!(output.stderr.len() <= crate::process::STDERR_TAIL && output.stderr.ends_with(b"the error"));
    }

    /// SC-16: a whisper-server answers under a path of its start's own
    /// only, and is taken for ready only by its own answer there. Run where
    /// the prebuilt whisper.cpp and the tiny test model are (ai-router-dev).
    #[tokio::test]
    async fn a_whisper_server_answers_only_under_its_own_path() {
        let bin = "/opt/ai-router/native-stack/prebuilt-binaries/whisper.cpp-rocm/v1.8.4/vulkan/whisper-cli";
        let model = "/opt/ai-router/native-stack/native/whisper.cpp/models/for-tests-ggml-tiny.en.bin";
        if !Path::new(bin).is_file() || !Path::new(model).is_file() {
            crate::converter::skipped("no prebuilt whisper.cpp here");
            return;
        }
        let runtime = WhisperRuntime {
            enabled: true,
            candidates: vec![WhisperCandidate { bin: bin.to_string(), selection: None }],
            model: Some(model.to_string()),
            threads: 2,
            max_len: 0,
            beam_size: 1,
            no_gpu: true,
            backend_state_dir: None,
            http: crate::http::Clients::new().unwrap().ai,
        };
        let session = runtime.start_server().await.expect("whisper-server started");
        let url = reqwest::Url::parse(&session.base_url).unwrap();
        let route = url.path().to_string();
        assert_eq!(route.len(), 33, "a path of its own: {route}");
        let bare = format!("http://127.0.0.1:{}/inference", url.port().unwrap());
        let refused = reqwest::Client::new().get(&bare).send().await.unwrap();
        assert_eq!(refused.status(), reqwest::StatusCode::NOT_FOUND, "no route without the path");
        session.shutdown().await;
    }

    /// SE-62: whisper-server's answer (the wait for it is half an hour) is
    /// read up to a limit, success or failure.
    #[tokio::test]
    async fn an_endless_whisper_server_reply_is_cut_at_the_limit() {
        use crate::http::{endless_server, AI_RESPONSE_MAX_BYTES, ERROR_BODY_MAX_BYTES};
        let client = reqwest::Client::new();

        let server = endless_server::serve().await;
        let response = client.post(&server.url).send().await.unwrap();
        let error = endless_server::within(read_inference_reply(response)).await.unwrap_err();
        assert!(error.contains("larger than"), "{error}");
        server.assert_read_at_most(AI_RESPONSE_MAX_BYTES);

        let server = endless_server::serve_with_status("500 Internal Server Error").await;
        let response = client.post(&server.url).send().await.unwrap();
        let error = endless_server::within(read_inference_reply(response)).await.unwrap_err();
        assert!(error.starts_with("whisper-server failed: HTTP 500"), "{error}");
        server.assert_read_at_most(ERROR_BODY_MAX_BYTES);
    }

    /// PA-330: the Whisper service's files live in its own directory, which
    /// another process's start does not empty.
    #[test]
    fn the_workspace_is_in_the_service_s_own_directory() {
        let service = WhisperRuntime::from_env(crate::http::Clients::new().unwrap().ai).workspace("ai-router-whisper-srv");
        assert!(service.path().starts_with(crate::scratch::work_dir("whisper")));
        assert!(service.path().is_dir());
    }

    #[test]
    fn inspect_pcm_wav_accepts_16khz_mono_16bit_and_rejects_others() {
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-router-wav").unwrap();
        let good = dir.path().join("good.wav");
        let mut bytes = build_pcm_wav_header(320).to_vec();
        bytes.extend_from_slice(&vec![0u8; 320]);
        std::fs::write(&good, &bytes).unwrap();
        assert_eq!(inspect_pcm_wav(&good), Some(WavInfo { data_offset: 44, data_len: 320 }));

        // 48 kHz sample rate should be rejected (needs ffmpeg resampling).
        let bad_rate = dir.path().join("48k.wav");
        let mut bad = bytes.clone();
        bad[24..28].copy_from_slice(&48_000u32.to_le_bytes());
        std::fs::write(&bad_rate, &bad).unwrap();
        assert_eq!(inspect_pcm_wav(&bad_rate), None);

        // Stereo should be rejected.
        let bad_ch = dir.path().join("stereo.wav");
        let mut stereo = bytes;
        stereo[22..24].copy_from_slice(&2u16.to_le_bytes());
        std::fs::write(&bad_ch, &stereo).unwrap();
        assert_eq!(inspect_pcm_wav(&bad_ch), None);
    }

    #[test]
    fn extract_transcription_chunks_reads_logprob_and_no_speech_prob() {
        let payload = serde_json::json!({
            "segments": [
                {
                    "id": 0,
                    "start": 0.0,
                    "end": 1.25,
                    "text": " クラックス ",
                    "avg_logprob": -0.31,
                    "no_speech_prob": 0.04
                }
            ]
        });
        let chunks = extract_transcription_chunks(&payload);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].text, "クラックス");
        assert_eq!(chunks[0].avg_logprob, Some(-0.31));
        assert_eq!(chunks[0].no_speech_prob, Some(0.04));
    }
}
