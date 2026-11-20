//! `GET /v1/dialogue`: a full-duplex speech-to-speech dialogue (the kind `dialogue`, the row's
//! engine is `haru-server`; dialogue-haru-2026-11-21.md, docs/backends/dialogue.md). A
//! WebSocket the router relays, message for message, to the engine.
//!
//! **The messages.** Audio is a *binary* message: exactly one frame, PCM16 little-endian, mono,
//! 24,000 Hz, 3,200 samples = [`FRAME_BYTES`] (6,400) bytes, both ways. Everything else is a
//! *text* message holding JSON with a `type` ([`Control`]): `start` (the first message, from the
//! caller), `wait`, `ready`, `text`, `error` and `end`. A frame of another length is an `error`
//! (`invalid`): the router and the engine close, nothing is cut or padded.
//!
//! **The handshake** is made through the caller's own `reqwest::Client` (the app's `ai` one,
//! which follows no redirect and uses no proxy), by `reqwest::Response::upgrade`: a plain
//! `GET` with the upgrade headers (HTTP/1.1 forced), the `101` and the `Sec-WebSocket-Accept` are
//! checked here, and the upgraded connection carries `tokio-tungstenite`'s framing
//! ([`Role::Client`](tokio_tungstenite::tungstenite::protocol::Role)). So a token goes where the
//! caller's client sends it and nowhere else, and nothing of this crate connects. A caller that
//! builds its client for HTTP/2 only, or through a proxy that does not pass an upgrade, is not
//! served by this call. A failed handshake is the router's HTTP error ([`Error::Status`]: `401`
//! for a token it does not know, [`Error::is_invalid_token`]); what is wrong after it comes as
//! an [`Event::Error`] and the end of the stream.
//!
//! **The limits** are the router's: `max_session_seconds` of the row (`end` with `time_limit`),
//! 15 seconds with no frame from the caller (`end` with `idle`), 10 seconds from the upgrade to
//! the `start` message. The caller sends a frame about every 133 milliseconds while it listens.

use crate::client::{status_error, without_url, RouterClient, CONTROL_TIMEOUT};
use crate::error::{Error, Result};
use crate::CallOptions;
use bytes::Bytes;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

/// The audio of a dialogue: PCM16 little-endian, mono, 24,000 Hz.
pub const SAMPLE_RATE: u32 = 24_000;
/// Samples in a frame; a frame is one binary message.
pub const FRAME_SAMPLES: usize = 3_200;
/// Bytes in a frame: `FRAME_SAMPLES` samples of 2 bytes.
pub const FRAME_BYTES: usize = FRAME_SAMPLES * 2;
/// The most a message may be on any of the three stretches.
pub const MESSAGE_MAX_BYTES: usize = 64 * 1024;
/// How long the router waits for `start` after the upgrade.
pub const START_WAIT_SECONDS: u64 = 10;
/// How long the router lets the caller send no frame.
pub const IDLE_SECONDS: u64 = 15;
/// The longest a field of a `card` may be, in characters.
pub const CARD_FIELD_MAX_CHARS: usize = 1_000;

/// The languages of a card (`language`).
pub const LANGUAGES: [&str; 9] = ["ja", "en", "zh", "ko", "es", "fr", "de", "pt", "ru"];

/// What the model is told of the character and the situation (the upstream `render_card`'s
/// fields); every field is optional, a text of at most [`CARD_FIELD_MAX_CHARS`] characters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// One of [`LANGUAGES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `female` or `male`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    /// `low`, `mid` or `high`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backchannel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relationship: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub situation: Option<String>,
}

/// The first message of a dialogue (`{"type":"start", ...}`), from the caller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Start {
    #[serde(default)]
    pub card: Card,
    /// A voice of the engine's configuration (`Engines::dialogue`'s `voices`); none: its default.
    #[serde(default)]
    pub voice: Option<String>,
    /// Rounded into 1 to 2 by the engine.
    #[serde(default = "Start::default_guidance_scale")]
    pub guidance_scale: f32,
    /// The model speaks first.
    #[serde(default)]
    pub speak_first: bool,
}

impl Default for Start {
    fn default() -> Self {
        Self { card: Card::default(), voice: None, guidance_scale: Self::default_guidance_scale(), speak_first: false }
    }
}

impl Start {
    fn default_guidance_scale() -> f32 {
        1.5
    }

