//! `POST /v1/jobs`: the long work of the engines, in one request
//! (router-holds-no-files-2026-11-20.md J3, J4).
//!
//! ```text
//! POST /v1/jobs   multipart/form-data
//!   spec   (application/json) {"kind": "separation", "model": "<row>", "engine"?, "priority"?,
//!                              "params": {"separation_model": "…", "stems": ["vocals"]}}
//!   input  (a file, when the kind reads one)
//!   -> 200 multipart/mixed, streamed until the job ends: `progress` and `heartbeat` events
//!      (application/json parts), one part for each file the job made (the bytes, with
//!      `X-AI-Output-Meta`), and a last `done` or `failed`.
//! ```
//!
//! The kinds are `separation` (a sound into its stems), `music` (a song and its
//! score, from tags and lyrics), `cover` (a song made on the melody of a
//! recording), `upscale` (a picture enlarged by realesrgan, a program of
//! this machine and not a row of the table: `upscale`), `video` (a clip with its
//! sound from a prompt and, if given, a first picture: a `hyperflow` row,
//! `video_job`) and `mesh` (a 3D mesh from a picture: a `triposr` row,
//! `mesh_job`; or a `trellis2` row). The one input file is the part `input`, whatever the kind. The
//! job reads it from the work directory, makes what its engine takes from it,
//! and streams what the engine makes: nothing of the caller's is kept when the
//! request is over, and a caller that goes away ends the job.
//!
//! What can be checked without waiting is checked when the job is asked for (a
//! `400` with a code, the engine's own lists and abilities asked first, before
//! the answer begins); the job then waits for its engine's turn like any call,
//! and says as it goes how far it is (`stream`).

use crate::api::{ApiError, AppState, Principal};
use crate::calls::{upstream_failed, Call, Wanted};
use crate::chat_request::invalid;
use crate::completion::requested_class;
use crate::engine_info::{Need, SongNeed};
use crate::inputs::{read_form, FormLimits, Input};
use crate::job_runner::Work;
use crate::jobs::Kind;
use crate::{image_api, mesh_job, video_job};
use crate::policy::ServiceKind;
use crate::sniff::Kind as FileKind;
use crate::upscale::ImageError;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Extension;
use ai_router_core::ai_service_client::heavy::{JOB_OUTPUTS_MAX, MUSIC_LYRICS_MAX_CHARS, MUSIC_TAGS_MAX_CHARS, SCORE_MAX_CHARS};
use ai_router_core::ai_service_client::music::{MusicAskWire, MusicCapabilities, MusicEngine, MusicLength, MusicPlan, MusicQuality, ScoreFormat};
use ai_router_core::ai_service_client::{AiService, ImageRequest, SeparationOptions};
use ai_router_core::ai_services::Family;
use crate::upscale_models::{ImageUpscaleModelSpec, IMAGE_UPSCALE_MODELS};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

