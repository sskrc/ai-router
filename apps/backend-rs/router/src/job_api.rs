//! `POST /v1/jobs`, `GET /v1/jobs`, `GET /v1/jobs/{id}` and `DELETE /v1/jobs/{id}`:
//! the long work of the engines (ai-router-2026-11-01.md section 6).
//!
//! ```text
//! POST /v1/jobs {"kind": "separation", "input": {"file_id": "file_…"}, "model": "<row>",
//!                "params": {"separation_model": "…", "stems": ["vocals"]}, "priority": "user_job"}
//!   -> 202 {"id": "job_…", "object": "job", "kind", "state": "queued", "progress", "stage", "error",
//!           "outputs": [{"file_id", "name", "mime_type", "bytes"}], "warnings": [], "created_at", "expires_at"}
//! ```
//!
//! The kinds are `separation` (a sound into its stems), `music` (a song and its
//! score, from tags and lyrics), `cover` (a song made on the melody of a
//! recording), `upscale` (a picture enlarged by realesrgan, a program of
//! this machine and not a row of the table: `upscale`), `video` (a clip with its
//! sound from a prompt and, if given, a first picture: a `hyperflow` row,
//! `video_job`) and `mesh` (a 3D mesh from a picture: a `triposr` row,
//! `mesh_job`). The input is a file the
//! token kept (`file_id`): the job reads it from the store, makes what its engine
//! takes from it, and keeps what the engine makes as files of the token's own
//! (they are read with `GET /v1/files/{id}`). The job is the token's alone.
//!
//! What can be checked without waiting is checked when the job is asked for (a
//! `400` with a code, the engine's own lists and abilities asked first); the
//! job then waits for its engine's turn like any call, and says as it goes how
//! far it is.

use crate::api::{ApiError, AppState, Principal};
use crate::calls::{upstream_failed, Call, Wanted};
use crate::chat_request::invalid;
use crate::completion::requested_class;
use crate::engine_info::Need;
use crate::files::{owner_of, FileError};
use crate::inputs::Input;
use crate::job_runner::{self, Work};
use crate::jobs::{self, Kind};
use crate::{image_api, mesh_job, video_job};
use crate::policy::ServiceKind;
use crate::sniff::Kind as FileKind;
use crate::upscale::ImageError;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use ai_router_core::ai_service_client::heavy::{JOB_OUTPUTS_MAX, MUSIC_LYRICS_MAX_CHARS, MUSIC_TAGS_MAX_CHARS, SCORE_MAX_CHARS};
use ai_router_core::ai_service_client::music::{MusicAskWire, MusicEngine, MusicLength, MusicPlan};
use ai_router_core::ai_service_client::{AiService, ImageRequest, SeparationOptions};
use ai_router_core::ai_services::Family;
use crate::upscale_models::{ImageUpscaleModelSpec, IMAGE_UPSCALE_MODELS};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

/// The most jobs a list shows.
const LIST_MAX: usize = 100;
/// How long the engine may take to answer what it can do.
const ASK_TIMEOUT: Duration = Duration::from_secs(30);
/// The most songs one YuE2-Turbo job makes (a pair).
const MUSIC_CANDIDATES_MAX: u8 = 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    kind: String,
    #[serde(default)]
    input: Option<InputRef>,
    #[serde(default)]
    model: Option<String>,
    /// The family of engine (`music-gen`, `yue2-turbo`) that makes a song or a
    /// cover, for a caller that names no row.
    #[serde(default)]
    engine: Option<String>,
    #[serde(default)]
    params: Option<Value>,
    #[serde(default)]
    priority: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputRef {
    file_id: String,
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
        Kind::Music => params.get("duration")?.as_u64().and_then(|seconds| u32::try_from(seconds).ok()).map(|seconds| Need::Song { seconds }),
        Kind::Image => {
            let side = params.get("size").and_then(Value::as_str).and_then(|size| image_api::parse_size(Some(size)).ok().flatten()).map_or(0, |(width, height)| width.max(height));
            let count = params.get("n").or_else(|| params.get("count")).and_then(Value::as_u64).and_then(|count| u32::try_from(count).ok()).filter(|count| (1..=8).contains(count)).unwrap_or(1);
            Some(Need::Picture { side, count })
        }
        Kind::Cover | Kind::Upscale | Kind::Video | Kind::Mesh => None,
    }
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
        (MusicLength::Duration, Some(seconds)) if seconds < 5 || seconds > abilities.max_seconds.min(call.row.music_seconds_limit()) => return Err(invalid("invalid_duration")),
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
    // An instrumental from a score the caller wrote: the score's sung
    // melody is moved to its instrument voice first, as the protocol has
    // it (the engine is given no lyrics to sing it by).
    let score = match (&params.lyrics, params.score) {
        (None, Some(score)) => Some(ai_router_core::music_score::instrumental(&score)),
        (_, score) => score,
    };
    Ok(MusicAskWire { tags: params.tags, lyrics: params.lyrics, duration: params.duration, seed: seed_of(params.seed), plan, score, only_score, candidates })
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
    let lyrics = match params.lyrics {
        Some(text) if !text.trim().is_empty() => Some(text),
        Some(_) => return Err(invalid("lyrics_required")),
        None if only_score || abilities.instrumental => None,
        None => return Err(invalid("lyrics_required")),
    };
    Ok(MusicAskWire { tags, lyrics, duration: None, seed: seed_of(params.seed), plan, score: None, only_score, candidates: 1 })
}

