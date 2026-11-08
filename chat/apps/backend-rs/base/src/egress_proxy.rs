//! A forward proxy that lets a child process reach the public web and
//! nothing else (security-review-2026-10-06.md SR-23).
//!
//! yt-dlp is handed a URL the model picked. Checking that URL before the
//! start is not enough: yt-dlp follows redirects (to any host and port) and
//! resolves the name again itself, so a public page that answers 302 to
//! `http://127.0.0.1:6333/`, or a name that resolves differently the second
//! time, reached the services on the loopback. Every connection yt-dlp makes
//! goes through here instead (`--proxy`), and each one is checked when it
//! is opened: the port must be one the policy names, the name is resolved
//! here, and the connection goes to the address that was checked.
//!
//! One proxy per child, on an ephemeral loopback port, and it is gone when
//! the handle is dropped. It speaks `CONNECT` (https, and ffmpeg's tunnel)
//! and absolute-form plain HTTP requests, which is what an HTTP client sends
//! to a proxy. A plain HTTP request is sent upstream with `Connection: close`,
//! so a client that reuses the connection for another host does not have its
//! second request delivered to the first one.
//!
//! The proxy has no credential. Another local user who finds the port while
//! a download runs can use it, but only to reach what the policy allows,
//! which is the public web they reach anyway.
//!
//! The chat's model reaches the web through it twice: yt-dlp
//! (`turns::ytdlp` of the server) and the harness's own requests (`http_request`,
//! the thumbnails of a search, by [`crate::http::EgressClient`]). This is a copy of
//! `core/src/egress_proxy.rs` of AI-Router's `ai-router-core`, kept the same with
//! its tests (repo-split-2026-11-02.md, "ずれの恐れがある写し"; `guards.rs` holds
//! the tests to their fingerprints): a hole closed in one is a hole in the other.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

/// The request head a client may send before it is refused.
const MAX_HEAD_BYTES: usize = 16 * 1024;
const HEAD_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Whether `ip` is an address on the public internet. Loopback, private,
/// link-local, CGNAT, multicast, documentation and the other special-purpose
/// ranges are not; neither is an IPv6 address that carries one of those
/// IPv4 addresses (`::ffff:127.0.0.1`).
pub fn is_public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _d] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || a == 0
                || a >= 224
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 192 && b == 0 && c == 0)
                || (a == 192 && b == 0 && c == 2)
                || (a == 198 && matches!(b, 18 | 19))
                || (a == 198 && b == 51 && c == 100)
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return is_public_address(IpAddr::V4(v4));
            }
            let segments = ip.segments();
            !(ip.is_loopback()
                || ip.is_multicast()
                || ip.is_unspecified()
                // IPv4-compatible (::a.b.c.d, deprecated) and the NAT64
                // prefix 64:ff9b::/96 both carry an IPv4 address.
                || segments[..6].iter().all(|segment| *segment == 0)
                || (segments[0] == 0x0064 && segments[1] == 0xff9b && segments[2..6].iter().all(|s| *s == 0))
                // The other prefixes that carry an IPv4 address through a translation: the
                // local-use NAT64 prefix 64:ff9b:1::/48, 6to4 (2002::/16) and Teredo
                // (2001::/32). A host with a route for one of them reaches a private IPv4
                // address through it (ai-router-security-review-2026-11-01.md RS-19).
                || (segments[0] == 0x0064 && segments[1] == 0xff9b && segments[2] == 0x0001)
                || segments[0] == 0x2002
                || (segments[0] == 0x2001 && segments[1] == 0x0000)
                || (segments[0] & 0xfe00) == 0xfc00
                || (segments[0] & 0xffc0) == 0xfe80
                || (segments[0] & 0xffc0) == 0xfec0
                || (segments[0] == 0x2001 && segments[1] == 0x0db8))
        }
    }
}

/// Where the proxy may connect.
#[derive(Clone)]
pub struct EgressPolicy {
    ports: Arc<Vec<u16>>,
    address_allowed: fn(IpAddr) -> bool,
}

impl EgressPolicy {
    /// Public addresses on the web's ports (80, 443).
    pub fn public_web() -> Self {
        Self {
            ports: Arc::new(vec![80, 443]),
            address_allowed: is_public_address,
        }
    }