/// The most a job's `spec` part may be (a score of 64,000 characters, in any script, and the rest).
const SPEC_MAX_BYTES: usize = 512 * 1024;
/// How long the engine may take to answer what it can do.
const ASK_TIMEOUT: Duration = Duration::from_secs(30);
/// The most songs one YuE2-Turbo job makes (a pair).
const MUSIC_CANDIDATES_MAX: u8 = 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    kind: String,
    #[serde(default)]
    model: Option<String>,
    /// The kind of engine, by its name in the table (`music-gen`, `ace-step`, `yue2-turbo`)
    /// that makes a song or a cover, or (`triposr`, `trellis2`) a mesh, for a caller that names
    /// no row: only its rows are given the job (ace-step-service-2026-12-12.md).
    #[serde(default)]
    engine: Option<String>,
    #[serde(default)]
    params: Option<Value>,
    #[serde(default)]
    priority: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct SeparationParams {
    #[serde(default)]
    separation_model: Option<String>,
    #[serde(default)]
    stems: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MusicParams {
    tags: String,
    #[serde(default)]
    lyrics: Option<String>,
    #[serde(default)]
    duration: Option<u32>,
    #[serde(default)]
    seed: Option<u32>,
    #[serde(default)]
    plan: Option<String>,
    #[serde(default)]
    score: Option<String>,
    #[serde(default)]
    only_score: Option<bool>,
    #[serde(default)]
    candidates: Option<u8>,
    #[serde(default)]
    quality: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CoverParams {
    #[serde(default)]
    tags: Option<String>,
    /// The words the cover is sung to; none makes an instrumental, for an
    /// engine that makes one, or a score-only transcription when `only_score`
    /// is true.
    #[serde(default)]
    lyrics: Option<String>,
    #[serde(default)]
    seed: Option<u32>,
    #[serde(default)]
    plan: Option<String>,
    #[serde(default)]
    only_score: Option<bool>,
    #[serde(default)]
    quality: Option<String>,
    /// A score alone written as `abc` (the protocol's way), `json`, `midi` or `all`
    /// (music-gen-transcribe-formats-2026-12-14.md).
    #[serde(default)]
    score_format: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct UpscaleParams {
    #[serde(default)]
    upscale_model: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImageParams {
    prompt: String,
    #[serde(default, alias = "negative")]
    negative_prompt: Option<String>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default, alias = "count")]
    n: Option<u32>,
    #[serde(default)]
    seed: Option<u32>,
    #[serde(default)]
    steps: Option<u32>,
}

/// The model of an upscale: the one named, else the first (which a calling app's own
/// upscale takes by default too).
fn upscale_model(params: UpscaleParams) -> Result<&'static ImageUpscaleModelSpec, ApiError> {
    match params.upscale_model.as_deref().map(str::trim).filter(|model| !model.is_empty()) {
        Some(wanted) => IMAGE_UPSCALE_MODELS.iter().find(|spec| spec.id == wanted).ok_or_else(|| invalid("unknown_upscale_model")),
        None => Ok(&IMAGE_UPSCALE_MODELS[0]),
    }
}

/// What the row of a job must be able to do, read from the params before they
/// are checked (a misspelt one is refused later, by its own code): the
/// separation model named, the length of a song asked.
fn need_of(kind: Kind, params: Option<&Value>) -> Option<Need<'_>> {
    let params = params?;
    match kind {
        Kind::Separation => params.get("separation_model")?.as_str().map(str::trim).filter(|model| !model.is_empty()).map(Need::SeparationModel),
        Kind::Music => Some(Need::Song(SongNeed {
            seconds: params.get("duration").and_then(Value::as_u64).and_then(|seconds| u32::try_from(seconds).ok()),
            instrumental: params.get("lyrics").is_none_or(Value::is_null),
            plan: plan_of(params),
            score: params.get("score").is_some_and(Value::is_string) || only_score_of(params),
            candidates: params.get("candidates").and_then(Value::as_u64).is_some_and(|count| count > 1),
            cover: false,
            quality: quality_of(params),
            score_format: None,
        })),
        // A cover takes no seconds, and its words may be left out (an instrumental, or a score alone).
        Kind::Cover => Some(Need::Song(SongNeed {
            instrumental: !only_score_of(params) && params.get("lyrics").and_then(Value::as_str).is_none_or(|lyrics| lyrics.trim().is_empty()),
            plan: plan_of(params),
            score: only_score_of(params),
            cover: true,
            quality: quality_of(params),
            score_format: params.get("score_format").and_then(Value::as_str).and_then(ScoreFormat::parse),
            ..SongNeed::default()
        })),
        Kind::Image => {
            let side = params.get("size").and_then(Value::as_str).and_then(|size| image_api::parse_size(Some(size)).ok().flatten()).map_or(0, |(width, height)| width.max(height));
            let count = params.get("n").or_else(|| params.get("count")).and_then(Value::as_u64).and_then(|count| u32::try_from(count).ok()).filter(|count| (1..=8).contains(count)).unwrap_or(1);
            Some(Need::Picture { side, count })
        }
        Kind::Upscale | Kind::Video | Kind::Mesh => None,
    }
}

