//! OpenAI-compatible chat completions: the wire layer of the `openai` LLM
//! rows (openai-compatible-chat-provider-2026-09-19.md).
//!
//! One copy, on purpose: this module is the only place that knows the
//! OpenAI wire format, as `ollama` is for Ollama's native one. The pure parts (message
//! conversion, SSE parsing, error text) are tested against captured payloads
//! from OpenAI, llama-server and Gemini's compatibility layer.
//!
//! Callers keep building messages in the Ollama shape the agent loop has
//! always used (`images: [b64]` on a message, tool-call `arguments` as an
//! object); [`convert_messages`] turns that into OpenAI content parts and
//! string arguments at send time, so the loop itself stays provider-neutral.

use ai_contract::thinking::{ThinkingMode, ThinkingWire};
use reqwest::StatusCode;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::time::Duration;

/// Where a request goes: the SDK `base_url` convention (version segment
/// included, no trailing slash) plus the bearer key for that row. Its `Debug`
/// leaves the key out, as [`crate::llm::LlmRow`]'s does.
#[derive(Clone, PartialEq)]
pub struct Endpoint {
    pub base_url: String,
    pub api_key: Option<String>,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint").field("base_url", &self.base_url).field("api_key", &crate::llm::redacted(&self.api_key)).finish()
    }
}

impl Endpoint {
    pub fn is_configured(&self) -> bool {
        !self.base_url.is_empty()
    }

    /// `{base_url}/{path}` for the OpenAI routes (`chat/completions`, `models`).
    pub fn url(&self, path: &str) -> String {
        crate::http::join_url(&self.base_url, path)
    }

    /// llama-server serves `/health` and `/props` at the server root, next to
    /// `/v1`, so those probes strip the version segment. Anything that is not
    /// a plain `/v1` suffix (Gemini's `/v1beta/openai`) is left alone and the
    /// probe simply 404s, which callers treat as "not llama-server".
    pub fn server_root(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        base.strip_suffix("/v1").unwrap_or(base).to_string()
    }
}

/// `GET`/`POST` builder with the bearer key attached when the row has one.
pub fn request(
    client: &reqwest::Client,
    method: reqwest::Method,
    endpoint: &Endpoint,
    path: &str,
) -> reqwest::RequestBuilder {
    crate::http::with_api_key(client.request(method, endpoint.url(path)), endpoint.api_key.as_deref())
}

// ------------------------------------------------- llama-server, router mode

/// How many times the router's `GET /models` is read to see the model go, and
/// how long to wait between them (Ollama's `unload_and_wait` does the same).
pub const ROUTER_UNLOAD_CHECKS: u32 = 30;
pub const ROUTER_UNLOAD_PAUSE: Duration = Duration::from_millis(1000);

/// What asking a router-mode llama-server to let go of a model came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouterUnload {
    /// The router lists the model as not loaded (it went, or was never in).
    Gone,
    /// The server answered `GET /models` without the router's `status`: it is
    /// a single-model server, which has no unload; nothing was sent to it.
    NotARouter,
    /// `GET /models` did not answer (the server is down, or has no such route).
    Unlisted,
    /// The router refused the unload with this status, which asking again does
    /// not change (a wrong key, an unknown route).
    Refused(StatusCode),
    /// The model was still listed as loaded after every check.
    StillLoaded,
}

/// Whether a router-mode llama-server's `GET /models` holds `model` in memory:
/// `Some(true)` for `loaded` and `loading`, `Some(false)` for any other
/// `status.value` (`unloaded`, `sleeping`, ...) and for a model it does not
/// list. `None` when the entry has no `status.value` at all: that is a
/// single-model server's list, and the router's commands are not for it.
pub fn router_model_held(models: &Value, model: &str) -> Option<bool> {
    let entry = models.get("data").and_then(Value::as_array)?.iter().find(|entry| entry.get("id").and_then(Value::as_str) == Some(model));
    let Some(entry) = entry else { return Some(false) };
    let status = entry.get("status")?.get("value")?.as_str()?;
    Some(matches!(status, "loaded" | "loading"))
}

/// Unload `model` from the llama-server in router mode at `endpoint` and wait
/// until `GET /models` no longer lists it as loaded: the model is looked up
/// first (nothing is sent for one that is not loaded, nor to a server that is
/// not a router), `POST /models/unload` is sent once, and the list is read
/// again up to `checks` times, `pause` apart. The commands are at the server
/// root, next to `/v1` ([`Endpoint::server_root`]), and carry the row's key,
/// to the row's URL only. It never loads (the next call's autoload does).
pub async fn unload_router_model(client: &reqwest::Client, endpoint: &Endpoint, model: &str, checks: u32, pause: Duration) -> RouterUnload {
    use crate::http::{read_error_body, read_json_capped, AI_STATUS_MAX_BYTES};
    let root = Endpoint { base_url: endpoint.server_root(), api_key: endpoint.api_key.clone() };
    let mut asked = false;
    for check in 0..checks {
        if check > 0 {
            tokio::time::sleep(pause).await;
        }
        let listed = match request(client, reqwest::Method::GET, &root, "models").timeout(Duration::from_secs(10)).send().await {
            Ok(response) if response.status().is_success() => read_json_capped(response, AI_STATUS_MAX_BYTES).await.ok(),
            _ => None,
        };
        let Some(listed) = listed else { return RouterUnload::Unlisted };
        match router_model_held(&listed, model) {
            None => return RouterUnload::NotARouter,
            Some(false) => return RouterUnload::Gone,
            Some(true) => {}
        }
        if asked {
            continue;
        }
        let sent = request(client, reqwest::Method::POST, &root, "models/unload").timeout(Duration::from_secs(60)).json(&json!({ "model": model })).send().await;
        match sent {
            Ok(response) if response.status().is_success() => asked = true,
            Ok(response) => {
                let status = response.status();
                let detail = error_message(&read_error_body(response).await);
                tracing::debug!(base_url = root.base_url.as_str(), model, %status, detail, "the router's unload was refused");
                // A request that is wrong stays wrong; a busy or failing server may not.
                if status.is_client_error() && !matches!(status.as_u16(), 408 | 409 | 429) {
                    return RouterUnload::Refused(status);
                }
            }
            Err(error) => tracing::debug!(base_url = root.base_url.as_str(), model, %error, "the router's unload was not sent"),
        }
    }
    RouterUnload::StillLoaded
}

// ---------------------------------------------------------------- messages

/// Request body for `POST /chat/completions`. `messages` are in the Ollama
/// shape the callers build; they are converted here.
pub struct ChatBody<'a> {
    pub model: &'a str,
    pub messages: &'a [Value],
    pub tools: Option<&'a [Value]>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u64>,
    pub stream: bool,
}

pub fn build_chat_body(body: &ChatBody<'_>) -> Value {
    let mut map = Map::new();
    map.insert("model".to_string(), Value::String(body.model.to_string()));
    map.insert(
        "messages".to_string(),
        Value::Array(convert_messages(body.messages)),
    );
    if let Some(tools) = body.tools.filter(|tools| !tools.is_empty()) {
        map.insert("tools".to_string(), Value::Array(tools.to_vec()));
    }
    if let Some(temperature) = body.temperature {
        map.insert("temperature".to_string(), json!(temperature));
    }
    if let Some(max_tokens) = body.max_tokens {
        map.insert("max_tokens".to_string(), json!(max_tokens));
    }
    map.insert("stream".to_string(), Value::Bool(body.stream));
    if body.stream {
        // OpenAI only reports usage on request; llama-server and the
        // Anthropic layer accept the field, Gemini ignores it.
        map.insert(
            "stream_options".to_string(),
            json!({ "include_usage": true }),
        );
    }
    Value::Object(map)
}

