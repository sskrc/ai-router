//! yt-dlp, for the model (chat-product-split-2026-11-07.md section 3, C3): what a
//! page says of a video (`yt_dlp_info`), a search of a site's videos
//! (`yt_dlp_search`), and a download into a file of the conversation's
//! (`yt_dlp_download`, `yt_dlp_download_search`). Copied from AI-Router's turn API
//! (`router/src/turns/ytdlp.rs`) and made the chat's.
//!
//! yt-dlp reads pages from anywhere and runs ffmpeg on what it fetches, so it runs
//! as the one converter that keeps the network (`Converter::with_network`): as a
//! converter's user, with an emptied environment, in a workspace of its own, with
//! every connection it opens going through a proxy that lets only public web
//! addresses and ports through (`EgressProxy`). The URL is checked first as well
//! (`parse_http_url`, `refuse_non_public_url`); the model's words and URL are one
//! argument after `--`, never an option, and no shell reads them. A download takes
//! only the formats yt-dlp fetches itself over HTTP(S) or native HLS, so that no
//! other program connects past the proxy; it is held to the holder's room
//! (`--max-filesize`, and its workspace is watched while it runs), and what it made
//! is copied out no larger than that. The runs take their places among the media
//! programs' (`Turns::media_run`) and an hour at most.
//!
//! The tools are not offered unless the operator turned them on (`[turns]
//! yt_dlp`): a call sends a request to a site the model picked. A lookup and a
//! search are a card once the conversation has read something, a download is a
//! card every time (`media::approval_of`).

use super::media::{run_watched, ChatMedia, Ended, Failure, Made, YT_DOWNLOAD, YT_DOWNLOAD_SEARCH, YT_SEARCH};
use crate::files::Kind;
use ai_harness::text::{normalize_whitespace, trim_text};
use ai_harness::*;
use ai_router_core::converter::{Converter, Workspace};
use ai_router_core::egress_proxy::{EgressPolicy, EgressProxy};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// How long one run may take, and the most it may print (the JSON of a search).
const RUN_LIMIT: Duration = Duration::from_secs(60 * 60);
const INFO_LIMIT: Duration = Duration::from_secs(120);
const STDOUT_MAX: usize = 16 * 1024 * 1024;
/// What a download's workspace may hold while it runs, past the file it is
/// allowed: the video and the sound are fetched apart before they are put
/// together, so twice the room, and a margin.
const WORKSPACE_MARGIN: u64 = 16 << 20;

/// The formats a download takes: those yt-dlp fetches on HTTP(S) or as native HLS.
const VIDEO_FORMATS: &str = "bv*[protocol^=http]+ba[protocol^=http]/b[protocol^=http]/bv*[protocol=m3u8_native]+ba[protocol=m3u8_native]/b[protocol=m3u8_native]";
const AUDIO_FORMATS: &str = "ba[protocol^=http]/b[protocol^=http]/ba[protocol=m3u8_native]/b[protocol=m3u8_native]";

/// The sites' search prefixes a search may use.
pub const SEARCH_PREFIXES: [&str; 7] = ["ytsearch", "ytsearchdate", "nicosearch", "nicosearchdate", "gvsearch", "scsearch", "bilisearch"];

/// The kind of the card of a tool that reaches a site.
pub const OUTBOUND_KIND: &str = "yt_dlp";

/// The commands that run yt-dlp: the program the operator named, or the ones
/// installed.
fn candidates(program: Option<&Path>) -> Vec<(String, Vec<String>)> {
    match program {
        Some(program) => vec![(program.to_string_lossy().to_string(), Vec::new())],
        None => vec![("yt-dlp".to_string(), Vec::new()), ("python3".to_string(), vec!["-m".to_string(), "yt_dlp".to_string()])],
    }
}

/// How large the files of `dir` are, all together (its directories a level down too).
fn dir_bytes(dir: &Path, depth: usize) -> u64 {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| match entry.metadata() {
                    Ok(meta) if meta.is_dir() && depth > 0 => dir_bytes(&entry.path(), depth - 1),
                    Ok(meta) if meta.is_file() => meta.len(),
                    _ => 0,
                })
                .sum()
        })
        .unwrap_or(0)
}

