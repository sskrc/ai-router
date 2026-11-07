//! Anthropic's Messages API (`POST /v1/messages`): the wire layer of the
//! `anthropic` LLM rows (anthropic-llm-provider-2026-10-22.md).
//!
//! The one place that knows this wire format, as `openai_compat` is for the
//! OpenAI one and `ollama` for Ollama's. Callers keep building
//! messages in the Ollama shape the agent loop has always used (`images: [b64]`
//! on a message, tool-call `arguments` as an object); [`convert_messages`]
//! turns that into Anthropic content blocks at send time.
//!
//! A reply comes back as the same [`ChatReply`] the OpenAI side produces (its
//! `usage` normalised to `prompt_tokens` / `completion_tokens`), so
//! `llm` reads both the same way.

use crate::openai_compat::{arguments_from_str, guess_image_mime, ChatReply, Endpoint, StreamEvent, ToolCall};
use crate::llm::WIRE_BLOCKS;
use ai_contract::thinking::{ThinkingMode, ThinkingWire};
use reqwest::StatusCode;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

/// The `anthropic-version` header: the Messages API's only stable version.
pub const API_VERSION: &str = "2023-06-01";

/// `max_tokens` is required by the API and a row has no field for it. Every
/// model the API serves today writes at least this much.
pub const DEFAULT_MAX_TOKENS: u64 = 16384;

/// `{root}/v1/{path}`. The row's url is the SDK `base_url`
/// (`https://api.anthropic.com`); a trailing `/v1` is accepted as well, since
/// the OpenAI rows are written with one.
pub fn url(endpoint: &Endpoint, path: &str) -> String {
    let base = endpoint.base_url.trim_end_matches('/');
    let root = base.strip_suffix("/v1").unwrap_or(base);
    format!("{root}/v1/{}", path.trim_start_matches('/'))
}

/// `GET`/`POST` builder with the key and the API version attached.
pub fn request(client: &reqwest::Client, method: reqwest::Method, endpoint: &Endpoint, path: &str) -> reqwest::RequestBuilder {
    let mut builder = client.request(method, url(endpoint, path)).header("anthropic-version", API_VERSION);
    if let Some(key) = endpoint.api_key.as_deref().map(str::trim).filter(|key| !key.is_empty()) {
        builder = builder.header("x-api-key", key);
    }
    builder
}

// ---------------------------------------------------------------- messages

/// Request body for `POST /v1/messages`. `messages` are in the Ollama shape
/// the callers build; they are converted here.
///
/// No `temperature`: most of today's models refuse the sampling fields with
/// a 400 (chat-features-2026-10-22.md T, decision 9).
pub struct ChatBody<'a> {
    pub model: &'a str,
    /// The id of the row the call is made on: a thought goes back only to
    /// the row that made it ([`bind_blocks`]).
    pub row: &'a str,
    pub messages: &'a [Value],
    pub tools: Option<&'a [Value]>,
    pub max_tokens: Option<u64>,
    pub stream: bool,
}

/// Say in `body` whether the model thinks (chat-features-2026-10-22.md T,
/// decision 7). On is adaptive thinking with its summary shown (without
/// `display`, today's models send the thoughts empty), the depth as
/// `output_config.effort`; off is the row's way of stopping it
/// (`disabled`, or `between_tools` for a model that stops so).
pub fn apply_thinking(body: &mut Value, mode: ThinkingMode, wire: Option<ThinkingWire>) {
    match mode {
        ThinkingMode::Unsent => {}
        ThinkingMode::On(level) => {
            body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
            if let Some(level) = level {
                body["output_config"] = json!({ "effort": level.as_str() });
            }
        }
        ThinkingMode::Off => {
            let kind = match wire {
                Some(ThinkingWire::BetweenTools) => "between_tools",
                _ => "disabled",
            };
            body["thinking"] = json!({ "type": kind });
        }
    }
}

pub fn build_chat_body(body: &ChatBody<'_>) -> Value {
    let tools = body.tools.filter(|tools| !tools.is_empty()).map(|tools| Value::Array(convert_tools(tools)));
    let (system, messages) = convert_messages(body.messages, &binding_mark(tools.as_ref(), body.row));
    let mut map = Map::new();
    map.insert("model".to_string(), json!(body.model));
    map.insert("max_tokens".to_string(), json!(body.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS)));
    map.insert("messages".to_string(), Value::Array(messages));
    if let Some(system) = system {
        map.insert("system".to_string(), json!(system));
    }
    if let Some(tools) = tools {
        map.insert("tools".to_string(), tools);
    }
    if body.stream {
        map.insert("stream".to_string(), Value::Bool(true));
    }
    Value::Object(map)
}

/// An id the API accepts (`[a-zA-Z0-9_-]+`) for a tool call, kept the same
/// wherever it appears so a result still names its call.
fn tool_id(id: &str) -> String {
    let cleaned: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    if cleaned.is_empty() {
        format!("toolu_{}", uuid::Uuid::new_v4().simple())
    } else {
        cleaned
    }
}

fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

/// An `image` block from the bare base64 an Ollama message carries; the MIME
/// type is read off the first bytes.
pub fn image_block(base64: &str) -> Value {
    json!({
        "type": "image",
        "source": { "type": "base64", "media_type": guess_image_mime(base64), "data": base64.trim() },
    })
}

/// Text of a message body that is a string, null, or parts with `text`.
fn content_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.as_str().or_else(|| part.get("text").and_then(Value::as_str)))
            .collect::<Vec<_>>()
            .join(""),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn images_of(object: &Map<String, Value>) -> Vec<&str> {
    object
        .get("images")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).filter(|data| !data.trim().is_empty()).collect())
        .unwrap_or_default()
}