fn plan_of(params: &Value) -> Option<MusicPlan> {
    params.get("plan").and_then(Value::as_str).and_then(MusicPlan::parse)
}

fn quality_of(params: &Value) -> Option<MusicQuality> {
    params.get("quality").and_then(Value::as_str).and_then(MusicQuality::parse)
}

/// The quality a song asks for, if any: one of the protocol's steps, which the row's engine
/// says it takes (music-gen-yue2-recommendations-2026-12-14.md).
fn check_quality(asked: Option<&str>, abilities: &MusicCapabilities) -> Result<Option<MusicQuality>, ApiError> {
    let Some(text) = asked.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    let quality = MusicQuality::parse(text).ok_or_else(|| invalid("invalid_quality"))?;
    if !abilities.takes_quality(quality) {
        return Err(invalid("quality_not_supported"));
    }
    Ok(Some(quality))
}

/// What a score of a recording is written as: none or `abc` is the protocol's way (`None`); the
/// others a score alone, of an engine that said it writes them (music-gen-transcribe-formats-2026-12-14.md).
fn check_score_format(asked: Option<&str>, only_score: bool, abilities: &MusicCapabilities) -> Result<Option<ScoreFormat>, ApiError> {
    let Some(text) = asked.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    let format = ScoreFormat::parse(text).ok_or_else(|| invalid("invalid_score_format"))?;
    if !only_score {
        return Err(invalid("invalid_score_format"));
    }
    if format == ScoreFormat::Abc {
        return Ok(None);
    }
    if !abilities.writes_score_as(format) {
        return Err(invalid("score_format_not_supported"));
    }
    Ok(Some(format))
}

fn only_score_of(params: &Value) -> bool {
    params.get("only_score").and_then(Value::as_bool).unwrap_or(false)
}

fn params<T: for<'de> Deserialize<'de>>(value: Option<Value>) -> Result<T, ApiError> {
    serde_json::from_value(value.unwrap_or_else(|| Value::Object(Default::default()))).map_err(|_| invalid("invalid_params"))
}

fn seed_of(seed: Option<u32>) -> u32 {
    seed.unwrap_or_else(rand::random)
}

fn service_of(kind: Kind) -> ServiceKind {
    match kind {
        Kind::Separation => ServiceKind::Separation,
        Kind::Upscale => ServiceKind::Upscale,
        Kind::Music | Kind::Cover => ServiceKind::Music,
        Kind::Image => ServiceKind::ImageGen,
        Kind::Video => ServiceKind::VideoGen,
        Kind::Mesh => ServiceKind::MeshGen,
    }
}

