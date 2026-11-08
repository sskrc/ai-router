//! The chat server's own tools (chat-product-split-2026-11-07.md section 3, C3):
//! what a turn does with the sound and the pictures of the conversation's files,
//! what it makes (pictures, songs), and yt-dlp (`ytdlp`). Copied from AI-Router's
//! turn API (`router/src/turns/media.rs`, which stays until A1) and made the
//! chat's: they are built-in tools of the four steps of section 3 (their
//! providers `builtin:media`, `builtin:generate`, `builtin:web`), and the work of
//! the models is AI-Router's, asked through its public API alone
//! (`services::RouterSide`: `/v1/audio/transcriptions`, `/v1/images/generations`,
//! `/v1/jobs`, `/v1/files`). A conversion and the frames of a video are ffmpeg's,
//! run here as a converter (a user of its own, no network, the input as a
//! descriptor).
//!
//! - **Offered** only when every step lets it: the machine (the switch of its row:
//!   AI-Router says the turn's AI-Router token may use the service and it answers,
//!   `router_offers`; and [`Needs`]: the engine, AI-Router's room for files, yt-dlp
//!   switched on, the child that copies pictures, the holder's room for what it
//!   makes), then the token, the short token and the request (`ToolSpec::refusal`
//!   with the turn's policy). A call is asked the same again when it runs, a
//!   card's too ([`ChatMedia::refusal`]).
//! - **Files.** A tool takes the conversation's file by `chat:<id>`, the holder's
//!   alone (`TurnFiles::input`), and what it makes is the holder's file, taken in
//!   from a file of the store's temporary directory without being read into
//!   memory (`TurnFiles::scratch`, `keep`), named to the model by `chat:<id>`, shown
//!   on its line (`generated`) and told in the turn's `files`.
//! - **Limits.** What a tool makes is held to the holder's room and one file's
//!   limit while it is written: ffmpeg is told (`-fs`) and watched, a job's output
//!   is refused past it as it comes. The media programs run a few at once
//!   (`Turns::media_run`) and for a time ([`FFMPEG_TIMEOUT`]); a job is waited for
//!   an hour (`services::JOB_TIMEOUT`). A stopped turn drops what runs: the
//!   programs are killed, AI-Router's job and the files lent to it removed.
//! - **What is said.** The model reads codes and the tools' own words: no address,
//!   and nothing of AI-Router's messages. Nothing of a file, a URL or a search's
//!   words is logged.

use super::ports::{ChatReach, Scratch, TurnFiles};
use super::services::{RouterFailure, RouterSide};
use super::Turns;
use crate::files::{FileRecord, Kind};
use ai_contract::ai_services::{Family, ServiceKind};
use ai_harness::text::trim_text;
use ai_harness::tool_policy::ToolProvider as P;
use ai_harness::*;
use ai_router_client::jobs::{Job, JobKind, JobRequest};
use ai_router_client::services::ImageRequest;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The id the server's own tools go by (the cards of yt-dlp name it).
pub const OWN: &str = "chat";

pub const TRANSCRIPT: &str = "media_transcript";
pub const VIEW: &str = "view_image";
pub const FRAMES: &str = "video_frames";
pub const CONVERT: &str = "ffmpeg_convert";
pub const UPSCALE: &str = "image_upscale";
pub const SEPARATE: &str = "separate_audio";
pub const IMAGE: &str = "generate_image";
pub const MUSIC: &str = "generate_music";
pub const MUSIC_TURBO: &str = "generate_music_turbo";
pub const COVER: &str = "cover_music";
pub const YT_INFO: &str = "yt_dlp_info";
pub const YT_SEARCH: &str = "yt_dlp_search";
pub const YT_DOWNLOAD: &str = "yt_dlp_download";
pub const YT_DOWNLOAD_SEARCH: &str = "yt_dlp_download_search";

/// How much of a transcript is told to the model.
const TRANSCRIPT_CHARS: usize = 16_000;
/// The largest picture `view_image` opens.
const VIEW_MAX_BYTES: u64 = 32 << 20;
/// How long ffmpeg may take on a file, and how many frames one call cuts.
pub const FFMPEG_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const FRAMES_MAX: usize = 6;
const FRAME_EDGE: u32 = 1024;
/// How many pictures one call makes at most.
const PICTURES_MAX: u32 = 4;
/// How often a running program's output is looked at against its room.
pub const WATCH_EVERY: Duration = Duration::from_millis(200);

/// The engines (the endpoint table's services) a song is made by: the songs of
/// `generate_music` are `music-gen`'s, those of `generate_music_turbo` and the
/// covers YuE2-Turbo's.
const MUSIC_GEN: &str = "music-gen";
const YUE2_TURBO: &str = "yue2-turbo";

/// The formats a conversion makes: the name, the kind of file it is, its type,
/// and the muxer ffmpeg writes it with (the output is a descriptor, which has no
/// extension to pick one by). The muxers are a copy of `output_format_args` of
/// AI-Router's `core/src/ffmpeg.rs` (the list of the copies that may drift apart,
/// repo-split-2026-11-02.md): both write every target through a descriptor in a
/// test of their own (`every_conversion_target_is_written_through_a_descriptor`).
const CONVERT_FORMATS: [(&str, Kind, &str, &[&str]); 12] = [
    ("mp4", Kind::Video, "video/mp4", &["-f", "mp4"]),
    ("webm", Kind::Video, "video/webm", &["-f", "webm"]),
    ("mkv", Kind::Video, "video/x-matroska", &["-f", "matroska"]),
    ("gif", Kind::Image, "image/gif", &["-f", "gif"]),
    ("webp", Kind::Image, "image/webp", &["-f", "webp"]),
    ("jpg", Kind::Image, "image/jpeg", &["-f", "image2pipe", "-c:v", "mjpeg"]),
    ("png", Kind::Image, "image/png", &["-f", "image2pipe", "-c:v", "png"]),
    ("mp3", Kind::Audio, "audio/mpeg", &["-f", "mp3"]),
    ("m4a", Kind::Audio, "audio/mp4", &["-f", "ipod"]),
    ("opus", Kind::Audio, "audio/ogg", &["-f", "opus"]),
    ("wav", Kind::Audio, "audio/wav", &["-f", "wav"]),
    ("flac", Kind::Audio, "audio/flac", &["-f", "flac"]),
];

