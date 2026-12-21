//! Anthropic's Messages API (`POST /v1/messages`) as the router speaks it: a
//! request read into a [`ChatRequest`], a reply written out whole or as the
//! `message_start` ... `message_stop` events (ai-router-2026-11-01.md
//! section 6).
//!
//! Thinking. A thinking block comes with a signature that only the row that
//! made it accepts. A reply of an Anthropic row gives its blocks as they came,
//! signatures included, and a caller that sends them back gets them to the row
//! again (`completion::attach_thinking`). A row of another family gives its
//! thoughts as a `thinking` block with an empty signature, which is shown but
//! not sent back: a block with no signature is left out of what a caller
//! returns.
//!
//! The server tool `web_search` (`web_search`). A request may declare it in
//! `tools`; the model is shown a tool of its own in its place. A reply then
//! holds the router's calls (`server_tool_use`) and their results
//! (`web_search_tool_result`) among the model's blocks, and an assistant
//! message sent back with them is read as the steps the model made: an
//! assistant message up to each run of results, a tool message for each
//! result (its text read back from `encrypted_content` before the call,
//! `web_search::open`).
//!
//! System messages. A message of role `system` among `messages` (Anthropic's
//! mid-conversation system messages) is said from its place on ([`Notes`]):
//! a row of OpenAI's family or Ollama's is sent it at that place. An Anthropic
//! row that takes them (the Claude API, a model that has them:
//! `LlmRow::takes_system_messages`) is sent each in its place too, a
//! turn-scoped one with its `clear_at` even once cleared, so the conversation
//! before a thought is sent as it was and every thought goes back. Any other
//! Anthropic row has the ones said joined to its `system`
//! (`llm_wire::anthropic_compat`), which every server of that family takes; a
//! thought goes back to it only while that `system` is what it was when the
//! thought was made, the row's signature holding for the conversation before
//! it. The request holds both until its row is chosen
//! (`ChatRequest::settle_system`).

use crate::api::ApiError;
use ai_router_client::extensions::{Draft, TOOL_DRAFT_EVENT, WAIT_EVENT};
use crate::chat_request::{
    call_id, check_tool_choice, given, image_of_data_url, invalid, level_named, random_hex, read_end_user, read_max_tokens, read_sampling, read_stop, schema_format, usage_of,
    wait_data, ChatRequest, StreamWriter,
};
use crate::web_search;
use llm_wire::anthropic_compat::CLEARED_AT_NEXT_USER;
use llm_wire::llm::{AssistantReply, ToolCall};
use llm_wire::llm_call::ToolChoice;
use ai_router_core::thinking::{ThinkingAsk, ThinkingLevel};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};

/// The text of a block list (or string): its `text` blocks joined, and its
/// images as bare base64.
fn read_blocks(content: &Value, images: &mut Vec<String>) -> Result<String, ApiError> {
    match content {
        Value::Null => Ok(String::new()),
        Value::String(text) => Ok(text.clone()),
        Value::Array(blocks) => {
            let mut texts = Vec::new();
            for block in blocks {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => texts.push(block.get("text").and_then(Value::as_str).unwrap_or("").to_string()),
                    Some("image") => images.push(image_of(block)?),
                    _ => return Err(invalid("unsupported_content")),
                }
            }
            Ok(texts.join("\n"))
        }
        _ => Err(invalid("unsupported_content")),
    }
}

fn image_of(block: &Value) -> Result<String, ApiError> {
    let source = block.get("source").ok_or_else(|| invalid("unsupported_content"))?;
    match source.get("type").and_then(Value::as_str) {
        Some("base64") => source.get("data").and_then(Value::as_str).filter(|data| !data.trim().is_empty()).map(|data| data.trim().to_string()).ok_or_else(|| invalid("unsupported_content")),
        // A `url` source is a link the router would have to fetch; a data URL is the image itself.
        Some("url") => source.get("url").and_then(Value::as_str).and_then(image_of_data_url).ok_or_else(|| invalid("unsupported_image_url")),
        _ => Err(invalid("unsupported_content")),
    }
}

/// A thinking block the router can give back: one with a signature, or a
/// redacted one.
fn is_returnable_thinking(block: &Value) -> bool {
    match block.get("type").and_then(Value::as_str) {
        Some("thinking") => block.get("signature").and_then(Value::as_str).is_some_and(|signature| !signature.is_empty()),
        Some("redacted_thinking") => true,
        _ => false,
    }
}

fn is_thinking(block: &Value) -> bool {
    matches!(block.get("type").and_then(Value::as_str), Some("thinking" | "redacted_thinking"))
}

/// A request body read into a [`ChatRequest`].
pub fn parse(body: &Value) -> Result<ChatRequest, ApiError> {
    let model = body.get("model").and_then(Value::as_str).map(str::trim).filter(|model| !model.is_empty()).ok_or_else(|| invalid("model_missing"))?;
    let messages = body.get("messages").and_then(Value::as_array).filter(|messages| !messages.is_empty()).ok_or_else(|| invalid("messages_missing"))?;
    let mut request = ChatRequest::new(model.to_string());

    // `system` is a string or text blocks.
    let mut no_images = Vec::new();
    let system = read_blocks(body.get("system").unwrap_or(&Value::Null), &mut no_images)?;
    if !no_images.is_empty() {
        return Err(invalid("unsupported_content"));
    }
    if !system.trim().is_empty() {
        request.messages.push(json!({"role": "system", "content": system}));
    }

    let mut notes = Notes::read(messages)?;
    // System messages alone are no conversation to answer.
    if !messages.iter().any(|message| matches!(role_of(message), Some("user" | "assistant"))) {
        return Err(invalid("messages_missing"));
    }
    let mut names: HashMap<String, String> = HashMap::new();
    let mut last_assistant = None;
    // The server tool's blocks keep their order among the messages that are
    // not system ones (`web_search::History`): `turn` counts those.
    let mut turn = 0;
    for (at, message) in messages.iter().enumerate() {
        let role = role_of(message).ok_or_else(|| invalid("invalid_message"))?;
        let content = message.get("content").unwrap_or(&Value::Null);
        match role {
            "user" => {
                // A message of the caller's own starts a turn; one of only tool results goes on with it.
                let results = only_tool_results(content);
                request.searches.user(turn, results)?;
                read_user(content, &names, &mut request)?;
                notes.user(results);
                turn += 1;
            }
            "assistant" => {
                last_assistant = Some(turn);
                read_assistant(content, turn, notes.keeps_thoughts(at), &mut names, &mut request)?;
                notes.assistant(calls_tools(content));
                turn += 1;
            }
            "system" => {
                if let Some(spoken) = notes.system(request.searches.waits_for_results())? {
                    let mut message = json!({"role": "system", "content": spoken.text});
                    if spoken.turn_scoped {
                        message["clear_at"] = json!(CLEARED_AT_NEXT_USER);
                    }
                    if spoken.cleared {
                        request.in_place_only.cleared.push(request.messages.len());
                    }
                    request.messages.push(message);
                }
            }
            _ => return Err(invalid("invalid_message")),
        }
    }

    if let Some(tools) = body.get("tools").and_then(Value::as_array) {
        let mut defined = Vec::new();
        for tool in tools {
            // The server tool the router runs: the model is shown a tool of its own in its place.
            if let Some(declared) = web_search::Declared::read(tool)? {
                if request.web_search.replace(declared).is_some() {
                    return Err(invalid("invalid_web_search_tool"));
                }
                defined.push(web_search::function_tool());
                continue;
            }
            // Another tool Anthropic runs for the caller (`bash_20250124`, code
            // execution ...) has no schema here; the router runs none of them.
            let name = tool.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).ok_or_else(|| invalid("invalid_tool"))?;
            let schema = tool.get("input_schema").filter(|schema| schema.is_object()).ok_or_else(|| invalid("unsupported_tool"))?;
            let mut function = json!({"name": name, "parameters": schema});
            if let Some(description) = tool.get("description").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                function["description"] = json!(description);
            }
            defined.push(json!({"type": "function", "function": function}));
            if tool.get("eager_input_streaming").and_then(Value::as_bool) == Some(true) {
                request.drafted.push(name.to_string());
            }
        }
        // A tool of the caller's may not take the server tool's name: the model's calls would be both.
        let named_search = defined.iter().filter(|tool| tool["function"]["name"] == web_search::NAME).count();
        if request.web_search.is_some() && named_search > 1 {
            return Err(invalid("invalid_web_search_tool"));
        }
        if body.get("tool_choice").and_then(|choice| choice.get("type")).and_then(Value::as_str) != Some("none") {
            request.tools = defined;
        }
    }
    // The conversation ends at its last message that is not a system one: one
    // after it that says nothing is no turn, and one that says something is
    // refused while a call has no result (`Notes::system`).
    let last = messages.iter().rev().find(|message| role_of(message) != Some("system"));
    let then_results = last.is_some_and(|message| role_of(message) == Some("user") && only_tool_results(message.get("content").unwrap_or(&Value::Null)));
    request.searches.check_end(last_assistant, turn, then_results, request.web_search.is_some())?;

    read_options(body, &mut request)?;

    request.stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
    // Anthropic's API thinks only when asked; a row that cannot stop thinking
    // thinks anyway (`ThinkingSupport::Always`).
    let thinking = body.get("thinking").and_then(|thinking| thinking.get("type")).and_then(Value::as_str);
    request.wants_thinking = matches!(thinking, Some("enabled" | "adaptive"));
    request.ask = if request.wants_thinking { ThinkingAsk::On } else { ThinkingAsk::Off };
    // A system message's effort, once in effect, holds over the request's own.
    request.level = notes.level.or_else(|| body.get("output_config").and_then(|config| config.get("effort")).and_then(Value::as_str).and_then(level_named));
    request.end_user = read_end_user(body.get("metadata").and_then(|metadata| metadata.get("user_id")));
    Ok(request)
}

