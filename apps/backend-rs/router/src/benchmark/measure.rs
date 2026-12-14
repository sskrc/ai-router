//! What is measured of each kind of row, and how: the old benchmark's ways
//! (benchmark-criteria-2026-11-15.md section 1.1), taken up for the kinds it
//! had, and a time for each generator it left out.
//!
//! | Kind | What is done | What is read |
//! | --- | --- | --- |
//! | LLM (`ollama` `openai` `anthropic`) | one token is asked for first and dropped (the model is loaded outside the clock); then a short question, streamed, at most [`LLM_MAX_TOKENS`] tokens, thinking off | `first_token_ms`; `tokens_per_second` (the tokens the server counted, else the pieces received) |
//! | embedding | one sentence, twice, the first dropped | `latency_ms` |
//! | transcription (`whisper`) | the model is loaded; 30 seconds of sound | `real_time_ratio` (seconds of sound per second of work) |
//! | OCR (`yomitoku`), faces (`face`) | the model is loaded; one picture, twice, the first dropped | `latency_ms`, `images_per_second` |
//! | CLIP (`clip`) | the model is loaded; eight queries in one request, twice, the first dropped | `latency_ms`, `queries_per_second` |
//! | speech (`kokoro`, `tts-wrapper`) | the model is loaded (the wrapper: one reading is dropped); one sentence | `real_time_ratio` (seconds of speech per second of work) |
//! | separation (`separator`) | the model is loaded; 30 seconds of sound, the engine's first model | `real_time_ratio`, `duration_ms` |
//! | image, music, video, 3D | one short piece (below), made as the engine's job to its end | `duration_ms` |
//!
//! What the generators are asked for: an image of 512x512 (less when the row's `max_image_side`
//! is less), one; a piece of 10 seconds (or the row's `max_duration` when that is less; a
//! YuE2-Turbo piece is as long as its lyrics make it), without a score where the engine can; a
//! clip of the fewest frames the row's `max_duration` allows, at the smallest size; a mesh of one
//! picture of a sphere. The outputs are not fetched: the time is the engine's work, not the line's.
//!
//! The grades are `grades`'. Everything here waits for its turn like an outside call
//! ([`super::CLASS`]), holds it for the whole of the row's measurement (the model stays loaded
//! between the calls), and lets the model go afterwards only when the benchmark was what loaded
//! it and nothing else uses it ([`let_go`]).

use super::grades::{self, Grade, Scale};
use super::{BenchError, BenchResult, Metric, Status, CLASS};
use crate::api::AppState;
use crate::calls::engage_row;
use crate::embeddings::queue_key;
use crate::liveness::Reach;
use ai_router_core::ai_services::{family_of, Family};
use ai_router_core::ai_service_client::heavy::{ImageRequest, SeparationOptions, SpeechRequest};
use ai_router_core::ai_service_client::hyperflow::{self, Hyperflow, VideoRequest};
use ai_router_core::ai_service_client::music::{MusicAskWire, MusicEngine, MusicPlan};
use ai_router_core::ai_service_client::speech::{ReadingSettings, SpeechEngine};
use ai_router_core::ai_service_client::triposr::{GenerateError, MeshFormat, MeshRequest, Triposr, FOREGROUND_RATIO_DEFAULT, GENERATE_TIMEOUT, MC_RESOLUTION_DEFAULT, MESH_MAX_BYTES, SETTLE_TIMEOUT};
use ai_router_core::ai_service_client::{own_api, AiService, ImageInput};
use ai_router_core::config::{llm_models, AiEndpoint};
use ai_router_core::embedding_server::EmbeddingServer;
use ai_router_core::ai_backends::traits;
use ai_router_core::gpu_group::{endpoint_key, row_takes_gpu, unload_service, use_key_in};
use ai_router_core::llm_slots::{Caller, Patience};
use ai_router_core::thinking::ThinkingAsk;
use llm_wire::llm::{LlmClient, Release, ReplySink};
use llm_wire::llm_call::CallOptions;
use serde_json::{json, Value};
use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

// ------------------------------------------------------------- the limits

/// The question an LLM is asked: short, and one that has a long answer, so that every model gives
/// the whole of [`LLM_MAX_TOKENS`] and the speed is read over about the same number of tokens.
pub const LLM_PROMPT: &str = "Explain in detail why the sky is blue.";
/// The most tokens an LLM is let make (the old benchmark asked "Hi" and read whatever came).
pub const LLM_MAX_TOKENS: u64 = 128;
/// How long an LLM row's measurement may take in all (the old benchmark's 120 seconds).
pub const LLM_LIMIT: Duration = Duration::from_secs(120);
/// How long any other row's may take in all: its load, its calls and, for a generator, its job
/// (the old benchmark's 15 minutes for the heavy services).
pub const TOTAL_LIMIT: Duration = Duration::from_secs(15 * 60);
/// How long one request of a quick kind (a sentence, a picture, some queries) may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// How long the model of a service may take to load.
const LOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// How long a transcription, a reading or a start of a job may take.
const LONG_TIMEOUT: Duration = Duration::from_secs(600);
/// How long a request that only asks (the voices, the models) may take: the wrapper may have to start VOICEVOX.
const ASK_TIMEOUT: Duration = Duration::from_secs(120);
/// How long an engine may take to take a job.
const START_TIMEOUT: Duration = Duration::from_secs(120);

