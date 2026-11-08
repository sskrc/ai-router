//! The chat's HTTP clients, one per kind of destination ([`Clients`]), the
//! client of a request a model composed ([`EgressClient`]), and the bounded
//! reads of what a server answers.
//!
//! A copy of `core/src/http.rs` of AI-Router's `ai-router-core` (the copy's
//! source), with what the chat uses: its clients carry no credential of their
//! own (a request adds the key it is for: the AI-Router token bound to a chat
//! token, an external API's key, which `llm-wire` adds), and the clients of an
//! app's own backend, office server and identity provider did not come. The
//! bounded read is the same as AI-Router's three copies (`core`, the client's
//! `body.rs`, the LLM wire's `http.rs`), and keeps their test with the same body
//! (`a_capped_read_keeps_to_its_limit_and_says_so`; `guards.rs` holds it to its
//! fingerprint, repo-split-2026-11-02.md "ずれの恐れがある写し").

use std::time::Duration;

/// The HTTP clients of the chat's process, one per kind of destination, made
/// once. None follows a redirect (SR-67, SD-72, SE-43): no server the chat
/// asks redirects its endpoints, and a 3xx followed would carry the request,
/// its key with it, wherever it pointed. A request sets its own timeout where
/// it needs one. None carries a credential: a request adds the one it is for.
#[derive(Clone, Debug)]
pub struct Clients {
    /// AI-Router and the AI servers of the operator's network (an LLM row's
    /// server, which `llm-wire` asks through it).
    pub ai: reqwest::Client,
    /// The services that are not AI services: the operator's SearXNG.
    pub support: reqwest::Client,
    /// Third parties: the external LLM APIs.
    pub external: reqwest::Client,
}

/// A client that reaches the web through its own [`EgressProxy`]: every
/// connection it makes (redirects and name lookups included) is checked by
/// `policy` when it is opened, so a request the model composed cannot be
/// pointed at this machine or its network. One per request: the proxy is
/// gone when this is dropped. No token, no cookies, no redirects of its own
/// (the caller follows them, checking each hop).
///
/// [`EgressProxy`]: crate::egress_proxy::EgressProxy
pub struct EgressClient {
    client: reqwest::Client,
    _proxy: crate::egress_proxy::EgressProxy,
}