/// The fields of the call (llm-call-options-2026-11-01.md). `tool_choice` of
/// type `none` is not an option: the request then has no tools (above). A
/// forced tool is named as an OpenAI function, as `tools` was read.
fn read_options(body: &Value, request: &mut ChatRequest) -> Result<(), ApiError> {
    if let Some(tokens) = given(body, "max_tokens") {
        request.options.max_tokens = Some(read_max_tokens(tokens)?);
    }
    if let Some(temperature) = given(body, "temperature") {
        request.options.temperature = Some(read_sampling(temperature, 1.0, "invalid_temperature")?);
    }
    if let Some(top_p) = given(body, "top_p") {
        request.options.top_p = Some(read_sampling(top_p, 1.0, "invalid_top_p")?);
    }
    if let Some(stop) = given(body, "stop_sequences") {
        request.options.stop = read_stop(stop)?;
    }
    // `output_format` is the name structured outputs had before `output_config.format`.
    let format = body.get("output_config").and_then(|config| given(config, "format")).or_else(|| given(body, "output_format"));
    if let Some(format) = format {
        request.options.response_format = match format.get("type").and_then(Value::as_str) {
            Some("json_schema") => Some(schema_format(None, format.get("schema"), None)?),
            _ => return Err(invalid("unsupported_response_format")),
        };
    }
    if let Some(choice) = given(body, "tool_choice") {
        match choice.get("type").and_then(Value::as_str) {
            Some("auto" | "none") => {}
            Some("any") => request.options.tool_choice = ToolChoice::Required,
            Some("tool") => {
                let name = choice.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).ok_or_else(|| invalid("unsupported_tool_choice"))?;
                request.options.tool_choice = ToolChoice::Tool(name.to_string());
            }
            _ => return Err(invalid("unsupported_tool_choice")),
        }
    }
    check_tool_choice(request)
}

fn read_user(content: &Value, names: &HashMap<String, String>, request: &mut ChatRequest) -> Result<(), ApiError> {
    let Value::Array(blocks) = content else {
        let mut images = Vec::new();
        let text = read_blocks(content, &mut images)?;
        request.messages.push(json!({"role": "user", "content": text}));
        return Ok(());
    };
    let (mut texts, mut images): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let flush = |texts: &mut Vec<String>, images: &mut Vec<String>, request: &mut ChatRequest| {
        if texts.is_empty() && images.is_empty() {
            return;
        }
        let mut user = json!({"role": "user", "content": texts.join("\n")});
        if !images.is_empty() {
            request.has_images = true;
            user["images"] = json!(std::mem::take(images));
        }
        texts.clear();
        request.messages.push(user);
    };
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => texts.push(block.get("text").and_then(Value::as_str).unwrap_or("").to_string()),
            Some("image") => images.push(image_of(block)?),
            Some("tool_result") => {
                flush(&mut texts, &mut images, request);
                let id = block.get("tool_use_id").and_then(Value::as_str).unwrap_or("");
                let mut result_images = Vec::new();
                let mut text = read_blocks(block.get("content").unwrap_or(&Value::Null), &mut result_images)?;
                if block.get("is_error").and_then(Value::as_bool) == Some(true) {
                    text = format!("error: {text}");
                }
                let mut tool = json!({"role": "tool", "tool_call_id": id, "content": text});
                if let Some(name) = names.get(id) {
                    tool["tool_name"] = json!(name);
                }
                if !result_images.is_empty() {
                    request.has_images = true;
                    tool["images"] = json!(result_images);
                }
                request.messages.push(tool);
            }
            _ => return Err(invalid("unsupported_content")),
        }
    }
    flush(&mut texts, &mut images, request);
    Ok(())
}

/// Whether a user message is only the results of tool calls: it goes on with
/// the turn of the assistant message before it.
fn only_tool_results(content: &Value) -> bool {
    content.as_array().is_some_and(|blocks| !blocks.is_empty() && blocks.iter().all(|block| block.get("type").and_then(Value::as_str) == Some("tool_result")))
}

fn role_of(message: &Value) -> Option<&str> {
    message.get("role").and_then(Value::as_str)
}

/// Whether an assistant message calls a tool of the caller's: the caller's
/// results come next.
fn calls_tools(content: &Value) -> bool {
    content.as_array().is_some_and(|blocks| blocks.iter().any(|block| block.get("type").and_then(Value::as_str) == Some("tool_use")))
}

/// A system message of the conversation, read.
struct Note {
    at: usize,
    /// What it says; empty: nothing (a message that only sets the effort).
    text: String,
    /// `clear_at: "next_user_message"`: said only while no user message
    /// follows it.
    turn_scoped: bool,
    /// `output_config.effort`: the depth from the turn it applies to.
    effort: Option<ThinkingLevel>,
}

impl Note {
    /// `content` is a string or text blocks, as the request's `system` is.
    fn read(at: usize, message: &Value) -> Result<Self, ApiError> {
        let mut images = Vec::new();
        let text = read_blocks(message.get("content").unwrap_or(&Value::Null), &mut images)?;
        if !images.is_empty() {
            return Err(invalid("unsupported_content"));
        }
        let turn_scoped = match given(message, "clear_at").map(Value::as_str) {
            None | Some(Some("never")) => false,
            Some(Some("next_user_message")) => true,
            Some(_) => return Err(invalid("invalid_message")),
        };
        // A depth the router does not know is passed over, as the request's own is.
        let effort = message.get("output_config").and_then(|config| config.get("effort")).and_then(Value::as_str).and_then(level_named);
        let text = if text.trim().is_empty() { String::new() } else { text };
        Ok(Self { at, text, turn_scoped, effort })
    }

    /// Whether a user message follows it (`last_user`, the conversation's
    /// last), so that it is said no more.
    fn cleared_by(&self, last_user: Option<usize>) -> bool {
        self.turn_scoped && last_user.is_some_and(|user| user > self.at)
    }

    /// Whether this request says it.
    fn said(&self, last_user: Option<usize>) -> bool {
        !(self.text.is_empty() || self.cleared_by(last_user))
    }
}

/// What came last before a system message, of the messages that are not.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Nothing,
    /// A user message with new input (more than tool results).
    Input,
    /// A user message of tool results alone.
    Results,
    Assistant,
    /// An assistant message that calls a tool of the caller's.
    Calls,
}

