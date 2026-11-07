//! The router's own tools: what it can do with the sound and the pictures of
//! the files kept for the token (ai-router-2026-11-01.md section 7). They are
//! built on the router's services, the ones its HTTP API gives: a transcription
//! is made as `POST /v1/audio/transcriptions` makes it, and a job (a
//! separation, an enlargement, a song) is one `POST /v1/jobs` creates and this
//! waits for, so the token's policy, its limits, its room for files, the order
//! of the GPU and the checks of the input are those of the API and not a second
//! copy of them.
//!
//! The tools take a file by `chat:<id>`, the name the model has it by, and what
//! they make is a file of the token's, named the same way.

use super::own::RouterPictures;
use super::ports::TurnFiles;
use crate::api::{AppState, Principal};
use crate::calls::{Call, Wanted};
use crate::inputs::Input;
use crate::jobs::{self, Output, State};
use crate::policy::ServiceKind;
use crate::sniff::Kind;
use crate::tokens::TokenRecord;
use ai_harness::*;
use axum::body::Bytes;
use axum::extract::State as AxumState;
use axum::http::{HeaderMap, StatusCode};
use axum::Extension;
use ai_router_core::ai_service_client::AiService;
use ai_router_core::tool_policy::{ToolPolicy, ToolProvider as P};
use ai_router_core::transcription::TranscriptionResult;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// The id the router's own tools go by.
pub const ROUTER: &str = "router";

const ENGINE_WAIT: Duration = Duration::from_secs(600);
const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(3600);
/// How long a job is waited for, and how often it is looked at.
const JOB_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const JOB_POLL: Duration = Duration::from_millis(700);
/// How much of a transcript is told to the model.
const TRANSCRIPT_CHARS: usize = 16_000;

pub const TRANSCRIPT: &str = "media_transcript";
pub const VIEW: &str = "view_image";
pub const IMAGE: &str = "generate_image";
pub const CONVERT: &str = "ffmpeg_convert";
pub const FRAMES: &str = "video_frames";
pub const YT_INFO: &str = "yt_dlp_info";
pub const YT_SEARCH: &str = "yt_dlp_search";
pub const YT_DOWNLOAD: &str = "yt_dlp_download";
pub const UPSCALE: &str = "image_upscale";
pub const SEPARATE: &str = "separate_audio";
pub const MUSIC: &str = "generate_music";
pub const COVER: &str = "cover_music";

fn target_schema(extra: Value, required: &[&str]) -> Value {
    let mut properties = json!({"target": {"type": "string", "description": "chat:<id> の形のファイル。"}});
    if let (Some(base), Some(more)) = (properties.as_object_mut(), extra.as_object()) {
        base.extend(more.clone());
    }
    let mut required: Vec<&str> = required.to_vec();
    if !required.contains(&"target") {
        required.insert(0, "target");
    }
    object_schema(properties, &required)
}

fn def_transcript(_: &Offer) -> ToolDef {
    tool_def(TRANSCRIPT, "音声や動画の文字起こしをします。時刻つきの本文を返します。target に chat:<id> を渡します。", target_schema(json!({}), &[]))
}

fn def_view(_: &Offer) -> ToolDef {
    tool_def(VIEW, "画像を開いて、モデルに見せます (画像を読めるモデルだけ)。target に chat:<id> を渡します。", target_schema(json!({}), &[]))
}

fn def_image(_: &Offer) -> ToolDef {
    tool_def(
        IMAGE,
        "画像を生成し、画像のファイルを作ります。作ったファイルは chat:<id> で返ります。",
        object_schema(
            json!({
                "prompt": {"type": "string", "description": "作りたい画像の説明。"},
                "negative_prompt": {"type": "string", "description": "入れたくないもの (省略可)。"},
                "n": {"type": "integer", "description": "枚数 (省略すると 1)。"},
                "size": {"type": "string", "description": "大きさ。`幅x高さ` (例: 1024x1024)。省略可。"},
            }),
            &["prompt"],
        ),
    )
}

fn def_convert(_: &Offer) -> ToolDef {
    tool_def(
        CONVERT,
        "音声・動画・画像を別の形式に変換し、新しいファイルを作ります。作ったファイルは chat:<id> で返ります。",
        target_schema(json!({"format": {"type": "string", "enum": CONVERT_FORMATS.iter().map(|(name, ..)| *name).collect::<Vec<_>>(), "description": "変換先の形式。"}}), &["format"]),
    )
}

