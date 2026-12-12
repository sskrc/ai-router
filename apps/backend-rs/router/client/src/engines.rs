//! `GET /v1/engines`: what the engines the token may use can do (ai-router-2026-11-01.md
//! sections 5 and 6, step R8): the models of a separation and their stems, the
//! voices of a reading, what a music engine makes, and the bounds of a picture.
//!
//! A caller asks for a kind of work, not for a row of the router's table, and
//! this is what it needs to know to ask for it well: what to offer a person
//! (the models and voices to choose from), and what to cut a request to. The
//! router builds the answer (`ai_router::engine_info`) from what it asked the
//! engines of the rows that answer, and the app reads it, both by these types.
//!
//! The answer is cut to the token's policy: a kind that is not the token's has no
//! entry. A kind that is has one even when no engine of it answers, with its lists
//! empty: a caller offers nothing then, and the router refuses a job it is asked
//! for. It never carries a URL, a group or a key.

use ai_contract::engine::{BackgroundRemovalModel, EngineAbout, SeparationModel, Voice};
use ai_contract::music::MusicCapabilities;
use ai_contract::ai_services::Family;
use crate::client::{RouterClient, CONTROL_TIMEOUT};
use crate::error::Result;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What the engines of a token's kinds can do, as the router last found.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Engines {
    /// When the router last asked the engines (ms since the epoch); none before the first round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separation: Option<SeparationEngines>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts: Option<SpeechEngines>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<MusicEngines>,
    #[serde(default, rename = "image-gen", skip_serializing_if = "Option::is_none")]
    pub image_gen: Option<ImageEngines>,
    /// What a `video` job takes (a `hyperflow` engine). The engine answers
    /// nothing of itself, so the router says its documented values.
    #[serde(default, rename = "video-gen", skip_serializing_if = "Option::is_none")]
    pub video_gen: Option<VideoEngines>,
    /// What a `mesh` job takes (a `triposr` engine).
    #[serde(default, rename = "mesh-gen", skip_serializing_if = "Option::is_none")]
    pub mesh_gen: Option<MeshEngines>,
    /// What a dialogue (`GET /v1/dialogue`) is like (a `haru-server` engine). Absent from an answer
    /// of a router from before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogue: Option<DialogueEngines>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upscale: Option<UpscaleEngines>,
    /// The picture-embedding (CLIP) engine: the model its vectors are of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<ClipEngines>,
    /// What `POST /v1/images/background-removal` takes (a `birefnet` engine). Absent from an
    /// answer of a router from before it.
    #[serde(default, rename = "background-removal", skip_serializing_if = "Option::is_none")]
    pub background_removal: Option<BackgroundRemovalEngines>,
}

/// The models a person may choose from to take a picture's background away (every answering
/// engine's, each once; the first is the default of the first row), the outputs, and the most
/// pixels a picture may have (the smallest any engine said; none: not said).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BackgroundRemovalEngines {
    pub models: Vec<BackgroundRemovalModel>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_pixels: Option<u64>,
}

/// The model the picture-embedding engine answers with: the vectors it makes
/// are comparable only with those of the same model, so an app that keeps them
/// records it (the way it records the text embedding's).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipEngines {
    pub model: String,
}

/// The models a person may choose from for a separation: those every answering
/// engine has and its admin allows, each once.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SeparationEngines {
    pub models: Vec<SeparationModel>,
}

/// The voices of a reading (every answering engine's, each once) and what the
/// first engine says of itself, with the credits a screen must show.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SpeechEngines {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<EngineAbout>,
    pub voices: Vec<Voice>,
    /// The fields of a reading (`POST /v1/audio/speech`) an answering engine takes, by name, with
    /// their ranges: `speed` when any engine answers, the wrapper's `pitch`, `intonation`,
    /// `volume` and `kana` when a `tts-wrapper` row does. A field not here is not taken (a row
    /// that cannot leaves it out and says so, `X-AI-Ignored`): a screen offers only these.
    #[serde(default)]
    pub params: BTreeMap<String, SpeechParam>,
}

/// One field of a reading: its range (a number's) and what is read when it is not sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechParam {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    pub default: serde_json::Value,
}

/// The music engines that answer, one per kind of engine (`music-gen`, `ace-step`, `yue2-turbo`, in
/// the order of the router's table): what a request for songs is cut to.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MusicEngines {
    pub engines: Vec<MusicEngine>,
}

impl MusicEngines {
    /// The first engine of `family` that answers: for `music-gen`, the kind `music-gen` itself when
    /// it answers (the table lists it before `ace-step`, which speaks its protocol too).
    pub fn of(&self, family: Family) -> Option<&MusicEngine> {
        self.engines.iter().find(|engine| engine.family == family)
    }

    /// The engine of the kind `service` (`ace-step`), if one answers.
    pub fn of_service(&self, service: &str) -> Option<&MusicEngine> {
        self.engines.iter().find(|engine| engine.service == service)
    }
}

