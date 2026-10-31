//! What a caller asks of one chat call besides its messages, and how a reply
//! says it ended (llm-call-options-2026-11-01.md, step B2b of
//! ai-router-2026-11-01.md).
//!
//! The chat's own loop asks for none of it: [`CallOptions::default`] sends
//! exactly what a row's settings send. A caller that stands for someone else's
//! request (the router's OpenAI- and Anthropic-compatible chat APIs) sets the
//! fields the request carried, and `LlmClient::with_options` puts them on the
//! call.
//!
//! The three families name the same thing differently. This file is the one
//! table of those names: `apply_openai`, `apply_ollama` and `apply_anthropic`
//! write a field into the body in the family's own place, and
//! [`FinishReason`] reads and writes the families' words for how a reply
//! ended. Which fields a family takes at all is `LlmProvider::check_call` (in
//! `llm.rs`, the one file that tells the families apart).
//!
//! | field | OpenAI-compatible | Ollama | Anthropic |
//! | --- | --- | --- | --- |
//! | `max_tokens` | `max_tokens` | `options.num_predict` | `max_tokens` |
//! | `temperature` | `temperature` | `options.temperature` | left out (see below) |
//! | `top_p` | `top_p` | `options.top_p` | left out (see below) |
//! | `stop` | `stop` | `options.stop` | `stop_sequences` |
//! | `response_format` | `response_format` | `format` | `output_config.format` (a schema only) |
//! | `tool_choice` | `tool_choice` | none (`auto` only) | `tool_choice` |
//!
//! Anthropic's current models refuse the sampling fields with a 400
//! (chat-features-2026-10-22.md T, decision 9), so a call to an Anthropic row
//! leaves them out and says so (`CallCheck::ignored`).

use serde_json::{json, Map, Value};

/// Which of the called model's tools it may or must call. "No tool" is the
/// caller's to say by sending none.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum ToolChoice {
    /// The model decides (every family's default).
    #[default]
    Auto,
    /// It must call some tool.
    Required,
    /// It must call this one.
    Tool(String),
}

/// What shape the answer must take.
#[derive(Debug, Clone, PartialEq)]
pub enum ResponseFormat {
    /// Any JSON object.
    JsonObject,
    /// JSON that fits `schema`. `name` and `strict` are OpenAI's.
    JsonSchema { name: Option<String>, schema: Value, strict: Option<bool> },
}

/// A field of [`CallOptions`], named for the check of which a family takes
/// and for the codes a caller is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallField {
    MaxTokens,
    Temperature,
    TopP,
    Stop,
    ResponseFormat,
    ToolChoice,
}

impl CallField {
    /// The name a caller knows it by (OpenAI's name, which Anthropic's
    /// differs from only for `stop`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MaxTokens => "max_tokens",
            Self::Temperature => "temperature",
            Self::TopP => "top_p",
            Self::Stop => "stop",
            Self::ResponseFormat => "response_format",
            Self::ToolChoice => "tool_choice",
        }
    }

    /// The code of an API error for a field the row cannot take.
    pub fn unsupported_code(self) -> &'static str {
        match self {
            Self::MaxTokens => "max_tokens_not_supported",
            Self::Temperature => "temperature_not_supported",
            Self::TopP => "top_p_not_supported",
            Self::Stop => "stop_not_supported",
            Self::ResponseFormat => "response_format_not_supported",
            Self::ToolChoice => "tool_choice_not_supported",
        }
    }
}

/// What one call asks beyond its messages. Every field left empty is left
/// out of the request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CallOptions {
    /// The most tokens the reply may have. An Anthropic row sends its own
    /// default (`anthropic_compat::DEFAULT_MAX_TOKENS`) when it is `None`,
    /// since that API requires one.
    pub max_tokens: Option<u64>,
    /// Takes the place of the row's own temperature.
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    /// The reply ends before any of these.
    pub stop: Vec<String>,
    pub response_format: Option<ResponseFormat>,
    pub tool_choice: ToolChoice,
}

impl CallOptions {
    /// The fields this call sets.
    pub fn fields_set(&self) -> Vec<CallField> {
        let mut fields = Vec::new();
        let mut note = |set: bool, field: CallField| {
            if set {
                fields.push(field);
            }
        };
        note(self.max_tokens.is_some(), CallField::MaxTokens);
        note(self.temperature.is_some(), CallField::Temperature);
        note(self.top_p.is_some(), CallField::TopP);
        note(!self.stop.is_empty(), CallField::Stop);
        note(self.response_format.is_some(), CallField::ResponseFormat);
        note(self.tool_choice != ToolChoice::Auto, CallField::ToolChoice);
        fields
    }
}

