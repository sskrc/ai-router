//! The turns of the chat's harness (ai-router-2026-11-01.md section 7): the app
//! starts one with the conversation so far, reads its events as they come, answers
//! the calls the router makes of the app's own tools (`host_tool_call`), and sends
//! the user's decision on a card.
//!
//! The router keeps no conversation: what a turn ends with (`turn_end`'s
//! `transcript_append`) is the app's to store and to send back next time.
//!
//! The bodies and the events are JSON the harness defines; they are passed
//! as they are (a body is any `Serialize`, an event's `data` a `serde_json::Value`),
//! and the app that runs the turns reads them into the harness's types.

use crate::client::{RouterClient, CONTROL_TIMEOUT};
use crate::error::{Error, Result};
use ai_contract::byte_lines::ByteLineBuffer;
use futures::StreamExt;
use reqwest::Method;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;

/// One event of a turn: `id:` (its number), `event:` (its type) and `data:`.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnEvent {
    /// Its number in the turn: where to follow it from after a break (`after`).
    pub seq: u64,
    /// `turn_started`, `content`, `tool_start`, `host_tool_call`, `turn_end`, ...
    pub kind: String,
    /// The event as the router sent it, `type` and `seq` among its fields.
    pub data: Value,
}

/// The events of a turn, read as they arrive.
pub struct TurnStream {
    turn_id: Option<String>,
    body: futures::stream::BoxStream<'static, std::result::Result<bytes::Bytes, reqwest::Error>>,
    lines: ByteLineBuffer,
    block: SseBlock,
    ready: VecDeque<TurnEvent>,
    over: bool,
}

impl std::fmt::Debug for TurnStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnStream").field("turn_id", &self.turn_id).finish()
    }
}

impl TurnStream {
    fn new(response: reqwest::Response) -> Self {
        let turn_id = response.headers().get("x-turn-id").and_then(|value| value.to_str().ok()).map(str::to_string);
        Self {
            turn_id,
            body: response.bytes_stream().boxed(),
            lines: ByteLineBuffer::default(),
            block: SseBlock::default(),
            ready: VecDeque::new(),
            over: false,
        }
    }

    /// The turn's id (`X-Turn-Id`), to follow it again, answer its calls and stop it by.
    pub fn turn_id(&self) -> Option<&str> {
        self.turn_id.as_deref()
    }

    /// The next event; None when the stream ended (the turn is over, or the connection
    /// closed: a turn that is not over is followed again from its last `seq`).
    pub async fn next(&mut self) -> Option<Result<TurnEvent>> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Some(Ok(event));
            }
            if self.over {
                return None;
            }
            match self.body.next().await {
                Some(Ok(chunk)) => match self.lines.push(&chunk) {
                    Ok(lines) => self.take(lines),
                    Err(error) => {
                        self.over = true;
                        return Some(Err(Error::Unreadable(error.to_string())));
                    }
                },
                Some(Err(error)) => {
                    self.over = true;
                    return Some(Err(Error::Unreachable(error.without_url().to_string())));
                }
                None => {
                    self.over = true;
                    let last = self.lines.finish();
                    self.take(last.into_iter().collect());
                    // A last event the stream ended without a blank line after.
                    if let Some(event) = self.block.finish() {
                        self.ready.push_back(event);
                    }
                }
            }
        }
    }

    fn take(&mut self, lines: Vec<String>) {
        for line in lines {
            if let Some(event) = self.block.line(&line) {
                self.ready.push_back(event);
            }
        }
    }
}

/// The lines of one event of a server-sent stream, put together.
#[derive(Default)]
struct SseBlock {
    id: Option<u64>,
    kind: Option<String>,
    data: Vec<String>,
}

impl SseBlock {
    /// A line of the stream; the event it finished (a blank line ends one).
    fn line(&mut self, line: &str) -> Option<TurnEvent> {
        if line.is_empty() {
            return self.finish();
        }
        // A comment (a keep-alive) is for the connection.
        if line.starts_with(':') {
            return None;
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "id" => self.id = value.trim().parse().ok(),
            "event" => self.kind = Some(value.trim().to_string()),
            "data" => self.data.push(value.to_string()),
            _ => {}
        }
        None
    }

