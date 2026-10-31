//! The AI services, as `deploy/ai-services.json` lists them: the one list
//! the setup, the backend, the AI worker and the screens read
//! (architecture-review-ai-services-2026-10-18.md).
//!
//! The list and the ports used to be written by hand in some 18 places in
//! four languages: the setup's unit names, its AI gateway's routes (twice,
//! one copy for the container), the default endpoint table, the Whisper
//! service's port, the AI worker's families. A service added to one and not
//! to the others was installed and not routed, or routed and not started.
//!
//! What a service does stays where it is done (the dispatch by name in the
//! scheduler and the workers): this is which services there are, what each
//! is, and where it listens.
//!
//! Two questions, two fields (chat-features-2026-10-22.md S): the `family` is
//! the protocol the backend speaks to the service (docs/ai-service-protocols.md),
//! and the `runtime` is the program this repository runs it with. The
//! backend reads the family only: an engine speaking the same protocol is
//! another row, not another code path.

use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// The protocol a service speaks: what the backend sends it and reads back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum Family {
    /// An LLM server: Ollama, an OpenAI-compatible one or Anthropic's
    /// (`common::llm`).
    Llm,
    /// OCR, faces and the image embedding (`/api/ai/*`,
    /// `common::ai_service_client`).
    AiWorker,
    /// Transcription (`/api/ai/transcribe`).
    Whisper,
    /// Speech from text (`/api/ai/speech`).
    Tts,
    /// The stems of a recording (`/api/ai/separate`, a job).
    Separation,
    /// Images from a prompt (`/api/ai/generate`, a job).
    ImageGen,
    /// Music from tags and lyrics, and its score (`/api/ai/generate`, a job).
    MusicGen,
    /// Music, its score and covers through YuE2-Turbo's own API (`/v1/jobs`,
    /// yue2-music-backends-2026-10-29.md): another protocol, so another
    /// family, beside `MusicGen` rather than in it.
    Yue2Turbo,
    /// Text embeddings: an OpenAI-compatible `POST /v1/embeddings`
    /// (`embedding_server`, ai-router-2026-11-01.md section 9). One model,
    /// resident: the arbiter never unloads it.
    Embedding,
}

/// The program this repository runs a service with. A service without one
/// is an engine hosted elsewhere, named by a row's URL: the setup installs
/// nothing for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Runtime {
    /// The Ollama server (its address comes from the setup's `OLLAMA_HOST`).
    Ollama,
    /// A mode of apps/ai-worker: one process, one service (`main.py`).
    AiWorker,
    /// The Rust Whisper service (`whisper_service`).
    Whisper,
    /// llama.cpp's `llama-server`, started by `llama-native-launcher`: the
    /// embedding server. It comes with the backend (no switch of its own).
    LlamaServer,
}

/// One service of the list.
#[derive(Debug, Clone, Deserialize)]
pub struct AiServiceSpec {
    /// What an endpoint row names (`service`).
    pub name: String,
    pub family: Family,
    /// What runs it here; `None` for an engine hosted elsewhere.
    #[serde(default)]
    pub runtime: Option<Runtime>,
    /// Its systemd unit, when the setup installs one.
    #[serde(default)]
    pub unit: Option<String>,
    /// The setting that installs it; none for a service that comes with the
    /// backend (the embedding server).
    #[serde(default)]
    pub install: Option<String>,
    /// Where it listens on its host.
    #[serde(default)]
    pub port: Option<u16>,
    /// The model of the default table's row.
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Deserialize)]
struct Manifest {
    services: Vec<AiServiceSpec>,
}

static SERVICES: LazyLock<Vec<AiServiceSpec>> = LazyLock::new(|| {
    serde_json::from_str::<Manifest>(include_str!("../../../../deploy/ai-services.json"))
        .expect("deploy/ai-services.json is the list of the AI services")
        .services
});

static NAMES: LazyLock<Vec<&'static str>> = LazyLock::new(|| SERVICES.iter().map(|service| service.name.as_str()).collect());

/// Every service, in the list's order.
pub fn services() -> &'static [AiServiceSpec] {
    &SERVICES
}

/// The services an endpoint row may name, in the list's order.
pub fn names() -> &'static [&'static str] {
    &NAMES
}

pub fn get(name: &str) -> Option<&'static AiServiceSpec> {
    SERVICES.iter().find(|service| service.name == name)
}

/// Where the service `name` listens on its host.
pub fn port(name: &str) -> Option<u16> {
    get(name).and_then(|service| service.port)
}

/// The protocol the service `name` speaks.
pub fn family_of(name: &str) -> Option<Family> {
    get(name).map(|service| service.family)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A service this repository runs has a unit and a port, and a setting
    /// that installs it unless it comes with the backend (the embedding
    /// server); an engine hosted elsewhere has none of them (the setup makes
    /// no unit, route or default row for it). The names are unique: the
    /// setup makes its units, routes and default table from these.
    #[test]
    fn the_list_says_what_the_setup_needs() {
        let mut seen = std::collections::HashSet::new();
        for service in services() {
            assert!(seen.insert(service.name.as_str()), "{} twice", service.name);
            let installed = [service.unit.is_some(), service.install.is_some(), service.port.is_some()];
            match service.runtime {
                Some(Runtime::LlamaServer) => assert_eq!(installed, [true, false, true], "{} comes with the backend: a unit and a port, no switch", service.name),
                Some(_) => assert_eq!(installed, [true; 3], "{} runs here without a unit, a setting or a port", service.name),
                None => assert_eq!(installed, [false; 3], "{} is hosted elsewhere and has a unit, a setting or a port", service.name),
            }
        }
        assert_eq!(port("whisper"), Some(8604));
        assert_eq!(family_of("embedding"), Some(Family::Embedding));
        assert_eq!(family_of("openai"), Some(Family::Llm));
        // The generators are engines someone else hosts (chat-features-2026-10-22.md S).
        for family in [Family::ImageGen, Family::MusicGen, Family::Yue2Turbo] {
            assert!(services().iter().any(|service| service.family == family && service.runtime.is_none()), "{family:?}");
        }
    }
}
