//! What the servers of the external APIs a turn calls itself said of their
//! models, kept a while (`llm-wire`'s `ModelCatalog`): the window, pictures,
//! thinking, and what a server refused (chat-product-split-2026-11-07.md
//! section 2).
//!
//! The chat never fetches a model: a connection to an external API names the
//! models it has. A row of AI-Router's is not asked here at all: what it offers
//! is what AI-Router's capabilities said (`rows`).

use super::*;
use llm_wire::llm::{LlmClient, ModelCatalog, ReplySink};
use llm_wire::ollama::{Ollama, PullModel};
use std::future::Future;

/// A server that is never asked to fetch a model.
#[derive(Default)]
pub struct RefusePull;

impl PullModel for RefusePull {
    async fn pull(&self, _ollama: &Ollama, model: &str) -> Result<(), String> {
        Err(format!("the model {model} is not on its server, and this deployment does not fetch models"))
    }
}

/// The models' catalog of a loop: one that fetches nothing.
#[derive(Default)]
pub struct ChatCatalog(ModelCatalog<RefusePull>);

impl ChatCatalog {
    pub async fn chat(
        &self,
        client: &LlmClient,
        messages: Vec<Value>,
        tools: Option<Vec<Value>>,
        stream: bool,
        sink: &mut impl ReplySink,
        stop: impl Future<Output = ()>,
    ) -> Result<AssistantReply, String> {
        client.chat(&self.0, messages, tools, stream, sink, stop).await
    }

    pub async fn image_capability(&self, client: &LlmClient) -> Result<bool, String> {
        client.image_capability(&self.0).await
    }

    pub async fn window(&self, client: &LlmClient) -> Option<u64> {
        client.window(&self.0).await
    }
}