fn def_frames(_: &Offer) -> ToolDef {
    tool_def(
        FRAMES,
        "動画の指定した時刻のフレームを画像として切り出し、モデルに見せます (画像を読めるモデルだけ)。画像のファイルも作ります。",
        target_schema(json!({"times": {"type": "array", "items": {"type": "number"}, "description": "切り出す時刻 (秒)。最大 6 つ。"}}), &["times"]),
    )
}

/// The formats a conversion makes: the name, the kind of file it is and its
/// type (`ffmpeg::output_format_args` knows how to write each).
const CONVERT_FORMATS: [(&str, Kind, &str); 12] = [
    ("mp4", Kind::Video, "video/mp4"),
    ("webm", Kind::Video, "video/webm"),
    ("mkv", Kind::Video, "video/x-matroska"),
    ("gif", Kind::Image, "image/gif"),
    ("webp", Kind::Image, "image/webp"),
    ("jpg", Kind::Image, "image/jpeg"),
    ("png", Kind::Image, "image/png"),
    ("mp3", Kind::Audio, "audio/mpeg"),
    ("m4a", Kind::Audio, "audio/mp4"),
    ("opus", Kind::Audio, "audio/ogg"),
    ("wav", Kind::Audio, "audio/wav"),
    ("flac", Kind::Audio, "audio/flac"),
];

/// How long ffmpeg may take on a file, and how many frames one call cuts.
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const FRAMES_MAX: usize = 6;
const FRAME_EDGE: u32 = 1024;

fn def_yt_info(_: &Offer) -> ToolDef {
    tool_def(YT_INFO, "動画のページ (YouTube など) のタイトル・投稿者・長さ・説明を調べます。url に公開の http/https の URL を渡します。", object_schema(json!({"url": {"type": "string"}}), &["url"]))
}

fn def_yt_search(_: &Offer) -> ToolDef {
    tool_def(
        YT_SEARCH,
        "動画サイトの検索で、動画を探します。",
        object_schema(
            json!({
                "query": {"type": "string", "description": "検索語。"},
                "search_source": {"type": "string", "enum": ["ytsearch", "ytsearchdate", "nicosearch", "nicosearchdate", "gvsearch", "scsearch", "bilisearch"], "description": "検索するサイト (省略すると ytsearch)。"},
                "limit": {"type": "integer", "description": "件数 (1 から 20、省略すると 5)。"},
            }),
            &["query"],
        ),
    )
}

fn def_yt_download(_: &Offer) -> ToolDef {
    tool_def(
        YT_DOWNLOAD,
        "動画 (または音声だけ) をダウンロードして、ファイルを作ります。作ったファイルは chat:<id> で返ります。",
        object_schema(json!({"url": {"type": "string"}, "kind": {"type": "string", "enum": ["video", "audio"], "description": "音声だけなら audio。省略すると video。"}}), &["url"]),
    )
}

fn def_upscale(_: &Offer) -> ToolDef {
    tool_def(UPSCALE, "画像を高解像度化し、新しいファイルを作ります。作ったファイルは chat:<id> で返ります。", target_schema(json!({"upscale_model": {"type": "string", "description": "高解像度化のモデル (省略可)。"}}), &[]))
}

fn def_separate(_: &Offer) -> ToolDef {
    tool_def(SEPARATE, "音声や動画の音を、声と伴奏などの音源に分け、新しいファイルを作ります。作ったファイルは chat:<id> で返ります。", target_schema(json!({"stems": {"type": "array", "items": {"type": "string"}, "description": "取り出す音源の名前 (省略可)。"}}), &[]))
}

fn def_music(_: &Offer) -> ToolDef {
    tool_def(
        MUSIC,
        "曲を作り、音声のファイルを作ります。作ったファイルは chat:<id> で返ります。",
        object_schema(
            json!({
                "tags": {"type": "string", "description": "曲の雰囲気やジャンルを表す語 (英語、コンマ区切り)。"},
                "lyrics": {"type": "string", "description": "歌詞 (省略すると、歌なしの曲)。"},
                "duration": {"type": "integer", "description": "長さ (秒)。エンジンが決めるなら省く。"},
            }),
            &["tags"],
        ),
    )
}

