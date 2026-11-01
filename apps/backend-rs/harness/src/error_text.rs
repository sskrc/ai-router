use super::*;

/// An error message with every URL in it replaced: a connection error names
/// the server's URL, credentials and query included.
pub fn without_urls(text: &str) -> String {
    static URL: OnceLock<regex::Regex> = OnceLock::new();
    URL.get_or_init(|| regex::Regex::new(r#"[A-Za-z][A-Za-z0-9+.\-]*://[^\s'"<>()\[\]]+"#).expect("url pattern"))
        .replace_all(text, "<url>")
        .into_owned()
}

/// An error as the user's screen, the stored trace and the model get it:
/// without the URLs a failed request names (an MCP server's secret path, the
/// AI node's and SearXNG's addresses), which only admins are shown
/// elsewhere (security-review-fixes-2026-10-07.md SC-50). What was removed goes to
/// the log.
pub fn shown_error(error: &str) -> String {
    let shown = without_urls(error);
    if shown != error {
        tracing::warn!(error, "AI chat: an error named a URL; shown without it");
    }
    shown
}

pub use rag_core::env::env_opt_out;
