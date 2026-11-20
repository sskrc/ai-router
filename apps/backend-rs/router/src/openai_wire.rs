//! OpenAI's chat API (`POST /v1/chat/completions`) as the router speaks it:
//! a request read into a [`ChatRequest`], a reply written out whole or as
//! `chat.completion.chunk` events (ai-router-2026-11-01.md section 6).
//!
//! Tools go through as the caller defined them and a call comes back as the
//! model made it: the router runs none. What the model's server is given of
//! the request is what `LlmClient::chat` takes, and the fields of the call
//! (`max_tokens`, `temperature`, `top_p`, `stop`, `response_format`,
//! `tool_choice`) go in `CallOptions`, which the row's family writes in its
//! own form (docs/ai-router.md). A reply ends with the reason the model gave:
//! `stop`, `tool_calls` or `length`.

use crate::api::ApiError;
use ai_router_client::extensions::WAIT_EVENT;
use crate::chat_request::{
    call_id, check_tool_choice, given, image_of_data_url, invalid, level_named, random_hex, read_end_user, read_max_tokens, read_sampling, read_stop, schema_format,
    unix_seconds, usage_of, wait_data, ChatRequest, StreamWriter,
};
use ai_router_core::arbiter::gpu::LeaseClass;
use llm_wire::llm::AssistantReply;
use llm_wire::llm_call::{ResponseFormat, ToolChoice};
use llm_wire::openai_compat::arguments_from_str;
use ai_router_core::thinking::ThinkingAsk;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// The text of a message's `content` (a string, null, or content parts), and
/// the images among the parts when `images` is given a place to put them.
fn read_content(content: &Value, mut images: Option<&mut Vec<String>>) -> Result<String, ApiError> {
    match content {
        Value::Null => Ok(String::new()),
        Value::String(text) => Ok(text.clone()),
        Value::Array(parts) => {
            let mut texts = Vec::new();
            for part in parts {
                match part.get("type").and_then(Value::as_str) {
                    Some("text") => texts.push(part.get("text").and_then(Value::as_str).unwrap_or("").to_string()),
                    Some("image_url") => {
                        let url = part.get("image_url").and_then(|image| image.get("url").or(Some(image))).and_then(Value::as_str).unwrap_or("");
                        let data = image_of_data_url(url).ok_or_else(|| invalid("unsupported_image_url"))?;
                        match images.as_deref_mut() {
                            Some(images) => images.push(data),
                            None => return Err(invalid("unsupported_content")),
                        }
                    }
                    _ => return Err(invalid("unsupported_content")),
                }
            }
            Ok(texts.join("\n"))
        }
        _ => Err(invalid("unsupported_content")),
    }
}