    /// What is wrong with it, as the router and the engine read it (`None`: nothing).
    pub fn problem(&self) -> Option<&'static str> {
        let card = &self.card;
        let fields = [&card.persona, &card.name, &card.other_name, &card.relationship, &card.situation];
        if fields.into_iter().flatten().any(|text| text.chars().count() > CARD_FIELD_MAX_CHARS) {
            return Some("a field of the card is too long");
        }
        if card.language.as_deref().is_some_and(|language| !LANGUAGES.contains(&language)) {
            return Some("the card's language is not one the model speaks");
        }
        if card.gender.as_deref().is_some_and(|gender| !matches!(gender, "female" | "male")) {
            return Some("the card's gender is not female or male");
        }
        if card.backchannel.as_deref().is_some_and(|level| !matches!(level, "low" | "mid" | "high")) {
            return Some("the card's backchannel is not low, mid or high");
        }
        if self.voice.as_deref().is_some_and(|voice| voice.chars().count() > 64) {
            return Some("the voice's name is too long");
        }
        if !self.guidance_scale.is_finite() {
            return Some("guidance_scale is not a number");
        }
        None
    }
}

/// What the router is waiting for while it says `wait`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitStage {
    /// The row's slot (another session holds it).
    Slot,
    /// The GPU group (another model holds it).
    Queue,
    /// The engine loads its model.
    Loading,
}

/// Why a dialogue ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    /// The caller ended it.
    Client,
    /// The session ran as long as it may (`max_session_seconds`).
    TimeLimit,
    /// No frame came from the caller for [`IDLE_SECONDS`].
    Idle,
    /// The engine ended it.
    Done,
}

/// A text message of the dialogue, as JSON with a `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Control {
    /// Caller to engine, first.
    Start(Start),
    /// The router waits for the row's slot or the GPU (`ahead`: how many are before this
    /// session), or the engine loads its model (`ahead` 0). Zero or more, before `ready`.
    Wait { stage: WaitStage, #[serde(default)] ahead: u32 },
    /// Audio follows (the engine's frame 0 first).
    Ready { sample_rate: u32, frame_samples: u32, max_seconds: u32 },
    /// The model's words of the last frame (what it said, in pieces; the caller's own voice
    /// is not turned into text).
    Text { text: String },
    /// Then the connection closes. `code`: `invalid`, `unauthorized`, `not_allowed`, `busy`,
    /// `model_down`, `no_voice`, `engine_failed`, `timeout`.
    Error { code: String, #[serde(default)] message: String },
    /// Then the connection closes. Either side sends it.
    End { reason: EndReason },
}

impl Control {
    pub fn error(code: &str, message: &str) -> Self {
        Control::Error { code: code.to_string(), message: message.to_string() }
    }

    /// The message as it goes over the socket.
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).expect("a control message is JSON")
    }
}

/// What came from the router.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// One frame of the model's voice ([`FRAME_BYTES`] bytes).
    Audio(Bytes),
    Wait { stage: WaitStage, ahead: u32 },
    Ready { sample_rate: u32, frame_samples: u32, max_seconds: u32 },
    Text(String),
    /// The router or the engine refused or failed: the stream ends after it.
    Error { code: String, message: String },
    /// The dialogue ended: the stream ends after it.
    End(EndReason),
}

/// How a dialogue is asked for.
#[derive(Debug, Clone, Default)]
pub struct DialogueOptions {
    /// A row's id (`?model=`); none: the first row that is not down.
    pub model: Option<String>,
    /// The class (`X-AI-Priority`); a dialogue is `interactive` unless the token's default says
    /// otherwise.
    pub call: CallOptions,
}

type Socket = WebSocketStream<reqwest::Upgraded>;

/// An open dialogue: a way to send and a stream of what comes ([`Self::split`] for the two at once).
pub struct Dialogue {
    sender: DialogueSender,
    events: DialogueEvents,
}

/// The sending half of a dialogue.
pub struct DialogueSender {
    sink: SplitSink<Socket, Message>,
}

/// The receiving half: a [`Stream`] of [`Event`]s. It ends after an [`Event::Error`] or an
/// [`Event::End`], or when the connection closes (a connection that closes with neither is the
/// stream's `Err`, [`Error::Unreachable`]).
pub struct DialogueEvents {
    stream: SplitStream<Socket>,
    over: bool,
}

