//! The small readers an app's tool is written with: the arguments of a call
//! read as numbers, texts and lists, and the card (the operation a call that asks
//! first becomes) a tool makes of a call. Nothing here reads a setting or a
//! model; the harness's own tools and the backend's files' tools share them.

use crate::text::normalize_whitespace;
use serde_json::{json, Value};
use uuid::Uuid;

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