fn def_cover(_: &Offer) -> ToolDef {
    tool_def(COVER, "音声のファイルを元に、歌詞を入れ替えたカバーを作ります。作ったファイルは chat:<id> で返ります。", target_schema(json!({"tags": {"type": "string"}, "lyrics": {"type": "string"}}), &["tags", "lyrics"]))
}

/// Every tool of the router's own: its row for the loop and what it needs of
/// the token to be offered.
struct Tool {
    spec: ToolSpec,
    /// The service of the token it needs; none for what the router does itself
    /// (a conversion by ffmpeg).
    service: Option<ServiceKind>,
    /// The tool says what the files it makes are, and does not read the file.
    makes_files: bool,
}

fn tools() -> Vec<Tool> {
    let read = |name, provider, definition: fn(&Offer) -> ToolDef, args: &'static [&'static str]| ToolSpec {
        defer: true,
        heavy: true,
        ..row(name, provider, ToolClass::Read, Switch::ALWAYS, definition, Detail::Args(args), Sources::Dropped)
    };
    let make = |name, provider, definition: fn(&Offer) -> ToolDef, args: &'static [&'static str]| ToolSpec {
        defer: true,
        heavy: true,
        shown_whole: true,
        ..row(name, provider, ToolClass::Bookkeeping, Switch::ALWAYS, definition, Detail::Args(args), Sources::Dropped)
    };
    vec![
        Tool { spec: read(TRANSCRIPT, P::Media, def_transcript, &["target"]), service: Some(ServiceKind::Whisper), makes_files: false },
        Tool { spec: read(VIEW, P::Media, def_view, &["target"]), service: Some(ServiceKind::Llm), makes_files: false },
        Tool { spec: read(YT_INFO, P::Web, def_yt_info, &["url"]), service: None, makes_files: false },
        Tool { spec: read(YT_SEARCH, P::Web, def_yt_search, &["query"]), service: None, makes_files: false },
        // A download reaches a site the model picked and takes room and time: a
        // card every time, as the harness's other outward tools are
        // (ai-router-security-review-2026-11-01.md RS-1).
        Tool { spec: ToolSpec { class: ToolClass::Outbound, ..make(YT_DOWNLOAD, P::Web, def_yt_download, &["url"]) }, service: None, makes_files: true },
        Tool { spec: make(CONVERT, P::Media, def_convert, &["target", "format"]), service: None, makes_files: true },
        Tool { spec: read(FRAMES, P::Media, def_frames, &["target"]), service: None, makes_files: true },
        Tool { spec: make(IMAGE, P::Generate, def_image, &["prompt"]), service: Some(ServiceKind::ImageGen), makes_files: true },
        Tool { spec: make(UPSCALE, P::Media, def_upscale, &["target"]), service: Some(ServiceKind::Upscale), makes_files: true },
        Tool { spec: make(SEPARATE, P::Media, def_separate, &["target"]), service: Some(ServiceKind::Separation), makes_files: true },
        Tool { spec: make(MUSIC, P::Generate, def_music, &["tags"]), service: Some(ServiceKind::Music), makes_files: true },
        Tool { spec: make(COVER, P::Media, def_cover, &["target", "tags"]), service: Some(ServiceKind::Music), makes_files: true },
    ]
}

/// The rows of the loop for every tool of the router's own (`ToolIndex`),
/// whatever the token may use: the policy keeps a call from running, and the
/// request's `builtin` names them by these.
pub fn specs() -> Vec<ToolSpec> {
    tools().into_iter().map(|tool| tool.spec).collect()
}

/// [`RouterMedia::offered`] for a turn that is not made yet: what the tool
/// needs of the policy, the token and the machine.
fn offered_by(state: &AppState, token: &TokenRecord, policy: &ToolPolicy, tool: &Tool) -> bool {
    policy.allows(tool.spec.provider.key(), tool.spec.name)
        && tool.service.is_none_or(|service| token.policy.allows_service(service))
        && (!tool.makes_files || token.policy.files_bytes > 0)
        && (tool.spec.name != UPSCALE || state.serving.upscale.offered())
        && (!matches!(tool.spec.name, YT_INFO | YT_SEARCH | YT_DOWNLOAD) || state.turns.config.yt_dlp)
        && (tool.spec.name != VIEW || state.serving.upscale.pictures_offered())
}

/// The names of the router's own tools a turn of `token` under `policy` is
/// offered, in the table's order.
pub fn offered_names(state: &AppState, token: &TokenRecord, policy: &ToolPolicy) -> Vec<String> {
    tools().into_iter().filter(|tool| offered_by(state, token, policy, tool)).map(|tool| tool.spec.name.to_string()).collect()
}

