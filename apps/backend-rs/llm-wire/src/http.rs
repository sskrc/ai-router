//! The key a row's request carries, and the reads of what a model server
//! answers, up to their limits.
//!
//! A copy of the same reading in ai-router-core's `http.rs` (the crate does
//! not build on ai-router-core, so a chat server that takes this crate does not
//! take ai-router-core with it). What the two copies read is held the same by
//! one test, written in each (`a_capped_read_keeps_to_its_limit_and_says_so`);
//! the clients are the caller's, made there.
//!
//! `response.text()`, `.json()` and `.bytes()` read a body of any size into the
//! process, and the only thing that ends a server that never stops is the
//! request's own timeout: ten minutes for an inference call. A model server or
//! a provider that answers with an endless body could use up the memory of the
//! process that asked (security-review-2026-10-10.md SD-23, SD-28). Every read
//! of what such a server sends goes through here.

use std::time::Duration;

/// Upper bound for one non-streaming inference call. Generation can take
/// minutes, so this is deliberately generous — the point is only that a
/// wedged server eventually releases the caller instead of pinning the
/// request (and its runtime task) forever.
///
/// Not a streamed call's: a limit on the whole call cut a stream that was
/// still coming, at ten minutes of a long answer (a page of HTML written into
/// one tool call on a slow row), and the reader said only "error decoding
/// response body" (stream-whole-timeout-2026-12-09.md). A stream has
/// [`INFERENCE_STREAM_IDLE`] instead.
pub const INFERENCE_REQUEST_TIMEOUT: Duration = Duration::from_secs(600);

/// How long a streamed inference call may go without a byte from the model's
/// server: before the answer's head (the prompt read, a model loaded), and
/// between the pieces after it. Each byte starts it again, so an answer that
/// goes on coming is not cut however long it is; a server that hangs is given
/// up after this.
pub const INFERENCE_STREAM_IDLE: Duration = Duration::from_secs(600);

/// `future`, given up after `idle` with nothing.
pub async fn within_idle<T>(idle: Duration, future: impl std::future::Future<Output = T>) -> Option<T> {
    tokio::time::timeout(idle, future).await.ok()
}

/// One non-streaming body: JSON of a chat reply, a list of models, a caption.
/// Replies are text; this is far above any of them.
pub const AI_RESPONSE_MAX_BYTES: usize = 16 * 1024 * 1024;

/// A status answer: `/api/ps`, `/api/version`. A few hundred bytes in
/// practice; these are asked again and again, so the limit is low.
pub const AI_STATUS_MAX_BYTES: usize = 1024 * 1024;

/// A server's list of its models (`GET /models`, `/v1/models`, `/api/tags`), the
/// admin's "which models does it serve" (`LlmServer::list_models`). It is the
/// one read here that is more than a status: a router in front of many
/// providers lists hundreds of models with their descriptions and prices
/// (OpenRouter's `GET /models` is of the order of a megabyte, past the 1 MiB
/// of a status), so it has a limit of its own, four times that and a quarter of
/// [`AI_RESPONSE_MAX_BYTES`]. A list past it is refused, not cut: a cut list
/// is a list with models missing, which the admin could not tell from the real
/// one. Anthropic's list comes in pages of at most 1000, each under it.
pub const AI_MODEL_LIST_MAX_BYTES: usize = 4 * 1024 * 1024;

/// How long the admin waits for one answer of a model list: what the router
/// mode's `GET /models` of an unload waits for (`openai_compat::unload_router_model`).
pub const MODEL_LIST_TIMEOUT: Duration = Duration::from_secs(10);

/// The most models of one list that are kept (a server that lists more has its
/// list cut to this, the admin's screen being a list to tick through).
pub const MODEL_LIST_MAX_MODELS: usize = 5000;

/// A streamed reply in all (SSE or NDJSON), counted in bytes on the wire.
pub const AI_STREAM_MAX_BYTES: usize = 32 * 1024 * 1024;

/// One line of such a stream.
pub const AI_STREAM_LINE_MAX_BYTES: usize = ai_contract::byte_lines::DEFAULT_MAX_LINE_BYTES;

/// The body of a failed response, which is only read for the message in it.
pub const ERROR_BODY_MAX_BYTES: usize = 64 * 1024;