/// A request body read into a [`ChatRequest`].
pub fn parse(body: &Value) -> Result<ChatRequest, ApiError> {
    let model = body.get("model").and_then(Value::as_str).map(str::trim).filter(|model| !model.is_empty()).ok_or_else(|| invalid("model_missing"))?;
    let messages = body.get("messages").and_then(Value::as_array).filter(|messages| !messages.is_empty()).ok_or_else(|| invalid("messages_missing"))?;
    let mut request = ChatRequest::new(model.to_string());
    if body.get("n").and_then(Value::as_u64).is_some_and(|n| n > 1) {
        return Err(invalid("unsupported_n"));
    }

    // A tool message names its call by id; a local model's server wants the name.
    let mut names: HashMap<String, String> = HashMap::new();
    for message in messages {
        let role = message.get("role").and_then(Value::as_str).ok_or_else(|| invalid("invalid_message"))?;
        let content = message.get("content").unwrap_or(&Value::Null);
        match role {
            "system" | "developer" => {
                request.messages.push(json!({"role": "system", "content": read_content(content, None)?}));
            }
            "user" => {
                let mut images = Vec::new();
                let text = read_content(content, Some(&mut images))?;
                let mut user = json!({"role": "user", "content": text});
                if !images.is_empty() {
                    request.has_images = true;
                    user["images"] = json!(images);
                }
                request.messages.push(user);
            }
            "assistant" => {
                let mut calls = Vec::new();
                for call in message.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
                    let function = call.get("function").ok_or_else(|| invalid("invalid_tool_call"))?;
                    let name = function.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).ok_or_else(|| invalid("invalid_tool_call"))?;
                    let id = call_id(call.get("id").and_then(Value::as_str).unwrap_or(""), "call");
                    let arguments = match function.get("arguments") {
                        Some(Value::String(text)) => arguments_from_str(text),
                        Some(Value::Object(map)) => Value::Object(map.clone()),
                        _ => json!({}),
                    };
                    names.insert(id.clone(), name.to_string());
                    calls.push(json!({"id": id, "function": {"name": name, "arguments": arguments}}));
                }
                let mut assistant = json!({"role": "assistant", "content": read_content(content, None)?});
                if !calls.is_empty() {
                    assistant["tool_calls"] = json!(calls);
                }
                request.messages.push(assistant);
            }
            "tool" => {
                let id = message.get("tool_call_id").and_then(Value::as_str).unwrap_or("");
                let mut tool = json!({"role": "tool", "tool_call_id": id, "content": read_content(content, None)?});
                if let Some(name) = names.get(id) {
                    tool["tool_name"] = json!(name);
                }
                request.messages.push(tool);
            }
            _ => return Err(invalid("invalid_message")),
        }
    }

    if let Some(tools) = body.get("tools").and_then(Value::as_array) {
        for tool in tools {
            let named = tool.get("type").and_then(Value::as_str) == Some("function")
                && tool.get("function").and_then(|function| function.get("name")).and_then(Value::as_str).is_some_and(|name| !name.is_empty());
            if !named {
                return Err(invalid("invalid_tool"));
            }
        }
        if body.get("tool_choice").and_then(Value::as_str) != Some("none") {
            request.tools = tools.clone();
        }
    }
    read_options(body, &mut request)?;

    request.stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
    request.include_usage = body.get("stream_options").and_then(|options| options.get("include_usage")).and_then(Value::as_bool).unwrap_or(false);
    if let Some(effort) = body.get("reasoning_effort").and_then(Value::as_str) {
        if effort.trim().eq_ignore_ascii_case("none") {
            request.ask = ThinkingAsk::Off;
        } else {
            request.level = level_named(effort);
        }
    }
    request.tier = match body.get("service_tier").and_then(Value::as_str) {
        Some("flex") => Some(LeaseClass::Batch),
        Some("priority") => Some(LeaseClass::Interactive),
        _ => None,
    };
    request.end_user = read_end_user(body.get("user"));
    Ok(request)
}

/// The fields of the call. `tool_choice: "none"` is not an option: the
/// request then has no tools (above).
fn read_options(body: &Value, request: &mut ChatRequest) -> Result<(), ApiError> {
    // `max_completion_tokens` is the newer name of `max_tokens`.
    if let Some(tokens) = given(body, "max_completion_tokens").or_else(|| given(body, "max_tokens")) {
        request.options.max_tokens = Some(read_max_tokens(tokens)?);
    }
    if let Some(temperature) = given(body, "temperature") {
        request.options.temperature = Some(read_sampling(temperature, 2.0, "invalid_temperature")?);
    }
    if let Some(top_p) = given(body, "top_p") {
        request.options.top_p = Some(read_sampling(top_p, 1.0, "invalid_top_p")?);
    }
    if let Some(stop) = given(body, "stop") {
        request.options.stop = read_stop(stop)?;
    }
    if let Some(format) = given(body, "response_format") {
        request.options.response_format = match format.get("type").and_then(Value::as_str) {
            Some("text") => None,
            Some("json_object") => Some(ResponseFormat::JsonObject),
            Some("json_schema") => {
                let inner = format.get("json_schema");
                let field = |key: &str| inner.and_then(|inner| inner.get(key));
                Some(schema_format(field("name"), field("schema"), field("strict"))?)
            }
            _ => return Err(invalid("unsupported_response_format")),
        };
    }
    match given(body, "tool_choice") {
        None => {}
        Some(Value::String(choice)) => match choice.as_str() {
            "none" | "auto" => {}
            "required" => request.options.tool_choice = ToolChoice::Required,
            _ => return Err(invalid("unsupported_tool_choice")),
        },
        Some(choice) if choice.get("type").and_then(Value::as_str) == Some("function") => {
            let name = choice.get("function").and_then(|function| function.get("name")).and_then(Value::as_str).filter(|name| !name.is_empty());
            request.options.tool_choice = ToolChoice::Tool(name.ok_or_else(|| invalid("unsupported_tool_choice"))?.to_string());
        }
        Some(_) => return Err(invalid("unsupported_tool_choice")),
    }
    check_tool_choice(request)
}

