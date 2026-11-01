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

use rag_core::ai_service_client::heavy::{EngineAbout, SeparationModel, Voice};
use rag_core::ai_service_client::music::MusicCapabilities;
use rag_core::ai_services::Family;
use crate::client::{RouterClient, CONTROL_TIMEOUT};
use crate::error::Result;
use reqwest::Method;
use serde::{Deserialize, Serialize};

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upscale: Option<UpscaleEngines>,
    /// The picture-embedding (CLIP) engine: the model its vectors are of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<ClipEngines>,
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
}

/// The music engines that answer, one per family: what a request for songs is cut to.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MusicEngines {
    pub engines: Vec<MusicEngine>,
}

impl MusicEngines {
    /// The engine of `family`, if one answers.
    pub fn of(&self, family: Family) -> Option<&MusicEngine> {
        self.engines.iter().find(|engine| engine.family == family)
    }
}

/// A music family (`music-gen`, `yue2-turbo`) as the engines of its rows say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicEngine {
    pub family: Family,
    /// What the engine says it makes.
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

/// What a picture may be: the bounds the admin set on the rows, the largest of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageEngines {
    /// The longest side, a multiple of 16.
    pub max_side: u32,
    /// The most pictures one request makes.
    pub max_count: u32,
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
            "image-gen": {"max_side": 1024, "max_count": 4}
        }"#;
        let answer: Engines = serde_json::from_str(text).unwrap();
        assert_eq!(answer.separation.as_ref().unwrap().models[0].stems.len(), 2);
        assert!(answer.tts.is_none() && answer.upscale.is_none(), "a kind the policy does not list has no entry");
        let turbo = answer.music.as_ref().unwrap().of(Family::Yue2Turbo).unwrap();
        assert!(turbo.is_turbo() && turbo.limit_seconds == 240);
        assert!(answer.music.as_ref().unwrap().of(Family::MusicGen).is_none());
        assert_eq!(answer.image_gen, Some(ImageEngines { max_side: 1024, max_count: 4 }));
        let written = serde_json::to_value(&answer).unwrap();
        assert!(written.get("tts").is_none() && written["image-gen"]["max_count"] == 4);
    }
}