/// Add `blocks` to the conversation: the API wants the roles to alternate, so
/// a message of the same role as the last one joins it.
fn push_blocks(out: &mut Vec<(&'static str, Vec<Value>)>, role: &'static str, blocks: Vec<Value>) {
    if blocks.is_empty() {
        return;
    }
    match out.last_mut() {
        Some((last, existing)) if *last == role => existing.extend(blocks),
        _ => out.push((role, blocks)),
    }
}

/// A `tool_result` goes into the user message that answers the call, ahead of
/// any other block in it (the API rejects a text block before its results).
fn push_tool_result(out: &mut Vec<(&'static str, Vec<Value>)>, block: Value) {
    match out.last_mut() {
        Some(("user", blocks)) => {
            let at = blocks.iter().take_while(|block| block.get("type").and_then(Value::as_str) == Some("tool_result")).count();
            blocks.insert(at, block);
        }
        _ => out.push(("user", vec![block])),
    }
}

/// The mark of what a thinking block's signature is bound to, for
/// [`bind_blocks`]: the `tools` a request sends, and the row it is made on.
fn binding_mark(tools: Option<&Value>, row: &str) -> String {
    use sha2::{Digest, Sha256};
    let text = tools.map(Value::to_string).unwrap_or_default();
    format!("{:x}", Sha256::digest(format!("{row}\n{text}").as_bytes()))
}

/// A reply's blocks as they go back on its assistant message
/// ([`WIRE_BLOCKS`]): as they came, with the mark of the `tools` its request
/// sent and of the row that made it (`row`, the id of the row of the call).
/// A thinking block's signature holds only under the tools it was made
/// with, and the turn's set grows when the model loads one
/// (anthropic-thinking-signature-tool-search-2026-10-28.md). It holds only
/// for the row that made it too: a conversation that goes on under another
/// row (another member of a caller's bundle, say) sends the earlier thoughts
/// no more.
pub fn bind_blocks(reply: &mut ChatReply, body: &Value, row: &str) {
    if let Some(content) = reply.wire_blocks.take() {
        reply.wire_blocks = Some(json!({ "mark": binding_mark(body.get("tools"), row), "content": content }));
    }
}

/// What a reply goes back as ([`bind_blocks`]): every block under the tools
/// and the row it was made with, and the text and calls alone under any
/// other. `None`: nothing kept, or nothing left.
fn replayed_blocks(kept: Option<&Value>, mark: &str) -> Option<Vec<Value>> {
    let kept = kept?;
    let same_binding = kept.get("mark").and_then(Value::as_str) == Some(mark);
    let blocks: Vec<Value> =
        kept.get("content")?.as_array()?.iter().filter(|block| same_binding || !is_thinking_block(block)).cloned().collect();
    (!blocks.is_empty()).then_some(blocks)
}

/// Ollama-shaped messages to Anthropic's: the `system` text apart from the
/// messages, and the messages alternating `user` / `assistant`. `tools` is the
/// mark of the tools the request sends and the row it is for ([`binding_mark`]).
///
/// - `system` (and `developer`) messages are joined into the one `system` string.
/// - `images: [b64]` become `image` blocks, on a tool message inside its `tool_result`.
/// - `assistant.tool_calls` become `tool_use` blocks (arguments as an object).
/// - A `tool` message becomes a `tool_result` in a `user` message, keyed by
///   `tool_call_id`; one that carries none answers the oldest call still open.
pub fn convert_messages(messages: &[Value], mark: &str) -> (Option<String>, Vec<Value>) {
    let mut system: Vec<String> = Vec::new();
    let mut out: Vec<(&'static str, Vec<Value>)> = Vec::new();
    let mut open_calls: VecDeque<String> = VecDeque::new();
    for message in messages {
        let Some(object) = message.as_object() else {
            continue;
        };
        let role = object.get("role").and_then(Value::as_str).unwrap_or("user");
        let content = object.get("content").cloned().unwrap_or(Value::Null);
        let text = content_text(&content);
        let images = images_of(object);
        match role {
            "system" | "developer" => {
                if !text.trim().is_empty() {
                    system.push(text);
                }
            }
            "assistant" => {
                // A reply of this turn that thought goes back as it came,
                // its thinking blocks and their signatures unchanged
                // (`AssistantReply::wire_blocks`): the API wants them back
                // across a tool call, and a changed one is refused. Made
                // before the turn loaded a tool, it goes back without its
                // thoughts, which the new set would refuse: the set only
                // grows, so those are the turn's first ones, and a run taken
                // from the front is what the API lets go.
                if let Some(kept) = replayed_blocks(object.get(WIRE_BLOCKS), mark) {
                    open_calls.clear();
                    for block in kept.iter().filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_use")) {
                        open_calls.push_back(tool_id(block.get("id").and_then(Value::as_str).unwrap_or("")));
                    }
                    push_blocks(&mut out, "assistant", kept);
                    continue;
                }
                let mut blocks = Vec::new();
                if !text.trim().is_empty() {
                    blocks.push(text_block(&text));
                }
                open_calls.clear();
                for call in object.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
                    let function = call.get("function").unwrap_or(call);
                    let Some(name) = function.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()) else {
                        continue;
                    };
                    let id = tool_id(call.get("id").and_then(Value::as_str).unwrap_or(""));
                    let input = match function.get("arguments") {
                        Some(Value::String(text)) => arguments_from_str(text),
                        Some(Value::Object(map)) => Value::Object(map.clone()),
                        _ => json!({}),
                    };
                    blocks.push(json!({ "type": "tool_use", "id": id, "name": name, "input": input }));
                    open_calls.push_back(id);
                }
                push_blocks(&mut out, "assistant", blocks);
            }
            "tool" => {
                let id = match object.get("tool_call_id").and_then(Value::as_str).filter(|id| !id.is_empty()) {
                    Some(id) => {
                        let id = tool_id(id);
                        open_calls.retain(|open| *open != id);
                        Some(id)
                    }
                    None => open_calls.pop_front(),
                };
                let result: Value = if images.is_empty() {
                    json!(text)
                } else {
                    let mut parts = Vec::new();
                    if !text.trim().is_empty() {
                        parts.push(text_block(&text));
                    }
                    parts.extend(images.iter().map(|data| image_block(data)));
                    Value::Array(parts)
                };
                match id {
                    Some(id) => push_tool_result(&mut out, json!({ "type": "tool_result", "tool_use_id": id, "content": result })),
                    // A result with no call to answer is shown as text, not rejected.
                    None => {
                        let mut blocks = vec![text_block(&format!("[tool result]\n{text}"))];
                        blocks.extend(images.iter().map(|data| image_block(data)));
                        push_blocks(&mut out, "user", blocks);
                    }
                }
            }
            _ => {
                let mut blocks = Vec::new();
                if !text.trim().is_empty() {
                    blocks.push(text_block(&text));
                }
                blocks.extend(images.iter().map(|data| image_block(data)));
                push_blocks(&mut out, "user", blocks);
            }
        }
    }
    let system = Some(system.join("\n\n")).filter(|system| !system.trim().is_empty());
    (system, out.into_iter().map(|(role, blocks)| json!({ "role": role, "content": blocks })).collect())
}