fn tool_call_json(call: &llm_wire::llm::ToolCall, index: Option<usize>) -> Value {
    let mut out = json!({
        "id": call_id(&call.id, "call"),
        "type": "function",
        "function": {"name": call.name, "arguments": serde_json::to_string(&call.arguments).unwrap_or_else(|_| "{}".to_string())},
    });
    if let Some(index) = index {
        out["index"] = json!(index);
    }
    out
}

fn finish_reason(reply: &AssistantReply) -> &'static str {
    reply.finish_reason().openai_name()
}

fn usage_json(reply: &AssistantReply) -> Value {
    let (prompt, completion) = usage_of(reply);
    json!({"prompt_tokens": prompt, "completion_tokens": completion, "total_tokens": prompt + completion})
}

/// A whole reply as a `chat.completion`.
pub fn render(model: &str, reply: &AssistantReply) -> Value {
    let mut message = Map::new();
    message.insert("role".to_string(), json!("assistant"));
    message.insert("content".to_string(), if reply.content.is_empty() && !reply.tool_calls.is_empty() { Value::Null } else { json!(reply.content) });
    if !reply.thinking.is_empty() {
        message.insert("reasoning_content".to_string(), json!(reply.thinking));
    }
    if !reply.tool_calls.is_empty() {
        message.insert("tool_calls".to_string(), Value::Array(reply.tool_calls.iter().map(|call| tool_call_json(call, None)).collect()));
    }
    json!({
        "id": format!("chatcmpl-{}", random_hex(12)),
        "object": "chat.completion",
        "created": unix_seconds(),
        "model": model,
        "choices": [{"index": 0, "message": Value::Object(message), "finish_reason": finish_reason(reply)}],
        "usage": usage_json(reply),
    })
}

/// A reply as `chat.completion.chunk` events. The model's server gives its
/// tool calls with the reply, so they come in one delta each, after the text.
pub struct Stream {
    id: String,
    model: String,
    created: i64,
    include_usage: bool,
    started: bool,
}

impl Stream {
    pub fn new(model: &str, include_usage: bool) -> Self {
        Self { id: format!("chatcmpl-{}", random_hex(12)), model: model.to_string(), created: unix_seconds(), include_usage, started: false }
    }

    fn chunk(&self, delta: Value, finish: Value) -> String {
        let body = json!({
            "id": self.id,
            "object": "chat.completion.chunk",
            "created": self.created,
            "model": self.model,
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
        });
        format!("data: {body}\n\n")
    }

    /// The first event: the role.
    fn start(&mut self, out: &mut Vec<String>) {
        if !self.started {
            self.started = true;
            out.push(self.chunk(json!({"role": "assistant", "content": ""}), Value::Null));
        }
    }
}

