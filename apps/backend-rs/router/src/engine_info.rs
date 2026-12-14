//! What the engines of the rows can do, found by the liveness round and read by
//! `GET /v1/engines` and by the choice of a row (ai-router-2026-11-01.md section 6,
//! step R8).
//!
//! A caller asks for a kind of work and names no row: it must still know what
//! to offer a person (the models of a separation, the voices of a reading) and
//! what to cut a request to (the longest song, the largest picture), and the
//! router must give the call to a row whose engine can do what was asked. Both
//! are answered from what the engines said of themselves in the last round, so
//! a request never waits for an engine to say it (the way a row's state is read,
//! `liveness`). A row that did not answer is not in it.
//!
//! The row's own table says what an engine cannot: the models its admin allows
//! (`allowed_models`), the bounds of a picture and of a song. What is listed is
//! what a call is then let through with, so the answer and the refusal agree.

use crate::api::AppState;
use crate::liveness::{Probes, Reach};
use crate::policy::{Policy, ServiceKind};
use ai_router_client::engines::{BackgroundRemovalEngines, ClipEngines, DialogueEngines, Engines, ImageEngines, MeshEngines, MusicEngine, MusicEngines, SeparationEngines, SpeechEngines, SpeechParam, Trellis2Engines, UpscaleEngines, UpscaleModel, VideoEngines};
use ai_router_core::ai_service_client::heavy::{BackgroundRemovalModel, CutOutput, EngineAbout, ImageCapabilities, SeparationModel, Voice, JOB_OUTPUTS_MAX};
use ai_router_core::ai_service_client::music::{MusicCapabilities, MusicEngine as MusicClient, MusicLength, MusicPlan, MusicQuality, ScoreFormat};
use ai_router_core::ai_service_client::haru_server::{self, HaruServer};
use ai_router_core::ai_service_client::speech::{SettingRange, SpeechEngine, INTONATION, PHONEME_LENGTH, PITCH, SPEED, VOLUME};
use ai_router_core::ai_service_client::{hyperflow, trellis2, triposr, tts_wrapper, AiService};
use ai_router_core::ai_services::{family_of, Family};
use ai_router_core::config::AiEndpoint;
use crate::upscale_models::IMAGE_UPSCALE_MODELS;
use std::collections::HashMap;
use std::time::Duration;

/// How long an engine may take to say what it can do: a round waits for the
/// slowest, and a busy engine says it at once.
const ASK_TIMEOUT: Duration = Duration::from_secs(5);

/// What one row's engine said it can do.
#[derive(Debug, Clone, PartialEq)]
pub enum Known {
    /// The models of the row (those its admin allows and the engine has, with
    /// stems a job can write).
    Separation(Vec<SeparationModel>),
    Speech { about: EngineAbout, voices: Vec<Voice> },
    Music { family: Family, capabilities: MusicCapabilities },
    /// A picture engine says nothing of the sizes: the row's bounds are its. What else it takes
    /// (`GET /api/ai/image`, which it need not answer) is here when it said.
    Picture(Option<ImageCapabilities>),
    /// A video engine says nothing of itself either: its documented lists, cut
    /// by the row's `max_duration`, are what it can do (`hyperflow`).
    Video,
    /// A mesh engine (`triposr`): the same, its documented values.
    Mesh,
    /// A TRELLIS.2 engine (`trellis2`): the pipelines its `/api/info` lists (the documented ones when it
    /// does not answer it); the rest is its documented bounds.
    Trellis2 { pipelines: Vec<String> },
    /// The model the picture-embedding engine's vectors are of (its status).
    Clip { model: String },
    /// A background remover's models and the most pixels it takes (`GET /api/ai/background-removal`).
    BackgroundRemoval { models: Vec<BackgroundRemovalModel>, max_pixels: Option<u64> },
    /// A dialogue engine (`haru-server`): the voices of its configuration, from its `/health`.
    Dialogue { voices: Vec<String>, default_voice: Option<String> },
}