/// The system messages of a conversation and what they change, as Anthropic's
/// document of mid-conversation system messages has them. A message is said
/// from its place on; one that is `turn_scoped` stops being said once a user
/// message follows it; one that sets the effort sets it for the reply to the
/// user message it follows, else from the next user message with new input,
/// and the depth holds until another changes it.
///
/// Where one may stand is looser than Anthropic's API, which takes a message
/// that says something only after a user message and before an assistant one
/// (or at the end): the router takes one first, after an assistant message
/// and before a user one, which mean the same to a row. It refuses one between
/// an assistant's calls and the caller's results (`invalid_message`), as the
/// API does: no row could be sent a turn in that order. So too while a call
/// of the server tool has no result (`pause_turn`, or a tool of the caller's
/// beside it, before the caller's results or after them): its result begins
/// the next assistant message, and the system message would stand between the
/// call and its result there, and between the model's call and the result
/// it reads. A turn that paused ends with the call, not with a result.
///
/// An Anthropic row that takes them is sent every message that says something
/// in its place, a turn-scoped one with its `clear_at` (the API clears it):
/// what it is sent before a thought is what it was sent then, and the thought
/// goes back. Any other Anthropic row has the ones said joined to its
/// `system`, so what it is sent before a thought is that `system` and the
/// messages before the thought. A thought goes back to it only while that is
/// what it was when the thought was made (`keeps_thoughts`): when a message is
/// said after it, or a turn-scoped one said then is said no more, the thought
/// is left out, as one made under other tools is (`bind_blocks`). The request
/// holds what only the first reads apart (`ChatRequest::in_place_only`).
struct Notes {
    notes: VecDeque<Note>,
    /// The conversation's last user message.
    last_user: Option<usize>,
    /// The last system message that is said in this request.
    last_said: Option<usize>,
    before: Before,
    /// A turn-scoped message that says something since the last user message.
    scoped: bool,
    /// The depth a system message set, in effect.
    level: Option<ThinkingLevel>,
    /// The depth a system message set from the next user message with new input.
    waiting: Option<ThinkingLevel>,
}

impl Notes {
    fn read(messages: &[Value]) -> Result<Self, ApiError> {
        let mut notes = VecDeque::new();
        let mut last_user = None;
        for (at, message) in messages.iter().enumerate() {
            match role_of(message) {
                Some("system") => notes.push_back(Note::read(at, message)?),
                Some("user") => last_user = Some(at),
                _ => {}
            }
        }
        let last_said = notes.iter().rev().find(|note| note.said(last_user)).map(|note| note.at);
        Ok(Self { notes, last_user, last_said, before: Before::Nothing, scoped: false, level: None, waiting: None })
    }

    fn user(&mut self, results: bool) {
        self.scoped = false;
        if results {
            self.before = Before::Results;
        } else {
            self.before = Before::Input;
            if let Some(level) = self.waiting.take() {
                self.level = Some(level);
            }
        }
    }

    fn assistant(&mut self, calls: bool) {
        self.before = if calls { Before::Calls } else { Before::Assistant };
    }

    /// Whether the thoughts of the assistant message at `at` go back to a row
    /// that has the system messages joined to its `system`.
    fn keeps_thoughts(&self, at: usize) -> bool {
        let said_after = self.last_said.is_some_and(|said| said > at);
        let cleared_since = self.scoped && self.last_user.is_some_and(|user| user > at);
        !said_after && !cleared_since
    }

    /// The next system message, if it says something.
    /// `waits_for_results`: a call of the server tool read so far has no
    /// result yet (`web_search::History`).
    fn system(&mut self, waits_for_results: bool) -> Result<Option<Spoken>, ApiError> {
        // Read in the same order as the messages (`Notes::read`).
        let note = self.notes.pop_front().ok_or_else(|| invalid("invalid_message"))?;
        let says = !note.text.is_empty();
        if says && (self.before == Before::Calls || waits_for_results) {
            return Err(invalid("invalid_message"));
        }
        if let Some(level) = note.effort {
            if self.before == Before::Input {
                self.level = Some(level);
            } else {
                self.waiting = Some(level);
            }
        }
        // A turn-scoped message was said to what followed it up to the next
        // user message, whether or not this request says it.
        self.scoped |= says && note.turn_scoped;
        let cleared = !note.said(self.last_user);
        Ok(says.then_some(Spoken { text: note.text, turn_scoped: note.turn_scoped, cleared }))
    }
}

/// A system message that says something, as the request holds it.
struct Spoken {
    text: String,
    turn_scoped: bool,
    /// A user message has come after it since: this request says it no more.
    cleared: bool,
}

/// What an assistant message says up to a search's results (or its end): one
/// assistant message for the model, its calls the router's and the caller's.
#[derive(Default)]
struct Said {
    text: String,
    calls: Vec<Value>,
    /// Its blocks as the model made them (the router's calls as `tool_use`
    /// again), for a row that reads its thoughts back.
    blocks: Vec<Value>,
}

impl Said {
    fn is_empty(&self) -> bool {
        self.text.is_empty() && self.calls.is_empty() && self.blocks.is_empty()
    }

    /// `keeps_thoughts`: the thoughts are still good for the conversation
    /// before them under a joined `system` (`Notes::keeps_thoughts`); they
    /// are, in their place, whatever it says.
    fn push_to(self, request: &mut ChatRequest, keeps_thoughts: bool) {
        let mut assistant = json!({"role": "assistant", "content": self.text});
        if !self.calls.is_empty() {
            assistant["tool_calls"] = json!(self.calls);
        }
        // The blocks go back whole, in their order, with the thinking among them,
        // when the caller kept thoughts it can return.
        if self.blocks.iter().any(is_returnable_thinking) {
            let at = request.messages.len();
            let kept: Vec<Value> = self.blocks.into_iter().filter(|block| !is_thinking(block) || is_returnable_thinking(block)).collect();
            request.thinking_blocks.push((at, kept));
            if !keeps_thoughts {
                request.in_place_only.thoughts.push(at);
            }
        }
        request.messages.push(assistant);
    }
}

/// An assistant message (the one at `message` of the body's messages that are
/// not system ones, `web_search::History`). A message with the
/// router's searches in it (`server_tool_use`, then `web_search_tool_result`)
/// is what the model said over several steps: it is read back as those steps,
/// an assistant message up to each run of results and a tool message for each
/// result, as the router sent them to the model (`web_search`). Its thoughts
/// go back only when `keeps_thoughts` (`Notes::keeps_thoughts`).
fn read_assistant(content: &Value, message: usize, keeps_thoughts: bool, names: &mut HashMap<String, String>, request: &mut ChatRequest) -> Result<(), ApiError> {
    let Value::Array(blocks) = content else {
        let mut images = Vec::new();
        let text = read_blocks(content, &mut images)?;
        request.searches.block(message, web_search::Kind::Said)?;
        request.messages.push(json!({"role": "assistant", "content": text}));
        return request.searches.ended(message);
    };
    let mut said = Said::default();
    let mut answered = false;
    for block in blocks {
        let kind = match block.get("type").and_then(Value::as_str) {
            Some("tool_use") => web_search::Kind::Call,
            Some("server_tool_use") => web_search::Kind::Search,
            Some("web_search_tool_result") => web_search::Kind::Result,
            _ => web_search::Kind::Said,
        };
        request.searches.block(message, kind)?;
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                said.text.push_str(block.get("text").and_then(Value::as_str).unwrap_or(""));
                said.blocks.push(block.clone());
            }
            Some("tool_use") => {
                let name = block.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).ok_or_else(|| invalid("invalid_tool_call"))?;
                let id = call_id(block.get("id").and_then(Value::as_str).unwrap_or(""), "toolu");
                let input = match block.get("input") {
                    Some(Value::Object(map)) => Value::Object(map.clone()),
                    _ => json!({}),
                };
                names.insert(id.clone(), name.to_string());
                said.calls.push(json!({"id": id, "function": {"name": name, "arguments": input}}));
                said.blocks.push(block.clone());
            }
            Some("thinking" | "redacted_thinking") => said.blocks.push(block.clone()),
            Some("server_tool_use") => {
                let (server_id, input) = web_search::call_of(block)?;
                let id = web_search::row_id_of(&server_id);
                names.insert(id.clone(), web_search::NAME.to_string());
                said.calls.push(json!({"id": id, "function": {"name": web_search::NAME, "arguments": input}}));
                said.blocks.push(json!({"type": "tool_use", "id": id, "name": web_search::NAME, "input": input}));
                request.searches.called(server_id, input, message)?;
            }
            Some("web_search_tool_result") => {
                let (server_id, held) = web_search::result_of(block)?;
                if !said.is_empty() {
                    std::mem::take(&mut said).push_to(request, keeps_thoughts);
                }
                request.searches.answered(&server_id, &held, request.messages.len())?;
                let text = match held {
                    // Read back from `encrypted_content` before the model is called (`web_search::open`).
                    web_search::Held::Sealed(_) => String::new(),
                    web_search::Held::Failed(code) => web_search::error_text(code),
                };
                request.messages.push(json!({"role": "tool", "tool_call_id": web_search::row_id_of(&server_id), "tool_name": web_search::NAME, "content": text}));
                answered = true;
            }
            _ => return Err(invalid("unsupported_content")),
        }
    }
    if !said.is_empty() || !answered {
        said.push_to(request, keeps_thoughts);
    }
    request.searches.ended(message)
}

