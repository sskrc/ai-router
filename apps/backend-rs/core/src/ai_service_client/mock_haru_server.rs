//! A server that speaks haru-server's API, for the tests only (`haru_server::HaruServer`, the
//! router's `GET /v1/dialogue`): `GET /health`, `POST /unload` and `GET /v1/dialogue`, a
//! WebSocket (dialogue-haru-2026-11-21.md).
//!
//! A session waits for the `start` text, says `wait` (loading) as many times as
//! [`HaruBehavior::loading_waits`], then `ready` and the model's frame 0 (silence), and answers
//! each frame of the user with a frame of its own and a `text`. A text `end` is answered with an
//! `end` (`done`) and the close. With a key set, every route wants it as `X-API-Key`.
//! A test reads what happened: the `start` messages it got, the frames, the sessions open now.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// What the mock does.
#[derive(Debug, Clone)]
pub struct HaruBehavior {
    /// `wait` (loading) messages before `ready`.
    pub loading_waits: u32,
    pub voices: Vec<String>,
    pub default_voice: Option<String>,
    /// `/health` says the model is loaded.
    pub ready: bool,
    /// The session ends (the server closes the socket) after this many frames of the user.
    pub close_after_frames: Option<usize>,
    /// The session answers a frame with this many bytes (a frame of the wrong length).
    pub answer_bytes: usize,
}

impl Default for HaruBehavior {
    fn default() -> Self {
        Self { loading_waits: 0, voices: vec!["haru".to_string()], default_voice: Some("haru".to_string()), ready: true, close_after_frames: None, answer_bytes: 6400 }
    }
}

#[derive(Default)]
struct Server {
    key: Option<String>,
    behavior: Mutex<HaruBehavior>,
    open: AtomicUsize,
    total: AtomicUsize,
    frames: AtomicUsize,
    starts: Mutex<Vec<String>>,
    ends: Mutex<Vec<String>>,
}

/// A running mock of haru-server.
pub struct MockHaru {
    /// Its base URL (a row's `url`).
    pub url: String,
    server: Arc<Server>,
}

impl MockHaru {
    pub async fn start() -> Self {
        Self::start_with(None).await
    }

    pub async fn start_keyed(key: &str) -> Self {
        Self::start_with(Some(key.to_string())).await
    }

    async fn start_with(key: Option<String>) -> Self {
        let server = Arc::new(Server { key, ..Server::default() });
        let app = axum::Router::new().route("/health", get(health)).route("/unload", post(unload)).route("/v1/dialogue", get(dialogue)).with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock");
        let address = listener.local_addr().expect("the mock's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url: format!("http://{address}"), server }
    }

    /// The AI client the backend uses.
    pub fn client(&self) -> reqwest::Client {
        crate::http::Clients::new().expect("the AI client").ai
    }

    pub fn set(&self, behavior: HaruBehavior) {
        *self.server.behavior.lock() = behavior;
    }

    /// Sessions open now.
    pub fn open_sessions(&self) -> usize {
        self.server.open.load(Ordering::SeqCst)
    }

    /// Sessions opened so far.
    pub fn sessions(&self) -> usize {
        self.server.total.load(Ordering::SeqCst)
    }

    /// Frames of the user it has received.
    pub fn frames(&self) -> usize {
        self.server.frames.load(Ordering::SeqCst)
    }

    /// The `start` texts it received, as they came.
    pub fn starts(&self) -> Vec<String> {
        self.server.starts.lock().clone()
    }

    /// The reasons of the `end` messages it received.
    pub fn ends(&self) -> Vec<String> {
        self.server.ends.lock().clone()
    }
}

fn allowed(server: &Server, headers: &HeaderMap) -> bool {
    server.key.as_deref().is_none_or(|key| headers.get("x-api-key").and_then(|value| value.to_str().ok()) == Some(key))
}

fn refused() -> Response {
    (StatusCode::UNAUTHORIZED, Json(json!({"error": {"code": "unauthorized", "message": "no"}}))).into_response()
}

async fn health(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if !allowed(&server, &headers) {
        return refused();
    }
    let behavior = server.behavior.lock().clone();
    Json(json!({
        "ready": behavior.ready, "busy": server.open.load(Ordering::SeqCst) > 0, "sessions": server.open.load(Ordering::SeqCst), "max_sessions": 1,
        "vram_bytes": behavior.ready.then_some(12_000_000_000u64), "model": "higurashi-ai/Haru-4B", "voices": behavior.voices, "default_voice": behavior.default_voice,
    }))
    .into_response()
}

async fn unload(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    if !allowed(&server, &headers) {
        return refused();
    }
    if server.open.load(Ordering::SeqCst) > 0 {
        return (StatusCode::CONFLICT, Json(json!({"error": {"code": "busy", "message": "a session runs"}}))).into_response();
    }
    Json(json!({"ok": true})).into_response()
}

async fn dialogue(State(server): State<Arc<Server>>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    if !allowed(&server, &headers) {
        return refused();
    }
    upgrade.on_upgrade(move |socket| session(server, socket))
}

struct Open(Arc<Server>);
impl Drop for Open {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn session(server: Arc<Server>, mut socket: WebSocket) {
    server.open.fetch_add(1, Ordering::SeqCst);
    server.total.fetch_add(1, Ordering::SeqCst);
    let _open = Open(server.clone());
    let behavior = server.behavior.lock().clone();
    let Some(Ok(Message::Text(start))) = socket.recv().await else {
        return;
    };
    server.starts.lock().push(start);
    for ahead in (0..behavior.loading_waits).rev() {
        let _ = socket.send(Message::Text(json!({"type": "wait", "stage": "loading", "ahead": ahead}).to_string())).await;
    }
    let ready = json!({"type": "ready", "sample_rate": 24000, "frame_samples": 3200, "max_seconds": 1800});
    if socket.send(Message::Text(ready.to_string())).await.is_err() || socket.send(Message::Binary(vec![0; 6400])).await.is_err() {
        return;
    }
    let mut counted = 0usize;
    while let Some(Ok(message)) = socket.recv().await {
        match message {
            Message::Binary(_) => {
                counted += 1;
                server.frames.fetch_add(1, Ordering::SeqCst);
                if socket.send(Message::Binary(vec![1; behavior.answer_bytes])).await.is_err() || socket.send(Message::Text(json!({"type": "text", "text": counted.to_string()}).to_string())).await.is_err() {
                    return;
                }
                if behavior.close_after_frames.is_some_and(|limit| counted >= limit) {
                    return;
                }
            }
            Message::Text(text) => {
                let said: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
                if said["type"] == "end" {
                    server.ends.lock().push(said["reason"].as_str().unwrap_or_default().to_string());
                    let _ = socket.send(Message::Text(json!({"type": "end", "reason": "done"}).to_string())).await;
                    return;
                }
            }
            Message::Close(_) => return,
            _ => {}
        }
    }
}
