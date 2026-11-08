//! The HTTP clients, one per kind of destination ([`Clients`]), and the
//! bounded reads of what the AI services answer. An LLM row's server is asked
//! through the LLM wire (`llm-wire`), which keeps its own copy of the key and
//! of the bounded reads (its `http.rs`); its clients are made here
//! ([`Clients::llm`]).
//!
//! An AI endpoint (Ollama, yomitoku, face, clip, whisper, ...) may sit behind
//! the AI gateway of another node, which asks for the key its admin gave the
//! endpoint's row. That key is the row's, and goes with the row's requests
//! only ([`with_api_key`]); no client carries one of its own
//! (ai-backend-api-keys-2026-10-28.md). The full internal token, which our
//! own backend asks of the index worker, is the backend client's. A client
//! is made here only, and the token header's name is written here only
//! (architecture-review-clients-2026-10-17.md; a test holds both).

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use std::time::Duration;

/// `FS_INTERNAL_API_TOKEN` from the environment, trimmed; `None` when unset
/// or blank.
pub fn internal_api_token_from_env() -> Option<String> {
    crate::env::env_optional_string("FS_INTERNAL_API_TOKEN")
}

/// The header the internal token travels in to our own backend. Requests
/// get it from their client ([`Clients::backend`]); the backend reads it by
/// this name.
pub const INTERNAL_TOKEN_HEADER: &str = "X-Internal-Token";

/// `builder` with an endpoint row's key as `Authorization: Bearer`; as it
/// was when the row has none. Every request to an AI service takes its key
/// here, from its own row, so a key goes to its row's URL only (an LLM row's
/// request takes it in the same way in the LLM wire's copy).
pub fn with_api_key(builder: reqwest::RequestBuilder, api_key: Option<&str>) -> reqwest::RequestBuilder {
    match api_key.map(str::trim).filter(|key| !key.is_empty()) {
        Some(key) => builder.bearer_auth(key),
        None => builder,
    }
}

/// The server of an endpoint row: where it is, the client that reaches it,
/// and the row's key, which every request to it carries ([`with_api_key`]).
/// What the AI services' client stands on.
#[derive(Debug, Clone)]
pub struct RowServer {
    client: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
}

impl RowServer {
    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self {
            client,
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: api_key.map(str::trim).filter(|key| !key.is_empty()).map(str::to_string),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// A request to `path` of the server, with the row's key.
    pub fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        with_api_key(self.client.request(method, join_url(&self.base_url, path)), self.api_key.as_deref())
    }
}

/// The HTTP clients of a process, one per kind of destination, made once
/// with its tokens. None follows a redirect (SR-67, SD-72, SE-43): no
/// service of ours, AI service, identity provider or LLM API redirects its
/// endpoints, and a 3xx followed would carry the request, the token with it,
/// wherever it pointed. A request sets its own timeout where it needs one.
#[derive(Clone, Debug)]
pub struct Clients {
    /// The AI services (Ollama, yomitoku, face, clip, whisper, ...), on this
    /// node or behind another node's AI gateway. No credential of its own:
    /// a request carries its row's key ([`with_api_key`]).
    pub ai: reqwest::Client,
    /// Our own backend, from the processes beside it (the index worker): the
    /// full internal token in every request.
    pub backend: reqwest::Client,
    /// The services that are not AI services: SearXNG, Qdrant and the
    /// like. No token: what these services are given they can read, and
    /// use (security-review-fixes-2026-10-10.md SD-45). Qdrant gets its own
    /// `api-key` per request (`common::qdrant`).
    pub support: reqwest::Client,
    /// The office server's internal link (Collabora). Its certificate is
    /// checked unless the operator opts out for a self-signed one on a
    /// trusted link (`FS_COLLABORA_ACCEPT_INVALID_CERTS=1`).
    pub office: reqwest::Client,
    /// Third parties: Google, the geocoder, the LLM providers and the
    /// OpenAI-compatible servers. No token, which must never reach a third
    /// party (openai-compatible-chat-provider-2026-09-19.md §5).
    pub external: reqwest::Client,
    /// The identity provider (OIDC discovery and the code exchange), which a
    /// sign-in waits for: the whole request is bounded, because the library
    /// that asks takes the client as it is.
    pub identity: reqwest::Client,
}

/// A client that reaches the web through its own [`EgressProxy`]: every
/// connection it makes (redirects and name lookups included) is checked by
/// `policy` when it is opened, so a request the model composed cannot be
/// pointed at this machine or its network. One per request: the proxy is
/// gone when this is dropped. No token, no cookies, no redirects of its own
/// (the caller follows them, checking each hop).
pub struct EgressClient {
    client: reqwest::Client,
    _proxy: crate::egress_proxy::EgressProxy,
}

impl EgressClient {
    pub async fn start(policy: crate::egress_proxy::EgressPolicy) -> Result<Self, String> {
        let proxy = crate::egress_proxy::EgressProxy::start(policy)
            .await
            .map_err(|error| format!("failed to start the egress proxy: {error}"))?;
        // `proxy` after the base's `no_proxy`: this proxy is the only one.
        let client = base_builder()
            .proxy(reqwest::Proxy::all(proxy.url()).map_err(|error| error.to_string())?)
            .build()
            .map_err(|error| format!("failed to build the egress HTTP client: {error}"))?;
        Ok(Self { client, _proxy: proxy })
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }
}

impl Clients {
    /// The client for a request to a URL a model chose: the public web
    /// only (`EgressPolicy::public_web`), through a proxy of its own.
    pub async fn egress(&self) -> Result<EgressClient, String> {
        self.egress_with(crate::egress_proxy::EgressPolicy::public_web()).await
    }

    /// [`Self::egress`] under another policy (a test that needs the loopback).
    pub async fn egress_with(&self, policy: crate::egress_proxy::EgressPolicy) -> Result<EgressClient, String> {
        EgressClient::start(policy).await
    }

    /// The clients, with `internal_token` for our own backend.
    pub fn new(internal_token: Option<&str>) -> Result<Self, String> {
        let built = |builder: reqwest::ClientBuilder, what: &str| {
            builder.build().map_err(|error| format!("failed to build the {what} HTTP client: {error}"))
        };
        Ok(Self {
            ai: built(base_builder(), "AI")?,
            backend: built(base_builder().default_headers(internal_token_headers(internal_token)), "backend")?,
            support: built(base_builder(), "support")?,
            office: built(
                base_builder()
                    .danger_accept_invalid_certs(crate::env::env_opt_in("FS_COLLABORA_ACCEPT_INVALID_CERTS")),
                "office",
            )?,
            external: built(base_builder().connect_timeout(Duration::from_secs(10)), "external")?,
            identity: built(base_builder().timeout(Duration::from_secs(10)), "identity provider")?,
        })
    }

    /// [`Self::new`] with the token of the environment.
    pub fn from_env() -> Result<Self, String> {
        Self::new(internal_api_token_from_env().as_deref())
    }