/// What a family does with the fields a call sets (`LlmProvider::check_call`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallCheck {
    /// Fields the family cannot take in the form asked for: the call is
    /// refused rather than answered differently.
    pub unsupported: Vec<CallField>,
    /// Fields the family leaves out because its models refuse them: the call
    /// goes on without them, and the caller is told.
    pub ignored: Vec<CallField>,
}

// ---------------------------------------------------------------- the table

fn response_format_openai(format: &ResponseFormat) -> Value {
    match format {
        ResponseFormat::JsonObject => json!({ "type": "json_object" }),
        ResponseFormat::JsonSchema { name, schema, strict } => {
            let mut inner = json!({ "name": name.as_deref().unwrap_or("response"), "schema": schema });
            if let Some(strict) = strict {
                inner["strict"] = json!(strict);
            }
            json!({ "type": "json_schema", "json_schema": inner })
        }
    }
}

/// The fields of an OpenAI-compatible `/chat/completions` body. `has_tools`:
/// the server refuses a `tool_choice` with no tools.
pub fn apply_openai(options: &CallOptions, body: &mut Value, has_tools: bool) {
    if let Some(max_tokens) = options.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if let Some(temperature) = options.temperature {
        body["temperature"] = json!(temperature);
    }
    if let Some(top_p) = options.top_p {
        body["top_p"] = json!(top_p);
    }
    if !options.stop.is_empty() {
        body["stop"] = json!(options.stop);
    }
    if let Some(format) = &options.response_format {
        body["response_format"] = response_format_openai(format);
    }
    if has_tools {
        match &options.tool_choice {
            ToolChoice::Auto => {}
            ToolChoice::Required => body["tool_choice"] = json!("required"),
            ToolChoice::Tool(name) => body["tool_choice"] = json!({ "type": "function", "function": { "name": name } }),
        }
    }
}

/// The fields of an Ollama `/api/chat` body: `options` (already holding the
/// window and the row's temperature) and `format`.
pub fn apply_ollama(options: &CallOptions, body: &mut Value) {
    if !body["options"].is_object() {
        body["options"] = Value::Object(Map::new());
    }
    if let Some(max_tokens) = options.max_tokens {
        body["options"]["num_predict"] = json!(max_tokens);
    }
    if let Some(temperature) = options.temperature {
        body["options"]["temperature"] = json!(temperature);
    }
    if let Some(top_p) = options.top_p {
        body["options"]["top_p"] = json!(top_p);
    }
    if !options.stop.is_empty() {
        body["options"]["stop"] = json!(options.stop);
    }
    match &options.response_format {
        None => {}
        Some(ResponseFormat::JsonObject) => body["format"] = json!("json"),
        Some(ResponseFormat::JsonSchema { schema, .. }) => body["format"] = schema.clone(),
    }
}

/// The fields of an Anthropic `/v1/messages` body, after the thinking was
/// applied (`output_config` may already hold the effort).
pub fn apply_anthropic(options: &CallOptions, body: &mut Value, has_tools: bool) {
    if let Some(max_tokens) = options.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if !options.stop.is_empty() {
        body["stop_sequences"] = json!(options.stop);
    }
    if let Some(ResponseFormat::JsonSchema { schema, .. }) = &options.response_format {
        if !body["output_config"].is_object() {
            body["output_config"] = Value::Object(Map::new());
        }
        body["output_config"]["format"] = json!({ "type": "json_schema", "schema": schema });
    }
    if has_tools {
        match &options.tool_choice {
            ToolChoice::Auto => {}
            ToolChoice::Required => body["tool_choice"] = json!({ "type": "any" }),
            ToolChoice::Tool(name) => body["tool_choice"] = json!({ "type": "tool", "name": name }),
        }
    }
}

// ------------------------------------------------------------ how it ended

/// Why a reply ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishReason {
    /// The model finished.
    Stop,
    /// A stop sequence of the call was reached.
    StopSequence,
    /// The model called tools.
    ToolCalls,
    /// The reply was cut at the most tokens it may have (or the window).
    Length,
    /// The model declined, or its server's filter did.
    Refusal,
}

impl FinishReason {
    /// A server's word for it: OpenAI's (and Ollama's `done_reason`, which
    /// shares `stop` and `length`) or Anthropic's `stop_reason`. The two
    /// sets share no word with a different meaning. `None` for one that
    /// says nothing of how the reply ended (`pause_turn`, `load`).
    pub fn from_wire(word: &str) -> Option<Self> {
        match word.trim() {
            "stop" | "end_turn" => Some(Self::Stop),
            "stop_sequence" => Some(Self::StopSequence),
            "tool_calls" | "function_call" | "tool_use" => Some(Self::ToolCalls),
            "length" | "max_tokens" | "model_context_window_exceeded" => Some(Self::Length),
            "content_filter" | "refusal" => Some(Self::Refusal),
            _ => None,
        }
    }