pub struct RouterMedia {
    pub(super) state: AppState,
    token: TokenRecord,
    files: Arc<TurnFiles>,
    /// The turn's tool policy: what the token allows, cut by the request.
    policy: ToolPolicy,
}

impl RouterMedia {
    pub fn new(state: AppState, token: TokenRecord, files: Arc<TurnFiles>, policy: ToolPolicy) -> Self {
        Self { state, token, files, policy }
    }

    /// Whether the token and the turn let `tool` be offered: its provider and
    /// name are on, its service is the token's, and the machine has what it
    /// needs.
    fn offered(&self, tool: &Tool) -> bool {
        offered_by(&self.state, &self.token, &self.policy, tool)
    }

    /// The file `target` names, as the token's file in the store.
    async fn input_of(&self, target: &str, kinds: &[Kind]) -> Result<Input, Failure> {
        let id = bare_id(target);
        if id.is_empty() {
            return Err(Failure::retryable("target に chat:<id> を渡してください"));
        }
        if self.files.find(0, id).ok().flatten().is_none() {
            return Err(Failure::retryable(format!("chat:{id} が見つかりません")));
        }
        let input = Input::stored(&self.state, &self.files.holder, id).await.map_err(|_| Failure::retryable(format!("chat:{id} は、まだ保存されていないか、読めません")))?;
        input.must_be(kinds).map_err(|_| Failure::fatal(format!("chat:{id} は、このツールが扱う種類のファイルではありません")))?;
        Ok(input)
    }

    async fn transcript(&self, args: &Value) -> Result<String, Failure> {
        let input = self.input_of(field_str(args, "target").unwrap_or_default(), &[Kind::Audio, Kind::Video]).await?;
        let call = Call::begin(&self.state, &self.token, &HeaderMap::new(), Wanted::of(ServiceKind::Whisper)).await.map_err(Failure::of_api)?;
        let key = format!("{}:{}", input.sha256, call.row_id);
        let remembered = self.state.files.memo_get(&call.owner, "transcription", &key).await.and_then(|note| serde_json::from_value::<TranscriptionResult>(note).ok());
        let made = match remembered {
            Some(made) => made,
            None => {
                let _turn = call.engage(&self.state, ENGINE_WAIT).await.map_err(Failure::of_api)?;
                let service = AiService::for_row(self.state.serving.http.ai.clone(), &call.row);
                let made: TranscriptionResult = service.transcribe(&input.path, &input.sent_as("audio"), TRANSCRIBE_TIMEOUT).await.map_err(|error| {
                    tracing::warn!(row = %call.row_id, error = %error.chars().take(200).collect::<String>(), "a transcription failed");
                    Failure::retryable("文字起こしに失敗しました")
                })?;
                self.state.files.memo_put(&call.owner, &self.token.policy, "transcription", &key, &serde_json::to_value(&made).unwrap_or(Value::Null)).await;
                made
            }
        };
        let clock = |seconds: f64| format!("{:02}:{:02}", seconds.max(0.0) as u64 / 60, seconds.max(0.0) as u64 % 60);
        let lines: Vec<String> = made.chunks.iter().map(|chunk| format!("[{}] {}", clock(chunk.start), chunk.text.trim())).collect();
        let body = if lines.is_empty() { made.text.trim().to_string() } else { lines.join("\n") };
        Ok(ai_harness::text::trim_text(&body, TRANSCRIPT_CHARS))
    }

    /// One run of ffmpeg on the stored file `input`, into a new file of the
    /// store's temporary directory: the converter launcher gives it the input and
    /// the output as descriptors, a user of its own, and no network.
    async fn ffmpeg(&self, input: &Input, before_input: &[String], after_input: &[String], format: &str, dest: &std::path::Path) -> Result<(), Failure> {
        let fail = |what: &str| {
            tracing::warn!(what, "ffmpeg did not make the file a tool asked for");
            Failure::retryable("変換に失敗しました")
        };
        let Some(format_args) = ai_router_core::ffmpeg::output_format_args(format) else {
            return Err(Failure::fatal("その形式には変換できません"));
        };
        let file = ai_router_core::converter::create_output(dest).map_err(|_| fail("create"))?;
        let mut command = ai_router_core::ffmpeg::ffmpeg();
        command.args(["-hide_banner", "-loglevel", "error", "-nostats", "-nostdin"]);
        command.args(before_input);
        command.ffmpeg_input(&input.path);
        command.args(after_input);
        command.ffmpeg_output(&file, format_args);
        let output = command.run_media(FFMPEG_TIMEOUT, ai_router_core::arbiter::media::MediaJobClass::ConvertMedia).await.map_err(|_| fail("run"))?;
        if !output.status.success() || std::fs::metadata(dest).map(|meta| meta.len() == 0).unwrap_or(true) {
            return Err(fail("exit"));
        }
        Ok(())
    }