/// `builder` with a row's key as `Authorization: Bearer`; as it was when the
/// row has none. Every request to an Ollama and an OpenAI-compatible server
/// takes its key here, from its own row, so a key goes to its row's URL only.
pub(crate) fn with_api_key(builder: reqwest::RequestBuilder, api_key: Option<&str>) -> reqwest::RequestBuilder {
    match api_key.map(str::trim).filter(|key| !key.is_empty()) {
        Some(key) => builder.bearer_auth(key),
        None => builder,
    }
}

/// `{base}/{path}`, with one slash between them whatever either brings.
pub(crate) fn join_url(base: &str, path: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), path.trim_start_matches('/'))
}

/// What [`read_capped`] read of a response (its bytes: nothing here reads its
/// type).
#[derive(Debug)]
pub(crate) struct CappedBody {
    pub bytes: Vec<u8>,
    /// The body went on past the limit; `bytes` is its first `max_bytes`.
    pub truncated: bool,
}

/// Up to `max_bytes` of `response`'s body, reading no more than that off the
/// wire.
pub(crate) async fn read_capped(mut response: reqwest::Response, max_bytes: usize) -> Result<CappedBody, String> {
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
    Ok(CappedBody { bytes, truncated })
}

/// The body of a failed response as text, for its message: at most
/// [`ERROR_BODY_MAX_BYTES`], empty if it could not be read.
pub(crate) async fn read_error_body(response: reqwest::Response) -> String {
    match read_capped(response, ERROR_BODY_MAX_BYTES).await {
        Ok(body) => String::from_utf8_lossy(&body.bytes).into_owned(),
        Err(_) => String::new(),
    }
}

pub(crate) fn body_too_large(max_bytes: usize) -> String {
    format!("the response is larger than {max_bytes} bytes")
}

/// A whole body as text, or an error when it is past `max_bytes` (stated by
/// Content-Length before anything is read, or found while reading).
pub(crate) async fn read_text_capped(response: reqwest::Response, max_bytes: usize) -> Result<String, String> {
    if response.content_length().is_some_and(|length| length > max_bytes as u64) {
        return Err(body_too_large(max_bytes));
    }
    let body = read_capped(response, max_bytes).await?;
    if body.truncated {
        return Err(body_too_large(max_bytes));
    }
    Ok(String::from_utf8_lossy(&body.bytes).into_owned())
}

/// A whole JSON body, with the same limit as [`read_text_capped`].
pub(crate) async fn read_json_capped(response: reqwest::Response, max_bytes: usize) -> Result<serde_json::Value, String> {
    read_json_as_capped(response, max_bytes).await
}

/// A whole JSON body as `T`, with the same limit as [`read_text_capped`].
pub(crate) async fn read_json_as_capped<T: serde::de::DeserializeOwned>(response: reqwest::Response, max_bytes: usize) -> Result<T, String> {
    let text = read_text_capped(response, max_bytes).await?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

/// Why a server's list of models could not be read. None of it holds a key:
/// the status line of a refusal is all of what the server said that is kept
/// (an answer to a wrong key may name the key, partly masked), and the text of
/// a failure to connect is the client's own, which names the URL asked and no
/// header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListFailure {
    /// The server did not answer (not up, no route to it, the time ran out).
    Unreachable(String),
    /// It answered with an error status: a wrong key is a 401.
    Refused { status: u16, line: String },
    /// It answered 200 with something that is not a list of models, or one past
    /// [`AI_MODEL_LIST_MAX_BYTES`].
    Unreadable(String),
}

impl std::fmt::Display for ListFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(error) => write!(f, "{error}"),
            Self::Refused { line, .. } => write!(f, "{line}"),
            Self::Unreadable(error) => write!(f, "{error}"),
        }
    }
}

/// Send `request` (a `GET` of a model list) and read its answer as JSON, up to
/// [`AI_MODEL_LIST_MAX_BYTES`], within [`MODEL_LIST_TIMEOUT`].
pub(crate) async fn get_model_list(request: reqwest::RequestBuilder) -> Result<serde_json::Value, ListFailure> {
    let response = request.timeout(MODEL_LIST_TIMEOUT).send().await.map_err(|error| ListFailure::Unreachable(error.without_url().to_string()))?;
    let status = response.status();
    if !status.is_success() {
        return Err(ListFailure::Refused { status: status.as_u16(), line: format!("HTTP {status}") });
    }
    read_json_capped(response, AI_MODEL_LIST_MAX_BYTES).await.map_err(ListFailure::Unreadable)
}