    /// The clients an LLM row is called through (`llm_wire::llm::LlmHttp`):
    /// the AI client for a server of ours, the external one for a provider.
    pub fn llm(&self) -> llm_wire::llm::LlmHttp {
        llm_wire::llm::LlmHttp { ai: self.ai.clone(), external: self.external.clone() }
    }
}

/// The blocking client of a Google Drive mount, which runs off the runtime:
/// no token, no redirects, no proxy of the environment's (as
/// [`base_builder`]), the connect phase bounded and the metadata calls
/// within `timeout` (content transfers set their own). Built off any runtime.
pub fn drive_client(timeout: Duration) -> reqwest::Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// What every client starts from: a short connect timeout, keep-alive
/// pooling, no redirects (security-review-fixes-2026-10-06.md SR-67: reqwest
/// would follow one to any host and port with the request's headers that are
/// not Authorization or Cookie, and for 307/308 send the body again), and no
/// proxy of the environment's: reqwest reads `HTTP_PROXY`, `HTTPS_PROXY`,
/// `ALL_PROXY` and `NO_PROXY` by itself when a client is built, and a request
/// to an `http://` URL (an AI service, our own backend), with the internal
/// token or the row's key in it, went in the clear to whatever proxy the
/// process was started with (ai-router-no-proxy-2026-11-08.md). A client
/// that goes through a proxy names its own ([`EgressClient`]).
fn base_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .pool_idle_timeout(Duration::from_secs(60))
        .tcp_keepalive(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
}

/// Default headers carrying the internal token (empty when no token).
fn internal_token_headers(internal_token: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Some(token) = internal_token.map(str::trim).filter(|t| !t.is_empty()) {
        if let Ok(value) = HeaderValue::from_str(token) {
            headers.insert(HeaderName::from_static("x-internal-token"), value);
        }
    }
    headers
}

// ---------------------------------------------------------------- bounded reads
//
// `response.text()`, `.json()` and `.bytes()` read a body of any size into the
// process, and the only thing that ends a server that never stops is the
// request's own timeout: ten minutes for an inference call. A compromised AI
// node that answers with an endless body could use up the memory of the
// process that asked (security-review-2026-10-10.md SD-23, SD-28). Every read
// of what such a server sends goes through here; what an LLM row's server
// sends goes through the LLM wire's copy, with the same limits.

/// One non-streaming AI-service body: JSON of a reply, a list of models or
/// voices, a transcription. Replies are text; this is far above any of them.
pub const AI_RESPONSE_MAX_BYTES: usize = 16 * 1024 * 1024;

/// A status answer: the AI worker's `/api/ai/status`, an embedding server's
/// health. A few hundred bytes in practice; these are asked every half second
/// or from a page of the admin screen, so the limit is low.
pub const AI_STATUS_MAX_BYTES: usize = 1024 * 1024;

/// The body of a failed response, which is only read for the message in it.
pub const ERROR_BODY_MAX_BYTES: usize = 64 * 1024;

/// What [`read_capped`] read of a response.
#[derive(Debug)]
pub struct CappedBody {
    pub bytes: Vec<u8>,
    pub content_type: String,
    /// The body went on past the limit; `bytes` is its first `max_bytes`.
    pub truncated: bool,
}

