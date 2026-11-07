//! The models' state the loop calls with, and whether a model the server lacks
//! is fetched for it (ai-router-2026-11-01.md section 6).
//!
//! RAG-System pulls an Ollama model that is not on its server, with the
//! progress the screen shows (`Pulling`). AI-Router never fetches a model on
//! a caller's request: what its servers hold is the operator's to decide, so a
//! turn on a row whose model is missing fails with the reason (`Refusing`),
//! as the compatible API does.

use super::*;
use llm_wire::llm::{LlmClient, ModelCatalog, ReplySink};
use llm_wire::ollama::{Ollama, PullModel, Pulls};
use std::future::Future;

/// A server that is never asked to fetch a model.
#[derive(Default)]
pub struct RefusePull;

impl PullModel for RefusePull {
    async fn pull(&self, _ollama: &Ollama, model: &str) -> Result<(), String> {
        Err(format!("the model {model} is not on its server, and this deployment does not fetch models"))
    }
}

/// The models' catalog of a loop: one that fetches what is missing, or one that
/// does not.
pub enum ChatCatalog {
    Pulling(Arc<ModelCatalog<Pulls>>),
    Refusing(Box<ModelCatalog<RefusePull>>),
}

/// Every catalog asks an Ollama for the process's window
/// (`config::ollama_window`), so each call of a row asks for the same one.
impl Default for ChatCatalog {
    fn default() -> Self {
        Self::Pulling(Arc::new(ModelCatalog::new(Pulls::default()).with_ollama_window(ai_router_core::config::ollama_window())))
    }
}

impl ChatCatalog {
    /// A catalog that fetches nothing.
    pub fn refusing() -> Self {
        Self::Refusing(Box::new(ModelCatalog::new(RefusePull).with_ollama_window(ai_router_core::config::ollama_window())))
    }

    /// The pulls running now, when this catalog fetches models.
    pub fn pulls(&self) -> Option<&Pulls> {
        match self {
            Self::Pulling(catalog) => Some(catalog.puller()),
            Self::Refusing(_) => None,
        }
    }

    pub async fn chat(
        &self,
        client: &LlmClient,
        messages: Vec<Value>,
        tools: Option<Vec<Value>>,
        stream: bool,
        sink: &mut impl ReplySink,
        stop: impl Future<Output = ()>,
    ) -> Result<AssistantReply, String> {
        match self {
            Self::Pulling(catalog) => client.chat(catalog, messages, tools, stream, sink, stop).await,
            Self::Refusing(catalog) => client.chat(catalog.as_ref(), messages, tools, stream, sink, stop).await,
        }
    }

    pub async fn facts(&self, client: &LlmClient) -> Result<(), String> {
        match self {
            Self::Pulling(catalog) => client.facts(catalog.as_ref()).await.map(|_| ()),
            Self::Refusing(catalog) => client.facts(catalog.as_ref()).await.map(|_| ()),
        }
    }

    pub async fn image_capability(&self, client: &LlmClient) -> Result<bool, String> {
        match self {
            Self::Pulling(catalog) => client.image_capability(catalog.as_ref()).await,
            Self::Refusing(catalog) => client.image_capability(catalog.as_ref()).await,
        }
    }

    pub async fn window(&self, client: &LlmClient) -> Option<u64> {
        match self {
            Self::Pulling(catalog) => client.window(catalog.as_ref()).await,
            Self::Refusing(catalog) => client.window(catalog.as_ref()).await,
        }
    }

    pub async fn describe_image(&self, client: &LlmClient, prompt: &str, bytes: &[u8], mime: Option<&str>, timeout: Duration) -> Result<String, String> {
        match self {
            Self::Pulling(catalog) => client.describe_image(catalog.as_ref(), prompt, bytes, mime, timeout).await,
            Self::Refusing(catalog) => client.describe_image(catalog.as_ref(), prompt, bytes, mime, timeout).await,
        }
    }
}