impl Dialogue {
    pub fn split(self) -> (DialogueSender, DialogueEvents) {
        (self.sender, self.events)
    }

    /// Send one frame of the caller's voice ([`DialogueSender::audio`]).
    pub async fn audio(&mut self, frame: &[u8]) -> Result<()> {
        self.sender.audio(frame).await
    }

    /// The next thing the router sent; none when the dialogue is over.
    pub async fn next(&mut self) -> Option<Result<Event>> {
        self.events.next().await
    }
}

impl DialogueSender {
    /// One frame of the caller's voice: exactly [`FRAME_BYTES`] bytes, or it is not sent
    /// ([`Error::Unreadable`]); the router would answer `invalid` and close.
    pub async fn audio(&mut self, frame: &[u8]) -> Result<()> {
        if frame.len() != FRAME_BYTES {
            return Err(Error::Unreadable(format!("a frame is {FRAME_BYTES} bytes, not {}", frame.len())));
        }
        self.send(Message::Binary(frame.to_vec())).await
    }

    /// Say the caller is done (`end` with `client`); the router closes after it.
    pub async fn end(&mut self) -> Result<()> {
        self.send(Message::Text(Control::End { reason: EndReason::Client }.to_text())).await
    }

    /// Close the socket (the router treats it as the caller's end).
    pub async fn close(&mut self) -> Result<()> {
        self.sink.close().await.map_err(|error| Error::Unreachable(error.to_string()))
    }

    async fn send(&mut self, message: Message) -> Result<()> {
        self.sink.send(message).await.map_err(|error| Error::Unreachable(error.to_string()))
    }
}

/// A sender as a [`Sink`] of binary frames would be the natural fit, but every message needs a
/// check of its length; so it is a method, and a caller that wants a sink wraps it.
impl DialogueEvents {
    fn read(message: Message) -> Option<Result<Event>> {
        match message {
            Message::Binary(frame) if frame.len() == FRAME_BYTES => Some(Ok(Event::Audio(Bytes::from(frame)))),
            Message::Binary(frame) => Some(Err(Error::Unreadable(format!("an audio message of {} bytes", frame.len())))),
            Message::Text(text) => Some(match serde_json::from_str::<Control>(&text) {
                Ok(Control::Wait { stage, ahead }) => Ok(Event::Wait { stage, ahead }),
                Ok(Control::Ready { sample_rate, frame_samples, max_seconds }) => Ok(Event::Ready { sample_rate, frame_samples, max_seconds }),
                Ok(Control::Text { text }) => Ok(Event::Text(text)),
                Ok(Control::Error { code, message }) => Ok(Event::Error { code, message }),
                Ok(Control::End { reason }) => Ok(Event::End(reason)),
                Ok(Control::Start(_)) | Err(_) => Err(Error::Unreadable("a control message that is not the router's".to_string())),
            }),
            _ => None,
        }
    }
}

impl Stream for DialogueEvents {
    type Item = Result<Event>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if self.over {
                return Poll::Ready(None);
            }
            match Pin::new(&mut self.stream).poll_next(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(None) | Poll::Ready(Some(Ok(Message::Close(_)))) => {
                    self.over = true;
                    return Poll::Ready(None);
                }
                Poll::Ready(Some(Err(error))) => {
                    self.over = true;
                    return Poll::Ready(Some(Err(Error::Unreachable(error.to_string()))));
                }
                Poll::Ready(Some(Ok(message))) => {
                    if let Some(read) = Self::read(message) {
                        if matches!(read, Ok(Event::Error { .. } | Event::End(_)) | Err(_)) {
                            self.over = true;
                        }
                        return Poll::Ready(Some(read));
                    }
                }
            }
        }
    }
}

impl Sink<Message> for DialogueSender {
    type Error = Error;

    fn poll_ready(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        Pin::new(&mut self.sink).poll_ready(cx).map_err(|error| Error::Unreachable(error.to_string()))
    }
    fn start_send(mut self: Pin<&mut Self>, item: Message) -> Result<()> {
        Pin::new(&mut self.sink).start_send(item).map_err(|error| Error::Unreachable(error.to_string()))
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        Pin::new(&mut self.sink).poll_flush(cx).map_err(|error| Error::Unreachable(error.to_string()))
    }
    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<()>> {
        Pin::new(&mut self.sink).poll_close(cx).map_err(|error| Error::Unreachable(error.to_string()))
    }
}