/// Say in `body` whether the model thinks (chat-features-2026-10-22.md T,
/// decision 7), the row's way:
///
/// - `reasoning_effort` (the depth; `none` for off, nothing for on without a
///   depth): OpenAI and the clouds that follow it. llama-server turns `none`
///   into "no thinking" and passes any other value to the chat template as a
///   variable, which only a template that reads it takes.
/// - `chat_template_kwargs.enable_thinking` (llama-server, vLLM; no depth).
/// - `chat_template_kwargs` with `reasoning_effort` in it as well
///   (`ThinkingWire::ChatTemplateEffort`).
/// - llama-server's `thinking_budget_tokens` (`ThinkingWire::ReasoningBudget`),
///   the field `server-common.cpp` reads on master (as `reasoning_budget_tokens`
///   too; `thinking_budget_tokens` is the name the Anthropic route of the same
///   server writes, so it is the one both routes read), the depth as tokens
///   (`ThinkingLevel::budget_tokens`); off is a budget of 0 with
///   `enable_thinking: false`. Without a depth the server's own budget (none)
///   is left (multi-model-rows-and-strata-2026-11-15.md section 4.2,
///   admin-models-discover-unload-2026-11-16.md).
pub fn apply_thinking(body: &mut Value, mode: ThinkingMode, wire: Option<ThinkingWire>) {
    // A body that is not an object is no request of this API, and is left as it is.
    let Some(body) = body.as_object_mut() else { return };
    match (wire, mode) {
        (_, ThinkingMode::Unsent) => {}
        (Some(ThinkingWire::ChatTemplateKwargs), mode) => {
            body.insert("chat_template_kwargs".to_string(), json!({ "enable_thinking": mode != ThinkingMode::Off }));
        }
        (Some(ThinkingWire::ChatTemplateEffort), mode) => {
            let mut kwargs = json!({ "enable_thinking": mode != ThinkingMode::Off });
            if let ThinkingMode::On(Some(level)) = mode {
                kwargs["reasoning_effort"] = json!(level.as_str());
            }
            body.insert("chat_template_kwargs".to_string(), kwargs);
        }
        (Some(ThinkingWire::ReasoningBudget), mode) => {
            body.insert("chat_template_kwargs".to_string(), json!({ "enable_thinking": mode != ThinkingMode::Off }));
            match mode {
                ThinkingMode::Off => {
                    body.insert("thinking_budget_tokens".to_string(), json!(0));
                }
                ThinkingMode::On(Some(level)) => {
                    body.insert("thinking_budget_tokens".to_string(), json!(level.budget_tokens()));
                }
                ThinkingMode::On(None) | ThinkingMode::Unsent => {}
            }
        }
        (_, ThinkingMode::Off) => {
            body.insert("reasoning_effort".to_string(), json!("none"));
        }
        (_, ThinkingMode::On(Some(level))) => {
            body.insert("reasoning_effort".to_string(), json!(level.as_str()));
        }
        (_, ThinkingMode::On(None)) => {}
    }
}

// The image part of a message is the contract's (the callers write messages too).
pub use ai_contract::image_message::{data_url, guess_image_mime, image_part};

/// Ollama-shaped messages to OpenAI-shaped ones.
///
/// - `images: [b64]` on a `user` message becomes text + `image_url` parts.
/// - `images` on a `tool` message has no OpenAI equivalent (tool content is
///   text only), so the tool message is sent as text and a `user` message
///   carrying the image parts follows it. The model sees the images right
///   after the result they belong to.
/// - `assistant.tool_calls[].function.arguments` objects become JSON strings.
/// - Ollama's `tool_name` / `name` on tool messages are dropped; OpenAI keys
///   the result on `tool_call_id` alone.
pub fn convert_messages(messages: &[Value]) -> Vec<Value> {
    let mut out = Vec::with_capacity(messages.len());
    for message in messages {
        let Some(object) = message.as_object() else {
            continue;
        };
        let role = object
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user")
            .to_string();
        let images: Vec<String> = object
            .get("images")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|data| !data.trim().is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let mut converted = Map::new();
        converted.insert("role".to_string(), Value::String(role.clone()));
        let content = object.get("content").cloned().unwrap_or(Value::Null);

        match role.as_str() {
            "tool" => {
                if let Some(id) = object.get("tool_call_id") {
                    converted.insert("tool_call_id".to_string(), id.clone());
                }
                converted.insert(
                    "content".to_string(),
                    Value::String(content_as_text(&content)),
                );
                out.push(Value::Object(converted));
                if !images.is_empty() {
                    let tool_name = object
                        .get("tool_name")
                        .or_else(|| object.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("tool");
                    let mut parts = vec![json!({
                        "type": "text",
                        "text": format!(
                            "[{} 件の画像: 直前の tool 結果 ({tool_name}) に添付されたものです / images attached to the preceding tool result]",
                            images.len()
                        ),
                    })];
                    parts.extend(images.iter().map(|data| image_part("", data)));
                    out.push(json!({ "role": "user", "content": parts }));
                }
            }
            "assistant" => {
                let tool_calls = object
                    .get("tool_calls")
                    .and_then(Value::as_array)
                    .map(|calls| {
                        calls
                            .iter()
                            .map(stringify_tool_call_arguments)
                            .collect::<Vec<Value>>()
                    })
                    .unwrap_or_default();
                let text = content_as_text(&content);
                if text.is_empty() && !tool_calls.is_empty() {
                    // `content: ""` next to tool calls trips some templates;
                    // the OpenAI SDK itself sends null here.
                    converted.insert("content".to_string(), Value::Null);
                } else {
                    converted.insert("content".to_string(), Value::String(text));
                }
                if !tool_calls.is_empty() {
                    converted.insert("tool_calls".to_string(), Value::Array(tool_calls));
                }
                out.push(Value::Object(converted));
            }
            _ => {
                // system / user / developer
                if images.is_empty() {
                    converted.insert("content".to_string(), content_or_parts(content));
                } else {
                    let mut parts = Vec::new();
                    let text = content_as_text(&content);
                    if !text.is_empty() {
                        parts.push(json!({ "type": "text", "text": text }));
                    }
                    parts.extend(images.iter().map(|data| image_part("", data)));
                    converted.insert("content".to_string(), Value::Array(parts));
                }
                out.push(Value::Object(converted));
            }
        }
    }
    out
}

/// Text of a message body that may already be a string, null, or an array of
/// OpenAI content parts (their `text` parts are joined).
fn content_as_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| {
                part.as_str().map(str::to_string).or_else(|| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
            })
            .collect::<Vec<String>>()
            .join(""),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Pass content parts through untouched; coerce everything else to a string.
fn content_or_parts(content: Value) -> Value {
    match content {
        Value::Array(_) => content,
        other => Value::String(content_as_text(&other)),
    }
}

fn stringify_tool_call_arguments(call: &Value) -> Value {
    let Some(object) = call.as_object() else {
        return call.clone();
    };
    let mut out = Map::new();
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple()));
    out.insert("id".to_string(), Value::String(id));
    out.insert("type".to_string(), Value::String("function".to_string()));
    let mut function = Map::new();
    if let Some(inner) = object.get("function").and_then(Value::as_object) {
        if let Some(name) = inner.get("name") {
            function.insert("name".to_string(), name.clone());
        }
        let arguments = match inner.get("arguments") {
            Some(Value::String(text)) => text.clone(),
            Some(other) => other.to_string(),
            None => "{}".to_string(),
        };
        function.insert("arguments".to_string(), Value::String(arguments));
    }
    out.insert("function".to_string(), Value::Object(function));
    Value::Object(out)
}

// ----------------------------------------------------------------- replies

pub use ai_contract::call::ToolCall;