/// What the last round found, by row id: the rows of the kinds that have
/// something to say, which answered.
#[derive(Debug, Default, Clone)]
pub struct Register {
    /// When the round ended (ms since the epoch); none before the first.
    pub checked_at: Option<i64>,
    rows: HashMap<String, Known>,
}

/// What a request needs of the row it goes to, when it names none.
#[derive(Debug, Clone, Copy)]
pub enum Need<'a> {
    /// A separation of this model.
    SeparationModel(&'a str),
    /// A reading in this voice.
    Voice(&'a str),
    /// Pictures of this longest side, this many.
    Picture { side: u32, count: u32 },
    /// Pictures of this longest side, this many, from an input picture: a row whose engine says it
    /// takes one (`image_input`); one not asked yet is not ruled out (its engine says no itself).
    PictureFrom { side: u32, count: u32 },
    /// A song or a cover, as what of the engine's [`MusicCapabilities`] it needs.
    Song(SongNeed),
    /// A background removal by this model of the engine's.
    BackgroundRemovalModel(&'a str),
}

/// What a song or a cover asks of a music engine (`music_ask`, `cover_ask`): rows of one family
/// may make different things (YuE2's scores, ACE-Step's seconds: ace-step-music-gen-2026-12-12.md),
/// and a request goes to a row that makes it. Read loosely from the request: what it gets wrong is
/// the call's own check to say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SongNeed {
    /// The seconds it asks for; none: the engine's length (a cover's is the recording's).
    pub seconds: Option<u32>,
    /// It gives no lyrics.
    pub instrumental: bool,
    pub plan: Option<MusicPlan>,
    /// It gives a score, or asks for one alone (`only_score`).
    pub score: bool,
    /// It asks for more than one piece (YuE2-Turbo's pairs).
    pub candidates: bool,
    /// It gives a recording to make a song of.
    pub cover: bool,
    /// The quality it asks for (music-gen-yue2-recommendations-2026-12-14.md).
    pub quality: Option<MusicQuality>,
    /// What it asks a score of a recording to be written as (music-gen-transcribe-formats-2026-12-14.md).
    pub score_format: Option<ScoreFormat>,
}

impl SongNeed {
    /// Whether an engine of `family` making `capabilities`, on a row allowing pieces of up to
    /// `row_limit` seconds, makes it.
    pub fn met_by(&self, family: Family, capabilities: &MusicCapabilities, row_limit: u32) -> bool {
        let length = match self.seconds {
            Some(seconds) => capabilities.takes_seconds(seconds, row_limit),
            None => self.cover || capabilities.length != MusicLength::Duration,
        };
        length
            && (!self.instrumental || capabilities.instrumental)
            && self.plan.is_none_or(|plan| capabilities.plans.contains(&plan))
            && (!self.score || capabilities.scores())
            && (!self.candidates || family == Family::Yue2Turbo)
            && (!self.cover || capabilities.audio_input)
            && self.quality.is_none_or(|quality| capabilities.takes_quality(quality))
            && self.score_format.is_none_or(|format| capabilities.writes_score_as(format))
    }
}

impl Register {
    #[cfg(test)]
    pub fn with(checked_at: i64, rows: impl IntoIterator<Item = (String, Known)>) -> Self {
        Self { checked_at: Some(checked_at), rows: rows.into_iter().collect() }
    }

    /// Whether the last round asked the row's engine and it answered.
    pub fn is_known(&self, row: &AiEndpoint) -> bool {
        self.known(row).is_some()
    }

    fn known(&self, row: &AiEndpoint) -> Option<&Known> {
        self.rows.get(row.id.as_deref()?)
    }

    /// The voice `id` of `row` as its engine said it in the last round (with its character, for the wrapper's).
    pub fn voice(&self, row: &AiEndpoint, id: &str) -> Option<Voice> {
        match self.known(row)? {
            Known::Speech { voices, .. } => voices.iter().find(|voice| voice.id == id).cloned(),
            _ => None,
        }
    }

    /// Whether `row` can do what `need` says. A row not found in the last round
    /// (not asked yet, or not answering) is not ruled out here: the call asks its
    /// engine, which says no with the code the caller reads.
    pub fn takes(&self, row: &AiEndpoint, need: Need<'_>) -> bool {
        match (need, self.known(row)) {
            (Need::Picture { side, count }, _) => row.image_side_limit() >= side && row.image_count_limit() >= count,
            (Need::PictureFrom { side, count }, known) => {
                let from_picture = match known {
                    Some(Known::Picture(said)) => said.as_ref().is_some_and(|said| said.image_input == Some(true)),
                    _ => known.is_none(),
                };
                from_picture && row.image_side_limit() >= side && row.image_count_limit() >= count
            }
            (Need::SeparationModel(wanted), Some(Known::Separation(models))) => models.iter().any(|model| model.id == wanted),
            // The wrapper's VOICEVOX voices are known only while VOICEVOX runs: one of the form `voicevox.<number>` is its.
            (Need::Voice(wanted), Some(Known::Speech { voices, .. })) => voices.iter().any(|voice| voice.id == wanted) || (family_of(&row.service) == Some(Family::TtsWrapper) && tts_wrapper::is_voicevox_voice(wanted)),
            (Need::Song(song), Some(Known::Music { family, capabilities })) => song.met_by(*family, capabilities, row.music_seconds_limit()),
            (Need::BackgroundRemovalModel(wanted), Some(Known::BackgroundRemoval { models, .. })) => models.iter().any(|model| model.id == wanted),
            _ => true,
        }
    }
}

/// What a `video` job takes of an engine whose rows allow clips of up to
/// `seconds`: the documented values of the engine (`hyperflow`).
/// The fields of a reading an engine takes (`tts.params`): the speed, and the wrapper's settings when
/// it is the wrapper (`speech::{SPEED, PITCH, …}`, the ranges the request is checked against).
fn speech_params(wrapper: bool) -> Vec<(String, SpeechParam)> {
    let number = |name: &str, range: SettingRange| (name.to_string(), SpeechParam { min: Some(range.min), max: Some(range.max), default: range.default.into() });
    let mut params = vec![number("speed", SPEED)];
    if wrapper {
        params.extend([number("pitch", PITCH), number("intonation", INTONATION), number("volume", VOLUME), number("pre_phoneme_length", PHONEME_LENGTH), number("post_phoneme_length", PHONEME_LENGTH)]);
        params.push(("kana".to_string(), SpeechParam { min: None, max: None, default: false.into() }));
    }
    params
}

fn video_engines(seconds: u32) -> VideoEngines {
    let frames = hyperflow::frames_within(seconds);
    VideoEngines {
        modes: hyperflow::MODES.iter().map(|mode| mode.to_string()).collect(),
        steps: hyperflow::STEPS.to_vec(),
        resolutions: hyperflow::RESOLUTIONS.iter().map(|res| res.to_string()).collect(),
        fps: hyperflow::FPS,
        max_seconds: frames.iter().copied().max().unwrap_or(0).div_ceil(hyperflow::FPS),
        max_prompt_chars: hyperflow::PROMPT_MAX_CHARS as u32,
        frames,
    }
}

/// What a `mesh` job takes: the documented values of the engine (`triposr`).
fn mesh_engines() -> MeshEngines {
    MeshEngines {
        formats: triposr::FORMATS.iter().map(|format| format.to_string()).collect(),
        min_mc_resolution: triposr::MC_RESOLUTION_MIN,
        max_mc_resolution: triposr::MC_RESOLUTION_MAX,
        trellis2: None,
    }
}

/// What a `mesh` job on a TRELLIS.2 engine takes: its documented bounds and the pipelines said, the
/// default (`512`) first (an object's order is not kept as the engine wrote it).
fn trellis2_engines(mut pipelines: Vec<String>) -> Trellis2Engines {
    if let Some(at) = pipelines.iter().position(|pipeline| pipeline == trellis2::PIPELINE_DEFAULT) {
        let default = pipelines.remove(at);
        pipelines.insert(0, default);
    }
    Trellis2Engines {
        formats: triposr::FORMATS.iter().map(|format| format.to_string()).collect(),
        pipelines,
        min_steps: trellis2::STEPS_MIN,
        max_steps: trellis2::STEPS_MAX,
        min_guidance: trellis2::GUIDANCE_MIN,
        max_guidance: trellis2::GUIDANCE_MAX,
        min_decimation_target: trellis2::DECIMATION_MIN,
        max_decimation_target: trellis2::DECIMATION_MAX,
        texture_sizes: trellis2::TEXTURE_SIZES.to_vec(),
        texture_formats: trellis2::TEXTURE_FORMATS.iter().map(|format| format.to_string()).collect(),
        min_foreground_ratio: trellis2::FOREGROUND_RATIO_MIN,
        max_foreground_ratio: trellis2::FOREGROUND_RATIO_MAX,
    }
}

/// Whether the engines of `kind` have anything to say.
fn is_asked(kind: ServiceKind) -> bool {
    matches!(kind, ServiceKind::Separation | ServiceKind::Tts | ServiceKind::Music | ServiceKind::ImageGen | ServiceKind::VideoGen | ServiceKind::MeshGen | ServiceKind::Clip | ServiceKind::Dialogue | ServiceKind::BackgroundRemoval)
}

/// Ask the engine of `row` what it can do.
async fn ask(probes: &Probes, row: &AiEndpoint) -> Option<Known> {
    let kind = ServiceKind::of_service(&row.service)?;
    match kind {
        ServiceKind::Separation => {
            let listed = AiService::for_row(probes.ai.clone(), row).separation_models(ASK_TIMEOUT).await.ok()?;
            let usable = row.permitted_models(&listed, |model| &model.id).into_iter().filter(|model| !model.stems.is_empty() && model.stems.len() <= JOB_OUTPUTS_MAX);
            Some(Known::Separation(usable.cloned().collect()))
        }
        ServiceKind::Tts => {
            // By the row's family: the protocols' engine or the VOICEVOX/COEIROINK wrapper.
            let service = SpeechEngine::for_row(probes.ai.clone(), row)?;
            let (about, voices) = tokio::join!(service.about(ASK_TIMEOUT), service.voices(ASK_TIMEOUT));
            match (about, voices) {
                (Ok(about), Ok(voices)) => Some(Known::Speech { about, voices }),
                _ => None,
            }
        }
        ServiceKind::Music => {
            let engine = MusicClient::for_row(probes.ai.clone(), row)?;
            let capabilities = engine.capabilities(ASK_TIMEOUT).await.ok()?;
            Some(Known::Music { family: family_of(&row.service)?, capabilities })
        }
        // The row is up whatever this says: an engine with no such route (or one that fails it) is asked again next round.
        ServiceKind::ImageGen => Some(Known::Picture(AiService::for_row(probes.ai.clone(), row).image_capabilities(ASK_TIMEOUT).await.ok().flatten())),
        // These two engines are not asked: they answer what the round found (up),
        // and what they can do is written in the client of each.
        ServiceKind::VideoGen => Some(Known::Video),
        ServiceKind::MeshGen if family_of(&row.service) == Some(Family::Trellis2) => {
            let info = trellis2::Trellis2::for_row(probes.ai.clone(), row).info(ASK_TIMEOUT).await.unwrap_or_else(|_| trellis2::Trellis2Info::documented());
            Some(Known::Trellis2 { pipelines: info.pipelines.into_iter().map(|pipeline| pipeline.name).collect() })
        }
        ServiceKind::MeshGen => Some(Known::Mesh),
        ServiceKind::Dialogue => {
            let health = HaruServer::for_row(probes.ai.clone(), row).health(ASK_TIMEOUT).await.ok()?;
            Some(Known::Dialogue { voices: health.voices, default_voice: health.default_voice })
        }
        ServiceKind::BackgroundRemoval => {
            let said = AiService::for_row(probes.ai.clone(), row).background_removal(ASK_TIMEOUT).await.ok()?;
            Some(Known::BackgroundRemoval { models: said.models, max_pixels: said.max_pixels })
        }
        ServiceKind::Clip => match AiService::for_row(probes.ai.clone(), row).probe(ASK_TIMEOUT).await.outcome {
            ai_router_core::http::ProbeOutcome::Answered(status) => {
                let model = status.pointer("/image_embedding/model").and_then(serde_json::Value::as_str).map(str::trim).filter(|model| !model.is_empty())?;
                Some(Known::Clip { model: model.to_string() })
            }
            _ => None,
        },
        _ => None,
    }
}

/// Ask the engines of the rows that answer, side by side: the register of a round.
/// `reach` says whether a server answered the round's probe.
pub async fn warm(probes: &Probes, rows: &[AiEndpoint], reach: impl Fn(&AiEndpoint) -> Reach, now: i64) -> Register {
    let asked: Vec<&AiEndpoint> = rows.iter().filter(|row| row.id.is_some() && ServiceKind::of_service(&row.service).is_some_and(is_asked) && reach(row) == Reach::Up).collect();
    let found = futures::future::join_all(asked.iter().map(|row| ask(probes, row))).await;
    let rows = asked.iter().zip(found).filter_map(|(row, known)| Some((row.id.clone()?, known?))).collect();
    Register { checked_at: Some(now), rows }
}

/// What the token may use of the engines: the rows its policy lets through,
/// that answered the last round, folded into one answer per kind.
pub fn build(policy: &Policy, rows: &[AiEndpoint], register: &Register, upscale: Option<u32>) -> Engines {
    let mut answer = Engines { checked_at: register.checked_at, ..Default::default() };
    let known = |kind: ServiceKind| {
        rows.iter().filter(move |row| ServiceKind::of_service(&row.service) == Some(kind) && policy.allows_row(row)).filter_map(|row| Some((row, register.known(row)?)))
    };
    if policy.allows_service(ServiceKind::Separation) {
        let mut models: Vec<SeparationModel> = Vec::new();
        for (_, known) in known(ServiceKind::Separation) {
            if let Known::Separation(offered) = known {
                for model in offered {
                    if !models.iter().any(|seen| seen.id == model.id) {
                        models.push(model.clone());
                    }
                }
            }
        }
        answer.separation = Some(SeparationEngines { models });
    }
    if policy.allows_service(ServiceKind::Tts) {
        let mut speech = SpeechEngines::default();
        for (row, known) in known(ServiceKind::Tts) {
            if let Known::Speech { about, voices } = known {
                if speech.about.is_none() {
                    speech.about = Some(about.clone());
                }
                // The fields of a reading this row takes: every engine the speed, the wrapper its own too.
                speech.params.extend(speech_params(family_of(&row.service) == Some(Family::TtsWrapper)));
                for voice in voices {
                    if !speech.voices.iter().any(|seen| seen.id == voice.id) {
                        speech.voices.push(voice.clone());
                    }
                }
            }
        }
        answer.tts = Some(speech);
    }
    if policy.allows_service(ServiceKind::Music) {
        let mut engines: Vec<MusicEngine> = Vec::new();
        for (row, known) in known(ServiceKind::Music) {
            let Known::Music { family, capabilities } = known else {
                continue;
            };
            let limit = capabilities.max_seconds.min(row.music_seconds_limit());
            match engines.iter_mut().find(|engine| engine.service == row.service) {
                // Another row of the kind: the kind makes what some row of it makes, and a request
                // goes to a row that makes it (`SongNeed`, ace-step-music-gen-2026-12-12.md). One
                // entry a kind, so a caller tells ACE-Step's from YuE2's (ace-step-service-2026-12-12.md).
                Some(engine) => {
                    engine.capabilities = engine.capabilities.joined(capabilities);
                    engine.limit_seconds = engine.limit_seconds.max(limit);
                }
                None => engines.push(MusicEngine { service: row.service.clone(), family: *family, capabilities: capabilities.clone(), limit_seconds: limit }),
            }
        }
        // The table's order: `music-gen` before `ace-step` (a client's `of(Family::MusicGen)` reads the first).
        let order = ai_router_core::ai_services::names();
        engines.sort_by_key(|engine| order.iter().position(|name| *name == engine.service));
        answer.music = Some(MusicEngines { engines });
    }
    if policy.allows_service(ServiceKind::ImageGen) {
        let answering: Vec<(&AiEndpoint, Option<&ImageCapabilities>)> = known(ServiceKind::ImageGen)
            .map(|(row, known)| (row, match known { Known::Picture(said) => said.as_ref(), _ => None }))
            .collect();
        // The bounds are each row's own; the largest of each is what a request is cut to
        // (a call then goes to a row that takes it whole, `Need::Picture`). What the engines say they take is said only
        // when every answering row's engine says it (one that says nothing may take anything): the steps and the
        // effect of a negative prompt are what some row takes, the smallest side what some row makes.
        let said = |field: fn(&ImageCapabilities) -> bool| !answering.is_empty() && answering.iter().all(|(_, caps)| caps.is_some_and(field));
        let steps = said(|caps| caps.steps.is_some()).then(|| {
            let mut steps: Vec<u32> = answering.iter().flat_map(|(_, caps)| caps.and_then(|caps| caps.steps.clone()).unwrap_or_default()).collect();
            steps.sort_unstable();
            steps.dedup();
            steps
        });
        answer.image_gen = Some(ImageEngines {
            max_side: answering.iter().map(|(row, _)| row.image_side_limit()).max().unwrap_or(0),
            max_count: answering.iter().map(|(row, _)| row.image_count_limit()).max().unwrap_or(0),
            steps,
            negative: said(|caps| caps.negative.is_some()).then(|| answering.iter().any(|(_, caps)| caps.and_then(|caps| caps.negative) == Some(true))),
            min_side: said(|caps| caps.min_side.is_some()).then(|| answering.iter().filter_map(|(_, caps)| caps.and_then(|caps| caps.min_side)).min()).flatten(),
            // Some row's engine makes pictures from an input picture (`POST /v1/images/edits` goes to it).
            image_input: answering.iter().any(|(_, caps)| caps.is_some_and(|caps| caps.image_input == Some(true))).then_some(true),
        });
    }
    if policy.allows_service(ServiceKind::VideoGen) {
        // The documented lists, cut to the longest clip a row's admin allows (the
        // largest of the rows that answer); every list is empty when none does.
        let limit = known(ServiceKind::VideoGen).filter(|(_, known)| matches!(known, Known::Video)).map(|(row, _)| row.video_seconds_limit()).max();
        answer.video_gen = Some(limit.map_or_else(VideoEngines::default, video_engines));
    }
    if policy.allows_service(ServiceKind::MeshGen) {
        let answering = known(ServiceKind::MeshGen).any(|(_, known)| matches!(known, Known::Mesh));
        let mut mesh = if answering { mesh_engines() } else { MeshEngines::default() };
        // The pipelines of every TRELLIS.2 engine that answers, each once, in the order they were said.
        let mut pipelines: Vec<String> = Vec::new();
        let mut any = false;
        for (_, known) in known(ServiceKind::MeshGen) {
            if let Known::Trellis2 { pipelines: said } = known {
                any = true;
                for pipeline in said {
                    if !pipelines.contains(pipeline) {
                        pipelines.push(pipeline.clone());
                    }
                }
            }
        }
        mesh.trellis2 = any.then(|| trellis2_engines(pipelines));
        answer.mesh_gen = Some(mesh);
    }
    if policy.allows_service(ServiceKind::Dialogue) {
        // Every answering row counts; the voices are the answering engines', each once, and the default is the first one's.
        let mut dialogue = DialogueEngines { sample_rate: haru_server::SAMPLE_RATE, frame_samples: haru_server::FRAME_SAMPLES, ..Default::default() };
        for (row, known) in known(ServiceKind::Dialogue) {
            let Known::Dialogue { voices, default_voice } = known else {
                continue;
            };
            dialogue.rows += 1;
            dialogue.max_seconds = dialogue.max_seconds.max(row.session_seconds_limit());
            for voice in voices {
                if !dialogue.voices.contains(voice) {
                    dialogue.voices.push(voice.clone());
                }
            }
            if dialogue.default_voice.is_none() {
                dialogue.default_voice = default_voice.clone();
            }
        }
        answer.dialogue = Some(dialogue);
    }
    if policy.allows_service(ServiceKind::Clip) {
        // The first row that answered says; rows of one table are one model.
        answer.clip = known(ServiceKind::Clip).find_map(|(_, known)| match known {
            Known::Clip { model } => Some(ClipEngines { model: model.clone() }),
            _ => None,
        });
    }
    if policy.allows_service(ServiceKind::BackgroundRemoval) {
        // Every answering engine's models, each once; the most pixels is the smallest any said.
        let mut removal = BackgroundRemovalEngines { outputs: CutOutput::ALL.iter().map(|output| output.as_str().to_string()).collect(), ..Default::default() };
        for (_, known) in known(ServiceKind::BackgroundRemoval) {
            if let Known::BackgroundRemoval { models, max_pixels } = known {
                for model in models {
                    if !removal.models.iter().any(|seen| seen.id == model.id) {
                        removal.models.push(model.clone());
                    }
                }
                if let Some(pixels) = max_pixels {
                    removal.max_pixels = Some(removal.max_pixels.map_or(*pixels, |seen| seen.min(*pixels)));
                }
            }
        }
        answer.background_removal = Some(removal);
    }
    if policy.allows_service(ServiceKind::Upscale) {
        if let Some(max_megapixels) = upscale {
            let models = IMAGE_UPSCALE_MODELS
                .iter()
                .map(|spec| UpscaleModel { id: spec.id.to_string(), scale: spec.scale, label: spec.label.to_string(), description: spec.description.to_string() })
                .collect();
            answer.upscale = Some(UpscaleEngines { models, max_megapixels });
        } else {
            // The upscaler is not on this machine: nothing to offer, and no jobs.
            answer.upscale = Some(UpscaleEngines { models: Vec::new(), max_megapixels: 0 });
        }
    }
    answer
}

/// `GET /v1/engines`.
pub async fn engines(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::Extension(crate::api::Principal(token)): axum::Extension<crate::api::Principal>,
) -> Result<axum::Json<Engines>, crate::api::ApiError> {
    let (mut rows, disabled) = crate::calls::load_rows(&state).await?;
    // What the admin has turned off takes no work: it is not offered (disable-switches-2026-11-25.md).
    let upscale_off = disabled.group_off(&ai_router_core::arbiter::local_group(&rows));
    rows.retain(|row| !disabled.row_off(row));
    let upscale = (state.serving.upscale.offered() && !upscale_off).then(|| state.serving.upscale.max_megapixels());
    Ok(axum::Json(build(&token.policy, &rows, &state.liveness.engines(), upscale)))
}

#[cfg(test)]
mod tests;
