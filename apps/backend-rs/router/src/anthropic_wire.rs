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

use crate::api::ApiError;
use crate::chat_request::{
    call_id, check_tool_choice, given, image_of_data_url, invalid, level_named, random_hex, read_end_user, read_max_tokens, read_sampling, read_stop, schema_format, usage_of,
    wait_data, ChatRequest, StreamWriter, WAIT_EVENT,
};
use crate::web_search;
use llm_wire::llm::{AssistantReply, ToolCall};
use llm_wire::llm_call::ToolChoice;
use ai_router_core::thinking::ThinkingAsk;
use serde_json::{json, Value};
use std::collections::HashMap;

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

    let mut names: HashMap<String, String> = HashMap::new();
    let mut last_assistant = None;
    for (at, message) in messages.iter().enumerate() {
        let role = message.get("role").and_then(Value::as_str).ok_or_else(|| invalid("invalid_message"))?;
        let content = message.get("content").unwrap_or(&Value::Null);
        match role {
            "user" => {
                // A message of the caller's own starts a turn; one of only tool results goes on with it.
                request.searches.user(at, only_tool_results(content))?;
                read_user(content, &names, &mut request)?
            }
            "assistant" => {
                last_assistant = Some(at);
                read_assistant(content, at, &mut names, &mut request)?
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
    let then_results = messages.last().is_some_and(|message| message.get("role").and_then(Value::as_str) == Some("user") && only_tool_results(message.get("content").unwrap_or(&Value::Null)));
    request.searches.check_end(last_assistant, messages.len(), then_results, request.web_search.is_some())?;

    read_options(body, &mut request)?;

    request.stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
    // Anthropic's API thinks only when asked; a row that cannot stop thinking
    // thinks anyway (`ThinkingSupport::Always`).
    let thinking = body.get("thinking").and_then(|thinking| thinking.get("type")).and_then(Value::as_str);
    request.wants_thinking = matches!(thinking, Some("enabled" | "adaptive"));
    request.ask = if request.wants_thinking { ThinkingAsk::On } else { ThinkingAsk::Off };
    request.level = body.get("output_config").and_then(|config| config.get("effort")).and_then(Value::as_str).and_then(level_named);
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

    fn push_to(self, request: &mut ChatRequest) {
        let mut assistant = json!({"role": "assistant", "content": self.text});
        if !self.calls.is_empty() {
            assistant["tool_calls"] = json!(self.calls);
        }
        // The blocks go back whole, in their order, with the thinking among them,
        // when the caller kept thoughts it can return.
        if self.blocks.iter().any(is_returnable_thinking) {
            let kept: Vec<Value> = self.blocks.into_iter().filter(|block| !is_thinking(block) || is_returnable_thinking(block)).collect();
            request.thinking_blocks.push((request.messages.len(), kept));
        }
        request.messages.push(assistant);
    }
}

/// An assistant message (the one at `message` of the body). A message with the
/// router's searches in it (`server_tool_use`, then `web_search_tool_result`)
/// is what the model said over several steps: it is read back as those steps,
/// an assistant message up to each run of results and a tool message for each
/// result, as the router sent them to the model (`web_search`).
fn read_assistant(content: &Value, message: usize, names: &mut HashMap<String, String>, request: &mut ChatRequest) -> Result<(), ApiError> {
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
                    std::mem::take(&mut said).push_to(request);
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
        said.push_to(request);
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
    fn wait(&mut self, ahead: usize, done: bool) -> Vec<String> {
        vec![event(WAIT_EVENT, wait_data(ahead, done))]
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

    fn parsed(body: Value) -> ChatRequest {
        parse(&body).unwrap_or_else(|error| panic!("{}", error.code()))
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
        assert_eq!(code(json!({"model": "m", "messages": [{"role": "system", "content": "x"}]})), Some("invalid_message"));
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