#[derive(Debug, Clone, Default)]
pub struct ChatReply {
    pub content: String,
    /// Content in the pieces it streamed in (one piece for a non-stream
    /// call), so the caller can replay them as token events.
    pub content_chunks: Vec<String>,
    /// `reasoning_content` (llama-server, DeepSeek-style servers). Empty for
    /// providers that do not return thoughts.
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
    pub usage: Option<Value>,
    /// llama-server's `timings` (`predicted_per_second` etc.).
    pub timings: Option<Value>,
    /// How many chunks the reply came in. The chunks themselves are not kept:
    /// nothing read them, and a server that sent many small ones made them
    /// the largest part of the reply in memory (SD-23).
    pub raw_chunk_count: usize,
    /// An `{"error": ...}` object seen in the stream instead of a choice.
    pub error: Option<String>,
    /// The content blocks of an Anthropic reply that thought, as they came,
    /// then with its request's mark (`anthropic_compat::bind_blocks`;
    /// `AssistantReply::wire_blocks`); `None` from every other server.
    pub wire_blocks: Option<Value>,
}

impl ChatReply {
    pub fn completion_tokens(&self) -> Option<u64> {
        self.usage
            .as_ref()
            .and_then(|usage| usage.get("completion_tokens"))
            .and_then(Value::as_u64)
    }

}

pub fn arguments_from_str(text: &str) -> Value {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return json!({});
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(Value::Object(map)) => Value::Object(map),
        Ok(other) => json!({ "value": other }),
        Err(_) => json!({ "_raw": trimmed }),
    }
}

/// A complete `tool_calls[]` entry (non-stream reply, or a stream that sent
/// the whole call in one chunk).
pub fn parse_tool_call_value(value: &Value) -> Option<ToolCall> {
    let object = value.as_object()?;
    let function = object.get("function").and_then(Value::as_object)?;
    let name = function.get("name").and_then(Value::as_str)?.trim();
    if name.is_empty() {
        return None;
    }
    let arguments = match function.get("arguments") {
        Some(Value::String(text)) => arguments_from_str(text),
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(Value::Null) | None => json!({}),
        Some(other) => json!({ "value": other }),
    };
    Some(ToolCall {
        id: object
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple())),
        name: name.to_string(),
        arguments,
    })
}

/// A non-stream `POST /chat/completions` payload.
pub fn parse_non_stream(payload: &Value) -> Result<ChatReply, String> {
    if let Some(error) = payload.get("error") {
        return Err(error_message_from_value(error));
    }
    let choice = payload
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .ok_or_else(|| "chat completion returned no choices".to_string())?;
    let message = choice.get("message").and_then(Value::as_object);
    let content = message
        .and_then(|message| message.get("content"))
        .map(content_as_text)
        .unwrap_or_default();
    let reasoning = message
        .and_then(|message| {
            message
                .get("reasoning_content")
                .or_else(|| message.get("reasoning"))
        })
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tool_calls = message
        .and_then(|message| message.get("tool_calls"))
        .and_then(Value::as_array)
        .map(|calls| calls.iter().filter_map(parse_tool_call_value).collect())
        .unwrap_or_default();
    Ok(ChatReply {
        content_chunks: if content.is_empty() {
            Vec::new()
        } else {
            vec![content.clone()]
        },
        content,
        reasoning,
        tool_calls,
        finish_reason: choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .map(str::to_string),
        usage: payload.get("usage").cloned().filter(|usage| !usage.is_null()),
        timings: payload
            .get("timings")
            .cloned()
            .filter(|timings| !timings.is_null()),
        raw_chunk_count: 1,
        error: None,
        wire_blocks: None,
    })
}

// ------------------------------------------------------------------ stream

/// What one streamed chunk contributed, for the caller to forward live.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    Content(String),
    Reasoning(String),
    /// A file-writing call's arguments are coming in (`tool_draft`).
    ToolDraft(crate::tool_draft::ToolDraft),
    /// How many tokens the step read, said before the reply (Anthropic's
    /// `message_start`). The others say it only at the end, with the reply.
    PromptRead(u64),
    Done,
}

#[derive(Debug, Default)]
struct PartialToolCall {
    id: Option<String>,
    name: String,
    arguments: String,
    /// How far the model has got with a file-writing call's arguments.
    scan: crate::tool_draft::DraftScan,
}

/// Incremental SSE parser for `stream: true`. Feed it bytes as they arrive;
/// it returns the deltas worth forwarding and keeps the tool-call fragments
/// (`delta.tool_calls[].function.arguments` arrives in pieces keyed by
/// `index`) until [`finish`](Self::finish).
#[derive(Debug)]
pub struct StreamAccumulator {
    buffer: ai_contract::byte_lines::ByteLineBuffer,
    /// Bytes taken in so far, against [`AI_STREAM_MAX_BYTES`].
    received: usize,
    /// Why the stream was cut off at a limit; the reply's `error` after that.
    limit_error: Option<String>,
    event_data: Vec<String>,
    reply: ChatReply,
    partial_tool_calls: BTreeMap<u64, PartialToolCall>,
    next_index: u64,
    done: bool,
    /// The calls that get a draft as their arguments come in.
    drafted: crate::tool_draft::Drafted,
}

/// Most `data:` lines one event may gather before its blank line. A real
/// event has one; a server that never ends one would make a string per line.
const MAX_EVENT_LINES: usize = 1024;

impl Default for StreamAccumulator {
    fn default() -> Self {
        Self {
            buffer: ai_contract::byte_lines::ByteLineBuffer::with_max_line(
                crate::http::AI_STREAM_LINE_MAX_BYTES,
            ),
            received: 0,
            limit_error: None,
            event_data: Vec::new(),
            reply: ChatReply::default(),
            partial_tool_calls: BTreeMap::new(),
            next_index: 0,
            done: false,
            drafted: crate::tool_draft::Drafted::default(),
        }
    }
}

impl StreamAccumulator {
    /// A reader that drafts no call ([`drafting`](Self::drafting) names the ones
    /// it does).
    pub fn new() -> Self {
        Self::default()
    }

    /// A reader that drafts the calls of the tools `drafted` names.
    pub fn drafting(drafted: crate::tool_draft::Drafted) -> Self {
        Self { drafted, ..Self::default() }
    }

