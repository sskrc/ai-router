use super::*;
use rag_core::env::{env_optional_string, env_u64, env_usize};

pub const TRACE_TEXT_KEYS: &[&str] = &["content", "text", "prompt", "response", "thinking"];

/// `fields` is a closure so the payload — which includes full message
/// histories with base64 attachments — is only built when tracing is on
/// (it is off by default; efficiency-fixes-2026-09-19.md 段 5).
pub async fn log_chat_trace(trace: &TraceLog, event: &str, fields: impl FnOnce() -> Value) {
    if !trace_enabled() {
        return;
    }
    let fields = fields();

    let include_text = trace_include_text();
    let preview_chars = trace_preview_chars();
    let mut payload = Map::new();
    payload.insert("event".to_string(), Value::String(event.to_string()));
    payload.insert(
        "ts".to_string(),
        Value::String(
            chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.3fZ")
                .to_string(),
        ),
    );

    match fields {
        Value::Object(map) => {
            for (key, value) in map {
                payload.insert(
                    key.clone(),
                    sanitize_trace_value(value, &key, 0, include_text, preview_chars),
                );
            }
        }
        other => {
            payload.insert(
                "data".to_string(),
                sanitize_trace_value(other, "data", 0, include_text, preview_chars),
            );
        }
    }

    let Ok(mut line) = serde_json::to_string(&Value::Object(payload)) else {
        return;
    };
    line.push('\n');

    append_trace_line(trace, &line).await;
}

/// The open trace file, so a trace event costs one `write` instead of
/// open + write + close, and so the size is known without a `stat` per line.
pub struct TraceSink {
    pub path: std::path::PathBuf,
    pub file: fs::File,
    pub written: u64,
}

/// The trace file the chat has open, if any. In the chat's state.
#[derive(Default)]
pub struct TraceLog(tokio::sync::Mutex<Option<TraceSink>>);

/// Appends one line, rotating at [`trace_max_bytes`].
///
/// Rotation keeps a single previous generation (`<path>.1`), so the trace
/// occupies at most twice the limit however long the process runs. The audit
/// found an 870 KB `ai_chat_trace.log` left in the working tree by a default
/// that was on, relative, and unbounded.
pub async fn append_trace_line(trace: &TraceLog, line: &str) {
    let path = trace_log_path();
    let max_bytes = trace_max_bytes();
    let mut guard = trace.0.lock().await;

    // Reopen when the sink is cold or the configured path changed under us.
    if guard.as_ref().is_none_or(|sink| sink.path != path) {
        *guard = open_trace_sink(path.clone()).await;
    }
    let Some(sink) = guard.as_mut() else {
        return;
    };

    if max_bytes > 0 && sink.written + line.len() as u64 > max_bytes && sink.written > 0 {
        // Drop the handle before renaming so the next write lands in the new
        // file rather than the rotated-away inode.
        *guard = None;
        let rotated = rotated_trace_path(&path);
        let _ = fs::rename(&path, &rotated).await;
        *guard = open_trace_sink(path).await;
    }
    let Some(sink) = guard.as_mut() else {
        return;
    };

    if sink.file.write_all(line.as_bytes()).await.is_ok() {
        sink.written += line.len() as u64;
    } else {
        // A failed write leaves the handle in an unknown state (the mount went
        // away, the disk filled): drop it so the next event reopens.
        *guard = None;
    }
}

pub async fn open_trace_sink(path: std::path::PathBuf) -> Option<TraceSink> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent).await;
        }
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .await
        .ok()?;
    let written = file.metadata().await.map(|meta| meta.len()).unwrap_or(0);
    Some(TraceSink {
        path,
        file,
        written,
    })
}

pub fn rotated_trace_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".1");
    path.with_file_name(name)
}

pub fn sanitize_trace_value(
    value: Value,
    key: &str,
    depth: usize,
    include_text: bool,
    preview_chars: usize,
) -> Value {
    if depth > 6 {
        return Value::String("[TRUNCATED]".to_string());
    }

    match value {
        Value::String(text) => sanitize_trace_string(text, key, include_text, preview_chars),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .take(40)
                .map(|item| sanitize_trace_value(item, key, depth + 1, include_text, preview_chars))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(child_key, child_value)| {
                    let sanitized = sanitize_trace_value(
                        child_value,
                        &child_key,
                        depth + 1,
                        include_text,
                        preview_chars,
                    );
                    (child_key, sanitized)
                })
                .collect(),
        ),
        other => other,
    }
}

pub fn sanitize_trace_string(
    text: String,
    key: &str,
    include_text: bool,
    preview_chars: usize,
) -> Value {
    let key_l = key.to_ascii_lowercase();
    if key_l == "raw" || is_secret_key(&key_l) {
        return Value::String("[REDACTED]".to_string());
    }
    // A call's arguments as the text of a JSON object: the keys inside
    // (an `http_request`'s `Authorization` header) are held to the same rule.
    if key_l == "arguments" && text.starts_with('{') {
        if let Ok(inner) = serde_json::from_str::<Value>(&text) {
            let inner = sanitize_trace_value(inner, key, 1, include_text, preview_chars);
            return Value::String(truncate_trace_text(&inner.to_string(), preview_chars));
        }
    }

    let is_text_field = TRACE_TEXT_KEYS.contains(&key_l.as_str());
    if include_text {
        return Value::String(truncate_trace_text(&text, preview_chars));
    }
    if is_text_field {
        return json!({
            "len": text.chars().count(),
            "preview": truncate_trace_text(&text, preview_chars),
        });
    }
    Value::String(truncate_trace_text(&text, preview_chars))
}

/// A key whose string value may be a credential: nothing of it goes to the
/// trace file (`session_id` and the like stay).
pub fn is_secret_key(key: &str) -> bool {
    ["authorization", "api-key", "api_key", "apikey", "token", "secret", "password", "cookie", "credential", "signature"]
        .iter()
        .any(|needle| key.contains(needle))
}

pub fn truncate_trace_text(text: &str, preview_chars: usize) -> String {
    if preview_chars == 0 {
        return String::new();
    }
    let mut out = text.chars().take(preview_chars).collect::<String>();
    if text.chars().count() > preview_chars {
        out.push_str("...");
    }
    out
}

pub fn trace_enabled() -> bool {
    // Off by default: this writes every chat event, and nothing prunes it but
    // the rotation below.
    rag_core::env::env_opt_in("AI_CHAT_TRACE_ENABLED")
}

/// Rotate once the file would pass this; `0` disables rotation.
pub fn trace_max_bytes() -> u64 {
    env_u64("AI_CHAT_TRACE_MAX_BYTES", 16 * 1024 * 1024)
}

pub fn trace_include_text() -> bool {
    rag_core::env::env_opt_in("AI_CHAT_TRACE_INCLUDE_TEXT")
}

pub fn trace_preview_chars() -> usize {
    env_usize("AI_CHAT_TRACE_PREVIEW_CHARS", 240)
}

pub fn trace_log_path() -> std::path::PathBuf {
    env_optional_string("AI_CHAT_TRACE_LOG_PATH")
        .map(std::path::PathBuf::from)
        // Absolute, so an unconfigured run cannot drop the file in whatever
        // directory the process happens to have been started from. The
        // deployed default points at the data directory (settings_table).
        .unwrap_or_else(|| std::env::temp_dir().join("rag_ai_chat_trace.log"))
}
