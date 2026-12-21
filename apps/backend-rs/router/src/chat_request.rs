//! A chat request as the router holds it, whichever API family it came in by:
//! the shape `llm_wire::llm::LlmClient` takes (Ollama-shaped messages, tools in
//! OpenAI's `function` form), and what the router decides by (the model, the
//! class asked for, the thinking asked for). `openai_wire` and
//! `anthropic_wire` read a family's request into it and write the reply back
//! out (ai-router-2026-11-01.md section 6).

use crate::api::ApiError;
use ai_router_client::extensions;
use axum::http::StatusCode;
use ai_router_core::arbiter::gpu::LeaseClass;
use llm_wire::llm_call::{CallOptions, ResponseFormat, ToolChoice};
use ai_router_core::thinking::{ThinkingAsk, ThinkingLevel};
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
    /// What the request asked beyond its messages (`max_tokens`, `stop`,
    /// `response_format`, `tool_choice` ...), for the row's call
    /// (llm-call-options-2026-11-01.md).
    pub options: CallOptions,
    /// The end user the body names (OpenAI's `user`, Anthropic's
    /// `metadata.user_id`); the header `X-AI-End-User` is the handler's.
    pub end_user: Option<String>,
    /// Anthropic: the server tool `web_search` the request declared (the
    /// router runs its searches, `web_search`). Its place in `tools` holds the
    /// tool the model is shown (`web_search::function_tool`).
    pub web_search: Option<crate::web_search::Declared>,
    /// Anthropic: what the messages hold of the server tool's calls and results.
    pub searches: crate::web_search::History,
    /// Anthropic: what of `messages` and `thinking_blocks` only a row sent the
    /// system messages in their place reads ([`Self::settle_system`]).
    pub in_place_only: InPlaceOnly,
    /// Anthropic: the caller's tools marked `eager_input_streaming`. A streamed
    /// reply tells how far each call of them is written (`ai_router_tool_draft`,
    /// tool-draft-events-2026-12-21.md).
    pub drafted: Vec<String>,
}

/// What of a request only a row that is sent the system messages in their
/// place reads (`llm_wire::anthropic_compat::SystemMessages::InPlace`), by the
/// place of a message in `ChatRequest::messages`, in order. A row that has
/// them joined to its `system`, or is of another family, is sent the request
/// without them (`anthropic_wire::Notes`).
#[derive(Debug, Clone, Default)]
pub struct InPlaceOnly {
    /// The turn-scoped system messages a user message has cleared: in its
    /// place one stays, with its `clear_at`, and the API says it no more;
    /// otherwise it is left out.
    pub cleared: Vec<usize>,
    /// The thoughts (by their message's place) made under system messages
    /// that the joined `system` no longer is (one said after the thought, or
    /// one said then that is cleared now): in their place, the conversation
    /// before them is what it was.
    pub thoughts: Vec<usize>,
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
            options: CallOptions::default(),
            end_user: None,
            web_search: None,
            searches: Default::default(),
            in_place_only: InPlaceOnly::default(),
            drafted: Vec::new(),
        }
    }

    /// The request as the row chosen is sent it: `in_place`, a row that takes
    /// the system messages in their place (`LlmRow::takes_system_messages`),
    /// is sent all of them and every thought; any other is sent the ones said
    /// (without `clear_at`) and the thoughts still good under its joined
    /// `system` (ai-router-web-search-w8-2026-11-08.md). Once, before the
    /// thoughts go to the row (`completion::attach_thinking`): the places
    /// after a message left out move down.
    pub fn settle_system(&mut self, in_place: bool) {
        let InPlaceOnly { cleared, thoughts } = std::mem::take(&mut self.in_place_only);
        if in_place {
            return;
        }
        self.thinking_blocks.retain(|(at, _)| thoughts.binary_search(at).is_err());
        if !cleared.is_empty() {
            let mut at = 0;
            self.messages.retain(|_| {
                let kept = cleared.binary_search(&at).is_err();
                at += 1;
                kept
            });
            for (at, _) in &mut self.thinking_blocks {
                let before = cleared.partition_point(|left_out| *left_out < *at);
                *at -= before;
            }
        }
        for message in &mut self.messages {
            if message.get("role").and_then(Value::as_str) == Some("system") {
                if let Some(object) = message.as_object_mut() {
                    object.remove("clear_at");
                }
            }
        }
    }
}

/// A body's field that names the end user (OpenAI's `user`, Anthropic's
/// `metadata.user_id`): a name in the form `tokens::end_user_name` keeps, else
/// none. A value that is no such name (empty, too long, not a string) is
/// passed over, as these fields always were: a client that fills them its own
/// way is served as before. The header `X-AI-End-User` is the strict one.
pub fn read_end_user(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).and_then(crate::tokens::end_user_name)
}

/// A request the router cannot take, with the code a caller decides by.
pub fn invalid(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, code)
}

/// A field of a body that is there and not `null` (a client may send the
/// fields it did not set as `null`).
pub fn given<'a>(body: &'a Value, key: &str) -> Option<&'a Value> {
    body.get(key).filter(|value| !value.is_null())
}

