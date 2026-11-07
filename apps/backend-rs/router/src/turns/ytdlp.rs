//! yt-dlp, for the model: what a page says of a video (`yt_dlp_info`), a search
//! of a site's videos (`yt_dlp_search`) and a download into a file of the token
//! (`yt_dlp_download`) (ai-router-2026-11-01.md section 7).
//!
//! yt-dlp reads pages from anywhere and runs ffmpeg on what it fetches, so it
//! runs as the router's one converter that keeps the network
//! (`Converter::with_network`): as the converter user, with an emptied
//! environment, in a workspace of its own, and with every connection it opens
//! going through a proxy that lets only public web addresses and ports through
//! (`EgressProxy`). The URL is checked first as well (`parse_http_url`,
//! `refuse_non_public_url`), and a download takes only the formats yt-dlp
//! fetches itself over HTTP(S) or native HLS, so that no other program connects
//! past the proxy. What it makes is kept for the token, no larger than a file
//! of the store may be.
//!
//! The tools are not offered unless `[turns] yt_dlp` is on: a call sends a
//! request to a site the model picked.

use super::media::{Failure, RouterMedia};
use crate::sniff::Kind;
use ai_harness::{field_str, parse_http_url, reference, refuse_non_public_url};
use ai_router_core::converter::{Converter, Workspace};
use ai_router_core::egress_proxy::{EgressPolicy, EgressProxy};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

/// How long one run may take, and the most it may print (the JSON of a search).
const RUN_LIMIT: Duration = Duration::from_secs(60 * 60);
const INFO_LIMIT: Duration = Duration::from_secs(120);
const STDOUT_MAX: usize = 16 * 1024 * 1024;

/// The formats a download takes: those yt-dlp fetches on HTTP(S) or as native HLS.
const VIDEO_FORMATS: &str = "bv*[protocol^=http]+ba[protocol^=http]/b[protocol^=http]/bv*[protocol=m3u8_native]+ba[protocol=m3u8_native]/b[protocol=m3u8_native]";
const AUDIO_FORMATS: &str = "ba[protocol^=http]/b[protocol^=http]/ba[protocol=m3u8_native]/b[protocol=m3u8_native]";

/// The sites' search prefixes a search may use.
const SEARCH_PREFIXES: [&str; 7] = ["ytsearch", "ytsearchdate", "nicosearch", "nicosearchdate", "gvsearch", "scsearch", "bilisearch"];

/// The commands that run yt-dlp: the program the operator named, or the ones
/// installed.
fn candidates(program: Option<&std::path::Path>) -> Vec<(String, Vec<String>)> {
    match program {
        Some(program) => vec![(program.to_string_lossy().to_string(), Vec::new())],
        None => vec![("yt-dlp".to_string(), Vec::new()), ("python3".to_string(), vec!["-m".to_string(), "yt_dlp".to_string()])],
    }
}

/// One run of yt-dlp with `args`, through the egress proxy, in `workspace`.
async fn run(program: Option<&std::path::Path>, args: &[String], workspace: Option<&Arc<Workspace>>, limit: Duration) -> Result<std::process::Output, String> {
    let proxy = EgressProxy::start(EgressPolicy::public_web()).await.map_err(|error| format!("yt-dlp の通信を中継できません: {error}"))?;
    let mut last = String::from("yt-dlp を使えません");
    for (command, leading) in candidates(program) {
        let mut child = Converter::with_network(&command, workspace);
        child.args(&leading);
        // Before the caller's arguments, which end with `--` and the target.
        child.args(["--proxy".to_string(), proxy.url()]);
        child.args(args);
        let (child, _workspace) = child.into_command().map_err(|error| format!("yt-dlp を起動できませんでした: {error}"))?;
        match ai_router_core::process::run_capped(tokio::process::Command::from(child), limit, STDOUT_MAX).await {
            Ok(output) if output.status.success() => return Ok(output),
            Ok(output) => {
                let said = String::from_utf8_lossy(if output.stderr.is_empty() { &output.stdout } else { &output.stderr }).to_string();
                // A missing module or program is another candidate's to try.
                let missing = said.contains("No module named") || said.contains("not found") || said.contains("No such file");
                last = ai_harness::text::trim_text(&said, 600);
                if !missing {
                    return Err(last);
                }
            }
            Err(ai_router_core::process::RunError::Spawn(error)) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied) => last = error.to_string(),
            Err(error) => return Err(format!("yt-dlp: {error}")),
        }
    }
    Err(last)
}

/// A URL the model gave, held to the public web.
fn public_url(raw: &str) -> Result<String, Failure> {
    let parsed = parse_http_url(raw, "url").map_err(Failure::retryable)?;
    refuse_non_public_url(parsed, "yt-dlp").map(|url| url.to_string()).map_err(Failure::retryable)
}

fn failed(error: String) -> Failure {
    tracing::warn!(error = %error.chars().take(300).collect::<String>(), "yt-dlp failed");
    Failure::retryable("yt-dlp が失敗しました")
}

fn text_of(value: &Value, key: &str, limit: usize) -> String {
    ai_harness::text::trim_text(value.get(key).and_then(Value::as_str).unwrap_or_default(), limit)
}

fn duration_of(value: &Value) -> String {
    match value.get("duration").and_then(Value::as_f64) {
        Some(seconds) => format!("{}:{:02}", seconds as u64 / 60, seconds as u64 % 60),
        None => "?".to_string(),
    }
}

impl RouterMedia {
    fn program(&self) -> Option<std::path::PathBuf> {
        self.state.turns.config.yt_dlp_program.clone()
    }