/// Tool definitions from the OpenAI shape (`function.parameters`) to
/// Anthropic's (`input_schema`); one already in Anthropic's passes through.
pub fn convert_tools(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .filter_map(|tool| {
            if tool.get("input_schema").is_some() && tool.get("name").is_some() {
                return Some(tool.clone());
            }
            let function = tool.get("function")?;
            let name = function.get("name").and_then(Value::as_str)?;
            let mut schema = function.get("parameters").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            if schema.get("type").is_none() {
                schema["type"] = json!("object");
            }
            let mut converted = json!({ "name": name, "input_schema": schema });
            // Without this the API holds a call's arguments back until they
            // are complete, and the card for a file being written has nothing
            // to show. The arguments are then ours to check: the reply reader
            // already turns an unparseable one into a tool error.
            if crate::tool_draft::is_drafted(name) {
                converted["eager_input_streaming"] = json!(true);
            }
            if let Some(description) = function.get("description").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                converted["description"] = json!(description);
            }
            Some(converted)
        })
        .collect()
}

// ----------------------------------------------------------------- replies

/// `usage` as the OpenAI side reports it: everything the model read
/// (`input_tokens` plus what the cache served or took in) and what it wrote.
fn normalised_usage(usage: &Value) -> Option<Value> {
    let read = |key: &str| usage.get(key).and_then(Value::as_u64);
    let input = read("input_tokens")?;
    let prompt = input + read("cache_creation_input_tokens").unwrap_or(0) + read("cache_read_input_tokens").unwrap_or(0);
    Some(json!({ "prompt_tokens": prompt, "completion_tokens": read("output_tokens").unwrap_or(0) }))
}

fn error_of(payload: &Value) -> Option<String> {
    if payload.get("type").and_then(Value::as_str) != Some("error") {
        return None;
    }
    Some(payload.get("error").map_or_else(|| payload.to_string(), error_value_message))
}

fn error_value_message(error: &Value) -> String {
    match error {
        Value::String(text) => text.trim().to_string(),
        other => other.get("message").and_then(Value::as_str).map_or_else(|| other.to_string(), |text| text.trim().to_string()),
    }
}

/// A block of the model's thoughts, which goes back as it came
/// (`thinking` with its `signature`, or `redacted_thinking`).
fn is_thinking_block(block: &Value) -> bool {
    matches!(block.get("type").and_then(Value::as_str), Some("thinking" | "redacted_thinking"))
}

/// A non-stream `POST /v1/messages` payload.
pub fn parse_non_stream(payload: &Value) -> Result<ChatReply, String> {
    if let Some(error) = error_of(payload) {
        return Err(error);
    }
    let blocks = payload.get("content").and_then(Value::as_array).ok_or_else(|| "the message has no content".to_string())?;
    let mut reply = ChatReply { raw_chunk_count: 1, ..Default::default() };
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => reply.content.push_str(block.get("text").and_then(Value::as_str).unwrap_or("")),
            Some("thinking") => reply.reasoning.push_str(block.get("thinking").and_then(Value::as_str).unwrap_or("")),
            Some("tool_use") => {
                let Some(name) = block.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()) else {
                    continue;
                };
                reply.tool_calls.push(ToolCall {
                    id: block.get("id").and_then(Value::as_str).map_or_else(|| tool_id(""), str::to_string),
                    name: name.to_string(),
                    arguments: match block.get("input") {
                        Some(Value::Object(map)) => Value::Object(map.clone()),
                        _ => json!({}),
                    },
                });
            }
            _ => {}
        }
    }
    if !reply.content.is_empty() {
        reply.content_chunks.push(reply.content.clone());
    }
    if blocks.iter().any(is_thinking_block) {
        reply.wire_blocks = Some(Value::Array(blocks.clone()));
    }
    reply.finish_reason = payload.get("stop_reason").and_then(Value::as_str).map(str::to_string);
    reply.usage = payload.get("usage").and_then(normalised_usage);
    Ok(reply)
}

// ------------------------------------------------------------------ stream

#[derive(Debug, Default)]
struct PartialToolUse {
    id: String,
    name: String,
    input: String,
    /// How far the model has got with a file-writing call's input.
    scan: crate::tool_draft::DraftScan,
}

/// Incremental SSE parser for `stream: true`. Feed it bytes as they arrive;
/// it returns the deltas worth forwarding and keeps the `tool_use` input
/// (`input_json_delta` fragments, keyed by block index) until
/// [`finish`](Self::finish).
#[derive(Debug)]
pub struct StreamAccumulator {
    buffer: ai_contract::byte_lines::ByteLineBuffer,
    received: usize,
    limit_error: Option<String>,
    reply: ChatReply,
    tools: BTreeMap<u64, PartialToolUse>,
    /// The `thinking`, `redacted_thinking` and `text` blocks as they came,
    /// by index, for the reply's `wire_blocks`.
    kept: BTreeMap<u64, Value>,
    input_tokens: Option<Value>,
    output_tokens: Option<u64>,
    done: bool,
}

