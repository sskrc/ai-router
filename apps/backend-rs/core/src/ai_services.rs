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

use serde::Deserialize;
use std::sync::LazyLock;

/// What kind of server a service is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Family {
    /// An LLM server: Ollama, or an OpenAI-compatible one (`common::llm`).
    Llm,
    /// A mode of apps/ai-worker (`/api/ai/*`, `common::ai_service_client`).
    AiWorker,
    /// The Rust Whisper service (`workers::whisper_service`).
    Whisper,
}

/// One service of the list.
#[derive(Debug, Clone, Deserialize)]
pub struct AiServiceSpec {
    /// What an endpoint row names (`service`).
    pub name: String,
    pub family: Family,
    /// Its systemd unit, when the setup installs one.
    #[serde(default)]
    pub unit: Option<String>,
    /// The setting that installs it.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Every service the setup installs has a unit, a setting and a port, and
    /// the names are unique: the setup makes its units, routes and default
    /// table from these.
    #[test]
    fn the_list_says_what_the_setup_needs() {
        let mut seen = std::collections::HashSet::new();
        for service in services() {
            assert!(seen.insert(service.name.as_str()), "{} twice", service.name);
            if service.install.is_some() {
                assert!(service.unit.is_some() && service.port.is_some(), "{} is installed without a unit or a port", service.name);
            }
            if service.family != Family::Llm {
                assert!(service.install.is_some(), "{} is not installed by anything", service.name);
            }
        }
        assert_eq!(port("whisper"), Some(8604));
        assert_eq!(get("openai").map(|service| service.family), Some(Family::Llm));
    }
}
