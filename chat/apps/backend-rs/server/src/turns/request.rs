//! A turn request as the chat server reads it (`POST /v1/turns`, and the body a
//! decision carries to continue a turn): the same fields as AI-Router's turn API.
//!
//! The body is held to its fields: one the server does not know is refused,
//! so a caller that misspells `approval_mode` is told rather than run in the
//! default mode.

use crate::api::ApiError;
use ai_contract::lease::LeaseClass;
use ai_contract::thinking::ThinkingLevel;
use ai_harness::{AppRules, HostToolSpec};
use ai_router_core::language::Language;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::Value;

/// The most messages a caller sends back, and the most files a turn is given.
pub const MAX_MESSAGES: usize = 4_000;
pub const MAX_FILES: usize = 32;
/// The most the user's text may be.
pub const MAX_TEXT_BYTES: usize = 1 << 20;
/// The most tools a caller defines, and the most `always_allow` keys.
pub const MAX_HOST_TOOLS: usize = 128;
pub const MAX_ALWAYS_ALLOW: usize = 256;

/// What the user sent: their words, and the chat's files kept for the token
/// that they refer to (C4).
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields))]
#[serde(deny_unknown_fields)]
pub struct Input {
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<String>"))]
    pub text: String,
    /// Ids of the chat's files kept for the token (`/v1/files`, C4).
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<String>>"))]
    pub files: Vec<String>,
}

/// How the user answered a card (the body of a decision).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields))]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub operation_id: String,
    /// `approved`, `rejected`, `answered` or `skipped`.
    #[cfg_attr(test, ts(type = "'approved' | 'rejected' | 'answered' | 'skipped'"))]
    pub outcome: String,
    /// A question's answers, one for each of its questions.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<ai_harness::QuestionAnswer>>"))]
    pub answers: Vec<ai_harness::QuestionAnswer>,
}

/// The body of `POST /v1/turns`, and of `POST /v1/turns/{id}/decisions` (with
/// `decision`).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields))]
#[serde(deny_unknown_fields)]
pub struct TurnBody {
    /// The model to call: a row's id or a bundle's name of AI-Router's.
    #[serde(default)]
    pub model: String,
    /// What the turns before this one added (`transcript_append`), in order,
    /// as the caller kept them. Sent back as they came.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, type = "Array<unknown>"))]
    pub messages: Vec<Value>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Input>"))]
    pub input: Input,
    /// The caller's tools.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<HostToolSpec>>"))]
    pub tools: Vec<HostToolSpec>,
    /// Which built-in tools this turn may use, within what the token allows:
    /// providers (`builtin:web`, `mcp:<server>`) and tool names. Not given: all
    /// the token allows. An empty list: none.
    #[serde(default)]
    pub builtin: Option<Vec<String>>,
    /// `ask` (the default) or `full`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, type = "'ask' | 'full'"))]
    pub approval_mode: Option<String>,
    /// The approval keys the user answered "always allow" for.
    #[serde(default)]
    #[cfg_attr(test, ts(optional, as = "Option<Vec<String>>"))]
    pub always_allow: Vec<String>,
    /// The app's instructions to the model: they stand where the user's own
    /// instructions do, below the rules.
    #[serde(default)]
    pub instructions: Option<String>,
    /// The app's rules (who the assistant is, how its tools are used): among
    /// the turn's own rules, above `instructions`.
    #[serde(default)]
    pub app_prompt: Option<AppRules>,
    /// Who the turn is for, in the caller's words: the cards and the turn's
    /// fairness are kept apart for each.
    #[serde(default)]
    pub end_user: Option<String>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional, type = "'ja' | 'en'"))]
    pub language: Option<Language>,
    /// The class: `interactive` or `user_job` (`batch` is refused).
    #[serde(default)]
    #[cfg_attr(test, ts(optional, type = "'interactive' | 'user_job'"))]
    pub priority: Option<String>,
    #[serde(default)]
    pub thinking: Option<bool>,
    #[serde(default)]
    pub thinking_level: Option<ThinkingLevel>,
    /// How the user answered the card that stopped the turn before (only in a
    /// decision).
    #[serde(default)]
    pub decision: Option<Decision>,
}

fn invalid(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, code)
}

/// A class as a request names it.
pub fn parse_class(text: &str) -> Option<LeaseClass> {
    match text.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "interactive" => Some(LeaseClass::Interactive),
        "user_job" => Some(LeaseClass::UserJob),
        "batch" => Some(LeaseClass::Batch),
        _ => None,
    }
}