/// How a reply ended. With the server tool (`searching`), a reply that ends
/// with its calls not run says why (`web_search::stop_reason`).
fn stop_reason(reply: &AssistantReply, searching: bool) -> &'static str {
    searching.then(|| web_search::stop_reason(reply)).flatten().unwrap_or_else(|| reply.finish_reason().anthropic_name())
}

/// A call of the model as a block: the router's own call of the server tool
/// (`searching`) is a `server_tool_use`, its id already the router's
/// (`web_search::Turn::plan`).
fn call_block(call: &ToolCall, searching: bool, input: Value) -> Value {
    if searching && call.name == web_search::NAME {
        json!({"type": "server_tool_use", "id": call.id, "name": call.name, "input": input})
    } else {
        json!({"type": "tool_use", "id": call_id(&call.id, "toolu"), "name": call.name, "input": input})
    }
}

/// The blocks of a reply: an Anthropic row's as they came, else what the model
/// said as blocks. `shows_thoughts`: a reply that cannot be signed shows its
/// thoughts only to a caller that asked for them.
pub fn blocks_of(reply: &AssistantReply, shows_thoughts: bool, searching: bool) -> Vec<Value> {
    if let Some(content) = reply.wire_blocks.as_ref().and_then(|kept| kept.get("content")).and_then(Value::as_array) {
        return content.clone();
    }
    let mut blocks = Vec::new();
    if shows_thoughts && !reply.thinking.is_empty() {
        blocks.push(json!({"type": "thinking", "thinking": reply.thinking, "signature": ""}));
    }
    if !reply.content.is_empty() {
        blocks.push(json!({"type": "text", "text": reply.content}));
    }
    for call in &reply.tool_calls {
        blocks.push(call_block(call, searching, call.arguments.clone()));
    }
    blocks
}

/// A whole reply as a message.
pub fn render(model: &str, reply: &AssistantReply, shows_thoughts: bool) -> Value {
    render_turn(model, Vec::new(), reply, shows_thoughts, false)
}

/// A whole reply of a request that declared the server tool (`searching`) as a
/// message: the blocks of its steps before the last (`before`: what the model
/// said, the router's calls and their results), then the last step's. `usage`
/// says the searches that ran.
pub fn render_turn(model: &str, before: Vec<Value>, reply: &AssistantReply, shows_thoughts: bool, searching: bool) -> Value {
    let (prompt, completion) = usage_of(reply);
    let mut usage = json!({"input_tokens": prompt, "output_tokens": completion});
    if searching {
        usage["server_tool_use"] = json!({"web_search_requests": before.iter().filter(|block| web_search::ran(block)).count()});
    }
    let mut content = before;
    content.extend(blocks_of(reply, shows_thoughts, searching));
    json!({
        "id": format!("msg_{}", random_hex(12)),
        "type": "message",
        "role": "assistant",
        "model": model,
        "content": content,
        "stop_reason": stop_reason(reply, searching),
        "stop_sequence": null,
        "usage": usage,
    })
}

fn event(name: &str, data: Value) -> String {
    format!("event: {name}\ndata: {data}\n\n")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Thinking,
}

/// A reply as message events.
///
/// The text of a thought is sent as it comes, and its signature at the end of
/// the thought, as the API does. A row that signs (Anthropic's) tells the
/// signature only with the whole reply, so the text that follows its thought is
/// held back until then; a row that does not sign loses nothing by it.
pub struct Stream {
    id: String,
    model: String,
    started: bool,
    prompt_tokens: u64,
    next_index: usize,
    open: Option<(usize, Kind)>,
    held: String,
    signs: bool,
    shows_thoughts: bool,
    /// The request declared the server tool: its calls are the router's, and
    /// the usage says the searches that ran (`searched`).
    searching: bool,
    searched: usize,
}

impl Stream {
    pub fn new(model: &str, signs: bool, shows_thoughts: bool) -> Self {
        Self {
            id: format!("msg_{}", random_hex(12)),
            model: model.to_string(),
            started: false,
            prompt_tokens: 0,
            next_index: 0,
            open: None,
            held: String::new(),
            signs,
            shows_thoughts,
            searching: false,
            searched: 0,
        }
    }

    /// The stream of a request that declared the server tool `web_search`.
    pub fn searching(mut self, searching: bool) -> Self {
        self.searching = searching;
        self
    }

    /// Close what a step left open: its thought with its signature (a row that
    /// signs tells it only with the step's whole reply), then the text held back
    /// for it.
    fn close_step(&mut self, reply: &AssistantReply, out: &mut Vec<String>) {
        if let Some((index, Kind::Thinking)) = self.open {
            if let Some(signature) = signature_of(reply) {
                out.push(event("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": {"type": "signature_delta", "signature": signature}})));
            }
            self.close(out);
        }
        if !self.held.is_empty() {
            let held = std::mem::take(&mut self.held);
            self.text_delta(&held, out);
        }
        self.close(out);
    }

    /// The step's calls, each a block whose input comes as one piece of JSON.
    fn calls(&mut self, reply: &AssistantReply, out: &mut Vec<String>) {
        for call in &reply.tool_calls {
            let index = self.next_index;
            self.next_index += 1;
            out.push(event("content_block_start", json!({"type": "content_block_start", "index": index, "content_block": call_block(call, self.searching, json!({}))})));
            let arguments = serde_json::to_string(&call.arguments).unwrap_or_else(|_| "{}".to_string());
            out.push(event("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": arguments}})));
            out.push(event("content_block_stop", json!({"type": "content_block_stop", "index": index})));
        }
    }

    fn start(&mut self, out: &mut Vec<String>) {
        if !self.started {
            self.started = true;
            out.push(event(
                "message_start",
                json!({"type": "message_start", "message": {
                    "id": self.id, "type": "message", "role": "assistant", "model": self.model, "content": [],
                    "stop_reason": null, "stop_sequence": null,
                    "usage": {"input_tokens": self.prompt_tokens, "output_tokens": 1}
                }}),
            ));
        }
    }

    fn close(&mut self, out: &mut Vec<String>) {
        if let Some((index, _)) = self.open.take() {
            out.push(event("content_block_stop", json!({"type": "content_block_stop", "index": index})));
        }
    }

    fn open_block(&mut self, kind: Kind, out: &mut Vec<String>) -> usize {
        let index = self.next_index;
        self.next_index += 1;
        let block = match kind {
            Kind::Text => json!({"type": "text", "text": ""}),
            Kind::Thinking => json!({"type": "thinking", "thinking": "", "signature": ""}),
        };
        out.push(event("content_block_start", json!({"type": "content_block_start", "index": index, "content_block": block})));
        self.open = Some((index, kind));
        index
    }

    fn text_delta(&mut self, text: &str, out: &mut Vec<String>) {
        let index = match self.open {
            Some((index, Kind::Text)) => index,
            _ => {
                self.close(out);
                self.open_block(Kind::Text, out)
            }
        };
        out.push(event("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": text}})));
    }
}