    /// The stream has ended, or was cut off at a limit: stop reading it.
    pub fn is_done(&self) -> bool {
        self.done || self.limit_error.is_some()
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<StreamEvent> {
        let mut events = Vec::new();
        if self.limit_error.is_some() {
            return events;
        }
        self.received = self.received.saturating_add(bytes.len());
        if self.received > crate::http::AI_STREAM_MAX_BYTES {
            self.limit_error = Some(format!(
                "the stream is longer than {} bytes",
                crate::http::AI_STREAM_MAX_BYTES
            ));
            return events;
        }
        match self.buffer.push(bytes) {
            Ok(lines) => {
                for line in lines {
                    self.push_line(&line, &mut events);
                    if self.limit_error.is_some() {
                        break;
                    }
                }
            }
            Err(error) => self.limit_error = Some(error.to_string()),
        }
        events
    }

    fn push_line(&mut self, line: &str, events: &mut Vec<StreamEvent>) {
        if line.is_empty() {
            self.flush_event(events);
            return;
        }
        if line.starts_with(':') {
            return; // SSE comment / keep-alive
        }
        if let Some(data) = line.strip_prefix("data:") {
            if self.event_data.len() >= MAX_EVENT_LINES {
                self.limit_error =
                    Some(format!("an event of the stream has more than {MAX_EVENT_LINES} lines"));
                return;
            }
            self.event_data.push(data.trim_start().to_string());
            return;
        }
        if line.starts_with("event:") || line.starts_with("id:") || line.starts_with("retry:") {
            return;
        }
        // A bare JSON line (some servers skip the `data:` prefix).
        if line.starts_with('{') {
            self.event_data.push(line.to_string());
            self.flush_event(events);
        }
    }

    fn flush_event(&mut self, events: &mut Vec<StreamEvent>) {
        if self.event_data.is_empty() {
            return;
        }
        let data = std::mem::take(&mut self.event_data).join("\n");
        let data = data.trim();
        if data.is_empty() {
            return;
        }
        if data == "[DONE]" {
            if !self.done {
                self.done = true;
                events.push(StreamEvent::Done);
            }
            return;
        }
        match serde_json::from_str::<Value>(data) {
            Ok(chunk) => self.apply_chunk(chunk, events),
            // A malformed line must not kill the turn.
            Err(_) => self.reply.raw_chunk_count += 1,
        }
    }

    fn apply_chunk(&mut self, chunk: Value, events: &mut Vec<StreamEvent>) {
        if let Some(error) = chunk.get("error") {
            self.reply.error = Some(error_message_from_value(error));
            self.reply.raw_chunk_count += 1;
            return;
        }
        if let Some(usage) = chunk.get("usage").filter(|usage| !usage.is_null()) {
            self.reply.usage = Some(usage.clone());
        }
        if let Some(timings) = chunk.get("timings").filter(|timings| !timings.is_null()) {
            self.reply.timings = Some(timings.clone());
        }
        if let Some(choice) = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
        {
            if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                self.reply.finish_reason = Some(reason.to_string());
            }
            if let Some(delta) = choice.get("delta").and_then(Value::as_object) {
                if let Some(text) = delta
                    .get("reasoning_content")
                    .or_else(|| delta.get("reasoning"))
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                {
                    self.reply.reasoning.push_str(text);
                    events.push(StreamEvent::Reasoning(text.to_string()));
                }
                if let Some(text) = delta.get("content") {
                    let text = content_as_text(text);
                    if !text.is_empty() {
                        self.reply.content.push_str(&text);
                        self.reply.content_chunks.push(text.clone());
                        events.push(StreamEvent::Content(text));
                    }
                }
                if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                    for call in calls {
                        self.apply_tool_call_delta(call, events);
                    }
                }
            }
        }
        self.reply.raw_chunk_count += 1;
    }

    fn apply_tool_call_delta(&mut self, call: &Value, events: &mut Vec<StreamEvent>) {
        let Some(object) = call.as_object() else {
            return;
        };
        // `index` is how fragments of one call are tied together. Servers
        // that omit it (Gemini sends whole calls) get sequential slots.
        let index = match object.get("index").and_then(Value::as_u64) {
            Some(index) => index,
            None => {
                let index = self.next_index;
                self.next_index += 1;
                index
            }
        };
        self.next_index = self.next_index.max(index + 1);
        let partial = self.partial_tool_calls.entry(index).or_default();
        if let Some(id) = object
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
        {
            partial.id = Some(id.trim().to_string());
        }
        if let Some(function) = object.get("function").and_then(Value::as_object) {
            if let Some(name) = function.get("name").and_then(Value::as_str) {
                // Some servers resend the full name on every fragment.
                if partial.name.is_empty() || !name.starts_with(&partial.name) {
                    partial.name.push_str(name);
                } else if name.len() > partial.name.len() {
                    partial.name = name.to_string();
                }
            }
            match function.get("arguments") {
                Some(Value::String(fragment)) => {
                    partial.arguments.push_str(fragment);
                    partial.scan.push(fragment);
                    if self.drafted.contains(&partial.name) {
                        events.push(StreamEvent::ToolDraft(crate::tool_draft::ToolDraft {
                            index,
                            tool: partial.name.clone(),
                            target: partial.scan.target().map(str::to_string),
                            lines: partial.scan.lines(),
                            bytes: partial.scan.bytes(),
                        }));
                    }
                }
                Some(Value::Object(map)) => {
                    partial.arguments = Value::Object(map.clone()).to_string()
                }
                _ => {}
            }
        }
    }

    /// Fold the buffered tail and the tool-call fragments into the reply.
    pub fn finish(mut self) -> ChatReply {
        if let Some(error) = self.limit_error.take() {
            // Cut off: what came in so far is not a reply to use.
            self.reply.error = Some(error);
            return self.reply;
        }
        let mut events = Vec::new();
        if let Some(tail) = self.buffer.finish().filter(|tail| !tail.trim().is_empty()) {
            self.push_line(&tail, &mut events);
        }
        self.flush_event(&mut events);
        let partials = std::mem::take(&mut self.partial_tool_calls);
        for (_, partial) in partials {
            let name = partial.name.trim();
            if name.is_empty() {
                continue;
            }
            self.reply.tool_calls.push(ToolCall {
                id: partial
                    .id
                    .unwrap_or_else(|| format!("call_{}", uuid::Uuid::new_v4().simple())),
                name: name.to_string(),
                arguments: arguments_from_str(&partial.arguments),
            });
        }
        self.reply
    }
}

// ------------------------------------------------------------------ errors

fn error_message_from_value(error: &Value) -> String {
    match error {
        Value::String(text) => text.trim().to_string(),
        Value::Object(map) => map
            .get("message")
            .and_then(Value::as_str)
            .map(|text| text.trim().to_string())
            .unwrap_or_else(|| error.to_string()),
        other => other.to_string(),
    }
}

/// The server's own message out of an error body, whatever its envelope.
pub fn error_message(body: &str) -> String {
    if let Ok(payload) = serde_json::from_str::<Value>(body) {
        if let Some(error) = payload.get("error") {
            return error_message_from_value(error);
        }
        if let Some(message) = payload.get("message").and_then(Value::as_str) {
            return message.trim().to_string();
        }
        if let Some(detail) = payload.get("detail").and_then(Value::as_str) {
            return detail.trim().to_string();
        }
    }
    let text = body.trim();
    if text.len() > 400 {
        format!("{}…", &text[..text.char_indices().nth(400).map(|(i, _)| i).unwrap_or(text.len())])
    } else {
        text.to_string()
    }
}

/// One line the chat UI can show: the HTTP status, the server's message, and
/// what to check for the statuses that are almost always configuration.
pub fn error_text(status: StatusCode, body: &str, model: &str) -> String {
    let message = error_message(body);
    let hint = match status.as_u16() {
        401 | 403 => "API key rejected: check the endpoint row's api_key / OPENAI_API_KEY",
        404 if !error_indicates_missing_model(status, body) => {
            "path not found: the endpoint url must include the version segment (…/v1)"
        }
        404 => "model not found on this endpoint",
        429 => "rate limited by the provider",
        _ if error_indicates_missing_model(status, body) => "model not found on this endpoint",
        _ => "",
    };
    let mut text = format!("openai-compatible chat failed for {model}: HTTP {status}");
    if !message.is_empty() {
        text.push_str(": ");
        text.push_str(&message);
    }
    if !hint.is_empty() {
        text.push_str(" (");
        text.push_str(hint);
        text.push(')');
    }
    text
}

pub fn error_indicates_missing_model(status: StatusCode, body: &str) -> bool {
    let text = error_message(body).to_ascii_lowercase();
    let mentions_model = text.contains("model");
    let missing = text.contains("not found")
        || text.contains("does not exist")
        || text.contains("unknown model")
        || text.contains("invalid model")
        || text.contains("no such model")
        || text.contains("not exist")
        || text.contains("is not available");
    mentions_model && (status == StatusCode::NOT_FOUND || missing)
}

// ------------------------------------------------------------------ probes

/// llama-server's `GET /props` (context size, `modalities.vision`). `None`
/// for anything that is not a llama-server, including every cloud API.
pub async fn llama_server_props(
    client: &reqwest::Client,
    endpoint: &Endpoint,
    timeout: Duration,
) -> Option<Value> {
    props_of(client, endpoint, None, timeout).await
}

/// Whether a `/props` payload is a llama-server in router mode's own
/// (`role: "router"`), which says nothing of any model.
pub fn props_is_router(props: &Value) -> bool {
    props.get("role").and_then(Value::as_str) == Some("router")
}

/// How a router-mode llama-server is asked of one model's `/props`: it
/// forwards the request to the model's own process, and loads the model first
/// unless told not to (`server-models.cpp`: `autoload` of the query, else the
/// server's `--models-autoload`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouterLoad {
    /// Load the model if it is not (a call that is about to use it).
    Autoload,
    /// Answer only for a model already loaded (`autoload=false`: the answer is
    /// a 400 for one that is not): a status round must not load a model.
    Never,
}