/// One run of yt-dlp with `args` (which end with `--` and the target), through
/// the egress proxy, in `workspace`; a download's workspace held to `room`. Why it
/// failed is logged as its exit's first words, never its arguments.
async fn run(program: Option<&Path>, args: &[String], workspace: Option<&Arc<Workspace>>, limit: Duration, room: Option<u64>) -> Result<std::process::Output, Failure> {
    let proxy = EgressProxy::start(EgressPolicy::public_web()).await.map_err(|_| Failure::fatal("yt-dlp の通信を中継できません"))?;
    for (command, leading) in candidates(program) {
        let mut child = Converter::with_network(&command, workspace);
        child.args(&leading);
        // Before the caller's arguments, which end with `--` and the target.
        child.args(["--proxy".to_string(), proxy.url()]);
        child.args(args);
        let (child, kept) = child.into_command().map_err(|_| Failure::fatal("yt-dlp を起動できませんでした"))?;
        let place = kept.path().to_path_buf();
        let ran = ai_router_core::process::run_capped(tokio::process::Command::from(child), limit, STDOUT_MAX);
        match run_watched(ran, || room.is_some_and(|room| dir_bytes(&place, 2) > room)).await {
            Ok(output) if output.status.success() => return Ok(output),
            Ok(output) => {
                let said = String::from_utf8_lossy(if output.stderr.is_empty() { &output.stdout } else { &output.stderr }).to_string();
                // A missing module or program is another candidate's to try.
                if said.contains("No module named") || said.contains("not found") || said.contains("No such file") {
                    continue;
                }
                tracing::warn!(code = output.status.code(), "yt-dlp failed");
                return Err(Failure::retryable("yt-dlp が失敗しました"));
            }
            Err(Ended::PastItsRoom) => return Err(Failure::fatal("ダウンロードしたファイルが大きすぎます")),
            Err(Ended::Run(ai_router_core::process::RunError::Spawn(error))) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied) => continue,
            Err(Ended::Run(ai_router_core::process::RunError::TimedOut(_))) => return Err(Failure::retryable("yt-dlp が時間内に終わりませんでした")),
            Err(Ended::Run(_)) => {
                tracing::warn!("yt-dlp did not run");
                return Err(Failure::retryable("yt-dlp が失敗しました"));
            }
        }
    }
    Err(Failure::fatal("yt-dlp を使えません"))
}

/// A URL the model gave, held to the public web.
fn public_url(raw: &str) -> Result<String, Failure> {
    let parsed = parse_http_url(raw, "url").map_err(Failure::retryable)?;
    refuse_non_public_url(parsed, "yt-dlp").map(|url| url.to_string()).map_err(Failure::retryable)
}

/// The search a call asks for, as yt-dlp's target: the site's prefix, the count
/// and the words (whitespace made single, so they are one line), after `--`.
fn search_target(args: &Value, limit: u64) -> Result<String, Failure> {
    let query = normalize_whitespace(field_str(args, "query").unwrap_or_default());
    if query.is_empty() {
        return Err(Failure::retryable("query が要ります"));
    }
    let prefix = search_source(args);
    if !SEARCH_PREFIXES.contains(&prefix) {
        return Err(Failure::retryable(format!("search_source は {} のどれかです", SEARCH_PREFIXES.join(", "))));
    }
    Ok(format!("{prefix}{limit}:{}", trim_text(&query, 300)))
}

fn search_source(args: &Value) -> &str {
    field_str(args, "search_source").map(str::trim).filter(|source| !source.is_empty()).unwrap_or("ytsearch")
}

fn text_of(value: &Value, key: &str, limit: usize) -> String {
    trim_text(value.get(key).and_then(Value::as_str).unwrap_or_default(), limit)
}

fn duration_of(value: &Value) -> String {
    match value.get("duration").and_then(Value::as_f64) {
        Some(seconds) => format!("{}:{:02}", seconds as u64 / 60, seconds as u64 % 60),
        None => "?".to_string(),
    }
}

impl ChatMedia {
    fn program(&self) -> Option<&Path> {
        self.turns.config.yt_dlp_program.as_deref()
    }

    /// What the page says of one video.
    pub(super) async fn yt_info(&self, args: &Value) -> Result<Made, Failure> {
        let url = public_url(field_str(args, "url").unwrap_or_default())?;
        let argv: Vec<String> = ["--dump-single-json", "--no-playlist", "--skip-download", "--no-warnings", "--"].iter().map(|arg| arg.to_string()).chain([url]).collect();
        let output = {
            let _run = self.turns.media_run(self.token()).await;
            run(self.program(), &argv, None, INFO_LIMIT, None).await?
        };
        let info: Value = serde_json::from_slice(&output.stdout).map_err(|_| Failure::retryable("yt-dlp の答えを読めませんでした"))?;
        Ok(Made::said(format!(
            "タイトル: {}\n投稿者: {}\n長さ: {}\nURL: {}\n説明: {}",
            text_of(&info, "title", 200),
            text_of(&info, "uploader", 100),
            duration_of(&info),
            text_of(&info, "webpage_url", 300),
            text_of(&info, "description", 1500)
        )))
    }