/// The signature of the first thinking block of an Anthropic row's reply.
fn signature_of(reply: &AssistantReply) -> Option<String> {
    reply
        .wire_blocks
        .as_ref()?
        .get("content")?
        .as_array()?
        .iter()
        .find(|block| block.get("type").and_then(Value::as_str) == Some("thinking"))?
        .get("signature")?
        .as_str()
        .filter(|signature| !signature.is_empty())
        .map(str::to_string)
}

impl StreamWriter for Stream {
    /// An event of its own name: Anthropic's API may add event types, and its
    /// SDKs pass over a name they do not know.
    fn wait(&mut self, stage: ai_router_client::extensions::WaitStage, ahead: Option<usize>, done: bool) -> Vec<String> {
        vec![event(WAIT_EVENT, wait_data(stage, ahead, done))]
    }

    /// An event of its own name, as a wait is: the call itself comes whole
    /// when its step ends ([`Self::calls`]).
    fn draft(&mut self, draft: &Draft) -> Vec<String> {
        vec![event(TOOL_DRAFT_EVENT, draft.data())]
    }

    fn prompt_read(&mut self, tokens: u64) {
        if !self.started {
            self.prompt_tokens = tokens;
        }
    }

    fn thinking(&mut self, text: &str) -> Vec<String> {
        if !self.signs && !self.shows_thoughts {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.start(&mut out);
        let index = match self.open {
            Some((index, Kind::Thinking)) => index,
            _ => {
                self.close(&mut out);
                self.open_block(Kind::Thinking, &mut out)
            }
        };
        out.push(event("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": {"type": "thinking_delta", "thinking": text}})));
        out
    }

    fn content(&mut self, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.start(&mut out);
        if matches!(self.open, Some((_, Kind::Thinking))) {
            if self.signs {
                self.held.push_str(text);
                return out;
            }
            self.close(&mut out);
        }
        self.text_delta(text, &mut out);
        out
    }

    /// A step the router goes on from: what it said, closed, and its calls (the
    /// router's, `server_tool_use`). The search's results follow ([`Self::block`]).
    fn step(&mut self, reply: &AssistantReply) -> Vec<String> {
        let mut out = Vec::new();
        self.start(&mut out);
        self.close_step(reply, &mut out);
        self.calls(reply, &mut out);
        out
    }

    /// A block the router made (`web_search_tool_result`): whole in its
    /// `content_block_start`, as Anthropic's API sends a result.
    fn block(&mut self, block: &Value) -> Vec<String> {
        let mut out = Vec::new();
        self.start(&mut out);
        self.close(&mut out);
        let index = self.next_index;
        self.next_index += 1;
        out.push(event("content_block_start", json!({"type": "content_block_start", "index": index, "content_block": block})));
        out.push(event("content_block_stop", json!({"type": "content_block_stop", "index": index})));
        if web_search::ran(block) {
            self.searched += 1;
        }
        out
    }

    fn finish(&mut self, reply: &AssistantReply) -> Vec<String> {
        let mut out = Vec::new();
        self.start(&mut out);
        self.close_step(reply, &mut out);
        self.calls(reply, &mut out);
        let (prompt, completion) = usage_of(reply);
        let mut usage = json!({"input_tokens": prompt, "output_tokens": completion});
        if self.searching {
            usage["server_tool_use"] = json!({"web_search_requests": self.searched});
        }
        out.push(event("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": stop_reason(reply, self.searching), "stop_sequence": null}, "usage": usage})));
        out.push(event("message_stop", json!({"type": "message_stop"})));
        out
    }

    fn fail(&mut self, code: &str) -> Vec<String> {
        vec![event("error", json!({"type": "error", "error": {"type": "api_error", "code": code, "message": code}}))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use llm_wire::llm::{ContextUsage, ToolCall};

    /// The request as a row that has the system messages joined to its
    /// `system` is sent it (and a row of another family).
    fn parsed(body: Value) -> ChatRequest {
        let mut request = parse(&body).unwrap_or_else(|error| panic!("{}", error.code()));
        request.settle_system(false);
        request
    }

    /// The request as a row that takes the system messages in their place is sent it.
    fn parsed_in_place(body: Value) -> ChatRequest {
        let mut request = parse(&body).unwrap_or_else(|error| panic!("{}", error.code()));
        request.settle_system(true);
        request
    }

    #[test]
    fn a_request_is_read_into_the_shape_the_client_takes() {
        let request = parsed(json!({
            "model": "gemma", "max_tokens": 1024, "stream": true,
            "system": [{"type": "text", "text": "be brief"}],
            "thinking": {"type": "enabled", "budget_tokens": 2000},
            "output_config": {"effort": "low"},
            "messages": [
                {"role": "user", "content": [{"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "QUJD"}}, {"type": "text", "text": "what is this"}]},
                {"role": "assistant", "content": [{"type": "text", "text": "let me look"}, {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {"x": 1}}]},
                {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": [{"type": "text", "text": "done"}]}, {"type": "text", "text": "thanks"}]}
            ],
            "tools": [{"name": "look", "description": "look at it", "input_schema": {"type": "object", "properties": {}}}]
        }));
        assert!(request.stream && request.wants_thinking && request.has_images);
        assert_eq!(request.ask, ThinkingAsk::On);
        assert_eq!(request.level.map(|level| level.as_str()), Some("low"));
        assert_eq!(request.messages[0], json!({"role": "system", "content": "be brief"}));
        assert_eq!(request.messages[1], json!({"role": "user", "content": "what is this", "images": ["QUJD"]}));
        assert_eq!(request.messages[2]["tool_calls"][0], json!({"id": "toolu_1", "function": {"name": "look", "arguments": {"x": 1}}}));
        assert_eq!(request.messages[3], json!({"role": "tool", "tool_call_id": "toolu_1", "content": "done", "tool_name": "look"}));
        assert_eq!(request.messages[4], json!({"role": "user", "content": "thanks"}), "the text after a result is a user message of its own");
        assert_eq!(request.tools[0], json!({"type": "function", "function": {"name": "look", "description": "look at it", "parameters": {"type": "object", "properties": {}}}}));
    }

    /// Anthropic's API thinks only when asked.
    #[test]
    fn thinking_is_off_unless_the_request_turns_it_on() {
        let base = json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "x"}]});
        assert_eq!(parsed(base.clone()).ask, ThinkingAsk::Off);
        let mut adaptive = base.clone();
        adaptive["thinking"] = json!({"type": "adaptive"});
        assert_eq!(parsed(adaptive).ask, ThinkingAsk::On);
        let mut none = base;
        none["tools"] = json!([{"name": "t", "input_schema": {"type": "object"}}]);
        none["tool_choice"] = json!({"type": "none"});
        assert!(parsed(none).tools.is_empty());
    }

    /// An assistant message whose thoughts carry a signature keeps its blocks
    /// whole; a thought with no signature is left out, and with it the replay.
    #[test]
    fn thoughts_with_a_signature_are_kept_to_be_given_back() {
        let signed = json!([
            {"type": "thinking", "thinking": "hm", "signature": "SIG"},
            {"type": "text", "text": "ok"},
            {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}}
        ]);
        let request = parsed(json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "a"}, {"role": "assistant", "content": signed}]}));
        assert_eq!(request.thinking_blocks.len(), 1);
        assert_eq!(request.thinking_blocks[0].0, 1, "by the place of its message");
        assert_eq!(request.thinking_blocks[0].1.len(), 3);
        let unsigned = json!([{"type": "thinking", "thinking": "hm", "signature": ""}, {"type": "text", "text": "ok"}]);
        let request = parsed(json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "a"}, {"role": "assistant", "content": unsigned}]}));
        assert!(request.thinking_blocks.is_empty());
        assert_eq!(request.messages[1], json!({"role": "assistant", "content": "ok"}));
    }

    #[test]
    fn what_the_router_cannot_take_is_refused_by_code() {
        let code = |body: Value| parse(&body).err().map(|error| error.code());
        let user = json!([{"role": "user", "content": "x"}]);
        assert_eq!(code(json!({"messages": user})), Some("model_missing"));
        assert_eq!(code(json!({"model": "m", "messages": []})), Some("messages_missing"));
        assert_eq!(code(json!({"model": "m", "messages": [{"role": "user", "content": [{"type": "document"}]}]})), Some("unsupported_content"));
        assert_eq!(code(json!({"model": "m", "messages": [{"role": "user", "content": [{"type": "image", "source": {"type": "url", "url": "https://x.example.com/a.png"}}]}]})), Some("unsupported_image_url"));
        assert_eq!(code(json!({"model": "m", "messages": user, "tools": [{"type": "bash_20250124", "name": "bash"}]})), Some("unsupported_tool"));
        // A role Anthropic's API has not, or none. (`system` it has: `system_messages_are_said_at_their_place`.)
        for role in [json!("developer"), json!("tool"), json!(null)] {
            assert_eq!(code(json!({"model": "m", "messages": [{"role": "user", "content": "x"}, {"role": role, "content": "y"}]})), Some("invalid_message"), "{role}");
        }
    }

    fn says_at(request: &ChatRequest) -> Vec<(String, String)> {
        request.messages.iter().map(|message| (message["role"].as_str().unwrap().to_string(), message["content"].as_str().unwrap_or("").to_string())).collect()
    }

    fn pairs(said: &[(&str, &str)]) -> Vec<(String, String)> {
        said.iter().map(|(role, text)| (role.to_string(), text.to_string())).collect()
    }

    /// A system message among `messages` (Anthropic's mid-conversation system
    /// messages) is said at its place, its content a string or text blocks:
    /// after a user message, after an assistant one, first, several of them.
    /// One that says nothing is not said.
    #[test]
    fn system_messages_are_said_at_their_place() {
        let read = |messages: Value| says_at(&parsed(json!({"model": "m", "max_tokens": 10, "system": "top", "messages": messages})));
        let block = |text: &str| json!([{"type": "text", "text": text, "cache_control": {"type": "ephemeral"}}]);
        assert_eq!(read(json!([{"role": "user", "content": "q"}, {"role": "system", "content": block("now")}])), pairs(&[("system", "top"), ("user", "q"), ("system", "now")]));
        assert_eq!(read(json!([{"role": "user", "content": "q"}, {"role": "system", "content": "now"}])), read(json!([{"role": "user", "content": "q"}, {"role": "system", "content": block("now")}])), "a string and a block say the same");
        assert_eq!(
            read(json!([{"role": "user", "content": "q"}, {"role": "assistant", "content": "a"}, {"role": "system", "content": "now"}, {"role": "user", "content": "r"}])),
            pairs(&[("system", "top"), ("user", "q"), ("assistant", "a"), ("system", "now"), ("user", "r")])
        );
        assert_eq!(read(json!([{"role": "system", "content": "first"}, {"role": "user", "content": "q"}])), pairs(&[("system", "top"), ("system", "first"), ("user", "q")]));
        assert_eq!(
            read(json!([{"role": "user", "content": "q"}, {"role": "system", "content": "one"}, {"role": "system", "content": [{"type": "text", "text": "two"}, {"type": "text", "text": "three"}]}, {"role": "assistant", "content": "a"}, {"role": "user", "content": "r"}, {"role": "system", "content": "four"}])),
            pairs(&[("system", "top"), ("user", "q"), ("system", "one"), ("system", "two\nthree"), ("assistant", "a"), ("user", "r"), ("system", "four")])
        );
        for nothing in [json!(""), json!("  "), json!([]), json!(null), json!([{"type": "text", "text": ""}])] {
            assert_eq!(read(json!([{"role": "user", "content": "q"}, {"role": "system", "content": nothing}])), pairs(&[("system", "top"), ("user", "q")]), "{nothing}");
        }
        // `clear_at`: a turn-scoped message is said until a user message follows it.
        let scoped = json!({"role": "system", "content": "this turn", "clear_at": "next_user_message"});
        assert_eq!(read(json!([{"role": "user", "content": "q"}, scoped.clone()])), pairs(&[("system", "top"), ("user", "q"), ("system", "this turn")]));
        assert_eq!(read(json!([{"role": "user", "content": "q"}, scoped.clone(), {"role": "assistant", "content": "a"}])).len(), 4, "an assistant message clears nothing");
        assert_eq!(read(json!([{"role": "user", "content": "q"}, scoped, {"role": "assistant", "content": "a"}, {"role": "user", "content": "r"}])), pairs(&[("system", "top"), ("user", "q"), ("assistant", "a"), ("user", "r")]));
        let never = json!([{"role": "user", "content": "q"}, {"role": "system", "content": "always", "clear_at": "never"}, {"role": "user", "content": "r"}]);
        assert_eq!(read(never).len(), 4);
    }

    /// What a system message may not be, refused as the request's other
    /// messages are: a content that is no text, a `clear_at` it has not, a place
    /// between an assistant's calls and the caller's results. System messages
    /// alone are no conversation.
    #[test]
    fn a_system_message_that_cannot_be_said_is_refused() {
        let code = |messages: Value| parse(&json!({"model": "m", "max_tokens": 10, "messages": messages})).err().map(|error| error.code());
        let user = json!({"role": "user", "content": "q"});
        let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "QUJD"}});
        for (content, said) in [
            (json!(42), "a number"),
            (json!({"type": "text", "text": "x"}), "a block not in a list"),
            (json!([image]), "an image"),
            (json!([{"type": "tool_addition", "tool": {"type": "tool_reference", "name": "look"}}]), "a tool added"),
            (json!([{"type": "document"}]), "a document"),
        ] {
            assert_eq!(code(json!([user.clone(), {"role": "system", "content": content}])), Some("unsupported_content"), "{said}");
        }
        for clear_at in [json!("later"), json!(1), json!(true)] {
            assert_eq!(code(json!([user.clone(), {"role": "system", "content": "x", "clear_at": clear_at}])), Some("invalid_message"), "{clear_at}");
        }
        let called = json!({"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}}]});
        let results = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "seen"}]});
        assert_eq!(code(json!([user.clone(), called.clone(), {"role": "system", "content": "x"}, results.clone()])), Some("invalid_message"), "between a call and its result");
        assert_eq!(code(json!([user.clone(), called.clone(), {"role": "system", "content": "x"}])), Some("invalid_message"), "after a call nothing answers");
        // After the results it is said; one that says nothing may stand anywhere.
        assert_eq!(code(json!([user.clone(), called.clone(), results.clone(), {"role": "system", "content": "x"}])), None);
        assert_eq!(code(json!([user.clone(), called, {"role": "system", "content": [], "output_config": {"effort": "low"}}, results])), None);
        assert_eq!(code(json!([{"role": "system", "content": "x"}])), Some("messages_missing"));
        assert_eq!(code(json!([{"role": "system", "content": "x"}, {"role": "system", "content": "y"}])), Some("messages_missing"));
    }

    /// While a call of the server tool has no result, a system message that
    /// says something is refused, its result beginning the next reply: after
    /// a turn that paused, and after the caller's results to a tool of its
    /// beside the call. One that says nothing stands anywhere.
    #[test]
    fn a_system_message_waits_for_the_results_of_the_server_tool() {
        let code = |messages: Value| {
            parse(&json!({"model": "m", "max_tokens": 10, "messages": messages, "tools": [{"type": "web_search_20250305", "name": "web_search"}, {"name": "look", "input_schema": {"type": "object"}}]})).err().map(|error| error.code())
        };
        let user = json!({"role": "user", "content": "q"});
        let search = json!({"type": "server_tool_use", "id": "srvtoolu_a", "name": "web_search", "input": {"query": "q"}});
        let paused = json!({"role": "assistant", "content": [search]});
        let beside = json!({"role": "assistant", "content": [search, {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}}]});
        let looked = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "seen"}]});
        let result = json!({"role": "assistant", "content": [{"type": "web_search_tool_result", "tool_use_id": "srvtoolu_a", "content": {"type": "web_search_tool_result_error", "error_code": "unavailable"}}, {"type": "text", "text": "so"}]});
        let note = json!({"role": "system", "content": "x"});
        let nothing = json!({"role": "system", "content": [], "output_config": {"effort": "low"}});
        for messages in [
            json!([user, paused, note]),
            json!([user, paused, note, result, user]),
            json!([user, beside, looked, note]),
            json!([user, beside, looked, note, result, user]),
        ] {
            assert_eq!(code(messages.clone()), Some("invalid_message"), "{messages}");
        }
        for messages in [
            json!([user, paused]),
            json!([user, paused, nothing]),
            json!([user, paused, nothing, result, user, note]),
            json!([user, beside, nothing, looked]),
            json!([user, beside, looked, nothing, result, user, note]),
        ] {
            assert_eq!(code(messages.clone()), None, "{messages}");
        }
    }

    /// Reading a conversation takes time in its length, whatever it holds:
    /// many calls of the server tool and their results in one message, many
    /// system messages, many calls left without a result. The time for eight
    /// times as much is near eight times the time (it was the square).
    #[test]
    fn a_long_conversation_is_read_in_its_length() {
        let body = |calls: usize| {
            let call = |id: &str| json!({"type": "server_tool_use", "id": id, "name": "web_search", "input": {"query": "q"}});
            let answered: Vec<String> = (0..calls).map(|at| format!("srvtoolu_a{at}")).collect();
            let mut said: Vec<Value> = answered.iter().map(|id| call(id)).collect();
            said.extend(answered.iter().map(|id| json!({"type": "web_search_tool_result", "tool_use_id": id, "content": {"type": "web_search_tool_result_error", "error_code": "unavailable"}})));
            let paused: Vec<Value> = (0..calls).map(|at| call(&format!("srvtoolu_p{at}"))).collect();
            let mut messages = vec![json!({"role": "user", "content": "q"}), json!({"role": "assistant", "content": said}), json!({"role": "user", "content": "more"})];
            messages.extend((0..calls).map(|at| json!({"role": "system", "content": format!("note {at}")})));
            messages.push(json!({"role": "assistant", "content": paused}));
            json!({"model": "m", "max_tokens": 10, "messages": messages, "tools": [{"type": "web_search_20250305", "name": "web_search", "max_uses": 1_000_000}]})
        };
        let fastest = |body: &Value| {
            (0..3)
                .map(|_| {
                    let started = std::time::Instant::now();
                    let request = parse(body).unwrap_or_else(|error| panic!("{}", error.code()));
                    let took = started.elapsed();
                    assert!(request.searches.waits_for_results());
                    took
                })
                .min()
                .unwrap()
        };
        let (small, large) = (body(4_000), body(32_000));
        let (small, large) = (fastest(&small), fastest(&large));
        assert!(large < small * 24, "4,000 of each: {small:?}; 32,000: {large:?} (the square would be 64 times)");
        assert!(large < std::time::Duration::from_secs(20), "{large:?}");
    }

    /// A system message that sets the effort sets it for the reply to the user
    /// message it follows; after anything else, from the next user message with
    /// new input (not one of tool results alone). The depth holds until another
    /// changes it, over the request's own.
    #[test]
    fn a_system_messages_effort_holds_from_its_turn() {
        let level = |messages: Value| parsed(json!({"model": "m", "max_tokens": 10, "output_config": {"effort": "high"}, "messages": messages})).level.map(|level| level.as_str());
        let low = json!({"role": "system", "content": [], "output_config": {"effort": "low"}});
        let user = json!({"role": "user", "content": "q"});
        let assistant = json!({"role": "assistant", "content": "a"});
        assert_eq!(level(json!([user.clone(), low.clone()])), Some("low"), "the reply to its turn");
        assert_eq!(level(json!([user.clone(), assistant.clone(), low.clone()])), Some("high"), "not yet");
        assert_eq!(level(json!([user.clone(), assistant.clone(), low.clone(), user.clone()])), Some("low"), "from the next user message");
        assert_eq!(level(json!([low.clone(), user.clone(), assistant.clone(), user.clone()])), Some("low"), "and on");
        let called = json!({"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}}]});
        let results = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "seen"}]});
        assert_eq!(level(json!([user.clone(), called, results.clone(), low.clone(), {"role": "assistant", "content": "b"}])), Some("high"), "tool results are no new input");
        let max = json!({"role": "system", "content": "be thorough", "output_config": {"effort": "max"}});
        assert_eq!(level(json!([user.clone(), low, assistant, user.clone(), max])), Some("max"), "a later one changes it");
        assert_eq!(level(json!([user, {"role": "system", "content": "x", "output_config": {"effort": "loud"}}])), Some("high"), "a depth it does not know is passed over");
    }

    /// An Anthropic row has the system messages joined to its `system`: a
    /// thought goes back only while that is what it was when the thought was
    /// made. A system message said after the thought, or a turn-scoped one said
    /// then and cleared since, leaves it out; its text and calls stay.
    #[test]
    fn a_thought_goes_back_only_under_the_system_messages_it_was_made_with() {
        let thought = json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "hm", "signature": "SIG"}, {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}}]});
        let results = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "seen"}]});
        let user = json!({"role": "user", "content": "q"});
        let note = |text: &str| json!({"role": "system", "content": text});
        let scoped = json!({"role": "system", "content": "this turn", "clear_at": "next_user_message"});
        let kept = |messages: Value| parsed(json!({"model": "m", "max_tokens": 10, "messages": messages})).thinking_blocks.len();
        assert_eq!(kept(json!([user.clone(), note("before"), thought.clone(), results.clone()])), 1, "said before the thought");
        assert_eq!(kept(json!([user.clone(), thought.clone(), results.clone(), note("after")])), 0, "said after it");
        assert_eq!(kept(json!([user.clone(), thought.clone(), results.clone(), {"role": "system", "content": [], "output_config": {"effort": "low"}}])), 1, "saying nothing changes nothing");
        assert_eq!(kept(json!([user.clone(), scoped.clone(), thought.clone()])), 1, "a turn-scoped one still said");
        assert_eq!(kept(json!([user.clone(), scoped.clone(), thought.clone(), results.clone()])), 0, "cleared since the thought");
        assert_eq!(kept(json!([user.clone(), scoped.clone(), {"role": "assistant", "content": "a"}, user.clone(), thought.clone(), results.clone()])), 1, "cleared before the thought");
        assert_eq!(kept(json!([user.clone(), thought.clone(), results.clone(), {"role": "system", "content": "later", "clear_at": "next_user_message"}, user.clone()])), 1, "said after it and cleared");
        let request = parsed(json!({"model": "m", "max_tokens": 10, "messages": [user, thought, results, note("after")]}));
        assert_eq!(request.messages[1]["tool_calls"][0]["id"], "toolu_1", "the call goes back without the thought");
    }

    /// A row that takes the system messages in their place is sent every one
    /// that says something, a turn-scoped one with its `clear_at` whether or
    /// not a user message has cleared it, and every thought: the conversation
    /// before a thought is what it was. A row that has them joined is sent the
    /// ones said, without `clear_at`, and the thoughts its `system` still
    /// holds, at their places once the cleared ones are out.
    #[test]
    fn a_row_that_takes_system_messages_in_place_is_sent_them_all_and_every_thought() {
        let body = json!({"model": "m", "max_tokens": 10, "system": "top", "messages": [
            {"role": "user", "content": "q"},
            {"role": "system", "content": "this turn", "clear_at": "next_user_message"},
            {"role": "assistant", "content": [{"type": "thinking", "thinking": "a", "signature": "SIG-A"}, {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {}}]},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "seen"}]},
            {"role": "system", "content": [{"type": "text", "text": "from now"}]},
            {"role": "system", "content": [], "output_config": {"effort": "low"}},
            {"role": "assistant", "content": [{"type": "thinking", "thinking": "b", "signature": "SIG-B"}, {"type": "text", "text": "ok"}]},
            {"role": "user", "content": "r"}
        ]});
        let roles = |request: &ChatRequest| request.messages.iter().map(|message| message["role"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let signatures = |request: &ChatRequest| request.thinking_blocks.iter().map(|(at, blocks)| (*at, blocks[0]["signature"].as_str().unwrap().to_string())).collect::<Vec<_>>();

        let in_place = parsed_in_place(body.clone());
        assert_eq!(roles(&in_place), ["system", "user", "system", "assistant", "tool", "system", "assistant", "user"]);
        assert_eq!(in_place.messages[2], json!({"role": "system", "content": "this turn", "clear_at": "next_user_message"}), "cleared, and in its place");
        assert_eq!(in_place.messages[5], json!({"role": "system", "content": "from now"}));
        assert_eq!(signatures(&in_place), [(3, "SIG-A".to_string()), (6, "SIG-B".to_string())]);
        assert_eq!(in_place.level.map(|level| level.as_str()), Some("low"));

        let joined = parsed(body);
        assert_eq!(roles(&joined), ["system", "user", "assistant", "tool", "system", "assistant", "user"]);
        assert_eq!(joined.messages[4], json!({"role": "system", "content": "from now"}));
        assert_eq!(signatures(&joined), [(5, "SIG-B".to_string())], "the first was made under the turn-scoped one, and before one said after it");
        assert_eq!(joined.messages[2]["tool_calls"][0]["id"], "toolu_1");

        // A turn-scoped one still said: with its `clear_at` in its place, without it joined.
        let body = json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "q"}, {"role": "system", "content": "now", "clear_at": "next_user_message"}]});
        assert_eq!(parsed_in_place(body.clone()).messages[1], json!({"role": "system", "content": "now", "clear_at": "next_user_message"}));
        assert_eq!(parsed(body).messages[1], json!({"role": "system", "content": "now"}));
    }

    fn reply() -> AssistantReply {
        AssistantReply {
            content: "hello".into(),
            thinking: "hm".into(),
            tool_calls: vec![ToolCall { id: "c1".into(), name: "look".into(), arguments: json!({"x": 1}) }],
            usage: Some(ContextUsage { prompt_tokens: 7, completion_tokens: 3, context_length: None }),
            ..Default::default()
        }
    }

    fn signed_reply() -> AssistantReply {
        AssistantReply {
            wire_blocks: Some(json!({"mark": "m", "content": [
                {"type": "thinking", "thinking": "hm", "signature": "SIG"},
                {"type": "text", "text": "hello"},
                {"type": "tool_use", "id": "toolu_1", "name": "look", "input": {"x": 1}}
            ]})),
            tool_calls: vec![ToolCall { id: "toolu_1".into(), name: "look".into(), arguments: json!({"x": 1}) }],
            ..reply()
        }
    }

    #[test]
    fn a_reply_is_written_as_a_message() {
        let out = render("gemma", &reply(), true);
        assert_eq!((out["type"].as_str(), out["role"].as_str(), out["stop_reason"].as_str()), (Some("message"), Some("assistant"), Some("tool_use")));
        let kinds: Vec<&str> = out["content"].as_array().unwrap().iter().map(|block| block["type"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["thinking", "text", "tool_use"]);
        assert_eq!(out["content"][0]["signature"], "", "a thought nobody signed");
        assert_eq!(out["content"][2]["input"], json!({"x": 1}));
        assert_eq!(out["usage"], json!({"input_tokens": 7, "output_tokens": 3}));
        let hidden = render("gemma", &reply(), false);
        assert_eq!(hidden["content"].as_array().unwrap().len(), 2, "a caller that did not ask for thinking is not shown it");
        assert_eq!(render("m", &AssistantReply { content: "x".into(), ..Default::default() }, false)["stop_reason"], "end_turn");
    }

    /// An Anthropic row's reply goes out as its blocks came, signature and all.
    #[test]
    fn an_anthropic_rows_blocks_go_out_as_they_came() {
        let out = render("m", &signed_reply(), false);
        assert_eq!(out["content"][0], json!({"type": "thinking", "thinking": "hm", "signature": "SIG"}));
        assert_eq!(out["content"].as_array().unwrap().len(), 3, "its thoughts are shown whether or not they were asked for: they are what comes back");
    }

    fn events(raw: &[String]) -> Vec<(String, Value)> {
        raw.iter()
            .map(|event| {
                let mut lines = event.lines();
                let name = lines.next().unwrap().strip_prefix("event: ").unwrap().to_string();
                let data = serde_json::from_str(lines.next().unwrap().strip_prefix("data: ").unwrap()).unwrap();
                (name, data)
            })
            .collect()
    }

    fn names(events: &[(String, Value)]) -> Vec<&str> {
        events.iter().map(|(name, _)| name.as_str()).collect()
    }

    #[test]
    fn a_reply_is_streamed_as_message_events() {
        let mut stream = Stream::new("gemma", false, true);
        stream.prompt_read(7);
        let mut raw = stream.thinking("h");
        raw.extend(stream.thinking("m"));
        raw.extend(stream.content("hel"));
        raw.extend(stream.content("lo"));
        raw.extend(stream.finish(&reply()));
        let parsed = events(&raw);
        assert_eq!(
            names(&parsed),
            [
                "message_start",
                "content_block_start", "content_block_delta", "content_block_delta", "content_block_stop",
                "content_block_start", "content_block_delta", "content_block_delta", "content_block_stop",
                "content_block_start", "content_block_delta", "content_block_stop",
                "message_delta", "message_stop"
            ]
        );
        assert_eq!(parsed[0].1["message"]["usage"]["input_tokens"], 7);
        assert_eq!(parsed[1].1["content_block"]["type"], "thinking");
        assert_eq!(parsed[5].1["content_block"]["type"], "text");
        assert_eq!(parsed[9].1["content_block"], json!({"type": "tool_use", "id": "c1", "name": "look", "input": {}}));
        assert_eq!(parsed[10].1["delta"], json!({"type": "input_json_delta", "partial_json": "{\"x\":1}"}));
        assert_eq!(parsed[12].1["delta"]["stop_reason"], "tool_use");
        assert_eq!(parsed[12].1["usage"]["output_tokens"], 3);
    }

    /// A row that signs tells the signature only with the whole reply: the
    /// text after its thought waits, and the signature closes the thought.
    #[test]
    fn a_signed_thought_is_closed_by_its_signature_before_the_text() {
        let mut stream = Stream::new("claude", true, false);
        let mut raw = stream.thinking("hm");
        raw.extend(stream.content("hel"));
        raw.extend(stream.content("lo"));
        assert!(events(&raw).iter().all(|(_, data)| data["delta"]["text"].is_null()), "no text before the signature");
        raw.extend(stream.finish(&signed_reply()));
        let parsed = events(&raw);
        let signature = parsed.iter().position(|(_, data)| data["delta"]["type"] == "signature_delta").expect("the signature");
        let first_text = parsed.iter().position(|(_, data)| data["delta"]["type"] == "text_delta").expect("the text");
        assert!(signature < first_text, "the thought is closed first");
        assert_eq!(parsed[signature].1["delta"]["signature"], "SIG");
        let text: String = parsed.iter().filter_map(|(_, data)| data["delta"]["text"].as_str()).collect();
        assert_eq!(text, "hello");
        assert_eq!(parsed[signature + 1].0, "content_block_stop");
    }

    /// A thought nobody signed, to a caller that did not ask for thinking, is not sent.
    #[test]
    fn thoughts_are_not_shown_to_a_caller_that_did_not_ask() {
        let mut stream = Stream::new("gemma", false, false);
        assert!(stream.thinking("hm").is_empty());
        let raw = stream.content("hi");
        assert_eq!(names(&events(&raw)), ["message_start", "content_block_start", "content_block_delta"]);
    }

    #[test]
    fn a_broken_reply_ends_with_an_error_event() {
        let mut stream = Stream::new("m", false, false);
        let raw = stream.fail("upstream_error");
        let parsed = events(&raw);
        assert_eq!(parsed[0].0, "error");
        assert_eq!(parsed[0].1["error"]["code"], "upstream_error");
    }
}