/// A kind of music engine (`music-gen`, `ace-step`, `yue2-turbo`) as the engines of its rows say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicEngine {
    /// The kind's name in the router's table, which a job's `engine` names
    /// (ace-step-service-2026-12-12.md). Empty in the answer of a router before 0.13.0.
    #[serde(default)]
    pub service: String,
    pub family: Family,
    /// What the engines of its rows make, joined (`MusicCapabilities::joined`): what some row
    /// makes. Rows that differ say a `length` of `capped`, and the router gives a request to a row
    /// that makes it.
    pub capabilities: MusicCapabilities,
    /// The longest piece a row makes, in seconds: the engine's own longest, cut
    /// to what the admin allows of the row (the largest of the family's rows).
    pub limit_seconds: u32,
}

impl MusicEngine {
    /// Whether this is YuE2-Turbo, which makes covers and pairs of songs.
    pub fn is_turbo(&self) -> bool {
        self.family == Family::Yue2Turbo
    }
}

/// What a picture may be: the bounds the admin set on the rows, the largest of them, and what the
/// engines say they take besides (an engine says it only if it answers `GET /api/ai/image`).
///
/// The fields after `max_count` are **optional and left out when not said** (an app that reads
/// the first two reads what it always did: the answer of a router that does not know them is the same
/// as one whose engines say nothing; the type is no longer `Copy`). A field is said only when every answering
/// row's engine says it: `steps` is the steps some row takes, `negative` whether some row's engine gives
/// a negative prompt an effect, `min_side` the smallest side some row makes. A request outside them is refused by the
/// engine (`422 engine_rejected` with its words).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageEngines {
    /// The longest side, a multiple of 16.
    pub max_side: u32,
    /// The most pictures one request makes.
    pub max_count: u32,
    /// The `steps` the engines take (a distilled model takes a few, as `[2, 3, 4]`); left out: any of 1 to 200, or not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<u32>>,
    /// Whether a `negative_prompt` has an effect on some engine (the others refuse one that says something); left out: not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative: Option<bool>,
    /// The smallest side, a multiple of 16; left out: not said (the protocol's 64).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_side: Option<u32>,
    /// `true` when some row's engine makes pictures from an input picture as well
    /// (`ImageRequest::picture`, `POST /v1/images/edits`); left out: none does, and a request with a picture
    /// is refused (`image_input_not_supported`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_input: Option<bool>,
}

/// What a `video` job may ask for, as the engines that answer take it: the
/// lists are the engine's documented values, cut to the longest clip the rows'
/// admins allow (the largest of them). Every list is empty when no engine
/// answers: a caller offers nothing then.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VideoEngines {
    /// `t2v` (a prompt) and `i2v` (a prompt and a first picture, `input.file_id`).
    pub modes: Vec<String>,
    /// The steps (`params.steps`): fewer is faster and coarser.
    pub steps: Vec<u32>,
    /// The frame counts (`params.frames`), each one a clip of `frames / fps` seconds.
    pub frames: Vec<u32>,
    /// The sizes (`params.res`), `WIDTHxHEIGHT`.
    pub resolutions: Vec<String>,
    /// Frames per second of the clip.
    pub fps: u32,
    /// The longest clip, in whole seconds, rounded up: the longest of `frames` at `fps`.
    pub max_seconds: u32,
    /// The longest prompt (`params.prompt`), in characters.
    pub max_prompt_chars: u32,
}

/// What a dialogue takes and gives (`GET /v1/dialogue`, `dialogue`): the audio is fixed
/// (PCM16 mono, `sample_rate`, `frame_samples` per frame), the rows that answer are counted, and
/// the voices are the engines' own. `rows` is 0 when no engine answers: a caller offers no
/// dialogue then.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DialogueEngines {
    /// How many rows of the engine answer the last round.
    pub rows: u32,
    pub sample_rate: u32,
    pub frame_samples: u32,
    /// The longest session, in seconds: the longest `max_session_seconds` of the rows that answer.
    pub max_seconds: u32,
    /// The voices of the answering engines (`start`'s `voice`), each once.
    pub voices: Vec<String>,
    /// The voice a `start` that names none gets, as the first answering engine says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_voice: Option<String>,
}

/// What a `mesh` job may ask for: of a `triposr` engine (the fields of before, empty and 0 when no such
/// engine answers) and of a `trellis2` one (`trellis2`, absent when none answers, and from a router of before).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MeshEngines {
    /// The files it makes (`params.format`): `glb`, `obj`.
    pub formats: Vec<String>,
    /// The coarsest and the finest marching-cubes grid (`params.mc_resolution`).
    pub min_mc_resolution: u32,
    pub max_mc_resolution: u32,
    /// What a job on a TRELLIS.2 engine takes (`"engine": "trellis2"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trellis2: Option<Trellis2Engines>,
}