/// `max_tokens`: a whole number above zero.
pub fn read_max_tokens(value: &Value) -> Result<u64, ApiError> {
    value.as_u64().filter(|tokens| *tokens > 0).ok_or_else(|| invalid("invalid_max_tokens"))
}

/// A sampling number between 0 and `most`.
pub fn read_sampling(value: &Value, most: f64, code: &'static str) -> Result<f64, ApiError> {
    value.as_f64().filter(|number| number.is_finite() && (0.0..=most).contains(number)).ok_or_else(|| invalid(code))
}

/// A stop text or a list of them (up to 16, none empty).
pub fn read_stop(value: &Value) -> Result<Vec<String>, ApiError> {
    let texts: Vec<&Value> = match value {
        Value::Array(list) => list.iter().collect(),
        single => vec![single],
    };
    let stops: Option<Vec<String>> = texts.iter().map(|text| text.as_str().filter(|text| !text.is_empty()).map(str::to_string)).collect();
    stops.filter(|stops| stops.len() <= 16).ok_or_else(|| invalid("invalid_stop"))
}

/// A JSON schema the answer must fit: an object.
pub fn schema_format(name: Option<&Value>, schema: Option<&Value>, strict: Option<&Value>) -> Result<ResponseFormat, ApiError> {
    let schema = schema.filter(|schema| schema.is_object()).ok_or_else(|| invalid("unsupported_response_format"))?;
    Ok(ResponseFormat::JsonSchema {
        name: name.and_then(Value::as_str).map(str::to_string),
        schema: schema.clone(),
        strict: strict.and_then(Value::as_bool),
    })
}

/// A forced tool choice needs tools, and the tool it names among them.
pub fn check_tool_choice(request: &ChatRequest) -> Result<(), ApiError> {
    match &request.options.tool_choice {
        ToolChoice::Auto => Ok(()),
        ToolChoice::Required if request.tools.is_empty() => Err(invalid("tool_choice_needs_tools")),
        ToolChoice::Required => Ok(()),
        ToolChoice::Tool(name) => {
            if request.tools.is_empty() {
                return Err(invalid("tool_choice_needs_tools"));
            }
            let defined = request.tools.iter().any(|tool| tool.get("function").and_then(|function| function.get("name")).and_then(Value::as_str) == Some(name));
            if defined {
                Ok(())
            } else {
                Err(invalid("unknown_tool_choice"))
            }
        }
    }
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
pub fn usage_of(reply: &llm_wire::llm::AssistantReply) -> (u64, u64) {
    reply.usage.map_or((0, 0), |usage| (usage.prompt_tokens, usage.completion_tokens))
}

/// What a request that asked for the wait (`X-AI-Wait-Events: 1`) is told
/// while it waits (chat-product-split-2026-11-07.md R3, router-holds-no-files-2026-11-20.md W1):
/// the data of the event `ai_router_wait`, the same in both families. `stage` is what it waits
/// for: `slot` of its row, `queue` of the GPU group, `loading` of the model. `ahead` is how many calls
/// go before it (0: it is next; none for `loading`); `done` says the wait of that stage is over.
pub fn wait_data(stage: extensions::WaitStage, ahead: Option<usize>, done: bool) -> Value {
    let mut data = serde_json::json!({"type": extensions::WAIT_EVENT, "stage": stage.as_str(), "done": done});
    if let Some(ahead) = ahead {
        data["ahead"] = serde_json::json!(ahead);
    }
    data
}

/// What a streamed reply is written as: the pieces of a family's event
/// stream, each ready to send. Nothing is sent before the first piece
/// arrives, so a request that fails at once is an HTTP error and not an
/// event. A wait the caller asked to hear of is such a piece
/// ([`StreamWriter::wait`]): what fails after it is an event.
pub trait StreamWriter: Send {
    /// The request still waits for a slot of its row, `ahead` calls before it,
    /// or (`done`) no longer: [`wait_data`] in a form the family's clients pass
    /// over.
    fn wait(&mut self, stage: extensions::WaitStage, ahead: Option<usize>, done: bool) -> Vec<String>;
    /// What the step read, when the row says it before the reply.
    fn prompt_read(&mut self, _tokens: u64) {}
    fn thinking(&mut self, text: &str) -> Vec<String>;
    fn content(&mut self, text: &str) -> Vec<String>;
    /// A step the reply goes on from, the router having run its calls of the
    /// server tool (`web_search`, the Anthropic family's alone): close what is
    /// open and give the step's calls.
    fn step(&mut self, _reply: &llm_wire::llm::AssistantReply) -> Vec<String> {
        Vec::new()
    }
    /// A block the router made, sent whole (a search's results).
    fn block(&mut self, _block: &Value) -> Vec<String> {
        Vec::new()
    }
    /// How far a call the request asked to see drafted is written: an event of
    /// the family that has one (Anthropic's), nothing in the other.
    fn draft(&mut self, _draft: &extensions::Draft) -> Vec<String> {
        Vec::new()
    }
    /// The reply is whole: close what is open and say how it ended.
    fn finish(&mut self, reply: &llm_wire::llm::AssistantReply) -> Vec<String>;
    /// The reply broke off: say so with `code`.
    fn fail(&mut self, code: &str) -> Vec<String>;
}
