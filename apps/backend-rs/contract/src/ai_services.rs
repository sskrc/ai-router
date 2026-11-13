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

/// The kinds of work an app is given: what a token of the AI-Router lists
/// (`services` of its policy) and what `GET /v1/capabilities` answers by. The
/// endpoint table names a service by its engine (`yomitoku`, `face`,
/// `kokoro`); a caller asks for a kind of work, and the router picks the row
/// (ai-router-2026-11-01.md section 5). One list for the router, its client
/// and the app, so that a name is spelled in one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceKind {
    Llm,
    Embedding,
    Whisper,
    Ocr,
    Faces,
    Clip,
    Tts,
    Separation,
    Upscale,
    ImageGen,
    Music,
    /// The web search: the machine's SearXNG, which the router asks for the
    /// caller (ai-router-web-search-2026-11-07.md). Like the upscaler, it is not
    /// a row of the table, and it uses no GPU.
    Search,
}

impl ServiceKind {
    pub const ALL: [ServiceKind; 12] = [
        ServiceKind::Llm,
        ServiceKind::Embedding,
        ServiceKind::Whisper,
        ServiceKind::Ocr,
        ServiceKind::Faces,
        ServiceKind::Clip,
        ServiceKind::Tts,
        ServiceKind::Separation,
        ServiceKind::Upscale,
        ServiceKind::ImageGen,
        ServiceKind::Music,
        ServiceKind::Search,
    ];

    /// The kind of work an endpoint table's service does, from the protocol
    /// it speaks (`Family`). `None` for a name this build does not know.
    ///
    /// There is no row for `Upscale` or `Search`: the upscaler is a program of
    /// the machine and the search its SearXNG, not services of the table.
    pub fn of_service(service: &str) -> Option<Self> {
        Some(match family_of(service)? {
            Family::Llm => ServiceKind::Llm,
            Family::Embedding => ServiceKind::Embedding,
            Family::Whisper => ServiceKind::Whisper,
            Family::Tts => ServiceKind::Tts,
            Family::Separation => ServiceKind::Separation,
            Family::ImageGen => ServiceKind::ImageGen,
            Family::MusicGen | Family::Yue2Turbo => ServiceKind::Music,
            // One protocol, three engines: the OCR, the faces and the image vectors.
            Family::AiWorker => match service {
                "yomitoku" => ServiceKind::Ocr,
                "face" => ServiceKind::Faces,
                "clip" => ServiceKind::Clip,
                _ => return None,
            },
        })
    }

    /// The name a policy and an answer give it.
    pub fn as_str(self) -> &'static str {
        match self {
            ServiceKind::Llm => "llm",
            ServiceKind::Embedding => "embedding",
            ServiceKind::Whisper => "whisper",
            ServiceKind::Ocr => "ocr",
            ServiceKind::Faces => "faces",
            ServiceKind::Clip => "clip",
            ServiceKind::Tts => "tts",
            ServiceKind::Separation => "separation",
            ServiceKind::Upscale => "upscale",
            ServiceKind::ImageGen => "image-gen",
            ServiceKind::Music => "music",
            ServiceKind::Search => "search",
        }
    }
}

/// Reads the list of an answer whose entries carry a `kind`, leaving out the
/// entries of a kind this build does not know (`#[serde(deserialize_with)]`).
///
/// The router adds a kind now and then (`search` came with 0.3.0), and a
/// caller built before that must still read the rest of the answer
/// (ai-router-service-kind-unknown-2026-11-13.md). A kind this build does
/// not know is a kind it has no feature for, so the entry is as good as not
/// there: the caller offers what it knows and does not break on the rest.
/// Only an unknown *name* is skipped: an entry with a known kind that is
/// malformed, or a `kind` that is not a string, is still an error.
///
/// `ServiceKind` itself stays strict, so that a policy or a token's request
/// that names a kind the router does not know is refused, not read as
/// nothing (the server's side of the same names).
pub fn deserialize_known_kinds<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    use serde::de::Error;
    let entries = Vec::<serde_json::Value>::deserialize(deserializer)?;
    entries
        .into_iter()
        .filter(|entry| !entry.get("kind").is_some_and(|kind| kind.is_string() && serde_json::from_value::<ServiceKind>(kind.clone()).is_err()))
        .map(|entry| serde_json::from_value(entry).map_err(D::Error::custom))
        .collect()
}