/// What a status probe found.
#[derive(Debug)]
pub(crate) enum ProbeOutcome {
    /// It answered its status.
    Answered(serde_json::Value),
    /// It answered 2xx with a body that is not its status.
    Unreadable,
    /// It answered with an error status, and why.
    Refused(reqwest::StatusCode, String),
    /// It did not answer.
    Down(String),
}

#[derive(Debug)]
pub(crate) struct StatusProbe {
    pub latency_ms: u64,
    pub outcome: ProbeOutcome,
}

/// Send `request` and read its answer as a status, up to
/// [`AI_STATUS_MAX_BYTES`], timing it.
pub(crate) async fn probe_status(request: reqwest::RequestBuilder) -> StatusProbe {
    let started = std::time::Instant::now();
    let outcome = match request.send().await {
        Ok(response) if response.status().is_success() => match read_json_capped(response, AI_STATUS_MAX_BYTES).await {
            Ok(value) => ProbeOutcome::Answered(value),
            Err(_) => ProbeOutcome::Unreadable,
        },
        Ok(response) => {
            let status = response.status();
            ProbeOutcome::Refused(status, read_error_body(response).await)
        }
        // Without the URL, as `ai-router-core`'s probe (issue-audit-fixes-2026-11-24.md).
        Err(error) => ProbeOutcome::Down(error.without_url().to_string()),
    };
    StatusProbe { latency_ms: started.elapsed().as_millis() as u64, outcome }
}

/// A local server that answers with a head and then an endless body, for the
/// tests of a reader of a model server's reply (SE-60). It stops sending at
/// `SENT_MAX` and then holds the connection open, so a reader
/// with no limit sits there until its own timeout, having read all of it, and
/// one with a limit has left long before. (ai-router-core's `http.rs` has the
/// same server, with more ways to answer, for its own readers.)
#[cfg(test)]
pub(crate) mod endless_server {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// What the server sends at most. Above any limit under test plus what the
    /// socket buffers hold in flight.
    pub const SENT_MAX: usize = 64 * 1024 * 1024;
    /// What can be on the way between the server's `write` and the reader's
    /// `read` when the reader stops: the socket buffers of both ends.
    const IN_FLIGHT_SLACK: usize = 24 * 1024 * 1024;

    pub struct EndlessServer {
        pub url: String,
        written: Arc<AtomicUsize>,
    }

    impl EndlessServer {
        /// The reader of this server took no more than `limit` bytes (and what
        /// was on the way).
        pub fn assert_read_at_most(&self, limit: usize) {
            let written = self.written.load(Ordering::SeqCst);
            assert!(written <= limit + IN_FLIGHT_SLACK, "the reader took {written} bytes, past its limit of {limit}");
        }
    }

    /// Answers `200 OK` with JSON and an endless body (no Content-Length).
    pub async fn serve() -> EndlessServer {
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
                    let mut request = [0u8; 8192];
                    let _ = stream.read(&mut request).await;
                    if stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n").await.is_err() {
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

    /// The capped read is written three times: here, in ai-router-core's
    /// `http.rs` and in ai-router-client's `body.rs` (neither of the other two
    /// crates builds on another, so the app or the chat server that takes one
    /// does not take the rest). The same test, with the same cases, is in
    /// each: a read that one keeps to and another does not shows here first.
    /// When this fails, make the same change to the other copies and to this
    /// test in each (ai-router-split-2026-11-02.md, "ずれの恐れがある写し");
    /// ai-router-core's `the_copies_of_the_capped_read_keep_one_test` holds the
    /// three bodies the same.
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

    /// A row's key goes as a bearer, to that row's request only; a row
    /// without one (or a blank one) sends none.
    #[tokio::test]
    async fn a_rows_key_goes_with_its_request_only() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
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
        let client = reqwest::Client::new();
        with_api_key(client.get(&url), Some(" row-key ")).send().await.unwrap();
        assert!(seen_rx.recv().await.unwrap().contains("authorization: bearer row-key\r\n"));
        for none in [None, Some(""), Some("  ")] {
            with_api_key(client.get(&url), none).send().await.unwrap();
            assert!(!seen_rx.recv().await.unwrap().contains("authorization"), "{none:?}");
        }
    }
}
