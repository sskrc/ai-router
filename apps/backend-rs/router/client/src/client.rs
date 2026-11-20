//! The client: a router's URL and a token, and the one way a call is made.

use crate::capabilities::Capabilities;
use crate::extensions;
use crate::error::{code_of, Error, Result};
use crate::body::{join_url, read_capped, ERROR_BODY_MAX_BYTES};
use ai_contract::lease::LeaseClass;
use reqwest::{Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use std::time::Duration;

/// What a control call waits (capabilities, a window's renewal, a job's
/// state): short, since the caller is polling and the router answers at once.
pub(crate) const CONTROL_TIMEOUT: Duration = Duration::from_secs(10);

/// What a call that does the router's work waits: a model may have to be
/// loaded before it runs.
pub(crate) const WORK_TIMEOUT: Duration = Duration::from_secs(600);

/// The most a JSON answer of the router may be before it is refused.
pub(crate) const JSON_MAX_BYTES: usize = 64 * 1024 * 1024;

/// The router at `base_url`, asked with `token`.
#[derive(Clone)]
pub struct RouterClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

// The token is the router's key to what the app may use: it is not printed.
impl std::fmt::Debug for RouterClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouterClient").field("base", &self.base).field("token", &"<hidden>").finish()
    }
}

/// How a call is put to the router: its class, and the window it works under.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallOptions {
    /// `X-AI-Priority`. None takes the token's default class.
    pub class: Option<LeaseClass>,
    /// `X-AI-Window`: the window a `batch` call works under (`windows`).
    pub window: Option<String>,
}

impl CallOptions {
    pub fn class(class: LeaseClass) -> Self {
        Self { class: Some(class), window: None }
    }

    /// A background call under the window `id`.
    pub fn in_window(id: &str) -> Self {
        Self { class: Some(LeaseClass::Batch), window: Some(id.to_string()) }
    }

    pub(crate) fn apply(&self, request: RequestBuilder) -> RequestBuilder {
        let request = match self.class {
            Some(class) => request.header(extensions::PRIORITY, extensions::class_name(class)),
            None => request,
        };
        match self.window.as_deref().map(str::trim).filter(|id| !id.is_empty()) {
            Some(window) => request.header(extensions::WINDOW, window),
            None => request,
        }
    }
}

impl RouterClient {
    /// The router at `base_url`, asked with `token` through `http` (a client
    /// that follows no redirect and carries no credential of its own). None
    /// when the address or the token is blank: that is an app with no router
    /// set, which has no AI features, not a router that does not answer.
    pub fn of(http: &reqwest::Client, base_url: &str, token: &str) -> Option<Self> {
        Self::new(http.clone(), base_url, token)
    }

    pub(crate) fn new(http: reqwest::Client, base_url: &str, token: &str) -> Option<Self> {
        let (base, token) = (base_url.trim().trim_end_matches('/'), token.trim());
        if base.is_empty() || token.is_empty() {
            return None;
        }
        Some(Self { http, base: base.to_string(), token: token.to_string() })
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    /// A request to `path` with the token.
    pub(crate) fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, join_url(&self.base, path)).bearer_auth(&self.token)
    }

    /// The request sent, and its answer when the router said yes. An answer that is not
    /// a success is the router's error ([`Error::Status`]), the connection that failed
    /// is [`Error::Unreachable`].
    pub(crate) async fn send(&self, request: RequestBuilder, timeout: Duration) -> Result<Response> {
        self.send_within(request.timeout(timeout)).await
    }

    /// [`Self::send`] for an answer that is read for as long as it goes on (a job's stream), which a
    /// time for the whole call would cut: the answer's head is waited for `head_wait`, and the
    /// caller watches that its body keeps coming.
    pub(crate) async fn send_streaming(&self, request: RequestBuilder, head_wait: Duration) -> Result<Response> {
        match tokio::time::timeout(head_wait, self.send_within(request)).await {
            Ok(answer) => answer,
            Err(_) => Err(Error::Unreachable("the router did not answer in time".to_string())),
        }
    }

    async fn send_within(&self, request: RequestBuilder) -> Result<Response> {
        let response = request.send().await.map_err(|error| Error::Unreachable(without_url(error)))?;
        if response.status().is_success() {
            return Ok(response);
        }
        Err(status_error(response).await)
    }
}

/// The router's error of an answer that was not a success: its status, its code and when to ask again.
pub(crate) async fn status_error(response: Response) -> Error {
    let status = response.status().as_u16();
    let retry_after_seconds = response.headers().get(reqwest::header::RETRY_AFTER).and_then(|value| value.to_str().ok()).and_then(|value| value.trim().parse::<u64>().ok());
    let body = read_capped(response, ERROR_BODY_MAX_BYTES).await.map(|body| body.bytes).unwrap_or_default();
    Error::Status { status, code: code_of(&body), retry_after_seconds }
}

impl RouterClient {
    /// The answer's body read as `T`.
    pub(crate) async fn json<T: DeserializeOwned>(&self, response: Response) -> Result<T> {
        crate::body::read_json_as_capped(response, JSON_MAX_BYTES).await.map_err(Error::Unreadable)
    }

    /// A request sent and its JSON answer read.
    pub(crate) async fn call<T: DeserializeOwned>(&self, request: RequestBuilder, timeout: Duration) -> Result<T> {
        let response = self.send(request, timeout).await?;
        self.json(response).await
    }

    /// What the token can use (`GET /v1/capabilities`).
    pub async fn capabilities(&self) -> Result<Capabilities> {
        self.call(self.request(Method::GET, "/v1/capabilities"), CONTROL_TIMEOUT).await
    }
}

/// What went wrong with the connection, without the address in it: the message
/// goes to a screen or a log, and the router's URL is the operator's. The
/// causes follow (`connection refused`, `timed out`).
pub(crate) fn without_url(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut cause = std::error::Error::source(&error);
    while let Some(next) = cause {
        text.push_str(": ");
        text.push_str(&next.to_string());
        cause = next.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_url_or_token_is_no_client() {
        let http = reqwest::Client::new();
        assert!(RouterClient::new(http.clone(), "", "air_x").is_none());
        assert!(RouterClient::new(http.clone(), "http://127.0.0.1:8700", "  ").is_none());
        let client = RouterClient::new(http, " http://127.0.0.1:8700/ ", " air_x ").unwrap();
        assert_eq!(client.base_url(), "http://127.0.0.1:8700");
        assert!(!format!("{client:?}").contains("air_x"), "the token is not printed");
    }

    #[test]
    fn a_call_names_its_class_and_window() {
        let http = reqwest::Client::new();
        let request = CallOptions::in_window("win_1").apply(http.get("http://x/")).build().unwrap();
        assert_eq!(request.headers()["x-ai-priority"], "batch");
        assert_eq!(request.headers()["x-ai-window"], "win_1");
        let request = CallOptions::default().apply(http.get("http://x/")).build().unwrap();
        assert!(request.headers().get("x-ai-priority").is_none() && request.headers().get("x-ai-window").is_none());
    }
}