    /// A file ffmpeg made, kept for the token and named to the model.
    pub(super) async fn keep_made(&self, path: std::path::PathBuf, name: &str, kind: Kind, mime: &str) -> Result<crate::files::FileRecord, Failure> {
        match self.state.files.adopt_output(&self.files.holder, &self.token.policy, path.clone(), name, kind, mime, None).await {
            Ok(record) => {
                self.files.produced(&record.id);
                Ok(record)
            }
            Err(error) => {
                let _ = tokio::fs::remove_file(&path).await;
                Err(Failure::retryable(format!("作ったファイルを置けませんでした ({})", error.code())))
            }
        }
    }

    async fn convert(&self, args: &Value) -> Result<String, Failure> {
        let format = field_str(args, "format").unwrap_or_default().trim().to_ascii_lowercase();
        let Some((_, kind, mime)) = CONVERT_FORMATS.iter().find(|(name, ..)| *name == format) else {
            return Err(Failure::retryable(format!("形式は {} のどれかです", CONVERT_FORMATS.iter().map(|(name, ..)| *name).collect::<Vec<_>>().join(", "))));
        };
        let input = self.input_of(field_str(args, "target").unwrap_or_default(), &[Kind::Audio, Kind::Video, Kind::Image]).await?;
        let dest = self.state.files.temp_path().map_err(|_| Failure::fatal("仮置きの場所がありません"))?;
        // A sound from a video is its sound track; a still from a video is its first frame.
        let after: Vec<String> = match kind {
            Kind::Audio => ["-vn", "-sn", "-dn"].map(String::from).to_vec(),
            Kind::Image => ["-frames:v", "1", "-an", "-sn", "-dn"].map(String::from).to_vec(),
            _ => Vec::new(),
        };
        if let Err(failure) = self.ffmpeg(&input, &[], &after, &format, &dest).await {
            let _ = tokio::fs::remove_file(&dest).await;
            return Err(failure);
        }
        let stem = input.name.rsplit_once('.').map_or(input.name.as_str(), |(stem, _)| stem);
        let record = self.keep_made(dest, &format!("{stem}.{format}"), *kind, mime).await?;
        Ok(format!("作ったファイル:\n- {} ({}, {} bytes) {}", record.name, record.mime, record.bytes, reference(&record.id)))
    }

    /// Frames of a video at the times asked, as JPEG files of the token, and
    /// the same pictures for the model to be shown.
    async fn frames(&self, args: &Value) -> Result<(String, Vec<String>), Failure> {
        use base64::Engine;
        let times: Vec<f64> = args.get("times").and_then(Value::as_array).map(|times| times.iter().filter_map(Value::as_f64).filter(|time| time.is_finite() && *time >= 0.0).collect()).unwrap_or_default();
        if times.is_empty() || times.len() > FRAMES_MAX {
            return Err(Failure::retryable(format!("times は 0 秒以上の時刻を 1 から {FRAMES_MAX} 個")));
        }
        let input = self.input_of(field_str(args, "target").unwrap_or_default(), &[Kind::Video]).await?;
        let (mut lines, mut shown) = (vec!["切り出したフレーム:".to_string()], Vec::new());
        for time in times {
            let dest = self.state.files.temp_path().map_err(|_| Failure::fatal("仮置きの場所がありません"))?;
            let before = vec!["-ss".to_string(), format!("{time:.3}")];
            let after = vec!["-frames:v".to_string(), "1".to_string(), "-an".to_string(), "-sn".to_string(), "-dn".to_string(), "-vf".to_string(), format!("scale='min({FRAME_EDGE},iw)':-2")];
            if let Err(failure) = self.ffmpeg(&input, &before, &after, "jpg", &dest).await {
                let _ = tokio::fs::remove_file(&dest).await;
                return Err(failure);
            }
            let bytes = tokio::fs::read(&dest).await.map_err(|_| Failure::fatal("フレームを読めません"))?;
            shown.push(base64::engine::general_purpose::STANDARD.encode(&bytes));
            let record = self.keep_made(dest, &format!("frame-{time:.1}s.jpg"), Kind::Image, "image/jpeg").await?;
            lines.push(format!("- {time:.1} 秒 ({} bytes) {}", record.bytes, reference(&record.id)));
        }
        Ok((lines.join("\n"), shown))
    }

