//! Whether a model thinks, and how deeply (chat-features-2026-10-22.md T).
//!
//! The admin says, row by row, how a model thinks ([`ThinkingSupport`]) and
//! how deeply ([`ThinkingLevel`]); the user says only whether to think. What
//! is sent is decided in one place, [`resolve`], from the row, what the
//! server says of the model, and what the caller asks; each family's wire
//! layer then writes that [`ThinkingMode`] in its own way
//! (`ollama::apply_thinking`, `openai_compat::apply_thinking`,
//! `anthropic_compat::apply_thinking`). A model that is not known to think
//! is sent nothing: a field it does not know may be an error.

use serde::{Deserialize, Serialize};

/// How a row's model thinks. Absent on the row: what its server says
/// (`auto`), and nothing when it says nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ThinkingSupport {
    /// It thinks, and can be told not to: the chat shows the switch.
    Toggle,
    /// It thinks and cannot be told not to (gpt-oss, Anthropic's current
    /// models): only the depth is sent.
    Always,
    /// It does not think: nothing is sent.
    #[serde(rename = "none")]
    Unsupported,
}

/// How deeply a thinking model thinks. Unset: the server's default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ThinkingLevel {
    Low,
    Medium,
    High,
}

impl ThinkingLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// How a family that has more than one way says it (`LlmProvider::thinking_wires`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ThinkingWire {
    /// OpenAI-compatible: `reasoning_effort` (OpenAI and other clouds).
    ReasoningEffort,
    /// OpenAI-compatible: `chat_template_kwargs.enable_thinking`
    /// (llama-server, vLLM). It has no depth.
    ChatTemplateKwargs,
    /// Anthropic: off is `thinking: {type: "disabled"}`.
    Disabled,
    /// Anthropic: off is `thinking: {type: "between_tools"}`.
    BetweenTools,
}

/// What the server says of a model's thinking (`ModelFacts::thinking`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ThinkingFacts {
    /// `None`: the server does not say.
    pub support: Option<ThinkingSupport>,
    /// The way the server is spoken to, when it shows which (a
    /// llama-server answers `/props`).
    pub wire: Option<ThinkingWire>,
}

/// What a caller asks of one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThinkingAsk {
    /// Think (the user's switch on, or not given).
    #[default]
    On,
    /// The user's switch is off: a model that can stop does.
    Off,
    /// A call that needs no thought (a title, a translation, the benchmark):
    /// off where it can be, the least depth where it cannot.
    Least,
}

impl ThinkingAsk {
    /// The user's switch as the request carries it: absent is on.
    pub fn from_switch(on: Option<bool>) -> Self {
        if on == Some(false) {
            Self::Off
        } else {
            Self::On
        }
    }
}

/// What one call sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinkingMode {
    /// No field at all: the model is not known to think, or its server
    /// refused the field once.
    Unsent,
    Off,
    On(Option<ThinkingLevel>),
}

/// The mode of one call: the row's own setting, else what the server says;
/// a model that is not known to think is sent nothing.
pub fn resolve(row: Option<ThinkingSupport>, facts: Option<ThinkingSupport>, level: Option<ThinkingLevel>, ask: ThinkingAsk) -> ThinkingMode {
    match row.or(facts) {
        None | Some(ThinkingSupport::Unsupported) => ThinkingMode::Unsent,
        Some(ThinkingSupport::Toggle) => match ask {
            ThinkingAsk::On => ThinkingMode::On(level),
            ThinkingAsk::Off | ThinkingAsk::Least => ThinkingMode::Off,
        },
        Some(ThinkingSupport::Always) => match ask {
            ThinkingAsk::On | ThinkingAsk::Off => ThinkingMode::On(level),
            ThinkingAsk::Least => ThinkingMode::On(Some(ThinkingLevel::Low)),
        },
    }
}

/// Whether a refusal is about the thinking field: a 4xx whose text names
/// it. Such a call is sent once more without the field.
pub fn refusal_names_thinking(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    let client_error = lower.match_indices("http 4").any(|(at, _)| {
        lower[at + "http 4".len()..].chars().take(2).filter(char::is_ascii_digit).count() == 2
    });
    client_error && ["think", "reasoning", "effort"].iter().any(|word| lower.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ThinkingAsk::{Least, Off, On};
    use ThinkingSupport::{Always, Toggle, Unsupported};

    /// The row wins over the server; nothing known is nothing sent; off is
    /// off only where the model can stop, and a chore asks for the least.
    #[test]
    fn the_mode_follows_the_row_then_the_server_then_the_ask() {
        let high = Some(ThinkingLevel::High);
        assert_eq!(resolve(None, None, high, On), ThinkingMode::Unsent);
        assert_eq!(resolve(Some(Unsupported), Some(Toggle), high, On), ThinkingMode::Unsent);
        assert_eq!(resolve(None, Some(Toggle), high, On), ThinkingMode::On(high));
        assert_eq!(resolve(None, Some(Toggle), None, Off), ThinkingMode::Off);
        assert_eq!(resolve(None, Some(Toggle), high, Least), ThinkingMode::Off);
        assert_eq!(resolve(Some(Always), Some(Toggle), high, Off), ThinkingMode::On(high));
        assert_eq!(resolve(Some(Always), None, None, On), ThinkingMode::On(None));
        assert_eq!(resolve(Some(Always), None, high, Least), ThinkingMode::On(Some(ThinkingLevel::Low)));
        assert_eq!(resolve(Some(Toggle), Some(Unsupported), None, On), ThinkingMode::On(None));
        assert_eq!(ThinkingAsk::from_switch(None), On);
        assert_eq!(ThinkingAsk::from_switch(Some(true)), On);
        assert_eq!(ThinkingAsk::from_switch(Some(false)), Off);
    }

    #[test]
    fn a_refusal_about_thinking_is_a_4xx_naming_it() {
        assert!(refusal_names_thinking(r#"ollama chat failed: HTTP 400 Bad Request: "m" does not support thinking"#));
        assert!(refusal_names_thinking("openai-compatible chat failed for m: HTTP 400 Bad Request: Unrecognized request argument supplied: reasoning_effort"));
        assert!(refusal_names_thinking("anthropic chat failed for m: HTTP 400 Bad Request: thinking.type: Input should be 'enabled'"));
        assert!(!refusal_names_thinking("anthropic chat failed for m: HTTP 500 Internal Server Error: thinking failed"));
        assert!(!refusal_names_thinking("openai-compatible chat failed for m: HTTP 401 Unauthorized: bad key"));
        assert!(!refusal_names_thinking("connection refused while thinking"));
    }
}