impl Default for StreamAccumulator {
    fn default() -> Self {
        Self {
            buffer: ai_contract::byte_lines::ByteLineBuffer::with_max_line(crate::http::AI_STREAM_LINE_MAX_BYTES),
            received: 0,
            limit_error: None,
            reply: ChatReply::default(),
            tools: BTreeMap::new(),
            kept: BTreeMap::new(),
            input_tokens: None,
            output_tokens: None,
            done: false,
        }
    }
}

impl StreamAccumulator {
    pub fn new() -> Self {
        Self::default()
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
            self.limit_error = Some(format!("the stream is longer than {} bytes", crate::http::AI_STREAM_MAX_BYTES));
            return events;
        }
        match self.buffer.push(bytes) {
            Ok(lines) => {
                for line in lines {
                    self.push_line(&line, &mut events);
                }
            }
            Err(error) => self.limit_error = Some(error.to_string()),
        }
        events
    }

    /// Every event of this API is one `data:` line holding the whole JSON
    /// object (its `type` repeats the `event:` line), so a line is an event.
    fn push_line(&mut self, line: &str, events: &mut Vec<StreamEvent>) {
        let Some(data) = line.strip_prefix("data:").map(str::trim).filter(|data| !data.is_empty()) else {
            return;
        };
        self.reply.raw_chunk_count += 1;
        // A malformed line must not kill the turn.
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                self.input_tokens = event.get("message").and_then(|message| message.get("usage")).and_then(normalised_usage);
                // The gauge has it now, not when the answer is done
                // (chat-ui-feedback-2026-10-29.md U2).
                if let Some(tokens) = self.input_tokens.as_ref().and_then(|usage| usage.get("prompt_tokens")).and_then(Value::as_u64) {
                    events.push(StreamEvent::PromptRead(tokens));
                }
            }
            Some("content_block_start") => {
                let block = event.get("content_block").unwrap_or(&Value::Null);
                let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
                match block.get("type").and_then(Value::as_str) {
                    Some("thinking") => {
                        self.kept.insert(index, json!({ "type": "thinking", "thinking": "", "signature": "" }));
                    }
                    Some("redacted_thinking") => {
                        self.kept.insert(index, block.clone());
                    }
                    Some("text") => {
                        self.kept.insert(index, json!({ "type": "text", "text": "" }));
                    }
                    _ => {}
                }
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    self.tools.insert(
                        index,
                        PartialToolUse {
                            id: block.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                            name: block.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                            input: String::new(),
                            scan: Default::default(),
                        },
                    );
                }
            }
            Some("content_block_delta") => {
                let delta = event.get("delta").unwrap_or(&Value::Null);
                match delta.get("type").and_then(Value::as_str) {
                    Some("text_delta") => {
                        if let Some(text) = delta.get("text").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                            self.keep(&event, "text", text);
                            self.reply.content.push_str(text);
                            self.reply.content_chunks.push(text.to_string());
                            events.push(StreamEvent::Content(text.to_string()));
                        }
                    }
                    Some("thinking_delta") => {
                        if let Some(text) = delta.get("thinking").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                            self.keep(&event, "thinking", text);
                            self.reply.reasoning.push_str(text);
                            events.push(StreamEvent::Reasoning(text.to_string()));
                        }
                    }
                    Some("signature_delta") => {
                        if let Some(signature) = delta.get("signature").and_then(Value::as_str) {
                            self.keep(&event, "signature", signature);
                        }
                    }
                    Some("input_json_delta") => {
                        let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
                        if let (Some(tool), Some(fragment)) = (self.tools.get_mut(&index), delta.get("partial_json").and_then(Value::as_str)) {
                            tool.input.push_str(fragment);
                            tool.scan.push(fragment);
                            if crate::tool_draft::is_drafted(&tool.name) {
                                events.push(StreamEvent::ToolDraft(crate::tool_draft::ToolDraft {
                                    index,
                                    tool: tool.name.clone(),
                                    target: tool.scan.target().map(str::to_string),
                                    lines: tool.scan.lines(),
                                    bytes: tool.scan.bytes(),
                                }));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Some("message_delta") => {
                if let Some(reason) = event.get("delta").and_then(|delta| delta.get("stop_reason")).and_then(Value::as_str) {
                    self.reply.finish_reason = Some(reason.to_string());
                }
                if let Some(tokens) = event.get("usage").and_then(|usage| usage.get("output_tokens")).and_then(Value::as_u64) {
                    self.output_tokens = Some(tokens);
                }
            }
            Some("message_stop") => {
                if !self.done {
                    self.done = true;
                    events.push(StreamEvent::Done);
                }
            }
            Some("error") => {
                self.reply.error = Some(event.get("error").map_or_else(|| event.to_string(), error_value_message));
                self.done = true;
            }
            _ => {} // ping, content_block_stop
        }
    }

    /// Add `piece` to the field `key` of the kept block the event is about.
    fn keep(&mut self, event: &Value, key: &str, piece: &str) {
        let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
        if let Some(Value::String(text)) = self.kept.get_mut(&index).and_then(|block| block.get_mut(key)) {
            text.push_str(piece);
        }
    }

    /// Fold the buffered tail and the tool inputs into the reply.
    pub fn finish(mut self) -> ChatReply {
        if let Some(error) = self.limit_error.take() {
            // Cut off: what came in so far is not a reply to use.
            self.reply.error = Some(error);
            return self.reply;
        }
        if let Some(tail) = self.buffer.finish().filter(|tail| !tail.trim().is_empty()) {
            let mut events = Vec::new();
            self.push_line(&tail, &mut events);
        }
        let thought = self.kept.values().any(is_thinking_block);
        for (index, tool) in std::mem::take(&mut self.tools) {
            if tool.name.trim().is_empty() {
                continue;
            }
            let call = ToolCall {
                id: if tool.id.is_empty() { tool_id("") } else { tool.id },
                name: tool.name,
                arguments: arguments_from_str(&tool.input),
            };
            if thought {
                self.kept.insert(index, json!({ "type": "tool_use", "id": call.id, "name": call.name, "input": call.arguments }));
            }
            self.reply.tool_calls.push(call);
        }
        if thought {
            self.reply.wire_blocks = Some(Value::Array(std::mem::take(&mut self.kept).into_values().collect()));
        }
        if let Some(mut usage) = self.input_tokens.take() {
            // `message_start` knows what was read; `message_delta` what was written.
            if let Some(tokens) = self.output_tokens {
                usage["completion_tokens"] = json!(tokens);
            }
            self.reply.usage = Some(usage);
        }
        self.reply
    }
}

