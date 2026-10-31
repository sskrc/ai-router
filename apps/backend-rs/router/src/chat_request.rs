//! A chat request as the router holds it, whichever API family it came in by:
//! the shape `rag_core::llm::LlmClient` takes (Ollama-shaped messages, tools in
//! OpenAI's `function` form), and what the router decides by (the model, the
//! class asked for, the thinking asked for). `openai_wire` and
//! `anthropic_wire` read a family's request into it and write the reply back
//! out (ai-router-2026-11-01.md section 6).

use crate::api::ApiError;
use axum::http::StatusCode;
use rag_core::arbiter::gpu::LeaseClass;
use rag_core::thinking::{ThinkingAsk, ThinkingLevel};
use rand::RngCore;
use serde_json::Value;

/// Which family's API a request came in by, and its reply goes back in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    OpenAi,
    Anthropic,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    /// A row's id or a bundle's name.
    pub model: String,
    /// Ollama-shaped: `role`, `content` as text, `images` as bare base64,
    /// `tool_calls` with `arguments` as an object, `tool` messages with
    /// `tool_call_id`.
    pub messages: Vec<Value>,
    /// OpenAI's `{"type": "function", "function": {name, description, parameters}}`.
    pub tools: Vec<Value>,
    pub stream: bool,
    pub ask: ThinkingAsk,
    pub level: Option<ThinkingLevel>,
    /// The class the body asked for (OpenAI's `service_tier`); the header
    /// `X-AI-Priority` is the handler's.
    pub tier: Option<LeaseClass>,
    /// OpenAI: `stream_options.include_usage`.
    pub include_usage: bool,
    /// Whether the caller turned thinking on (Anthropic's `thinking`): a model
    /// that thinks without being able to sign it shows its thoughts only then.
    pub wants_thinking: bool,
    /// Anthropic: the content blocks of an assistant message that carry
    /// thinking, by the message's place in `messages`, as the caller sent
    /// them (a thought comes back to the row that made it, signature and all:
    /// `completion::attach_thinking`).
    pub thinking_blocks: Vec<(usize, Vec<Value>)>,
    /// Whether a message carries an image.
    pub has_images: bool,
}

impl ChatRequest {
    pub fn new(model: String) -> Self {
        Self {
            model,
            messages: Vec::new(),
            tools: Vec::new(),
            stream: false,
            ask: ThinkingAsk::On,
            level: None,
            tier: None,
            include_usage: false,
            wants_thinking: false,
            thinking_blocks: Vec::new(),
            has_images: false,
        }
    }
}

/// A request the router cannot take, with the code a caller decides by.
pub fn invalid(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, code)
}

/// The depth a request names: the APIs' own words.
pub fn level_named(text: &str) -> Option<ThinkingLevel> {
    ThinkingLevel::ALL.into_iter().find(|level| level.as_str() == text.trim().to_ascii_lowercase())
}

/// The bare base64 of an image given as a `data:` URL; `None` for a link to
/// somewhere else (the router does not fetch what a caller points it at).
pub fn image_of_data_url(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("data:")?;
    let (head, data) = rest.split_once(',')?;
    (head.split(';').any(|part| part.eq_ignore_ascii_case("base64")) && !data.trim().is_empty()).then(|| data.trim().to_string())
}

/// `n` random bytes in hex: the part of an id that differs.
pub fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buffer);
    hex::encode(buffer)
}

pub fn unix_seconds() -> i64 {
    crate::util::now_ms() / 1000
}

/// A tool call's id: the one the model gave, else a made-up one (a local
/// model may give none, and a result names its call).
pub fn call_id(given: &str, prefix: &str) -> String {
    if given.trim().is_empty() {
        format!("{prefix}_{}", random_hex(12))
    } else {
        given.to_string()
    }
}

/// How the `usage` of a reply reads: what was read and what was written.
pub fn usage_of(reply: &rag_core::llm::AssistantReply) -> (u64, u64) {
    reply.usage.map_or((0, 0), |usage| (usage.prompt_tokens, usage.completion_tokens))
}

/// What a streamed reply is written as: the pieces of a family's event
/// stream, each ready to send. Nothing is sent before the first piece
/// arrives, so a request that fails at once is an HTTP error and not an
/// event.
pub trait StreamWriter: Send {
    /// What the step read, when the row says it before the reply.
    fn prompt_read(&mut self, _tokens: u64) {}
    fn thinking(&mut self, text: &str) -> Vec<String>;
    fn content(&mut self, text: &str) -> Vec<String>;
    /// The reply is whole: close what is open and say how it ended.
    fn finish(&mut self, reply: &rag_core::llm::AssistantReply) -> Vec<String>;
    /// The reply broke off: say so with `code`.
    fn fail(&mut self, code: &str) -> Vec<String>;
}