impl StreamWriter for Stream {
    /// A comment line of the event stream (`: ai_router_wait {...}`): OpenAI's
    /// stream is `data:` lines that are each a chunk, and its SDKs read an
    /// event with a name or a `data:` of another shape as a chunk. A comment
    /// is passed over by every SSE reader.
    fn wait(&mut self, stage: ai_router_client::extensions::WaitStage, ahead: Option<usize>, done: bool) -> Vec<String> {
        vec![format!(": {WAIT_EVENT} {}\n\n", wait_data(stage, ahead, done))]
    }

    fn thinking(&mut self, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.start(&mut out);
        out.push(self.chunk(json!({"reasoning_content": text}), Value::Null));
        out
    }

    fn content(&mut self, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.start(&mut out);
        out.push(self.chunk(json!({"content": text}), Value::Null));
        out
    }

    fn finish(&mut self, reply: &AssistantReply) -> Vec<String> {
        let mut out = Vec::new();
        self.start(&mut out);
        for (index, call) in reply.tool_calls.iter().enumerate() {
            out.push(self.chunk(json!({"tool_calls": [tool_call_json(call, Some(index))]}), Value::Null));
        }
        out.push(self.chunk(json!({}), json!(finish_reason(reply))));
        if self.include_usage {
            let usage = json!({
                "id": self.id, "object": "chat.completion.chunk", "created": self.created, "model": self.model,
                "choices": [], "usage": usage_json(reply),
            });
            out.push(format!("data: {usage}\n\n"));
        }
        out.push("data: [DONE]\n\n".to_string());
        out
    }