/// The sentences a reading is asked for: the old benchmark's.
const SPEECH_JA: &str = "こんにちは。今日は良い天気ですね。";
const SPEECH_EN: &str = "Hello. This is a short test.";
/// The eight queries CLIP encodes at once (the old benchmark's six Japanese and two English).
const CLIP_QUERIES: [&str; 8] = ["海辺の夕焼け", "雪の積もった山", "赤い花", "犬と散歩する人", "夜の街の灯り", "子どもたちの笑顔", "a cat on a sofa", "a plate of sushi"];

// ----------------------------------------------------------------- results

/// A measurement that made no number, and why.
#[derive(Debug)]
pub struct Fail {
    pub code: &'static str,
    pub message: String,
}

impl Fail {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    fn cancelled() -> Self {
        Self::new("cancelled", "取り消されました。")
    }

    fn is_cancelled(&self) -> bool {
        self.code == "cancelled"
    }
}

/// What a row's measurement made.
pub struct Measured {
    pub summary: String,
    pub metrics: Vec<Metric>,
    pub grade: Option<Grade>,
}

pub enum Outcome {
    Measured(Measured),
    Failed(Fail),
    Skipped(String),
}

fn metric(key: &str, value: f64, unit: &str) -> Metric {
    Metric { key: key.to_string(), value, unit: unit.to_string() }
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn ms_of(elapsed: Duration) -> f64 {
    (elapsed.as_secs_f64() * 1000.0).round()
}

fn graded(scale: Scale, value: f64, summary: String, metrics: Vec<Metric>) -> Measured {
    Measured { summary, metrics, grade: Some(scale.grade(value)) }
}

fn ungraded(summary: String, metrics: Vec<Metric>) -> Measured {
    Measured { summary, metrics, grade: None }
}

/// What `outcome` is as a result of `row`, `took` after the row began; `None` for a measurement that
/// was cancelled (nothing of it is kept).
pub fn into_result(row: &AiEndpoint, outcome: Outcome, took: Duration) -> Option<BenchResult> {
    let (status, summary, metrics, grade, error) = match outcome {
        Outcome::Measured(measured) => (Status::Ok, measured.summary, measured.metrics, measured.grade, None),
        Outcome::Skipped(reason) => (Status::Skipped, reason, Vec::new(), None, None),
        Outcome::Failed(fail) if fail.is_cancelled() => return None,
        Outcome::Failed(fail) => (Status::Failed, "測定に失敗しました。".to_string(), Vec::new(), None, Some(BenchError { code: fail.code.to_string(), message: fail.message })),
    };
    Some(BenchResult {
        row_id: row.id.clone().unwrap_or_default(),
        service: row.service.clone(),
        model: row.model.as_deref().map(str::trim).filter(|model| !model.is_empty()).map(str::to_string),
        kind: super::kind_of(row),
        status,
        summary,
        metrics,
        grade,
        took_ms: took.as_millis() as u64,
        measured_at: crate::util::now_ms() / 1000,
        error,
    })
}

/// What an upstream said when it failed, as a failure: the first 200 characters, with no control
/// character and never the row's key (a server may write a key back in its refusal).
fn upstream(row: &AiEndpoint, said: &str) -> Fail {
    if said == "cancelled" {
        return Fail::cancelled();
    }
    let mut text: String = said.chars().filter(|ch| !ch.is_control()).collect();
    if let Some(key) = row.api_key_to_send().filter(|key| !key.is_empty()) {
        text = text.replace(&key, "[key]");
    }
    let said: String = text.chars().take(200).collect();
    tracing::warn!(row = row.id.as_deref().unwrap_or_default(), error = %said, "a benchmark call failed");
    Fail::new("upstream_error", said)
}

/// `fut`, unless the run is cancelled or `limit` passes first.
async fn within<T>(cancel: &CancellationToken, limit: Duration, fut: impl Future<Output = T>) -> Result<T, Fail> {
    tokio::select! {
        out = fut => Ok(out),
        _ = cancel.cancelled() => Err(Fail::cancelled()),
        _ = tokio::time::sleep(limit) => Err(Fail::new("timeout", format!("{} 秒以内に答えが返りませんでした。", limit.as_secs()))),
    }
}

fn checked_cancel(cancel: &CancellationToken) -> Result<(), Fail> {
    if cancel.is_cancelled() {
        Err(Fail::cancelled())
    } else {
        Ok(())
    }
}

/// A file of the store's temporary directory with `bytes` in it, removed when dropped.
struct Sample(PathBuf);

impl Sample {
    async fn make(state: &AppState, bytes: &[u8]) -> Result<Self, Fail> {
        let path = state.files.temp_path().map_err(|_| Fail::new("internal", "仮置きの場所を作れませんでした。"))?;
        tokio::fs::write(&path, bytes).await.map_err(|_| Fail::new("internal", "サンプルを書き出せませんでした。"))?;
        Ok(Self(path))
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// ------------------------------------------------------------------- a row

/// Measure one row: its turn, its kind's measurement, and letting the model go. The measurement is held
/// to its limit; a measurement that ends because of the limit is `timeout`, one that ends because the
/// run was cancelled is `cancelled`.
pub async fn measure_row(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Outcome {
    let Some(family) = family_of(&row.service) else {
        return Outcome::Skipped("この種類のサービスは、ベンチマークの対象ではありません。".to_string());
    };
    if row.is_llm() && row.model.as_deref().map(str::trim).unwrap_or_default().is_empty() {
        return Outcome::Skipped("モデルが指定されていない行は測れません。".to_string());
    }
    if state.liveness.reach_of(&row.service, &row.url) == Reach::Down {
        return Outcome::Failed(Fail::new("model_down", "巡回がこの行のサーバーに届かないと見ています。サーバーを確かめてください。"));
    }
    let limits = state.benchmarks.limits();
    let limit = if family == Family::Llm { limits.llm } else { limits.total };
    let row_cancel = cancel.child_token();
    let work = work(state, row, family, &row_cancel);
    tokio::pin!(work);
    let made = tokio::select! {
        made = &mut work => made,
        _ = tokio::time::sleep(limit) => {
            // The measurement winds down by itself once it is told (an engine's job is stopped), and is waited for.
            row_cancel.cancel();
            work.await
        }
    };
    match made {
        Ok(measured) => Outcome::Measured(measured),
        Err(fail) if fail.is_cancelled() && !cancel.is_cancelled() => Outcome::Failed(Fail::new("timeout", format!("{} 秒以内に終わりませんでした。", limit.as_secs()))),
        Err(fail) => Outcome::Failed(fail),
    }
}

/// What the arbiter's table says of the model: whether it is loaded now, and how many uses hold it.
pub(crate) fn in_table(state: &AppState, row: &AiEndpoint) -> Option<usize> {
    let key = endpoint_key(row);
    state.serving.gpu.snapshot().into_iter().filter(|group| group.group == key.group).flat_map(|group| group.models).find(|held| held.service == key.service && held.model == key.model).map(|held| held.users)
}

async fn work(state: &AppState, row: &AiEndpoint, family: Family, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let was_loaded = in_table(state, row).is_some();
    let turn = take_turn(state, row, family, cancel).await?;
    let measured = match family {
        Family::Llm => llm(state, row, cancel).await,
        Family::Embedding => embedding(state, row, cancel).await,
        Family::Whisper => transcription(state, row, cancel).await,
        Family::AiWorker => match row.service.as_str() {
            "yomitoku" => ocr(state, row, cancel).await,
            "face" => faces(state, row, cancel).await,
            _ => clip(state, row, cancel).await,
        },
        Family::Tts | Family::TtsWrapper => speech(state, row, cancel).await,
        Family::Separation => separation(state, row, cancel).await,
        Family::BackgroundRemoval => background_removal(state, row, cancel).await,
        Family::ImageGen => image_gen(state, row, cancel).await,
        Family::MusicGen | Family::Yue2Turbo => music(state, row, cancel).await,
        Family::Hyperflow => video(state, row, cancel).await,
        Family::Triposr => mesh(state, row, cancel).await,
        Family::Trellis2 => mesh_trellis2(state, row, cancel).await,
        // A dialogue is a session of frames in real time, not a job with a time to measure.
        Family::HaruServer => Err(Fail::new("not_measurable", "対話の行は測定しません (実時間のセッションで、ジョブではありません)。")),
    };
    drop(turn);
    let_go(state, row, was_loaded).await;
    measured
}

/// What a row's turn holds until it is dropped: its slot and its model on the group.
struct Turn {
    _parts: Vec<Box<dyn std::any::Any + Send>>,
}

/// The row's turn, taken as the outside's calls take it (`calls::engage_row`; the chat's slot and model for
/// an LLM row; the model and then the slot for an embedding row, as `POST /v1/embeddings` does), in
/// [`CLASS`], waiting up to the router's `model_wait`.
async fn take_turn(state: &AppState, row: &AiEndpoint, family: Family, cancel: &CancellationToken) -> Result<Turn, Fail> {
    let serving = &state.serving;
    let wait = serving.model_wait;
    let busy = |code: &'static str| Fail::new(code, "ほかの処理が使っているため、順番が来ませんでした。");
    let owner = "benchmark";
    let acquire = async {
        let mut parts: Vec<Box<dyn std::any::Any + Send>> = Vec::new();
        match family {
            Family::Llm => {
                let model = llm_models(std::slice::from_ref(row)).into_iter().next().ok_or_else(|| Fail::new("internal", "LLM の行を読めませんでした。"))?;
                let slot = serving.take_slot(&model, Caller::of(owner, None), CLASS, |_| {}).await.map_err(|_| busy("rows_busy"))?;
                parts.push(Box::new(slot));
                let held = serving.take_model(&model, CLASS, false).await.map_err(|_| busy("model_busy"))?;
                parts.push(Box::new(held));
            }
            Family::Embedding => {
                if row_takes_gpu(row) {
                    parts.push(Box::new(use_key_in(serving.gpu, &endpoint_key(row), CLASS, wait).await.map_err(|_| busy("model_busy"))?));
                }
                let slots = row.max_parallel.unwrap_or(1) as usize;
                let slot = serving.engines.acquire_for(&queue_key(row), slots, owner, CLASS, Patience::up_to(wait), |_| {}).await.map_err(|_| busy("model_busy"))?;
                parts.push(Box::new(slot));
            }
            _ => parts.push(Box::new(engage_row(state, row, owner, CLASS, false, wait).await.map_err(|_| busy("model_busy"))?)),
        }
        Ok(Turn { _parts: parts })
    };
    tokio::select! {
        turn = acquire => turn,
        _ = cancel.cancelled() => Err(Fail::cancelled()),
    }
}

/// After a measurement: the model goes if it was the benchmark that loaded it (the arbiter's table did not
/// have it before) and no call uses it now. A model something else had loaded stays as it was found. The check
/// and the unload are not one step: a call that begins between them has the server load the model again.
/// The arbiter's table forgets the model only when it has gone: an LLM server says so (`LlmServer::release`: Ollama, a
/// llama-server in router mode); a service that is asked to unload is taken to have, as the arbiter does when it evicts one;
/// a model with no way to go (a single-model llama-server, a hosted API, YuE2-Turbo) is left, and the table keeps it.
pub(crate) async fn let_go(state: &AppState, row: &AiEndpoint, was_loaded: bool) {
    if was_loaded || !row_takes_gpu(row) || in_table(state, row).is_none_or(|users| users > 0) {
        return;
    }
    let key = endpoint_key(row);
    let read_at = Instant::now();
    let gone = match row.llm_server(&state.serving.http) {
        Some(server) => matches!(server.release(&key.model).await, Release::Gone),
        None if traits(&row.service).is_none_or(|traits| traits.unloads(row)) => {
            unload_service(&state.serving.http.ai, row).await;
            true
        }
        None => false,
    };
    if gone {
        state.serving.gpu.forget_unloaded(&key, read_at);
    }
}

// --------------------------------------------------------------------- LLM

/// What a streamed reply is timed by: when its first piece came, and how many came.
struct Timing {
    first: Option<Instant>,
    pieces: u64,
}

impl Timing {
    fn note(&mut self, text: &str) {
        if !text.is_empty() {
            self.first.get_or_insert_with(Instant::now);
            self.pieces += 1;
        }
    }
}

impl ReplySink for Timing {
    async fn content(&mut self, text: &str) {
        self.note(text);
    }

    async fn thinking(&mut self, text: &str) {
        self.note(text);
    }
}

/// The speed of a reply: the tokens after the first, over the time from the first to the end. `None` for a
/// reply of under two tokens or a time under a millisecond: no speed is told (the old benchmark said so too).
fn tokens_per_second(tokens: u64, window: Duration) -> Option<f64> {
    (tokens >= 2 && window >= Duration::from_millis(1)).then(|| (tokens - 1) as f64 / window.as_secs_f64())
}

async fn llm(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let serving = &state.serving;
    let model = llm_models(std::slice::from_ref(row)).into_iter().next().ok_or_else(|| Fail::new("internal", "LLM の行を読めませんでした。"))?;
    let client = |max_tokens: u64| {
        LlmClient::new(&crate::row_facts::Heard::of(state).call_row(&model), &serving.http).with_thinking(ThinkingAsk::Least).with_options(CallOptions { max_tokens: Some(max_tokens), ..CallOptions::default() })
    };
    let messages = || vec![json!({"role": "user", "content": LLM_PROMPT})];
    // One token first, dropped: the model is loaded outside the clock.
    let warm = client(1).chat(&serving.catalog, messages(), None, true, &mut (), cancel.cancelled()).await;
    checked_cancel(cancel)?;
    warm.map_err(|error| upstream(row, &error))?;
    let mut timing = Timing { first: None, pieces: 0 };
    let started = Instant::now();
    let reply = client(LLM_MAX_TOKENS).chat(&serving.catalog, messages(), None, true, &mut timing, cancel.cancelled()).await;
    let ended = Instant::now();
    checked_cancel(cancel)?;
    let reply = reply.map_err(|error| upstream(row, &error))?;
    let first = timing.first.ok_or_else(|| Fail::new("empty_reply", "モデルが何も答えませんでした。"))?;
    let counted = reply.usage.as_ref().map(|usage| usage.completion_tokens).filter(|tokens| *tokens > 0);
    let (tokens, estimated) = match counted {
        Some(tokens) => (tokens, false),
        None => (timing.pieces, true),
    };
    let first_ms = ms_of(first.duration_since(started));
    let note = if estimated { "・トークン数は受け取った断片の数からの見積り" } else { "" };
    let mut metrics = vec![metric("first_token_ms", first_ms, "ms")];
    Ok(match tokens_per_second(tokens, ended.duration_since(first)) {
        Some(rate) => {
            let rate = round1(rate);
            metrics.insert(0, metric("tokens_per_second", rate, "tokens/s"));
            metrics.push(metric("output_tokens", tokens as f64, "tokens"));
            graded(grades::LLM, rate, format!("{rate} トークン/秒・初回トークンまで {first_ms} ms ({tokens} トークン{note})"), metrics)
        }
        None => {
            metrics.push(metric("output_tokens", tokens as f64, "tokens"));
            ungraded(format!("初回トークンまで {first_ms} ms。出力が短すぎて速さは出せませんでした ({tokens} トークン)"), metrics)
        }
    })
}

// --------------------------------------------------------------- embedding

async fn embedding(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let server = EmbeddingServer::for_endpoint(row, &state.serving.http).ok_or_else(|| Fail::new("unsupported", "この行は埋め込みのサーバーとして読めません。"))?;
    let sentence = || vec![format!("AI-Router benchmark sentence {:016x}", rand::random::<u64>())];
    within(cancel, CALL_TIMEOUT, server.embed(&sentence())).await?.map_err(|error| upstream(row, &error.to_string()))?;
    let started = Instant::now();
    within(cancel, CALL_TIMEOUT, server.embed(&sentence())).await?.map_err(|error| upstream(row, &error.to_string()))?;
    let ms = ms_of(started.elapsed());
    Ok(graded(grades::EMBEDDING, ms, format!("1 文の埋め込み {ms} ms"), vec![metric("latency_ms", ms, "ms")]))
}

// ----------------------------------------------------------- AI worker kinds

/// Load the model of an AI service (outside the clock). An engine that has no `load` (`404`, `405`: the protocol lets an
/// engine leave it out, and the first request loads its model) is measured all the same, with that load inside the time
/// (backend-contract-followup-2026-11-16.md).
async fn load(service: &AiService, row: &AiEndpoint, cancel: &CancellationToken) -> Result<(), Fail> {
    match within(cancel, LOAD_TIMEOUT, service.load(None, LOAD_TIMEOUT)).await? {
        Ok(()) => Ok(()),
        Err(error) if error.starts_with("HTTP 404") || error.starts_with("HTTP 405") => Ok(()),
        Err(error) => {
            let said = upstream(row, &error);
            Err(Fail::new("load_failed", said.message))
        }
    }
}

async fn transcription(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let service = AiService::for_row(state.serving.http.ai.clone(), row);
    let sound = Sample::make(state, &super::samples::transcription_wav()).await?;
    load(&service, row, cancel).await?;
    let started = Instant::now();
    within(cancel, LONG_TIMEOUT, service.transcribe::<Value>(&sound.0, "benchmark.wav", &ai_router_core::ai_service_client::TranscribeOptions::default(), LONG_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
    let elapsed = started.elapsed();
    let ratio = round2(f64::from(super::samples::TRANSCRIPTION_SECONDS) / elapsed.as_secs_f64().max(0.001));
    Ok(graded(grades::WHISPER, ratio, format!("{} 秒の音を実時間の {ratio} 倍の速さで文字起こし ({} 秒)", super::samples::TRANSCRIPTION_SECONDS, round1(elapsed.as_secs_f64())), vec![metric("real_time_ratio", ratio, "x real time")]))
}

async fn ocr(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let service = AiService::for_row(state.serving.http.ai.clone(), row);
    let picture = super::samples::ocr_png();
    load(&service, row, cancel).await?;
    // Twice: the first is dropped, the second is the time.
    let mut elapsed = Duration::ZERO;
    for _ in 0..2 {
        let started = Instant::now();
        within(cancel, CALL_TIMEOUT, service.ocr(&picture, "benchmark.png", "image/png", "auto", CALL_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
        elapsed = started.elapsed();
    }
    Ok(per_picture(grades::OCR, elapsed, "1 枚の文字認識"))
}

async fn faces(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let service = AiService::for_row(state.serving.http.ai.clone(), row);
    let picture = super::samples::face_png();
    load(&service, row, cancel).await?;
    let mut elapsed = Duration::ZERO;
    for _ in 0..2 {
        let started = Instant::now();
        let inputs = [ImageInput { bytes: &picture, frame_ms: Some(0) }];
        let results = within(cancel, CALL_TIMEOUT, service.faces::<Value>(&inputs, CALL_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
        elapsed = started.elapsed();
        // An answer of the engine for the picture that says it failed is a failure.
        if let Some(error) = results.first().and_then(|result| result.get("error")).filter(|error| !error.is_null()) {
            return Err(upstream(row, &error.to_string()));
        }
    }
    Ok(per_picture(grades::FACES, elapsed, "1 枚の顔検出"))
}

/// A measurement of one picture: its time, graded, and the pictures a second that is.
/// One picture's background taken away (the mesh's 512x512 sphere, by the engine's first model), as
/// `POST /v1/images/background-removal` asks: twice, the first dropped (it loads the model). Not
/// graded: there is no old screen's step for it, and its time is mostly the model's side (1024).
async fn background_removal(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let service = AiService::for_row(state.serving.http.ai.clone(), row);
    let picture = super::samples::mesh_png();
    load(&service, row, cancel).await?;
    let mut elapsed = Duration::ZERO;
    for _ in 0..2 {
        let started = Instant::now();
        let output = ai_router_core::ai_service_client::CutOutput::Rgba;
        within(cancel, CALL_TIMEOUT, service.remove_background(&picture, "benchmark.png", "image/png", None, output, CALL_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
        elapsed = started.elapsed();
    }
    let ms = ms_of(elapsed);
    let per_second = round1(1000.0 / ms.max(1.0));
    Ok(ungraded(format!("512x512 の絵 1 枚の背景を消す {ms} ms ({per_second} 枚/秒)"), vec![metric("latency_ms", ms, "ms"), metric("images_per_second", per_second, "images/s")]))
}

fn per_picture(scale: Scale, elapsed: Duration, what: &str) -> Measured {
    let ms = ms_of(elapsed);
    let per_second = round1(1000.0 / ms.max(1.0));
    graded(scale, ms, format!("{what} {ms} ms ({per_second} 枚/秒)"), vec![metric("latency_ms", ms, "ms"), metric("images_per_second", per_second, "images/s")])
}

async fn clip(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let service = AiService::for_row(state.serving.http.ai.clone(), row);
    let queries: Vec<String> = CLIP_QUERIES.iter().map(|query| query.to_string()).collect();
    load(&service, row, cancel).await?;
    let mut elapsed = Duration::ZERO;
    for _ in 0..2 {
        let started = Instant::now();
        within(cancel, CALL_TIMEOUT, service.encode_text(&queries, CALL_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
        elapsed = started.elapsed();
    }
    let ms = ms_of(elapsed);
    let per_second = round1(queries.len() as f64 * 1000.0 / ms.max(1.0));
    Ok(graded(grades::CLIP, ms, format!("{} 語の検索語を一度に符号化 {ms} ms ({per_second} 語/秒)", queries.len()), vec![metric("latency_ms", ms, "ms"), metric("queries_per_second", per_second, "queries/s")]))
}

// ------------------------------------------------------------------ speech

async fn speech(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let engine = SpeechEngine::for_row(state.serving.http.ai.clone(), row).ok_or_else(|| Fail::new("unsupported", "この行は読み上げのエンジンとして読めません。"))?;
    let voices = within(cancel, ASK_TIMEOUT, engine.voices(ASK_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
    // A Japanese voice when there is one, as the old benchmark chose.
    let voice = voices.iter().find(|voice| voice.lang == "ja").or(voices.first()).ok_or_else(|| Fail::new("no_voice", "エンジンが声を 1 つも挙げませんでした。"))?;
    let text = if voice.lang == "ja" { SPEECH_JA } else { SPEECH_EN };
    let request = SpeechRequest { text, voice: &voice.id, speed: 1.0, lang: &voice.lang };
    match &engine {
        SpeechEngine::Protocol(service) => load(service, row, cancel).await?,
        // The wrapper has no load: its first reading may start the engines, and is not the one measured.
        SpeechEngine::Wrapper(_) => {
            within(cancel, LONG_TIMEOUT, engine.speech(&request, &ReadingSettings::default(), LONG_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
        }
    }
    let started = Instant::now();
    let sound = within(cancel, LONG_TIMEOUT, engine.speech(&request, &ReadingSettings::default(), LONG_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
    let elapsed = started.elapsed();
    let length = crate::speech_text::seconds(&sound).filter(|seconds| *seconds > 0.0).ok_or_else(|| Fail::new("unreadable_audio", "エンジンの音声の長さを読めませんでした。"))?;
    let ratio = round2(length / elapsed.as_secs_f64().max(0.001));
    Ok(ungraded(format!("{} 秒の音声を実時間の {ratio} 倍の速さで合成", round1(length)), vec![metric("real_time_ratio", ratio, "x real time")]))
}

// -------------------------------------------------------------- separation

async fn separation(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let service = AiService::for_row(state.serving.http.ai.clone(), row);
    let models = within(cancel, ASK_TIMEOUT, service.separation_models(ASK_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
    // The engine's first model that the row allows: what a call that names none is given.
    let model = row.permitted_models(&models, |model| model.id.as_str()).into_iter().next().ok_or_else(|| Fail::new("no_model", "エンジンが、この行に許されたモデルを 1 つも挙げませんでした。"))?;
    let options = SeparationOptions { model: model.id.clone(), stems: None };
    let sound = Sample::make(state, &super::samples::separation_wav()).await?;
    load(&service, row, cancel).await?;
    let started = Instant::now();
    // The start is not raced against the cancel: the engine may have made the job, and its id is in the answer.
    let job = service.separate(&sound.0, &options, START_TIMEOUT).await.map_err(|error| upstream(row, &error))?;
    let finished = service.await_job(&job.id, cancel, state.benchmarks.limits().total, |_| {}).await.map_err(|error| upstream(row, &error));
    let elapsed = started.elapsed();
    let _ = service.delete_job(&job.id, START_TIMEOUT).await;
    let finished = finished?;
    if finished.outputs.is_empty() {
        return Err(Fail::new("no_output", "エンジンのジョブは、何も作りませんでした。"));
    }
    let ratio = round2(f64::from(super::samples::SEPARATION_SECONDS) / elapsed.as_secs_f64().max(0.001));
    Ok(ungraded(format!("{} 秒の音を実時間の {ratio} 倍の速さで分離 (モデル {})", super::samples::SEPARATION_SECONDS, model.id), vec![metric("real_time_ratio", ratio, "x real time"), metric("duration_ms", ms_of(elapsed), "ms")]))
}

// ------------------------------------------------------------- generators

fn duration_measured(what: String, elapsed: Duration) -> Measured {
    let ms = ms_of(elapsed);
    ungraded(format!("{what}: {} 秒", round1(elapsed.as_secs_f64())), vec![metric("duration_ms", ms, "ms")])
}

async fn image_gen(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let service = AiService::for_row(state.serving.http.ai.clone(), row);
    // 512, or the row's own longest side when that is less (a multiple of 16: `image_side_limit`).
    let side = 512.min(row.image_side_limit());
    let request = ImageRequest { prompt: "a red circle on a white background".to_string(), negative: None, width: side, height: side, count: 1, seed: Some(1), steps: None, strength: None };
    load(&service, row, cancel).await?;
    let started = Instant::now();
    let job = service.generate_image(&request, START_TIMEOUT).await.map_err(|error| upstream(row, &error))?;
    let finished = service.await_job(&job.id, cancel, state.benchmarks.limits().total, |_| {}).await.map_err(|error| upstream(row, &error));
    let elapsed = started.elapsed();
    let _ = service.delete_job(&job.id, START_TIMEOUT).await;
    if finished?.outputs.is_empty() {
        return Err(Fail::new("no_output", "エンジンのジョブは、何も作りませんでした。"));
    }
    Ok(duration_measured(format!("{side}x{side} の画像 1 枚"), elapsed))
}

async fn music(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let engine = MusicEngine::for_row(state.serving.http.ai.clone(), row).ok_or_else(|| Fail::new("unsupported", "この行は音楽のエンジンとして読めません。"))?;
    let capabilities = within(cancel, ASK_TIMEOUT, engine.capabilities(ASK_TIMEOUT)).await?.map_err(|error| upstream(row, &error))?;
    let timed = capabilities.length.takes_seconds();
    // The old benchmark's: no lyrics where the engine can do without, 10 seconds where it is asked a length
    // (a capped engine stops there too).
    let lyrics = (!(timed && capabilities.instrumental)).then(|| "[Verse]\nla la la, the morning light\n".to_string());
    // Never under the engine's shortest (ACE-Step's is 10: ace-step-music-gen-2026-12-12.md).
    let seconds = 10.min(row.music_seconds_limit()).min(capabilities.max_seconds).max(capabilities.min_seconds);
    let ask = MusicAskWire {
        tags: "piano, calm".to_string(),
        lyrics,
        duration: timed.then_some(seconds),
        seed: 1,
        plan: capabilities.plans.contains(&MusicPlan::Off).then_some(MusicPlan::Off),
        score: None,
        only_score: false,
        candidates: 1,
        quality: None,
        score_format: None,
    };
    if let Some(service) = engine.loadable() {
        load(service, row, cancel).await?;
    }
    let key = format!("bench_{:016x}", rand::random::<u64>());
    let started = Instant::now();
    let id = engine.start(&ask, &key, cancel).await.map_err(|error| upstream(row, &error))?;
    let done = engine.await_done(&id, cancel, |_| {}).await.map_err(|error| upstream(row, &error));
    let elapsed = started.elapsed();
    engine.finish(&id).await;
    let done = done?;
    if done.songs.is_empty() {
        return Err(Fail::new("no_output", done.failures.first().cloned().unwrap_or_else(|| "エンジンのジョブは、何も作りませんでした。".to_string())));
    }
    let what = match ask.duration {
        Some(seconds) => format!("{seconds} 秒の曲"),
        None => "歌詞の長さの曲".to_string(),
    };
    Ok(duration_measured(what, elapsed))
}

async fn video(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let engine = Hyperflow::for_row(state.serving.http.ai.clone(), row);
    // The fewest frames the row's `max_duration` allows, at the smallest size the engine takes.
    let frames = hyperflow::frames_within(row.video_seconds_limit()).into_iter().min().ok_or_else(|| Fail::new("invalid_row", "この行の max_duration は、エンジンの最短の動画より短いです。"))?;
    let res = hyperflow::RESOLUTIONS[0].to_string();
    let request = VideoRequest { prompt: "a red ball rolling on a white floor".to_string(), steps: hyperflow::STEPS_DEFAULT, frames, res: res.clone(), seed: 1, first: None };
    // The engine has no load: a model that was not loaded is loaded by the job, which the time then includes.
    let included = loaded_by_the_job(state, row).await;
    let limit = state.benchmarks.limits().total;
    let give_up_at = Instant::now() + limit;
    let started = Instant::now();
    let id = engine.submit(&request, cancel, give_up_at).await.map_err(|error| upstream(row, &error))?;
    engine.await_job(&id, cancel, limit, |_| {}).await.map_err(|error| upstream(row, &error.to_string()))?;
    let mut measured = duration_measured(format!("{frames} フレーム ({res}) の動画 1 本"), started.elapsed());
    if included {
        measured.summary.push_str(" (モデルの読み込みを含む)");
    }
    Ok(measured)
}

async fn mesh(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    let engine = Triposr::for_row(state.serving.http.ai.clone(), row);
    let picture = Sample::make(state, &super::samples::mesh_png()).await?;
    let output = Sample(state.files.temp_path().map_err(|_| Fail::new("internal", "仮置きの場所を作れませんでした。"))?);
    let request = MeshRequest { image: &picture.0, format: MeshFormat::Glb, mc_resolution: MC_RESOLUTION_DEFAULT, remove_background: true, foreground_ratio: FOREGROUND_RATIO_DEFAULT };
    let included = loaded_by_the_job(state, row).await;
    checked_cancel(cancel)?;
    // As the mesh job does: the request is held to its end, not raced against a cancel (the engine goes on with an
    // inference whose connection is cut, and holds its lock), and the row is not found down while it is held.
    let held = state.liveness.hold(&row.url);
    let started = Instant::now();
    let made = engine.generate(&request, &output.0, MESH_MAX_BYTES.min(state.files.config().max_file_bytes()), GENERATE_TIMEOUT, |_| {}).await;
    let elapsed = started.elapsed();
    if matches!(made, Err(GenerateError::NoAnswer(_))) {
        let _ = engine.settle_after_timeout(SETTLE_TIMEOUT).await;
    }
    drop(held);
    match made {
        Ok(_) => {}
        Err(GenerateError::OutOfMemory) => return Err(Fail::new("out_of_memory", "エンジンのメモリが足りませんでした (HTTP 507)。")),
        Err(GenerateError::NoAnswer(said)) | Err(GenerateError::Failed(said)) => return Err(upstream(row, &said)),
    }
    checked_cancel(cancel)?;
    let mut measured = duration_measured("512x512 の絵 1 枚からの 3D メッシュ".to_string(), elapsed);
    if included {
        measured.summary.push_str(" (モデルの読み込みを含む)");
    }
    Ok(measured)
}

/// One TRELLIS.2 job of the defaults (`512`, a glb), as the mesh job makes it: started with an id of the
/// benchmark's own, followed to its end, its mesh taken and checked, and let go on the engine. A cancel stops
/// the job on the engine and waits for it, as the mesh job's does.
async fn mesh_trellis2(state: &AppState, row: &AiEndpoint, cancel: &CancellationToken) -> Result<Measured, Fail> {
    use ai_router_core::ai_service_client::trellis2::{self, JobEnd, MeshJobRequest, Trellis2};
    let engine = Trellis2::for_row(state.serving.http.ai.clone(), row);
    let image = super::samples::mesh_png();
    let output = Sample(state.files.temp_path().map_err(|_| Fail::new("internal", "仮置きの場所を作れませんでした。"))?);
    let request = MeshJobRequest {
        id: format!("benchmark_{:016x}", rand::random::<u64>()),
        format: MeshFormat::Glb,
        pipeline: trellis2::PIPELINE_DEFAULT.to_string(),
        seed: 1,
        ss_steps: trellis2::STEPS_DEFAULT,
        shape_steps: trellis2::STEPS_DEFAULT,
        tex_steps: trellis2::STEPS_DEFAULT,
        ss_guidance: trellis2::SS_GUIDANCE_DEFAULT,
        shape_guidance: trellis2::SHAPE_GUIDANCE_DEFAULT,
        tex_guidance: trellis2::TEX_GUIDANCE_DEFAULT,
        decimation_target: trellis2::DECIMATION_DEFAULT,
        texture_size: trellis2::TEXTURE_SIZE_DEFAULT,
        texture_format: trellis2::TEXTURE_FORMAT_DEFAULT.to_string(),
        remesh: true,
        remove_background: true,
        foreground_ratio: trellis2::FOREGROUND_RATIO_DEFAULT,
    };
    // An engine left idle has let its models go: its job reads them from the disk first, which the time then includes.
    let included = engine.models_in_memory(Duration::from_secs(10)).await == Some(false);
    checked_cancel(cancel)?;
    let give_up_at = Instant::now() + state.benchmarks.limits().total.min(trellis2::JOB_MAX_WAIT);
    let started = Instant::now();
    engine.submit(&request, &image, cancel, give_up_at).await.map_err(|error| upstream(row, &error))?;
    let job = match engine.await_job(&request.id, cancel, give_up_at, |_| {}).await {
        Ok(job) => job,
        Err(JobEnd::Cancelled) => return Err(Fail::cancelled()),
        Err(JobEnd::OutOfMemory(_)) => return Err(Fail::new("out_of_memory", "エンジンのメモリが足りませんでした (out_of_memory)。")),
        Err(error) => return Err(upstream(row, &error.to_string())),
    };
    let elapsed = started.elapsed();
    let fetched = engine.fetch_output(&job, MeshFormat::Glb, &output.0, trellis2::MESH_MAX_BYTES.min(state.files.config().max_file_bytes()), cancel).await;
    engine.delete_job(&request.id, Duration::from_secs(30)).await;
    fetched.map_err(|error| upstream(row, &error))?;
    checked_cancel(cancel)?;
    let mut measured = duration_measured("512x512 の絵 1 枚からの 3D メッシュ (パイプライン 512、glb)".to_string(), elapsed);
    if included {
        measured.summary.push_str(" (モデルの読み込みを含む)");
    }
    Ok(measured)
}

/// Whether the engine of an own-API row says its model is not loaded, so that its job loads it.
async fn loaded_by_the_job(state: &AppState, row: &AiEndpoint) -> bool {
    matches!(own_api::state_of(&state.serving.http.ai, row, Duration::from_secs(10)).await, Some(Ok(state)) if state.loaded == Some(false))
}
