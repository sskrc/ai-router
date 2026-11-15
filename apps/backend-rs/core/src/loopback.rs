//! Whether a URL names this machine's loopback.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether `url` names this machine's loopback (`127.0.0.0/8`, `::1`,
/// `localhost`).
pub fn is_loopback_url(url: &str) -> bool {
    loopback_target(url).is_some()
}

/// The loopback addresses a URL names and its port; `None` for anything else.
fn loopback_target(url: &str) -> Option<(Vec<IpAddr>, u16)> {
    let url = url::Url::parse(url.trim()).ok()?;
    let port = url.port_or_known_default()?;
    let targets = match url.host()? {
        url::Host::Ipv4(ip) if ip.is_loopback() => vec![IpAddr::V4(ip)],
        url::Host::Ipv6(ip) if ip.is_loopback() => vec![IpAddr::V6(ip)],
        url::Host::Domain(name) if name.eq_ignore_ascii_case("localhost") => {
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)]
        }
        _ => return None,
    };
    Some((targets, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_loopback_url_is_one() {
        for url in ["http://10.0.0.5:3000", "http://backend.internal:3000", "http://203.0.113.9", "not a url"] {
            assert!(loopback_target(url).is_none(), "{url}");
            assert!(!is_loopback_url(url), "{url}");
        }
        for url in ["http://127.0.0.1:3000", "http://127.5.5.5:3000/x", "http://[::1]:3000", "http://LocalHost:3000"] {
            assert!(loopback_target(url).is_some(), "{url}");
        }
        // The port defaults by scheme.
        assert_eq!(loopback_target("http://127.0.0.1").unwrap().1, 80);
    }
}
