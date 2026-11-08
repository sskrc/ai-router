//! SearXNG's search API as the router asks it: one page of a search
//! ([`search_payload`]) and the tidying of the text of its answer.
//!
//! A copy of the chat harness's `searxng.rs` (`searxng_search_payload`,
//! `clean_text` and what it is made of, `engine_text`, `field_clean_any`). That
//! one stays with the chat, for a chat server without this router
//! (ai-router-web-search-2026-11-07.md section 3). Both read the same JSON of
//! SearXNG, so a change of its shape is a change of both: the copy is in the
//! list of copies that can drift apart (repo-split-2026-11-02.md), and
//! `a_searxng_answer_is_read_and_tidied` is the test to keep on both sides.
//!
//! Where this one differs, on purpose: the words are sent as the caller wrote
//! them (the harness takes the markup out of them as it does of a result's
//! text), and a failure is a kind ([`Failure`]), never a sentence with
//! SearXNG's answer in it, which can say the words back. SearXNG's answers and
//! infoboxes are read as the version the installer pins writes them (an answer
//! is an object with `answer`, an infobox's title is `infobox`), a control
//! character of the text is a space, and the limits are the same: the chat
//! harness reads them the same way since chat-product-split-c7-2026-11-08.md
//! (it first read an answer as a string and an infobox's title from `label` or
//! `title`; ai-router-web-search-w9-2026-11-08.md has what was found).

use ai_router_client::search::{SearchInfobox, SearchInstantAnswer, SearchResult};
use serde_json::{Map, Value};
use std::time::Duration;

/// The most of SearXNG's answer that is read: a page of results is some tens
/// of kilobytes, and a service that does not end its body cannot fill the
/// router's memory.
pub const RESPONSE_MAX_BYTES: usize = 4 * 1024 * 1024;
/// The longest title and lines of a result, as the harness has them.
const TITLE_CHARS: usize = 160;
const SNIPPET_CHARS: usize = 360;
/// The longest address a result may give: a longer one is dropped, not cut.
const URL_MAX_CHARS: usize = 2048;
/// How many of SearXNG's answers, infoboxes and suggestions are answered, and
/// how long each may be, as the harness has them.
pub const ANSWERS_MAX: usize = 3;
const ANSWER_CHARS: usize = 240;
pub const INFOBOXES_MAX: usize = 3;
const INFOBOX_TITLE_CHARS: usize = 120;
const INFOBOX_CONTENT_CHARS: usize = 220;
pub const SUGGESTIONS_MAX: usize = 5;
const SUGGESTION_CHARS: usize = 160;

/// One page of a search, as SearXNG is asked it.
pub struct Page<'a> {
    pub query: &'a str,
    /// Comma-separated; empty for SearXNG's own.
    pub categories: &'a str,
    pub language: &'a str,
    pub time_range: &'a str,
    pub page: u32,
}

/// Why SearXNG gave no page: said in the log by kind, never with the words or
/// the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The connection failed or the time ran out.
    NotReached { timeout: bool },
    /// It answered an error status.
    Status(u16),
    /// The answer was not JSON, was too large, or was not an object.
    Unreadable,
}

impl Failure {
    pub fn log(self, page: u32) {
        match self {
            Failure::NotReached { timeout } => tracing::warn!(page, timeout, "SearXNG did not answer a search"),
            // SearXNG answers 403 to `format=json` when its settings do not allow the format.
            Failure::Status(403) => tracing::warn!(page, status = 403, "SearXNG refused a search: is json in search.formats of its settings.yml?"),
            Failure::Status(status) => tracing::warn!(page, status, "SearXNG answered a search with an error"),
            Failure::Unreadable => tracing::warn!(page, "SearXNG's answer to a search could not be read"),
        }
    }
}

