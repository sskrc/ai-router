//! A server that speaks TripoSR's API (`:8000`, as its own documentation has it), for the tests only: the backend's side
//! of a `triposr` row is tried against it (`triposr::Triposr` and the job `mesh`).
//!
//! It keeps TripoSR's shapes where the backend reads them: the `X-API-Key` that
//! every route asks for (401), `GET /status`, `POST /load`, `POST /unload` (which
//! **waits for an inference in flight**, as the engine's one lock makes it),
//! and `POST /generate` with its multipart fields checked the engine's way (400)
//! and its 507. An inference is a task of its own, so **a connection that is cut
//! does not stop it** (the engine has no way to): a test sees it in
//! [`MockTriposr::in_flight`] and [`MockTriposr::peak_in_flight`]. A test turns
//! the misbehaviours on with [`MockTriposr::set`]: a slow or held inference, a
//! mesh that is not one, a body without end, a cut connection, a 507.

use axum::body::Body;
use axum::extract::{Multipart, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// What `POST /generate` answers with once the inference is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockMesh {
    /// A glb or an obj, as asked.
    Valid,
    /// Bytes that are neither (with a NUL), under the format's own content type.
    Garbage,
    /// A glb whose header says another length than the file has.
    WrongLength,
    /// An obj with a NUL in it (a glb asked for gets a valid one).
    WithNul,
    /// A body that goes on for this many bytes (a glb that says so, or an obj of vertices): what a limit is for.
    Oversized(u64),
    /// The connection dies halfway through the body.
    CutMidway,
    /// The body stops halfway and the connection stays open (a transfer that stalls).
    StallMidway,
    /// A valid mesh under a content type the engine does not document.
    WrongContentType,
    /// 507: the engine's CUDA memory (it lets its model go).
    OutOfMemory,
    /// 400: the engine does not take the picture.
    BadRequest,
}

/// What the server does wrong, or how long it takes.
#[derive(Debug, Clone)]
pub struct TriposrBehavior {
    pub mesh: MockMesh,
    /// How long an inference takes.
    pub inference_ms: u64,
    /// An inference does not end until [`MockTriposr::release`].
    pub hold: bool,
    /// What `/status` says the model takes while it is on the device.
    pub vram_reserved_mb: f64,
    /// `/status` does not answer while an inference runs (an engine whose status waits for its lock).
    pub status_waits: bool,
}

impl Default for TriposrBehavior {
    fn default() -> Self {
        Self { mesh: MockMesh::Valid, inference_ms: 0, hold: false, vram_reserved_mb: 3050.0, status_waits: false }
    }
}

/// What the last `POST /generate` carried.
#[derive(Debug, Clone, Default)]
pub struct SeenForm {
    /// The text fields (`format`, `mc_resolution`, `remove_background`, `foreground_ratio`).
    pub fields: HashMap<String, String>,
    pub image: Vec<u8>,
    pub image_type: String,
    /// The `X-API-Key` it came with.
    pub key: Option<String>,
}

#[derive(Default)]
struct Server {
    key: Option<String>,
    behavior: Mutex<TriposrBehavior>,
    requests: Mutex<HashMap<String, usize>>,
    last_form: Mutex<Option<SeenForm>>,
    on_gpu: AtomicBool,
    started: AtomicUsize,
    finished: AtomicUsize,
    in_flight: AtomicUsize,
    peak_in_flight: AtomicUsize,
    sent: AtomicU64,
    release: tokio::sync::Notify,
}

/// A running mock of TripoSR.
pub struct MockTriposr {
    /// Its base URL (a row's `url`).
    pub url: String,
    server: Arc<Server>,
}

/// The glb the mock makes: a header and a small JSON chunk ([`GLB_LEN`] bytes).
pub fn glb_bytes() -> Vec<u8> {
    glb_with_length(GLB_LEN as u32)
}

/// The length of [`glb_bytes`]: 12 of header, 8 of the chunk's, and the JSON padded to a multiple of 4.
pub const GLB_LEN: usize = 12 + 8 + 28;

fn glb_with_length(length: u32) -> Vec<u8> {
    // 27 bytes and a space: the chunk is a multiple of 4.
    let json = b"{\"asset\":{\"version\":\"2.0\"}} ";
    debug_assert_eq!(json.len(), 28);
    let mut glb = b"glTF".to_vec();
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&length.to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    glb.extend_from_slice(json);
    glb
}