/// The kinds of work the AI-Router's answer lets an app give out: the ones the
/// token may use a row of (`GET /v1/capabilities`). A kind that is not here
/// takes no work: the settings' switches for it are off (`Settings::in_effect`)
/// and the index plans no stage for it. Whether a kind that is here answers
/// now is another question, asked of the liveness round.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offered(std::collections::BTreeSet<ServiceKind>);

impl Offered {
    pub fn of(kinds: impl IntoIterator<Item = ServiceKind>) -> Self {
        Self(kinds.into_iter().collect())
    }

    /// Every kind (a test's, and a node that has no router to ask is not one).
    pub fn all() -> Self {
        Self::of(ServiceKind::ALL)
    }

    pub fn has(&self, kind: ServiceKind) -> bool {
        self.0.contains(&kind)
    }

    pub fn kinds(&self) -> impl Iterator<Item = ServiceKind> + '_ {
        self.0.iter().copied()
    }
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

    /// Every service of the list is a kind of work the router's token can list
    /// (`ServiceKind`), and each kind but the upscaler and the search (the router's
    /// machine's program and SearXNG, not services) has a service; the names read
    /// back as spelled.
    #[test]
    fn every_service_is_a_kind_of_work() {
        for service in services() {
            assert!(ServiceKind::of_service(&service.name).is_some(), "{} has no kind of work", service.name);
        }
        for kind in ServiceKind::ALL {
            let served = services().iter().any(|service| ServiceKind::of_service(&service.name) == Some(kind));
            assert_eq!(served, !matches!(kind, ServiceKind::Upscale | ServiceKind::Search), "{kind:?}");
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str(), "the policy's spelling is the answer's");
        }
        assert_eq!(ServiceKind::of_service("unknown"), None);
    }

    #[test]
    fn the_kinds_offered_are_a_set() {
        let some = Offered::of([ServiceKind::Ocr, ServiceKind::Ocr, ServiceKind::Clip]);
        assert!(some.has(ServiceKind::Ocr) && some.has(ServiceKind::Clip) && !some.has(ServiceKind::Whisper));
        assert_eq!(some.kinds().collect::<Vec<_>>(), [ServiceKind::Ocr, ServiceKind::Clip]);
        assert!(!Offered::default().has(ServiceKind::Llm));
        assert!(ServiceKind::ALL.into_iter().all(|kind| Offered::all().has(kind)));
    }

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

    #[derive(Debug, PartialEq, Deserialize)]
    struct Entry {
        kind: ServiceKind,
        n: u32,
    }

    #[derive(Debug, Deserialize)]
    struct Answer {
        #[serde(deserialize_with = "deserialize_known_kinds")]
        entries: Vec<Entry>,
    }

    /// A list read by `deserialize_known_kinds` keeps what this build knows, in
    /// order, and drops an entry whose kind is a name it does not know.
    #[test]
    fn a_list_of_kinds_keeps_the_known_ones_in_order() {
        let answer: Answer = serde_json::from_str(r#"{"entries": [{"kind": "ocr", "n": 1}, {"kind": "from-the-future", "n": 2}, {"kind": "search", "n": 3}]}"#).unwrap();
        assert_eq!(answer.entries, [Entry { kind: ServiceKind::Ocr, n: 1 }, Entry { kind: ServiceKind::Search, n: 3 }]);
        let empty: Answer = serde_json::from_str(r#"{"entries": []}"#).unwrap();
        assert!(empty.entries.is_empty());
    }

    /// `ServiceKind` itself stays strict: a policy or a request that names a
    /// kind the router does not know is refused, not read as nothing.
    #[test]
    fn a_kind_is_strict_where_it_is_written() {
        assert!(serde_json::from_str::<ServiceKind>(r#""from-the-future""#).is_err());
        assert!(serde_json::from_str::<Vec<ServiceKind>>(r#"["llm", "from-the-future"]"#).is_err());
        // An unknown name is not an unknown kind to the list's reader only when it is a name:
        // a broken entry of a known kind is still an error.
        assert!(serde_json::from_str::<Answer>(r#"{"entries": [{"kind": "ocr"}]}"#).is_err());
        assert!(serde_json::from_str::<Answer>(r#"{"entries": [{"kind": ["ocr"], "n": 1}]}"#).is_err());
    }
}