/// The roles of the messages a caller sends back.
const ROLES: [&str; 4] = ["user", "assistant", "tool", "system"];

/// The keys of a message the loop reads: the rest is dropped, so a caller does
/// not make a message the server never wrote say what it likes in a field the
/// model's server reads.
const MESSAGE_KEYS: [&str; 5] = ["role", "content", "tool_calls", "tool_call_id", llm_wire::llm::WIRE_BLOCKS];

impl TurnBody {
    pub fn parse(bytes: &[u8]) -> Result<Self, ApiError> {
        let mut body: TurnBody = serde_json::from_slice(bytes).map_err(|error| {
            // Where it did not read and what kind of fault, never serde's sentence:
            // it quotes the value it met, which may be what a user wrote.
            tracing::debug!(category = ?error.classify(), line = error.line(), column = error.column(), "a turn request that does not read");
            invalid("invalid_turn")
        })?;
        body.check()?;
        // The name in the one form every place keeps it in (`tokens::end_user_name`).
        if let Some(named) = body.end_user.take() {
            body.end_user = Some(crate::tokens::end_user_name(&named).ok_or_else(|| invalid("invalid_end_user"))?);
        }
        Ok(body)
    }

    fn check(&self) -> Result<(), ApiError> {
        if self.model.trim().is_empty() {
            return Err(invalid("model_missing"));
        }
        if self.messages.len() > MAX_MESSAGES {
            return Err(invalid("too_many_messages"));
        }
        if self.input.files.len() > MAX_FILES {
            return Err(invalid("too_many_files"));
        }
        if self.input.text.len() > MAX_TEXT_BYTES {
            return Err(invalid("input_too_long"));
        }
        if self.tools.len() > MAX_HOST_TOOLS || self.always_allow.len() > MAX_ALWAYS_ALLOW {
            return Err(invalid("too_many_tools"));
        }
        if self.app_prompt.as_ref().is_some_and(|rules| !rules.within_limits()) {
            return Err(invalid("invalid_app_prompt"));
        }
        if let Some(mode) = &self.approval_mode {
            if !matches!(mode.trim().to_ascii_lowercase().as_str(), "ask" | "full") {
                return Err(invalid("invalid_approval_mode"));
            }
        }
        if let Some(priority) = &self.priority {
            if parse_class(priority).is_none() {
                return Err(invalid("invalid_priority"));
            }
        }
        for message in &self.messages {
            let role = message.get("role").and_then(Value::as_str).unwrap_or_default();
            if !ROLES.contains(&role) {
                return Err(invalid("invalid_message"));
            }
        }
        Ok(())
    }

    /// The messages kept to what the loop reads (`MESSAGE_KEYS`).
    pub fn earlier(&self) -> Vec<Value> {
        self.messages
            .iter()
            .filter_map(Value::as_object)
            .map(|message| Value::Object(message.iter().filter(|(key, _)| MESSAGE_KEYS.contains(&key.as_str())).map(|(key, value)| (key.clone(), value.clone())).collect()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What a message carries beyond what the loop reads is dropped, so a
    /// caller cannot put a field of its own before the model's server.
    #[test]
    fn a_message_is_kept_to_what_the_loop_reads() {
        let body = TurnBody::parse(json!({"model": "m", "messages": [{"role": "assistant", "content": "x", "tool_calls": [], "name": "forged", "wire_blocks": [1]}]}).to_string().as_bytes()).ok().unwrap();
        let earlier = body.earlier();
        let keys: Vec<&String> = earlier[0].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["content", "role", "tool_calls", "wire_blocks"]);
    }

    #[test]
    fn the_classes_are_spelled_as_they_are_asked_for() {
        assert_eq!(parse_class(" User-Job "), Some(LeaseClass::UserJob));
        assert_eq!(parse_class("interactive"), Some(LeaseClass::Interactive));
        assert_eq!(parse_class("urgent"), None);
        let refused = |body: Value| TurnBody::parse(body.to_string().as_bytes()).err().map(|error| error.code());
        assert_eq!(refused(json!({"model": "m", "end_user": "  "})), Some("invalid_end_user"));
        assert_eq!(refused(json!({"model": "m", "input": {"files": vec!["f"; MAX_FILES + 1]}})), Some("too_many_files"));
        assert_eq!(TurnBody::parse(json!({"model": "m", "end_user": " team/alice "}).to_string().as_bytes()).ok().unwrap().end_user.as_deref(), Some("team/alice"));
    }
}