/// The page of a search SearXNG answers, as JSON. Its errors carry nothing of
/// the request: reqwest's own name the URL, which holds the words.
pub async fn search_payload(client: &reqwest::Client, base_url: &str, user_agent: &str, page: &Page<'_>, timeout: Duration) -> Result<Value, Failure> {
    let search_url = format!("{}/search", base_url.trim_end_matches('/'));
    let mut params = vec![("q", page.query.to_string()), ("format", "json".to_string()), ("pageno", page.page.to_string())];
    if !page.categories.is_empty() {
        params.push(("categories", page.categories.to_string()));
    }
    if !page.language.is_empty() {
        params.push(("language", page.language.to_string()));
    }
    if !page.time_range.is_empty() {
        params.push(("time_range", page.time_range.to_string()));
    }
    let response = client
        .get(&search_url)
        .header(reqwest::header::USER_AGENT, user_agent)
        .header(reqwest::header::ACCEPT, "application/json")
        .query(&params)
        .timeout(timeout)
        .send()
        .await
        .map_err(|error| Failure::NotReached { timeout: error.is_timeout() })?;
    let status = response.status();
    if !status.is_success() {
        return Err(Failure::Status(status.as_u16()));
    }
    let payload = ai_router_core::http::read_json_capped(response, RESPONSE_MAX_BYTES).await.map_err(|_| Failure::Unreadable)?;
    if !payload.is_object() {
        return Err(Failure::Unreadable);
    }
    Ok(payload)
}

/// One result of SearXNG's answer, as the router answers it; none without an
/// address it can give (an absolute http or https URL). The title falls back to
/// the address, the thumbnail to the picture (as the harness's do).
pub fn result_of(item: &Value) -> Option<SearchResult> {
    let obj = item.as_object()?;
    let url = address(obj.get("url"))?;
    let title = field_clean_any(obj, &["title"], TITLE_CHARS);
    let image_url = address(obj.get("img_src"));
    Some(SearchResult {
        title: if title.is_empty() { url.clone() } else { title },
        snippet: field_clean_any(obj, &["content", "snippet"], SNIPPET_CHARS),
        engine: engine_text(obj),
        published: Some(field_clean_any(obj, &["publishedDate", "published_date"], 40)).filter(|date| !date.is_empty()),
        thumbnail_url: ["thumbnail_src", "thumbnail"].into_iter().find_map(|key| address(obj.get(key))).or_else(|| image_url.clone()),
        image_url,
        url,
    })
}

/// One of SearXNG's answers to the words; none without a text. An answer is
/// an object whose text is `answer` (the ones of other shapes, a weather or
/// translations, have none and are not given) or, from an older SearXNG, the
/// text itself.
pub fn answer_of(item: &Value) -> Option<SearchInstantAnswer> {
    let (text, url) = match item {
        Value::String(text) => (clean_text(text, ANSWER_CHARS), None),
        Value::Object(obj) => (clean_text(obj.get("answer")?.as_str()?, ANSWER_CHARS), address(obj.get("url"))),
        _ => return None,
    };
    (!text.is_empty()).then_some(SearchInstantAnswer { text, url })
}

/// One of SearXNG's infoboxes; none with neither a title nor a text. Its
/// title is `infobox`, its page `id` (an address when the engine is Wikipedia
/// or Wikidata) or else the first address of `urls`.
pub fn infobox_of(item: &Value) -> Option<SearchInfobox> {
    let obj = item.as_object()?;
    let title = field_clean_any(obj, &["infobox"], INFOBOX_TITLE_CHARS);
    let content = field_clean_any(obj, &["content"], INFOBOX_CONTENT_CHARS);
    if title.is_empty() && content.is_empty() {
        return None;
    }
    let listed = || obj.get("urls")?.as_array()?.iter().find_map(|link| address(link.get("url")));
    Some(SearchInfobox { title, content, url: address(obj.get("id")).or_else(listed) })
}

/// One of SearXNG's suggestions (other words to search for); none when it is
/// not a text or is empty.
pub fn suggestion_of(item: &Value) -> Option<String> {
    Some(clean_text(item.as_str()?, SUGGESTION_CHARS)).filter(|text| !text.is_empty())
}

