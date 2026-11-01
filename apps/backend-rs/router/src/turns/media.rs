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
use rag_core::ai_service_client::AiService;
use rag_core::tool_policy::{ToolPolicy, ToolProvider as P};
use rag_core::transcription::TranscriptionResult;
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
    service: ServiceKind,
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
        Tool { spec: read(TRANSCRIPT, P::Media, def_transcript, &["target"]), service: ServiceKind::Whisper, makes_files: false },
        Tool { spec: make(UPSCALE, P::Media, def_upscale, &["target"]), service: ServiceKind::Upscale, makes_files: true },
        Tool { spec: make(SEPARATE, P::Media, def_separate, &["target"]), service: ServiceKind::Separation, makes_files: true },
        Tool { spec: make(MUSIC, P::Generate, def_music, &["tags"]), service: ServiceKind::Music, makes_files: true },
        Tool { spec: make(COVER, P::Media, def_cover, &["target", "tags"]), service: ServiceKind::Music, makes_files: true },
    ]
}

/// The rows of the loop for every tool of the router's own (`ToolIndex`),
/// whatever the token may use: the policy keeps a call from running, and the
/// request's `builtin` names them by these.
pub fn specs() -> Vec<ToolSpec> {
    tools().into_iter().map(|tool| tool.spec).collect()
}

pub struct RouterMedia {
    state: AppState,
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
        self.policy.allows(tool.spec.provider.key(), tool.spec.name)
            && self.token.policy.allows_service(tool.service)
            && (!tool.makes_files || self.token.policy.files_bytes > 0)
            && (tool.spec.name != UPSCALE || self.state.serving.upscale.offered())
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
struct Failure {
    message: String,
    retryable: bool,
}

impl Failure {
    fn retryable(message: impl Into<String>) -> Self {
        Self { message: message.into(), retryable: true }
    }

    fn fatal(message: impl Into<String>) -> Self {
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
        let settings = rag_core::settings::Settings::default();
        tools()
            .into_iter()
            .filter(|tool| self.offered(tool))
            .map(|tool| {
                let def = (tool.spec.definition)(&Offer::new(&settings, &NoLiveness, &[]));
                HostToolSpec { reads: tool.spec.class == ToolClass::Read, defer: tool.spec.defer, display: None, ..HostToolSpec::new(def.name, def.description, def.parameters) }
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
        let args = &call.arguments;
        let target = field_str(args, "target").unwrap_or_default().to_string();
        let ran = match call.name.as_str() {
            TRANSCRIPT => self.transcript(args).await,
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

/// A register of what answers for the definitions, which say nothing of it.
struct NoLiveness;

impl rag_core::row_choice::RowLiveness for NoLiveness {
    fn answers(&self, _: &str, _: &str) -> bool {
        true
    }
}

impl Reachability for NoLiveness {
    fn music_capabilities(&self, _: &str, _: &str) -> Option<rag_core::ai_service_client::music::MusicCapabilities> {
        None
    }
}
