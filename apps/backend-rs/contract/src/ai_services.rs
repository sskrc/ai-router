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
    /// A picture with its background taken away (`/api/ai/remove-background`,
    /// one PNG per request; the first engine is BiRefNet, a mode of the AI
    /// worker: birefnet-background-removal-2026-12-01.md).
    BackgroundRemoval,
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
    /// loaded when it is used and unloaded like any other: the AI-Router's
    /// `embedding_service` speaks the AI services' `/api/ai/*` beside it
    /// (embedding-not-resident-2026-11-15.md).
    Embedding,
    /// Speech from text through the VOICEVOX/COEIROINK wrapper's own API
    /// (`GET /speakers`, `POST /tts`, `POST /unload`,
    /// new-backends-2026-11-15.md section 1 (b)): the same kind of work as
    /// `Tts`, another protocol, so another family. The engine's key, if its
    /// operator set one, goes as `X-API-Key`; a row's URL is a private address
    /// (`NeedsPrivateAddress`).
    TtsWrapper,
    /// A 3D mesh from one image through TripoSR's own API (`POST /generate`,
    /// a request held open, wrapped by a job; section 1 (c)). Keyed and placed like `TtsWrapper`.
    Triposr,
    /// A 3D mesh with PBR textures from one image through TRELLIS.2's own
    /// asynchronous API (`POST /api/jobs`, followed to its end, wrapped by the same
    /// `mesh` job as TripoSR's; trellis2-mesh-2026-11-30.md). Keyed and placed like
    /// `TtsWrapper`.
    Trellis2,
    /// A video with its sound through HyperFlow H3 Flash's own API
    /// (`POST /api/jobs`, section 1 (d)). Keyed and placed like `TtsWrapper`.
    Hyperflow,
    /// A full-duplex speech-to-speech dialogue through haru-server's own API
    /// (`GET /health`, `POST /unload`, and `GET /v1/dialogue`, a WebSocket;
    /// dialogue-haru-2026-11-21.md). Keyed (`X-API-Key`) and placed like
    /// `TtsWrapper`.
    HaruServer,
}

impl Family {
    /// Whether the engine of the family speaks an API of its own and runs on
    /// another machine (TripoSR, HyperFlow, the wrapper, haru-server). All four have one key
    /// at most, which an operator may leave unset, and all four read it as
    /// `X-API-Key`: a row of the family sends its `api_key` so, and its URL must be
    /// a private address (`ai_backends::speaks_own_api`).
    pub fn is_own_api_engine(self) -> bool {
        matches!(self, Family::TtsWrapper | Family::Triposr | Family::Trellis2 | Family::Hyperflow | Family::HaruServer)
    }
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
    /// A picture's background taken away: one PNG per request
    /// (`POST /v1/images/background-removal`, `birefnet`).
    BackgroundRemoval,
    Upscale,
    ImageGen,
    /// A video with its sound from a prompt (and a first picture): a job
    /// (`hyperflow`, new-backends-2026-11-15.md).
    VideoGen,
    /// A 3D mesh from a picture: a job (`triposr`).
    MeshGen,
    /// A full-duplex speech-to-speech dialogue: a WebSocket session
    /// (`GET /v1/dialogue`, `haru-server`, dialogue-haru-2026-11-21.md).
    Dialogue,
    Music,
    /// The web search: the machine's SearXNG, which the router asks for the
    /// caller (ai-router-web-search-2026-11-07.md). Like the upscaler, it is not
    /// a row of the table, and it uses no GPU.
    Search,
}

impl ServiceKind {
    pub const ALL: [ServiceKind; 16] = [
        ServiceKind::Llm,
        ServiceKind::Embedding,
        ServiceKind::Whisper,
        ServiceKind::Ocr,
        ServiceKind::Faces,
        ServiceKind::Clip,
        ServiceKind::Tts,
        ServiceKind::Separation,
        ServiceKind::BackgroundRemoval,
        ServiceKind::Upscale,
        ServiceKind::ImageGen,
        ServiceKind::VideoGen,
        ServiceKind::MeshGen,
        ServiceKind::Dialogue,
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
            Family::Tts | Family::TtsWrapper => ServiceKind::Tts,
            Family::Triposr | Family::Trellis2 => ServiceKind::MeshGen,
            Family::Hyperflow => ServiceKind::VideoGen,
            Family::HaruServer => ServiceKind::Dialogue,
            Family::Separation => ServiceKind::Separation,
            Family::BackgroundRemoval => ServiceKind::BackgroundRemoval,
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
            ServiceKind::BackgroundRemoval => "background-removal",
            ServiceKind::Upscale => "upscale",
            ServiceKind::ImageGen => "image-gen",
            ServiceKind::VideoGen => "video-gen",
            ServiceKind::MeshGen => "mesh-gen",
            ServiceKind::Dialogue => "dialogue",
            ServiceKind::Music => "music",
            ServiceKind::Search => "search",
        }
    }
}