    fn finish(&mut self) -> Option<TurnEvent> {
        let block = std::mem::take(self);
        if block.data.is_empty() {
            return None;
        }
        let data: Value = serde_json::from_str(&block.data.join("\n")).ok()?;
        let kind = block.kind.or_else(|| data.get("type").and_then(Value::as_str).map(str::to_string))?;
        let seq = block.id.or_else(|| data.get("seq").and_then(Value::as_u64)).unwrap_or(0);
        Some(TurnEvent { seq, kind, data })
    }
}

impl RouterClient {
    /// Start a turn (`body`: the model, the messages, the input, the tools of the app ...) and
    /// read its events. Dropping the stream does not stop the turn: it runs to its end
    /// and can be followed again ([`RouterClient::follow_turn`]); [`RouterClient::stop_turn`] stops it.
    pub async fn start_turn(&self, body: &impl Serialize) -> Result<TurnStream> {
        let response = self.send_untimed(self.request(Method::POST, "/v1/turns").json(body)).await?;
        Ok(TurnStream::new(response))
    }

    /// The events of the turn `id` after the number `after` (none: from the first), and those still to come.
    pub async fn follow_turn(&self, id: &str, after: Option<u64>) -> Result<TurnStream> {
        let mut request = self.request(Method::GET, &format!("/v1/turns/{id}/stream"));
        if let Some(after) = after {
            request = request.query(&[("after", after)]);
        }
        Ok(TurnStream::new(self.send_untimed(request).await?))
    }

    /// The app's answer to a call of its tool: the call's `call_id` and the outcome the harness reads.
    /// `call_not_waiting` is an error: it ran out of time, or was answered already.
    pub async fn answer_host_call(&self, turn_id: &str, call_id: &str, outcome: &impl Serialize) -> Result<()> {
        let body = json!({"call_id": call_id, "outcome": outcome});
        self.send(self.request(Method::POST, &format!("/v1/turns/{turn_id}/host-results")).json(&body), CONTROL_TIMEOUT).await.map(|_| ())
    }

    /// The user's decision on the card that stopped the turn `turn_id`: a turn's body with
    /// `decision` in it, and the events of the turn that goes on from it.
    pub async fn decide(&self, turn_id: &str, body: &impl Serialize) -> Result<TurnStream> {
        let response = self.send_untimed(self.request(Method::POST, &format!("/v1/turns/{turn_id}/decisions")).json(body)).await?;
        Ok(TurnStream::new(response))
    }

    /// Stop the turn `id`. Whether it was still running.
    pub async fn stop_turn(&self, id: &str) -> Result<bool> {
        let answer: Value = self.call(self.request(Method::POST, &format!("/v1/turns/{id}/stop")), CONTROL_TIMEOUT).await?;
        Ok(answer.get("stopped").and_then(Value::as_bool).unwrap_or(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(text: &str) -> Vec<TurnEvent> {
        let mut block = SseBlock::default();
        let mut buffer = ByteLineBuffer::default();
        let mut found = Vec::new();
        let mut lines = buffer.push(text.as_bytes()).unwrap();
        lines.extend(buffer.finish());
        for line in lines {
            found.extend(block.line(&line));
        }
        found.extend(block.finish());
        found
    }

    /// An event is its three fields; a keep-alive comment is nothing, and the type is the
    /// data's own when there is no `event:` line.
    #[test]
    fn events_are_read_from_their_lines() {
        let found = events(": keep-alive\n\nid: 3\nevent: content\ndata: {\"type\":\"content\",\"seq\":3,\"content\":\"hi\"}\n\ndata: {\"type\":\"turn_end\",\"seq\":4}\n\n");
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].seq, found[0].kind.as_str(), found[0].data["content"].as_str()), (3, "content", Some("hi")));
        assert_eq!((found[1].seq, found[1].kind.as_str()), (4, "turn_end"), "number and type from the data");
    }

    /// A data of several lines is one JSON, and a last event without its blank line still comes.
    #[test]
    fn a_last_event_without_a_blank_line_is_taken() {
        let found = events("event: a\ndata: {\"x\":\ndata: 1}\n\nevent: b\ndata: {}");
        assert_eq!(found.iter().map(|event| event.kind.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(found[0].data["x"], 1);
    }
}