// ------------------------------------------------------------------ definitions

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

fn def_frames(_: &Offer) -> ToolDef {
    tool_def(
        FRAMES,
        "動画の指定した時刻のフレームを画像として切り出し、モデルに見せます (画像を読めるモデルだけ)。画像のファイルも作ります。",
        target_schema(json!({"times": {"type": "array", "items": {"type": "number"}, "description": "切り出す時刻 (秒)。最大 6 つ。"}}), &["times"]),
    )
}

fn def_convert(_: &Offer) -> ToolDef {
    tool_def(
        CONVERT,
        "音声・動画・画像を別の形式に変換し、新しいファイルを作ります。作ったファイルは chat:<id> で返ります。",
        target_schema(json!({"format": {"type": "string", "enum": CONVERT_FORMATS.iter().map(|(name, ..)| *name).collect::<Vec<_>>(), "description": "変換先の形式。"}}), &["format"]),
    )
}

fn def_upscale(_: &Offer) -> ToolDef {
    tool_def(UPSCALE, "画像を高解像度化し、新しいファイルを作ります。作ったファイルは chat:<id> で返ります。", target_schema(json!({"upscale_model": {"type": "string", "description": "高解像度化のモデル (省略可)。"}}), &[]))
}

fn def_separate(_: &Offer) -> ToolDef {
    tool_def(SEPARATE, "音声や動画の音を、声と伴奏などの音源に分け、新しいファイルを作ります。作ったファイルは chat:<id> で返ります。", target_schema(json!({"stems": {"type": "array", "items": {"type": "string"}, "description": "取り出す音源の名前 (省略可)。"}}), &[]))
}

fn def_image(_: &Offer) -> ToolDef {
    tool_def(
        IMAGE,
        "画像を生成し、画像のファイルを作ります。作ったファイルは chat:<id> で返ります。",
        object_schema(
            json!({
                "prompt": {"type": "string", "description": "作りたい画像の説明。"},
                "negative_prompt": {"type": "string", "description": "入れたくないもの (省略可)。"},
                "n": {"type": "integer", "minimum": 1, "maximum": PICTURES_MAX, "description": "枚数 (省略すると 1)。"},
                "size": {"type": "string", "description": "大きさ。`幅x高さ` (例: 1024x1024)。省略可。"},
            }),
            &["prompt"],
        ),
    )
}

fn music_properties() -> Value {
    json!({
        "tags": {"type": "string", "description": "曲の雰囲気やジャンルを表す語 (英語、コンマ区切り)。"},
        "lyrics": {"type": "string", "description": "歌詞 (省略すると、歌なしの曲)。"},
        "duration": {"type": "integer", "description": "長さ (秒)。エンジンが決めるなら省く。"},
    })
}

fn def_music(_: &Offer) -> ToolDef {
    tool_def(MUSIC, "曲を作り、音声のファイル (と楽譜) を作ります。作ったファイルは chat:<id> で返ります。", object_schema(music_properties(), &["tags"]))
}

fn def_music_turbo(_: &Offer) -> ToolDef {
    let mut properties = music_properties();
    if let Some(fields) = properties.as_object_mut() {
        fields.insert("candidates".to_string(), json!({"type": "integer", "minimum": 1, "maximum": 2, "description": "作る本数 (1 か 2。省略すると 1)。"}));
        fields.insert("seed".to_string(), json!({"type": "integer", "minimum": 0, "description": "同じ曲を作り直すときの種 (省略可)。"}));
    }
    tool_def(MUSIC_TURBO, "YuE2-Turbo で曲を作り、音声のファイル (と楽譜) を作ります。2 本作って選ぶこともできます。作ったファイルは chat:<id> で返ります。", object_schema(properties, &["tags"]))
}

fn def_cover(_: &Offer) -> ToolDef {
    tool_def(COVER, "音声や動画の旋律を元に、歌詞とスタイルを入れ替えたカバーを作ります。作ったファイルは chat:<id> で返ります。", target_schema(json!({"tags": {"type": "string"}, "lyrics": {"type": "string"}}), &["tags", "lyrics"]))
}

fn def_yt_info(_: &Offer) -> ToolDef {
    tool_def(YT_INFO, "動画のページ (YouTube など) のタイトル・投稿者・長さ・説明を調べます。url に公開の http/https の URL を渡します。", object_schema(json!({"url": {"type": "string"}}), &["url"]))
}

fn search_properties() -> Value {
    json!({
        "query": {"type": "string", "description": "検索語。"},
        "search_source": {"type": "string", "enum": super::ytdlp::SEARCH_PREFIXES, "description": "検索するサイト (省略すると ytsearch)。"},
    })
}

fn def_yt_search(_: &Offer) -> ToolDef {
    let mut properties = search_properties();
    if let Some(fields) = properties.as_object_mut() {
        fields.insert("limit".to_string(), json!({"type": "integer", "minimum": 1, "maximum": 20, "description": "件数 (1 から 20、省略すると 5)。"}));
    }
    tool_def(YT_SEARCH, "動画サイトの検索で、動画を探します。", object_schema(properties, &["query"]))
}

fn kind_property() -> Value {
    json!({"type": "string", "enum": ["video", "audio"], "description": "音声だけなら audio。省略すると video。"})
}

fn def_yt_download(_: &Offer) -> ToolDef {
    tool_def(
        YT_DOWNLOAD,
        "動画 (または音声だけ) をダウンロードして、ファイルを作ります。作ったファイルは chat:<id> で返ります。",
        object_schema(json!({"url": {"type": "string"}, "kind": kind_property()}), &["url"]),
    )
}

fn def_yt_download_search(_: &Offer) -> ToolDef {
    let mut properties = search_properties();
    if let Some(fields) = properties.as_object_mut() {
        fields.insert("kind".to_string(), kind_property());
    }
    tool_def(YT_DOWNLOAD_SEARCH, "動画サイトを検索し、最初に見つかった動画 (または音声だけ) をダウンロードして、ファイルを作ります。作ったファイルは chat:<id> で返ります。", object_schema(properties, &["query"]))
}