    /// What the page says of one video.
    pub(super) async fn yt_info(&self, args: &Value) -> Result<String, Failure> {
        let url = public_url(field_str(args, "url").unwrap_or_default())?;
        let argv: Vec<String> = ["--dump-single-json", "--no-playlist", "--skip-download", "--no-warnings", "--"].iter().map(|arg| arg.to_string()).chain([url]).collect();
        let output = run(self.program().as_deref(), &argv, None, INFO_LIMIT).await.map_err(failed)?;
        let info: Value = serde_json::from_slice(&output.stdout).map_err(|_| Failure::retryable("yt-dlp の答えを読めませんでした"))?;
        Ok(format!(
            "タイトル: {}\n投稿者: {}\n長さ: {}\nURL: {}\n説明: {}",
            text_of(&info, "title", 200),
            text_of(&info, "uploader", 100),
            duration_of(&info),
            text_of(&info, "webpage_url", 300),
            text_of(&info, "description", 1500)
        ))
    }

    /// The videos a site's search finds.
    pub(super) async fn yt_search(&self, args: &Value) -> Result<String, Failure> {
        let query = ai_harness::text::normalize_whitespace(field_str(args, "query").unwrap_or_default());
        if query.is_empty() {
            return Err(Failure::retryable("query が要ります"));
        }
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5).clamp(1, 20);
        let prefix = field_str(args, "search_source").map(str::trim).filter(|source| !source.is_empty()).unwrap_or("ytsearch");
        if !SEARCH_PREFIXES.contains(&prefix) {
            return Err(Failure::retryable(format!("search_source は {} のどれかです", SEARCH_PREFIXES.join(", "))));
        }
        let argv: Vec<String> = ["--dump-single-json", "--flat-playlist", "--skip-download", "--no-warnings", "--"].iter().map(|arg| arg.to_string()).chain([format!("{prefix}{limit}:{query}")]).collect();
        let output = run(self.program().as_deref(), &argv, None, INFO_LIMIT).await.map_err(failed)?;
        let found: Value = serde_json::from_slice(&output.stdout).map_err(|_| Failure::retryable("yt-dlp の答えを読めませんでした"))?;
        let lines: Vec<String> = found
            .get("entries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .take(limit as usize)
            .enumerate()
            .map(|(at, entry)| format!("{}. {} ({}, {}) {}", at + 1, text_of(entry, "title", 160), text_of(entry, "uploader", 60), duration_of(entry), text_of(entry, "url", 300)))
            .collect();
        Ok(if lines.is_empty() { "見つかりませんでした".to_string() } else { lines.join("\n") })
    }

    /// One video (or its sound) fetched into a file of the token.
    pub(super) async fn yt_download(&self, args: &Value) -> Result<String, Failure> {
        let url = public_url(field_str(args, "url").unwrap_or_default())?;
        let audio = field_str(args, "kind").is_some_and(|kind| kind.eq_ignore_ascii_case("audio"));
        let cap = self.state.files.config().max_file_bytes();
        let workspace = Workspace::new().map_err(|_| Failure::fatal("作業場所を作れませんでした"))?;
        let mut argv: Vec<String> = ["--no-playlist", "--no-warnings", "--downloader", "native", "--no-simulate", "--print", "after_move:filename", "-o", "download.%(ext)s", "--max-filesize"].iter().map(|arg| arg.to_string()).collect();
        argv.push(cap.to_string());
        argv.extend(["-f".to_string(), if audio { AUDIO_FORMATS } else { VIDEO_FORMATS }.to_string()]);
        argv.extend(["--".to_string(), url]);
        let output = run(self.program().as_deref(), &argv, Some(&workspace), RUN_LIMIT).await.map_err(failed)?;
        let printed = String::from_utf8_lossy(&output.stdout).to_string();
        let name = printed.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default().to_string();
        if name.is_empty() || name.contains('/') || name.contains('\0') || name.starts_with('.') {
            return Err(Failure::retryable("yt-dlp はファイルを作りませんでした"));
        }
        let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
        let (kind, mime) = match extension.as_str() {
            "mp4" | "m4v" => (Kind::Video, "video/mp4"),
            "webm" => (Kind::Video, "video/webm"),
            "mkv" => (Kind::Video, "video/x-matroska"),
            "mp3" => (Kind::Audio, "audio/mpeg"),
            "m4a" | "aac" => (Kind::Audio, "audio/mp4"),
            "opus" | "ogg" => (Kind::Audio, "audio/ogg"),
            "wav" => (Kind::Audio, "audio/wav"),
            "flac" => (Kind::Audio, "audio/flac"),
            _ => return Err(Failure::retryable("yt-dlp が作ったのは、音声でも動画でもないファイルでした")),
        };
        let dest = self.state.files.temp_path().map_err(|_| Failure::fatal("仮置きの場所がありません"))?;
        let copied = ai_router_core::converter::create_output(&dest).and_then(|mut file| workspace.copy_out(&name, &mut file, cap));
        if let Err(error) = copied {
            let _ = std::fs::remove_file(&dest);
            tracing::warn!(%error, "what yt-dlp made could not be copied out");
            return Err(Failure::retryable("ダウンロードしたファイルが大きすぎるか、読めません"));
        }
        let record = self.keep_made(dest, &name, kind, mime).await?;
        Ok(format!("作ったファイル:\n- {} ({}, {} bytes) {}", record.name, record.mime, record.bytes, reference(&record.id)))
    }
}
