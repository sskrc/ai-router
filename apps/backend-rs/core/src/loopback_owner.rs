//! Who owns the socket that listens on a loopback port.
//!
//! The index worker sends the full internal token (a key that lets its bearer
//! be any user) to the backend on 127.0.0.1. The port is above 1024, and it
//! is free for the seconds between the backend going down and coming back
//! (`RestartSec`): any uid of the machine can bind it then, and the worker's
//! next request would hand that process the token and the body
//! (security-review-2026-10-12.md SE-80). TCP has no peer credentials, so the
//! worker asks the kernel's socket table (`/proc/net/tcp`, which lists the
//! owner of every socket) before it sends, as `ss -ltn` would: the backend is
//! root's, and a listener of any other uid is not it.
//!
//! A URL that is not on the loopback is not checked: that is another machine,
//! with no table to read here.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The uid the backend runs as (rag-backend.service has no `User=`).
pub const BACKEND_UID: u32 = 0;

/// `Ok` when `url` is not on the loopback, or when every socket of this
/// machine that listens where the URL points belongs to `owner`. An error
/// when none listens (nothing to send to), when one belongs to another uid,
/// or when the table cannot be read (not told apart from an impostor: the
/// token stays home).
pub fn require_listener_owner(url: &str, owner: u32) -> Result<(), String> {
    let Some((targets, port)) = loopback_target(url) else {
        return Ok(());
    };
    let read = |name: &str| std::fs::read_to_string(name).map_err(|error| format!("cannot read {name}: {error}"));
    let v4 = read("/proc/net/tcp")?;
    // A host without IPv6 has no tcp6 table: no listener of that family.
    let v6 = std::fs::read_to_string("/proc/net/tcp6").unwrap_or_default();
    let owners = listener_owners(&[(&v4, false), (&v6, true)], port, &targets);
    check_owners(&owners, owner, port)
}

fn check_owners(owners: &[u32], owner: u32, port: u16) -> Result<(), String> {
    if owners.is_empty() {
        return Err(format!("nothing listens on the loopback port {port}"));
    }
    if let Some(other) = owners.iter().find(|uid| **uid != owner) {
        return Err(format!("the loopback port {port} is held by uid {other}, not {owner}"));
    }
    Ok(())
}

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

/// The owners of the LISTEN sockets in `tables` (the text of
/// `/proc/net/tcp` and `tcp6`, flagged by family) that a connection to one of
/// `targets` on `port` can reach: bound to that address, or to the wildcard.
fn listener_owners(tables: &[(&str, bool)], port: u16, targets: &[IpAddr]) -> Vec<u32> {
    const LISTEN: &str = "0A";
    let mut owners = Vec::new();
    for (table, v6) in tables {
        for line in table.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 8 || fields[3] != LISTEN {
                continue;
            }
            let Some((address, listening)) = fields[1].split_once(':') else {
                continue;
            };
            if u16::from_str_radix(listening, 16) != Ok(port) {
                continue;
            }
            let Some(bound) = parse_address(address, *v6) else {
                continue;
            };
            if targets.iter().any(|target| reaches(bound, *target)) {
                if let Ok(uid) = fields[7].parse::<u32>() {
                    owners.push(uid);
                }
            }
        }
    }
    owners
}

/// An address as the kernel prints it: each 32-bit word in the host's byte
/// order (little-endian on every machine this runs on).
fn parse_address(text: &str, v6: bool) -> Option<IpAddr> {
    let word = |chunk: &str| u32::from_str_radix(chunk, 16).ok().map(u32::to_le_bytes);
    if !v6 {
        return (text.len() == 8).then(|| word(text)).flatten().map(|bytes| IpAddr::V4(Ipv4Addr::from(bytes)));
    }
    if text.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (index, chunk) in (0..4).map(|i| &text[i * 8..i * 8 + 8]).enumerate() {
        bytes[index * 4..index * 4 + 4].copy_from_slice(&word(chunk)?);
    }
    Some(IpAddr::V6(Ipv6Addr::from(bytes)))
}

