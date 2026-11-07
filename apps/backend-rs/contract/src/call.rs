//! A tool call as the model made it, and what a step read. The wire of the
//! LLM APIs (`llm-wire`) makes them, and what an app that hosts a turn reads
//! (`ai-host-contract`) carries them; both build on this crate, and neither on
//! the other (chat-product-split-2026-11-07.md section 6, step L1).

use serde_json::{json, Value};

/// One call of a tool by the model.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Parsed arguments (an object when the model produced valid JSON; `{}`
    /// otherwise, with the raw text kept under `_raw` for the trace).
    pub arguments: Value,
}

/// One step's token accounting: how much of the model's window the step used.
///
/// `prompt_tokens` already includes everything the step read (system
/// prompt, the history that survived the cap, and every tool result the loop
/// has appended so far), so a reader of the window's use takes the *latest*
/// step's value and never sums across steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContextUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// The window this step ran in. `None` for a hosted API that publishes no
    /// probe for it and whose row does not say: the share of the window is not
    /// known, and is not guessed (chat-context-gauge-2026-09-22.md).
    pub context_length: Option<u64>,
}

impl ContextUsage {
    pub fn to_json(self) -> Value {
        json!({
            "prompt_tokens": self.prompt_tokens,
            "completion_tokens": self.completion_tokens,
            "context_length": self.context_length,
        })
    }
}
