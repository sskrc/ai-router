//! A step on AI-Router: its compatible API in Anthropic's form
//! (`POST /v1/messages`), with the extension headers of R1 to R3
//! (chat-product-split-2026-11-07.md section 2, C2; the contract is the section
//! "拡張の見出し" of `docs/ai-router.md`).
//!
//! `llm-wire`'s Anthropic wire builds the body, converts the messages and the
//! tools, reads the stream and binds the thoughts to the row that made them.
//! What is AI-Router's alone is here:
//!
//! - who the step is for (`metadata.user_id`, R1): the chat's names of users take
//!   any script, which the header `X-AI-End-User` (ASCII) does not, and the body's
//!   field is read as the same name;
//! - the row a step would like (`X-AI-Prefer-Row`, R2), and the row that answered
//!   (`X-AI-Row`), which a card names and the turn's events report;
//! - the wait for a slot (`X-AI-Wait-Events: 1`, R3), told as AI-Router's
//!   `ai_router_wait` events before the reply's first piece;
//! - the class (`X-AI-Priority`);
//! - what the step read: AI-Router says it in `message_delta` (its
//!   `message_start` holds 0 for a row that counts only at the end, which most do).
//!
//! No `max_tokens` is sent: AI-Router reads it as a limit for the row, and the
//! chat's steps have none of their own. What fails is said by AI-Router's code
//! alone, without its address or its message (a reqwest error names the URL it
//! was sending to).
//!
//! The loop around `llm-wire`'s `StreamAccumulator` (the pieces to the sink, the
//! tail, the reply) is the same as `llm-wire`'s own reader of the stream, which
//! has no place for the headers and the events above: a copy until L2 gives
//! `llm-wire` those places (chat-product-split-2026-11-07.md section 9). The test
//! `the_readers_of_the_stream_agree` holds the two to the same reply.

use super::*;
use ai_contract::lease::LeaseClass;
use ai_contract::thinking::ThinkingMode;
use futures::StreamExt;
use llm_wire::anthropic_compat as ant;
use llm_wire::llm::ReplySink;
use llm_wire::llm_call::FinishReason;
use llm_wire::openai_compat as oai;
use std::future::Future;

/// How long a streamed step may go without a byte from AI-Router (its answer's
/// head, a wait, a piece) before it is given up; each byte starts it again.
/// AI-Router's longest silent stretch is the wait for its row's model to be free
/// on the GPU and loaded (`MODEL_WAIT`, 600 seconds, then the load), after the
/// wait for a slot, which it tells as it goes and whose own silence (the count
/// ahead not changing) is up to `SLOT_WAIT`, 600 seconds; a step AI-Router will
/// still answer is not cut, and a connection that hangs ends. Not the whole step:
/// a long answer, or a long queue AI-Router tells of, goes on.
pub const ROUTER_IDLE: Duration = Duration::from_secs(900);

/// How long a step that is not streamed may take in all: AI-Router says nothing
/// until it has the whole reply, after its waits (600 and 600 seconds).
const WHOLE_STEP: Duration = Duration::from_secs(1800);

/// What a step asks of AI-Router besides its messages.
#[derive(Debug, Clone, Copy)]
pub struct RouterAsk<'a> {
    /// The request's `model`: the row the turn is held to, else the row or the
    /// bundle it names.
    pub model: &'a str,
    /// The row the step would like (`X-AI-Prefer-Row`): the one that answered
    /// before, whose thoughts the messages carry back.
    pub prefer: Option<&'a str>,
    pub end_user: Option<&'a str>,
    pub class: LeaseClass,
    /// The window the step's usage is counted against.
    pub window: Option<u64>,
    /// How long a streamed step may go without a byte ([`ROUTER_IDLE`]).
    pub idle: Duration,
}

/// A step's reply, and the row that gave it (`X-AI-Row`; none from an
/// AI-Router that did not say).
#[derive(Debug, Default)]
pub struct RouterAnswer {
    pub reply: AssistantReply,
    pub row: Option<String>,
}

/// Where a step's pieces go, and the waits AI-Router tells of.
pub trait RouterSink: ReplySink {
    /// AI-Router's `ai_router_wait`: `ahead` calls get a slot first; `done`, the
    /// step has its slot.
    fn waiting(&mut self, ahead: u64, done: bool) -> impl Future<Output = ()> + Send;
}

impl RouterSink for () {
    async fn waiting(&mut self, _: u64, _: bool) {}
}