/// What a kind takes as its input file.
enum InputRule {
    /// None: a request that names one is refused (`input_not_expected`).
    No,
    /// One of these kinds of file, and a request without one is refused (`input_missing`).
    Needs(&'static [FileKind]),
    /// One of these kinds of file if the request gives one (a video's first picture).
    May(&'static [FileKind]),
}

fn input_rule(kind: Kind) -> InputRule {
    match kind {
        Kind::Separation | Kind::Cover => InputRule::Needs(&[FileKind::Audio, FileKind::Video]),
        Kind::Upscale | Kind::Mesh => InputRule::Needs(&[FileKind::Image]),
        Kind::Video => InputRule::May(&[FileKind::Image]),
        Kind::Music | Kind::Image => InputRule::No,
    }
}

/// The tags and the lyrics of a song as the engine takes them.
fn check_text(tags: &str, lyrics: Option<&str>) -> Result<(), ApiError> {
    if tags.trim().is_empty() || tags.chars().count() > MUSIC_TAGS_MAX_CHARS {
        return Err(invalid("invalid_tags"));
    }
    if lyrics.is_some_and(|text| text.chars().count() > MUSIC_LYRICS_MAX_CHARS) {
        return Err(invalid("invalid_lyrics"));
    }
    Ok(())
}

/// What the engine of a separation row may be asked: the model (one the row's
/// admin allows and the engine has) and the stems it makes.
async fn separation_options(state: &AppState, call: &Call, params: SeparationParams) -> Result<SeparationOptions, ApiError> {
    let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
    let listed = service.separation_models(ASK_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?;
    let permitted: Vec<_> = call.row.permitted_models(&listed, |model| &model.id).into_iter().filter(|model| !model.stems.is_empty() && model.stems.len() <= JOB_OUTPUTS_MAX).collect();
    let model = match params.separation_model.as_deref().map(str::trim).filter(|model| !model.is_empty()) {
        Some(wanted) => permitted.iter().find(|model| model.id == wanted).ok_or_else(|| invalid("unknown_separation_model"))?,
        None => permitted.first().ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error"))?,
    };
    let stems = match params.stems {
        None => None,
        Some(stems) => {
            if stems.is_empty() || stems.iter().any(|stem| !model.stems.contains(stem)) {
                return Err(invalid("invalid_stems"));
            }
            Some(stems)
        }
    };
    Ok(SeparationOptions { model: model.id.clone(), stems })
}

/// A song as the engine of `call`'s row can make it: the fields the engine
/// says it takes, and no others.
async fn music_ask(state: &AppState, call: &Call, params: MusicParams) -> Result<MusicAskWire, ApiError> {
    check_text(&params.tags, params.lyrics.as_deref())?;
    let engine = MusicEngine::for_row(state.serving.http.ai.clone(), &call.row).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
    let abilities = engine.capabilities(ASK_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?;
    let plan = match params.plan.as_deref() {
        None => None,
        Some(text) => Some(MusicPlan::parse(text).ok_or_else(|| invalid("invalid_plan"))?),
    };
    let only_score = params.only_score.unwrap_or(false);
    let candidates = params.candidates.unwrap_or(1);
    if candidates == 0 || candidates > MUSIC_CANDIDATES_MAX {
        return Err(invalid("invalid_candidates"));
    }
    if candidates > 1 && !engine.is_turbo() {
        return Err(invalid("candidates_not_supported"));
    }
    if params.lyrics.is_none() && !abilities.instrumental {
        return Err(invalid("lyrics_required"));
    }
    match (abilities.length, params.duration) {
        (MusicLength::Duration, None) => return Err(invalid("duration_required")),
        (MusicLength::Duration | MusicLength::Capped, Some(seconds)) if !abilities.takes_seconds(seconds, call.row.music_seconds_limit()) => return Err(invalid("invalid_duration")),
        (MusicLength::Lyrics, Some(_)) => return Err(invalid("duration_not_accepted")),
        _ => {}
    }
    if plan.is_some_and(|plan| !abilities.plans.contains(&plan)) {
        return Err(invalid("plan_not_supported"));
    }
    if let Some(score) = &params.score {
        if !abilities.scores() {
            return Err(invalid("score_not_supported"));
        }
        if score.trim().is_empty() || score.chars().count() > SCORE_MAX_CHARS {
            return Err(invalid("invalid_score"));
        }
    }
    if only_score && !abilities.scores() {
        return Err(invalid("only_score_not_supported"));
    }
    let quality = check_quality(params.quality.as_deref(), &abilities)?;
    // An instrumental from a score the caller wrote: the score's sung
    // melody is moved to its instrument voice first, as the protocol has
    // it (the engine is given no lyrics to sing it by).
    let score = match (&params.lyrics, params.score) {
        (None, Some(score)) => Some(ai_router_core::music_score::instrumental(&score)),
        (_, score) => score,
    };
    Ok(MusicAskWire { tags: params.tags, lyrics: params.lyrics, duration: params.duration, seed: seed_of(params.seed), plan, score, only_score, candidates, quality, score_format: None })
}

/// A cover as the engine of `call`'s row can make it: the engine must take
/// a recording, and the words are the caller's — or none, for an engine
/// that makes an instrumental (YuE2-Turbo never does, so a cover of its
/// rows still takes words, as it always has).
async fn cover_ask(state: &AppState, call: &Call, params: CoverParams) -> Result<MusicAskWire, ApiError> {
    let only_score = params.only_score.unwrap_or(false);
    let plan = params
        .plan
        .as_deref()
        .map(str::trim)
        .filter(|plan| !plan.is_empty())
        .map(|plan| MusicPlan::parse(plan).ok_or_else(|| invalid("invalid_plan")))
        .transpose()?;
    let tags = match params.tags.as_deref().map(str::trim).filter(|tags| !tags.is_empty()) {
        Some(tags) => tags.to_string(),
        None if only_score => "transcribe".to_string(),
        None => return Err(invalid("tags_required")),
    };
    check_text(&tags, params.lyrics.as_deref())?;
    let engine = MusicEngine::for_row(state.serving.http.ai.clone(), &call.row).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
    let abilities = engine.capabilities(ASK_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?;
    if !abilities.audio_input {
        return Err(invalid("audio_input_not_supported"));
    }
    if only_score && (engine.is_turbo() || !abilities.scores()) {
        return Err(invalid("only_score_not_supported"));
    }
    if only_score && matches!(plan, Some(MusicPlan::Off)) {
        return Err(invalid("invalid_plan"));
    }
    if let Some(plan) = plan {
        if !abilities.plans.contains(&plan) {
            return Err(invalid("invalid_plan"));
        }
    }
    let lyrics = match params.lyrics.filter(|text| !text.trim().is_empty()) {
        Some(text) => Some(text),
        None if only_score || abilities.instrumental => None,
        None => return Err(invalid("lyrics_required")),
    };
    let quality = check_quality(params.quality.as_deref(), &abilities)?;
    let score_format = check_score_format(params.score_format.as_deref(), only_score, &abilities)?;
    Ok(MusicAskWire { tags, lyrics, duration: None, seed: seed_of(params.seed), plan, score: None, only_score, candidates: 1, quality, score_format })
}

fn image_request(call: &Call, params: ImageParams) -> Result<ImageRequest, ApiError> {
    let ask = image_api::ImageAsk {
        prompt: image_api::check_prompt(&params.prompt)?,
        negative: image_api::check_negative(params.negative_prompt.as_deref())?,
        count: image_api::check_count(params.n)?,
        size: image_api::parse_size(params.size.as_deref())?,
        seed: params.seed,
        steps: image_api::check_steps(params.steps)?,
        strength: None,
    };
    image_api::request_for_limits(call.row.image_count_limit(), call.row.image_side_limit(), &ask)
}

pub async fn create(State(state): State<AppState>, Extension(principal): Extension<Principal>, request: Request) -> Result<Response, ApiError> {
    let token = principal.0;
    let headers = request.headers().clone();
    // A token that may not ask for jobs is refused before anything of its body is read.
    if !token.policy.jobs {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "jobs_not_allowed"));
    }
    let mut form = read_form(&state, &token.id, request, FormLimits { file_fields: &["input"], max_files: 1, max_total: state.files.config().max_file_bytes(), long_texts: &[("spec", SPEC_MAX_BYTES)] }).await?;
    let request: Spec = serde_json::from_str(form.text("spec").ok_or_else(|| invalid("spec_missing"))?).map_err(|_| invalid("invalid_spec"))?;
    let kind = Kind::parse(request.kind.trim()).ok_or_else(|| invalid("invalid_kind"))?;
    // A cover is YuE2-Turbo's, or a music-gen engine's when the caller names that family; a song by the family the caller names, or any.
    // The engine is named as the table names it; its family says what it does (`ace-step` speaks `music-gen`'s protocol).
    let named = request.engine.as_deref().map(|name| ai_router_core::ai_services::get(name.trim()).ok_or_else(|| invalid("invalid_engine"))).transpose()?;
    let engine = named.map(|spec| spec.family);
    let family = match (kind, engine) {
        (Kind::Cover, None | Some(Family::Yue2Turbo)) => Some(Family::Yue2Turbo),
        (Kind::Cover, Some(Family::MusicGen)) => Some(Family::MusicGen),
        (Kind::Music, Some(family @ (Family::MusicGen | Family::Yue2Turbo))) => Some(family),
        (Kind::Mesh, Some(family @ (Family::Triposr | Family::Trellis2))) => Some(family),
        // A mesh by the family its params are of, when the caller names no row (mesh_job::family_of_params).
        (Kind::Mesh, None) if request.model.as_deref().map(str::trim).is_none_or(str::is_empty) => mesh_job::family_of_params(request.params.as_ref()),
        (_, None) => None,
        _ => return Err(invalid("invalid_engine")),
    };
    if !token.policy.allows_service(service_of(kind)) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    // The upscaler is a program of this machine: no row to name, and not there on a machine without it.
    if kind == Kind::Upscale {
        if request.model.as_deref().map(str::trim).is_some_and(|model| !model.is_empty() && model != crate::upscale::ROW_ID) {
            return Err(ApiError::new(StatusCode::NOT_FOUND, "model_not_found"));
        }
        if !state.serving.upscale.offered() {
            return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down"));
        }
    }
    let uploaded = form.take_files("input").pop();
    let input = match (input_rule(kind), uploaded) {
        (InputRule::Needs(kinds) | InputRule::May(kinds), Some(upload)) => {
            let input = Input::from_upload(upload)?;
            input.must_be(kinds)?;
            Some(input)
        }
        (InputRule::Needs(_), None) => return Err(invalid("input_missing")),
        (InputRule::May(_), None) | (InputRule::No, None) => None,
        (InputRule::No, Some(_)) => return Err(invalid("input_not_expected")),
    };
    // A job is something a person waits for: the class of its own, unless the
    // request says one.
    let priority = request.priority.or_else(|| requested_class(&headers).ok().flatten().is_none().then(|| "user_job".to_string()));
    let need = need_of(kind, request.params.as_ref());
    let call = match kind {
        Kind::Upscale => Call::begin_builtin(&state, &token, &headers, ServiceKind::Upscale, priority.as_deref()).await?,
        _ => Call::begin(&state, &token, &headers, Wanted { model: request.model.as_deref(), priority: priority.as_deref(), family, service: named.map(|spec| spec.name.as_str()), need, ..Wanted::of(service_of(kind)) }).await?,
    };
    let work = match kind {
        Kind::Separation => Work::Separation { input: input.expect("a separation has its input"), options: separation_options(&state, &call, params(request.params)?).await? },
        Kind::Music => Work::Music { ask: music_ask(&state, &call, params(request.params)?).await? },
        Kind::Cover => Work::Cover { input: input.expect("a cover has its input"), ask: cover_ask(&state, &call, params(request.params)?).await? },
        Kind::Image => Work::Image { request: image_request(&call, params(request.params)?)? },
        Kind::Upscale => {
            let input = input.expect("an upscale has its input");
            let spec = upscale_model(params(request.params)?)?;
            // Looked at before the job waits: a picture that is not one, or too large, is a 400 now, not a failure after the queue.
            state.serving.upscale.check(&input.path).await.map_err(|error| match error {
                ImageError::Unreadable => invalid("unreadable_image"),
                ImageError::TooLarge => invalid("image_too_large"),
                ImageError::Failed => ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down"),
            })?;
            Work::Upscale { input, spec }
        }
        // The two engines of their own API: what is asked is read by the module of each (steps M1 and V1).
        Kind::Mesh => {
            let input = input.expect("a mesh has its input");
            let ask = mesh_job::ask_of(&state, &call, request.params).await?;
            // As for an upscale: a picture the child cannot read, or one too large, is a 400 now, not a failure after the queue.
            mesh_job::check_picture(&state, &input).await?;
            Work::Mesh { input, ask }
        }
        Kind::Video => {
            // Looked at before the job waits: a first picture that cannot be taken is a 400 now, not a failure after the queue.
            if let Some(picture) = &input {
                video_job::check_picture(&state, picture).await?;
            }
            Work::Video { input, ask: video_job::ask_of(&state, &call, request.params).await? }
        }
    };
    Ok(stream::answer(state, call, work))
}

mod stream;

#[cfg(test)]
mod cancel_race_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod upscale_tests;