/// Up to `max_bytes` of `response`'s body and its Content-Type, reading no
/// more than that off the wire.
pub async fn read_capped(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<CappedBody, String> {
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut bytes = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        let room = max_bytes - bytes.len();
        if chunk.len() > room {
            bytes.extend_from_slice(&chunk[..room]);
            truncated = true;
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(CappedBody { bytes, content_type, truncated })
}

/// The body of a failed response as text, for its message: at most
/// [`ERROR_BODY_MAX_BYTES`], empty if it could not be read.
pub async fn read_error_body(response: reqwest::Response) -> String {
    match read_capped(response, ERROR_BODY_MAX_BYTES).await {
        Ok(body) => String::from_utf8_lossy(&body.bytes).into_owned(),
        Err(_) => String::new(),
    }
}

/// A whole body as text, or an error when it is past `max_bytes` (stated by
/// Content-Length before anything is read, or found while reading).
pub async fn read_text_capped(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<String, String> {
    if response.content_length().is_some_and(|length| length > max_bytes as u64) {
        return Err(body_too_large(max_bytes));
    }
    let body = read_capped(response, max_bytes).await?;
    if body.truncated {
        return Err(body_too_large(max_bytes));
    }
    Ok(String::from_utf8_lossy(&body.bytes).into_owned())
}

/// `{base}/{path}`, with one slash between them whatever either brings.
pub fn join_url(base: &str, path: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), path.trim_start_matches('/'))
}

/// A whole JSON body, with the same limit as [`read_text_capped`].
pub async fn read_json_capped(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<serde_json::Value, String> {
    read_json_as_capped(response, max_bytes).await
}

/// A whole JSON body as `T`, with the same limit as [`read_text_capped`].
pub async fn read_json_as_capped<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<T, String> {
    let text = read_text_capped(response, max_bytes).await?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

/// What a status probe found (the health screens' probes of the AI
/// services and Ollama).
#[derive(Debug)]
pub enum ProbeOutcome {
    /// It answered its status.
    Answered(serde_json::Value),
    /// It answered 2xx with a body that is not its status.
    Unreadable(String),
    /// It answered with an error status, and why.
    Refused(reqwest::StatusCode, String),
    /// It did not answer.
    Down(String),
}

#[derive(Debug)]
pub struct StatusProbe {
    pub latency_ms: u64,
    pub outcome: ProbeOutcome,
}

/// Send `request` and read its answer as a status, up to
/// [`AI_STATUS_MAX_BYTES`], timing it.
pub async fn probe_status(request: reqwest::RequestBuilder) -> StatusProbe {
    let started = std::time::Instant::now();
    let outcome = match request.send().await {
        Ok(response) if response.status().is_success() => match read_json_capped(response, AI_STATUS_MAX_BYTES).await {
            Ok(value) => ProbeOutcome::Answered(value),
            Err(error) => ProbeOutcome::Unreadable(error),
        },
        Ok(response) => {
            let status = response.status();
            ProbeOutcome::Refused(status, read_error_body(response).await)
        }
        Err(error) => ProbeOutcome::Down(error.to_string()),
    };
    StatusProbe { latency_ms: started.elapsed().as_millis() as u64, outcome }
}

/// A status answer's JSON, `None` when it is not JSON, cannot be read or is
/// past [`AI_STATUS_MAX_BYTES`]. For the probes that only ask whether the
/// service answers and what it says about itself.
pub async fn read_status_json(response: reqwest::Response) -> Option<serde_json::Value> {
    read_json_capped(response, AI_STATUS_MAX_BYTES).await.ok()
}

pub fn body_too_large(max_bytes: usize) -> String {
    format!("the response is larger than {max_bytes} bytes")
}

/// What a `Range` header asks of a body of `size` bytes: one byte range
/// (RFC 9110 14.1.2). Every range handler goes through this; five copies
/// disagreed on the suffix form and on reversed ranges (PA-110, PA-120).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteRange {
    /// No usable range: send the whole body with 200. Also the answer to
    /// what the RFC lets a server ignore — another unit, several ranges, a
    /// malformed or reversed range.
    Full,
    /// Bytes `start..=end`, for 206.
    Partial { start: u64, end: u64 },
    /// A range that selects nothing in this body, for 416.
    NotSatisfiable,
}

pub fn parse_byte_range(header: Option<&str>, size: u64) -> ByteRange {
    let Some(spec) = header.and_then(|value| value.trim().strip_prefix("bytes=")) else {
        return ByteRange::Full;
    };
    if spec.contains(',') {
        return ByteRange::Full;
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return ByteRange::Full;
    };
    let (first, last) = (first.trim(), last.trim());
    if first.is_empty() {
        // `bytes=-N`: the last N bytes, all of them if N is larger.
        let Ok(suffix) = last.parse::<u64>() else {
            return ByteRange::Full;
        };
        if suffix == 0 || size == 0 {
            return ByteRange::NotSatisfiable;
        }
        return ByteRange::Partial { start: size.saturating_sub(suffix), end: size - 1 };
    }
    let Ok(start) = first.parse::<u64>() else {
        return ByteRange::Full;
    };
    let end = if last.is_empty() {
        u64::MAX
    } else {
        match last.parse::<u64>() {
            Ok(end) if end >= start => end,
            _ => return ByteRange::Full,
        }
    };
    if start >= size {
        return ByteRange::NotSatisfiable;
    }
    ByteRange::Partial { start, end: end.min(size - 1) }
}

/// A local server that answers with `head` and then an endless body, for the
/// tests of every reader of an AI service's reply (SE-60). It stops sending
/// at [`EndlessServer::SENT_MAX`] and then holds the connection open, so a
/// reader with no limit sits there until its own timeout, having read all of
/// it, and one with a limit has left long before.
#[cfg(any(test, feature = "test-support"))]
pub mod endless_server {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// What the server sends at most. Above any limit under test plus what the
    /// socket buffers hold in flight.
    const SENT_MAX: usize = 64 * 1024 * 1024;
    /// What can be on the way between the server's `write` and the reader's
    /// `read` when the reader stops: the socket buffers of both ends.
    const IN_FLIGHT_SLACK: usize = 24 * 1024 * 1024;

    pub struct EndlessServer {
        pub url: String,
        written: Arc<AtomicUsize>,
    }

    impl EndlessServer {
        /// Bytes of the body written so far.
        pub fn written(&self) -> usize {
            self.written.load(Ordering::SeqCst)
        }

        /// The reader of this server took no more than `limit` bytes (and what
        /// was on the way).
        pub fn assert_read_at_most(&self, limit: usize) {
            let written = self.written();
            assert!(
                written <= limit + IN_FLIGHT_SLACK,
                "the reader took {written} bytes, past its limit of {limit}"
            );
        }
    }

    /// Answers `200 OK` with JSON and an endless body (no Content-Length).
    pub async fn serve() -> EndlessServer {
        serve_with_status("200 OK").await
    }

    /// The same, with the status line of a failed answer.
    pub async fn serve_with_status(status: &'static str) -> EndlessServer {
        spawn(status, None).await
    }

    /// An AI worker: `GET /api/ai/status` answers `ready` (a JSON body of
    /// its own), every other request gets the endless body.
    pub async fn serve_worker(ready: &'static str) -> EndlessServer {
        spawn("200 OK", Some(("GET /api/ai/status", ready))).await
    }

    /// A server whose answer to a request starting with `request_line` is
    /// `answer` (a JSON body of its own, with its length); every other request
    /// gets the endless body. For a call that asks twice, once for something
    /// small (Ollama's `/api/show`) and then for the reply under test.
    pub async fn serve_answering(
        request_line: &'static str,
        answer: &'static str,
    ) -> EndlessServer {
        spawn("200 OK", Some((request_line, answer))).await
    }

    /// [`serve_answering`], with the status line of the endless body.
    pub async fn serve_answering_with_status(
        status: &'static str,
        request_line: &'static str,
        answer: &'static str,
    ) -> EndlessServer {
        spawn(status, Some((request_line, answer))).await
    }

    async fn spawn(
        status: &'static str,
        ready: Option<(&'static str, &'static str)>,
    ) -> EndlessServer {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let written = Arc::new(AtomicUsize::new(0));
        let counted = written.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { return };
                let counted = counted.clone();
                tokio::spawn(async move {
                    // The request: a header, and for a POST a body this server
                    // does not need. Whatever arrives first is enough.
                    let mut request = [0u8; 8192];
                    let read = stream.read(&mut request).await.unwrap_or(0);
                    if let Some((request_line, ready)) = ready {
                        if request[..read].starts_with(request_line.as_bytes()) {
                            let answer = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{ready}",
                                ready.len()
                            );
                            let _ = stream.write_all(answer.as_bytes()).await;
                            let _ = stream.shutdown().await;
                            return;
                        }
                    }
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n"
                    );
                    if stream.write_all(head.as_bytes()).await.is_err() {
                        return;
                    }
                    // `"aaaa...`: an open string, so a body that is parsed
                    // as it is read does not end either.
                    let chunk = [b'a'; 8192];
                    while counted.load(Ordering::SeqCst) < SENT_MAX {
                        if stream.write_all(&chunk).await.is_err() {
                            return;
                        }
                        counted.fetch_add(chunk.len(), Ordering::SeqCst);
                    }
                    // Hold the connection open until the reader leaves.
                    let mut rest = [0u8; 64];
                    while matches!(stream.read(&mut rest).await, Ok(n) if n > 0) {}
                });
            }
        });
        EndlessServer { url, written }
    }

    /// `future` under a wall-clock limit: a reader without a limit does not
    /// return, and the test says so instead of waiting for it.
    pub async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(std::time::Duration::from_secs(8), future)
            .await
            .expect("the reader did not stop at its limit: it was still reading the endless body")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_header_is_attached_when_present() {
        let headers = internal_token_headers(Some(" secret "));
        assert_eq!(
            headers.get("x-internal-token").and_then(|v| v.to_str().ok()),
            Some("secret")
        );
    }

    /// PA-110 / PA-120: the forms RFC 9110 gives, including the suffix and
    /// the cases a server answers with the whole body or 416.
    #[test]
    fn byte_ranges_follow_the_rfc() {
        use ByteRange::*;
        let range = |header: &str| parse_byte_range(Some(header), 10);
        assert_eq!(parse_byte_range(None, 10), Full);
        assert_eq!(range("bytes=2-5"), Partial { start: 2, end: 5 });
        assert_eq!(range("bytes=2-"), Partial { start: 2, end: 9 });
        assert_eq!(range("bytes=2-50"), Partial { start: 2, end: 9 });
        assert_eq!(range("bytes=-3"), Partial { start: 7, end: 9 }, "the last 3 bytes");
        assert_eq!(range("bytes=-30"), Partial { start: 0, end: 9 });
        assert_eq!(range("bytes=5-2"), Full, "reversed is invalid, so ignored");
        assert_eq!(range("bytes=0-1,4-5"), Full);
        assert_eq!(range("items=0-1"), Full);
        assert_eq!(range("bytes=x-1"), Full);
        assert_eq!(range("bytes=10-"), NotSatisfiable);
        assert_eq!(range("bytes=-0"), NotSatisfiable);
        assert_eq!(parse_byte_range(Some("bytes=-3"), 0), NotSatisfiable);
    }

    /// The capped read is written three times: here, in the AI-Router
    /// client's `body.rs` and in the LLM wire's `http.rs` (neither of those
    /// crates builds on ai-router-core, so the app or the chat server that takes
    /// one does not take ai-router-core with it). A repository that takes a copy
    /// cannot read this file, so the same test, with the same cases, is in
    /// each: a read that one keeps to and another does not shows here first.
    /// When this fails, make the same change to the other copies and to this
    /// test in each
    /// (ai-router-split-2026-11-02.md, "ずれの恐れがある写し").
    #[tokio::test]
    async fn a_capped_read_keeps_to_its_limit_and_says_so() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut request = [0u8; 4096];
                    let _ = stream.read(&mut request).await;
                    let body = br#"{"a":1}"#;
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        let client = reqwest::Client::new();
        let read = |limit: usize| {
            let (client, url) = (client.clone(), url.clone());
            async move { read_capped(client.get(url).send().await.unwrap(), limit).await.unwrap() }
        };
        let (whole, at_the_limit, cut, none) = (read(100).await, read(7).await, read(3).await, read(0).await);
        assert_eq!((whole.bytes.as_slice(), whole.truncated), (br#"{"a":1}"#.as_slice(), false));
        assert_eq!((at_the_limit.bytes.len(), at_the_limit.truncated), (7, false), "a body of exactly the limit is whole");
        assert_eq!((cut.bytes.as_slice(), cut.truncated), (b"{\"a".as_slice(), true));
        assert_eq!((none.bytes.len(), none.truncated), (0, true));

        let json = |limit: usize| {
            let (client, url) = (client.clone(), url.clone());
            async move { read_json_as_capped::<serde_json::Value>(client.get(url).send().await.unwrap(), limit).await }
        };
        assert_eq!(json(100).await.unwrap()["a"], 1);
        assert_eq!(json(3).await.unwrap_err(), "the response is larger than 3 bytes", "refused by its Content-Length, before it is read");
        assert_eq!(body_too_large(5), "the response is larger than 5 bytes");

        assert_eq!(join_url("http://a/", "/b"), "http://a/b");
        assert_eq!(join_url("http://a", "b/c"), "http://a/b/c");
        assert_eq!(join_url("http://a//", "//b"), "http://a/b");
    }

    /// The copies of the capped read in this repository (here, the client's
    /// `body.rs`, the LLM wire's `http.rs`) keep one test with the same cases:
    /// the bodies of `a_capped_read_keeps_to_its_limit_and_says_so` are the
    /// same, line by line, leading and trailing spaces and blank lines aside.
    /// A case added to one copy and not the others fails here
    /// (ai-router-split-2026-11-02.md, "ずれの恐れがある写し"). The copy in
    /// the app's repository is kept the same by hand; the copy in the chat's
    /// foundations is held to this one's fingerprint by `guards.rs`.
    #[test]
    fn the_copies_of_the_capped_read_keep_one_test() {
        let body = |relative: &str| {
            let text = std::fs::read_to_string(std::path::Path::new(crate::source_scan::BACKEND_DIR).join(relative))
                .unwrap_or_else(|error| panic!("{relative} cannot be read: {error}"));
            let start = text.find("async fn a_capped_read_keeps_to_its_limit_and_says_so()").unwrap_or_else(|| panic!("{relative} has no copy of the test"));
            let end = start + text[start..].find("\n    }\n").unwrap_or_else(|| panic!("{relative}: the test's end is not found"));
            text[start..end].lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
        };
        let here = body("core/src/http.rs");
        assert!(here.lines().count() > 20, "the test was not read whole:\n{here}");
        for copy in ["router/client/src/body.rs", "llm-wire/src/http.rs"] {
            assert_eq!(body(copy), here, "{copy}'s test of the capped read is not this file's: make the same change in every copy");
        }
    }

    /// AR-34: a client is made here only, and the token header's name is
    /// written here only (the receiving side reads it by
    /// `INTERNAL_TOKEN_HEADER`). Which token a request carries is its
    /// client's (`Clients`); a client made at a call site, or a header added
    /// there, decided it again each time, and two dozen requests added the
    /// token by hand to clients that already carried it.
    #[test]
    fn clients_are_made_here_and_the_token_header_is_named_here() {
        use crate::source_scan::{production_lines, rust_sources};
        let construct = regex::Regex::new(r"\b(reqwest::(blocking::)?)?Client(Builder)?::(builder|new)\(").unwrap();
        let header = regex::Regex::new(r#"(?i)"x-internal-token""#).unwrap();
        let mut found = Vec::new();
        for (rel, file) in rust_sources() {
            if rel == "core/src/http.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            for (n, line) in production_lines(&text) {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                if construct.is_match(line) || header.is_match(line) {
                    found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(
            found.is_empty(),
            "a client or the token header outside common/http.rs; take one of `Clients`:\n{}",
            found.join("\n")
        );
    }

    /// SD-45: no client but the backend's carries a credential of its own. A
    /// key is a row's, and goes with that row's requests only
    /// ([`with_api_key`], ai-backend-api-keys-2026-10-28.md): the AI client
    /// sends nothing to a server that is not the row's, and a request to
    /// SearXNG, Qdrant or Collabora carries nothing but what it adds itself.
    #[tokio::test]
    async fn only_the_backend_client_carries_a_credential_and_a_key_is_its_rows() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (seen_tx, mut seen_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let seen_tx = seen_tx.clone();
                tokio::spawn(async move {
                    let mut buffer = [0u8; 4096];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let _ = seen_tx.send(String::from_utf8_lossy(&buffer[..read]).to_ascii_lowercase());
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        let url = format!("http://127.0.0.1:{port}/");
        let clients = Clients::new(Some("full-token")).unwrap();
        clients.backend.get(&url).send().await.unwrap();
        assert!(seen_rx.recv().await.unwrap().contains("x-internal-token: full-token"));
        // The AI services, the support services, the office server, third
        // parties and the identity provider are given nothing by the client.
        for client in [&clients.ai, &clients.support, &clients.office, &clients.external, &clients.identity] {
            client.get(&url).send().await.unwrap();
            let request = seen_rx.recv().await.unwrap();
            assert!(!request.contains("x-internal-token") && !request.contains("authorization") && !request.contains("full-token"), "{request}");
        }
        // A row's key goes as a bearer; a row without one (or a blank one) sends none.
        with_api_key(clients.ai.get(&url), Some(" row-key ")).send().await.unwrap();
        assert!(seen_rx.recv().await.unwrap().contains("authorization: bearer row-key\r\n"));
        for none in [None, Some(""), Some("  ")] {
            with_api_key(clients.ai.get(&url), none).send().await.unwrap();
            assert!(!seen_rx.recv().await.unwrap().contains("authorization"), "{none:?}");
        }
        // Qdrant's own key is the one thing it is given, per request.
        clients.support.get(&url).header("api-key", "qdrant-key").send().await.unwrap();
        assert!(seen_rx.recv().await.unwrap().contains("api-key: qdrant-key"));
    }

    // The files that talk to AI services (the AI worker, Ollama and the
    // gateway, whisper, the LLM endpoints) with the AI client.
    const AI_SERVICE_FILES: &[&str] = &[
        "core/src/http.rs",
        "src/search/photos.rs",
        "src/services/ai_router.rs",
        "src/services/clip.rs",
        "src/services/liveness.rs",
        "src/ai_chat/voice.rs",
        "src/services/speech/mod.rs",
        "src/services/user_jobs/dubbing.rs",
        "src/services/user_jobs/separation.rs",
        "src/workers/photo_index_worker.rs",
        "src/workers/rag_index_worker/config.rs",
        "src/workers/rag_index_worker/mod.rs",
    ];

    /// A file that uses the AI client is in AI_SERVICE_FILES, on purpose: the
    /// test of the bounded readers below scans the files of that list, and a
    /// file it does not know would be a hole that nothing reports.
    #[test]
    fn the_files_that_use_the_ai_client_are_listed() {
        let uses_ai = regex::Regex::new(r"clients\.ai\b").unwrap();
        let mut found = Vec::new();
        for (relative, file) in crate::source_scan::rust_sources() {
            let text = std::fs::read_to_string(&file).unwrap();
            for (n, line) in crate::source_scan::production_lines(&text) {
                if uses_ai.is_match(line) && !AI_SERVICE_FILES.contains(&relative.as_str()) {
                    found.push(format!("{relative}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(found.is_empty(), "a file that uses the AI client goes in AI_SERVICE_FILES:\n{}", found.join("\n"));
    }

    /// Relative to the backend's directory. The files that read a reply from Ollama, the AI
    /// worker, whisper, the embedding server or an OpenAI-compatible endpoint
    /// (SE-60). The index worker's files that call an AI service are here too
    /// (SE-62). The vector store (`common::qdrant`), on the same node, is not
    /// an AI service.
    // (This repository has no `src/`, the backend of the app that calls it: the entries under it are
    // listed for the day the copies are made one, and the tests below read the ones that exist.)
    const BOUNDED_READ_FILES: &[&str] = &[
        "src/ai_chat/attachments.rs",
        "src/services/ai_router.rs",
        "src/ai_chat/provider.rs",
        "src/ai_chat/runtime.rs",
        "core/src/ai_service_client/mod.rs",
        "core/src/ai_service_client/heavy.rs",
        "core/src/ai_service_client/music.rs",
        "core/src/ai_service_client/yue2_turbo.rs",
        "core/src/embedding_server.rs",
        "core/src/gpu_group.rs",
        "llm-wire/src/llm.rs",
        "llm-wire/src/ollama.rs",
        "llm-wire/src/openai_compat.rs",
        "llm-wire/src/anthropic_compat.rs",
        "core/src/transcription.rs",
        "src/services/clip.rs",
        "src/workers/photo_index_worker.rs",
        "src/workers/rag_index_worker/backend.rs",
        "src/workers/rag_index_worker/captions.rs",
        "src/workers/rag_index_worker/ocr.rs",
        "src/workers/rag_index_worker/stages.rs",
        "src/workers/rag_index_worker/whisper.rs",
        "core/src/whisper_service/runtime.rs",
    ];

    /// The files in AI_SERVICE_FILES that read no reply: they build the
    /// clients (this file), hand the AI client on (`search::photos` to
    /// `services::clip`, the index worker's `run` and its `AiServices`,
    /// `services::liveness` and the user jobs of the heavy AI services to
    /// `common::ai_service_client`), or probe whether
    /// a service answers at all.
    const NO_REPLY_READ: &[&str] = &[
        "core/src/http.rs",
        "src/search/photos.rs",
        "src/services/liveness.rs",
        "src/ai_chat/voice.rs",
        "src/services/speech/mod.rs",
        "src/services/user_jobs/dubbing.rs",
        "src/services/user_jobs/separation.rs",
        "src/workers/rag_index_worker/config.rs",
        "src/workers/rag_index_worker/mod.rs",
    ];

    /// reqwest's `.json()`, `.text()` and `.bytes()` awaited, with or without a
    /// turbofish. The turbofish may hold parentheses and nested angle brackets
    /// (`.json::<(A, B)>()`, `.json::<Vec<(A, B)>>()`).
    fn direct_read_pattern() -> regex::Regex {
        regex::Regex::new(r"\.(json|text|bytes)(::<[^;{}]*?>)?\(\)\s*\.await").unwrap()
    }

    /// `text` without the items under `#[cfg(test)]` (a `mod`, a `fn`, a `use`,
    /// a `const`), each up to its own end, and without comment lines. The code
    /// that follows a test module is still code (SE-60: startup_benchmarks.rs
    /// has 500 lines of it after its first one). Braces in strings, raw strings,
    /// character literals and comments do not count towards the end of an item.
    fn without_test_code(text: &str) -> String {
        /// Where the item that starts at `from` ends: past the `}` or the `;`
        /// that closes it at depth 0.
        fn item_end(text: &str, from: usize) -> usize {
            let bytes = text.as_bytes();
            let mut depth = 0usize;
            let mut i = from;
            let is_ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
            while i < bytes.len() {
                let byte = bytes[i];
                match byte {
                    b'/' if bytes.get(i + 1) == Some(&b'/') => {
                        i += text[i..].find('\n').unwrap_or(text.len() - i);
                        continue;
                    }
                    b'/' if bytes.get(i + 1) == Some(&b'*') => {
                        let mut nesting = 0usize;
                        while i < bytes.len() {
                            if bytes[i..].starts_with(b"/*") {
                                nesting += 1;
                                i += 2;
                            } else if bytes[i..].starts_with(b"*/") {
                                nesting -= 1;
                                i += 2;
                                if nesting == 0 {
                                    break;
                                }
                            } else {
                                i += 1;
                            }
                        }
                        continue;
                    }
                    // r"..", r#".."#, br#".."#
                    b'r' if (i == 0 || !is_ident(bytes[i - 1]) || (bytes[i - 1] == b'b' && (i < 2 || !is_ident(bytes[i - 2]))))
                        && {
                            let hashes = bytes[i + 1..].iter().take_while(|&&b| b == b'#').count();
                            bytes.get(i + 1 + hashes) == Some(&b'"')
                        } =>
                    {
                        let hashes = bytes[i + 1..].iter().take_while(|&&b| b == b'#').count();
                        let close = format!("\"{}", "#".repeat(hashes));
                        let body = i + 2 + hashes;
                        i = match text[body..].find(&close) {
                            Some(at) => body + at + close.len(),
                            None => text.len(),
                        };
                        continue;
                    }
                    b'"' => {
                        i += 1;
                        while i < bytes.len() && bytes[i] != b'"' {
                            i += if bytes[i] == b'\\' { 2 } else { 1 };
                        }
                        i += 1;
                        continue;
                    }
                    b'\'' => {
                        // A character literal ('x', '\n', '{'), or a lifetime ('a).
                        let rest = &text[i + 1..];
                        if rest.starts_with('\\') {
                            // Past the backslash and what it escapes (`'\''`).
                            i += 1 + rest.get(2..).and_then(|tail| tail.find('\'')).map_or(rest.len(), |at| at + 3);
                            continue;
                        }
                        if let Some(c) = rest.chars().next() {
                            if rest[c.len_utf8()..].starts_with('\'') {
                                i += 1 + c.len_utf8() + 1;
                                continue;
                            }
                        }
                    }
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' => depth = depth.saturating_sub(1),
                    b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            return i + 1;
                        }
                    }
                    b';' if depth == 0 => return i + 1,
                    _ => {}
                }
                i += 1;
            }
            panic!("an item under #[cfg(test)] has no end");
        }

        // What ai-router-core keeps for the tests of both crates is test code too.
        let text = &text.replace(crate::source_scan::TEST_SUPPORT, "#[cfg(test)]");
        let mut out = String::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("#[cfg(test)]") {
            out.push_str(&rest[..at]);
            let after = at + "#[cfg(test)]".len();
            rest = &rest[item_end(rest, after)..];
        }
        out.push_str(rest);
        out.lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// SE-60: what an AI service answers is read through the bounded readers
    /// of this file and nowhere else. reqwest's `.json()`, `.text()` and
    /// `.bytes()` collect a body of any size, and the one thing that stops a
    /// service that does not end it is the request's own timeout (ten minutes to
    /// an hour for an inference). The files that read a reply are listed
    /// (BOUNDED_READ_FILES), and every file that uses the AI client has to be
    /// among them (the list of the test above, AI_SERVICE_FILES): a new one has
    /// to be added on purpose, and none of them calls the three. A stream is
    /// read through `ByteLineBuffer` (common/byte_lines.rs), and the test says
    /// so of every listed file that calls `bytes_stream()`.
    #[test]
    fn replies_of_ai_services_are_read_through_the_bounded_readers() {
        // A file that uses the AI client and is not scanned would be a hole
        // that nothing reports.
        for file in AI_SERVICE_FILES.iter().filter(|file| !NO_REPLY_READ.contains(file)) {
            assert!(
                BOUNDED_READ_FILES.contains(file),
                "{file} uses the AI client but is not in BOUNDED_READ_FILES: its replies are not checked for reqwest's .json()/.text()/.bytes()"
            );
        }
        // The one stream that is not an AI service's reply: the download of a
        // file from our own backend to a scratch file, which is not cut into
        // lines and ends at the file's own size when the backend gives it (the
        // size is checked against the free space before it starts); a body
        // without a length stops only at the idle timeout.
        const FILE_DOWNLOADS: &[&str] = &["src/workers/rag_index_worker/backend.rs"];
        let direct_read = direct_read_pattern();
        let root = std::path::Path::new(crate::source_scan::BACKEND_DIR);
        // The files of this repository's crates are there: a file listed that
        // moved away would let its reads through without a word. (The app's
        // backend, `src/`, is not in this repository.)
        for relative in BOUNDED_READ_FILES.iter().filter(|relative| !relative.starts_with("src/")) {
            assert!(root.join(relative).is_file(), "{relative} is in BOUNDED_READ_FILES but is not there: list where it is now");
        }
        for relative in BOUNDED_READ_FILES.iter().filter(|relative| root.join(relative).exists()) {
            let text = std::fs::read_to_string(root.join(relative))
                .unwrap_or_else(|error| panic!("{relative} is listed but cannot be read: {error}"));
            // The code, without its tests and comment lines.
            let code = without_test_code(&text);
            if let Some(found) = direct_read.find(&code) {
                let line = code[..found.start()].matches('\n').count() + 1;
                panic!(
                    "{relative} (line {line} of its code) reads a reply with reqwest's {}: the reply of an AI service goes through read_capped, read_text_capped, read_json_capped, read_json_as_capped, read_status_json or read_error_body in common/http.rs (the LLM wire: its own http.rs)",
                    found.as_str().trim_end_matches(".await").trim()
                );
            }
            // A body read as a stream is cut into lines through ByteLineBuffer
            // (one line without an end is an error), not with a Vec of its own
            // (SE-61: the pull of a model grew its line without a limit). The
            // OpenAI-compatible stream's StreamAccumulator owns one.
            if code.contains(".bytes_stream()")
                && !FILE_DOWNLOADS.contains(relative)
                && !code.contains("ByteLineBuffer")
                && !code.contains("StreamAccumulator")
            {
                panic!(
                    "{relative} reads a body with bytes_stream() but not through ByteLineBuffer (common/byte_lines.rs) or StreamAccumulator: a line that never ends would grow without a limit"
                );
            }
        }
    }

    /// The same rule for every reply of every service the backend asks, not
    /// only the AI services' (open-research-priority-fixes-2026-10-26.md):
    /// SearXNG, Nominatim, Google, Collabora's page and the backend's own
    /// gate answered through reqwest's `.json()`, `.text()` and `.bytes()`,
    /// which collect a body of any size. A body is read through
    /// `read_capped` and the readers built on it, with a limit named for what
    /// it reads. The multipart fields of an upload (`field.bytes()`) are not
    /// a reply, and are limited where the upload is read; a place that must
    /// read a reply whole is listed here with its reason.
    #[test]
    fn no_reply_is_read_without_a_limit_anywhere() {
        /// (file, why a reply may be read whole there).
        const READ_WHOLE: &[(&str, &str)] = &[
            ("core/src/source_scan.rs", "the scanner of the sources: it holds the text of `#[cfg(test)]` and makes no request"),
        ];
        let pattern = regex::Regex::new(r"(\w*)\s*\.(json|text|bytes)(::<[^;{}]*?>)?\(\)\s*\.await").unwrap();
        for (relative, path) in crate::source_scan::rust_sources() {
            if READ_WHOLE.iter().any(|(file, _)| *file == relative) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            // The scan of a file whose test items it cannot follow would pass for
            // it: those are read on their own.
            let code = std::panic::catch_unwind(|| without_test_code(&text))
                .unwrap_or_else(|_| panic!("{relative}: the scan cannot find where an item under #[cfg(test)] ends"));
            for found in pattern.captures_iter(&code) {
                if &found[1] == "field" {
                    continue;
                }
                let at = found.get(0).unwrap().start();
                let line = code[..at].matches('\n').count() + 1;
                panic!(
                    "{relative} (line {line} of its code) reads a reply with reqwest's {}: it goes through read_capped, read_text_capped, read_json_capped or read_json_as_capped in common/http.rs (the LLM wire: its own http.rs), with a limit named for what it reads",
                    found[0].trim().trim_end_matches(".await").trim()
                );
            }
        }
    }

    /// SE-60: the scan reads the code after a test module too, and sees a read
    /// with a parenthesised turbofish. The first version cut each file at its
    /// first `#[cfg(test)]` (startup_benchmarks.rs has 500 lines of code after
    /// it) and its pattern stopped at a `)` in the type arguments.
    #[test]
    fn the_scan_for_direct_reads_covers_code_after_a_test_module() {
        let pattern = direct_read_pattern();
        let source = r##"
fn before() { let a = 1; }

#[cfg(test)]
mod tests {
    // a brace in a comment {
    fn t() {
        let s = "}{";
        let raw = r#"}}} "#;
        let c = '}';
        let lifetime: &'static str = "x";
        response.json().await;
    }
}

#[cfg(test)]
use std::collections::{HashMap, HashSet};

#[cfg(test)]
const SMALL: [u8; 2] = [1, 2];

fn after() {
    let pair = response.json::<(A, B)>().await;
}

#[cfg(test)]
mod more_tests {
    fn t() { response.text().await; }
}

fn last() {
    response.bytes().await;
    response.json::<Vec<(A, B)>>()
        .await;
}
"##;
        let code = without_test_code(source);
        assert!(!code.contains("mod tests") && !code.contains("more_tests") && !code.contains("HashMap"), "{code}");
        assert!(code.contains("fn before") && code.contains("fn after") && code.contains("fn last"), "{code}");
        let found: Vec<&str> = pattern.find_iter(&code).map(|found| found.as_str()).collect();
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].starts_with(".json::<(A, B)>()"), "{found:?}");
        assert!(found[1].starts_with(".bytes()"), "{found:?}");
        assert!(found[2].starts_with(".json::<Vec<(A, B)>>()"), "{found:?}");
        // The tests' own reads (the `.json().await` in `t`) are not code.
        assert!(!code.contains("response.text()"));
    }

    /// SE-60: on the real files, the scan drops the tests. That it keeps what
    /// is after them is held by `the_scan_for_direct_reads_covers_code_after_a_test_module`
    /// (no real file has code after its tests any more).
    #[test]
    fn the_scan_keeps_the_code_after_the_tests_of_the_real_files() {
        let root = std::path::Path::new(crate::source_scan::BACKEND_DIR);
        for relative in BOUNDED_READ_FILES.iter().filter(|relative| root.join(relative).exists()) {
            let code = without_test_code(&std::fs::read_to_string(root.join(relative)).unwrap());
            for test_marker in ["#[test]", "#[tokio::test]", "#[cfg(test)]", "mod tests"] {
                assert!(!code.contains(test_marker), "{relative} still has {test_marker} in its code");
            }
        }
    }

    /// security-review-fixes-2026-10-06.md SR-67: a 307 from an AI service is
    /// handed back, not followed with the token and the body to wherever it
    /// points.
    #[tokio::test]
    async fn the_ai_client_does_not_follow_a_redirect() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn server(response: String) -> (u16, Arc<AtomicUsize>) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let hits = Arc::new(AtomicUsize::new(0));
            let counted = hits.clone();
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    counted.fetch_add(1, Ordering::SeqCst);
                    let response = response.clone();
                    tokio::spawn(async move {
                        let mut buffer = [0u8; 4096];
                        let _ = stream.read(&mut buffer).await;
                        let _ = stream.write_all(response.as_bytes()).await;
                        let _ = stream.shutdown().await;
                    });
                }
            });
            (port, hits)
        }

        let (inner, inner_hits) = server(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string(),
        )
        .await;
        let (outer, _) = server(format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{inner}/collections\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ))
        .await;
        let client = base_builder().build().unwrap();
        let response = with_api_key(client.post(format!("http://127.0.0.1:{outer}/api/chat")), Some("row-key"))
            .body("{\"messages\":[]}")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(inner_hits.load(Ordering::SeqCst), 0);
    }

    /// SD-72: a 3xx from an OpenAI-compatible row's server, asked through the
    /// external client (`Clients::llm`), is the answer, not a way to the main
    /// node's loopback. The inner server must see no request at all.
    #[tokio::test]
    async fn the_external_client_does_not_follow_a_rows_redirect() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn server(response: String) -> (u16, Arc<AtomicUsize>) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let hits = Arc::new(AtomicUsize::new(0));
            let counted = hits.clone();
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    counted.fetch_add(1, Ordering::SeqCst);
                    let response = response.clone();
                    tokio::spawn(async move {
                        let mut buffer = [0u8; 4096];
                        let _ = stream.read(&mut buffer).await;
                        let _ = stream.write_all(response.as_bytes()).await;
                        let _ = stream.shutdown().await;
                    });
                }
            });
            (port, hits)
        }

        let (inner, inner_hits) = server(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string(),
        )
        .await;
        let (outer, _) = server(format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{inner}/api/chat\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ))
        .await;
        let endpoint = llm_wire::openai_compat::Endpoint { base_url: format!("http://127.0.0.1:{outer}/v1"), api_key: None };
        let error = llm_wire::openai_compat::chat_completion(
            &Clients::new(None).unwrap().llm().external,
            &endpoint,
            &serde_json::json!({"model": "m", "messages": []}),
            Duration::from_secs(10),
        )
        .await
        .unwrap_err();
        assert!(error.contains("307"), "{error}");
        assert_eq!(inner_hits.load(Ordering::SeqCst), 0);
    }

    /// The variables of a proxy, set for the process that runs
    /// [`the_clients_read_no_proxy_from_the_environment`]'s other half.
    const PROXY_VARIABLES: [&str; 6] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"];

    /// Where the other half asks (set only for that process).
    const TARGET_VARIABLE: &str = "AI_ROUTER_TEST_PROXY_TARGET";

    /// No client reads a proxy from the environment: with `HTTP_PROXY` set, a
    /// request to an AI service went to the proxy it named, the row's key
    /// with it, in the clear (ai-router-no-proxy-2026-11-08.md). The
    /// variables are the process's, and the other tests here make clients
    /// side by side, so the clients are made in a process of their own (this
    /// test binary again, running [`the_clients_in_an_environment_with_a_proxy`]),
    /// with every proxy variable naming a listener here, and `NO_PROXY` and
    /// `REQUEST_METHOD` (with which reqwest reads no `HTTP_PROXY`) taken out:
    /// the server they ask is asked by each of [`Clients`]' clients, by the
    /// egress client (through the proxy of its own, which also refuses for
    /// the public policy) and by the Drive client, and the listener is never
    /// reached.
    #[test]
    fn the_clients_read_no_proxy_from_the_environment() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let listen = |answer: &'static str| {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let hits = Arc::new(AtomicUsize::new(0));
            let counted = hits.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    counted.fetch_add(1, Ordering::SeqCst);
                    let mut request = [0u8; 4096];
                    let _ = stream.read(&mut request);
                    let _ = stream.write_all(answer.as_bytes());
                }
            });
            (port, hits)
        };
        let (target, target_hits) = listen("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        let (proxy, proxy_hits) = listen("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let name = concat!(module_path!(), "::the_clients_in_an_environment_with_a_proxy");
        let name = name.split_once("::").map(|(_, rest)| rest).unwrap_or(name);
        let mut half = std::process::Command::new(std::env::current_exe().unwrap());
        half.args(["--exact", name, "--test-threads=1", "--nocapture"])
            .env(TARGET_VARIABLE, format!("http://127.0.0.1:{target}/"))
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .env_remove("REQUEST_METHOD");
        for variable in PROXY_VARIABLES {
            half.env(variable, format!("http://127.0.0.1:{proxy}"));
        }
        let ran = half.output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
        assert!(ran.status.success() && said.contains("1 passed"), "the other half failed:\n{said}");
        assert_eq!(proxy_hits.load(Ordering::SeqCst), 0, "a client went to the environment's proxy:\n{said}");
        assert_eq!(target_hits.load(Ordering::SeqCst), 8, "every client reached the server it asked:\n{said}");
    }

    /// The other half of [`the_clients_read_no_proxy_from_the_environment`]:
    /// with [`TARGET_VARIABLE`] set (only there), every client asks it once.
    /// Run on its own, it does nothing.
    #[tokio::test]
    async fn the_clients_in_an_environment_with_a_proxy() {
        let Ok(target) = std::env::var(TARGET_VARIABLE) else { return };
        let port: u16 = target.trim_end_matches('/').rsplit(':').next().unwrap().parse().unwrap();
        let clients = Clients::new(Some("full-token")).unwrap();
        for client in [&clients.ai, &clients.backend, &clients.support, &clients.office, &clients.external, &clients.identity] {
            let response = client.get(&target).send().await.expect("the server it asks, not the environment's proxy");
            assert_eq!(response.status(), reqwest::StatusCode::OK);
        }
        // The egress client goes through its own proxy, which its policy lets reach the server,
        // and not around it: the public policy refuses the loopback, and the server is not asked.
        let egress = clients.egress_with(crate::egress_proxy::EgressPolicy::custom(vec![port], |ip| ip.is_loopback())).await.unwrap();
        assert_eq!(egress.client().get(&target).send().await.unwrap().status(), reqwest::StatusCode::OK);
        let public = clients.egress().await.unwrap();
        assert_eq!(public.client().get(&target).send().await.unwrap().status(), reqwest::StatusCode::FORBIDDEN);
        // The Drive client is a blocking one, made and used off the runtime.
        let drive = tokio::task::spawn_blocking(move || {
            drive_client(Duration::from_secs(10)).unwrap().get(&target).send().map(|response| response.status())
        });
        assert_eq!(drive.await.unwrap().unwrap(), reqwest::StatusCode::OK);
    }

    /// Every client built in this file drops the environment's proxy: each
    /// `Client::builder()` of its code goes on with `.no_proxy()`, so a
    /// builder added here does not read `HTTP_PROXY` again unnoticed
    /// (ai-router-no-proxy-2026-11-08.md). Clients are built here only
    /// ([`clients_are_made_here_and_the_token_header_is_named_here`]); the
    /// two are the async base and the Drive client, both asked by
    /// [`the_clients_read_no_proxy_from_the_environment`].
    #[test]
    fn every_client_built_here_drops_the_environments_proxy() {
        let code: Vec<&str> = crate::source_scan::production_lines(include_str!("http.rs"))
            .into_iter()
            .map(|(_, line)| line.trim())
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .collect();
        let builders: Vec<usize> = (0..code.len()).filter(|&n| code[n].contains("Client::builder()")).collect();
        assert_eq!(builders.len(), 2, "a client builder was added or taken out: ask it in the_clients_read_no_proxy_from_the_environment too");
        for n in builders {
            assert_eq!(code.get(n + 1).copied(), Some(".no_proxy()"), "`{}` does not go on with .no_proxy()", code[n]);
        }
    }

    /// A local server that sends `head`, then `body` in pieces; with
    /// `endless` set, it goes on with `body` until the client leaves.
    async fn body_server(head: &'static str, body: &'static [u8], endless: bool) -> u16 {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else { return };
                tokio::spawn(async move {
                    let mut request = [0u8; 4096];
                    let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut request).await;
                    let _ = stream.write_all(head.as_bytes()).await;
                    loop {
                        if stream.write_all(body).await.is_err() || !endless {
                            break;
                        }
                    }
                    let _ = stream.shutdown().await;
                });
            }
        });
        port
    }

    /// SD-23: a body is read only up to its limit; past it the reader says so
    /// and stops, instead of keeping everything an endless server sends.
    #[tokio::test]
    async fn a_body_is_read_only_up_to_its_limit() {
        const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n";
        let client = reqwest::Client::new();

        let port = body_server(HEAD, b"0123456789", false).await;
        let response = client.get(format!("http://127.0.0.1:{port}/")).send().await.unwrap();
        let body = read_capped(response, 100).await.unwrap();
        assert_eq!((body.bytes.as_slice(), body.truncated), (b"0123456789".as_slice(), false));
        assert_eq!(body.content_type, "text/plain");

        let port = body_server(HEAD, &[b'a'; 4096], true).await;
        let response = client.get(format!("http://127.0.0.1:{port}/")).send().await.unwrap();
        let body = read_capped(response, 10_000).await.unwrap();
        assert_eq!((body.bytes.len(), body.truncated), (10_000, true));

        let response = client.get(format!("http://127.0.0.1:{port}/")).send().await.unwrap();
        let error = read_text_capped(response, 10_000).await.unwrap_err();
        assert!(error.contains("larger than 10000"), "{error}");

        // The length it declares is enough, before a byte is read.
        const BIG: &str = "HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\nConnection: close\r\n\r\n";
        let port = body_server(BIG, b"x", false).await;
        let response = client.get(format!("http://127.0.0.1:{port}/")).send().await.unwrap();
        assert!(read_json_capped(response, 1000).await.unwrap_err().contains("larger than"));

        // A failed answer's body is cut at the error limit, not refused.
        let port = body_server(HEAD, &[b'e'; 4096], true).await;
        let response = client.get(format!("http://127.0.0.1:{port}/")).send().await.unwrap();
        assert_eq!(read_error_body(response).await.len(), ERROR_BODY_MAX_BYTES);
    }

    #[test]
    fn blank_token_yields_no_header() {
        assert!(internal_token_headers(None).is_empty());
        assert!(internal_token_headers(Some("   ")).is_empty());
    }
}