/// Whether a socket bound to `bound` takes a connection to `target`: the same
/// address, the wildcard of either family (an IPv6 wildcard takes IPv4 where
/// the host is dual-stack, and that is not told apart here), or an IPv4
/// address written the IPv6 way.
fn reaches(bound: IpAddr, target: IpAddr) -> bool {
    if bound.is_unspecified() {
        return true;
    }
    let plain = |ip: IpAddr| match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        ip => ip,
    };
    plain(bound) == plain(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";
    const HEADER6: &str = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";

    fn v4(rows: &[(&str, &str, u32)]) -> String {
        let mut table = HEADER.to_string();
        for (index, (local, state, uid)) in rows.iter().enumerate() {
            table += &format!(
                "   {index}: {local} 00000000:0000 {state} 00000000:00000000 00:00000000 00000000  {uid}        0 {} 1 0000000000000000 100 0 0 10 0\n",
                1000 + index
            );
        }
        table
    }

    fn v6(rows: &[(&str, &str, u32)]) -> String {
        let mut table = HEADER6.to_string();
        for (index, (local, state, uid)) in rows.iter().enumerate() {
            table += &format!(
                "   {index}: {local} 00000000000000000000000000000000:0000 {state} 00000000:00000000 00:00000000 00000000  {uid}        0 {} 1 0000000000000000 100 0 0 10 0\n",
                2000 + index
            );
        }
        table
    }

    /// 127.0.0.1:3000 and the wildcard, as /proc/net/tcp prints them.
    const LOOPBACK_3000: &str = "0100007F:0BB8";
    const WILDCARD_3000: &str = "00000000:0BB8";
    const V6_WILDCARD_3000: &str = "00000000000000000000000000000000:0BB8";
    const V6_LOOPBACK_3000: &str = "00000000000000000000000001000000:0BB8";

    fn owners(v4_table: &str, v6_table: &str, url: &str) -> Vec<u32> {
        let (targets, port) = loopback_target(url).unwrap();
        listener_owners(&[(v4_table, false), (v6_table, true)], port, &targets)
    }

    /// SE-80: the owner of the listener is read off the table, and only a
    /// listener of the backend's uid passes.
    #[test]
    fn a_listener_of_another_uid_is_not_the_backend() {
        let root = v4(&[(LOOPBACK_3000, "0A", 0), ("0100007F:1F90", "0A", 993)]);
        assert_eq!(owners(&root, "", "http://127.0.0.1:3000/api/v1/worker"), vec![0]);
        assert_eq!(check_owners(&[0], BACKEND_UID, 3000), Ok(()));

        let squatted = v4(&[(LOOPBACK_3000, "0A", 993)]);
        let found = owners(&squatted, "", "http://127.0.0.1:3000");
        assert_eq!(found, vec![993]);
        assert!(check_owners(&found, BACKEND_UID, 3000).unwrap_err().contains("uid 993"));
        // Nothing there: nothing to send to, and said so.
        assert!(check_owners(&[], BACKEND_UID, 3000).unwrap_err().contains("nothing listens"));
        // One honest listener does not cover another that is not.
        assert!(check_owners(&[0, 993], BACKEND_UID, 3000).is_err());
    }

    #[test]
    fn what_a_connection_can_reach_is_what_is_checked() {
        // The wildcard takes a connection to 127.0.0.1 as well.
        let table = v4(&[(WILDCARD_3000, "0A", 993)]);
        assert_eq!(owners(&table, "", "http://127.0.0.1:3000"), vec![993]);
        // An established connection or another port is not a listener.
        let table = v4(&[(LOOPBACK_3000, "01", 993), ("0100007F:0BB9", "0A", 993), ("0200000A:0BB8", "0A", 993)]);
        assert!(owners(&table, "", "http://127.0.0.1:3000").is_empty());
        // 127.0.0.2 is another address of the loopback.
        let table = v4(&[("0200007F:0BB8", "0A", 993)]);
        assert!(owners(&table, "", "http://127.0.0.1:3000").is_empty());
        // IPv6: ::1, the wildcard, and an IPv4 address written the IPv6 way.
        let table = v6(&[(V6_LOOPBACK_3000, "0A", 993)]);
        assert_eq!(owners("", &table, "http://[::1]:3000"), vec![993]);
        assert!(owners("", &table, "http://127.0.0.1:3000").is_empty());
        let table = v6(&[(V6_WILDCARD_3000, "0A", 993)]);
        assert_eq!(owners("", &table, "http://127.0.0.1:3000"), vec![993]);
        let table = v6(&[("0000000000000000FFFF00000100007F:0BB8", "0A", 993)]);
        assert_eq!(owners("", &table, "http://127.0.0.1:3000"), vec![993]);
        // localhost is both families: an impostor on either is found.
        let (v4_table, v6_table) = (v4(&[(LOOPBACK_3000, "0A", 0)]), v6(&[(V6_LOOPBACK_3000, "0A", 993)]));
        assert_eq!(owners(&v4_table, &v6_table, "http://localhost:3000/"), vec![0, 993]);
    }

    #[test]
    fn only_a_loopback_url_is_checked() {
        for url in ["http://10.0.0.5:3000", "http://backend.internal:3000", "http://203.0.113.9", "not a url"] {
            assert!(loopback_target(url).is_none(), "{url}");
            assert_eq!(require_listener_owner(url, BACKEND_UID), Ok(()), "{url}");
        }
        for url in ["http://127.0.0.1:3000", "http://127.5.5.5:3000/x", "http://[::1]:3000", "http://LocalHost:3000"] {
            assert!(loopback_target(url).is_some(), "{url}");
        }
        // The port defaults by scheme.
        assert_eq!(loopback_target("http://127.0.0.1").unwrap().1, 80);
    }

    /// The real table: a socket this process listens on is listed with this
    /// process's uid, so the check reads what the kernel says.
    #[test]
    fn the_kernels_table_names_the_owner_of_a_listener_here() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let me = users::get_effective_uid();
        assert_eq!(require_listener_owner(&url, me), Ok(()));
        let error = require_listener_owner(&url, me + 1).unwrap_err();
        assert!(error.contains(&format!("uid {me}")), "{error}");
        // (Not asked after the socket is closed: another test's listener may
        // take the same port at once, and is this uid's too.)
        drop(listener);
    }
}