impl RouterClient {
    /// Open a dialogue and send its `start`. The router upgrades first and then waits for its
    /// turn (`Event::Wait`), so this returns as soon as the socket is open; the first thing to
    /// read is `Wait`s, then `Ready`, then the model's frame 0.
    ///
    /// Fails with the router's error when the handshake is refused (a token it does not know is
    /// `401`, [`Error::is_invalid_token`]) or [`Error::Unreachable`]; the checks that need the
    /// token's policy come after the upgrade, as an [`Event::Error`] (`not_allowed`, `busy`,
    /// `model_down`).
    pub async fn dialogue(&self, start: &Start, options: &DialogueOptions) -> Result<Dialogue> {
        if let Some(problem) = start.problem() {
            return Err(Error::Unreadable(problem.to_string()));
        }
        let key = generate_key();
        let mut request = self
            .request(reqwest::Method::GET, "/v1/dialogue")
            .version(reqwest::Version::HTTP_11)
            .header(reqwest::header::CONNECTION, "Upgrade")
            .header(reqwest::header::UPGRADE, "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", &key);
        if let Some(model) = options.model.as_deref().map(str::trim).filter(|model| !model.is_empty()) {
            request = request.query(&[("model", model)]);
        }
        let request = options.call.apply(request);
        let response = match tokio::time::timeout(CONTROL_TIMEOUT, request.send()).await {
            Ok(sent) => sent.map_err(|error| Error::Unreachable(without_url(error)))?,
            Err(_) => return Err(Error::Unreachable("the router did not answer in time".to_string())),
        };
        if response.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS {
            return Err(match response.status().is_success() {
                true => Error::Unreadable("the router did not upgrade the connection".to_string()),
                false => status_error(response).await,
            });
        }
        let accepted = response.headers().get("sec-websocket-accept").and_then(|value| value.to_str().ok()).map(str::to_string);
        if accepted.as_deref() != Some(derive_accept_key(key.as_bytes()).as_str()) {
            return Err(Error::Unreadable("the router's upgrade does not answer the handshake".to_string()));
        }
        let upgraded = response.upgrade().await.map_err(|error| Error::Unreachable(without_url(error)))?;
        let config = WebSocketConfig { max_message_size: Some(MESSAGE_MAX_BYTES), max_frame_size: Some(MESSAGE_MAX_BYTES), ..Default::default() };
        let socket = WebSocketStream::from_raw_socket(upgraded, Role::Client, Some(config)).await;
        let (sink, stream) = socket.split();
        let mut dialogue = Dialogue { sender: DialogueSender { sink }, events: DialogueEvents { stream, over: false } };
        dialogue.sender.send(Message::Text(Control::Start(start.clone()).to_text())).await?;
        Ok(dialogue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The messages read back as the spec spells them.
    #[test]
    fn the_messages_are_spelled_as_the_wire_says() {
        let start: Control = serde_json::from_str(r#"{"type":"start","card":{"language":"ja","persona":"p"},"voice":null,"guidance_scale":1.5,"speak_first":false}"#).unwrap();
        assert!(matches!(&start, Control::Start(start) if start.card.language.as_deref() == Some("ja") && start.problem().is_none()));
        assert_eq!(serde_json::from_str::<Control>(r#"{"type":"start"}"#).unwrap(), Control::Start(Start::default()));
        assert_eq!(serde_json::from_str::<Control>(r#"{"type":"wait","stage":"queue","ahead":2}"#).unwrap(), Control::Wait { stage: WaitStage::Queue, ahead: 2 });
        assert_eq!(Control::End { reason: EndReason::TimeLimit }.to_text(), r#"{"type":"end","reason":"time_limit"}"#);
        assert_eq!(Control::error("busy", "x").to_text(), r#"{"type":"error","code":"busy","message":"x"}"#);
        assert!(serde_json::from_str::<Control>(r#"{"type":"nope"}"#).is_err());
        let mut start = Start::default();
        start.card.gender = Some("x".to_string());
        assert!(start.problem().is_some());
        start.card.gender = None;
        start.card.persona = Some("あ".repeat(1001));
        assert!(start.problem().is_some());
    }
}