// ------------------------------------------------------------------ the table

/// The error of a tool whose AI-Router service the turn's AI-Router token may not
/// use now (a card made before, clicked after).
fn not_on_router(tool: &str) -> ToolError {
    ToolError::final_error(format!("{tool} は、この会話の AI-Router では今使えません"))
}

const WHISPER: Switch = Switch::new(|offer| router_offers(offer, ServiceKind::Whisper), not_on_router);
const UPSCALER: Switch = Switch::new(|offer| router_offers(offer, ServiceKind::Upscale), not_on_router);
const SEPARATION: Switch = Switch::new(|offer| router_offers(offer, ServiceKind::Separation), not_on_router);
const IMAGE_GEN: Switch = Switch::new(|offer| router_offers(offer, ServiceKind::ImageGen), not_on_router);
const SONGS: Switch = Switch::new(|offer| router_offers(offer, ServiceKind::Music), not_on_router);

/// What a tool needs of the machine and of AI-Router besides the switch of its
/// row (which says AI-Router's service) and the policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// AI-Router: the service it calls (what its row's switch asks of AI-Router),
    /// the engine (`music-gen`, `yue2-turbo`) when one makes it, and room for
    /// files in AI-Router's store when its input or output goes there.
    Router { service: ServiceKind, engine: Option<&'static str>, files: bool },
    /// ffmpeg, run here as a confined converter.
    Ffmpeg,
    /// The child that makes the copy of a picture a model is shown.
    Pictures,
    /// yt-dlp, switched on by the operator (`[turns] yt_dlp`), run as a confined converter.
    YtDlp,
}

/// One of the server's own tools: its row for the loop, what it needs, and
/// whether it makes files (not offered to a holder with no room).
pub struct Tool {
    pub spec: ToolSpec,
    pub needs: Needs,
    pub makes_files: bool,
}

/// The server's own tools, in the order they are offered.
pub fn table() -> Vec<Tool> {
    use ToolClass::*;
    let read = |name, provider, switch: Switch, definition: fn(&Offer) -> ToolDef, args: &'static [&'static str]| ToolSpec { defer: true, heavy: true, ..row(name, provider, Read, switch, definition, Detail::Args(args), Sources::Dropped) };
    let make = |name, provider, switch: Switch, definition: fn(&Offer) -> ToolDef, args: &'static [&'static str], job: ToolJob| ToolSpec {
        defer: true,
        heavy: true,
        shown_whole: true,
        job: Some(job),
        ..row(name, provider, Bookkeeping, switch, definition, Detail::Args(args), Sources::Dropped)
    };
    // yt-dlp sends the model's URL or words to a site: the cards of `outbound_approval`.
    let outbound = |name, definition: fn(&Offer) -> ToolDef, args: &'static [&'static str]| ToolSpec {
        defer: true,
        heavy: true,
        shown_whole: true,
        job: Some(ToolJob::YtDlp),
        ..row(name, P::Web, Outbound, Switch::ALWAYS, definition, Detail::Args(args), Sources::Dropped)
    };
    let router = |service, engine, files| Needs::Router { service, engine, files };
    // A tool given one of the conversation's files makes a file of it: a read of it.
    let reading = |spec: ToolSpec| ToolSpec { reads_args: &["target"], ..spec };
    vec![
        Tool { spec: read(TRANSCRIPT, P::Media, WHISPER, def_transcript, &["target"]), needs: router(ServiceKind::Whisper, None, true), makes_files: false },
        Tool { spec: read(VIEW, P::Media, Switch::ALWAYS, def_view, &["target"]), needs: Needs::Pictures, makes_files: false },
        Tool { spec: read(FRAMES, P::Media, Switch::ALWAYS, def_frames, &["target"]), needs: Needs::Ffmpeg, makes_files: true },
        Tool { spec: reading(make(CONVERT, P::Media, Switch::ALWAYS, def_convert, &["target", "format"], ToolJob::Conversion)), needs: Needs::Ffmpeg, makes_files: true },
        Tool { spec: reading(make(UPSCALE, P::Media, UPSCALER, def_upscale, &["target"], ToolJob::Upscale)), needs: router(ServiceKind::Upscale, None, true), makes_files: true },
        Tool { spec: reading(make(SEPARATE, P::Media, SEPARATION, def_separate, &["target"], ToolJob::Separation)), needs: router(ServiceKind::Separation, None, true), makes_files: true },
        // The pictures come back in the answer: nothing goes through AI-Router's store.
        Tool { spec: make(IMAGE, P::Generate, IMAGE_GEN, def_image, &["prompt"], ToolJob::Generation), needs: router(ServiceKind::ImageGen, None, false), makes_files: true },
        Tool { spec: make(MUSIC, P::Generate, SONGS, def_music, &["tags"], ToolJob::Generation), needs: router(ServiceKind::Music, Some(MUSIC_GEN), true), makes_files: true },
        Tool { spec: make(MUSIC_TURBO, P::Generate, SONGS, def_music_turbo, &["tags"], ToolJob::Generation), needs: router(ServiceKind::Music, Some(YUE2_TURBO), true), makes_files: true },
        Tool { spec: reading(make(COVER, P::Generate, SONGS, def_cover, &["target", "tags"], ToolJob::Generation)), needs: router(ServiceKind::Music, Some(YUE2_TURBO), true), makes_files: true },
        Tool { spec: outbound(YT_INFO, def_yt_info, &["url"]), needs: Needs::YtDlp, makes_files: false },
        Tool { spec: outbound(YT_SEARCH, def_yt_search, &["query"]), needs: Needs::YtDlp, makes_files: false },
        Tool { spec: outbound(YT_DOWNLOAD, def_yt_download, &["url"]), needs: Needs::YtDlp, makes_files: true },
        Tool { spec: outbound(YT_DOWNLOAD_SEARCH, def_yt_download_search, &["query"]), needs: Needs::YtDlp, makes_files: true },
    ]
}

/// The rows of every tool of the server's own (`ToolIndex`), whatever a turn is
/// offered: a turn's `builtin` names them by these, and the policy keeps a call
/// from running.
pub fn specs() -> Vec<ToolSpec> {
    table().into_iter().map(|tool| tool.spec).collect()
}