    /// A picture, opened for the model: the copy the child makes of it, upright
    /// and no larger than the model is shown, in the answer's images.
    async fn view(&self, args: &Value) -> Result<(String, Vec<String>), Failure> {
        use base64::Engine;
        let input = self.input_of(field_str(args, "target").unwrap_or_default(), &[Kind::Image]).await?;
        let pictures = RouterPictures { pictures: Some((self.state.serving.upscale.clone(), self.state.files.clone())) };
        let bytes = input.read(32 << 20).await.map_err(|_| Failure::fatal("画像が大きすぎます"))?;
        let copy = ImageCopies::copy_bytes(&pictures, bytes, &input.mime).await.map_err(Failure::retryable)?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(&copy.bytes);
        Ok((format!("画像を開きました: {} ({}, {} bytes)", input.name, input.mime, input.bytes), vec![encoded]))
    }

    /// Pictures made as `POST /v1/images/generations` makes them, kept for the
    /// token as files (`response_format: url`).
    async fn pictures(&self, args: &Value) -> Result<String, Failure> {
        let mut request = json!({"prompt": field_str(args, "prompt").unwrap_or_default(), "response_format": "url", "priority": "interactive"});
        for (key, wire) in [("negative_prompt", "negative_prompt"), ("n", "n"), ("size", "size")] {
            if let Some(value) = args.get(key).filter(|value| !value.is_null()) {
                request[wire] = value.clone();
            }
        }
        let made = crate::image_api::generations(AxumState(self.state.clone()), Extension(Principal(self.token.clone())), HeaderMap::new(), Bytes::from(request.to_string())).await.map_err(Failure::of_api)?;
        let bytes = axum::body::to_bytes(made.into_body(), 1 << 20).await.map_err(|_| Failure::fatal("画像を作れませんでした"))?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| Failure::fatal("画像を作れませんでした"))?;
        let mut lines = vec!["作ったファイル:".to_string()];
        for entry in body["data"].as_array().into_iter().flatten() {
            if let Some(id) = entry["file_id"].as_str() {
                self.files.produced(id);
                lines.push(format!("- 画像 (image/png) {}", reference(id)));
            }
        }
        Ok(lines.join("\n"))
    }

    /// A job made as `POST /v1/jobs` makes it, waited for. The files it made
    /// are the token's, and are told as `chat:<id>`.
    async fn job(&self, kind: &str, input: Option<&str>, params: Value) -> Result<String, Failure> {
        let mut request = json!({"kind": kind, "params": params, "priority": "interactive"});
        if let Some(id) = input {
            request["input"] = json!({"file_id": bare_id(id)});
        }
        let created = crate::job_api::create(AxumState(self.state.clone()), Extension(Principal(self.token.clone())), HeaderMap::new(), Bytes::from(request.to_string())).await;
        let response = match created {
            Ok(response) => response,
            Err(error) => return Err(Failure::of_api(error)),
        };
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await.map_err(|_| Failure::fatal("ジョブを作れませんでした"))?;
        let record: Value = serde_json::from_slice(&bytes).map_err(|_| Failure::fatal("ジョブを作れませんでした"))?;
        let id = record["id"].as_str().unwrap_or_default().to_string();
        // A call that is dropped (the turn was stopped) takes the job with it.
        let guard = JobGuard { state: self.state.clone(), owner: crate::files::owner_of(&self.token), id: id.clone(), done: false };
        let mut guard = guard;
        let started = std::time::Instant::now();
        loop {
            let (db, owner, job_id) = (self.state.db.clone(), guard.owner.clone(), id.clone());
            let found = db.run(move |db| jobs::get(db, &owner, &job_id)).await.ok().flatten();
            match found {
                Some(job) if job.state == State::Done => {
                    guard.done = true;
                    return Ok(self.told(&job.outputs, &job.warnings));
                }
                Some(job) if job.state == State::Failed => {
                    guard.done = true;
                    let code = job.error.unwrap_or_else(|| "failed".to_string());
                    return Err(Failure::retryable(format!("ジョブが失敗しました ({code})")));
                }
                None => return Err(Failure::fatal("ジョブが見つかりません")),
                _ => {}
            }
            if started.elapsed() > JOB_TIMEOUT {
                return Err(Failure::fatal("ジョブが時間内に終わりませんでした"));
            }
            tokio::time::sleep(JOB_POLL).await;
        }
    }

    /// What the model is told of the files a job made.
    fn told(&self, outputs: &[Output], warnings: &[String]) -> String {
        let mut lines = vec!["作ったファイル:".to_string()];
        for output in outputs {
            lines.push(format!("- {} ({}, {} bytes) {}", output.name, output.mime_type, output.bytes, reference(&output.file_id)));
            self.files.produced(&output.file_id);
        }
        for warning in warnings {
            lines.push(format!("注意: {warning}"));
        }
        lines.join("\n")
    }
}

