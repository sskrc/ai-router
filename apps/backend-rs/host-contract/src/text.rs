//! Small text shapes the harness and the backend agree on: whitespace
//! collapsed, a text cut to a number of characters. The backend's `common::text`
//! says them again from here, so there is one of each.

pub fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn trim_text(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let text = text.trim();
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect()
    }
}

/// The extension of a file name in lower case, `""` when it has none.
pub fn file_ext_lower(name: &str) -> String {
    std::path::Path::new(name).extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase()
}