/// Whether a tool `policy` lets a turn be offered calls one of AI-Router's
/// services: then what AI-Router said the turn's AI-Router token may use is read.
pub fn asks_router(policy: &ai_harness::tool_policy::ToolPolicy) -> bool {
    table().iter().any(|tool| matches!(tool.needs, Needs::Router { .. }) && policy.allows(tool.spec.provider.key(), tool.spec.name))
}

/// Whether a tool `policy` lets a turn be offered calls AI-Router's service
/// `kind` (`/v1/capabilities` says the services a token's tools call).
pub fn calls(policy: &ai_harness::tool_policy::ToolPolicy, kind: ServiceKind) -> bool {
    table().iter().any(|tool| matches!(tool.needs, Needs::Router { service, .. } if service == kind) && policy.allows(tool.spec.provider.key(), tool.spec.name))
}

/// Whether `name` is one of the server's own tools: a caller's tool may not take
/// the name, whether or not a turn offers it.
pub fn is_own(name: &str) -> bool {
    table().iter().any(|tool| tool.spec.name == name)
}

/// When a call of `name` is a card: yt-dlp sends the model's URL or words to a
/// site, as `http_request` and `web_search` do. A lookup or a search is a card
/// once the conversation has read something (what it read may be in the URL or
/// the words), a download is a card every time (ai-router-security-review-2026-11-01.md
/// RS-1). The other tools work on the conversation's own files and AI-Router's
/// services, held by the policy and the limits, and are not cards.
fn approval_of(name: &str) -> HostApproval {
    match name {
        YT_INFO | YT_SEARCH => HostApproval::AfterRead,
        YT_DOWNLOAD | YT_DOWNLOAD_SEARCH => HostApproval::Always,
        _ => HostApproval::None,
    }
}

// ------------------------------------------------------------------ a turn's

/// The server's own tools, for one turn: its files, what the machine and AI-Router
/// offer it, and its settings (the policy the token and the request left).
pub struct ChatMedia {
    pub(super) turns: Arc<Turns>,
    pub(super) files: Arc<TurnFiles>,
    reach: Arc<ChatReach>,
    settings: Arc<TurnSettings>,
}

/// Why a tool did not do what it was asked, and whether another try may.
pub struct Failure {
    pub message: String,
    pub retryable: bool,
}

impl Failure {
    pub fn retryable(message: impl Into<String>) -> Self {
        Self { message: message.into(), retryable: true }
    }

    pub fn fatal(message: impl Into<String>) -> Self {
        Self { message: message.into(), retryable: false }
    }

    fn router(failure: RouterFailure) -> Self {
        Self { message: failure.told(), retryable: failure.temporary }
    }

    fn kept(error: crate::files::FileError) -> Self {
        Self::fatal(format!("作ったファイルを置けませんでした ({})", error.code()))
    }
}

/// What a tool did: what the model reads, the pictures it is shown, and the files
/// made (shown on the call's line).
pub struct Made {
    pub content: String,
    pub images: Vec<String>,
    pub kept: Vec<FileRecord>,
}

impl Made {
    pub(super) fn said(content: impl Into<String>) -> Self {
        Self { content: content.into(), images: Vec::new(), kept: Vec::new() }
    }

    /// The files made, as the model reads them, and how many things AI-Router said
    /// of what it made (a song cut at its limit). Its words are not passed on: they
    /// are AI-Router's sentences, not codes (what a tool tells the model of
    /// AI-Router is its codes alone).
    pub(super) fn of_files(kept: Vec<FileRecord>, warnings: usize) -> Self {
        let mut lines = vec!["作ったファイル:".to_string()];
        lines.extend(kept.iter().map(|record| format!("- {} ({}, {} bytes) {}", Value::from(record.name.as_str()), record.mime, record.bytes, reference(&record.id))));
        if warnings > 0 {
            lines.push(format!("注意: AI-Router は、作ったものについて {warnings} 件の注意を付けました (曲が長さの上限で切れた、楽譜が読めなかった、など)。"));
        }
        Self { content: lines.join("\n"), images: Vec::new(), kept }
    }
}

impl ChatMedia {
    pub fn new(turns: Arc<Turns>, files: Arc<TurnFiles>, reach: Arc<ChatReach>, settings: Arc<TurnSettings>) -> Self {
        Self { turns, files, reach, settings }
    }

    fn router(&self) -> Result<&RouterSide, Failure> {
        self.reach.router.as_deref().ok_or_else(|| Failure::fatal("この会話には AI-Router がありません"))
    }

    /// Whether the machine and AI-Router have what `tool` needs, besides its switch.
    fn has(&self, tool: &Tool) -> bool {
        let needs = match tool.needs {
            Needs::Router { engine, files, .. } => self.reach.router.as_ref().is_some_and(|router| engine.is_none_or(|engine| router.engine_answers(engine)) && (!files || router.keeps_files())),
            // A program that reads what it is given, or fetches from anywhere, runs only
            // where it can be confined (`Turns::confines_children`).
            Needs::Ffmpeg => self.turns.confines_children,
            Needs::Pictures => self.turns.sees_pictures,
            Needs::YtDlp => self.turns.config.yt_dlp && self.turns.confines_children,
        };
        needs && (!tool.makes_files || self.files.room_for_one() > 0)
    }

    /// Why `tool` is not offered now and does not run: the switch of its row and
    /// the turn's policy (`ToolSpec::refusal`), then what it needs. None: it is.
    fn refusal(&self, tool: &Tool) -> Option<String> {
        let offer = Offer::new(&self.settings, self.reach.as_ref(), &[]);
        if let Some(refused) = tool.spec.refusal(&offer, true) {
            return Some(refused.message);
        }
        (!self.has(tool)).then(|| format!("{} は、この会話では今使えません", tool.spec.name))
    }