/// The words of a class, as `X-AI-Priority` takes them.
pub fn class_word(class: LeaseClass) -> &'static str {
    match class {
        LeaseClass::Interactive => "interactive",
        LeaseClass::UserJob => "user_job",
        LeaseClass::Batch => "batch",
    }
}

/// Why a request to AI-Router did not get an answer, without the URL a reqwest
/// error names.
fn unreached(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "AI-Router did not answer in time".to_string()
    } else if error.is_connect() {
        "AI-Router could not be reached".to_string()
    } else {
        "the request to AI-Router failed".to_string()
    }
}

/// AI-Router's code of why not, when it is one: lower-case letters, digits and
/// `_`, 1 to 64 of them (`files_full`, `rate_limited`). What a tool of AI-Router's
/// services tells the model and the logs is this or a word of the chat's own
/// (`http_<status>`, `job_failed`): an AI-Router that is broken or not to be
/// trusted could put an address or a sentence where the code goes.
pub fn plain_code(code: &str) -> Option<&str> {
    (!code.is_empty() && code.len() <= 64 && code.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')).then_some(code)
}

/// The code of AI-Router's error (`{"type": "error", "error": {"code", ...}}`),
/// else its type: never its message, which may say what the step named.
fn code_in(error: &Value) -> Option<String> {
    let error = error.get("error").unwrap_or(error);
    let code = error.get("code").or_else(|| error.get("type")).and_then(Value::as_str)?;
    let code: String = code.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(64).collect();
    (!code.is_empty()).then_some(code)
}

fn code_of(body: &str) -> Option<String> {
    code_in(&serde_json::from_str(body).ok()?)
}

/// What a step read, as AI-Router's `message_delta` (or a whole reply's
/// `usage`) says it: the input and what the cache served or took in (the
/// count `llm-wire` normalises `message_start`'s by). `None`: not said, or 0.
fn read_in(usage: &Value) -> Option<u64> {
    let count = |key: &str| usage.get(key).and_then(Value::as_u64);
    let read = count("input_tokens")? + count("cache_creation_input_tokens").unwrap_or(0) + count("cache_read_input_tokens").unwrap_or(0);
    (read > 0).then_some(read)
}

/// The reply as the loop reads it, its usage counted against `window`; `read`
/// is what the step read when AI-Router said it at the end.
fn reply_from(mut reply: oai::ChatReply, read: Option<u64>, window: Option<u64>) -> AssistantReply {
    if let Some(read) = read {
        let usage = reply.usage.get_or_insert_with(|| json!({}));
        usage["prompt_tokens"] = json!(read);
    }
    let usage = reply.usage.as_ref().and_then(|usage| usage.get("prompt_tokens")).and_then(Value::as_u64).map(|prompt_tokens| ContextUsage {
        prompt_tokens,
        completion_tokens: reply.completion_tokens().unwrap_or(0),
        context_length: window,
    });
    AssistantReply {
        content: reply.content,
        thinking: reply.reasoning,
        tool_calls: reply.tool_calls,
        raw_chunk_count: reply.raw_chunk_count,
        finish: reply.finish_reason.as_deref().and_then(FinishReason::from_wire),
        usage,
        wire_blocks: reply.wire_blocks,
    }
}

/// What the lines of the stream say that `llm-wire`'s reader does not keep: the
/// waits (before the first piece), what the step read (`message_delta`), and the
/// code of an error event.
struct Lines {
    buffer: ai_contract::byte_lines::ByteLineBuffer,
    /// The waits are told before the reply's first piece; once another event
    /// came, no line is a wait.
    waits_over: bool,
    read: Option<u64>,
    error: Option<String>,
}

impl Lines {
    fn new() -> Self {
        Self { buffer: ai_contract::byte_lines::ByteLineBuffer::with_max_line(llm_wire::http::AI_STREAM_LINE_MAX_BYTES), waits_over: false, read: None, error: None }
    }

    /// The waits in `chunk`, as `(ahead, done)`. A line too long for the buffer
    /// is the accumulator's to refuse.
    fn push(&mut self, chunk: &[u8]) -> Vec<(u64, bool)> {
        let mut waits = Vec::new();
        for line in self.buffer.push(chunk).unwrap_or_default() {
            let Some(data) = line.strip_prefix("data:").map(str::trim).filter(|data| !data.is_empty()) else { continue };
            // A ping says nothing of the reply.
            if data.contains("\"ping\"") && !data.contains("delta") {
                continue;
            }
            // Most lines are pieces of the reply: only what may be one of the three is read.
            if !(data.contains("ai_router_wait") || data.contains("message_delta") || data.contains("\"error\"")) {
                self.waits_over = true;
                continue;
            }
            let event: Value = serde_json::from_str(data).unwrap_or(Value::Null);
            match event.get("type").and_then(Value::as_str) {
                Some("ai_router_wait") if !self.waits_over => {
                    waits.push((event.get("ahead").and_then(Value::as_u64).unwrap_or(0), event.get("done").and_then(Value::as_bool).unwrap_or(false)));
                }
                Some("message_delta") => {
                    self.waits_over = true;
                    if let Some(read) = event.get("usage").and_then(read_in) {
                        self.read = Some(read);
                    }
                }
                Some("error") => {
                    self.waits_over = true;
                    self.error = code_in(&event);
                }
                _ => self.waits_over = true,
            }
        }
        waits
    }
}

/// One step on AI-Router at `endpoint` (its base URL and the bound AI-Router
/// token): `messages` and `tools` in, the reply and the row that gave it out.
/// While streaming, the pieces and the waits go to `sink`, and `stop` ends the
/// step where it is (closing the connection stops the row).
pub async fn call(
    http: &reqwest::Client,
    endpoint: &oai::Endpoint,
    ask: &RouterAsk<'_>,
    messages: &[Value],
    tools: Option<&[Value]>,
    thinking: ThinkingMode,
    stream: bool,
    sink: &mut impl RouterSink,
    stop: impl Future<Output = ()>,
) -> Result<RouterAnswer, String> {
    tokio::pin!(stop);
    let silent = || format!("AI-Router said nothing for {} s", ask.idle.as_secs());
    // The thoughts sent back are the row's that answered before; with none, they
    // were made under the name the turn calls (`bind_blocks`).
    let made_by = ask.prefer.unwrap_or(ask.model);
    let mut body = ant::build_chat_body(&ant::ChatBody { model: ask.model, row: made_by, messages, tools, max_tokens: None, stream });
    if let Some(object) = body.as_object_mut() {
        object.remove("max_tokens");
    }
    ant::apply_thinking(&mut body, thinking, None);
    if let Some(user) = ask.end_user {
        body["metadata"] = json!({"user_id": user});
    }
    let mut request = ant::request(http, reqwest::Method::POST, endpoint, "messages").header("x-ai-priority", class_word(ask.class)).json(&body);
    if stream {
        request = request.header("x-ai-wait-events", "1");
    } else {
        request = request.timeout(WHOLE_STEP);
    }
    // A row's id comes from `X-AI-Row`, a header; one that is not one is not sent.
    if let Some(row) = ask.prefer.filter(|row| reqwest::header::HeaderValue::from_str(row).is_ok()) {
        request = request.header("x-ai-prefer-row", row);
    }
    // A streamed step's head comes with AI-Router's first wait or piece.
    let head = if stream { ask.idle } else { WHOLE_STEP };
    let response = tokio::select! {
        sent = tokio::time::timeout(head, request.send()) => sent.map_err(|_| silent())?.map_err(|error| unreached(&error))?,
        _ = &mut stop => return Ok(RouterAnswer::default()),
    };
    let status = response.status();
    if !status.is_success() {
        let body = ai_router_core::http::read_error_body(response).await;
        return Err(match code_of(&body) {
            Some(code) => format!("AI-Router refused the step: HTTP {} {code}", status.as_u16()),
            None => format!("AI-Router refused the step: HTTP {}", status.as_u16()),
        });
    }
    let row = response.headers().get("x-ai-row").and_then(|value| value.to_str().ok()).map(str::trim).filter(|row| !row.is_empty()).map(str::to_string);
    let (mut reply, read) = if stream {
        let mut accumulator = ant::StreamAccumulator::new();
        let mut lines = Lines::new();
        let mut bytes = response.bytes_stream();
        let mut sent_content_len = 0usize;
        loop {
            let item = tokio::select! {
                item = tokio::time::timeout(ask.idle, bytes.next()) => item.map_err(|_| silent())?,
                _ = &mut stop => None,
            };
            let Some(item) = item else { break };
            let chunk = item.map_err(|_| "the stream from AI-Router broke off".to_string())?;
            for (ahead, done) in lines.push(&chunk) {
                sink.waiting(ahead, done).await;
            }
            for event in accumulator.push(&chunk) {
                match event {
                    oai::StreamEvent::Content(text) => {
                        sent_content_len += text.len();
                        sink.content(&text).await;
                    }
                    oai::StreamEvent::Reasoning(text) => sink.thinking(&text).await,
                    oai::StreamEvent::ToolDraft(draft) => sink.tool_draft(&draft).await,
                    // Said before the reply only when the row said it then (an
                    // Anthropic row); 0 is AI-Router's "at the end".
                    oai::StreamEvent::PromptRead(prompt_tokens) if prompt_tokens > 0 => {
                        sink.prompt_read(ContextUsage { prompt_tokens, completion_tokens: 0, context_length: ask.window }).await
                    }
                    oai::StreamEvent::PromptRead(_) | oai::StreamEvent::Done => {}
                }
            }
            if accumulator.is_done() {
                break;
            }
        }
        let reply = accumulator.finish();
        if reply.error.is_some() {
            return Err(match lines.error {
                Some(code) => format!("AI-Router failed the step: {code}"),
                // A stream cut at a limit, or an error that named no code.
                None => "AI-Router failed the step".to_string(),
            });
        }
        // A last line cut off before its newline is applied by `finish` without its
        // delta handed back; the tail must not be lost on screen.
        if let Some(tail) = reply.content.get(sent_content_len..).filter(|tail| !tail.is_empty()) {
            sink.content(tail).await;
        }
        (reply, lines.read)
    } else {
        let payload = ai_router_core::http::read_json_capped(response, llm_wire::http::AI_RESPONSE_MAX_BYTES).await.map_err(|_| "AI-Router's answer could not be read".to_string())?;
        if payload.get("type").and_then(Value::as_str) == Some("error") {
            return Err(match code_in(&payload) {
                Some(code) => format!("AI-Router failed the step: {code}"),
                None => "AI-Router failed the step".to_string(),
            });
        }
        let read = payload.get("usage").and_then(read_in);
        (ant::parse_non_stream(&payload).map_err(|_| "AI-Router's answer could not be read".to_string())?, read)
    };
    // The thoughts go back to the row that made them: the one AI-Router says
    // answered (it leaves them out itself when another row takes the next step).
    ant::bind_blocks(&mut reply, &body, row.as_deref().unwrap_or(made_by));
    Ok(RouterAnswer { reply: reply_from(reply, read, ask.window), row })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_said_only_when_it_is_one() {
        for code in ["files_full", "rate_limited", "job_failed", "http_429", "a"] {
            assert_eq!(plain_code(code), Some(code));
        }
        for not in ["", "Rate_limited", "rate limited", "rate_limited http://127.0.0.1:1/x", "x\u{7}", "コード", &"a".repeat(65)] {
            assert_eq!(plain_code(not), None, "{not:?}");
        }
    }

    #[test]
    fn a_refusal_says_its_code_and_nothing_else() {
        assert_eq!(code_of(r#"{"type": "error", "error": {"type": "rate_limit_error", "code": "too_many_running", "message": "x"}}"#).as_deref(), Some("too_many_running"));
        assert_eq!(code_of(r#"{"type": "error", "error": {"type": "overloaded_error"}}"#).as_deref(), Some("overloaded_error"));
        assert_eq!(code_of(r#"{"type": "error", "error": {"code": "<script>http://x/"}}"#).as_deref(), Some("scripthttpx"));
        assert_eq!(code_of("not json"), None);
        assert_eq!((class_word(LeaseClass::Interactive), class_word(LeaseClass::UserJob)), ("interactive", "user_job"));
    }

    /// What a step read is `message_delta`'s (with what the cache served), and
    /// none when it says 0; the waits are read before the first piece only.
    #[test]
    fn the_lines_say_the_waits_what_was_read_and_the_code() {
        let mut lines = Lines::new();
        let event = |data: Value| format!("event: x\ndata: {data}\n\n");
        let waits = lines.push(event(json!({"type": "ai_router_wait", "ahead": 2, "done": false})).as_bytes());
        assert_eq!(waits, [(2, false)]);
        lines.push(event(json!({"type": "message_start", "message": {"usage": {"input_tokens": 0}}})).as_bytes());
        assert!(lines.push(event(json!({"type": "ai_router_wait", "ahead": 1, "done": false})).as_bytes()).is_empty(), "no wait after the reply began");
        lines.push(event(json!({"type": "message_delta", "usage": {"input_tokens": 100, "cache_read_input_tokens": 20, "output_tokens": 3}})).as_bytes());
        assert_eq!(lines.read, Some(120));
        lines.push(event(json!({"type": "error", "error": {"type": "overloaded_error", "code": "rows_busy", "message": "at http://x/"}})).as_bytes());
        assert_eq!(lines.error.as_deref(), Some("rows_busy"));
        assert_eq!(read_in(&json!({"input_tokens": 0, "output_tokens": 2})), None);
    }
}