    /// The word of an OpenAI `finish_reason`.
    pub fn openai_name(self) -> &'static str {
        match self {
            Self::Stop | Self::StopSequence => "stop",
            Self::ToolCalls => "tool_calls",
            Self::Length => "length",
            Self::Refusal => "content_filter",
        }
    }

    /// The word of an Anthropic `stop_reason`.
    pub fn anthropic_name(self) -> &'static str {
        match self {
            Self::Stop => "end_turn",
            Self::StopSequence => "stop_sequence",
            Self::ToolCalls => "tool_use",
            Self::Length => "max_tokens",
            Self::Refusal => "refusal",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_field_goes_to_its_place_in_each_family() {
        let options = CallOptions {
            max_tokens: Some(64),
            temperature: Some(0.2),
            top_p: Some(0.9),
            stop: vec!["END".into()],
            response_format: Some(ResponseFormat::JsonSchema { name: Some("shape".into()), schema: json!({"type": "object"}), strict: Some(true) }),
            tool_choice: ToolChoice::Tool("look".into()),
        };
        let mut openai = json!({});
        apply_openai(&options, &mut openai, true);
        assert_eq!(
            openai,
            json!({
                "max_tokens": 64, "temperature": 0.2, "top_p": 0.9, "stop": ["END"],
                "response_format": {"type": "json_schema", "json_schema": {"name": "shape", "schema": {"type": "object"}, "strict": true}},
                "tool_choice": {"type": "function", "function": {"name": "look"}},
            })
        );
        let mut ollama = json!({"options": {"num_ctx": 8192, "temperature": 0.7}});
        apply_ollama(&options, &mut ollama);
        assert_eq!(
            ollama,
            json!({"options": {"num_ctx": 8192, "temperature": 0.2, "num_predict": 64, "top_p": 0.9, "stop": ["END"]}, "format": {"type": "object"}})
        );
        let mut anthropic = json!({"max_tokens": 16384, "output_config": {"effort": "high"}});
        apply_anthropic(&options, &mut anthropic, true);
        assert_eq!(
            anthropic,
            json!({
                "max_tokens": 64, "stop_sequences": ["END"],
                "output_config": {"effort": "high", "format": {"type": "json_schema", "schema": {"type": "object"}}},
                "tool_choice": {"type": "tool", "name": "look"},
            })
        );
    }

    #[test]
    fn no_options_change_a_body() {
        let body = json!({"model": "m", "options": {"num_ctx": 1}, "max_tokens": 16384});
        let mut changed = body.clone();
        apply_openai(&CallOptions::default(), &mut changed, true);
        apply_anthropic(&CallOptions::default(), &mut changed, true);
        apply_ollama(&CallOptions::default(), &mut changed);
        assert_eq!(changed, body);
        assert!(CallOptions::default().fields_set().is_empty());
    }

    #[test]
    fn a_forced_tool_needs_tools_to_choose_from() {
        let options = CallOptions { tool_choice: ToolChoice::Required, ..Default::default() };
        let (mut openai, mut anthropic) = (json!({}), json!({}));
        apply_openai(&options, &mut openai, false);
        apply_anthropic(&options, &mut anthropic, false);
        assert_eq!([&openai, &anthropic], [&json!({}), &json!({})]);
        apply_openai(&options, &mut openai, true);
        apply_anthropic(&options, &mut anthropic, true);
        assert_eq!((openai["tool_choice"].clone(), anthropic["tool_choice"].clone()), (json!("required"), json!({"type": "any"})));
    }

    #[test]
    fn the_words_of_the_families_for_how_a_reply_ended() {
        use FinishReason::*;
        for (word, reason) in [("stop", Stop), ("end_turn", Stop), ("length", Length), ("max_tokens", Length), ("tool_calls", ToolCalls), ("tool_use", ToolCalls), ("stop_sequence", StopSequence), ("content_filter", Refusal), ("refusal", Refusal)] {
            assert_eq!(FinishReason::from_wire(word), Some(reason), "{word}");
        }
        assert_eq!(FinishReason::from_wire("pause_turn"), None);
        assert_eq!((Length.openai_name(), Length.anthropic_name()), ("length", "max_tokens"));
        assert_eq!((StopSequence.openai_name(), StopSequence.anthropic_name()), ("stop", "stop_sequence"));
        // What one family says reads back as the same reason from the other's name.
        for reason in [Stop, StopSequence, ToolCalls, Length, Refusal] {
            assert_eq!(FinishReason::from_wire(reason.anthropic_name()), Some(reason));
        }
    }
}