/// The obj the mock makes: a triangle.
pub fn obj_text() -> String {
    "# the mock\no mesh\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvn 0 0 1\nf 1//1 2//1 3//1\n".to_string()
}

/// Every request is counted by its path, and asked for the key when the mock has one.
async fn counted(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
    *server.requests.lock().entry(request.uri().path().to_string()).or_default() += 1;
    if let Some(key) = &server.key {
        if request.headers().get("x-api-key").and_then(|value| value.to_str().ok()) != Some(key) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"detail": "invalid or missing API key"}))).into_response();
        }
    }
    next.run(request).await
}

fn status_json(server: &Server) -> Value {
    let on_gpu = server.on_gpu.load(Ordering::SeqCst);
    let mut status = json!({"device": "cuda:0", "model_in_memory": true, "model_on_gpu": on_gpu, "idle_timeout_sec": 0, "idle_for_sec": 1.5});
    if on_gpu {
        status["vram_reserved_mb"] = json!(server.behavior.lock().vram_reserved_mb);
        status["vram_total_mb"] = json!(22905.9);
    }
    status
}

async fn status(State(server): State<Arc<Server>>) -> Json<Value> {
    while server.behavior.lock().status_waits && server.in_flight.load(Ordering::SeqCst) > 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    Json(status_json(&server))
}

async fn load(State(server): State<Arc<Server>>) -> Json<Value> {
    server.on_gpu.store(true, Ordering::SeqCst);
    Json(status_json(&server))
}

/// The engine's lock: an unload waits for an inference to be over.
async fn unload(State(server): State<Arc<Server>>) -> Json<Value> {
    while server.in_flight.load(Ordering::SeqCst) > 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    server.on_gpu.store(false, Ordering::SeqCst);
    Json(status_json(&server))
}

fn detail(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({"detail": text}))).into_response()
}

async fn generate(State(server): State<Arc<Server>>, headers: HeaderMap, mut multipart: Multipart) -> Response {
    let mut seen = SeenForm { key: headers.get("x-api-key").and_then(|value| value.to_str().ok()).map(str::to_string), ..SeenForm::default() };
    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        if name == "image" {
            seen.image_type = field.content_type().unwrap_or_default().to_string();
            seen.image = field.bytes().await.map(|bytes| bytes.to_vec()).unwrap_or_default();
        } else if let Ok(text) = field.text().await {
            seen.fields.insert(name, text);
        }
    }
    let field = |name: &str| seen.fields.get(name).map(String::as_str);
    let valid = matches!(field("format"), Some("glb" | "obj"))
        && field("mc_resolution").and_then(|text| text.parse::<u32>().ok()).is_some_and(|value| (32..=320).contains(&value))
        && matches!(field("remove_background"), Some("true" | "false"))
        && field("foreground_ratio").and_then(|text| text.parse::<f64>().ok()).is_some_and(|value| (0.5..=1.0).contains(&value))
        && !seen.image.is_empty();
    let format = field("format").unwrap_or("glb").to_string();
    *server.last_form.lock() = Some(seen);
    if !valid {
        return detail(StatusCode::BAD_REQUEST, "format, mc_resolution or foreground_ratio is out of range, or the image is invalid");
    }
    // The inference is a task of its own: a client that goes away does not stop it.
    let behavior = server.behavior.lock().clone();
    let inference = {
        let server = server.clone();
        let behavior = behavior.clone();
        tokio::spawn(async move {
            server.started.fetch_add(1, Ordering::SeqCst);
            server.on_gpu.store(true, Ordering::SeqCst);
            let now = server.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            server.peak_in_flight.fetch_max(now, Ordering::SeqCst);
            if behavior.hold {
                server.release.notified().await;
            } else {
                tokio::time::sleep(Duration::from_millis(behavior.inference_ms)).await;
            }
            if behavior.mesh == MockMesh::OutOfMemory {
                server.on_gpu.store(false, Ordering::SeqCst);
            }
            server.in_flight.fetch_sub(1, Ordering::SeqCst);
            server.finished.fetch_add(1, Ordering::SeqCst);
        })
    };
    let _ = inference.await;
    answer(&server, &behavior.mesh, &format)
}

fn mesh_response(content_type: &str, body: Body) -> Response {
    (StatusCode::OK, [(header::CONTENT_TYPE, content_type.to_string())], body).into_response()
}

fn content_type_of(format: &str) -> &'static str {
    if format == "obj" {
        "text/plain; charset=utf-8"
    } else {
        "model/gltf-binary"
    }
}