impl EgressClient {
    pub async fn start(policy: crate::egress_proxy::EgressPolicy) -> Result<Self, String> {
        let proxy = crate::egress_proxy::EgressProxy::start(policy)
            .await
            .map_err(|error| format!("failed to start the egress proxy: {error}"))?;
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

    /// The clients.
    pub fn new() -> Result<Self, String> {
        let built = |builder: reqwest::ClientBuilder, what: &str| {
            builder.build().map_err(|error| format!("failed to build the {what} HTTP client: {error}"))
        };
        Ok(Self {
            ai: built(base_builder(), "AI")?,
            support: built(base_builder(), "support")?,
            external: built(base_builder().connect_timeout(Duration::from_secs(10)), "external")?,
        })
    }
}

/// What every client starts from: a short connect timeout, keep-alive
/// pooling, no redirects (security-review-fixes-2026-10-06.md SR-67: reqwest
/// would follow one to any host and port with the request's headers that are
/// not Authorization or Cookie, and for 307/308 send the body again), and no
/// proxy of the environment's: reqwest reads `HTTP_PROXY`, `HTTPS_PROXY`,
/// `ALL_PROXY` and `NO_PROXY` by itself, and a request to AI-Router with the
/// AI-Router token bound to a chat token went to whatever proxy the process
/// was started with, over plain HTTP (the chat reads no environment but its
/// log's two variables, `env.rs`). A client that goes through a proxy names its
/// own ([`EgressClient`]).
fn base_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .pool_idle_timeout(Duration::from_secs(60))
        .tcp_keepalive(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
}

// ---------------------------------------------------------------- bounded reads
//
// `response.text()`, `.json()` and `.bytes()` read a body of any size into the
// process, and the only thing that ends a server that never stops is the
// request's own timeout: ten minutes for an inference call. A server that
// answers with an endless body could use up the memory of the process that
// asked (security-review-2026-10-10.md SD-23, SD-28). Every read of what a
// server sends goes through here; what an LLM row's server sends goes through
// the LLM wire's copy, with the same limits.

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

pub fn body_too_large(max_bytes: usize) -> String {
    format!("the response is larger than {max_bytes} bytes")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The capped read is written four times: here, and in AI-Router's three
    /// copies (`core/src/http.rs`, the AI-Router client's `body.rs` and the LLM
    /// wire's `http.rs`). A repository that takes a copy cannot read the others'
    /// files, so the same test, with the same cases, is in each: a read that one
    /// keeps to and another does not shows here first. When this fails, make the
    /// same change to the other copies and to this test in each (the table
    /// "ずれの恐れがある写し" of repo-split-2026-11-02.md).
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

    /// A server on the loopback that hands every connection to `answer` with
    /// what it read of the request, and counts the connections.
    async fn server(response: String) -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>, tokio::sync::mpsc::UnboundedReceiver<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = hits.clone();
        let (seen_tx, seen_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let (response, seen_tx) = (response.clone(), seen_tx.clone());
                tokio::spawn(async move {
                    let mut buffer = [0u8; 4096];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let _ = seen_tx.send(String::from_utf8_lossy(&buffer[..read]).to_ascii_lowercase());
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        (port, hits, seen_rx)
    }

    /// SD-45: no client carries a credential of its own. A key is a request's
    /// (the AI-Router token bound to a chat token, an external API's), and goes
    /// with the requests it is for only.
    #[tokio::test]
    async fn no_client_carries_a_credential() {
        let (port, _, mut seen) = server("HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string()).await;
        let url = format!("http://127.0.0.1:{port}/");
        let clients = Clients::new().unwrap();
        for client in [&clients.ai, &clients.support, &clients.external] {
            client.get(&url).send().await.unwrap();
            let request = seen.recv().await.unwrap();
            assert!(!request.contains("authorization") && !request.contains("x-api-key") && !request.contains("cookie"), "{request}");
        }
        // A request's own key goes with it.
        clients.ai.get(&url).bearer_auth("bound-token").send().await.unwrap();
        assert!(seen.recv().await.unwrap().contains("authorization: bearer bound-token\r\n"));
    }

    /// SR-67 (security-review-fixes-2026-10-06.md) and SD-72
    /// (security-review-fixes-2026-10-10.md): a 307 is handed back,
    /// not followed with the key and the body to wherever it points, by any of
    /// the clients. The server it points to sees no request at all.
    #[tokio::test]
    async fn no_client_follows_a_redirect() {
        let (inner, inner_hits, _) = server("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string()).await;
        let (outer, _, _) = server(format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{inner}/collections\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ))
        .await;
        let clients = Clients::new().unwrap();
        for client in [&clients.ai, &clients.support, &clients.external] {
            let response = client.post(format!("http://127.0.0.1:{outer}/v1/messages")).bearer_auth("bound-token").body("{\"messages\":[]}").send().await.unwrap();
            assert_eq!(response.status(), reqwest::StatusCode::TEMPORARY_REDIRECT);
        }
        assert_eq!(inner_hits.load(std::sync::atomic::Ordering::SeqCst), 0);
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

    // The same test, with the same body, is AI-Router's (`guards.rs` holds it to
    // its fingerprint).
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

    /// The variables of a proxy, set for the process that runs
    /// [`the_clients_read_no_proxy_from_the_environment`]'s other half.
    const PROXY_VARIABLES: [&str; 6] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"];

    /// Where the other half asks (set only for that process).
    const TARGET_VARIABLE: &str = "AI_CHAT_TEST_PROXY_TARGET";

    /// No client reads a proxy from the environment: a request to AI-Router
    /// with the AI-Router token bound to a chat token went to the proxy
    /// `HTTP_PROXY` named, in the clear (the review of B1). The variables are the
    /// process's, so the clients are made in a process of their own (this test
    /// binary again, running [`the_clients_in_an_environment_with_a_proxy`]),
    /// with every proxy variable naming a listener here: the server they ask is
    /// asked, by each client and by the egress client (through the proxy of its
    /// own), and the listener is never reached.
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
        let mut half = std::process::Command::new(std::env::current_exe().unwrap());
        half.args(["--exact", "http::tests::the_clients_in_an_environment_with_a_proxy", "--test-threads=1", "--nocapture"])
            .env(TARGET_VARIABLE, format!("http://127.0.0.1:{target}/"))
            .env_remove("NO_PROXY")
            .env_remove("no_proxy");
        for name in PROXY_VARIABLES {
            half.env(name, format!("http://127.0.0.1:{proxy}"));
        }
        let ran = half.output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
        assert!(ran.status.success() && said.contains("1 passed"), "the other half failed:\n{said}");
        assert_eq!(proxy_hits.load(Ordering::SeqCst), 0, "a client went to the environment's proxy:\n{said}");
        assert_eq!(target_hits.load(Ordering::SeqCst), 4, "every client reached the server it asked:\n{said}");
    }

    /// The other half of [`the_clients_read_no_proxy_from_the_environment`]: with
    /// [`TARGET_VARIABLE`] set (only there), every client asks it once. Run on its
    /// own, it does nothing.
    #[tokio::test]
    async fn the_clients_in_an_environment_with_a_proxy() {
        let Ok(target) = std::env::var(TARGET_VARIABLE) else { return };
        let port: u16 = target.trim_end_matches('/').rsplit(':').next().unwrap().parse().unwrap();
        let clients = Clients::new().unwrap();
        for client in [&clients.ai, &clients.support, &clients.external] {
            let response = client.get(&target).send().await.expect("the server it asks, not the environment's proxy");
            assert_eq!(response.status(), reqwest::StatusCode::OK);
        }
        // The egress client goes through its own proxy, which its policy lets reach the server.
        let egress = clients.egress_with(crate::egress_proxy::EgressPolicy::custom(vec![port], |ip| ip.is_loopback())).await.unwrap();
        assert_eq!(egress.client().get(&target).send().await.unwrap().status(), reqwest::StatusCode::OK);
    }

    /// The egress client reaches what its policy lets through and nothing else:
    /// the public policy refuses the loopback before anything is sent there.
    #[tokio::test]
    async fn the_egress_client_goes_through_its_proxy() {
        let (port, hits, _) = server("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string()).await;
        let clients = Clients::new().unwrap();
        let open = clients.egress_with(crate::egress_proxy::EgressPolicy::custom(vec![port], |ip| ip.is_loopback())).await.unwrap();
        let response = open.client().get(format!("http://127.0.0.1:{port}/")).send().await.unwrap();
        assert_eq!(read_text_capped(response, 16).await.unwrap(), "ok");
        let public = clients.egress().await.unwrap();
        let refused = public.client().get(format!("http://127.0.0.1:{port}/")).send().await.unwrap();
        assert_eq!(refused.status(), reqwest::StatusCode::FORBIDDEN);
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1, "the refused request reached nothing");
    }
}
