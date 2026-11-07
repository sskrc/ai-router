//! The small helpers the loop and the tools share: the arguments of a call read as
//! numbers, texts and lists (the contract's), the URL rules of the tools that reach
//! the web, and the capped read of a file.

use ai_router_core::egress_proxy::is_public_address;

// The readers of a call's arguments and the card a tool makes are the contract's
// (an app writes its tools with them too); the paths stay.
pub use ai_host_contract::args::*;

// A file read to a cap is the foundation's (the backend's tools read one too); the
// path stays.
pub use ai_router_core::util::read_capped_path as read_capped;

/// A complete http(s) URL with a host and no credentials, and not one that
/// could be read as an option flag. `what` names the argument in the error.
pub fn parse_http_url(raw_url: &str, what: &str) -> Result<url::Url, String> {
    let not_a_url = format!("{what} は http/https の完全な URL にしてください");
    let value = raw_url.trim();
    if value.starts_with('-') {
        // Never let a value be interpreted as a yt-dlp option flag.
        return Err(not_a_url);
    }
    // A value without a scheme (`//host`, `host:port/x`) does not parse, and
    // `localhost:6333` parses with the scheme `localhost`: both are refused.
    let parsed = url::Url::parse(value).map_err(|_| not_a_url.clone())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
        return Err(not_a_url);
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(format!("{what} に認証情報を含めないでください"));
    }
    Ok(parsed)
}

/// `parsed` when it names the public web: the web's ports only, and no
/// address written as the host that is private, loopback or link-local. The
/// connections themselves go through `common::egress_proxy`, which holds
/// them to the same rule (the address resolved from a name, redirects).
/// `who` is the tool, for the error.
pub fn refuse_non_public_url(parsed: url::Url, who: &str) -> Result<url::Url, String> {
    if let Some(explicit_port) = parsed.port() {
        if !matches!(explicit_port, 80 | 443) {
            return Err(format!("{who} の URL には標準ポート(80/443)以外を指定できません"));
        }
    }
    let literal = match parsed.host() {
        Some(url::Host::Ipv4(ip)) => Some(std::net::IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => Some(std::net::IpAddr::V6(ip)),
        _ => None,
    };
    if literal.is_some_and(|ip| !is_public_address(ip)) {
        return Err(format!("private/loopback/link-local URL は {who} で利用できません"));
    }
    Ok(parsed)
}