fn valid_mesh(format: &str) -> Vec<u8> {
    if format == "obj" {
        obj_text().into_bytes()
    } else {
        glb_bytes()
    }
}

/// A body of `length` bytes sent in pieces, counted as they go.
fn endless(server: &Arc<Server>, head: Vec<u8>, filler: &'static [u8], length: u64) -> Body {
    let server = server.clone();
    let pieces = futures::stream::unfold((Some(head), 0u64), move |(head, sent)| {
        let server = server.clone();
        async move {
            let piece = match head {
                Some(head) => head,
                None if sent >= length => return None,
                None => filler.repeat(64 * 1024 / filler.len()),
            };
            let sent = sent + piece.len() as u64;
            server.sent.fetch_add(piece.len() as u64, Ordering::SeqCst);
            tokio::task::yield_now().await;
            Some((Ok::<_, std::io::Error>(axum::body::Bytes::from(piece)), (None, sent)))
        }
    });
    Body::from_stream(pieces)
}

fn answer(server: &Arc<Server>, mesh: &MockMesh, format: &str) -> Response {
    let ok_type = content_type_of(format);
    match mesh {
        MockMesh::Valid => mesh_response(ok_type, Body::from(valid_mesh(format))),
        MockMesh::Garbage => mesh_response(ok_type, Body::from(b"\x00\x01 this is not a mesh \x02".to_vec())),
        MockMesh::WrongLength if format == "glb" => mesh_response(ok_type, Body::from(glb_with_length(GLB_LEN as u32 + 10))),
        MockMesh::WrongLength => mesh_response(ok_type, Body::from(valid_mesh(format))),
        MockMesh::WithNul if format == "obj" => mesh_response(ok_type, Body::from([obj_text().into_bytes(), vec![0]].concat())),
        MockMesh::WithNul => mesh_response(ok_type, Body::from(valid_mesh(format))),
        MockMesh::Oversized(length) if format == "obj" => mesh_response(ok_type, endless(server, obj_text().into_bytes(), b"v 0 0 0\n", *length)),
        MockMesh::Oversized(length) => mesh_response(ok_type, endless(server, glb_with_length((*length).min(u64::from(u32::MAX)) as u32)[..].to_vec(), &[0; 8], *length)),
        MockMesh::CutMidway => {
            let whole = valid_mesh(format);
            let half = whole[..whole.len() / 2].to_vec();
            // The first half is sent (and flushed) before the engine dies.
            let pieces = futures::StreamExt::chain(
                futures::stream::iter(vec![Ok(axum::body::Bytes::from(half))]),
                futures::stream::once(async {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    Err(std::io::Error::other("the engine died"))
                }),
            );
            let mut response = mesh_response(ok_type, Body::from_stream(pieces));
            // It said how long the body was, and then did not send it.
            response.headers_mut().insert(header::CONTENT_LENGTH, whole.len().into());
            response
        }
        MockMesh::StallMidway => {
            let whole = valid_mesh(format);
            let half = whole[..whole.len() / 2].to_vec();
            let pieces = futures::StreamExt::chain(futures::stream::iter(vec![Ok::<_, std::io::Error>(axum::body::Bytes::from(half))]), futures::stream::pending());
            let mut response = mesh_response(ok_type, Body::from_stream(pieces));
            response.headers_mut().insert(header::CONTENT_LENGTH, whole.len().into());
            response
        }
        MockMesh::WrongContentType => mesh_response("application/json", Body::from(valid_mesh(format))),
        MockMesh::OutOfMemory => detail(StatusCode::INSUFFICIENT_STORAGE, "CUDA out of memory; lower mc_resolution"),
        MockMesh::BadRequest => detail(StatusCode::BAD_REQUEST, "the image is invalid"),
    }
}

impl MockTriposr {
    /// A server with no key (`--no-auth`).
    pub async fn start() -> Self {
        Self::run(None).await
    }

    /// A server whose `TRIPOSR_API_KEY` is `key`: every route answers 401 without it.
    pub async fn start_with_key(key: &str) -> Self {
        Self::run(Some(key.to_string())).await
    }

