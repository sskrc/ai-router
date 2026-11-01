//! The small helpers the loop and the tools share: the arguments of a call read as
//! numbers, texts and lists, the card a tool makes of a call that asks first, the
//! URL rules of the tools that reach the web, and the capped read of a file.

use super::*;
use rag_core::egress_proxy::is_public_address;

/// A whole file that is at most `cap` bytes, or `Err` naming its size. The
/// length is checked on the open handle before any allocation, and the read
/// itself stops at `cap + 1`, so a file that is larger than it says -- or
/// still growing -- cannot make the backend allocate more than the cap.
/// (Reading first and comparing afterwards is how a single video handed to
/// `run_code` could take the whole process down.)
pub async fn read_capped(path: &FsPath, cap: u64) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).await.map_err(|e| e.to_string())?;
    let len = file.metadata().await.map_err(|e| e.to_string())?.len();
    let too_large = |size: u64| format!("ファイルが大きすぎます ({size} bytes、上限 {cap} bytes)");
    if len > cap {
        return Err(too_large(len));
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > cap {
        return Err(too_large(bytes.len() as u64));
    }
    Ok(bytes)
}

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

pub fn pending_operation(
    kind: &str,
    args: Value,
    target_path: String,
    target_name: String,
    summary: String,
    warning: &str,
) -> Value {
    json!({
        "operation_id": Uuid::new_v4().simple().to_string(),
        "kind": kind,
        "arguments": args,
        "target": {
            "path": target_path,
            "name": target_name,
        },
        "expected_sha256": "",
        "preview": {
            "summary": summary,
            "warning": warning,
        },
        "created_at": chrono::Utc::now().timestamp(),
    })
}

pub fn set_pending_expected_sha256(pending: &mut Value, expected_sha256: String) {
    if let Some(obj) = pending.as_object_mut() {
        obj.insert(
            "expected_sha256".to_string(),
            Value::String(expected_sha256),
        );
    }
}

pub fn set_pending_expected_absent(pending: &mut Value, expected_absent: bool) {
    if let Some(obj) = pending.as_object_mut() {
        obj.insert("expected_absent".to_string(), Value::Bool(expected_absent));
    }
}

pub fn set_pending_create_plan(pending: &mut Value, create_plan: Value) {
    if let Some(obj) = pending.as_object_mut() {
        obj.insert("create_plan".to_string(), create_plan);
    }
}

pub fn parse_string_list(value: Option<&Value>) -> Vec<String> {
    let mut out = Vec::new();
    match value {
        Some(Value::String(s)) => {
            let s = normalize_whitespace(s);
            if !s.is_empty() {
                out.push(s);
            }
        }
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(s) = item.as_str() {
                    let s = normalize_whitespace(s);
                    if !s.is_empty() {
                        out.push(s);
                    }
                }
            }
        }
        _ => {}
    }
    out
}

pub fn parse_source_values(value: Option<&Value>) -> Vec<String> {
    fn collect(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(s) => {
                let s = normalize_whitespace(s);
                if !s.is_empty() {
                    out.push(s);
                }
            }
            Value::Array(items) => {
                for item in items {
                    collect(item, out);
                }
            }
            Value::Object(map) => {
                for key in ["path", "target", "source"] {
                    if let Some(item) = map.get(key) {
                        collect(item, out);
                        return;
                    }
                }
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    if let Some(value) = value {
        collect(value, &mut out);
    }
    out
}

pub fn as_bool(value: Option<&Value>) -> Option<bool> {
    value.and_then(|v| match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => {
            let text = s.trim().to_ascii_lowercase();
            match text.as_str() {
                "1" | "true" | "yes" | "y" | "on" | "はい" | "実行" => Some(true),
                "0" | "false" | "no" | "n" | "off" | "いいえ" => Some(false),
                _ => None,
            }
        }
        _ => None,
    })
}

pub fn as_usize(value: Option<&Value>, default: usize) -> usize {
    value
        .and_then(|v| match v {
            Value::Number(n) => n.as_u64().and_then(|v| usize::try_from(v).ok()),
            Value::String(s) => s.trim().parse::<usize>().ok(),
            _ => None,
        })
        .unwrap_or(default)
}

pub fn as_i64(value: Option<&Value>, default: i64) -> i64 {
    value.and_then(Value::as_i64).unwrap_or(default)
}

pub fn query_text_from_value(args: &Value) -> String {
    args.get("query")
        .and_then(Value::as_str)
        .or_else(|| args.get("q").and_then(Value::as_str))
        .unwrap_or("")
        .to_string()
}

pub fn field_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub fn field_str_any<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| field_str(value, key))
}

/// A file's new content, exactly as the model gave it (the first of the
/// usual names that is a string). `field_str` trims, which took away a first
/// line's indent, leading blank lines and the final newline (PA-119).
pub fn file_content_arg(args: &Value) -> &str {
    ["content", "new_content", "text"]
        .iter()
        .find_map(|key| args.get(*key).and_then(Value::as_str))
        .unwrap_or("")
}

pub fn parse_match_mode(value: Option<&Value>) -> bool {
    matches!(
        value
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "all" | "and"
    )
}