    /// The videos a site's search finds.
    pub(super) async fn yt_search(&self, args: &Value) -> Result<Made, Failure> {
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5).clamp(1, 20);
        let target = search_target(args, limit)?;
        let argv: Vec<String> = ["--dump-single-json", "--flat-playlist", "--skip-download", "--no-warnings", "--"].iter().map(|arg| arg.to_string()).chain([target]).collect();
        let output = {
            let _run = self.turns.media_run(self.token()).await;
            run(self.program(), &argv, None, INFO_LIMIT, None).await?
        };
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
        Ok(Made::said(if lines.is_empty() { "見つかりませんでした".to_string() } else { lines.join("\n") }))
    }

    /// One video (or its sound) fetched into a file of the holder's.
    pub(super) async fn yt_download(&self, args: &Value) -> Result<Made, Failure> {
        let url = public_url(field_str(args, "url").unwrap_or_default())?;
        self.download(args, url).await
    }

    /// The first video (or its sound) a site's search finds, fetched into a file
    /// of the holder's.
    pub(super) async fn yt_download_search(&self, args: &Value) -> Result<Made, Failure> {
        let target = search_target(args, 1)?;
        self.download(args, target).await
    }

    async fn download(&self, args: &Value, target: String) -> Result<Made, Failure> {
        let audio = field_str(args, "kind").is_some_and(|kind| kind.eq_ignore_ascii_case("audio"));
        let scratch = self.scratch()?;
        let cap = scratch.cap();
        let workspace = Workspace::new().map_err(|_| Failure::fatal("作業場所を作れませんでした"))?;
        let mut argv: Vec<String> = ["--no-playlist", "--no-warnings", "--downloader", "native", "--no-simulate", "--print", "after_move:filename", "-o", "download.%(ext)s", "--max-filesize"].iter().map(|arg| arg.to_string()).collect();
        argv.push(cap.to_string());
        argv.extend(["-f".to_string(), if audio { AUDIO_FORMATS } else { VIDEO_FORMATS }.to_string()]);
        argv.extend(["--".to_string(), target]);
        let output = {
            let _run = self.turns.media_run(self.token()).await;
            run(self.program(), &argv, Some(&workspace), RUN_LIMIT, Some(cap.saturating_mul(2).saturating_add(WORKSPACE_MARGIN))).await?
        };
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
        // Copied out of the workspace (opened without following links, the converter's
        // own file only), no larger than the holder's room.
        let copied = ai_router_core::converter::create_output(scratch.path()).and_then(|mut file| workspace.copy_out(&name, &mut file, cap));
        if copied.is_err() {
            return Err(Failure::fatal("ダウンロードしたファイルが大きすぎるか、読めません"));
        }
        let kept = self.keep(scratch, &name, mime, kind).await?;
        Ok(Made::of_files(vec![kept], 0))
    }
}

/// The card of a call of a yt-dlp tool (`Preview`): where it goes and what is
/// sent, and the key "always allow" is kept by (the tool and the site, or the tool
/// and the search's site), so a click for one site lets no other through. A
/// lookup's and a search's result is data from outside (`outside_data`): after the
/// click it goes to the row the card was made on alone (SE-33).
pub fn card(call: &HostToolCall) -> HostToolOutcome {
    let args = &call.arguments;
    let name = call.name.as_str();
    let searches = name == YT_SEARCH || name == YT_DOWNLOAD_SEARCH;
    let (target, scope, summary) = if searches {
        let source = search_source(args).to_string();
        let query = trim_text(&normalize_whitespace(field_str(args, "query").unwrap_or_default()), 300);
        let summary = if name == YT_DOWNLOAD_SEARCH {
            format!("動画サイトの検索 ({source}) に検索語を送り、最初に見つかった動画をダウンロードしてファイルにします: {query}")
        } else {
            format!("動画サイトの検索 ({source}) に、検索語を送ります: {query}")
        };
        (query, source, summary)
    } else {
        let url = match parse_http_url(field_str(args, "url").unwrap_or_default(), "url") {
            Ok(url) => url,
            Err(message) => return HostToolOutcome::failed(message, true),
        };
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        let shown = trim_text(url.as_str(), 300);
        let summary = if name == YT_DOWNLOAD { format!("{host} の動画をダウンロードして、ファイルにします: {shown}") } else { format!("{host} へ URL を送って、動画の情報を調べます: {shown}") };
        (shown, host, summary)
    };
    let key = format!("{name}:{scope}");
    let mut pending = pending_operation(
        OUTBOUND_KIND,
        call.arguments.clone(),
        target,
        call.name.clone(),
        summary.clone(),
        "この会話はファイルや検索の結果を読んでいます。URL や検索語にその中身が入っていないか確かめてください。頼んでいないものなら却下してください。",
    );
    if let Some(object) = pending.as_object_mut() {
        object.insert("approval_key".to_string(), Value::String(key.clone()));
        if !matches!(name, YT_DOWNLOAD | YT_DOWNLOAD_SEARCH) {
            object.insert(OUTSIDE_DATA_FIELD.to_string(), Value::Bool(true));
        }
    }
    let body = serde_json::to_string_pretty(&call.arguments).unwrap_or_else(|_| "{}".to_string());
    if let Some(preview) = pending.get_mut("preview").and_then(Value::as_object_mut) {
        preview.insert("arguments".to_string(), Value::String(body.clone()));
    }
    HostToolOutcome::Preview {
        card: ApprovalCard { title: call.name.clone(), summary, preview: Some(CardPreview { format: CardFormat::Json, body }), approval_key: Some(key), kind: Some(OUTBOUND_KIND.to_string()), fields: Some(pending) },
        operation_ref: None,
    }
}