    async fn run(key: Option<String>) -> Self {
        let server = Arc::new(Server { key, ..Server::default() });
        let app = axum::Router::new()
            .route("/status", get(status))
            .route("/load", post(load))
            .route("/unload", post(unload))
            .route("/generate", post(generate))
            .layer(axum::extract::DefaultBodyLimit::disable())
            .layer(axum::middleware::from_fn_with_state(server.clone(), counted))
            .with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock");
        let address = listener.local_addr().expect("the mock's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url: format!("http://{address}"), server }
    }

    /// The AI client the backend uses.
    pub fn client(&self) -> reqwest::Client {
        crate::http::Clients::new(None).expect("the AI client").ai
    }

    pub fn set(&self, behavior: TriposrBehavior) {
        *self.server.behavior.lock() = behavior;
    }

    /// How many requests reached `path` (`/status`, ...), the refused ones too.
    pub fn requests(&self, path: &str) -> usize {
        self.server.requests.lock().get(path).copied().unwrap_or(0)
    }

    /// What the last `POST /generate` carried.
    pub fn last_form(&self) -> Option<SeenForm> {
        self.server.last_form.lock().clone()
    }

    /// Let the held inference go.
    pub fn release(&self) {
        self.server.release.notify_one();
    }

    /// How many inferences were started and how many are over.
    pub fn started(&self) -> usize {
        self.server.started.load(Ordering::SeqCst)
    }

    pub fn finished(&self) -> usize {
        self.server.finished.load(Ordering::SeqCst)
    }

    /// How many inferences run now, and the most that ever ran at once (the real
    /// engine's lock makes it 1 for what it accepts; a test that sees 2 sees a
    /// caller that did not wait for the engine).
    pub fn in_flight(&self) -> usize {
        self.server.in_flight.load(Ordering::SeqCst)
    }

    pub fn peak_in_flight(&self) -> usize {
        self.server.peak_in_flight.load(Ordering::SeqCst)
    }

    /// The bytes of an [`MockMesh::Oversized`] body sent so far.
    pub fn bytes_sent(&self) -> u64 {
        self.server.sent.load(Ordering::SeqCst)
    }

    /// Whether the model is on the device now.
    pub fn on_gpu(&self) -> bool {
        self.server.on_gpu.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mock keeps the engine's shapes: the key on every route, a status that says what is
    /// on the device only while it is, and a mesh that is the format asked.
    #[tokio::test]
    async fn the_mock_asks_for_its_key_and_answers_in_the_engines_shapes() {
        let mock = MockTriposr::start_with_key("secret").await;
        let client = mock.client();
        assert_eq!(client.get(format!("{}/status", mock.url)).send().await.unwrap().status(), 401);
        assert_eq!(client.get(format!("{}/status", mock.url)).header("X-API-Key", "nope").send().await.unwrap().status(), 401);
        let status: Value = client.get(format!("{}/status", mock.url)).header("X-API-Key", "secret").send().await.unwrap().json().await.unwrap();
        assert_eq!((status["model_on_gpu"].clone(), status.get("vram_reserved_mb").is_none()), (json!(false), true));
        let loaded: Value = client.post(format!("{}/load", mock.url)).header("X-API-Key", "secret").send().await.unwrap().json().await.unwrap();
        assert_eq!((loaded["model_on_gpu"].clone(), loaded["vram_reserved_mb"].clone()), (json!(true), json!(3050.0)));
        assert_eq!(mock.requests("/status"), 3);
        assert_eq!(&glb_bytes()[..4], b"glTF");
        assert_eq!(glb_bytes().len(), GLB_LEN);
    }

    /// The engine refuses what is out of its ranges with a 400.
    #[tokio::test]
    async fn the_mock_refuses_what_is_out_of_range() {
        let mock = MockTriposr::start().await;
        let form = |resolution: &str| {
            reqwest::multipart::Form::new()
                .part("image", reqwest::multipart::Part::bytes(vec![1, 2, 3]).file_name("a.png"))
                .text("format", "glb")
                .text("mc_resolution", resolution.to_string())
                .text("remove_background", "true")
                .text("foreground_ratio", "0.85")
        };
        let client = mock.client();
        let refused = client.post(format!("{}/generate", mock.url)).multipart(form("999")).send().await.unwrap();
        assert_eq!(refused.status(), 400);
        assert_eq!(mock.started(), 0);
        let made = client.post(format!("{}/generate", mock.url)).multipart(form("128")).send().await.unwrap();
        assert_eq!((made.status().as_u16(), made.headers()["content-type"].to_str().unwrap().to_string()), (200, "model/gltf-binary".to_string()));
        assert_eq!((mock.started(), mock.finished(), mock.in_flight(), mock.peak_in_flight()), (1, 1, 0, 1));
    }
}