/// What a `mesh` job on a TRELLIS.2 engine takes: the documented bounds, and the pipelines the
/// answering engines run (each its `/api/info`'s; the documented two when it does not say).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Trellis2Engines {
    pub formats: Vec<String>,
    /// `params.pipeline`: `512`, `1024_cascade`, and what an engine was started with besides.
    pub pipelines: Vec<String>,
    /// `params.ss_steps`, `shape_steps`, `tex_steps`.
    pub min_steps: u32,
    pub max_steps: u32,
    /// `params.ss_guidance`, `shape_guidance`, `tex_guidance`.
    pub min_guidance: f64,
    pub max_guidance: f64,
    /// `params.decimation_target`: the faces of the mesh.
    pub min_decimation_target: u32,
    pub max_decimation_target: u32,
    /// `params.texture_size`.
    pub texture_sizes: Vec<u32>,
    /// `params.texture_format`: `webp`, `png`.
    pub texture_formats: Vec<String>,
    /// `params.foreground_ratio`.
    pub min_foreground_ratio: f64,
    pub max_foreground_ratio: f64,
}

/// The upscaler of the router's machine (not a row of its table): the models
/// it has and the most pixels it reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpscaleEngines {
    pub models: Vec<UpscaleModel>,
    pub max_megapixels: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpscaleModel {
    pub id: String,
    pub scale: u32,
    pub label: String,
    pub description: String,
}

impl RouterClient {
    /// What the engines of the token's kinds can do (`GET /v1/engines`).
    pub async fn engines(&self) -> Result<Engines> {
        self.call(self.request(Method::GET, "/v1/engines"), CONTROL_TIMEOUT).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answer reads back as the router writes it, a kind the token lacks left out.
    #[test]
    fn an_answer_is_read_with_the_kinds_the_token_lacks_left_out() {
        let text = r#"{
            "checked_at": 1730000000000,
            "separation": {"models": [{"id": "two-stems", "stems": ["vocals", "instrumental"]}]},
            "music": {"engines": [{"family": "yue2-turbo", "capabilities": {"length": "lyrics", "max_seconds": 360, "score": "abc-yue2",
                                   "plans": ["full", "melody", "off"], "instrumental": false}, "limit_seconds": 240}]},
            "image-gen": {"max_side": 1024, "max_count": 4},
            "video-gen": {"modes": ["t2v", "i2v"], "steps": [4, 6], "frames": [56, 73], "resolutions": ["864x480"], "fps": 24, "max_seconds": 4, "max_prompt_chars": 2000},
            "mesh-gen": {"formats": ["glb", "obj"], "min_mc_resolution": 32, "max_mc_resolution": 320}
        }"#;
        let answer: Engines = serde_json::from_str(text).unwrap();
        assert_eq!(answer.separation.as_ref().unwrap().models[0].stems.len(), 2);
        assert!(answer.tts.is_none() && answer.upscale.is_none(), "a kind the policy does not list has no entry");
        let turbo = answer.music.as_ref().unwrap().of(Family::Yue2Turbo).unwrap();
        assert!(turbo.is_turbo() && turbo.limit_seconds == 240);
        assert!(answer.music.as_ref().unwrap().of(Family::MusicGen).is_none());
        assert_eq!(answer.image_gen, Some(ImageEngines { max_side: 1024, max_count: 4, steps: None, negative: None, min_side: None, image_input: None }));
        let video = answer.video_gen.as_ref().unwrap();
        assert_eq!((video.modes.as_slice(), video.frames.as_slice(), video.fps, video.max_seconds), (&["t2v".to_string(), "i2v".to_string()][..], &[56, 73][..], 24, 4));
        assert_eq!(answer.mesh_gen.as_ref().unwrap().max_mc_resolution, 320);
        let written = serde_json::to_value(&answer).unwrap();
        assert!(written.get("tts").is_none() && written["image-gen"]["max_count"] == 4);
        assert_eq!((written["video-gen"]["steps"].clone(), written["mesh-gen"]["formats"].clone()), (serde_json::json!([4, 6]), serde_json::json!(["glb", "obj"])));
        // What the picture engines add is left out when not said (an app that reads two fields sees the same), and read when it is.
        assert!(written["image-gen"].get("steps").is_none() && written["image-gen"].get("negative").is_none() && written["image-gen"].get("min_side").is_none());
        let said: Engines = serde_json::from_str(r#"{"image-gen": {"max_side": 1024, "max_count": 4, "steps": [2, 3, 4], "negative": false, "min_side": 64}}"#).unwrap();
        assert_eq!(said.image_gen, Some(ImageEngines { max_side: 1024, max_count: 4, steps: Some(vec![2, 3, 4]), negative: Some(false), min_side: Some(64), image_input: None }));
        let bare: Engines = serde_json::from_str("{}").unwrap();
        assert!(bare.video_gen.is_none() && bare.mesh_gen.is_none(), "an answer from before them reads");
    }
}