    /// The names of the tools a turn is offered, in the table's order.
    pub fn offered(&self) -> Vec<&'static str> {
        table().into_iter().filter(|tool| self.refusal(tool).is_none()).map(|tool| tool.spec.name).collect()
    }

    /// The token's id, whose media places a run takes.
    pub(super) fn token(&self) -> &str {
        &self.files.holder().token
    }

    /// The holder's file `target` names, of one of `kinds`.
    fn input_of(&self, target: &str, kinds: &[Kind]) -> Result<(FileRecord, std::path::PathBuf), Failure> {
        let id = bare_id(target);
        if id.is_empty() {
            return Err(Failure::retryable("target に chat:<id> を渡してください"));
        }
        let shown = trim_text(id, 80);
        let (record, path) = self.files.input(id).ok_or_else(|| Failure::retryable(format!("chat:{shown} が見つかりません")))?;
        if !kinds.contains(&record.kind) {
            return Err(Failure::fatal(format!("chat:{shown} は、このツールが扱う種類のファイルではありません")));
        }
        Ok((record, path))
    }

    /// A file the tool wrote into `scratch`, kept as the holder's.
    pub(super) async fn keep(&self, scratch: Scratch, name: &str, mime: &str, kind: Kind) -> Result<FileRecord, Failure> {
        self.files.keep(scratch, name, mime, kind).await.map_err(Failure::kept)
    }

    pub(super) fn scratch(&self) -> Result<Scratch, Failure> {
        self.files.scratch().map_err(|_| Failure::fatal("作業の置き場がありません"))
    }

    async fn transcript(&self, args: &Value) -> Result<Made, Failure> {
        let (record, path) = self.input_of(field_str(args, "target").unwrap_or_default(), &[Kind::Audio, Kind::Video])?;
        let router = self.router()?;
        let lent = router.lend(&record.name, &path, record.bytes).await.map_err(Failure::router)?;
        let made = router.transcribe(&lent).await.map_err(Failure::router)?;
        drop(lent);
        let clock = |seconds: f64| format!("{:02}:{:02}", seconds.max(0.0) as u64 / 60, seconds.max(0.0) as u64 % 60);
        let lines: Vec<String> = made.segments.iter().map(|part| format!("[{}] {}", clock(part.start), part.text.trim())).collect();
        let body = if lines.is_empty() { made.text.trim().to_string() } else { lines.join("\n") };
        Ok(Made::said(trim_text(&body, TRANSCRIPT_CHARS)))
    }

    /// A picture, opened for the model: the copy the child makes of it, upright and
    /// no larger than a model is shown, never the bytes as they were sent (SC-25).
    async fn view(&self, args: &Value) -> Result<Made, Failure> {
        use base64::Engine;
        let target = field_str(args, "target").unwrap_or_default();
        let (record, _) = self.input_of(target, &[Kind::Image])?;
        let (_, bytes) = self.files.read_input(&record.id, VIEW_MAX_BYTES).await.map_err(|_| Failure::fatal("画像が大きすぎるか、読めません"))?;
        let copy = self.turns.pictures.copy_bytes(bytes, &record.mime).await.map_err(|_| Failure::retryable("画像を開けませんでした"))?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(&copy.bytes);
        Ok(Made { content: format!("画像を開きました: {} ({}, {} bytes)", Value::from(record.name.as_str()), record.mime, record.bytes), images: vec![encoded], kept: Vec::new() })
    }

    async fn convert(&self, args: &Value) -> Result<Made, Failure> {
        let format = field_str(args, "format").unwrap_or_default().trim().to_ascii_lowercase();
        let Some((_, kind, mime, muxer)) = CONVERT_FORMATS.iter().find(|(name, ..)| *name == format) else {
            return Err(Failure::retryable(format!("形式は {} のどれかです", CONVERT_FORMATS.iter().map(|(name, ..)| *name).collect::<Vec<_>>().join(", "))));
        };
        let (record, path) = self.input_of(field_str(args, "target").unwrap_or_default(), &[Kind::Audio, Kind::Video, Kind::Image])?;
        let scratch = self.scratch()?;
        {
            let _run = self.turns.media_run(self.token()).await;
            run_ffmpeg(&path, &[], &conversion_args(*kind), muxer, scratch.path(), scratch.cap()).await?;
        }
        let stem = record.name.rsplit_once('.').map_or(record.name.as_str(), |(stem, _)| stem);
        let kept = self.keep(scratch, &format!("{stem}.{format}"), mime, *kind).await?;
        Ok(Made::of_files(vec![kept], 0))
    }

    /// Frames of a video at the times asked, as JPEG files of the holder's, and the
    /// same pictures for the model to be shown.
    async fn frames(&self, args: &Value) -> Result<Made, Failure> {
        use base64::Engine;
        let times: Vec<f64> = args.get("times").and_then(Value::as_array).map(|times| times.iter().filter_map(Value::as_f64).filter(|time| time.is_finite() && *time >= 0.0).collect()).unwrap_or_default();
        if times.is_empty() || times.len() > FRAMES_MAX {
            return Err(Failure::retryable(format!("times は 0 秒以上の時刻を 1 から {FRAMES_MAX} 個")));
        }
        let (_, path) = self.input_of(field_str(args, "target").unwrap_or_default(), &[Kind::Video])?;
        let _run = self.turns.media_run(self.token()).await;
        let (mut lines, mut shown, mut kept) = (vec!["切り出したフレーム:".to_string()], Vec::new(), Vec::new());
        for time in times {
            let scratch = self.scratch()?;
            let before = vec!["-ss".to_string(), format!("{time:.3}")];
            let after = vec!["-frames:v".to_string(), "1".to_string(), "-an".to_string(), "-sn".to_string(), "-dn".to_string(), "-vf".to_string(), format!("scale='min({FRAME_EDGE},iw)':-2")];
            run_ffmpeg(&path, &before, &after, &["-f", "image2pipe", "-c:v", "mjpeg"], scratch.path(), scratch.cap()).await?;
            let bytes = tokio::fs::read(scratch.path()).await.map_err(|_| Failure::fatal("フレームを読めません"))?;
            shown.push(base64::engine::general_purpose::STANDARD.encode(&bytes));
            let record = self.keep(scratch, &format!("frame-{time:.1}s.jpg"), "image/jpeg", Kind::Image).await?;
            lines.push(format!("- {time:.1} 秒 ({} bytes) {}", record.bytes, reference(&record.id)));
            kept.push(record);
        }
        Ok(Made { content: lines.join("\n"), images: shown, kept })
    }

    /// Pictures made from the prompt (`POST /v1/images/generations`), kept as the
    /// holder's files.
    async fn pictures(&self, args: &Value) -> Result<Made, Failure> {
        let prompt = field_str(args, "prompt").unwrap_or_default().trim().to_string();
        if prompt.is_empty() {
            return Err(Failure::retryable("prompt が要ります"));
        }
        let size = match field_str(args, "size").map(str::trim).filter(|size| !size.is_empty()) {
            None => None,
            Some(size) => Some(size.split_once(['x', 'X']).and_then(|(width, height)| Some((width.trim().parse::<u32>().ok()?, height.trim().parse::<u32>().ok()?))).ok_or_else(|| Failure::retryable("size は `幅x高さ` (例: 1024x1024) です"))?),
        };
        let mut request = ImageRequest::new(&prompt);
        request.count = args.get("n").and_then(Value::as_u64).unwrap_or(1).clamp(1, u64::from(PICTURES_MAX)) as u32;
        request.size = size;
        request.negative_prompt = field_str(args, "negative_prompt").map(str::trim).filter(|text| !text.is_empty());
        let made = self.router()?.pictures(&request).await.map_err(Failure::router)?;
        let mut kept = Vec::new();
        for (at, bytes) in made.into_iter().enumerate() {
            let record = self.files.keep_bytes(&bytes, &format!("generated-{}.png", at + 1), "image/png", Kind::Image).await.map_err(Failure::kept)?;
            kept.push(record);
        }
        Ok(Made::of_files(kept, 0))
    }

    /// A job of AI-Router's (`POST /v1/jobs`), on the holder's file `target` when it
    /// takes one, waited for; what it made is taken into the holder's files and
    /// AI-Router's copies are removed.
    async fn job(&self, kind: JobKind, target: Option<&str>, engine: Option<Family>, params: Value, inputs: &[Kind]) -> Result<Made, Failure> {
        let router = self.router()?;
        let input = match target {
            Some(target) => Some(self.input_of(target, inputs)?),
            None => None,
        };
        let lent = match &input {
            Some((record, path)) => Some(router.lend(&record.name, path, record.bytes).await.map_err(Failure::router)?),
            None => None,
        };
        let mut request = JobRequest::new(kind);
        request.input_file_id = lent.as_ref().map(|lent| lent.id.clone());
        request.engine = engine;
        request.params = params;
        let (job, lease) = router.run_job(request).await.map_err(Failure::router)?;
        drop(lent);
        let kept = self.take_outputs(router, &job).await?;
        drop(lease);
        Ok(Made::of_files(kept, job.warnings.len()))
    }

    /// The outputs of a job that is done, each fetched from AI-Router into a file of
    /// the holder's, held to the holder's room as it comes.
    async fn take_outputs(&self, router: &RouterSide, job: &Job) -> Result<Vec<FileRecord>, Failure> {
        let mut kept = Vec::new();
        for output in job.outputs.iter().take(super::services::JOB_OUTPUTS_MAX) {
            let scratch = self.scratch()?;
            if output.bytes > scratch.cap() {
                return Err(Failure::fatal("作ったファイルが大きすぎます"));
            }
            router.fetch(&output.file_id, &scratch).await.map_err(Failure::router)?;
            let record = self.keep(scratch, &output.name, &output.mime_type, kind_of(&output.mime_type)).await?;
            kept.push(record);
        }
        Ok(kept)
    }

    async fn run(&self, tool: &Tool, args: &Value) -> Result<Made, Failure> {
        let target = field_str(args, "target");
        let some = |keys: &[&str]| {
            let mut params = serde_json::Map::new();
            for key in keys {
                if let Some(value) = args.get(*key).filter(|value| !value.is_null()) {
                    params.insert(key.to_string(), value.clone());
                }
            }
            Value::Object(params)
        };
        let target = || target.ok_or_else(|| Failure::retryable("target に chat:<id> を渡してください"));
        match tool.spec.name {
            TRANSCRIPT => self.transcript(args).await,
            VIEW => self.view(args).await,
            FRAMES => self.frames(args).await,
            CONVERT => self.convert(args).await,
            IMAGE => self.pictures(args).await,
            UPSCALE => self.job(JobKind::Upscale, Some(target()?), None, some(&["upscale_model"]), &[Kind::Image]).await,
            SEPARATE => self.job(JobKind::Separation, Some(target()?), None, some(&["stems"]), &[Kind::Audio, Kind::Video]).await,
            MUSIC => self.job(JobKind::Music, None, Some(Family::MusicGen), some(&["tags", "lyrics", "duration"]), &[]).await,
            MUSIC_TURBO => self.job(JobKind::Music, None, Some(Family::Yue2Turbo), some(&["tags", "lyrics", "duration", "candidates", "seed"]), &[]).await,
            COVER => self.job(JobKind::Cover, Some(target()?), Some(Family::Yue2Turbo), some(&["tags", "lyrics"]), &[Kind::Audio, Kind::Video]).await,
            YT_INFO => self.yt_info(args).await,
            YT_SEARCH => self.yt_search(args).await,
            YT_DOWNLOAD => self.yt_download(args).await,
            YT_DOWNLOAD_SEARCH => self.yt_download_search(args).await,
            _ => Err(Failure::fatal("Unknown tool")),
        }
    }
}