/// llama-server's `GET /props?model=<model>` in router mode: what the model's
/// own process says (its chat template, its window, its modalities), which
/// the router's `/props` without a model does not carry.
pub async fn llama_router_model_props(
    client: &reqwest::Client,
    endpoint: &Endpoint,
    model: &str,
    load: RouterLoad,
    timeout: Duration,
) -> Option<Value> {
    props_of(client, endpoint, Some((model, load)), timeout).await
}

async fn props_of(
    client: &reqwest::Client,
    endpoint: &Endpoint,
    model: Option<(&str, RouterLoad)>,
    timeout: Duration,
) -> Option<Value> {
    let mut builder = client.get(format!("{}/props", endpoint.server_root())).timeout(timeout);
    if let Some((model, load)) = model {
        builder = builder.query(&[("model", model)]);
        if load == RouterLoad::Never {
            builder = builder.query(&[("autoload", "false")]);
        }
    }
    let response = crate::http::with_api_key(builder, endpoint.api_key.as_deref()).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let payload =
        crate::http::read_json_capped(response, crate::http::AI_RESPONSE_MAX_BYTES)
            .await
            .ok()?;
    // Only llama-server has this shape; a reverse proxy answering 200 with
    // HTML or a different JSON is not it.
    payload.get("default_generation_settings").is_some().then_some(payload)
}

// ------------------------------------------------------------ model lists

/// The models of a `GET /models` answer (`data[].id`), with what a
/// llama-server in router mode says of each (`status.value`: `loaded` and
/// `loading` are held, anything else is not; none for a server that sends no
/// `status`, which does not say). An entry with no `id` is left out, a repeated
/// `id` once, at most [`crate::http::MODEL_LIST_MAX_MODELS`].
pub fn listed_models(payload: &Value) -> Vec<crate::llm::ListedModel> {
    let mut seen = std::collections::HashSet::new();
    payload
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(Value::as_str).map(str::trim).filter(|id| !id.is_empty())?;
            let loaded = entry.get("status").and_then(|status| status.get("value")).and_then(Value::as_str).map(|status| matches!(status, "loaded" | "loading"));
            seen.insert(id.to_string()).then(|| crate::llm::ListedModel { id: id.to_string(), loaded })
        })
        .take(crate::http::MODEL_LIST_MAX_MODELS)
        .collect()
}

/// Whether the server at `endpoint` is a llama-server in router mode, from its
/// root `GET /props`: `Some(true)` for `role: "router"`, `Some(false)` for a
/// llama-server that answers without it (one model), `None` for a server that
/// answers no llama-server's `/props` (a cloud API, another server).
pub async fn router_role(client: &reqwest::Client, endpoint: &Endpoint) -> Option<bool> {
    let props = llama_server_props(client, endpoint, Duration::from_secs(5)).await?;
    Some(props_is_router(&props))
}

/// `modalities.vision` from a `/props` payload.
pub fn props_supports_vision(props: &Value) -> Option<bool> {
    props
        .get("modalities")
        .and_then(|modalities| modalities.get("vision"))
        .and_then(Value::as_bool)
}

/// Whether the model's chat template takes `enable_thinking` (a model that
/// thinks and can be told not to; chat-thinking-control-2026-10-16.md 5),
/// from a `/props` payload. `None`: no template shown.
pub fn props_thinking_switch(props: &Value) -> Option<bool> {
    props.get("chat_template").and_then(Value::as_str).map(|template| template.contains("enable_thinking"))
}