    /// For tests that need the loopback (the public policy refuses it).
    #[cfg(any(test, feature = "test-support"))]
    pub fn custom(ports: Vec<u16>, address_allowed: fn(IpAddr) -> bool) -> Self {
        Self {
            ports: Arc::new(ports),
            address_allowed,
        }
    }

    /// The checked address to connect to for `host:port`, or why not.
    async fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        if !self.ports.contains(&port) {
            return Err(format!("port {port} is not allowed"));
        }
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if host.is_empty() {
            return Err("no host".to_string());
        }
        let addresses: Vec<SocketAddr> = match host.parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, port)],
            Err(_) => tokio::time::timeout(CONNECT_TIMEOUT, tokio::net::lookup_host((host, port)))
                .await
                .map_err(|_| format!("resolving {host} timed out"))?
                .map_err(|_| format!("cannot resolve {host}"))?
                .collect(),
        };
        if addresses.is_empty() {
            return Err(format!("cannot resolve {host}"));
        }
        // Every address, not only the first: a name that resolves to a
        // public and a private address is refused as a whole.
        if let Some(blocked) = addresses
            .iter()
            .find(|address| !(self.address_allowed)(address.ip()))
        {
            return Err(format!("{host} resolves to {} which is not allowed", blocked.ip()));
        }
        Ok(addresses)
    }

    async fn open(&self, host: &str, port: u16) -> Result<TcpStream, String> {
        let addresses = self.resolve(host, port).await?;
        let mut last_error = String::new();
        for address in addresses {
            match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(address)).await {
                Ok(Ok(stream)) => return Ok(stream),
                Ok(Err(error)) => last_error = error.to_string(),
                Err(_) => last_error = "connect timed out".to_string(),
            }
        }
        Err(format!("cannot connect to {host}:{port}: {last_error}"))
    }
}

/// A running proxy. Dropping it stops the listener and every connection
/// it carries.
pub struct EgressProxy {
    address: SocketAddr,
    stop: CancellationToken,
}

impl EgressProxy {
    pub async fn start(policy: EgressPolicy) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = listener.local_addr()?;
        let stop = CancellationToken::new();
        let accepting = stop.clone();
        tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    _ = accepting.cancelled() => return,
                    accepted = listener.accept() => accepted,
                };
                let Ok((client, _)) = accepted else {
                    continue;
                };
                let policy = policy.clone();
                let stop = accepting.clone();
                tokio::spawn(async move {
                    tokio::select! {
                        _ = stop.cancelled() => {}
                        _ = serve(client, policy) => {}
                    }
                });
            }
        });
        Ok(Self { address, stop })
    }

    /// What to hand the child (`--proxy`, `http_proxy`).
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }
}

impl Drop for EgressProxy {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// Reads up to the blank line that ends the request head. Returns the head
/// (without the blank line) and any bytes read past it.
async fn read_head(client: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let rest = buffer.split_off(end + 4);
            buffer.truncate(end);
            return String::from_utf8(buffer).ok().map(|head| (head, rest));
        }
        if buffer.len() > MAX_HEAD_BYTES {
            return None;
        }
        let read = client.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
}

async fn refuse(client: &mut TcpStream, status: &str, reason: &str) {
    let body = format!("{reason}\n");
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = client.write_all(response.as_bytes()).await;
    let _ = client.shutdown().await;
}

/// `host:port` of a CONNECT target (`[v6]:port` too). The port is required.
fn split_authority(authority: &str) -> Option<(&str, u16)> {
    let (host, port) = authority.rsplit_once(':')?;
    let port = port.parse::<u16>().ok()?;
    if host.starts_with('[') != host.ends_with(']') {
        return None;
    }
    Some((host, port))
}