/// What a conversion to a file of `kind` keeps of its input: a sound from a video
/// is its sound track; a still from a video is its first frame.
fn conversion_args(kind: Kind) -> Vec<String> {
    match kind {
        Kind::Audio => ["-vn", "-sn", "-dn"].map(String::from).to_vec(),
        Kind::Image => ["-frames:v", "1", "-an", "-sn", "-dn"].map(String::from).to_vec(),
        _ => Vec::new(),
    }
}

/// One run of ffmpeg on `input` into the file at `dest` (`format`: its muxer), as
/// a converter: a user of its own and no network (the server runs as root), the
/// output a descriptor, and the input a descriptor read through the input guard of
/// the converters (`Converter::ffmpeg_input`: the demuxers that open no other file
/// or address, and the `fd` protocol alone), so a file that names another file
/// (a concat list, a playlist) reads nothing of it. The one place the server
/// starts ffmpeg (`guards::ffmpeg_starts_in_one_place_through_the_input_guard`).
/// It is told to stop writing at `cap` (`-fs`), and killed if it writes past it
/// all the same; what reached the cap is cut, and refused.
pub async fn run_ffmpeg(input: &Path, before: &[String], after: &[String], format: &[&str], dest: &Path, cap: u64) -> Result<(), Failure> {
    let fail = |what: &str| {
        tracing::warn!(what, "ffmpeg did not make the file a tool asked for");
        Failure::retryable("変換に失敗しました")
    };
    let file = ai_router_core::converter::create_output(dest).map_err(|_| fail("create"))?;
    let mut command = ai_router_core::converter::Converter::new("ffmpeg");
    command.args(["-hide_banner", "-loglevel", "error", "-nostats", "-nostdin"]);
    command.args(before);
    command.ffmpeg_input(input);
    command.args(after);
    command.args(["-fs".to_string(), cap.to_string()]);
    command.ffmpeg_output(&file, format);
    let watched = dest.to_path_buf();
    let ran = run_watched(command.run(FFMPEG_TIMEOUT), move || file_bytes(&watched) > cap).await;
    match ran {
        Ok(output) if output.status.success() => {}
        Err(Ended::PastItsRoom) => return Err(Failure::fatal("作ったファイルが大きすぎます")),
        Ok(_) => return Err(fail("exit")),
        Err(Ended::Run(_)) => return Err(fail("run")),
    }
    match file_bytes(dest) {
        0 => Err(fail("empty")),
        bytes if bytes >= cap => Err(Failure::fatal("作ったファイルが大きすぎます")),
        _ => Ok(()),
    }
}