/// Deletes the job when its wait is dropped before it ended, so a stopped turn
/// leaves no engine busy with what nobody waits for.
struct JobGuard {
    state: AppState,
    owner: String,
    id: String,
    done: bool,
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        self.state.jobs.stop(&self.id);
        let (db, owner, id) = (self.state.db.clone(), self.owner.clone(), self.id.clone());
        tokio::spawn(async move {
            let _ = db.run(move |db| jobs::delete(db, &owner, &id)).await;
        });
    }
}

/// Why a tool did not do what it was asked, and whether another try may.
pub(super) struct Failure {
    message: String,
    retryable: bool,
}

impl Failure {
    pub(super) fn retryable(message: impl Into<String>) -> Self {
        Self { message: message.into(), retryable: true }
    }

    pub(super) fn fatal(message: impl Into<String>) -> Self {
        Self { message: message.into(), retryable: false }
    }

    /// What the router's own API said, as the model reads it: the code, and
    /// whether trying again later may do.
    fn of_api(error: crate::api::ApiError) -> Self {
        let waits = matches!(error.status(), StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE | StatusCode::BAD_GATEWAY);
        Self { message: format!("できませんでした ({})", error.code()), retryable: waits || error.status() == StatusCode::BAD_REQUEST }
    }
}

#[async_trait::async_trait]
impl HostTools for RouterMedia {
    fn id(&self) -> &str {
        ROUTER
    }

    fn in_process(&self) -> bool {
        true
    }

    fn tools(&self) -> Vec<HostToolSpec> {
        let settings = ai_harness::TurnSettings::default();
        tools()
            .into_iter()
            .filter(|tool| self.offered(tool))
            .map(|tool| {
                let def = (tool.spec.definition)(&Offer::new(&settings, &NoLiveness(self.state.turns.deployment.as_ref()), &[]));
                HostToolSpec {
                    reads: tool.spec.class == ToolClass::Read,
                    defer: tool.spec.defer,
                    display: None,
                    approval: outbound_approval(tool.spec.name),
                    preview: outbound_approval(tool.spec.name) != HostApproval::None,
                    ..HostToolSpec::new(def.name, def.description, def.parameters)
                }
            })
            .collect()
    }