/// An address of a result: an absolute http or https URL as SearXNG gave it
/// (one without a scheme, `//host/...`, taken as https), no longer than
/// [`URL_MAX_CHARS`] and without spaces.
fn address(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim();
    let text = match text.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => text.to_string(),
    };
    if text.is_empty() || text.chars().count() > URL_MAX_CHARS || text.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return None;
    }
    let parsed = url::Url::parse(&text).ok()?;
    (matches!(parsed.scheme(), "http" | "https") && parsed.host().is_some()).then_some(text)
}

pub fn clean_text(value: &str, limit: usize) -> String {
    let text = html_unescape_basic(&strip_html_tags(value));
    // A stranger's text: no control character of it is passed on.
    let text: String = text.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
    let normalized = normalize_whitespace(&text);
    trim_text(&normalized, limit)
}

pub fn clean_text_value(value: &Value, limit: usize) -> String {
    match value {
        Value::String(text) => clean_text(text, limit),
        Value::Null => String::new(),
        other => clean_text(&other.to_string(), limit),
    }
}

pub fn strip_html_tags(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_tag = false;
    for ch in value.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

pub fn html_unescape_basic(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

/// The harness's `normalize_whitespace` and `trim_text` (host-contract's `text`).
fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn trim_text(text: &str, max_chars: usize) -> String {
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

pub fn engine_text(obj: &Map<String, Value>) -> String {
    if let Some(engines) = obj.get("engines").and_then(Value::as_array) {
        return engines.iter().map(|engine| clean_text_value(engine, 40)).filter(|engine| !engine.is_empty()).collect::<Vec<_>>().join(", ");
    }
    field_clean_any(obj, &["engine"], 40)
}

pub fn field_clean_any(obj: &Map<String, Value>, keys: &[&str], limit: usize) -> String {
    keys.iter()
        .find_map(|key| {
            let text = clean_text_value(obj.get(*key)?, limit);
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// SearXNG's answer, read as both copies read it (this test is the same in the
    /// harness's `searxng.rs`): the markup taken out of the text and its entities
    /// read, the spaces made single, the engines joined, the date as it came, each
    /// field cut to its length, a missing or null field empty.
    #[test]
    fn a_searxng_answer_is_read_and_tidied() {
        let answer = json!({"results": [
            {"title": "<b>Rust</b> &amp; Cargo", "url": "https://doc.example.com/a?b=1&c=2", "content": "line\n  two &lt;3 <em>kept</em>",
             "engines": ["google", "<i>bing</i>", ""], "engine": "google", "publishedDate": "2026-11-01T00:00:00", "score": 2.5},
            {"title": null, "url": "https://example.org/", "snippet": "from the snippet", "engine": "wikipedia", "published_date": null},
            {"title": "x".repeat(200), "url": "https://example.net/", "content": "&quot;q&quot; &#39;s&#39; &apos;a&apos;&nbsp;b"}
        ]});
        let results: Vec<&Map<String, Value>> = answer["results"].as_array().unwrap().iter().map(|item| item.as_object().unwrap()).collect();
        assert_eq!(field_clean_any(results[0], &["title", "url"], 160), "Rust & Cargo");
        assert_eq!(field_clean_any(results[0], &["url"], 500), "https://doc.example.com/a?b=1&c=2");
        assert_eq!(field_clean_any(results[0], &["content", "snippet"], 360), "line two <3 kept");
        assert_eq!(engine_text(results[0]), "google, bing");
        assert_eq!(field_clean_any(results[0], &["publishedDate", "published_date"], 40), "2026-11-01T00:00:00");
        assert_eq!(field_clean_any(results[1], &["title", "url"], 160), "https://example.org/", "a null title falls back");
        assert_eq!(field_clean_any(results[1], &["content", "snippet"], 360), "from the snippet");
        assert_eq!(engine_text(results[1]), "wikipedia");
        assert_eq!(field_clean_any(results[1], &["publishedDate", "published_date"], 40), "");
        assert_eq!(field_clean_any(results[2], &["title", "url"], 160).chars().count(), 160);
        assert_eq!(field_clean_any(results[2], &["content", "snippet"], 360), "\"q\" 's' 'a' b");
        assert_eq!(clean_text_value(&json!(12), 10), "12");
        assert_eq!(clean_text("  a <script>x</script>  b  ", 100), "a x b");
    }

    /// What the router answers of a result: an address it can give or nothing, the
    /// picture's addresses only when they are ones, a thumbnail from the picture
    /// when there is no other.
    #[test]
    fn a_result_is_answered_with_addresses_it_can_give() {
        let image = json!({"title": "a cat", "url": "https://pics.example.com/page", "img_src": "https://pics.example.com/cat.jpg", "thumbnail_src": "//thumbs.example.com/cat.jpg", "engine": "bing images"});
        let read = result_of(&image).unwrap();
        assert_eq!(read.image_url.as_deref(), Some("https://pics.example.com/cat.jpg"));
        assert_eq!(read.thumbnail_url.as_deref(), Some("https://thumbs.example.com/cat.jpg"), "an address without a scheme is https");
        let no_thumbnail = result_of(&json!({"url": "https://x.example.com/", "img_src": "https://x.example.com/i.png"})).unwrap();
        assert_eq!((no_thumbnail.title.as_str(), no_thumbnail.thumbnail_url.as_deref()), ("https://x.example.com/", Some("https://x.example.com/i.png")));
        let video = result_of(&json!({"url": "https://v.example.com/w", "thumbnail": "https://v.example.com/t.jpg", "img_src": "data:image/png;base64,AAAA"})).unwrap();
        assert_eq!((video.thumbnail_url.as_deref(), video.image_url), (Some("https://v.example.com/t.jpg"), None), "a data: address is not given");
        for bad in [json!({"title": "no address"}), json!({"url": "ftp://x.example.com/"}), json!({"url": "/relative"}), json!({"url": "https://x.example.com/a b"}), json!({"url": format!("https://x.example.com/{}", "a".repeat(2048))}), json!("not an object")] {
            assert_eq!(result_of(&bad), None, "{bad}");
        }
    }

    /// A stranger's text passes on no control character (this copy's own: the
    /// harness keeps them), a result's as SearXNG's answers', infoboxes' and
    /// suggestions'; what has no text is none.
    #[test]
    fn the_text_passes_on_no_control_character() {
        let result = result_of(&json!({"title": "a\u{0}b\u{1b}[2Jc\u{85}d", "url": "https://x.example.com/", "content": "\u{7f}line\u{9b}", "engine": "goo\u{8}gle"})).unwrap();
        assert_eq!((result.title.as_str(), result.snippet.as_str(), result.engine.as_str()), ("a b [2Jc d", "line", "goo gle"));
        assert_eq!(answer_of(&json!({"answer": "4\u{0}2", "url": "https://x.example.com/\u{0}"})), Some(SearchInstantAnswer { text: "4 2".to_string(), url: None }));
        assert_eq!(infobox_of(&json!({"infobox": "\u{1b}t", "content": "c\u{7}"})).map(|infobox| (infobox.title, infobox.content)), Some(("t".to_string(), "c".to_string())));
        assert_eq!(suggestion_of(&json!("s\u{0}\u{0}t")).as_deref(), Some("s t"));
        for none in [json!(null), json!(4), json!({"answer": 4}), json!({"answer": ""}), json!({"answer": "<b></b>\u{0}"}), json!(["a"])] {
            assert_eq!(answer_of(&none), None, "{none}");
        }
        for none in [json!(null), json!("an infobox"), json!({"infobox": "\u{0}", "content": "<p></p>", "id": "https://x.example.com/"})] {
            assert_eq!(infobox_of(&none), None, "{none}");
        }
        for none in [json!(null), json!(4), json!({"suggestion": "s"}), json!(" \u{0} ")] {
            assert_eq!(suggestion_of(&none), None, "{none}");
        }
    }
}
