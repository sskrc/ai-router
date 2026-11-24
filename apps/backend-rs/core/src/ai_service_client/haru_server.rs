//! haru-server's own API (`haru-server`, dialogue-haru-2026-11-21.md): the backend of the
//! full-duplex speech-to-speech dialogue (the repository `sskrc/haru-server`, the model
//! Haru-4B). `GET /health` (it loads nothing and is cheap), `POST /unload` (409 `busy` while a
//! session runs) and `GET /v1/dialogue`, a WebSocket: [`HaruServer::open_dialogue`].
//!
//! The key, if its operator set one, goes as `X-API-Key` (`RowServer::x_api_key`), on the
//! WebSocket's handshake too. The row's URL is a private address (`check_ai_endpoints`).
//! What the engine sends is not believed: `/health` is read up to a limit, its voices are
//! few and short, and a message over the socket is read up to [`MESSAGE_MAX_BYTES`].
//!
//! The WebSocket is opened here, over a connection of this crate's own: the handshake goes
//! to the address of the row's URL and nowhere else (a 3xx is a failed handshake, it is not
//! followed), no proxy of the environment is used, and a row whose URL is `https` is not
//! opened (nothing of this crate speaks TLS over a socket it opened; a private address needs
//! none).

use super::own_api::EngineState;
use crate::http::RowServer;
use serde::Deserialize;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::WebSocketStream;

pub use tokio_tungstenite::tungstenite::Message;

/// The audio the dialogue speaks: PCM16 little-endian, mono, 24,000 Hz, in frames of 3,200
/// samples (6,400 bytes), both ways.
pub const SAMPLE_RATE: u32 = 24_000;
pub const FRAME_SAMPLES: u32 = 3_200;
pub const FRAME_BYTES: usize = FRAME_SAMPLES as usize * 2;
/// The most a message of the socket may be (a frame is 6,400 bytes, a control message is small).
pub const MESSAGE_MAX_BYTES: usize = 64 * 1024;
/// How long the connection and the handshake may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

const HEALTH_MAX_BYTES: usize = crate::http::AI_STATUS_MAX_BYTES;
/// What `/health` may list of voices: this many, each of at most this many characters.
pub const VOICES_MAX: usize = 64;
pub const VOICE_NAME_MAX_CHARS: usize = 64;
const MESSAGE_MAX_CHARS: usize = 200;
/// What the model's memory can be: a figure that says more is not believed.
const VRAM_MAX_BYTES: u64 = 1 << 50;

/// The socket of an open dialogue, to haru-server.
pub type Socket = WebSocketStream<TcpStream>;

/// What `GET /health` says, as it is believed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Health {
    /// The model is loaded.
    pub ready: bool,
    /// A session runs.
    pub busy: bool,
    pub vram_bytes: Option<u64>,
    /// The voices of its configuration, by name, and the one that is the default.
    pub voices: Vec<String>,
    pub default_voice: Option<String>,
}

#[derive(Deserialize)]
struct RawHealth {
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    busy: bool,
    #[serde(default)]
    vram_bytes: Option<u64>,
    #[serde(default)]
    voices: Vec<String>,
    #[serde(default)]
    default_voice: Option<String>,
}

/// A voice name as it is believed: letters, digits and `_-. ` (no control characters), at most
/// [`VOICE_NAME_MAX_CHARS`].
fn is_voice_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= VOICE_NAME_MAX_CHARS && name.chars().all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | ' '))
}

impl RawHealth {
    fn believed(self) -> Health {
        let mut voices: Vec<String> = Vec::new();
        for voice in self.voices {
            if is_voice_name(&voice) && !voices.contains(&voice) && voices.len() < VOICES_MAX {
                voices.push(voice);
            }
        }
        Health {
            ready: self.ready,
            busy: self.busy,
            vram_bytes: self.vram_bytes.filter(|bytes| *bytes > 0 && *bytes <= VRAM_MAX_BYTES),
            default_voice: self.default_voice.filter(|voice| voices.contains(voice)),
            voices,
        }
    }
}

pub struct HaruServer {
    server: RowServer,
    api_key: Option<String>,
}