async fn serve(mut client: TcpStream, policy: EgressPolicy) {
    let Ok(Some((head, rest))) = tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut client)).await
    else {
        refuse(&mut client, "400 Bad Request", "unreadable request").await;
        return;
    };
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        refuse(&mut client, "400 Bad Request", "malformed request line").await;
        return;
    };

    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = split_authority(target) else {
            refuse(&mut client, "400 Bad Request", "CONNECT needs host:port").await;
            return;
        };
        let mut upstream = match policy.open(host, port).await {
            Ok(upstream) => upstream,
            Err(reason) => {
                tracing::warn!(request = target, %reason, "egress proxy refused a connection");
                refuse(&mut client, "403 Forbidden", &reason).await;
                return;
            }
        };
        if client
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .is_err()
        {
            return;
        }
        if !rest.is_empty() && upstream.write_all(&rest).await.is_err() {
            return;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        return;
    }

    // Plain HTTP: the absolute form a client sends to a proxy. https here
    // (instead of CONNECT) is not something a client sends; refuse it.
    let Ok(url) = url::Url::parse(target) else {
        refuse(&mut client, "400 Bad Request", "absolute-form http:// target expected").await;
        return;
    };
    if url.scheme() != "http" || !url.username().is_empty() || url.password().is_some() {
        refuse(&mut client, "400 Bad Request", "absolute-form http:// target expected").await;
        return;
    }
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        refuse(&mut client, "400 Bad Request", "no host").await;
        return;
    };
    let mut upstream = match policy.open(host, port).await {
        Ok(upstream) => upstream,
        Err(reason) => {
            tracing::warn!(request = target, %reason, "egress proxy refused a request");
            refuse(&mut client, "403 Forbidden", &reason).await;
            return;
        }
    };
    let mut origin_form = url.path().to_string();
    if let Some(query) = url.query() {
        origin_form.push('?');
        origin_form.push_str(query);
    }
    let mut forwarded = format!("{method} {origin_form} {version}\r\n");
    for line in lines {
        let name = line.split(':').next().unwrap_or("").trim();
        if ["proxy-connection", "proxy-authorization", "connection", "keep-alive"]
            .iter()
            .any(|hop| name.eq_ignore_ascii_case(hop))
        {
            continue;
        }
        forwarded.push_str(line);
        forwarded.push_str("\r\n");
    }
    forwarded.push_str("Connection: close\r\n\r\n");
    if upstream.write_all(forwarded.as_bytes()).await.is_err() {
        return;
    }
    if !rest.is_empty() && upstream.write_all(&rest).await.is_err() {
        return;
    }
    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loopback_only(ip: IpAddr) -> bool {
        ip.is_loopback()
    }

    /// A server that answers every request with `response` and counts the
    /// connections it got.
    async fn server(response: &'static str) -> (u16, Arc<std::sync::atomic::AtomicUsize>, Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let heads = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (counted, seen) = (hits.clone(), heads.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let seen = seen.clone();
                tokio::spawn(async move {
                    if let Some((head, _)) = read_head(&mut stream).await {
                        seen.lock().unwrap().push(head);
                    }
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        (port, hits, heads)
    }

    async fn send(proxy: &EgressProxy, request: &str) -> String {
        let mut stream = TcpStream::connect(proxy.address).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        let _ = tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut response)).await;
        response
    }

    #[test]
    fn only_public_addresses_are_public() {
        for blocked in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1",
            "0.0.0.0", "224.0.0.1", "::1", "::", "fd00::1", "fe80::1", "::ffff:127.0.0.1",
            "::ffff:10.0.0.1", "::127.0.0.1", "64:ff9b::7f00:1", "2001:db8::1",
            // Translation prefixes that carry a private IPv4 address (RS-19).
            "2002:7f00:1::1", "2002:a00:1::1", "2002:c0a8:101::", "2001:0:4136:e378:8000:63bf:3fff:fdd2", "64:ff9b:1::a00:1", "64:ff9b:1:ffff::1",
        ] {
            assert!(!is_public_address(blocked.parse().unwrap()), "{blocked}");
        }
        for public in ["93.184.216.34", "1.1.1.1", "2606:4700:4700::1111", "::ffff:93.184.216.34", "2001:4860:4860::8888", "2a00:1450:4001::1"] {
            assert!(is_public_address(public.parse().unwrap()), "{public}");
        }
    }

    /// The production policy refuses the loopback, other ports and names
    /// that resolve to the loopback, before connecting anywhere.
    #[tokio::test]
    async fn the_public_policy_refuses_what_is_not_the_public_web() {
        let (port, hits, _) = server("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await;
        let proxy = EgressProxy::start(EgressPolicy::public_web()).await.unwrap();
        for request in [
            format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\nHost: x\r\n\r\n"),
            "CONNECT 127.0.0.1:443 HTTP/1.1\r\n\r\n".to_string(),
            "CONNECT localhost:443 HTTP/1.1\r\n\r\n".to_string(),
            "CONNECT [::1]:443 HTTP/1.1\r\n\r\n".to_string(),
            "CONNECT 10.0.0.1:443 HTTP/1.1\r\n\r\n".to_string(),
            // A public address, but not on the web's ports: refused before
            // any connection is tried.
            "CONNECT 93.184.216.34:6333 HTTP/1.1\r\n\r\n".to_string(),
            format!("GET http://127.0.0.1:{port}/collections HTTP/1.1\r\nHost: x\r\n\r\n"),
            "GET http://localhost/ HTTP/1.1\r\n\r\n".to_string(),
            "GET https://example.com/ HTTP/1.1\r\n\r\n".to_string(),
            "GET /relative HTTP/1.1\r\n\r\n".to_string(),
        ] {
            let response = send(&proxy, &request).await;
            assert!(
                response.starts_with("HTTP/1.1 403") || response.starts_with("HTTP/1.1 400"),
                "{request:?} -> {response:?}"
            );
        }
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// What the policy allows goes through: a tunnel, and a plain request
    /// rewritten to the origin form with `Connection: close`.
    #[tokio::test]
    async fn an_allowed_destination_is_carried() {
        let (port, hits, heads) =
            server("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello").await;
        let proxy = EgressProxy::start(EgressPolicy::custom(vec![port], loopback_only))
            .await
            .unwrap();
        let response = send(
            &proxy,
            &format!("GET http://127.0.0.1:{port}/a/b?c=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nProxy-Connection: keep-alive\r\n\r\n"),
        )
        .await;
        assert!(response.ends_with("hello"), "{response:?}");
        let head = heads.lock().unwrap()[0].clone();
        assert!(head.starts_with("GET /a/b?c=1 HTTP/1.1\r\n"), "{head:?}");
        assert!(head.contains("Connection: close"), "{head:?}");
        assert!(!head.to_ascii_lowercase().contains("proxy-connection"), "{head:?}");

        let mut tunnel = TcpStream::connect(proxy.address).await.unwrap();
        tunnel
            .write_all(format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut established = [0u8; 39];
        tunnel.read_exact(&mut established).await.unwrap();
        assert!(established.starts_with(b"HTTP/1.1 200"));
        tunnel.write_all(b"GET /t HTTP/1.1\r\n\r\n").await.unwrap();
        let mut response = String::new();
        tunnel.read_to_string(&mut response).await.unwrap();
        assert!(response.ends_with("hello"), "{response:?}");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    /// The case the proxy is for: an allowed page redirects to a service the
    /// policy does not allow. The client follows the redirect; the proxy
    /// refuses it, and the service never sees a request.
    #[tokio::test]
    async fn a_redirect_to_a_refused_destination_does_not_get_through() {
        let (inner_port, inner_hits, _) = server("HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecret").await;
        let redirect: &'static str = Box::leak(
            format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{inner_port}/collections\r\nContent-Length: 0\r\n\r\n")
                .into_boxed_str(),
        );
        let (outer_port, outer_hits, _) = server(redirect).await;
        let proxy = EgressProxy::start(EgressPolicy::custom(vec![outer_port], loopback_only))
            .await
            .unwrap();
        let client = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(proxy.url()).unwrap())
            .build()
            .unwrap();
        let response = client
            .get(format!("http://127.0.0.1:{outer_port}/watch"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
        assert_eq!(outer_hits.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(inner_hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn dropping_the_proxy_stops_it() {
        let proxy = EgressProxy::start(EgressPolicy::public_web()).await.unwrap();
        let address = proxy.address;
        drop(proxy);
        // The listener goes with the task; give it a moment.
        for _ in 0..50 {
            if TcpStream::connect(address).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the proxy still accepts connections");
    }
}