/// The kinds of work the AI-Router's answer lets an app give out: the ones the
/// token may use a row of (`GET /v1/capabilities`). A kind that is not here
/// takes no work: the app's switches for it are off and its index plans no stage
/// for it. Whether a kind that is here answers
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
    /// llama.cpp's `llama-server` behind the Rust embedding service
    /// (`embedding_service`, which starts it on the first request and lets it
    /// go): the embedding service. It comes with the backend (no switch of
    /// its own).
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

    /// The backends of new-backends-2026-11-15.md and dialogue-haru-2026-11-21.md: the wrapper is another
    /// protocol for the kind `tts`, TripoSR and HyperFlow are kinds of their own, each
    /// served by one service of the same name and hosted elsewhere; all
    /// speak an API of their own, and nothing else does.
    #[test]
    fn the_new_backends_are_services_of_their_own_family() {
        assert_eq!(ServiceKind::ALL.len(), 16);
        for (service, family, kind, spelled) in [
            ("tts-wrapper", Family::TtsWrapper, ServiceKind::Tts, "tts"),
            ("triposr", Family::Triposr, ServiceKind::MeshGen, "mesh-gen"),
            ("trellis2", Family::Trellis2, ServiceKind::MeshGen, "mesh-gen"),
            ("hyperflow", Family::Hyperflow, ServiceKind::VideoGen, "video-gen"),
            ("haru-server", Family::HaruServer, ServiceKind::Dialogue, "dialogue"),
        ] {
            assert_eq!(family_of(service), Some(family), "{service}");
            assert_eq!(ServiceKind::of_service(service), Some(kind), "{service}");
            assert_eq!(kind.as_str(), spelled);
            assert_eq!(serde_json::to_value(family).unwrap(), service, "the family is spelled as its service");
            let spec = get(service).unwrap();
            assert!(spec.runtime.is_none() && spec.unit.is_none() && spec.install.is_none() && spec.port.is_none(), "{service} is hosted elsewhere");
        }
        let own: Vec<&str> = services().iter().filter(|service| service.family.is_own_api_engine()).map(|service| service.name.as_str()).collect();
        assert_eq!(own, ["tts-wrapper", "triposr", "trellis2", "hyperflow", "haru-server"]);
        assert_eq!(serde_json::from_str::<ServiceKind>("\"video-gen\"").unwrap(), ServiceKind::VideoGen);
        assert_eq!(serde_json::from_str::<ServiceKind>("\"mesh-gen\"").unwrap(), ServiceKind::MeshGen);
    }

    #[test]
    fn the_kinds_offered_are_a_set() {
        let some = Offered::of([ServiceKind::Ocr, ServiceKind::Ocr, ServiceKind::Clip]);
        assert!(some.has(ServiceKind::Ocr) && some.has(ServiceKind::Clip) && !some.has(ServiceKind::Whisper));
        assert_eq!(some.kinds().collect::<Vec<_>>(), [ServiceKind::Ocr, ServiceKind::Clip]);
        assert!(!Offered::default().has(ServiceKind::Llm));
        assert!(ServiceKind::ALL.into_iter().all(|kind| Offered::all().has(kind)));
    }

    /// BiRefNet is a mode of the AI worker with a protocol of its own (one PNG
    /// per picture), so a family and a kind of its own, run here
    /// (birefnet-background-removal-2026-12-01.md).
    #[test]
    fn the_background_remover_is_a_mode_of_the_worker_with_a_family_of_its_own() {
        assert_eq!(family_of("birefnet"), Some(Family::BackgroundRemoval));
        assert_eq!(ServiceKind::of_service("birefnet"), Some(ServiceKind::BackgroundRemoval));
        assert_eq!(serde_json::to_value(Family::BackgroundRemoval).unwrap(), "background-removal");
        assert_eq!(ServiceKind::BackgroundRemoval.as_str(), "background-removal");
        assert!(!Family::BackgroundRemoval.is_own_api_engine());
        let spec = get("birefnet").unwrap();
        assert_eq!((spec.runtime, spec.unit.as_deref(), spec.install.as_deref(), spec.port), (Some(Runtime::AiWorker), Some("ai-birefnet"), Some("INSTALL_AI_BIREFNET"), Some(8607)));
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
        for family in [Family::ImageGen, Family::MusicGen, Family::Yue2Turbo, Family::TtsWrapper, Family::Triposr, Family::Trellis2, Family::Hyperflow, Family::HaruServer] {
            assert!(services().iter().any(|service| service.family == family && service.runtime.is_none()), "{family:?}");
        }
    }
}