fn image_request(call: &Call, params: ImageParams) -> Result<ImageRequest, ApiError> {
    let ask = image_api::ImageAsk {
        prompt: image_api::check_prompt(&params.prompt)?,
        negative: image_api::check_negative(params.negative_prompt.as_deref())?,
        count: image_api::check_count(params.n)?,
        size: image_api::parse_size(params.size.as_deref())?,
        seed: params.seed,
        steps: image_api::check_steps(params.steps)?,
    };
    image_api::request_for_limits(call.row.image_count_limit(), call.row.image_side_limit(), &ask)
}

pub async fn create(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    let request: Request = serde_json::from_slice(&body).map_err(|_| invalid("invalid_json"))?;
    drop(body);
    let kind = Kind::parse(request.kind.trim()).ok_or_else(|| invalid("invalid_kind"))?;
    // A cover is YuE2-Turbo's, or a music-gen engine's when the caller names that family; a song by the family the caller names, or any.
    let engine = request.engine.as_deref().map(|name| serde_json::from_value::<Family>(Value::String(name.trim().to_string())).map_err(|_| invalid("invalid_engine"))).transpose()?;
    let family = match (kind, engine) {
        (Kind::Cover, None | Some(Family::Yue2Turbo)) => Some(Family::Yue2Turbo),
        (Kind::Cover, Some(Family::MusicGen)) => Some(Family::MusicGen),
        (Kind::Music, Some(family @ (Family::MusicGen | Family::Yue2Turbo))) => Some(family),
        (_, None) => None,
        _ => return Err(invalid("invalid_engine")),
    };
    if !token.policy.allows_service(service_of(kind)) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    // What a job makes is kept as files: a token with no room for files has no jobs.
    if token.policy.files_bytes == 0 {
        return Err(FileError::NotAllowed.api());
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
    let input = match (input_rule(kind), request.input) {
        (InputRule::Needs(kinds) | InputRule::May(kinds), Some(reference)) => {
            let input = Input::stored(&state, &owner_of(&token), reference.file_id.trim()).await?;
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
        _ => Call::begin(&state, &token, &headers, Wanted { model: request.model.as_deref(), priority: priority.as_deref(), family, need, ..Wanted::of(service_of(kind)) }).await?,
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
    let ttl_ms = (token.policy.files_ttl_seconds as i64).saturating_mul(1000);
    let record = state.db.run({
        let owner = call.owner.clone();
        move |db| jobs::create(db, &owner, kind, ttl_ms)
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "a job could not be recorded");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    })?;
    let cancel = state.jobs.start(&record.id);
    job_runner::spawn(state.clone(), call, record.id.clone(), work, cancel);
    Ok((StatusCode::ACCEPTED, Json(record.json())).into_response())
}

fn internal(error: crate::error::Error) -> ApiError {
    tracing::error!(%error, "the jobs could not be read");
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
}

fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "job_not_found")
}

pub async fn list(State(state): State<AppState>, Extension(principal): Extension<Principal>) -> Result<Json<Value>, ApiError> {
    let owner = owner_of(&principal.0);
    let listed = state.db.run(move |db| jobs::list(db, &owner, LIST_MAX)).await.map_err(internal)?;
    Ok(Json(serde_json::json!({"object": "list", "data": listed.iter().map(jobs::Record::json).collect::<Vec<_>>(), "has_more": false})))
}

pub async fn show(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let owner = owner_of(&principal.0);
    let found = state.db.run(move |db| jobs::get(db, &owner, &id)).await.map_err(internal)?;
    found.map(|record| Json(record.json())).ok_or_else(not_found)
}

/// Stop the job if it runs, and remove it with what it made.
pub async fn delete(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let owner = owner_of(&principal.0);
    let (held, found) = (id.clone(), owner.clone());
    let record = state.db.run(move |db| jobs::get(db, &found, &held)).await.map_err(internal)?.ok_or_else(not_found)?;
    state.jobs.stop(&record.id);
    let (held, found) = (record.id.clone(), owner.clone());
    state.db.run(move |db| jobs::delete(db, &found, &held)).await.map_err(internal)?;
    state.files.delete_job_outputs(&owner, &record.id).await;
    Ok(Json(serde_json::json!({"id": record.id, "object": "job", "deleted": true})))
}

#[cfg(test)]
mod cancel_race_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod upscale_tests;