    fn fail(&mut self, code: &str) -> Vec<String> {
        let error = json!({"error": {"type": "api_error", "code": code, "message": code}});
        vec![format!("data: {error}\n\n"), "data: [DONE]\n\n".to_string()]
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
            "model": "gemma",
            "stream": true,
            "stream_options": {"include_usage": true},
            "reasoning_effort": "high",
            "service_tier": "flex",
            "messages": [
                {"role": "system", "content": "be brief"},
                {"role": "user", "content": [{"type": "text", "text": "what is this"}, {"type": "image_url", "image_url": {"url": "data:image/png;base64,QUJD"}}]},
                {"role": "assistant", "content": null, "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": "look", "arguments": "{\"x\": 1}"}}]},
                {"role": "tool", "tool_call_id": "call_1", "content": "done"}
            ],
            "tools": [{"type": "function", "function": {"name": "look", "parameters": {"type": "object"}}}]
        }));
        assert_eq!(request.model, "gemma");
        assert!(request.stream && request.include_usage && request.has_images);
        assert_eq!(request.tier, Some(LeaseClass::Batch));
        assert_eq!(request.level.map(|level| level.as_str()), Some("high"));
        assert_eq!(request.messages[0], json!({"role": "system", "content": "be brief"}));
        assert_eq!(request.messages[1], json!({"role": "user", "content": "what is this", "images": ["QUJD"]}));
        assert_eq!(request.messages[2]["tool_calls"][0], json!({"id": "call_1", "function": {"name": "look", "arguments": {"x": 1}}}), "arguments are an object, as Ollama wants them");
        assert_eq!(request.messages[3], json!({"role": "tool", "tool_call_id": "call_1", "content": "done", "tool_name": "look"}));
        assert_eq!(request.tools.len(), 1);
    }

    #[test]
    fn what_the_router_cannot_take_is_refused_by_code() {
        let code = |body: Value| parse(&body).err().map(|error| error.code());
        assert_eq!(code(json!({"messages": [{"role": "user", "content": "x"}]})), Some("model_missing"));
        assert_eq!(code(json!({"model": "m", "messages": []})), Some("messages_missing"));
        assert_eq!(code(json!({"model": "m", "messages": [{"role": "user", "content": "x"}], "n": 2})), Some("unsupported_n"));
        assert_eq!(code(json!({"model": "m", "messages": [{"role": "user", "content": [{"type": "image_url", "image_url": {"url": "https://x.example.com/a.png"}}]}]})), Some("unsupported_image_url"));
        assert_eq!(code(json!({"model": "m", "messages": [{"role": "user", "content": [{"type": "input_audio"}]}]})), Some("unsupported_content"));
        assert_eq!(code(json!({"model": "m", "messages": [{"role": "narrator", "content": "x"}]})), Some("invalid_message"));
        assert_eq!(code(json!({"model": "m", "messages": [{"role": "user", "content": "x"}], "tools": [{"type": "retrieval"}]})), Some("invalid_tool"));
    }

    #[test]
    fn tool_choice_none_and_reasoning_none_are_read() {
        let request = parsed(json!({
            "model": "m", "messages": [{"role": "user", "content": "x"}], "reasoning_effort": "none", "tool_choice": "none",
            "tools": [{"type": "function", "function": {"name": "look"}}]
        }));
        assert!(request.tools.is_empty(), "no tool may be called");
        assert_eq!(request.ask, ThinkingAsk::Off);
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

    #[test]
    fn a_reply_is_written_as_a_completion() {
        let out = render("gemma", &reply());
        assert_eq!(out["object"], "chat.completion");
        assert_eq!(out["model"], "gemma");
        let choice = &out["choices"][0];
        assert_eq!((choice["finish_reason"].as_str(), choice["message"]["content"].as_str(), choice["message"]["reasoning_content"].as_str()), (Some("tool_calls"), Some("hello"), Some("hm")));
        assert_eq!(choice["message"]["tool_calls"][0]["function"]["arguments"], "{\"x\":1}", "arguments are a string, as OpenAI gives them");
        assert_eq!(out["usage"], json!({"prompt_tokens": 7, "completion_tokens": 3, "total_tokens": 10}));
        let plain = render("m", &AssistantReply { content: "x".into(), ..Default::default() });
        assert_eq!(plain["choices"][0]["finish_reason"], "stop");
        let only_call = render("m", &AssistantReply { tool_calls: reply().tool_calls, ..Default::default() });
        assert!(only_call["choices"][0]["message"]["content"].is_null());
    }

    fn data(events: &[String]) -> Vec<Value> {
        events.iter().filter_map(|event| event.strip_prefix("data: ")).map(|event| event.trim()).filter(|event| *event != "[DONE]").map(|event| serde_json::from_str(event).unwrap()).collect()
    }

    #[test]
    fn a_reply_is_streamed_as_chunks_that_end_with_done() {
        let mut stream = Stream::new("gemma", true);
        let mut events = stream.thinking("hm");
        events.extend(stream.content("hel"));
        events.extend(stream.content("lo"));
        events.extend(stream.finish(&reply()));
        let chunks = data(&events);
        assert_eq!(chunks[0]["choices"][0]["delta"]["role"], "assistant", "the role comes first");
        assert_eq!(chunks[1]["choices"][0]["delta"]["reasoning_content"], "hm");
        let text: String = chunks.iter().filter_map(|chunk| chunk["choices"][0]["delta"]["content"].as_str()).collect();
        assert_eq!(text, "hello");
        let call = chunks.iter().find_map(|chunk| chunk["choices"][0]["delta"]["tool_calls"].get(0)).unwrap();
        assert_eq!((call["index"].as_u64(), call["function"]["name"].as_str()), (Some(0), Some("look")));
        let last_choice = chunks.iter().rev().find(|chunk| !chunk["choices"].as_array().unwrap().is_empty()).unwrap();
        assert_eq!(last_choice["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(chunks.last().unwrap()["usage"]["total_tokens"], 10, "the usage chunk, asked for");
        assert_eq!(events.last().unwrap(), "data: [DONE]\n\n");

        let mut quiet = Stream::new("m", false);
        let events = quiet.finish(&AssistantReply { content: "x".into(), ..Default::default() });
        assert!(data(&events).iter().all(|chunk| chunk.get("usage").is_none()));
    }
}
