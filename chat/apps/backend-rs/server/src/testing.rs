//! What the tests of the HTTP side share: a server over an in-memory database
//! and a data directory of its own, tokens made with a policy, and requests
//! with the answer read back.

use crate::api::{self, AppState};
use crate::config::Config;
use crate::db::Db;
use crate::policy::Policy;
use crate::tokens::{self, RouterToken};
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::Router;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

pub struct Env {
    pub app: Router,
    pub state: AppState,
    pub db: Db,
    dir: PathBuf,
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|error| panic!("{error}: {}", self.text()))
    }

    /// The `code` of an error answer.
    pub fn code(&self) -> String {
        self.json()["error"]["code"].as_str().unwrap_or_default().to_string()
    }

    pub fn header(&self, name: &str) -> Option<String> {
        self.headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_string)
    }
}

impl Env {
    /// A server with no AI-Router.
    pub fn alone() -> Self {
        Self::configured("")
    }

    /// A server whose turns call the AI-Router at `url`, through the connection `router`.
    pub fn with_router(url: &str) -> Self {
        Self::configured(&Self::router_config(url))
    }

    /// The file's lines of the AI-Router at `url` and its connection `router`.
    pub fn router_config(url: &str) -> String {
        format!("[router]\nurl = \"{url}\"\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n")
    }

    /// A server of the file `[server]` and then `rest` say, over a data
    /// directory of its own.
    pub fn configured(rest: &str) -> Self {
        Self::made(rest, None, true)
    }

    /// [`Self::configured`] on a machine where the media programs could not be
    /// confined (a server that does not run as root).
    pub fn unconfined(rest: &str) -> Self {
        Self::made(rest, None, false)
    }

    /// [`Self::configured`] with what makes the copy of a picture a model is shown.
    pub fn seeing(rest: &str, pictures: Arc<dyn ai_harness::ImageCopies>) -> Self {
        Self::made(rest, Some(pictures), true)
    }

    /// A server of the file; the media programs taken to be confined
    /// (`confines_children`) or not: the tests do not run as root.
    fn made(rest: &str, pictures: Option<Arc<dyn ai_harness::ImageCopies>>, confines_children: bool) -> Self {
        let dir = crate::db::test_dir();
        let config = Config::parse(&format!("[server]\nlisten = \"127.0.0.1:0\"\ndata_dir = \"{}\"\n{rest}", dir.display())).unwrap();
        let db = Db::open_in_memory();
        let connections = crate::connections::Connections::load(&config.connections).unwrap();
        let turns = crate::turns::Turns::for_tests(ai_router_core::http::Clients::new(None).unwrap(), &config, connections, pictures, confines_children);
        let files = crate::files::Files::open(db.clone(), config.files.clone()).unwrap();
        let state = AppState { db: db.clone(), limits: Arc::default(), turns, files };
        Self { app: api::router(state.clone()), state, db, dir }
    }

    /// A token with `policy` and no AI-Router token, its secret.
    pub fn token(&self, name: &str, policy: &str) -> String {
        tokens::create(&self.db, name, Policy::parse(policy).unwrap(), None).unwrap().1.expose().to_string()
    }

    /// A token with `policy` bound to the AI-Router token `router_token`, its
    /// secret, once a request has read the binding and a round has heard what it
    /// may use ([`Self::hear`]), as the server's round does at a binding's first use.
    pub async fn bound_token(&self, name: &str, policy: &str, router_token: &str) -> String {
        let secret = self.unheard_token(name, policy, router_token);
        self.state.turns.liveness.router(&RouterToken::parse(router_token).unwrap());
        self.hear().await;
        secret
    }

    /// [`Self::bound_token`] before any round has heard it.
    pub fn unheard_token(&self, name: &str, policy: &str, router_token: &str) -> String {
        tokens::create(&self.db, name, Policy::parse(policy).unwrap(), Some(RouterToken::parse(router_token).unwrap())).unwrap().1.expose().to_string()
    }

    /// One round of the server's liveness, now (`Liveness::round`): what a turn and
    /// `/v1/capabilities` read of AI-Router and of the external APIs. The server
    /// runs one every `[router] poll_seconds`; the tests run one when they want it.
    pub async fn hear(&self) {
        self.state.turns.liveness.round(&self.state.turns, &self.db).await;
    }

    /// A request with the headers given and no token of its own.
    pub async fn send_raw(&self, method: &str, path: &str, headers: &[(&str, &str)]) -> Answer {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        self.answer(request.body(Body::empty()).unwrap()).await
    }

    pub async fn send(&self, token: &str, method: &str, path: &str, headers: &[(&str, &str)], content_type: Option<&str>, body: Vec<u8>) -> Answer {
        let mut request = Request::builder().method(method).uri(path).header("authorization", format!("Bearer {token}"));
        if let Some(content_type) = content_type {
            request = request.header("content-type", content_type);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        self.answer(request.body(Body::from(body)).unwrap()).await
    }

    async fn answer(&self, request: Request<Body>) -> Answer {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, 1 << 28).await.unwrap();
        Answer { status: parts.status, headers: parts.headers, body: bytes.to_vec() }
    }

    pub async fn get(&self, token: &str, path: &str) -> Answer {
        self.send(token, "GET", path, &[], None, Vec::new()).await
    }

    pub async fn post_json(&self, token: &str, path: &str, headers: &[(&str, &str)], body: Value) -> Answer {
        self.send(token, "POST", path, headers, Some("application/json"), body.to_string().into_bytes()).await
    }

    /// `bytes` kept as the file `name` (`POST /v1/files`) for `end_user` of the
    /// token (none: the token's own); the file's id.
    pub async fn upload(&self, token: &str, end_user: Option<&str>, name: &str, bytes: &[u8]) -> String {
        let boundary = "chat-test-boundary";
        let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n").into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let named: Vec<(&str, &str)> = end_user.map(|user| ("x-ai-end-user", user)).into_iter().collect();
        let answer = self.send(token, "POST", "/v1/files", &named, Some(&format!("multipart/form-data; boundary={boundary}")), body).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        answer.json()["id"].as_str().unwrap().to_string()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