/// Whether the model calls tools, from what a `/props` payload says of its
/// chat template (`chat_template_caps`): `true` when the template both lists
/// the tools and writes the model's calls back, `false` when it does
/// neither. Anything else says nothing: a template that does one of the two
/// is found among those that call tools and those that do not (llama-server
/// reads some templates with a parser of their own whatever the caps say: an
/// LFM2 or LFM2.5 template lists the tools and writes no calls, and its calls
/// come back, `common_chat_params_init_lfm2` in llama.cpp's `common/chat.cpp`),
/// and an older llama-server has no `chat_template_caps`. It is the
/// template's word: a server started with `--no-jinja` refuses tools whatever
/// its template takes.
pub fn props_tool_calls(props: &Value) -> Option<bool> {
    let caps = props.get("chat_template_caps")?;
    let says = |name: &str| caps.get(name).and_then(Value::as_bool);
    match (says("supports_tools"), says("supports_tool_calls")) {
        (Some(true), Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

/// The model's context size from a `/props` payload. `None` for a zero: a
/// llama-server in router mode answers `/props` asked of no model with
/// `n_ctx: 0`, which is no window.
pub fn props_context_length(props: &Value) -> Option<u64> {
    props
        .get("default_generation_settings")
        .and_then(|settings| settings.get("n_ctx"))
        .and_then(Value::as_u64)
        .filter(|tokens| *tokens > 0)
}

/// llama-server's `GET /health`: 503 while the model loads, 200 when ready.
/// `None` when the server has no such route (cloud APIs) or is unreachable.
pub async fn llama_server_health(
    client: &reqwest::Client,
    endpoint: &Endpoint,
    timeout: Duration,
) -> Option<StatusCode> {
    let response = client
        .get(format!("{}/health", endpoint.server_root()))
        .timeout(timeout)
        .send()
        .await
        .ok()?;
    let status = response.status();
    if status == StatusCode::NOT_FOUND {
        return None;
    }
    Some(status)
}

/// Non-stream `POST /chat/completions`. Returns the parsed reply or the
/// one-line error text.
pub async fn chat_completion(
    client: &reqwest::Client,
    endpoint: &Endpoint,
    body: &Value,
    timeout: Duration,
) -> Result<ChatReply, String> {
    let model = body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let response = request(client, reqwest::Method::POST, endpoint, "chat/completions")
        .json(body)
        .timeout(timeout)
        .send()
        .await
        .map_err(|error| format!("openai-compatible chat request failed for {model}: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        let text = crate::http::read_error_body(response).await;
        return Err(error_text(status, &text, &model));
    }
    let text = crate::http::read_text_capped(
        response,
        crate::http::AI_RESPONSE_MAX_BYTES,
    )
    .await
    .map_err(|error| format!("openai-compatible chat failed for {model}: {error}"))?;
    let payload: Value = serde_json::from_str(&text)
        .map_err(|error| format!("openai-compatible chat returned invalid JSON: {error}"))?;
    parse_non_stream(&payload)
}

/// One image + prompt → caption text, non-stream. One call for every
/// description of an image (a chat's, a caption's), so they cannot drift.
/// Falls back to `reasoning_content` when a thinking model put everything in
/// its thoughts and left `content` empty.
pub async fn caption_image(
    client: &reqwest::Client,
    endpoint: &Endpoint,
    model: &str,
    temperature: Option<f64>,
    prompt: &str,
    mime: &str,
    image_base64: &str,
    timeout: Duration,
) -> Result<String, String> {
    let messages = vec![json!({
        "role": "user",
        "content": [
            { "type": "text", "text": prompt },
            image_part(mime, image_base64),
        ],
    })];
    let body = build_chat_body(&ChatBody {
        model,
        messages: &messages,
        tools: None,
        temperature,
        max_tokens: None,
        stream: false,
    });
    let reply = chat_completion(client, endpoint, &body, timeout).await?;
    let text = reply.content.trim();
    if !text.is_empty() {
        return Ok(text.to_string());
    }
    let reasoning = reply.reasoning.trim();
    if !reasoning.is_empty() {
        return Ok(reasoning.to_string());
    }
    Err("openai-compatible vision response contained no caption text".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(base: &str) -> Endpoint {
        Endpoint {
            base_url: base.to_string(),
            api_key: None,
        }
    }

    #[test]
    fn endpoint_urls_follow_the_sdk_base_url_convention() {
        let e = endpoint("https://api.openai.com/v1/");
        assert_eq!(e.url("chat/completions"), "https://api.openai.com/v1//chat/completions".replace("//chat", "/chat"));
        assert_eq!(e.url("/models"), "https://api.openai.com/v1/models");
        assert_eq!(e.server_root(), "https://api.openai.com");
        let gemini = endpoint("https://generativelanguage.googleapis.com/v1beta/openai");
        assert_eq!(gemini.server_root(), "https://generativelanguage.googleapis.com/v1beta/openai");
        let llama = endpoint("http://127.0.0.1:8080/v1");
        assert_eq!(llama.server_root(), "http://127.0.0.1:8080");
        assert!(!endpoint("").is_configured());
    }

    #[test]
    fn image_mime_is_read_off_the_base64_prefix() {
        assert_eq!(guess_image_mime("/9j/4AAQSkZJRg"), "image/jpeg");
        assert_eq!(guess_image_mime("iVBORw0KGgoAAAANSUhEUg"), "image/png");
        assert_eq!(guess_image_mime("R0lGODlh"), "image/gif");
        assert_eq!(guess_image_mime("UklGRlYAAABXRUJQ"), "image/webp");
        assert_eq!(guess_image_mime("AAAAHGZ0eXBoZWlj"), "image/jpeg");
        assert_eq!(data_url("image/*", "iVBORw0KGgo"), "data:image/png;base64,iVBORw0KGgo");
        assert_eq!(data_url("image/png", "/9j/"), "data:image/png;base64,/9j/");
    }

    #[test]
    fn ollama_shaped_messages_become_openai_shaped() {
        let messages = vec![
            json!({"role": "system", "content": "sys"}),
            json!({"role": "user", "content": "look", "images": ["iVBORw0KGgoAAA"]}),
            json!({"role": "assistant", "content": "", "tool_calls": [{
                "id": "c1", "type": "function",
                "function": {"name": "inspect_file", "arguments": {"path": "/a.png"}}
            }]}),
            json!({"role": "tool", "tool_name": "inspect_file", "name": "inspect_file",
                   "tool_call_id": "c1", "content": "{\"ok\":true}", "images": ["/9j/AAA", "/9j/BBB"]}),
            json!({"role": "assistant", "content": "done"}),
        ];
        let converted = convert_messages(&messages);
        assert_eq!(converted.len(), 6, "tool images become one extra user message");
        assert_eq!(converted[0], json!({"role": "system", "content": "sys"}));
        // user + image → parts
        let parts = converted[1]["content"].as_array().unwrap();
        assert_eq!(parts[0], json!({"type": "text", "text": "look"}));
        assert_eq!(parts[1]["type"], "image_url");
        assert_eq!(
            parts[1]["image_url"]["url"],
            "data:image/png;base64,iVBORw0KGgoAAA"
        );
        assert!(converted[1].get("images").is_none());
        // assistant tool call: arguments stringified, empty content → null
        assert_eq!(converted[2]["content"], Value::Null);
        assert_eq!(
            converted[2]["tool_calls"][0]["function"]["arguments"],
            json!("{\"path\":\"/a.png\"}")
        );
        assert_eq!(converted[2]["tool_calls"][0]["type"], "function");
        // tool: text only, ollama-specific names dropped
        assert_eq!(
            converted[3],
            json!({"role": "tool", "tool_call_id": "c1", "content": "{\"ok\":true}"})
        );
        // follow-up user with the two images
        assert_eq!(converted[4]["role"], "user");
        let follow = converted[4]["content"].as_array().unwrap();
        assert_eq!(follow.len(), 3);
        assert!(follow[0]["text"].as_str().unwrap().contains("inspect_file"));
        assert_eq!(follow[1]["image_url"]["url"], "data:image/jpeg;base64,/9j/AAA");
        assert_eq!(converted[5], json!({"role": "assistant", "content": "done"}));
    }

    #[test]
    fn chat_body_carries_only_what_was_asked_for() {
        let messages = vec![json!({"role": "user", "content": "hi"})];
        let tools = vec![json!({"type": "function", "function": {"name": "f", "parameters": {}}})];
        let body = build_chat_body(&ChatBody {
            model: "m",
            messages: &messages,
            tools: Some(&tools),
            temperature: Some(0.2),
            max_tokens: None,
            stream: true,
        });
        assert_eq!(body["model"], "m");
        assert_eq!(body["temperature"], 0.2);
        assert_eq!(body["stream"], true);
        assert_eq!(body["stream_options"]["include_usage"], true);
        assert_eq!(body["tools"].as_array().unwrap().len(), 1);
        assert!(body.get("max_tokens").is_none());
        let plain = build_chat_body(&ChatBody {
            model: "m",
            messages: &messages,
            tools: None,
            temperature: None,
            max_tokens: Some(16),
            stream: false,
        });
        assert!(plain.get("temperature").is_none());
        assert!(plain.get("tools").is_none());
        assert!(plain.get("stream_options").is_none());
        assert_eq!(plain["max_tokens"], 16);
    }

    /// OpenAI: the tool call's arguments arrive in three fragments, the
    /// finish chunk has an empty delta, usage comes in its own chunk, then
    /// PA-50: fed one byte at a time, every multibyte character is split
    /// across chunks, and still comes out whole.
    #[test]
    fn a_stream_split_inside_characters_keeps_them() {
        let stream = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"日本語の\"}}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"応答 🙂\"}}]}\n\n",
            "data: [DONE]\n\n",
        );
        let mut acc = StreamAccumulator::new();
        for chunk in stream.as_bytes().chunks(1) {
            acc.push(chunk);
        }
        assert_eq!(acc.finish().content, "日本語の応答 🙂");
    }

    /// `[DONE]`. Fed in awkward byte boundaries on purpose.
    #[test]
    fn openai_stream_reassembles_fragmented_tool_calls() {
        let stream = concat!(
            "data: {\"id\":\"x\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":null},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Let me \"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"check.\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_abc\",\"type\":\"function\",\"function\":{\"name\":\"lookup\",\"arguments\":\"\"}}]},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"query\\\": \\\"仙台\"}}]},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\" 旅行\\\", \\\"top_k\"}}]},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\": 5}\"}}]},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_def\",\"type\":\"function\",\"function\":{\"name\":\"list_files\",\"arguments\":\"{}\"}}]},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":7,\"total_tokens\":17}}\n\n",
            "data: [DONE]\n\n",
        );
        let bytes = stream.as_bytes();
        let mut acc = StreamAccumulator::new();
        let mut events = Vec::new();
        // Split mid-line and even mid-multibyte-character.
        for chunk in bytes.chunks(37) {
            events.extend(acc.push(chunk));
        }
        assert!(acc.is_done());
        let content: String = events
            .iter()
            .filter_map(|event| match event {
                StreamEvent::Content(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(content, "Let me check.");
        assert_eq!(events.last(), Some(&StreamEvent::Done));
        let reply = acc.finish();
        assert_eq!(reply.content, "Let me check.");
        assert_eq!(reply.content_chunks, vec!["Let me ", "check."]);
        assert_eq!(reply.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(reply.completion_tokens(), Some(7));
        assert_eq!(reply.tool_calls.len(), 2);
        assert_eq!(reply.tool_calls[0].id, "call_abc");
        assert_eq!(reply.tool_calls[0].name, "lookup");
        assert_eq!(
            reply.tool_calls[0].arguments,
            json!({"query": "仙台 旅行", "top_k": 5})
        );
        assert_eq!(reply.tool_calls[1].name, "list_files");
        assert_eq!(reply.tool_calls[1].arguments, json!({}));
        assert!(reply.error.is_none());
    }

    /// llama-server (`--reasoning-format deepseek`): thoughts stream as
    /// `reasoning_content`, and the last chunk carries `timings`.
    #[test]
    fn llama_server_stream_separates_reasoning_and_reports_timings() {
        let stream = concat!(
            "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"reasoning_content\":\"The user asks\"}}],\"created\":1,\"id\":\"c\",\"model\":\"bonsai\",\"object\":\"chat.completion.chunk\"}\n\n",
            "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"reasoning_content\":\" about files.\"}}]}\n\n",
            "data: {\"choices\":[{\"finish_reason\":null,\"index\":0,\"delta\":{\"content\":\"Here\"}}]}\n\n",
            "data: {\"choices\":[{\"finish_reason\":\"stop\",\"index\":0,\"delta\":{\"content\":\" you go.\"}}],\"timings\":{\"prompt_n\":12,\"predicted_n\":4,\"predicted_per_second\":41.5},\"usage\":{\"completion_tokens\":4,\"prompt_tokens\":12,\"total_tokens\":16}}\n\n",
            "data: [DONE]\n\n",
        );
        let mut acc = StreamAccumulator::new();
        let events = acc.push(stream.as_bytes());
        assert_eq!(
            events,
            vec![
                StreamEvent::Reasoning("The user asks".to_string()),
                StreamEvent::Reasoning(" about files.".to_string()),
                StreamEvent::Content("Here".to_string()),
                StreamEvent::Content(" you go.".to_string()),
                StreamEvent::Done,
            ]
        );
        let reply = acc.finish();
        assert_eq!(reply.reasoning, "The user asks about files.");
        assert_eq!(reply.content, "Here you go.");
        assert_eq!(reply.finish_reason.as_deref(), Some("stop"));
        assert!(reply.tool_calls.is_empty());
    }

    /// A connection that drops before `[DONE]` still yields what arrived,
    /// including a tool call whose fragments were all delivered.
    #[test]
    fn truncated_stream_keeps_what_arrived() {
        let stream = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"partial\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c9\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"/x\\\"}\"}}]},\"finish_reason\":null}]}",
        );
        let mut acc = StreamAccumulator::new();
        let events = acc.push(stream.as_bytes());
        assert_eq!(events, vec![StreamEvent::Content("partial".to_string())]);
        assert!(!acc.is_done());
        let reply = acc.finish();
        assert_eq!(reply.content, "partial");
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].arguments, json!({"path": "/x"}));
        assert!(reply.finish_reason.is_none());
    }

    /// chat-features-2026-10-22.md B: a file-writing call's arguments come in
    /// pieces, and each piece says where the file stands. The text itself is
    /// not in the event, and a call to another tool has none.
    #[test]
    fn a_file_being_written_is_reported_as_it_arrives() {
        let chunk = |index: u32, name: Option<&str>, arguments: &str| {
            let function = match name {
                Some(name) => json!({"name": name, "arguments": arguments}),
                None => json!({"arguments": arguments}),
            };
            format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": {"tool_calls": [{"index": index, "id": format!("c{index}"), "function": function}]}}]}))
        };
        let read = |mut acc: StreamAccumulator| {
            let mut drafts = Vec::new();
            for text in [
                chunk(0, Some("write_file"), "{\"target\":\"/a/note.md\",\"content\":\"one\\ntw"),
                chunk(0, None, "o\\nthree"),
                chunk(1, Some("read_file"), "{\"path\":\"/x\"}"),
            ] {
                for event in acc.push(text.as_bytes()) {
                    if let StreamEvent::ToolDraft(draft) = event {
                        drafts.push(draft);
                    }
                }
            }
            // The calls themselves are read as before.
            assert_eq!(acc.finish().tool_calls.len(), 2);
            drafts
        };
        let drafts = read(StreamAccumulator::drafting(crate::tool_draft::Drafted::of(["write_file"])));
        assert_eq!(drafts.len(), 2, "no draft for read_file: {drafts:?}");
        assert_eq!((drafts[0].index, drafts[0].lines, drafts[0].target.as_deref()), (0, 1, Some("/a/note.md")));
        assert_eq!((drafts[1].lines, drafts[1].target.as_deref()), (2, Some("/a/note.md")));
        // A caller that names its own tools gets drafts of those only.
        let drafts = read(StreamAccumulator::drafting(crate::tool_draft::Drafted::of(["read_file"])));
        assert_eq!(drafts.iter().map(|draft| (draft.index, draft.tool.as_str())).collect::<Vec<_>>(), [(1, "read_file")]);
        assert!(read(StreamAccumulator::drafting(Default::default())).is_empty(), "the default drafts nothing");
        assert!(read(StreamAccumulator::new()).is_empty(), "so does a reader that is given no set, whatever its tools are called");
    }

    /// An error object mid-stream (rate limit after the headers went out).
    #[test]
    fn stream_errors_are_surfaced_not_swallowed() {
        let stream = "data: {\"error\":{\"message\":\"Rate limit reached\",\"type\":\"tokens\",\"code\":\"rate_limit_exceeded\"}}\n\n";
        let mut acc = StreamAccumulator::new();
        let _ = acc.push(stream.as_bytes());
        let reply = acc.finish();
        assert_eq!(reply.error.as_deref(), Some("Rate limit reached"));
    }

    /// Gemini's compatibility layer, non-stream: the whole tool call in one
    /// piece with string arguments, `reasoning_content` absent.
    #[test]
    fn gemini_non_stream_reply_parses() {
        let payload = json!({
            "id": "chatcmpl-1", "object": "chat.completion", "created": 1, "model": "gemini-2.5-flash",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_1", "type": "function",
                        "function": {"name": "find", "arguments": "{\"tags\":[\"旅行\"]}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {"prompt_tokens": 100, "completion_tokens": 12, "total_tokens": 112}
        });
        let reply = parse_non_stream(&payload).unwrap();
        assert_eq!(reply.content, "");
        assert!(reply.content_chunks.is_empty());
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].id, "call_1");
        assert_eq!(reply.tool_calls[0].arguments, json!({"tags": ["旅行"]}));
        assert_eq!(reply.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(reply.completion_tokens(), Some(12));
        // Ollama-style object arguments and a missing id are tolerated too.
        let call = parse_tool_call_value(&json!({
            "function": {"name": "f", "arguments": {"a": 1}}
        }))
        .unwrap();
        assert!(call.id.starts_with("call_"));
        assert_eq!(call.arguments, json!({"a": 1}));
        assert_eq!(arguments_from_str("not json"), json!({"_raw": "not json"}));
        let plain = parse_non_stream(&json!({
            "choices": [{"message": {"role": "assistant", "content": "hello"}, "finish_reason": "stop"}]
        }))
        .unwrap();
        assert_eq!(plain.content_chunks, vec!["hello"]);
        assert!(parse_non_stream(&json!({"error": {"message": "boom"}})).is_err());
    }

    #[test]
    fn error_text_names_the_usual_misconfigurations() {
        let unauthorized = error_text(
            StatusCode::UNAUTHORIZED,
            r#"{"error":{"message":"Incorrect API key provided: sk-***","type":"invalid_request_error"}}"#,
            "gpt-5-mini",
        );
        assert!(unauthorized.contains("HTTP 401"));
        assert!(unauthorized.contains("Incorrect API key"));
        assert!(unauthorized.contains("OPENAI_API_KEY"));

        let missing = r#"{"error":{"message":"The model `gpt-9` does not exist or you do not have access to it.","code":"model_not_found"}}"#;
        assert!(error_indicates_missing_model(StatusCode::NOT_FOUND, missing));
        assert!(error_text(StatusCode::NOT_FOUND, missing, "gpt-9").contains("model not found"));
        // A 404 that is about the route, not the model: the base URL lacks /v1.
        let route = error_text(StatusCode::NOT_FOUND, "<html>404 Not Found</html>", "m");
        assert!(route.contains("version segment"));
        assert!(!error_indicates_missing_model(StatusCode::NOT_FOUND, "<html>404 Not Found</html>"));

        assert_eq!(error_message("plain text"), "plain text");
        assert_eq!(error_message(r#"{"detail":"Not Found"}"#), "Not Found");
    }

    #[test]
    fn props_helpers_read_llama_server_fields() {
        let props = json!({
            "default_generation_settings": {"n_ctx": 32768},
            "modalities": {"vision": true, "audio": false},
            "model_path": "/models/bonsai.gguf"
        });
        assert_eq!(props_context_length(&props), Some(32768));
        // A llama-server in router mode, asked of no model.
        assert_eq!(props_context_length(&json!({"default_generation_settings": {"n_ctx": 0}})), None);
        assert_eq!(props_supports_vision(&props), Some(true));
        assert_eq!(props_supports_vision(&json!({})), None);
    }

    /// What `/props` says of tool calls (`chat_template_caps`, in the shape a
    /// llama-server of 2026 answers): yes only when the template both lists
    /// the tools and writes the calls, no when it writes none, and nothing
    /// from a payload without it.
    #[test]
    fn props_say_whether_a_template_calls_tools() {
        let caps = |tools: bool, calls: bool| {
            json!({
                "default_generation_settings": {"n_ctx": 8192},
                "chat_template_caps": {
                    "supports_object_arguments": false, "supports_parallel_tool_calls": calls, "supports_preserve_reasoning": false,
                    "supports_string_content": true, "supports_system_role": true, "supports_tool_calls": calls,
                    "supports_tools": tools, "supports_typed_content": false
                }
            })
        };
        assert_eq!(props_tool_calls(&caps(true, true)), Some(true));
        assert_eq!(props_tool_calls(&caps(false, false)), Some(false), "a plain ChatML template");
        assert_eq!(props_tool_calls(&caps(true, false)), None, "an LFM2 template, whose calls a parser of its own reads, is one of these");
        assert_eq!(props_tool_calls(&caps(false, true)), None, "llama-server's own way of telling the tools");
        assert_eq!(props_tool_calls(&json!({"default_generation_settings": {"n_ctx": 8192}})), None, "an older llama-server");
    }

    /// SD-23: a stream that goes on without end is cut off at a limit and
    /// finishes as an error, not as a reply made of what came so far. The
    /// three limits: one line, the whole stream, and the lines of one event.
    #[test]
    fn a_stream_past_a_limit_ends_as_an_error() {
        let mut acc = StreamAccumulator::new();
        let piece = vec![b'x'; 1024 * 1024];
        for _ in 0..16 {
            acc.push(&piece);
            if acc.is_done() {
                break;
            }
        }
        assert!(acc.is_done());
        assert!(acc.finish().error.unwrap().contains("longer than"));

        let mut acc = StreamAccumulator::new();
        let event = "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n".repeat(1000);
        let mut sent = 0usize;
        while !acc.is_done() {
            acc.push(event.as_bytes());
            sent += event.len();
            assert!(sent < crate::http::AI_STREAM_MAX_BYTES + 2 * event.len());
        }
        let reply = acc.finish();
        assert!(reply.error.unwrap().contains("stream is longer"));
        assert!(reply.content.len() <= crate::http::AI_STREAM_MAX_BYTES);

        let mut acc = StreamAccumulator::new();
        acc.push("data: a\n".repeat(MAX_EVENT_LINES + 1).as_bytes());
        assert!(acc.is_done());
        assert!(acc.finish().error.unwrap().contains("lines"));

        // An ordinary stream is untouched, and is counted in chunks.
        let mut acc = StreamAccumulator::new();
        acc.push(b"data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\ndata: [DONE]\n\n");
        assert!(acc.is_done());
        let reply = acc.finish();
        assert_eq!((reply.content.as_str(), reply.error.is_none(), reply.raw_chunk_count), ("a", true, 1));
    }

    /// The ways of telling a llama-server how deeply to think: `reasoning_effort`
    /// (a template that reads it takes the depth), `chat_template_kwargs` with and
    /// without the depth, and the token budget (`thinking_budget_tokens`, which
    /// llama-server reads whatever the template says). Off is off in each.
    #[test]
    fn the_ways_of_saying_how_deeply_a_llama_server_thinks() {
        use ai_contract::thinking::ThinkingLevel::{High, Low, Max};
        let body = |mode, wire| {
            let mut body = json!({"model": "m"});
            apply_thinking(&mut body, mode, wire);
            body
        };
        let on = ThinkingMode::On(Some(High));
        assert_eq!(body(on, Some(ThinkingWire::ReasoningEffort)), json!({"model": "m", "reasoning_effort": "high"}));
        assert_eq!(body(on, Some(ThinkingWire::ChatTemplateKwargs)), json!({"model": "m", "chat_template_kwargs": {"enable_thinking": true}}), "no depth");
        assert_eq!(body(on, Some(ThinkingWire::ChatTemplateEffort)), json!({"model": "m", "chat_template_kwargs": {"enable_thinking": true, "reasoning_effort": "high"}}));
        assert_eq!(body(ThinkingMode::On(None), Some(ThinkingWire::ChatTemplateEffort)), json!({"model": "m", "chat_template_kwargs": {"enable_thinking": true}}));
        assert_eq!(body(ThinkingMode::Off, Some(ThinkingWire::ChatTemplateEffort)), json!({"model": "m", "chat_template_kwargs": {"enable_thinking": false}}));
        assert_eq!(body(on, Some(ThinkingWire::ReasoningBudget)), json!({"model": "m", "chat_template_kwargs": {"enable_thinking": true}, "thinking_budget_tokens": 8192}));
        assert_eq!(body(ThinkingMode::On(Some(Low)), Some(ThinkingWire::ReasoningBudget))["thinking_budget_tokens"], 2048);
        assert_eq!(body(ThinkingMode::On(Some(Max)), Some(ThinkingWire::ReasoningBudget))["thinking_budget_tokens"], 15360);
        assert_eq!(body(ThinkingMode::On(None), Some(ThinkingWire::ReasoningBudget)), json!({"model": "m", "chat_template_kwargs": {"enable_thinking": true}}), "no depth: the server's own budget");
        assert_eq!(body(ThinkingMode::Off, Some(ThinkingWire::ReasoningBudget)), json!({"model": "m", "chat_template_kwargs": {"enable_thinking": false}, "thinking_budget_tokens": 0}));
        for wire in [ThinkingWire::ReasoningEffort, ThinkingWire::ChatTemplateKwargs, ThinkingWire::ChatTemplateEffort, ThinkingWire::ReasoningBudget] {
            assert_eq!(body(ThinkingMode::Unsent, Some(wire)), json!({"model": "m"}), "{wire:?}");
        }
    }

    /// The server a row of a router is asked `?model=` of, and told not to load.
    #[tokio::test]
    async fn a_router_is_asked_of_one_model_and_told_not_to_load_it() {
        use axum::http::Uri;
        use axum::routing::get;
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let kept = seen.clone();
        let app = axum::Router::new().route("/props", get(move |uri: Uri| { let kept = kept.clone(); async move {
            kept.lock().unwrap().push(uri.to_string());
            axum::Json(json!({"default_generation_settings": {"n_ctx": 1}, "role": "router"}))
        }}));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (client, endpoint) = (reqwest::Client::new(), endpoint(&base));
        let timeout = Duration::from_secs(5);
        let props = llama_server_props(&client, &endpoint, timeout).await.unwrap();
        assert!(props_is_router(&props));
        llama_router_model_props(&client, &endpoint, "org/m q4:latest", RouterLoad::Never, timeout).await.unwrap();
        llama_router_model_props(&client, &endpoint, "m", RouterLoad::Autoload, timeout).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), ["/props", "/props?model=org%2Fm+q4%3Alatest&autoload=false", "/props?model=m"], "the model is encoded, and only a round says `autoload=false`");
        assert!(!props_is_router(&json!({"default_generation_settings": {}})));
    }
}