// ------------------------------------------------------------------ errors

/// One line the chat UI can show: the HTTP status, the server's message, and
/// what to check for the statuses that are almost always configuration.
pub fn error_text(status: StatusCode, body: &str, model: &str) -> String {
    let message = crate::openai_compat::error_message(body);
    let hint = match status.as_u16() {
        401 | 403 => "API key rejected: check the endpoint row's api_key / ANTHROPIC_API_KEY",
        404 => "model not found on this endpoint, or the url is not an Anthropic API's",
        429 => "rate limited by the provider",
        529 => "the API is overloaded; try again",
        _ => "",
    };
    let mut text = format!("anthropic chat failed for {model}: HTTP {status}");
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

// ------------------------------------------------------------------ probes

/// `GET /v1/models/{model}`: `max_input_tokens` and
/// `capabilities.image_input.supported`. `None` for a gateway that has no such
/// route or does not know the model.
pub async fn model_info(client: &reqwest::Client, endpoint: &Endpoint, model: &str, timeout: Duration) -> Option<Value> {
    let response = request(client, reqwest::Method::GET, endpoint, &format!("models/{model}")).timeout(timeout).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let payload = crate::http::read_json_capped(response, crate::http::AI_RESPONSE_MAX_BYTES).await.ok()?;
    payload.get("id").is_some().then_some(payload)
}

/// The model's window from a [`model_info`] payload.
pub fn info_context_length(info: &Value) -> Option<u64> {
    info.get("max_input_tokens").and_then(Value::as_u64).filter(|tokens| *tokens > 0)
}

/// Whether the model takes images, from a [`model_info`] payload.
pub fn info_supports_images(info: &Value) -> Option<bool> {
    info.get("capabilities").and_then(|caps| caps.get("image_input")).and_then(|image| image.get("supported")).and_then(Value::as_bool)
}

/// Non-stream `POST /v1/messages`. Returns the parsed reply or the one-line
/// error text.
pub async fn chat_message(client: &reqwest::Client, endpoint: &Endpoint, body: &Value, timeout: Duration) -> Result<ChatReply, String> {
    let model = body.get("model").and_then(Value::as_str).unwrap_or("").to_string();
    let response = request(client, reqwest::Method::POST, endpoint, "messages")
        .json(body)
        .timeout(timeout)
        .send()
        .await
        .map_err(|error| format!("anthropic chat request failed for {model}: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        let text = crate::http::read_error_body(response).await;
        return Err(error_text(status, &text, &model));
    }
    let text = crate::http::read_text_capped(response, crate::http::AI_RESPONSE_MAX_BYTES)
        .await
        .map_err(|error| format!("anthropic chat failed for {model}: {error}"))?;
    let payload: Value = serde_json::from_str(&text).map_err(|error| format!("anthropic chat returned invalid JSON: {error}"))?;
    parse_non_stream(&payload).map_err(|error| format!("anthropic chat failed for {model}: {error}"))
}

/// One image + prompt → caption text, non-stream (a chat's description of an
/// image, a caption).
pub async fn caption_image(
    client: &reqwest::Client,
    endpoint: &Endpoint,
    model: &str,
    prompt: &str,
    image_base64: &str,
    timeout: Duration,
) -> Result<String, String> {
    let messages = vec![json!({ "role": "user", "content": prompt, "images": [image_base64] })];
    let body = build_chat_body(&ChatBody { model, row: "", messages: &messages, tools: None, max_tokens: None, stream: false });
    let reply = chat_message(client, endpoint, &body, timeout).await?;
    let text = reply.content.trim();
    if !text.is_empty() {
        return Ok(text.to_string());
    }
    let thinking = reply.reasoning.trim();
    if !thinking.is_empty() {
        return Ok(thinking.to_string());
    }
    Err("anthropic vision response contained no caption text".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(base: &str) -> Endpoint {
        Endpoint { base_url: base.to_string(), api_key: Some("k".to_string()) }
    }

    #[test]
    fn the_url_gets_one_version_segment() {
        assert_eq!(url(&endpoint("https://api.anthropic.com"), "messages"), "https://api.anthropic.com/v1/messages");
        assert_eq!(url(&endpoint("https://api.anthropic.com/v1"), "models"), "https://api.anthropic.com/v1/models");
        assert_eq!(url(&endpoint("https://gw.example/anthropic/"), "/messages"), "https://gw.example/anthropic/v1/messages");
    }

    #[test]
    fn a_request_carries_the_key_and_the_version() {
        let built = request(&reqwest::Client::new(), reqwest::Method::GET, &endpoint("https://a.example"), "models").build().unwrap();
        assert_eq!(built.headers()["x-api-key"], "k");
        assert_eq!(built.headers()["anthropic-version"], API_VERSION);
        assert!(built.headers().get("authorization").is_none());
        let keyless = Endpoint { base_url: "https://a.example".into(), api_key: Some("  ".into()) };
        let built = request(&reqwest::Client::new(), reqwest::Method::GET, &keyless, "models").build().unwrap();
        assert!(built.headers().get("x-api-key").is_none());
    }

    /// System text leaves the messages; a tool result goes into the user
    /// message after the call, before any text; images ride inside it.
    #[test]
    fn messages_become_alternating_blocks() {
        let messages = vec![
            json!({"role": "system", "content": "be brief"}),
            json!({"role": "user", "content": "look", "images": ["/9j/AAAA"]}),
            json!({"role": "assistant", "content": "", "tool_calls": [
                {"id": "call.1", "function": {"name": "read", "arguments": {"p": 1}}},
                {"id": "call2", "function": {"name": "ls", "arguments": "{\"d\":\"/\"}"}},
            ]}),
            json!({"role": "tool", "tool_call_id": "call.1", "content": "file", "images": ["iVBORw0KGgoAAA"]}),
            json!({"role": "tool", "content": "listing"}),
            json!({"role": "user", "content": "go on"}),
        ];
        let (system, out) = convert_messages(&messages, &binding_mark(None, "row"));
        assert_eq!(system.as_deref(), Some("be brief"));
        assert_eq!(out.len(), 3);
        assert_eq!(out[0]["content"][1]["source"]["media_type"], "image/jpeg");
        assert_eq!(out[1]["content"][0], json!({"type": "tool_use", "id": "call_1", "name": "read", "input": {"p": 1}}));
        assert_eq!(out[1]["content"][1]["input"], json!({"d": "/"}));
        let answers = out[2]["content"].as_array().unwrap();
        assert_eq!(answers[0]["tool_use_id"], "call_1");
        assert_eq!(answers[0]["content"][1]["source"]["media_type"], "image/png");
        // The result with no id answers the oldest call still open.
        assert_eq!(answers[1], json!({"type": "tool_result", "tool_use_id": "call2", "content": "listing"}));
        assert_eq!(answers[2], json!({"type": "text", "text": "go on"}));
    }

    #[test]
    fn empty_text_is_never_sent() {
        let messages = vec![json!({"role": "user", "content": "  "}), json!({"role": "assistant", "content": ""}), json!({"role": "user", "content": "hi"})];
        let (system, out) = convert_messages(&messages, &binding_mark(None, "row"));
        assert!(system.is_none());
        assert_eq!(out, vec![json!({"role": "user", "content": [{"type": "text", "text": "hi"}]})]);
    }

    #[test]
    fn tools_take_input_schema() {
        let tools = vec![
            json!({"type": "function", "function": {"name": "a", "description": "does a", "parameters": {"type": "object", "properties": {"x": {"type": "string"}}}}}),
            json!({"type": "function", "function": {"name": "b"}}),
            json!({"name": "c", "input_schema": {"type": "object"}}),
        ];
        let out = convert_tools(&tools);
        assert_eq!(out[0]["input_schema"]["properties"]["x"]["type"], "string");
        assert_eq!(out[0]["description"], "does a");
        assert_eq!(out[1], json!({"name": "b", "input_schema": {"type": "object"}}));
        assert_eq!(out[2]["name"], "c");
    }

    #[test]
    fn the_body_has_max_tokens_and_system_and_no_temperature() {
        let messages = vec![json!({"role": "system", "content": "s"}), json!({"role": "user", "content": "u"})];
        let body = build_chat_body(&ChatBody { model: "m", row: "row", messages: &messages, tools: None, max_tokens: None, stream: true });
        assert_eq!(body["max_tokens"], DEFAULT_MAX_TOKENS);
        assert_eq!(body["system"], "s");
        assert_eq!(body["stream"], true);
        assert!(body.get("tools").is_none() && body.get("temperature").is_none());
        let body = build_chat_body(&ChatBody { model: "m", row: "row", messages: &messages, tools: None, max_tokens: Some(64), stream: false });
        assert_eq!(body["max_tokens"], 64);
        assert!(body.get("stream").is_none() && body.get("temperature").is_none());
    }

    #[test]
    fn a_whole_reply_is_read() {
        let payload = json!({
            "type": "message", "stop_reason": "tool_use",
            "content": [
                {"type": "thinking", "thinking": "hm", "signature": "s"},
                {"type": "text", "text": "ok "},
                {"type": "tool_use", "id": "toolu_1", "name": "read", "input": {"p": "/a"}},
            ],
            "usage": {"input_tokens": 10, "cache_read_input_tokens": 90, "output_tokens": 7},
        });
        let reply = parse_non_stream(&payload).unwrap();
        assert_eq!((reply.content.as_str(), reply.reasoning.as_str()), ("ok ", "hm"));
        assert_eq!(reply.tool_calls, vec![ToolCall { id: "toolu_1".into(), name: "read".into(), arguments: json!({"p": "/a"}) }]);
        assert_eq!(reply.usage, Some(json!({"prompt_tokens": 100, "completion_tokens": 7})));
        assert_eq!(reply.completion_tokens(), Some(7));
        let error = json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}});
        assert_eq!(parse_non_stream(&error).unwrap_err(), "Overloaded");
    }

    const STREAM: &str = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":25,\"output_tokens\":1}}}\n\n",
        "event: ping\n",
        "data: {\"type\":\"ping\"}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hm\"}}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"a\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"b\"}}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_9\",\"name\":\"read\",\"input\":{}}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"p\\\":\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"/a\\\"}\"}}\n\n",
        "data: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":42}}\n\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );

    #[test]
    fn a_stream_is_folded_however_it_is_cut() {
        for size in [1, 7, 64, STREAM.len()] {
            let mut accumulator = StreamAccumulator::new();
            let mut events = Vec::new();
            for piece in STREAM.as_bytes().chunks(size) {
                events.extend(accumulator.push(piece));
            }
            assert!(accumulator.is_done());
            let reply = accumulator.finish();
            assert_eq!(events.first(), Some(&StreamEvent::PromptRead(25)), "what was read comes first");
            let pieces: Vec<_> = events.iter().filter(|event| !matches!(event, StreamEvent::Done | StreamEvent::PromptRead(_))).cloned().collect();
            assert_eq!(pieces, [StreamEvent::Reasoning("hm".into()), StreamEvent::Content("a".into()), StreamEvent::Content("b".into())]);
            assert_eq!(events.last(), Some(&StreamEvent::Done));
            assert_eq!(reply.content, "ab");
            assert_eq!(reply.tool_calls, vec![ToolCall { id: "toolu_9".into(), name: "read".into(), arguments: json!({"p": "/a"}) }]);
            assert_eq!(reply.usage, Some(json!({"prompt_tokens": 25, "completion_tokens": 42})));
            assert_eq!(reply.finish_reason.as_deref(), Some("tool_use"));
            assert!(reply.error.is_none());
        }
    }

    /// chat-features-2026-10-22.md B: the input of a file-writing call, as
    /// `input_json_delta` pieces, reported as it arrives; and its definition
    /// asks the API to stream it.
    #[test]
    fn a_file_being_written_is_reported_and_asked_to_stream() {
        let line = |value: serde_json::Value| format!("data: {value}\n\n");
        let mut accumulator = StreamAccumulator::new();
        let mut events = accumulator.push(line(json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "write_file", "input": {}}})).as_bytes());
        for fragment in ["{\"path\":\"/n.md\",\"content\":\"a\\nb", "\\nc\\n"] {
            events.extend(accumulator.push(line(json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": fragment}})).as_bytes()));
        }
        let drafts: Vec<_> = events.into_iter().filter_map(|event| match event { StreamEvent::ToolDraft(draft) => Some(draft), _ => None }).collect();
        assert_eq!(drafts.len(), 2);
        assert_eq!((drafts[0].index, drafts[0].lines, drafts[0].target.as_deref()), (1, 1, Some("/n.md")));
        assert_eq!(drafts[1].lines, 3);

        let tools = convert_tools(&[
            json!({"type": "function", "function": {"name": "write_file", "parameters": {"type": "object"}}}),
            json!({"type": "function", "function": {"name": "read_file", "parameters": {"type": "object"}}}),
        ]);
        assert_eq!(tools[0]["eager_input_streaming"], json!(true));
        assert!(tools[1].get("eager_input_streaming").is_none());
    }

    #[test]
    fn a_stream_error_is_the_replys_error() {
        let mut accumulator = StreamAccumulator::new();
        accumulator.push(b"data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n");
        assert_eq!(accumulator.finish().error.as_deref(), Some("Overloaded"));
    }

    #[test]
    fn an_error_names_the_status_and_what_to_check() {
        let body = r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
        let text = error_text(StatusCode::UNAUTHORIZED, body, "claude-x");
        assert!(text.contains("invalid x-api-key") && text.contains("ANTHROPIC_API_KEY") && text.contains("claude-x"), "{text}");
    }

    #[test]
    fn what_the_models_route_says() {
        let info = json!({"id": "m", "max_input_tokens": 200000, "capabilities": {"image_input": {"supported": true}}});
        assert_eq!(info_context_length(&info), Some(200000));
        assert_eq!(info_supports_images(&info), Some(true));
        assert_eq!(info_supports_images(&json!({"id": "m"})), None);
    }

    /// The four ways a call says whether to think (chat-features-2026-10-22.md
    /// T, decision 7): nothing, adaptive with the summary shown and the depth
    /// as the effort, and the row's way of stopping.
    #[test]
    fn thinking_is_adaptive_with_its_summary_and_off_is_the_rows_way() {
        use ai_contract::thinking::ThinkingLevel;
        let body = |mode, wire| {
            let mut body = json!({});
            apply_thinking(&mut body, mode, wire);
            body
        };
        assert_eq!(body(ThinkingMode::Unsent, None), json!({}));
        assert_eq!(body(ThinkingMode::On(None), None), json!({"thinking": {"type": "adaptive", "display": "summarized"}}));
        assert_eq!(
            body(ThinkingMode::On(Some(ThinkingLevel::Medium)), None),
            json!({"thinking": {"type": "adaptive", "display": "summarized"}, "output_config": {"effort": "medium"}})
        );
        assert_eq!(body(ThinkingMode::Off, None), json!({"thinking": {"type": "disabled"}}));
        assert_eq!(body(ThinkingMode::Off, Some(ThinkingWire::BetweenTools)), json!({"thinking": {"type": "between_tools"}}));
    }

    /// A streamed reply that thought keeps its blocks as they came, the
    /// signature included, with its tool calls; sent back in the same turn,
    /// they go as they are, and the tool result still names its call.
    #[test]
    fn thinking_blocks_go_back_with_their_signatures() {
        let sse = concat!(
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"let me \"}}\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"look\"}}\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig-1\"}}\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"redacted_thinking\",\"data\":\"opaque\"}}\n",
            "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n",
            "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"reading\"}}\n",
            "data: {\"type\":\"content_block_start\",\"index\":3,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"read_file\"}}\n",
            "data: {\"type\":\"content_block_delta\",\"index\":3,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\"/a\\\"}\"}}\n",
            "data: {\"type\":\"message_stop\"}\n",
        );
        let mut accumulator = StreamAccumulator::new();
        accumulator.push(sse.as_bytes());
        let mut reply = accumulator.finish();
        assert_eq!(reply.reasoning, "let me look");
        let blocks = reply.wire_blocks.clone().expect("a reply that thought keeps its blocks");
        assert_eq!(
            blocks,
            json!([
                {"type": "thinking", "thinking": "let me look", "signature": "sig-1"},
                {"type": "redacted_thinking", "data": "opaque"},
                {"type": "text", "text": "reading"},
                {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "/a"}},
            ])
        );
        let tools = [tool("read_file")];
        let asked = build_chat_body(&ChatBody { model: "m", row: "row", messages: &[], tools: Some(&tools), max_tokens: None, stream: true });
        bind_blocks(&mut reply, &asked, "row");
        let messages = vec![
            json!({"role": "user", "content": "read it"}),
            json!({"role": "assistant", "content": "reading", "tool_calls": [{"id": "toolu_1", "function": {"name": "read_file", "arguments": {"path": "/a"}}}], WIRE_BLOCKS: reply.wire_blocks}),
            json!({"role": "tool", "tool_call_id": "toolu_1", "content": "text of a"}),
        ];
        let sent = build_chat_body(&ChatBody { model: "m", row: "row", messages: &messages, tools: Some(&tools), max_tokens: None, stream: true });
        assert_eq!(sent["messages"][1]["content"], blocks);
        assert_eq!(sent["messages"][2]["content"][0]["tool_use_id"], "toolu_1");

        // A reply that did not think has none, and a message without them is built as before.
        let mut plain = StreamAccumulator::new();
        plain.push(b"data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\ndata: {\"type\":\"message_stop\"}\n");
        assert!(plain.finish().wire_blocks.is_none());
        let whole = parse_non_stream(&json!({"type": "message", "content": [{"type": "thinking", "thinking": "t", "signature": "s"}, {"type": "text", "text": "a"}]})).unwrap();
        assert_eq!(whole.wire_blocks.unwrap()[0]["signature"], "s");
    }

    fn tool(name: &str) -> Value {
        json!({"type": "function", "function": {"name": name, "description": name, "parameters": {"type": "object", "properties": {}}}})
    }

    /// A reply that thought before the turn loaded a tool goes back without
    /// its thoughts, its text and calls as they came, on every request after;
    /// one made under the grown set keeps them
    /// (anthropic-thinking-signature-tool-search-2026-10-28.md).
    #[test]
    fn a_thought_goes_back_only_under_the_tools_it_was_made_with() {
        let core = [tool("tool_search")];
        let grown = [tool("tool_search"), tool("task")];
        let reply_under = |tools: &[Value], blocks: Value| {
            let asked = build_chat_body(&ChatBody { model: "m", row: "row", messages: &[], tools: Some(tools), max_tokens: None, stream: true });
            let mut reply = ChatReply { wire_blocks: Some(blocks), ..Default::default() };
            bind_blocks(&mut reply, &asked, "row");
            reply.wire_blocks
        };
        let searched = json!([
            {"type": "thinking", "thinking": "find a tool", "signature": "sig-1"},
            {"type": "redacted_thinking", "data": "opaque"},
            {"type": "text", "text": "looking"},
            {"type": "tool_use", "id": "toolu_1", "name": "tool_search", "input": {"query": "task"}},
        ]);
        let delegated = json!([
            {"type": "thinking", "thinking": "hand it over", "signature": "sig-2"},
            {"type": "tool_use", "id": "toolu_2", "name": "task", "input": {}},
        ]);
        let mut messages = vec![
            json!({"role": "system", "content": "s"}),
            json!({"role": "user", "content": "ask gemma"}),
            json!({"role": "assistant", "content": "looking", "tool_calls": [{"id": "toolu_1", "function": {"name": "tool_search", "arguments": {"query": "task"}}}], WIRE_BLOCKS: reply_under(&core, searched)}),
            json!({"role": "tool", "tool_call_id": "toolu_1", "content": "loaded task"}),
        ];
        let send = |tools: &[Value], messages: &[Value]| {
            build_chat_body(&ChatBody { model: "m", row: "row", messages, tools: Some(tools), max_tokens: None, stream: true })["messages"].clone()
        };

        // Under the set it was made with: as it came.
        assert_eq!(send(&core, &messages)[1]["content"][0]["signature"], "sig-1");
        // Under the grown set: the text and the call, as they came.
        let sent = send(&grown, &messages);
        assert_eq!(
            sent[1]["content"],
            json!([
                {"type": "text", "text": "looking"},
                {"type": "tool_use", "id": "toolu_1", "name": "tool_search", "input": {"query": "task"}},
            ])
        );
        assert_eq!(sent[2]["content"][0]["tool_use_id"], "toolu_1");

        // The next reply was made under the grown set: its thoughts go back,
        // the first reply's stay out.
        messages.push(json!({"role": "assistant", "content": "", "tool_calls": [{"id": "toolu_2", "function": {"name": "task", "arguments": {}}}], WIRE_BLOCKS: reply_under(&grown, delegated.clone())}));
        messages.push(json!({"role": "tool", "tool_call_id": "toolu_2", "content": "gemma said hi"}));
        let sent = send(&grown, &messages);
        assert!(!sent[1]["content"].as_array().unwrap().iter().any(is_thinking_block), "{sent}");
        assert_eq!(sent[3]["content"], delegated);
        assert_eq!(sent[4]["content"][0]["tool_use_id"], "toolu_2");
    }

    /// A thought goes back only to the row that made it: a conversation that
    /// goes on under another row (one a caller takes as the same model, say)
    /// sends the text and the calls as they came, without the earlier
    /// thoughts, whose signatures that row would refuse.
    #[test]
    fn a_thought_goes_back_only_to_the_row_that_made_it() {
        let tools = [tool("read_file")];
        let made = json!([
            {"type": "thinking", "thinking": "look first", "signature": "sig-1"},
            {"type": "text", "text": "reading"},
            {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "/a"}},
        ]);
        let asked = build_chat_body(&ChatBody { model: "m", row: "a", messages: &[], tools: Some(&tools), max_tokens: None, stream: true });
        let mut reply = ChatReply { wire_blocks: Some(made), ..Default::default() };
        bind_blocks(&mut reply, &asked, "a");
        let messages = vec![
            json!({"role": "user", "content": "read it"}),
            json!({"role": "assistant", "content": "reading", "tool_calls": [{"id": "toolu_1", "function": {"name": "read_file", "arguments": {"path": "/a"}}}], WIRE_BLOCKS: reply.wire_blocks}),
            json!({"role": "tool", "tool_call_id": "toolu_1", "content": "text of a"}),
        ];
        let send = |row: &str| build_chat_body(&ChatBody { model: "m", row, messages: &messages, tools: Some(&tools), max_tokens: None, stream: true })["messages"].clone();

        assert_eq!(send("a")[1]["content"][0]["signature"], "sig-1", "the row that made it");
        let other = send("b");
        assert_eq!(
            other[1]["content"],
            json!([
                {"type": "text", "text": "reading"},
                {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "/a"}},
            ]),
            "another row"
        );
        assert_eq!(other[2]["content"][0]["tool_use_id"], "toolu_1", "the result still names its call");
    }
}
