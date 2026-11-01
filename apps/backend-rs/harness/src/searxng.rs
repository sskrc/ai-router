use super::*;
use rag_core::env::{env_optional_f64, env_optional_string, env_url};

/// The chat's own web search, through the deployment's SearXNG
/// (architecture-review-web-search-2026-10-18.md): a built-in tool, not an
/// MCP server's, so a real MCP server named "searxng" is its own.
pub const WEB_SEARCH_TOOL: &str = "web_search";

/// The tests that set SEARXNG_URL (the process's environment) take turns.
#[cfg(any(test, feature = "test-support"))]
pub static SEARXNG_ENV_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Whether the chat offers `web_search` (`AI_WEB_SEARCH_ENABLED`, on unless
/// turned off). The MCP switch does not touch it.
pub fn web_search_enabled() -> bool {
    env_opt_out("AI_WEB_SEARCH_ENABLED")
}

pub fn web_search_tool_definition() -> ToolDef {
    tool_def(
        WEB_SEARCH_TOOL,
        "Search the public web (the deployment's SearXNG).",
        object_schema(
            json!({
                "query": {"type": "string", "description": "Search query."},
                "categories": {"type": "string", "description": "Comma-separated SearXNG categories such as general, news, images."},
                "language": {"type": "string", "description": "Optional language code such as en, ja, or en-US."},
                "page": {"type": "integer", "minimum": 1, "maximum": 50},
                "max_results": {"type": "integer", "minimum": 1, "maximum": 10},
                "time_range": {"type": "string", "enum": ["", "day", "month", "year"]},
                "safesearch": {"type": "integer", "minimum": -1, "maximum": 2}
            }),
            &["query"],
        ),
    )
}

pub async fn run_web_search(
    state: &ChatContext,
    args: &Value,
    call_id: &str,
    step: usize,
    turn: Option<&TurnRecord>,
) -> Result<ToolResult, String> {
    if !state.chat.search.enabled {
        return Err("web search is turned off".to_string());
    }

    let query = field_str(args, "query")
        .or_else(|| field_str(args, "q"))
        .ok_or_else(|| "query is required".to_string())?;
    let categories = normalize_categories(field_str(args, "categories").unwrap_or("general"));
    let language = clean_text(field_str(args, "language").unwrap_or(""), 32);
    let page = as_i64(args.get("page"), 1).clamp(1, 50);
    let max_results = as_usize(args.get("max_results"), 5).clamp(1, 10);
    let time_range = normalize_time_range(field_str(args, "time_range").unwrap_or(""));
    let safesearch = as_i64(args.get("safesearch"), -1).clamp(-1, 2);

    let payload = searxng_search_payload(
        state,
        query,
        &categories,
        &language,
        page,
        &time_range,
        safesearch,
    )
    .await?;

    let results = payload
        .get("results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let answers = payload
        .get("answers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let corrections = payload
        .get("corrections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let suggestions = payload
        .get("suggestions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let infoboxes = payload
        .get("infoboxes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let unresponsive_engines = payload
        .get("unresponsive_engines")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let top_results = results
        .iter()
        .take(max_results)
        .filter_map(parse_result)
        .collect::<Vec<_>>();

    let mut seen_image_urls = HashSet::new();
    let mut image_results = collect_image_results(&results, &mut seen_image_urls, 12);
    let mut image_result_total = results.len();
    let category_set = categories
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<HashSet<_>>();

    if image_results.len() < 12 && !category_set.contains("images") {
        if let Ok(image_payload) = searxng_search_payload(
            state,
            query,
            "images",
            &language,
            page,
            &time_range,
            safesearch,
        )
        .await
        {
            let image_search_results = image_payload
                .get("results")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let remaining = 12usize.saturating_sub(image_results.len());
            image_results.extend(collect_image_results(
                &image_search_results,
                &mut seen_image_urls,
                remaining,
            ));
            if !image_search_results.is_empty() {
                image_result_total = image_search_results.len();
            }
        }
    }

    let answer_values = answers
        .iter()
        .take(3)
        .map(|value| Value::String(clean_text_value(value, 240)))
        .collect::<Vec<_>>();
    let correction_values = corrections
        .iter()
        .take(3)
        .map(|value| Value::String(clean_text_value(value, 160)))
        .collect::<Vec<_>>();
    let suggestion_values = suggestions
        .iter()
        .take(5)
        .map(|value| Value::String(clean_text_value(value, 160)))
        .collect::<Vec<_>>();
    let infobox_values = infoboxes
        .iter()
        .take(3)
        .filter_map(parse_infobox)
        .collect::<Vec<_>>();
    let unresponsive_values = unresponsive_engines
        .iter()
        .take(5)
        .map(|value| Value::String(clean_text_value(value, 80)))
        .collect::<Vec<_>>();

    let summary = searxng_summary(
        query,
        &categories,
        &language,
        &time_range,
        safesearch,
        &answer_values,
        &correction_values,
        &suggestion_values,
        &infobox_values,
        &top_results,
        results.len(),
        &image_results,
        image_result_total,
        &unresponsive_values,
    );

    let structured = json!({
        "summary": summary,
        "query": query,
        "categories": categories,
        "language": language,
        "page": page,
        "time_range": time_range,
        "safesearch": safesearch,
        "answers": answer_values,
        "corrections": correction_values,
        "suggestions": suggestion_values,
        "infoboxes": infobox_values,
        "results": top_results,
        "images": image_results,
        "total_results": results.len(),
        "image_total_results": image_result_total,
        "unresponsive_engines": unresponsive_values,
    });
    let mut result = ToolResult::ok(WEB_SEARCH_TOOL, call_id, step, summary);
    result.images = mcp_visible_images(Some(&structured));
    if let Some(turn) = turn {
        match state.clients.egress().await {
            Ok(egress) => attach_thumbnails(state, turn, &mut result.images, &egress, super::http_request::public_url).await,
            Err(error) => tracing::warn!(%error, "web search: no way out for the thumbnails"),
        }
    }
    result.raw = Some(structured.clone());
    result.operation_result = Some(json!({
        "operation": WEB_SEARCH_TOOL,
        "content": result.content.clone(),
        "results": structured,
    }));
    Ok(result)
}

pub async fn searxng_search_payload(
    state: &ChatContext,
    query: &str,
    categories: &str,
    language: &str,
    page: i64,
    time_range: &str,
    safesearch: i64,
) -> Result<Value, String> {
    let base_url = state.chat.search.url.clone();
    let search_url = format!("{}/search", base_url.trim_end_matches('/'));
    let mut params = vec![
        ("q".to_string(), clean_text(query, 512)),
        ("format".to_string(), "json".to_string()),
        ("pageno".to_string(), page.to_string()),
    ];
    if !categories.is_empty() {
        params.push(("categories".to_string(), categories.to_string()));
    }
    if !language.is_empty() {
        params.push(("language".to_string(), language.to_string()));
    }
    if !time_range.is_empty() {
        params.push(("time_range".to_string(), time_range.to_string()));
    }
    if (0..=2).contains(&safesearch) {
        params.push(("safesearch".to_string(), safesearch.to_string()));
    }

    let response = state
        .clients.support
        .get(&search_url)
        .header(reqwest::header::USER_AGENT, state.chat.search.user_agent.clone())
        .header(reqwest::header::ACCEPT, "application/json")
        .query(&params)
        .timeout(state.chat.search.timeout)
        .send()
        .await
        .map_err(|error| format!("SearXNG request failed: {error}"))?;

    let status = response.status();
    if !status.is_success() {
        let message = clean_text(&rag_core::http::read_error_body(response).await, 240);
        if status.as_u16() == 403 && message.to_ascii_lowercase().contains("format") {
            return Err(
                "SearXNG rejected JSON output. Enable json in search.formats inside settings.yml."
                    .to_string(),
            );
        }
        return Err(format!("SearXNG search failed: HTTP {status}: {message}"));
    }

    let payload = rag_core::http::read_json_capped(response, SEARXNG_RESPONSE_MAX_BYTES)
        .await
        .map_err(|error| format!("SearXNG returned non-JSON output: {error}"))?;
    if !payload.is_object() {
        return Err("SearXNG returned an unexpected response shape".to_string());
    }
    Ok(payload)
}

/// How many thumbnails are fetched at once, the most one may weigh, how long
/// one and all of them may take, and how many redirects one may follow.
pub const THUMBNAIL_FETCHES: usize = 6;
pub const THUMBNAIL_MAX_BYTES: usize = 2 * 1024 * 1024;
pub const THUMBNAIL_TIMEOUT: Duration = Duration::from_secs(5);
pub const THUMBNAILS_WITHIN: Duration = Duration::from_secs(6);
pub const THUMBNAIL_REDIRECTS: usize = 3;

/// The search's pictures the chat can draw. The screen loads nothing from
/// elsewhere (security-review-2026-10-07.md SC-52), so every tile of the grid
/// was an empty frame (chat-ui-feedback-2026-10-29.md U7). Each result's
/// thumbnail is fetched here, through `egress` (the public web only, every
/// hop checked by `check`), made again as a small WebP by the converter, and
/// filed under the turn's message; the result gets its `thumbnail_id`. One
/// that cannot be fetched or decoded in time has none, and is not drawn.
pub async fn attach_thumbnails(
    state: &ChatContext,
    turn: &TurnRecord,
    images: &mut [Value],
    egress: &rag_core::http::EgressClient,
    check: super::http_request::UrlCheck,
) {
    use futures::StreamExt;
    let wanted: Vec<(usize, String)> = images
        .iter()
        .enumerate()
        .filter_map(|(index, image)| {
            let url = field_str(image, "thumbnail_url").filter(|url| !url.is_empty()).or_else(|| field_str(image, "image_url"))?;
            Some((index, url.to_string()))
        })
        .collect();
    let fetched: Vec<(usize, Result<ImageCopy, String>)> = futures::stream::iter(wanted)
        .map(|(index, url)| async move { (index, fetch_thumbnail(state.images.as_ref(), egress, &url, check, &state.chat.search.user_agent).await) })
        .buffer_unordered(THUMBNAIL_FETCHES)
        .take_until(tokio::time::sleep(THUMBNAILS_WITHIN))
        .collect()
        .await;
    for (index, copy) in fetched {
        let copy = match copy {
            Ok(copy) => copy,
            Err(error) => {
                tracing::debug!(%error, "web search: a thumbnail was left out");
                continue;
            }
        };
        // The bytes first, then the row: a row without them would be drawn
        // as a broken picture.
        let id = uuid::Uuid::new_v4().to_string();
        if !state.chat_files.write_bytes(&turn.session_id, &id, &copy.bytes).await {
            continue;
        }
        let name = format!("{}{}.webp", super::ports::SEARCH_THUMBNAIL_PREFIX, index + 1);
        let filed = state
            .chat_files
            .append(&turn.assistant_message_id, Some(&id), "image", &name, copy.mime, copy.bytes.len() as i64);
        match (filed, images.get_mut(index).and_then(Value::as_object_mut)) {
            (Ok(_), Some(image)) => {
                image.insert("thumbnail_id".to_string(), Value::String(id));
            }
            (Ok(_), None) => {}
            (Err(error), _) => tracing::warn!(%error, "web search: a thumbnail could not be filed"),
        }
    }
}

/// One thumbnail, as the chat's own small copy.
pub async fn fetch_thumbnail(
    images: &dyn ImageCopies,
    egress: &rag_core::http::EgressClient,
    raw: &str,
    check: super::http_request::UrlCheck,
    user_agent: &str,
) -> Result<ImageCopy, String> {
    let mut url = check(raw)?;
    for _ in 0..=THUMBNAIL_REDIRECTS {
        let response = egress
            .client()
            .get(url.clone())
            .timeout(THUMBNAIL_TIMEOUT)
            .header(reqwest::header::USER_AGENT, user_agent)
            .header(reqwest::header::ACCEPT, "image/webp,image/png,image/jpeg,image/gif")
            .send()
            .await
            .map_err(|error| format!("the thumbnail could not be fetched: {error}"))?;
        if let Some(next) = super::http_request::redirect_target(response.status(), response.headers(), &url) {
            url = check(next.as_str())?;
            continue;
        }
        if !response.status().is_success() {
            return Err(format!("the thumbnail answered HTTP {}", response.status()));
        }
        let body = rag_core::http::read_capped(response, THUMBNAIL_MAX_BYTES).await?;
        if body.truncated {
            return Err("the thumbnail is too large".to_string());
        }
        let coder = super::ports::sniffed_coder(&body.bytes).ok_or("the thumbnail is not a JPEG, PNG, GIF or WebP")?;
        return images.copy_thumbnail(body.bytes, coder).await;
    }
    Err("the thumbnail redirects too many times".to_string())
}

/// The most of SearXNG's answer that is read: a page of results is some tens
/// of kilobytes, and a service that does not end its body cannot fill the
/// backend's memory (open-research-priority-fixes-2026-10-26.md).
pub const SEARXNG_RESPONSE_MAX_BYTES: usize = 4 * 1024 * 1024;

/// How the chat reaches its web search: whether it is offered, where the
/// SearXNG is, how the requests introduce themselves and how long they take.
/// RAG-System reads them from the environment (`from_env`, which is also the
/// default); AI-Router is given them from its own file, so it reads no variable
/// of the process.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchConfig {
    pub enabled: bool,
    pub url: String,
    pub user_agent: String,
    pub timeout: Duration,
}

impl SearchConfig {
    pub fn from_env() -> Self {
        Self { enabled: web_search_enabled(), url: searxng_base_url(), user_agent: searxng_user_agent(), timeout: searxng_timeout() }
    }
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self::from_env()
    }
}

pub fn searxng_base_url() -> String {
    env_url("SEARXNG_URL", "http://127.0.0.1:8080")
}

pub fn searxng_timeout() -> Duration {
    let seconds = env_optional_f64("SEARXNG_TIMEOUT_SECONDS")
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(20.0);
    Duration::from_secs_f64(seconds)
}

pub fn searxng_user_agent() -> String {
    env_optional_string("SEARXNG_USER_AGENT")
        .unwrap_or_else(|| "rag-system-searxng-rust/1.0".to_string())
}

pub fn clean_text(value: &str, limit: usize) -> String {
    let text = html_unescape_basic(&strip_html_tags(value));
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

pub fn normalize_categories(categories: &str) -> String {
    clean_text(categories, 120).replace(' ', "")
}

pub fn normalize_time_range(value: &str) -> String {
    let value = clean_text(value, 16).to_ascii_lowercase();
    if matches!(value.as_str(), "day" | "month" | "year") {
        value
    } else {
        String::new()
    }
}

pub fn parse_result(item: &Value) -> Option<Value> {
    let obj = item.as_object()?;
    let engines = engine_text(obj);
    let image_url = field_clean_any(obj, &["img_src", "image_url"], 500);
    let thumbnail_url = field_clean_any(
        obj,
        &["thumbnail", "thumbnail_url", "img_src", "image_url"],
        500,
    );
    Some(json!({
        "title": field_clean_any(obj, &["title", "url"], 160),
        "url": field_clean_any(obj, &["url"], 500),
        "snippet": field_clean_any(obj, &["content", "snippet"], 360),
        "engine": engines,
        "category": field_clean_any(obj, &["category"], 40),
        "published_date": field_clean_any(obj, &["publishedDate", "published_date"], 40),
        "score": obj.get("score").cloned().unwrap_or(Value::Null),
        "image_url": image_url,
        "thumbnail_url": thumbnail_url,
    }))
}

pub fn parse_image_result(item: &Value) -> Option<Value> {
    let obj = item.as_object()?;
    let image_url = field_clean_any(
        obj,
        &["img_src", "image_url", "thumbnail", "thumbnail_url"],
        500,
    );
    let page_url = field_clean_any(obj, &["url", "page_url"], 500);
    let thumbnail_url = field_clean_any(
        obj,
        &["thumbnail", "thumbnail_url", "img_src", "image_url"],
        500,
    );
    if image_url.is_empty() && thumbnail_url.is_empty() {
        return None;
    }
    let final_image_url = if image_url.is_empty() {
        thumbnail_url.clone()
    } else {
        image_url
    };
    let final_thumbnail_url = if thumbnail_url.is_empty() {
        final_image_url.clone()
    } else {
        thumbnail_url
    };
    Some(json!({
        "title": field_clean_any(obj, &["title", "label", "alt", "url", "page_url", "img_src", "image_url"], 160),
        "page_url": page_url,
        "image_url": final_image_url,
        "thumbnail_url": final_thumbnail_url,
        "engine": engine_text(obj),
        "category": field_clean_any(obj, &["category"], 40),
        "published_date": field_clean_any(obj, &["publishedDate", "published_date"], 40),
        "score": obj.get("score").cloned().unwrap_or(Value::Null),
    }))
}

pub fn collect_image_results(
    items: &[Value],
    seen_image_urls: &mut HashSet<String>,
    limit: usize,
) -> Vec<Value> {
    let mut image_results = Vec::new();
    for item in items {
        let Some(image_result) = parse_image_result(item) else {
            continue;
        };
        let key = image_result
            .get("thumbnail_url")
            .or_else(|| image_result.get("image_url"))
            .or_else(|| image_result.get("page_url"))
            .or_else(|| image_result.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if key.is_empty() || seen_image_urls.contains(&key) {
            continue;
        }
        seen_image_urls.insert(key);
        image_results.push(image_result);
        if image_results.len() >= limit {
            break;
        }
    }
    image_results
}

pub fn parse_infobox(item: &Value) -> Option<Value> {
    let obj = item.as_object()?;
    let title = field_clean_any(obj, &["label", "title"], 120);
    let content = field_clean_any(obj, &["content", "description"], 220);
    if title.is_empty() && content.is_empty() {
        None
    } else {
        Some(json!({
            "title": title,
            "content": content,
        }))
    }
}

pub fn engine_text(obj: &Map<String, Value>) -> String {
    if let Some(engines) = obj.get("engines").and_then(Value::as_array) {
        return engines
            .iter()
            .map(|engine| clean_text_value(engine, 40))
            .filter(|engine| !engine.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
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

pub fn searxng_summary(
    query: &str,
    categories: &str,
    language: &str,
    time_range: &str,
    safesearch: i64,
    answers: &[Value],
    corrections: &[Value],
    suggestions: &[Value],
    infoboxes: &[Value],
    top_results: &[Value],
    total_results: usize,
    image_results: &[Value],
    image_result_total: usize,
    unresponsive_engines: &[Value],
) -> String {
    // No "Search URL" line: SEARXNG_URL is an internal address (it can carry
    // credentials or a secret path), and this summary is what the model and
    // an approved card's response get (security-review-fixes-2026-10-12.md SE-76).
    let mut lines = vec![format!("Query: {query}")];

    if !categories.is_empty() {
        lines.push(format!("Categories: {categories}"));
    }
    if !language.is_empty() {
        lines.push(format!("Language: {language}"));
    }
    if !time_range.is_empty() {
        lines.push(format!("Time range: {time_range}"));
    }
    if (0..=2).contains(&safesearch) {
        lines.push(format!("Safesearch: {safesearch}"));
    }

    if !answers.is_empty() {
        lines.push(String::new());
        lines.push("Answer:".to_string());
        for answer in answers {
            lines.push(format!("- {}", answer.as_str().unwrap_or("")));
        }
    }

    if !corrections.is_empty() {
        lines.push(String::new());
        lines.push("Corrections:".to_string());
        for correction in corrections {
            lines.push(format!("- {}", correction.as_str().unwrap_or("")));
        }
    }

    if !suggestions.is_empty() {
        lines.push(String::new());
        lines.push("Suggestions:".to_string());
        for suggestion in suggestions {
            lines.push(format!("- {}", suggestion.as_str().unwrap_or("")));
        }
    }

    if !infoboxes.is_empty() {
        lines.push(String::new());
        lines.push("Infoboxes:".to_string());
        for infobox in infoboxes {
            let title = infobox.get("title").and_then(Value::as_str).unwrap_or("");
            let content = infobox.get("content").and_then(Value::as_str).unwrap_or("");
            if title.is_empty() {
                lines.push(format!("- {content}"));
            } else if content.is_empty() {
                lines.push(format!("- {title}"));
            } else {
                lines.push(format!("- {title}: {content}"));
            }
        }
    }

    lines.push(String::new());
    if top_results.is_empty() {
        lines.push("No results found.".to_string());
    } else {
        lines.push(format!(
            "Top results ({} shown / {total_results} total):",
            top_results.len()
        ));
        for (index, result) in top_results.iter().enumerate() {
            let title = result
                .get("title")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .or_else(|| result.get("url").and_then(Value::as_str))
                .unwrap_or("Untitled result");
            lines.push(format!("{}. {title}", index + 1));
            if let Some(url) = result
                .get("url")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("   URL: {url}"));
            }
            if let Some(snippet) = result
                .get("snippet")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("   Snippet: {snippet}"));
            }
            let mut meta_parts = Vec::new();
            if let Some(engine) = result
                .get("engine")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                meta_parts.push(format!("engine={engine}"));
            }
            if let Some(category) = result
                .get("category")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                meta_parts.push(format!("category={category}"));
            }
            if let Some(published) = result
                .get("published_date")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                meta_parts.push(format!("published={published}"));
            }
            if !meta_parts.is_empty() {
                lines.push(format!("   {}", meta_parts.join(" | ")));
            }
        }
    }

    if !image_results.is_empty() {
        lines.push(String::new());
        if image_result_total > 0 {
            lines.push(format!(
                "Image results ({} shown / {image_result_total} total):",
                image_results.len()
            ));
        } else {
            lines.push(format!("Image results ({} shown):", image_results.len()));
        }
        for (index, image) in image_results.iter().take(3).enumerate() {
            let title = image
                .get("title")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .or_else(|| image.get("page_url").and_then(Value::as_str))
                .or_else(|| image.get("image_url").and_then(Value::as_str))
                .unwrap_or("Untitled image");
            lines.push(format!("{}. {title}", index + 1));
            if let Some(page_url) = image
                .get("page_url")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
            {
                lines.push(format!("   Page: {page_url}"));
            }
        }
    }

    if !unresponsive_engines.is_empty() {
        lines.push(String::new());
        lines.push("Unresponsive engines:".to_string());
        for engine in unresponsive_engines {
            lines.push(format!("- {}", engine.as_str().unwrap_or("")));
        }
    }

    if total_results > 0 {
        lines.push(String::new());
        lines.push(format!("Total results: {total_results}"));
    }

    lines.join("\n").trim().to_string()
}