/// The kind of a file by its type, as AI-Router said it.
fn kind_of(mime: &str) -> Kind {
    match mime.split('/').next().unwrap_or_default() {
        "image" => Kind::Image,
        "audio" => Kind::Audio,
        "video" => Kind::Video,
        "text" => Kind::Text,
        _ => Kind::Document,
    }
}

/// How large the file at `path` is now (0 when there is none).
pub fn file_bytes(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

/// Why a watched run of a program did not end by itself.
#[derive(Debug)]
pub enum Ended {
    /// It did not start, was killed at its time, or wrote past what it may print.
    Run(ai_router_core::process::RunError),
    /// What it wrote passed its room: it was killed.
    PastItsRoom,
}

/// A run of a program (`run`: a converter's), with what it writes looked at every
/// [`WATCH_EVERY`]: when `over` says it is past its room, the run is dropped, which
/// kills the program and its group. The program is told its limits as well (ffmpeg's
/// `-fs`, yt-dlp's `--max-filesize`); this is what holds one that does not keep to
/// them, so the disk is not filled by a file that was made to.
pub async fn run_watched<F>(run: F, over: impl Fn() -> bool) -> Result<std::process::Output, Ended>
where
    F: std::future::Future<Output = Result<std::process::Output, ai_router_core::process::RunError>>,
{
    tokio::pin!(run);
    let mut ticks = tokio::time::interval(WATCH_EVERY);
    loop {
        tokio::select! {
            ran = &mut run => return ran.map_err(Ended::Run),
            _ = ticks.tick() => {
                if over() {
                    return Err(Ended::PastItsRoom);
                }
            }
        }
    }
}

#[async_trait::async_trait]
impl HostTools for ChatMedia {
    fn id(&self) -> &str {
        OWN
    }

    fn in_process(&self) -> bool {
        true
    }

    fn tools(&self) -> Vec<HostToolSpec> {
        let offer = Offer::new(&self.settings, self.reach.as_ref(), &[]);
        table()
            .into_iter()
            .filter(|tool| self.refusal(tool).is_none())
            .map(|tool| {
                let definition = (tool.spec.definition)(&offer);
                let approval = approval_of(tool.spec.name);
                HostToolSpec {
                    // What a call brings in is in the conversation: a read of the
                    // conversation's file, or what a site said of its videos.
                    reads: tool.spec.class == ToolClass::Read || matches!(tool.spec.name, YT_INFO | YT_SEARCH),
                    defer: tool.spec.defer,
                    approval,
                    preview: approval != HostApproval::None,
                    ..HostToolSpec::new(definition.name, definition.description, definition.parameters)
                }
            })
            .collect()
    }

    async fn call(&self, call: HostToolCall) -> HostToolOutcome {
        let Some(tool) = table().into_iter().find(|tool| tool.spec.name == call.name) else {
            return HostToolOutcome::failed(format!("Unknown tool: {}", trim_text(&call.name, 64)), false);
        };
        // The switch, the policy and what it needs again, now: a tool the turn does
        // not offer, or no longer offers (a card clicked later), does not run.
        if let Some(refused) = self.refusal(&tool) {
            return HostToolOutcome::failed(refused, false);
        }
        if call.phase == HostPhase::Preview {
            return match approval_of(tool.spec.name) {
                HostApproval::None => HostToolOutcome::failed(format!("{} には確認のカードがありません", tool.spec.name), false),
                _ => super::ytdlp::card(&call),
            };
        }
        match self.run(&tool, &call.arguments).await {
            Ok(made) => {
                let generated: Vec<Value> = made.kept.iter().map(|record| json!({"id": record.id, "name": record.name, "mime": record.mime, "size": record.bytes, "kind": record.kind.as_str()})).collect();
                let data = (!generated.is_empty()).then(|| json!({"generated": generated}));
                HostToolOutcome::Done { content: made.content, summary: None, sources: Vec::new(), images: made.images, data, files: Vec::new() }
            }
            Err(failure) => HostToolOutcome::failed(failure.message, failure.retryable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_router_core::converter::Converter;
    use ai_router_core::process::RunError;
    use std::time::Instant;

    /// A program that writes past its room is killed while it writes, though it
    /// would not stop by itself; one that runs past its time is killed at it.
    #[tokio::test]
    async fn a_program_is_held_to_its_room_and_its_time() {
        let dir = crate::db::test_dir();
        let path = dir.join("out");
        let file = ai_router_core::converter::create_output(&path).unwrap();
        // bash: dash takes one digit of a descriptor's number.
        let mut writer = Converter::new("/bin/bash");
        let fd = writer.output(&file);
        writer.args(["-c".to_string(), format!("exec >&{fd}; while :; do printf 0123456789abcdef; done")]);
        let (started, watched) = (Instant::now(), path.clone());
        let ended = run_watched(writer.run(Duration::from_secs(60)), move || file_bytes(&watched) > 64 * 1024).await;
        assert!(matches!(ended, Err(Ended::PastItsRoom)), "{ended:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let size = file_bytes(&path);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(file_bytes(&path), size, "it was killed, and writes no more");

        let mut sleeper = Converter::new("/bin/sh");
        sleeper.args(["-c", "sleep 30"]);
        let started = Instant::now();
        let ended = run_watched(sleeper.run(Duration::from_millis(300)), || false).await;
        assert!(matches!(ended, Err(Ended::Run(RunError::TimedOut(_)))), "{ended:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Whether the host has ffmpeg (the tests that run it say so when it has not).
    fn has_ffmpeg() -> bool {
        let found = std::process::Command::new("ffmpeg").arg("-version").output().is_ok_and(|output| output.status.success());
        if !found {
            ai_router_core::converter::skipped("ffmpeg is not on this host");
        }
        found
    }

    /// A conversation's file is read by ffmpeg through the converters' input guard
    /// (`Converter::ffmpeg_input`): a concat list that names a file beside it reads
    /// nothing of it, though the file itself converts.
    #[tokio::test]
    async fn ffmpeg_reads_a_file_through_the_input_guard() {
        if !has_ffmpeg() {
            return;
        }
        let (pool, blob, list) = ai_router_core::ffmpeg::concat_list_beside_a_blob();
        let wav: &[&str] = &["-f", "wav"];
        let whole = run_ffmpeg(&blob, &[], &conversion_args(Kind::Audio), wav, &pool.join("whole.wav"), 64 << 20).await;
        assert!(whole.is_ok(), "the file itself converts");
        let through = run_ffmpeg(&list, &[], &conversion_args(Kind::Audio), wav, &pool.join("through.wav"), 64 << 20).await;
        assert!(through.is_err(), "the list was read through to the file it names");
        assert_eq!(file_bytes(&pool.join("through.wav")), 0, "nothing of the file it names was written");
        std::fs::remove_dir_all(pool).unwrap();
    }

    /// Every format a conversion makes is written through a descriptor by the
    /// muxer of its row (`CONVERT_FORMATS`, the copy of AI-Router's
    /// `output_format_args`, whose own test is the same), and reads back as a file.
    #[tokio::test]
    async fn every_conversion_target_is_written_through_a_descriptor() {
        if !has_ffmpeg() {
            return;
        }
        let dir = crate::db::test_dir();
        let source = dir.join("source.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "lavfi", "-i", "testsrc=size=64x48:rate=5:duration=1"])
            .args(["-f", "lavfi", "-i", "sine=duration=1"])
            .args(["-c:v", "mpeg4", "-c:a", "aac", "-f", "mp4"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(made.success());
        for (name, kind, _, muxer) in CONVERT_FORMATS {
            let target = dir.join(format!("out.{name}"));
            run_ffmpeg(&source, &[], &conversion_args(kind), muxer, &target, 64 << 20).await.unwrap_or_else(|failure| panic!("{name}: {}", failure.message));
            let probed = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=format_name", "-of", "csv=p=0"]).arg(&target).output().unwrap();
            assert!(probed.status.success() && !String::from_utf8_lossy(&probed.stdout).trim().is_empty(), "{name}: {}", String::from_utf8_lossy(&probed.stderr));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Every tool of the server's own is a built-in tool of a provider of its own
    /// kind, deferred and heavy; one that makes files says the job of its line; a
    /// tool given the conversation's file counts it as read; the cards are yt-dlp's.
    #[test]
    fn the_table_says_what_each_tool_is() {
        let tools = table();
        assert_eq!(tools.len(), 14);
        for tool in &tools {
            let spec = &tool.spec;
            assert!(spec.defer && spec.heavy, "{}", spec.name);
            assert!(ai_harness::Tool::named(spec.name).is_none(), "{} is not the harness's", spec.name);
            let takes_a_file = (spec.definition)(&Offer::new(&TurnSettings::default(), &ai_harness::testing::AllUp::default(), &[])).parameters["properties"].get("target").is_some();
            assert_eq!(takes_a_file, spec.class == ToolClass::Read || !spec.reads_args.is_empty(), "{}: a file it is given is read", spec.name);
            assert_eq!(approval_of(spec.name) != HostApproval::None, spec.class == ToolClass::Outbound, "{}", spec.name);
            assert_eq!(spec.job.is_some(), spec.class != ToolClass::Read, "{}", spec.name);
        }
        assert!(is_own("media_transcript") && is_own("yt_dlp_download_search") && !is_own("web_search"));
    }

    /// The service a tool of AI-Router's is said to call (`Needs::Router`, which
    /// `/v1/capabilities` lists) is the one its row's switch asks AI-Router of.
    #[test]
    fn a_tool_calls_the_service_its_switch_asks_for() {
        struct Only(ServiceKind);
        impl ai_harness::Reachability for Only {
            fn deployment(&self) -> &dyn ai_harness::Deployment {
                static MACHINE: std::sync::OnceLock<ai_harness::FixedDeployment> = std::sync::OnceLock::new();
                MACHINE.get_or_init(Default::default)
            }
            fn router_service(&self, kind: ServiceKind) -> Option<bool> {
                Some(kind == self.0)
            }
        }
        let settings = TurnSettings::default();
        for tool in table() {
            let Needs::Router { service, .. } = tool.needs else { continue };
            for kind in ServiceKind::ALL {
                let only = Only(kind);
                assert_eq!(tool.spec.switch.on(&Offer::new(&settings, &only, &[])), kind == service, "{} and {kind:?}", tool.spec.name);
            }
        }
    }
}
