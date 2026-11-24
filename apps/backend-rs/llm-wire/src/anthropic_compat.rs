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
//!
//! [`send_message`] is the one reader of this API's answers. `LlmClient` calls
//! a row through it; a caller that talks to a server with more than
//! Anthropic's own (AI-Router's compatible API and its extensions) calls it
//! directly, with headers of its own ([`MessageCall`]), and reads what the
//! server adds (the answer's head, the stream's events of its own) itself. The
//! wire names none of a server's extensions (`guards.rs`).

use crate::llm::{ContextUsage, ReplySink, WIRE_BLOCKS};
use crate::openai_compat::{arguments_from_str, guess_image_mime, ChatReply, Endpoint, StreamEvent, ToolCall};
use crate::tool_draft::Drafted;
use ai_contract::thinking::{ThinkingMode, ThinkingWire};
use futures::StreamExt;
use reqwest::header::HeaderMap;
use reqwest::StatusCode;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::time::Duration;

/// The `anthropic-version` header: the Messages API's only stable version.
pub const API_VERSION: &str = "2023-06-01";

/// `max_tokens` is required by the API and a row has no field for it. Every
/// model the API serves today writes at least this much.
pub const DEFAULT_MAX_TOKENS: u64 = 16384;

/// The `budget_tokens` of a row of [`ThinkingWire::BudgetTokens`] told to think
/// with no depth: the API takes none left out. It is `ThinkingLevel::High`'s.
pub const DEFAULT_BUDGET_TOKENS: u64 = 8192;

/// The least `budget_tokens` the API takes.
const MIN_BUDGET_TOKENS: u64 = 1024;

/// The models that take a message of role `system` among `messages`
/// (Anthropic's mid-conversation system messages): the `supportedModels` of
/// the feature's document, read on 2026-11-08. Claude Sonnet 5 has not got it
/// (ai-router-web-search-w8-2026-11-08.md).
pub const SYSTEM_MESSAGE_MODELS: [&str; 10] = [
    "claude-fable-5-1",
    "claude-mythos-5-1",
    "claude-fable-5",
    "claude-mythos-5",
    "claude-mythos-preview",
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
    "claude-opus-4-8",
];

/// The Claude API's own host.
pub const API_HOST: &str = "api.anthropic.com";

/// The beta a turn-scoped system message (`clear_at`) is sent under: without
/// it, the API refuses the field.
pub const CLEAR_AT_BETA: &str = "mid-conversation-system-clear-at-2026-08-21";

/// What `clear_at` says of a turn-scoped system message: it is said only
/// while no user message comes after it.
pub const CLEARED_AT_NEXT_USER: &str = "next_user_message";

/// Whether the row at `url` (the SDK's `base_url`) serving `model` takes the
/// system messages among `messages` in their place ([`SystemMessages::InPlace`]):
/// the Claude API itself, and a model its document names
/// ([`SYSTEM_MESSAGE_MODELS`]). A server that speaks this API as another's, a
/// gateway in front of it, or a model not named takes them joined to its
/// `system`, which every server of the family takes.
pub fn takes_system_messages(url: &str, model: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url.trim()) else { return false };
    let path = url.path().trim_end_matches('/');
    let the_api = url.scheme() == "https"
        && url.host_str() == Some(API_HOST)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && (path.is_empty() || path == "/v1");
    the_api && SYSTEM_MESSAGE_MODELS.contains(&model.trim())
}

/// How the system messages among a conversation reach the API
/// ([`convert_messages_as`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemMessages {
    /// Joined, in order, to the one `system`: every server of the family takes
    /// it. Their places are not told, and a message said after a thought
    /// changes the `system` that thought was made under.
    #[default]
    Joined,
    /// Each a message of role `system` at its place, where the API takes one,
    /// for a row that takes them ([`takes_system_messages`]): what was sent
    /// before a thought is sent again as it was.
    InPlace,
}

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
/// (`disabled`, or `between_tools` for a model that stops so). A row of
/// [`ThinkingWire::BudgetTokens`] says it the older way, which llama-server's
/// `/v1/messages` reads where it ignores `adaptive`: on is
/// `thinking: {type: "enabled", budget_tokens}`, the depth as its
/// `ThinkingLevel::budget_tokens` (without one, [`DEFAULT_BUDGET_TOKENS`], the
/// API asking for a budget), kept under the body's `max_tokens`, which it must
/// be less than (a body whose `max_tokens` leaves no room for the API's
/// smallest budget is sent no thinking field); off is `disabled`. A body that is
/// not an object is no request of this API, and is left as it is.
pub fn apply_thinking(body: &mut Value, mode: ThinkingMode, wire: Option<ThinkingWire>) {
    let max_tokens = body.get("max_tokens").and_then(Value::as_u64).unwrap_or(DEFAULT_MAX_TOKENS);
    let Some(body) = body.as_object_mut() else { return };
    match mode {
        ThinkingMode::Unsent => {}
        ThinkingMode::On(level) if wire == Some(ThinkingWire::BudgetTokens) => {
            let budget = level.map_or(DEFAULT_BUDGET_TOKENS, |level| level.budget_tokens()).min(max_tokens.saturating_sub(1));
            if budget >= MIN_BUDGET_TOKENS {
                body.insert("thinking".to_string(), json!({ "type": "enabled", "budget_tokens": budget }));
            }
        }
        ThinkingMode::On(level) => {
            body.insert("thinking".to_string(), json!({ "type": "adaptive", "display": "summarized" }));
            if let Some(level) = level {
                body.insert("output_config".to_string(), json!({ "effort": level.as_str() }));
            }
        }
        ThinkingMode::Off => {
            let kind = match wire {
                Some(ThinkingWire::BetweenTools) => "between_tools",
                _ => "disabled",
            };
            body.insert("thinking".to_string(), json!({ "type": kind }));
        }
    }
}

/// What Strata is told of thinking (Strata's own DETAILS.md, "思考レベル"; not a document of this repository): the levels are
/// `none`, `low`, `medium`, `high`, and a request says one as `output_config.effort`
/// (`low`/`medium`/`high`; none sent, the model's own `high`), `thinking: disabled` for none, or
/// `thinking: {enabled, budget_tokens}`, which Strata reads as low under 2K, medium
/// under 8K and high beyond. So on is the depth alone, with no `adaptive` (Strata's
/// list has no such type), and a row of [`ThinkingWire::BudgetTokens`] says it as the
/// budget of the depth's own band ([`strata_budget_tokens`]); off is `disabled`.
/// A body that is not an object is left as it is.
pub fn apply_thinking_strata(body: &mut Value, mode: ThinkingMode, wire: Option<ThinkingWire>) {
    let max_tokens = body.get("max_tokens").and_then(Value::as_u64).unwrap_or(DEFAULT_MAX_TOKENS);
    let Some(body) = body.as_object_mut() else { return };
    match mode {
        ThinkingMode::Unsent => {}
        ThinkingMode::On(level) if wire == Some(ThinkingWire::BudgetTokens) => {
            let budget = level.map_or(DEFAULT_BUDGET_TOKENS, strata_budget_tokens).min(max_tokens.saturating_sub(1));
            if budget >= MIN_BUDGET_TOKENS {
                body.insert("thinking".to_string(), json!({ "type": "enabled", "budget_tokens": budget }));
            }
        }
        ThinkingMode::On(level) => {
            if let Some(level) = level {
                body.insert("output_config".to_string(), json!({ "effort": level.as_str() }));
            }
        }
        ThinkingMode::Off => {
            body.insert("thinking".to_string(), json!({ "type": "disabled" }));
        }
    }
}

/// A budget inside the band Strata reads as `level` (low under 2048, medium under
/// 8192, high from 8192): `ThinkingLevel::budget_tokens` puts low on 2048, which
/// Strata reads as medium.
pub fn strata_budget_tokens(level: ai_contract::thinking::ThinkingLevel) -> u64 {
    use ai_contract::thinking::ThinkingLevel::*;
    match level {
        Minimal | Low => 1024,
        Medium => 4096,
        High | Xhigh | Max => 8192,
    }
}

/// Say in `body` who the request is for: Anthropic's `metadata.user_id`, an id
/// of the caller's own for one of its users, by which a server can tell them
/// apart. The caller keeps to the server's rules for it (Anthropic's: at most
/// 256 characters); none leaves the body as it was. A `metadata` that is not an
/// object (which the API refuses) is replaced by one; a body that is not an
/// object is no request of this API, and is left as it is.
pub fn apply_user(body: &mut Value, user_id: Option<&str>) {
    let (Some(user_id), Some(body)) = (user_id, body.as_object_mut()) else { return };
    let metadata = body.entry("metadata").or_insert_with(|| json!({}));
    if !metadata.is_object() {
        *metadata = json!({});
    }
    metadata["user_id"] = json!(user_id);
}