    async fn call(&self, call: HostToolCall) -> HostToolOutcome {
        let Some(tool) = tools().into_iter().find(|tool| tool.spec.name == call.name) else {
            return HostToolOutcome::failed(format!("Unknown tool: {}", call.name), false);
        };
        // The policy again, now: a tool the turn does not offer does not run.
        if !self.offered(&tool) {
            return HostToolOutcome::failed(format!("{} は方針で使えません", call.name), false);
        }
        // The card of a tool that reaches a site: what goes out, before it goes.
        if call.phase == HostPhase::Preview {
            return outbound_card(&call);
        }
        let args = &call.arguments;
        let target = field_str(args, "target").unwrap_or_default().to_string();
        if call.name == FRAMES {
            return match self.frames(args).await {
                Ok((content, images)) => HostToolOutcome::Done { content, summary: None, sources: Vec::new(), images, data: None },
                Err(failure) => HostToolOutcome::failed(failure.message, failure.retryable),
            };
        }
        if call.name == VIEW {
            return match self.view(args).await {
                Ok((content, images)) => HostToolOutcome::Done { content, summary: None, sources: Vec::new(), images, data: None },
                Err(failure) => HostToolOutcome::failed(failure.message, failure.retryable),
            };
        }
        let ran = match call.name.as_str() {
            TRANSCRIPT => self.transcript(args).await,
            YT_INFO => self.yt_info(args).await,
            YT_SEARCH => self.yt_search(args).await,
            YT_DOWNLOAD => self.yt_download(args).await,
            IMAGE => self.pictures(args).await,
            CONVERT => self.convert(args).await,
            UPSCALE => {
                let params = json!({"upscale_model": field_str(args, "upscale_model")}).as_object().map(|fields| fields.iter().filter(|(_, value)| !value.is_null()).map(|(key, value)| (key.clone(), value.clone())).collect()).unwrap_or_default();
                self.job("upscale", Some(&target), Value::Object(params)).await
            }
            SEPARATE => {
                let mut params = serde_json::Map::new();
                if let Some(stems) = args.get("stems").filter(|stems| stems.is_array()) {
                    params.insert("stems".to_string(), stems.clone());
                }
                self.job("separation", Some(&target), Value::Object(params)).await
            }
            MUSIC => {
                let mut params = serde_json::Map::new();
                for key in ["tags", "lyrics", "duration"] {
                    if let Some(value) = args.get(key).filter(|value| !value.is_null()) {
                        params.insert(key.to_string(), value.clone());
                    }
                }
                self.job("music", None, Value::Object(params)).await
            }
            COVER => self.job("cover", Some(&target), json!({"tags": field_str(args, "tags").unwrap_or_default(), "lyrics": field_str(args, "lyrics").unwrap_or_default()})).await,
            _ => Err(Failure::fatal("Unknown tool")),
        };
        match ran {
            Ok(content) => HostToolOutcome::done(content),
            Err(failure) => HostToolOutcome::failed(failure.message, failure.retryable),
        }
    }
}

/// The kind of the card of a tool that reaches a site (yt-dlp).
pub const OUTBOUND_KIND: &str = "yt_dlp";

/// When a call of `name` is a card: yt-dlp sends the model's URL or search
/// words to a site, so it is held as `http_request` and `web_search` are. A
/// lookup or a search is a card once the conversation has read something (what
/// it read may be in the URL or the words), a download is a card every time.
fn outbound_approval(name: &str) -> HostApproval {
    match name {
        YT_INFO | YT_SEARCH => HostApproval::AfterRead,
        YT_DOWNLOAD => HostApproval::Always,
        _ => HostApproval::None,
    }
}

/// The card of a call of a yt-dlp tool (`Preview`): the destination and what
/// is sent, and the key "always allow" is kept by (the tool and the site, or
/// the tool and the search source), so a click for one site lets no other
/// through.
fn outbound_card(call: &HostToolCall) -> HostToolOutcome {
    let args = &call.arguments;
    let (target, scope, summary) = if call.name == YT_SEARCH {
        let source = field_str(args, "search_source").map(str::trim).filter(|source| !source.is_empty()).unwrap_or("ytsearch").to_string();
        let query = ai_harness::text::trim_text(&ai_harness::text::normalize_whitespace(field_str(args, "query").unwrap_or_default()), 300);
        (query.clone(), source.clone(), format!("動画サイトの検索 ({source}) に、検索語を送ります: {query}"))
    } else {
        let url = match parse_http_url(field_str(args, "url").unwrap_or_default(), "url") {
            Ok(url) => url,
            Err(message) => return HostToolOutcome::failed(message, true),
        };
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        let shown = ai_harness::text::trim_text(url.as_str(), 300);
        let summary = if call.name == YT_DOWNLOAD { format!("{host} の動画をダウンロードして、ファイルにします: {shown}") } else { format!("{host} へ URL を送って、動画の情報を調べます: {shown}") };
        (shown, host, summary)
    };
    let key = format!("{}:{scope}", call.name);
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

/// A register of what answers for the definitions, which say nothing of it.
struct NoLiveness<'a>(&'a ai_harness::FixedDeployment);

impl ai_router_core::row_choice::RowLiveness for NoLiveness<'_> {
    fn answers(&self, _: &str, _: &str) -> bool {
        true
    }
}

impl Reachability for NoLiveness<'_> {
    fn deployment(&self) -> &dyn Deployment {
        self.0
    }

    fn music_capabilities(&self, _: &str, _: &str) -> Option<ai_router_core::ai_service_client::music::MusicCapabilities> {
        None
    }
}