impl HaruServer {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: RowServer::x_api_key(client, base_url, api_key), api_key: api_key.map(str::trim).filter(|key| !key.is_empty()).map(str::to_string) }
    }

    /// `GET /health`: what the engine says of itself. It loads nothing.
    pub async fn health(&self, timeout: Duration) -> Result<Health, String> {
        let response = self.server.request(reqwest::Method::GET, "health").timeout(timeout).send().await.map_err(send_error)?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        let raw: RawHealth = crate::http::read_json_as_capped(response, HEALTH_MAX_BYTES).await.map_err(|error| format!("unexpected reply from haru-server: {error}"))?;
        Ok(raw.believed())
    }

    /// How it is: up, busy with a session, its model loaded, what the model takes of the device.
    pub async fn state(&self, timeout: Duration) -> Result<EngineState, String> {
        let health = self.health(timeout).await?;
        Ok(EngineState { busy: Some(health.busy), loaded: Some(health.ready), vram_bytes: health.vram_bytes.filter(|_| health.ready) })
    }

    /// `POST /unload`. A `409 busy` (a session runs) is a failure, which the caller leaves be.
    pub async fn unload(&self, timeout: Duration) -> Result<(), String> {
        let response = self.server.request(reqwest::Method::POST, "unload").timeout(timeout).send().await.map_err(send_error)?;
        if response.status().is_success() {
            return Ok(());
        }
        Err(failure(response).await)
    }

    /// Open `GET /v1/dialogue`: connect, then the handshake with the key as `X-API-Key`. The
    /// socket takes messages of at most [`MESSAGE_MAX_BYTES`].
    pub async fn open_dialogue(&self) -> Result<Socket, String> {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let base = self.server.base_url();
        let rest = base.strip_prefix("http://").ok_or_else(|| "haru-server is reached over http only".to_string())?;
        let target = format!("ws://{}/v1/dialogue", rest.trim_end_matches('/'));
        let mut request = target.into_client_request().map_err(|error| format!("the address of haru-server is not usable: {error}"))?;
        if let Some(key) = &self.api_key {
            request.headers_mut().insert(crate::http::ENGINE_KEY_HEADER, key.parse().map_err(|_| "the key of the row is not a header value".to_string())?);
        }
        let address = dialogue_address(base)?;
        let config = WebSocketConfig { max_message_size: Some(MESSAGE_MAX_BYTES), max_frame_size: Some(MESSAGE_MAX_BYTES), ..Default::default() };
        let connecting = async {
            let stream = TcpStream::connect(&address).await.map_err(|error| format!("haru-server did not answer: {error}"))?;
            stream.set_nodelay(true).ok();
            tokio_tungstenite::client_async_with_config(request, stream, Some(config)).await.map(|(socket, _)| socket).map_err(|error| format!("haru-server refused the dialogue: {}", handshake_error(&error)))
        };
        tokio::time::timeout(CONNECT_TIMEOUT, connecting).await.map_err(|_| "haru-server did not answer in time".to_string())?
    }
}

/// Where the socket of the dialogue connects: the host and port of the row's address, the port
/// 80 when it does not say one. A bracketed IPv6 address keeps its brackets (`[::1]:80`), and
/// what is before an `@` is not taken for the host (issue-audit-fixes-2026-11-24.md).
fn dialogue_address(base: &str) -> Result<String, String> {
    let unusable = || "the address of haru-server is not usable".to_string();
    let url = url::Url::parse(base).map_err(|_| unusable())?;
    let host = url.host_str().ok_or_else(unusable)?;
    let port = url.port_or_known_default().ok_or_else(unusable)?;
    Ok(format!("{host}:{port}"))
}

/// What a failed handshake says, as a line: the status of an answer that was not `101`.
fn handshake_error(error: &tokio_tungstenite::tungstenite::Error) -> String {
    match error {
        tokio_tungstenite::tungstenite::Error::Http(response) => format!("HTTP {}", response.status().as_u16()),
        other => other.to_string().chars().take(MESSAGE_MAX_CHARS).collect(),
    }
}

async fn failure(response: reqwest::Response) -> String {
    let status = response.status().as_u16();
    let body = crate::http::read_error_body(response).await;
    let said = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|value| {
        let error = value.get("error")?;
        let code = error.get("code")?.as_str().filter(|code| code.len() <= 32 && code.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))?;
        Some(format!("HTTP {status} {code}"))
    });
    said.unwrap_or_else(|| format!("HTTP {status}"))
}

fn send_error(error: reqwest::Error) -> String {
    // reqwest's text names the URL: the message goes to the logs and may reach a user (SR-51).
    format!("haru-server did not answer: {}", error.without_url())
}

#[cfg(test)]
mod tests;