/// The body, its tools drafting none ([`build_chat_body_with`] names the ones
/// the caller drafts).
pub fn build_chat_body(body: &ChatBody<'_>) -> Value {
    build_chat_body_with(body, &Drafted::default())
}

/// The body, the tools `drafted` names asked to stream their arguments
/// ([`convert_tools_with`]), the system messages joined to its `system`.
pub fn build_chat_body_with(body: &ChatBody<'_>, drafted: &Drafted) -> Value {
    build_chat_body_as(body, drafted, SystemMessages::Joined)
}

/// The body, its system messages sent as `system` says ([`convert_messages_as`]).
/// A turn-scoped one in its place is sent under a beta ([`beta_of`]).
pub fn build_chat_body_as(body: &ChatBody<'_>, drafted: &Drafted, system: SystemMessages) -> Value {
    let tools = body.tools.filter(|tools| !tools.is_empty()).map(|tools| Value::Array(convert_tools_with(tools, drafted)));
    let (system, messages) = convert_messages_as(body.messages, &binding_mark(tools.as_ref(), body.row), system);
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

/// Ollama-shaped messages to Anthropic's, the system messages joined to the
/// one `system` ([`convert_messages_as`]).
pub fn convert_messages(messages: &[Value], mark: &str) -> (Option<String>, Vec<Value>) {
    convert_messages_as(messages, mark, SystemMessages::Joined)
}

/// The system messages said in their place that wait for where the API takes
/// them ([`SystemMessages::InPlace`]): each as it is sent, and whether it is
/// turn-scoped.
type Waiting = Vec<(Value, bool)>;

/// Ollama-shaped messages to Anthropic's: the `system` text apart from the
/// messages, and the messages alternating `user` / `assistant`. `tools` is the
/// mark of the tools the request sends and the row it is for ([`binding_mark`]).
///
/// - `system` (and `developer`) messages: [`SystemMessages::Joined`] joins them
///   into the one `system` string. [`SystemMessages::InPlace`] joins those
///   before the conversation's first message to it, and sends each later one
///   as a message of role `system`, `clear_at` ([`CLEARED_AT_NEXT_USER`]) kept.
///   The API takes one only right after a user message and before an
///   assistant one (or last), so one elsewhere waits for the next such place:
///   past the user messages that follow it (one that is turn-scoped is said no
///   more after them, and is left out: the API refuses one right before a user
///   message), and past an assistant message right after another. What comes
///   before a message is never changed by the messages after it, so a thought
///   finds the conversation it was made in.
/// - `images: [b64]` become `image` blocks, on a tool message inside its `tool_result`.
/// - `assistant.tool_calls` become `tool_use` blocks (arguments as an object).
/// - A `tool` message becomes a `tool_result` in a `user` message, keyed by
///   `tool_call_id`; one that carries none answers the oldest call still open.
pub fn convert_messages_as(messages: &[Value], mark: &str, place: SystemMessages) -> (Option<String>, Vec<Value>) {
    let mut system: Vec<String> = Vec::new();
    let mut out: Vec<(&'static str, Vec<Value>)> = Vec::new();
    let mut waiting: Waiting = Vec::new();
    let mut open_calls: VecDeque<String> = VecDeque::new();
    for message in messages {
        let Some(object) = message.as_object() else {
            continue;
        };
        let role = object.get("role").and_then(Value::as_str).unwrap_or("user");
        let content = object.get("content").cloned().unwrap_or(Value::Null);
        let text = content_text(&content);
        let images = images_of(object);
        if place == SystemMessages::InPlace && !matches!(role, "system" | "developer" | "assistant") {
            // A user message clears a turn-scoped one before it.
            waiting.retain(|(_, scoped)| !scoped);
        }
        match role {
            "system" | "developer" => {
                if text.trim().is_empty() {
                    continue;
                }
                let scoped = place == SystemMessages::InPlace && object.get("clear_at").and_then(Value::as_str) == Some(CLEARED_AT_NEXT_USER);
                if place == SystemMessages::Joined || (out.is_empty() && !scoped) {
                    system.push(text);
                } else {
                    let mut said = json!({ "role": "system", "content": text });
                    if scoped {
                        said["clear_at"] = json!(CLEARED_AT_NEXT_USER);
                    }
                    waiting.push((said, scoped));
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
                let blocks = if let Some(kept) = replayed_blocks(object.get(WIRE_BLOCKS), mark) {
                    open_calls.clear();
                    for block in kept.iter().filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_use")) {
                        open_calls.push_back(tool_id(block.get("id").and_then(Value::as_str).unwrap_or("")));
                    }
                    kept
                } else {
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
                    blocks
                };
                if !blocks.is_empty() && matches!(out.last(), Some(("user", _))) {
                    say_waiting(&mut out, &mut waiting);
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
    // Last: where it stands. After a user message the API takes it; after an
    // assistant one the conversation asks the model to go on with that
    // message, which today's models refuse whatever follows it.
    say_waiting(&mut out, &mut waiting);
    let system = Some(system.join("\n\n")).filter(|system| !system.trim().is_empty());
    let mut converted = Vec::with_capacity(out.len());
    for (role, blocks) in out {
        match role {
            // Messages of their own, as they are sent (`say_waiting`).
            "system" => converted.extend(blocks),
            _ => converted.push(json!({ "role": role, "content": blocks })),
        }
    }
    (system, converted)
}

/// The system messages that wait, said here: an entry of the role `system`
/// whose "blocks" are the messages themselves.
fn say_waiting(out: &mut Vec<(&'static str, Vec<Value>)>, waiting: &mut Waiting) {
    if !waiting.is_empty() {
        out.push(("system", waiting.drain(..).map(|(said, _)| said).collect()));
    }
}

/// The beta a body is sent under (the header `anthropic-beta`): a turn-scoped
/// system message in its place ([`CLEAR_AT_BETA`]). None: none.
pub fn beta_of(body: &Value) -> Option<&'static str> {
    let messages = body.get("messages")?.as_array()?;
    messages.iter().any(|message| message.get("role").and_then(Value::as_str) == Some("system") && message.get("clear_at").is_some()).then_some(CLEAR_AT_BETA)
}

/// [`convert_tools_with`] drafting none.
pub fn convert_tools(tools: &[Value]) -> Vec<Value> {
    convert_tools_with(tools, &Drafted::default())
}

/// Tool definitions from the OpenAI shape (`function.parameters`) to
/// Anthropic's (`input_schema`); one already in Anthropic's passes through.
/// The tools `drafted` names are asked to stream their arguments.
pub fn convert_tools_with(tools: &[Value], drafted: &Drafted) -> Vec<Value> {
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
            if drafted.contains(name) {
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

/// What a line of the stream said: an event this wire reads, or one it does not
/// (a server's own, as an extension of the API), as its JSON.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamItem {
    Event(StreamEvent),
    Unread(Value),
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
    /// What `message_delta` said was read, when it said more than 0.
    read_at_end: Option<u64>,
    /// The `error` object of an `error` event, as it came
    /// ([`finish_with_failure`](Self::finish_with_failure)).
    failure: Option<Value>,
    done: bool,
    /// The calls that get a draft as their input comes in.
    drafted: Drafted,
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
            read_at_end: None,
            failure: None,
            done: false,
            drafted: Drafted::default(),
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
    pub fn drafting(drafted: Drafted) -> Self {
        Self { drafted, ..Self::default() }
    }

    /// The stream has ended, or was cut off at a limit: stop reading it.
    pub fn is_done(&self) -> bool {
        self.done || self.limit_error.is_some()
    }

    /// The events of `bytes` this wire reads.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<StreamEvent> {
        self.read(bytes)
            .into_iter()
            .filter_map(|item| match item {
                StreamItem::Event(event) => Some(event),
                StreamItem::Unread(_) => None,
            })
            .collect()
    }

    /// Every event of `bytes`, in the order they came: those this wire reads,
    /// and those it does not.
    pub fn read(&mut self, bytes: &[u8]) -> Vec<StreamItem> {
        let mut items = Vec::new();
        if self.limit_error.is_some() {
            return items;
        }
        self.received = self.received.saturating_add(bytes.len());
        if self.received > crate::http::AI_STREAM_MAX_BYTES {
            self.limit_error = Some(format!("the stream is longer than {} bytes", crate::http::AI_STREAM_MAX_BYTES));
            return items;
        }
        match self.buffer.push(bytes) {
            Ok(lines) => {
                for line in lines {
                    self.push_line(&line, &mut items);
                }
            }
            Err(error) => self.limit_error = Some(error.to_string()),
        }
        items
    }

    /// Every event of this API is one `data:` line holding the whole JSON
    /// object (its `type` repeats the `event:` line), so a line is an event.
    fn push_line(&mut self, line: &str, items: &mut Vec<StreamItem>) {
        let Some(data) = line.strip_prefix("data:").map(str::trim).filter(|data| !data.is_empty()) else {
            return;
        };
        self.reply.raw_chunk_count += 1;
        // A malformed line must not kill the turn.
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return;
        };
        let mut events = Vec::new();
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                self.input_tokens = event.get("message").and_then(|message| message.get("usage")).and_then(normalised_usage);
                // The gauge has it now, not when the answer is done
                // (chat-ui-feedback-2026-10-29.md U2). A server that counts
                // only at the end says 0 here, which is not what was read.
                if let Some(tokens) = self.input_tokens.as_ref().and_then(|usage| usage.get("prompt_tokens")).and_then(Value::as_u64).filter(|tokens| *tokens > 0) {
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
                            if self.drafted.contains(&tool.name) {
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
                let usage = event.get("usage");
                if let Some(tokens) = usage.and_then(|usage| usage.get("output_tokens")).and_then(Value::as_u64) {
                    self.output_tokens = Some(tokens);
                }
                if let Some(read) = usage.and_then(normalised_usage).and_then(|usage| usage.get("prompt_tokens").and_then(Value::as_u64)).filter(|read| *read > 0) {
                    self.read_at_end = Some(read);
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
                self.failure = Some(event.get("error").cloned().unwrap_or_else(|| Value::String(event.to_string())));
                self.done = true;
            }
            Some("ping" | "content_block_stop") => {}
            // A server's own (the API adds types, and its SDKs pass over a
            // name they do not know): the caller's to read.
            _ => {
                items.push(StreamItem::Unread(event));
                return;
            }
        }
        items.extend(events.into_iter().map(StreamItem::Event));
    }

    /// Add `piece` to the field `key` of the kept block the event is about.
    fn keep(&mut self, event: &Value, key: &str, piece: &str) {
        let index = event.get("index").and_then(Value::as_u64).unwrap_or(0);
        if let Some(Value::String(text)) = self.kept.get_mut(&index).and_then(|block| block.get_mut(key)) {
            text.push_str(piece);
        }
    }

    /// Fold the buffered tail and the tool inputs into the reply.
    pub fn finish(self) -> ChatReply {
        self.finish_with_failure().0
    }

    /// [`finish`](Self::finish), and the `error` object of the stream's
    /// `error` event as it came, for a caller that says the failure in words of
    /// its own (its code, not a message that may name what was asked). The
    /// reply's `error` says it in this wire's words.
    pub fn finish_with_failure(mut self) -> (ChatReply, Option<Value>) {
        if let Some(error) = self.limit_error.take() {
            // Cut off: what came in so far is not a reply to use.
            self.reply.error = Some(error);
            return (self.reply, self.failure);
        }
        if let Some(tail) = self.buffer.finish().filter(|tail| !tail.trim().is_empty()) {
            // A last line without its newline: an event this wire does not
            // read is not handed on from here (a server's own come before the
            // reply: AI-Router's waits).
            let mut items = Vec::new();
            self.push_line(&tail, &mut items);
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
        // `message_start` knows what was read; `message_delta` what was
        // written. A server that counts what was read only at the end (one in
        // front of rows of other families) says 0 at the start and the count in
        // `message_delta`, which is then taken. Anthropic's own says the count
        // at the start, and that stays.
        let mut usage = self.input_tokens.take();
        if let Some(read) = self.read_at_end {
            let usage = usage.get_or_insert_with(|| json!({ "prompt_tokens": 0, "completion_tokens": 0 }));
            if usage.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0) == 0 {
                usage["prompt_tokens"] = json!(read);
            }
        }
        if let Some(mut usage) = usage {
            if let Some(tokens) = self.output_tokens {
                usage["completion_tokens"] = json!(tokens);
            }
            self.reply.usage = Some(usage);
        }
        (self.reply, self.failure)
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

// -------------------------------------------------------------------- calls

/// What a call to `POST /v1/messages` carries besides its body
/// ([`send_message`]). [`Default`]: nothing more, no limits, no window, no
/// drafts. Its `Debug` names the headers, never their values (a caller's may
/// carry a key).
#[derive(Clone, Default)]
pub struct MessageCall {
    /// Headers of the caller's (a server's extension, which this wire does not
    /// name). Those the wire and the HTTP client set ([`WIRE_OWN_HEADERS`]) are
    /// not sent from here.
    pub headers: HeaderMap,
    /// How long the call may go without a byte from the server: before the
    /// answer's head, between the bytes of a stream (a ping, an event of the
    /// server's own), and over the whole body of a refusal or of an answer that
    /// is not streamed, which are read at once. In a stream each byte starts it
    /// again, so a long answer, or a long wait the server tells of as it goes,
    /// is not cut. None: no such limit.
    pub idle: Option<Duration>,
    /// How long the whole call may take, its stream too. None: no limit.
    pub timeout: Option<Duration>,
    /// The window what a step read is counted against
    /// (`ReplySink::prompt_read`).
    pub window: Option<u64>,
    /// The tools whose calls get a draft as their input streams in.
    pub drafted: Drafted,
}

impl std::fmt::Debug for MessageCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { headers, idle, timeout, window, drafted } = self;
        let headers: Vec<(&str, &str)> = headers.keys().map(|name| (name.as_str(), "[redacted]")).collect();
        f.debug_struct("MessageCall")
            .field("headers", &headers)
            .field("idle", idle)
            .field("timeout", timeout)
            .field("window", window)
            .field("drafted", drafted)
            .finish()
    }
}

/// The headers a call's own ([`MessageCall::headers`]) do not take the place
/// of: the key and the API version, which the wire sets ([`request`]), and
/// those that frame the request on the wire (its length and how it is sent,
/// its body's type and encoding, the connection), which the HTTP client sets.
/// reqwest's `headers` replaces a name it is given: a caller's `x-api-key`
/// would take the row's key's place, a `content-length` cut the body short, a
/// `content-type` change its type.
pub const WIRE_OWN_HEADERS: [&str; 13] = [
    "x-api-key",
    "anthropic-version",
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "te",
    "trailer",
    "upgrade",
    "content-type",
    "content-encoding",
    "accept-encoding",
];

/// A message's answer: the reply, and the head it came with (where a server's
/// extension can say more, as which of its rows answered).
#[derive(Debug, Default)]
pub struct MessageAnswer {
    pub reply: ChatReply,
    /// Empty when the call was stopped before the head came.
    pub headers: HeaderMap,
}

/// Why a message got no answer ([`send_message`]), apart, so that a caller can
/// say it in words of its own: what reqwest says of a connection names its
/// URL, and what a server says of its refusal may name what was asked.
/// [`text`](Self::text) says it in this wire's words.
#[derive(Debug)]
pub enum MessageError {
    /// The request reached no server, or got no head.
    Unreached(reqwest::Error),
    /// Nothing came for the call's `idle`.
    Silent(Duration),
    /// The server answered with a status that is not a success, and its body
    /// (at most `http::ERROR_BODY_MAX_BYTES` of it; empty when it did not come
    /// within the call's `idle`, or the call was stopped first).
    Refused { status: StatusCode, body: String },
    /// The stream broke off while it was read.
    BrokeOff(reqwest::Error),
    /// The server said in its answer that it failed: the `error` object of a
    /// stream's `error` event, or of an answer of the type `error`, as it came.
    Failed(Value),
    /// The answer could not be read (too long, not JSON, not a message): why,
    /// which can be reqwest's words (with the URL) for a body that broke off.
    Unreadable(String),
}

impl MessageError {
    /// One line the chat UI can show for a call of `model`: the server's
    /// message and what to check ([`error_text`]), and reqwest's text.
    pub fn text(&self, model: &str) -> String {
        match self {
            Self::Unreached(error) => format!("anthropic chat request failed for {model}: {error}"),
            Self::Silent(idle) => format!("anthropic chat failed for {model}: nothing came for {}", span(*idle)),
            Self::Refused { status, body } => error_text(*status, body, model),
            Self::BrokeOff(error) => format!("anthropic chat failed for {model}: {error}"),
            Self::Failed(error) => format!("anthropic chat failed for {model}: {}", error_value_message(error)),
            Self::Unreadable(why) => format!("anthropic chat failed for {model}: {why}"),
        }
    }
}

/// A length of time as a line says it: seconds, or milliseconds under one.
fn span(time: Duration) -> String {
    if time < Duration::from_secs(1) {
        format!("{} ms", time.as_millis())
    } else {
        format!("{} s", time.as_secs())
    }
}

/// `future`, given up after `idle` when there is one.
async fn within<T>(idle: Option<Duration>, future: impl Future<Output = T>) -> Result<T, MessageError> {
    match idle {
        Some(idle) => tokio::time::timeout(idle, future).await.map_err(|_| MessageError::Silent(idle)),
        None => Ok(future.await),
    }
}

/// One `POST /v1/messages` of `body` as it is ([`build_chat_body_with`]),
/// streamed when it says `"stream": true`. While streaming, the pieces go to
/// `sink` as they come, and the events this wire does not read (a server's
/// own) go to `ReplySink::other_event` in their place among them. `stop` ends
/// the call where it is, closing the connection so that the server stops:
/// before the head, an empty answer; while a whole answer is read, an empty
/// reply with its head; while a refusal is read, the refusal without its body;
/// in a stream, the reply so far. The reply's thoughts are not bound to a row
/// yet: the caller knows which row made them ([`bind_blocks`]).
pub async fn send_message(
    http: &reqwest::Client,
    endpoint: &Endpoint,
    body: &Value,
    call: &MessageCall,
    sink: &mut impl ReplySink,
    stop: impl Future<Output = ()>,
) -> Result<MessageAnswer, MessageError> {
    tokio::pin!(stop);
    let mut headers = call.headers.clone();
    for name in WIRE_OWN_HEADERS {
        headers.remove(name);
    }
    let mut request = request(http, reqwest::Method::POST, endpoint, "messages").headers(headers).json(body);
    if let Some(timeout) = call.timeout {
        request = request.timeout(timeout);
    }
    let response = tokio::select! {
        sent = within(call.idle, request.send()) => sent?.map_err(MessageError::Unreached)?,
        _ = &mut stop => return Ok(MessageAnswer::default()),
    };
    let status = response.status();
    if !status.is_success() {
        // The status says it; the body, read at once, says more when it comes.
        let body = tokio::select! {
            body = within(call.idle, crate::http::read_error_body(response)) => body.unwrap_or_default(),
            _ = &mut stop => String::new(),
        };
        return Err(MessageError::Refused { status, body });
    }
    let headers = response.headers().clone();
    if body.get("stream").and_then(Value::as_bool) != Some(true) {
        let text = tokio::select! {
            text = within(call.idle, crate::http::read_text_capped(response, crate::http::AI_RESPONSE_MAX_BYTES)) => text?.map_err(MessageError::Unreadable)?,
            _ = &mut stop => return Ok(MessageAnswer { reply: ChatReply::default(), headers }),
        };
        let payload: Value = serde_json::from_str(&text).map_err(|error| MessageError::Unreadable(format!("invalid JSON: {error}")))?;
        if payload.get("type").and_then(Value::as_str) == Some("error") {
            return Err(MessageError::Failed(payload.get("error").cloned().unwrap_or_else(|| Value::String(payload.to_string()))));
        }
        let reply = parse_non_stream(&payload).map_err(MessageError::Unreadable)?;
        return Ok(MessageAnswer { reply, headers });
    }
    let mut accumulator = StreamAccumulator::drafting(call.drafted.clone());
    let mut bytes = response.bytes_stream();
    let mut sent_content_len = 0usize;
    loop {
        let item = tokio::select! {
            item = within(call.idle, bytes.next()) => item?,
            _ = &mut stop => None,
        };
        let Some(item) = item else { break };
        let chunk = item.map_err(MessageError::BrokeOff)?;
        for item in accumulator.read(&chunk) {
            match item {
                StreamItem::Event(StreamEvent::Content(text)) => {
                    sent_content_len += text.len();
                    sink.content(&text).await;
                }
                StreamItem::Event(StreamEvent::Reasoning(text)) => sink.thinking(&text).await,
                StreamItem::Event(StreamEvent::ToolDraft(draft)) => sink.tool_draft(&draft).await,
                StreamItem::Event(StreamEvent::PromptRead(prompt_tokens)) => {
                    sink.prompt_read(ContextUsage { prompt_tokens, completion_tokens: 0, context_length: call.window }).await
                }
                StreamItem::Event(StreamEvent::Done) => {}
                StreamItem::Unread(event) => sink.other_event(&event).await,
            }
        }
        if accumulator.is_done() {
            break;
        }
    }
    let (mut reply, failure) = accumulator.finish_with_failure();
    if let Some(error) = reply.error.take() {
        // An error event, or a stream cut off at a limit.
        return Err(match failure {
            Some(failure) => MessageError::Failed(failure),
            None => MessageError::Unreadable(error),
        });
    }
    // A last line cut off before its newline is applied by `finish` without
    // its delta being handed back; the tail must not be lost on screen.
    if let Some(tail) = reply.content.get(sent_content_len..).filter(|tail| !tail.is_empty()) {
        sink.content(tail).await;
    }
    Ok(MessageAnswer { reply, headers })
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

/// The most pages of Anthropic's model list that are read: a page is up to
/// 1000 models, so this is past any list, and ends a server that says
/// `has_more` for ever.
const MODEL_LIST_MAX_PAGES: usize = 20;

/// Every model of `GET /v1/models`, a page of up to 1000 at a time (`limit`,
/// the API's most) and the next from `after_id` the last page's `last_id`
/// until `has_more` is false. The list is at most
/// [`crate::http::MODEL_LIST_MAX_MODELS`] long; a server that sends
/// `has_more` without an id to go on from, or the same one twice, has its list
/// taken as it is.
pub async fn list_models(client: &reqwest::Client, endpoint: &Endpoint) -> Result<Vec<crate::llm::ListedModel>, crate::http::ListFailure> {
    let mut models: Vec<crate::llm::ListedModel> = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MODEL_LIST_MAX_PAGES {
        let mut builder = request(client, reqwest::Method::GET, endpoint, "models").query(&[("limit", "1000")]);
        if let Some(after) = &after {
            builder = builder.query(&[("after_id", after.as_str())]);
        }
        let page = crate::http::get_model_list(builder).await?;
        for model in listed_models(&page) {
            if !models.iter().any(|known| known.id == model.id) {
                models.push(model);
            }
        }
        models.truncate(crate::http::MODEL_LIST_MAX_MODELS);
        let next = page.get("last_id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_string);
        if page.get("has_more").and_then(Value::as_bool) != Some(true) || next.is_none() || next == after || models.len() >= crate::http::MODEL_LIST_MAX_MODELS {
            break;
        }
        after = next;
    }
    Ok(models)
}

/// The models of one page of `GET /v1/models` (`data[].id`), with what each
/// entry says of its window and images ([`crate::model_list`]); the API says
/// nothing of a model being loaded.
pub fn listed_models(page: &Value) -> Vec<crate::llm::ListedModel> {
    page.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(Value::as_str).map(str::trim).filter(|id| !id.is_empty())?;
            Some(crate::llm::ListedModel { id: id.to_string(), loaded: None, facts: crate::model_list::facts_of(entry) })
        })
        .collect()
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
    let model = body.get("model").and_then(Value::as_str).unwrap_or("");
    let call = MessageCall { timeout: Some(timeout), ..Default::default() };
    match send_message(client, endpoint, body, &call, &mut (), std::future::pending()).await {
        Ok(answer) => Ok(answer.reply),
        Err(error) => Err(error.text(model)),
    }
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
        let mut accumulator = StreamAccumulator::drafting(Drafted::of(["write_file"]));
        let mut events = accumulator.push(line(json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "write_file", "input": {}}})).as_bytes());
        for fragment in ["{\"path\":\"/n.md\",\"content\":\"a\\nb", "\\nc\\n"] {
            events.extend(accumulator.push(line(json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": fragment}})).as_bytes()));
        }
        let drafts: Vec<_> = events.into_iter().filter_map(|event| match event { StreamEvent::ToolDraft(draft) => Some(draft), _ => None }).collect();
        assert_eq!(drafts.len(), 2);
        assert_eq!((drafts[0].index, drafts[0].lines, drafts[0].target.as_deref()), (1, 1, Some("/n.md")));
        assert_eq!(drafts[1].lines, 3);

        let tools = convert_tools_with(
            &[
                json!({"type": "function", "function": {"name": "write_file", "parameters": {"type": "object"}}}),
                json!({"type": "function", "function": {"name": "read_file", "parameters": {"type": "object"}}}),
            ],
            &Drafted::of(["write_file"]),
        );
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

    /// The row that says it the older way (`budget_tokens`, which llama-server's
    /// `/v1/messages` reads where it ignores `adaptive`): on is `enabled` with a
    /// budget from the depth, under the body's `max_tokens`; off is `disabled`.
    #[test]
    fn a_budget_row_sends_enabled_with_a_budget_under_max_tokens() {
        use ai_contract::thinking::ThinkingLevel::{High, Max, Minimal};
        let wire = Some(ThinkingWire::BudgetTokens);
        let body = |mode, max_tokens: Option<u64>| {
            let mut body = json!({"max_tokens": max_tokens.unwrap_or(DEFAULT_MAX_TOKENS)});
            apply_thinking(&mut body, mode, wire);
            body
        };
        assert_eq!(body(ThinkingMode::On(Some(High)), None)["thinking"], json!({"type": "enabled", "budget_tokens": 8192}));
        assert_eq!(body(ThinkingMode::On(Some(Minimal)), None)["thinking"], json!({"type": "enabled", "budget_tokens": 1024}));
        assert_eq!(body(ThinkingMode::On(None), None)["thinking"], json!({"type": "enabled", "budget_tokens": DEFAULT_BUDGET_TOKENS}), "the API asks for a budget");
        assert!(body(ThinkingMode::On(Some(High)), None).get("output_config").is_none(), "the depth is the budget, not an effort");
        assert!(body(ThinkingMode::On(Some(Max)), None)["thinking"]["budget_tokens"].as_u64().unwrap() < DEFAULT_MAX_TOKENS);
        assert_eq!(body(ThinkingMode::On(Some(Max)), Some(4000))["thinking"]["budget_tokens"], 3999, "less than max_tokens");
        assert!(body(ThinkingMode::On(Some(High)), Some(1000)).get("thinking").is_none(), "no room for the smallest budget");
        assert_eq!(body(ThinkingMode::Off, None)["thinking"], json!({"type": "disabled"}));
        assert!(body(ThinkingMode::Unsent, None).get("thinking").is_none());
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

    /// The rows that take the system messages in their place: the Claude API
    /// itself (its `base_url` with or without `/v1`), of a model the feature's
    /// document names. Not Claude Sonnet 5, not a model it does not name, not a
    /// server that speaks the API as another's or a gateway in front of it.
    #[test]
    fn the_claude_api_of_a_model_that_has_them_takes_system_messages_in_place() {
        for model in SYSTEM_MESSAGE_MODELS {
            assert!(takes_system_messages("https://api.anthropic.com", model), "{model}");
        }
        for url in ["https://api.anthropic.com/", "https://api.anthropic.com/v1", "https://API.anthropic.com/v1/", " https://api.anthropic.com "] {
            assert!(takes_system_messages(url, "claude-opus-5-5"), "{url}");
        }
        for model in ["claude-sonnet-5", "claude-sonnet-4-6", "claude-opus-4-7", "claude-opus-5-5-x", "claude-opus", "", "CLAUDE-OPUS-5-5"] {
            assert!(!takes_system_messages("https://api.anthropic.com", model), "{model}");
        }
        for url in [
            "http://api.anthropic.com",
            "https://api.anthropic.com:8443",
            "https://api.anthropic.com/anthropic",
            "https://api.anthropic.com/v1/messages",
            "https://api.anthropic.com/?x=1",
            "https://user@api.anthropic.com",
            "https://api.anthropic.com.example.com",
            "https://gw.example.com/anthropic",
            "http://127.0.0.1:28190",
            "not a url",
        ] {
            assert!(!takes_system_messages(url, "claude-opus-5-5"), "{url}");
        }
    }

    /// A conversation with its system messages where the API takes them and
    /// where it does not, as a caller's loop builds it: a thought of an
    /// earlier step on each assistant message, under the request's mark.
    fn conversation_with_system_messages(mark: &str) -> Vec<Value> {
        let thought = |name: &str, more: Value| json!({"mark": mark, "content": [{"type": "thinking", "thinking": name, "signature": format!("sig-{name}")}, more]});
        let note = |text: &str| json!({"role": "system", "content": text});
        let scoped = |text: &str| json!({"role": "system", "content": text, "clear_at": CLEARED_AT_NEXT_USER});
        vec![
            note("top"),
            note("lead"),
            json!({"role": "user", "content": "q1"}),
            note("after q1"),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "toolu_1", "function": {"name": "look", "arguments": {}}}], WIRE_BLOCKS: thought("t1", json!({"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}}))}),
            json!({"role": "tool", "tool_call_id": "toolu_1", "content": "r1"}),
            scoped("remind 1"),
            json!({"role": "assistant", "content": "a2", WIRE_BLOCKS: thought("t2", json!({"type": "text", "text": "a2"}))}),
            json!({"role": "user", "content": "q2"}),
            json!({"role": "assistant", "content": "a3", WIRE_BLOCKS: thought("t3", json!({"type": "text", "text": "a3"}))}),
            note("after a3"),
            scoped("before q3"),
            json!({"role": "user", "content": "q3"}),
            note("between q3 and q4"),
            json!({"role": "user", "content": "q4"}),
            json!({"role": "assistant", "content": "a4", WIRE_BLOCKS: thought("t4", json!({"type": "text", "text": "a4"}))}),
            json!({"role": "user", "content": "q5"}),
            scoped("last"),
        ]
    }

    /// In their place: those before the first message joined to `system`, each
    /// later one a message of its own where the API takes one (right after a
    /// user message, before an assistant one or last), a turn-scoped one with
    /// its `clear_at`. One after an assistant message, or right before a user
    /// one, waits past the user messages that follow; one of those that is
    /// turn-scoped is said no more and is left out. Joined, they are all in
    /// `system`, as before.
    #[test]
    fn system_messages_go_in_their_place_where_the_api_takes_them() {
        let mark = binding_mark(None, "row");
        let messages = conversation_with_system_messages(&mark);
        let (system, sent) = convert_messages_as(&messages, &mark, SystemMessages::InPlace);
        assert_eq!(system.as_deref(), Some("top\n\nlead"));
        let note = |text: &str| json!({"role": "system", "content": text});
        let scoped = |text: &str| json!({"role": "system", "content": text, "clear_at": CLEARED_AT_NEXT_USER});
        let thought = |name: &str, more: Value| json!({"role": "assistant", "content": [{"type": "thinking", "thinking": name, "signature": format!("sig-{name}")}, more]});
        assert_eq!(
            sent,
            vec![
                json!({"role": "user", "content": [text_block("q1")]}),
                note("after q1"),
                thought("t1", json!({"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}})),
                json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "r1"}]}),
                scoped("remind 1"),
                thought("t2", json!({"type": "text", "text": "a2"})),
                json!({"role": "user", "content": [text_block("q2")]}),
                thought("t3", json!({"type": "text", "text": "a3"})),
                json!({"role": "user", "content": [text_block("q3"), text_block("q4")]}),
                note("after a3"),
                note("between q3 and q4"),
                thought("t4", json!({"type": "text", "text": "a4"})),
                json!({"role": "user", "content": [text_block("q5")]}),
                scoped("last"),
            ]
        );
        assert_eq!(beta_of(&json!({"messages": sent})), Some(CLEAR_AT_BETA));

        // A turn-scoped one before the first user message is cleared by it; a
        // developer message is a system one; one that says nothing is none.
        let (system, sent) = convert_messages_as(
            &[
                json!({"role": "system", "content": "x", "clear_at": CLEARED_AT_NEXT_USER}),
                json!({"role": "user", "content": "q"}),
                json!({"role": "developer", "content": "d"}),
                json!({"role": "system", "content": "  "}),
            ],
            &mark,
            SystemMessages::InPlace,
        );
        assert_eq!((system, sent.clone()), (None, vec![json!({"role": "user", "content": [text_block("q")]}), note("d")]));
        assert_eq!(beta_of(&json!({"messages": sent})), None, "no beta without a turn-scoped message");

        // Between two assistant messages (one, to the API): past the user message after them.
        let (_, sent) = convert_messages_as(
            &[
                json!({"role": "user", "content": "q"}),
                json!({"role": "assistant", "content": "a"}),
                json!({"role": "system", "content": "between"}),
                json!({"role": "assistant", "content": "b"}),
                json!({"role": "user", "content": "r"}),
            ],
            &mark,
            SystemMessages::InPlace,
        );
        assert_eq!(
            sent,
            vec![
                json!({"role": "user", "content": [text_block("q")]}),
                json!({"role": "assistant", "content": [text_block("a"), text_block("b")]}),
                json!({"role": "user", "content": [text_block("r")]}),
                note("between"),
            ]
        );

        // Joined: every one that says something in `system`, `clear_at` or not, in order.
        let (system, sent) = convert_messages_as(&messages, &mark, SystemMessages::Joined);
        assert_eq!(system.as_deref(), Some("top\n\nlead\n\nafter q1\n\nremind 1\n\nafter a3\n\nbefore q3\n\nbetween q3 and q4\n\nlast"));
        assert!(sent.iter().all(|message| message["role"] != "system"));
        assert_eq!(convert_messages(&messages, &mark), (system, sent));
    }

    /// What a thought was made after is sent again as it was: for each
    /// assistant message, the request it answered (the conversation up to it)
    /// is sent as the start of the request that sends it back, `system` and
    /// all, whatever comes after. Joined, a system message said after a
    /// thought changes the `system` it was made under.
    #[test]
    fn what_came_before_a_thought_is_sent_again_as_it_was() {
        let mark = binding_mark(None, "row");
        let messages = conversation_with_system_messages(&mark);
        let replies: Vec<usize> = messages.iter().enumerate().filter(|(_, message)| message["role"] == "assistant").map(|(at, _)| at).collect();
        assert_eq!(replies.len(), 4);
        let held = |place: SystemMessages| {
            let (system, sent) = convert_messages_as(&messages, &mark, place);
            replies.iter().all(|reply| {
                let (then_system, then) = convert_messages_as(&messages[..*reply], &mark, place);
                then_system == system && sent.starts_with(&then) && sent[then.len()]["role"] == "assistant" && is_thinking_block(&sent[then.len()]["content"][0])
            })
        };
        assert!(held(SystemMessages::InPlace));
        assert!(!held(SystemMessages::Joined));
    }

    /// The tools drafted are the caller's: its own get a draft as their input
    /// streams in and are asked to stream it; the others are not. The calls
    /// that take no set draft none.
    #[test]
    fn a_caller_names_the_tools_it_drafts() {
        let line = |value: Value| format!("data: {value}\n\n");
        let drafts = |mut accumulator: StreamAccumulator| {
            let mut tools = Vec::new();
            for (index, name) in [(0, "save_note"), (1, "write_file")] {
                accumulator.push(line(json!({"type": "content_block_start", "index": index, "content_block": {"type": "tool_use", "id": format!("t{index}"), "name": name}})).as_bytes());
                for event in accumulator.push(line(json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": "{\"content\":\"a\\nb\"}"}})).as_bytes()) {
                    if let StreamEvent::ToolDraft(draft) = event {
                        tools.push(draft.tool);
                    }
                }
            }
            assert_eq!(accumulator.finish().tool_calls.len(), 2, "the calls are read the same");
            tools
        };
        assert_eq!(drafts(StreamAccumulator::drafting(Drafted::of(["save_note"]))), ["save_note"]);
        assert!(drafts(StreamAccumulator::drafting(Drafted::default())).is_empty());
        assert!(drafts(StreamAccumulator::new()).is_empty(), "no set, no draft: not even a tool called write_file");

        let tools = [tool("save_note"), tool("write_file")];
        let eager = |converted: Vec<Value>| converted.iter().filter(|tool| tool.get("eager_input_streaming").is_some()).map(|tool| tool["name"].clone()).collect::<Vec<_>>();
        assert_eq!(eager(convert_tools_with(&tools, &Drafted::of(["save_note"]))), [json!("save_note")]);
        assert!(eager(convert_tools(&tools)).is_empty());
        let body = |drafted: &Drafted| build_chat_body_with(&ChatBody { model: "m", row: "r", messages: &[], tools: Some(&tools), max_tokens: None, stream: true }, drafted);
        assert_eq!(eager(body(&Drafted::of(["save_note"]))["tools"].as_array().unwrap().clone()), [json!("save_note")]);
        assert_eq!(body(&Drafted::default()), build_chat_body(&ChatBody { model: "m", row: "r", messages: &[], tools: Some(&tools), max_tokens: None, stream: true }));
    }

    /// What a step read: `message_start`'s, as Anthropic's API says it (its
    /// count in `message_delta` too changes nothing); else, from a server that
    /// says 0 at the start and counts at the end, `message_delta`'s, with what
    /// the cache served. Only a count is told before the reply.
    #[test]
    fn what_was_read_is_the_starts_else_the_ends() {
        let read = |start: Option<Value>, end: Value| {
            let mut accumulator = StreamAccumulator::new();
            let mut events = Vec::new();
            if let Some(usage) = start {
                events.extend(accumulator.push(format!("data: {}\n\n", json!({"type": "message_start", "message": {"usage": usage}})).as_bytes()));
            }
            events.extend(accumulator.push(format!("data: {}\n\n", json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": end})).as_bytes()));
            let told: Vec<_> = events.into_iter().filter(|event| matches!(event, StreamEvent::PromptRead(_))).collect();
            (told, accumulator.finish().usage)
        };
        assert_eq!(read(Some(json!({"input_tokens": 25, "output_tokens": 1})), json!({"input_tokens": 30, "output_tokens": 42})), (vec![StreamEvent::PromptRead(25)], Some(json!({"prompt_tokens": 25, "completion_tokens": 42}))));
        assert_eq!(read(Some(json!({"input_tokens": 25})), json!({"output_tokens": 42})), (vec![StreamEvent::PromptRead(25)], Some(json!({"prompt_tokens": 25, "completion_tokens": 42}))));
        assert_eq!(read(Some(json!({"input_tokens": 0, "output_tokens": 1})), json!({"input_tokens": 40, "cache_read_input_tokens": 2, "output_tokens": 3})), (vec![], Some(json!({"prompt_tokens": 42, "completion_tokens": 3}))));
        assert_eq!(read(None, json!({"input_tokens": 7, "output_tokens": 3})), (vec![], Some(json!({"prompt_tokens": 7, "completion_tokens": 3}))));
        assert_eq!(read(Some(json!({"input_tokens": 0, "output_tokens": 1})), json!({"output_tokens": 3})), (vec![], Some(json!({"prompt_tokens": 0, "completion_tokens": 3}))), "0 when nothing says more");
        assert_eq!(read(None, json!({"output_tokens": 3})), (vec![], None), "no count is made up");
    }

    /// What a test's server keeps of a request: its headers and its body.
    type Seen = std::sync::Arc<std::sync::Mutex<Vec<(axum::http::HeaderMap, Value)>>>;

    /// A server of `POST /v1/messages` that keeps what it is sent and answers
    /// `status`, with `head` and the body in `pieces` (each after its pause).
    async fn answering(status: u16, head: &'static [(&'static str, &'static str)], pieces: Vec<(u64, String)>) -> (String, Seen) {
        let seen = Seen::default();
        let kept = seen.clone();
        let app = axum::Router::new().route(
            "/v1/messages",
            axum::routing::post(move |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| {
                let (kept, pieces) = (kept.clone(), pieces.clone());
                async move {
                    kept.lock().unwrap().push((headers, body));
                    let pieces = futures::stream::iter(pieces).then(|(pause, piece)| async move {
                        tokio::time::sleep(Duration::from_millis(pause)).await;
                        Ok::<_, std::convert::Infallible>(bytes::Bytes::from(piece))
                    });
                    let mut response = axum::response::Response::builder().status(status);
                    for (name, value) in head {
                        response = response.header(*name, *value);
                    }
                    response.body(axum::body::Body::from_stream(pieces)).unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, seen)
    }

    /// What reaches a sink, in order.
    #[derive(Default)]
    struct Heard(Vec<String>);

    impl ReplySink for Heard {
        async fn content(&mut self, text: &str) {
            self.0.push(format!("text {text}"));
        }
        async fn thinking(&mut self, text: &str) {
            self.0.push(format!("thought {text}"));
        }
        async fn tool_draft(&mut self, draft: &crate::tool_draft::ToolDraft) {
            self.0.push(format!("draft {} {}", draft.tool, draft.lines));
        }
        async fn prompt_read(&mut self, usage: ContextUsage) {
            self.0.push(format!("read {} of {:?}", usage.prompt_tokens, usage.context_length));
        }
        async fn other_event(&mut self, event: &Value) {
            self.0.push(format!("event {event}"));
        }
    }

    fn event(name: &str, data: Value) -> String {
        format!("event: {name}\ndata: {data}\n\n")
    }

    /// A stream as AI-Router answers it (the harness's `FakeRouter`,
    /// chat-product-split-c2a-2026-11-08.md): its waits before the first piece,
    /// 0 read at the start and the count in `message_delta`. `start`: what
    /// `message_start` says was read (Anthropic's own says the count).
    fn routers_stream(start: u64) -> Vec<String> {
        vec![
            event("ai_router_wait", json!({"type": "ai_router_wait", "ahead": 1, "done": false})),
            event("ai_router_wait", json!({"type": "ai_router_wait", "ahead": 0, "done": true})),
            [
                event("message_start", json!({"type": "message_start", "message": {"usage": {"input_tokens": start, "output_tokens": 1}}})),
                event("ping", json!({"type": "ping"})),
                event("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}})),
                event("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "考える"}})),
                event("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "sig"}})),
                event("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
                event("content_block_start", json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})),
                event("content_block_delta", json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "書きます"}})),
                event("content_block_stop", json!({"type": "content_block_stop", "index": 1})),
                event("content_block_start", json!({"type": "content_block_start", "index": 2, "content_block": {"type": "tool_use", "id": "t1", "name": "save_note", "input": {}}})),
                event("content_block_delta", json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{\"path\": \"a.md\", \"content\": \"x\\ny\"}"}})),
                event("content_block_stop", json!({"type": "content_block_stop", "index": 2})),
                event("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"input_tokens": 42, "output_tokens": 2}})),
                event("message_stop", json!({"type": "message_stop"})),
            ]
            .concat(),
        ]
    }

    /// A caller with headers of its own (AI-Router's extensions, which the
    /// wire does not name) is sent with them and its user's id, the key and the
    /// version staying the wire's; it reads what the server adds (the row that
    /// answered, in the head; the waits, as events among the pieces), and what
    /// was read from `message_delta`.
    #[tokio::test]
    async fn a_message_goes_with_the_callers_headers_and_comes_back_whole() {
        let (url, seen) = answering(200, &[("content-type", "text/event-stream"), ("x-ai-row", "gemma-b")], routers_stream(0).into_iter().map(|piece| (0, piece)).collect()).await;
        let mut headers = HeaderMap::new();
        headers.insert("x-ai-priority", "user_job".parse().unwrap());
        headers.insert("x-ai-wait-events", "1".parse().unwrap());
        headers.insert("x-api-key", "not-the-rows".parse().unwrap());
        headers.insert("anthropic-version", "1999-01-01".parse().unwrap());
        // What frames the request is the client's: a body of another type, or cut at 3 bytes, is not sent.
        headers.insert("content-type", "text/plain".parse().unwrap());
        headers.insert("content-length", "3".parse().unwrap());
        let call = MessageCall { headers, window: Some(8192), drafted: Drafted::of(["save_note"]), ..Default::default() };
        let shown = format!("{call:?}");
        assert!(shown.contains("x-ai-priority") && shown.contains("[redacted]") && !shown.contains("not-the-rows") && !shown.contains("user_job"), "{shown}");
        let tools = [tool("save_note")];
        let mut body = build_chat_body_with(&ChatBody { model: "gemma", row: "gemma-a", messages: &[json!({"role": "user", "content": "x"})], tools: Some(&tools), max_tokens: None, stream: true }, &call.drafted);
        apply_user(&mut body, Some("さくら"));
        let mut heard = Heard::default();
        let answer = send_message(&reqwest::Client::new(), &endpoint(&url), &body, &call, &mut heard, std::future::pending()).await.unwrap();

        let (sent_headers, sent) = seen.lock().unwrap().pop().unwrap();
        assert_eq!((&sent_headers["x-ai-priority"], &sent_headers["x-ai-wait-events"]), (&"user_job".parse::<axum::http::HeaderValue>().unwrap(), &"1".parse::<axum::http::HeaderValue>().unwrap()));
        assert_eq!(sent_headers.get_all("x-api-key").iter().collect::<Vec<_>>(), ["k"], "the row's key alone");
        assert_eq!(sent_headers.get_all("anthropic-version").iter().collect::<Vec<_>>(), [API_VERSION]);
        assert_eq!(sent_headers["content-type"], "application/json");
        assert_eq!(sent["metadata"], json!({"user_id": "さくら"}), "the whole body came, as JSON");
        assert_eq!(sent["tools"][0]["eager_input_streaming"], true);

        assert_eq!(answer.headers["x-ai-row"], "gemma-b");
        assert_eq!(
            heard.0,
            [
                r#"event {"ahead":1,"done":false,"type":"ai_router_wait"}"#,
                r#"event {"ahead":0,"done":true,"type":"ai_router_wait"}"#,
                "thought 考える",
                "text 書きます",
                "draft save_note 1",
            ],
            "the waits in their place, no count of 0 before the reply, no ping"
        );
        let reply = crate::llm::AssistantReply::from_wire(answer.reply, call.window);
        assert_eq!(reply.usage, Some(ContextUsage { prompt_tokens: 42, completion_tokens: 2, context_length: Some(8192) }));
        assert_eq!((reply.content.as_str(), reply.thinking.as_str(), reply.tool_calls[0].name.as_str()), ("書きます", "考える", "save_note"));

        // Anthropic's own form, the same stream with the count at the start: the
        // same reply, and the count told before it.
        let (url, _) = answering(200, &[("content-type", "text/event-stream")], routers_stream(42).split_off(2).into_iter().map(|piece| (0, piece)).collect()).await;
        let mut heard = Heard::default();
        let answer = send_message(&reqwest::Client::new(), &endpoint(&url), &body, &call, &mut heard, std::future::pending()).await.unwrap();
        assert_eq!(heard.0, ["read 42 of Some(8192)", "thought 考える", "text 書きます", "draft save_note 1"]);
        assert!(answer.headers.get("x-ai-row").is_none());
        // (The waits are lines of the stream: they count among its chunks.)
        let own = crate::llm::AssistantReply { raw_chunk_count: reply.raw_chunk_count, ..crate::llm::AssistantReply::from_wire(answer.reply, call.window) };
        assert_eq!(format!("{own:?}"), format!("{reply:?}"));

        // No user: no `metadata`.
        let mut plain = json!({"model": "m"});
        apply_user(&mut plain, None);
        assert_eq!(plain, json!({"model": "m"}));
    }

    /// A server may wait long while it says something (a wait told every 100
    /// ms for 600 ms, under an idle of 300 ms), and not while it says nothing:
    /// before the head, or between the pieces. A stop before the head ends the
    /// call with nothing.
    #[tokio::test]
    async fn a_call_waits_while_the_server_says_something_and_not_longer() {
        let idle = Duration::from_millis(300);
        let call = MessageCall { idle: Some(idle), ..Default::default() };
        let body = json!({"model": "m", "messages": [], "stream": true});
        let send = |url: String, stop: std::pin::Pin<Box<dyn Future<Output = ()> + Send>>| {
            let call = call.clone();
            let body = body.clone();
            async move { send_message(&reqwest::Client::new(), &endpoint(&url), &body, &call, &mut Heard::default(), stop).await }
        };
        let stream = routers_stream(0);
        let mut waiting: Vec<(u64, String)> = (0..6).map(|ahead| (100, event("ai_router_wait", json!({"type": "ai_router_wait", "ahead": 6 - ahead, "done": false})))).collect();
        waiting.push((100, stream[2].clone()));
        let (url, _) = answering(200, &[("content-type", "text/event-stream")], waiting).await;
        let answer = send(url, Box::pin(std::future::pending())).await.unwrap();
        assert_eq!(answer.reply.content, "書きます");

        let (url, _) = answering(200, &[("content-type", "text/event-stream")], vec![(0, stream[0].clone()), (800, stream[2].clone())]).await;
        assert!(matches!(send(url, Box::pin(std::future::pending())).await, Err(MessageError::Silent(after)) if after == idle), "silent between the pieces");

        let slow_head = axum::Router::new().route(
            "/v1/messages",
            axum::routing::post(|| async {
                tokio::time::sleep(Duration::from_millis(800)).await;
                "{}"
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, slow_head).await.unwrap() });
        assert!(matches!(send(url.clone(), Box::pin(std::future::pending())).await, Err(MessageError::Silent(_))), "silent before the head");
        let stopped = send(url, Box::pin(tokio::time::sleep(Duration::from_millis(50)))).await.unwrap();
        assert!(stopped.reply.content.is_empty() && stopped.headers.is_empty(), "a stop before the head");
        assert_eq!(MessageError::Silent(idle).text("m"), "anthropic chat failed for m: nothing came for 300 ms");
        assert_eq!(MessageError::Silent(Duration::from_secs(900)).text("m"), "anthropic chat failed for m: nothing came for 900 s");
    }

    /// What Strata is sent of thinking: the depth as `output_config.effort` alone
    /// (no `adaptive`), none as `disabled`, and a budget in the depth's own band
    /// (Strata reads under 2K as low, under 8K as medium, beyond as high).
    #[test]
    fn strata_is_told_the_depth_alone_or_a_budget_in_its_band() {
        use ai_contract::thinking::ThinkingLevel::*;
        let said = |mode, wire| {
            let mut body = json!({"model": "m", "max_tokens": 16384});
            apply_thinking_strata(&mut body, mode, wire);
            body.as_object().unwrap().iter().filter(|(key, _)| *key != "model" && *key != "max_tokens").map(|(key, value)| (key.clone(), value.clone())).collect::<std::collections::BTreeMap<_, _>>()
        };
        assert_eq!(said(ThinkingMode::On(Some(Low)), None), [("output_config".to_string(), json!({"effort": "low"}))].into());
        assert_eq!(said(ThinkingMode::On(Some(High)), Some(ThinkingWire::Disabled)), [("output_config".to_string(), json!({"effort": "high"}))].into());
        assert!(said(ThinkingMode::On(None), None).is_empty(), "no depth: the model's own");
        assert!(said(ThinkingMode::Unsent, None).is_empty());
        for wire in [None, Some(ThinkingWire::Disabled), Some(ThinkingWire::BudgetTokens)] {
            assert_eq!(said(ThinkingMode::Off, wire), [("thinking".to_string(), json!({"type": "disabled"}))].into());
        }
        let budget = |level| said(ThinkingMode::On(Some(level)), Some(ThinkingWire::BudgetTokens))["thinking"]["budget_tokens"].as_u64().unwrap();
        // The band Strata reads: under 2048 is low, under 8192 is medium, from 8192 high.
        assert!(budget(Low) < 2048 && (2048..8192).contains(&budget(Medium)) && budget(High) >= 8192);
        assert_eq!(said(ThinkingMode::On(Some(High)), Some(ThinkingWire::BudgetTokens))["thinking"]["type"], "enabled");
        let mut not_a_request = json!("x");
        apply_thinking_strata(&mut not_a_request, ThinkingMode::Off, None);
        assert_eq!(not_a_request, json!("x"));
    }

    /// The body of a refusal, and of an answer that is not streamed, is read
    /// at once, under the call's `idle` and its stop: a server that sends the
    /// head and then holds the body back (3 s here) keeps the call no longer.
    /// A refusal is still said, without its body.
    #[tokio::test]
    async fn a_body_held_back_keeps_the_call_no_longer_than_its_idle_or_its_stop() {
        let refusal = r#"{"type":"error","error":{"type":"overloaded_error","code":"rows_busy"}}"#.to_string();
        let whole = json!({"type": "message", "content": [{"type": "text", "text": "late"}], "usage": {"input_tokens": 1, "output_tokens": 1}}).to_string();
        let (refusing, _) = answering(503, &[("content-type", "application/json")], vec![(3000, refusal)]).await;
        let (answering_late, _) = answering(200, &[("content-type", "application/json"), ("x-ai-row", "gemma-a")], vec![(3000, whole)]).await;
        let body = json!({"model": "m", "messages": []});
        let send = |url: &str, idle: Option<Duration>, stop: std::pin::Pin<Box<dyn Future<Output = ()> + Send>>| {
            let (url, body) = (url.to_string(), body.clone());
            async move {
                let started = std::time::Instant::now();
                let call = MessageCall { idle, ..Default::default() };
                let sent = send_message(&reqwest::Client::new(), &endpoint(&url), &body, &call, &mut (), stop).await;
                assert!(started.elapsed() < Duration::from_millis(1500), "the call waited {:?}", started.elapsed());
                sent
            }
        };
        let idle = Some(Duration::from_millis(300));
        let soon = || Box::pin(tokio::time::sleep(Duration::from_millis(300))) as std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;
        let never = || Box::pin(std::future::pending()) as std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;

        for refused in [send(&refusing, idle, never()).await, send(&refusing, None, soon()).await] {
            assert!(matches!(&refused, Err(MessageError::Refused { status, body }) if *status == StatusCode::SERVICE_UNAVAILABLE && body.is_empty()), "{refused:?}");
        }
        assert!(matches!(send(&answering_late, idle, never()).await, Err(MessageError::Silent(_))));
        let stopped = send(&answering_late, None, soon()).await.unwrap();
        assert!(stopped.reply.content.is_empty() && stopped.headers.contains_key("x-ai-row"), "a stop while the answer is read: nothing of it, and its head");
    }

    /// A body of another shape than this API's is left as it is, and does not
    /// stop the process: a `metadata` that is not an object is replaced, a
    /// body that is not an object is not a request.
    #[test]
    fn a_body_of_another_shape_is_left_alone() {
        let mut odd = json!({"model": "m", "metadata": "x"});
        apply_user(&mut odd, Some("u"));
        assert_eq!(odd["metadata"], json!({"user_id": "u"}));
        let mut kept = json!({"metadata": {"other": 1}});
        apply_user(&mut kept, Some("u"));
        assert_eq!(kept["metadata"], json!({"other": 1, "user_id": "u"}));
        for mut not_a_request in [json!("text"), json!([1]), Value::Null] {
            let before = not_a_request.clone();
            apply_user(&mut not_a_request, Some("u"));
            apply_thinking(&mut not_a_request, ThinkingMode::On(Some(ai_contract::thinking::ThinkingLevel::High)), None);
            apply_thinking(&mut not_a_request, ThinkingMode::Off, None);
            crate::openai_compat::apply_thinking(&mut not_a_request, ThinkingMode::Off, None);
            crate::openai_compat::apply_thinking(&mut not_a_request, ThinkingMode::On(None), Some(ThinkingWire::ChatTemplateKwargs));
            assert_eq!(not_a_request, before);
        }
    }

    /// Why a call failed comes apart, so that a caller can say it in words of
    /// its own (a code, without an address or the server's message): the
    /// refusal's status and body, the error event's or answer's `error` as it
    /// came, a server nowhere. The wire's own line says what it always said.
    #[tokio::test]
    async fn a_failure_comes_apart() {
        let client = reqwest::Client::new();
        let stream = json!({"model": "m", "messages": [], "stream": true});
        let whole = json!({"model": "m", "messages": []});
        let send = |url: String, body: Value| {
            let client = client.clone();
            async move { send_message(&client, &endpoint(&url), &body, &MessageCall::default(), &mut (), std::future::pending()).await.unwrap_err() }
        };

        let refusal = r#"{"type":"error","error":{"type":"rate_limit_error","code":"too_many_running","message":"at http://10.0.0.1/"}}"#;
        let (url, _) = answering(429, &[("content-type", "application/json")], vec![(0, refusal.to_string())]).await;
        let error = send(url, stream.clone()).await;
        assert!(matches!(&error, MessageError::Refused { status, body } if *status == StatusCode::TOO_MANY_REQUESTS && body == refusal), "{error:?}");
        assert_eq!(error.text("m"), error_text(StatusCode::TOO_MANY_REQUESTS, refusal, "m"));

        let failed = json!({"type": "error", "error": {"type": "overloaded_error", "code": "rows_busy", "message": "busy"}});
        let (url, _) = answering(200, &[("content-type", "text/event-stream")], vec![(0, routers_stream(0)[0].clone()), (0, event("error", failed.clone()))]).await;
        let error = send(url, stream.clone()).await;
        assert!(matches!(&error, MessageError::Failed(said) if *said == failed["error"]), "{error:?}");
        assert_eq!(error.text("m"), "anthropic chat failed for m: busy");

        let (url, _) = answering(200, &[("content-type", "application/json")], vec![(0, failed.to_string())]).await;
        assert!(matches!(send(url, whole.clone()).await, MessageError::Failed(said) if said == failed["error"]));

        let (url, _) = answering(200, &[("content-type", "application/json")], vec![(0, "not json".to_string())]).await;
        assert!(matches!(send(url, whole).await, MessageError::Unreadable(_)));

        let nowhere = send("http://127.0.0.1:9".to_string(), stream).await;
        assert!(matches!(&nowhere, MessageError::Unreached(_)), "{nowhere:?}");
        assert!(nowhere.text("m").starts_with("anthropic chat request failed for m: "));
    }
}
