use super::*;
use ai_contract::ai_services::ServiceKind;
use ai_router_client::search::{SearchAnswer, SearchInfobox, SearchInstantAnswer, SearchRequest};

/// The chat's own web search (architecture-review-web-search-2026-10-18.md): a
/// built-in tool, not an MCP server's, so a real MCP server named "searxng" is
/// its own. It asks the machine's SearXNG when the operator names one, and
/// AI-Router's search otherwise ([`search_way`]).
pub const WEB_SEARCH_TOOL: &str = "web_search";

/// The tests that set SEARXNG_URL (the process's environment) take turns.
#[cfg(any(test, feature = "test-support"))]
pub static SEARXNG_ENV_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// AI-Router's web search, for the turn's AI-Router token (`POST /v1/search`,
/// ai-router-web-search-2026-11-07.md): the app that runs the loop answers it
/// with the token it calls AI-Router with (the chat server: `ai-router-client`
/// and the AI-Router token bound to the chat token), and says through
/// `Reachability::router_service(ServiceKind::Search)` whether the token may use
/// it. AI-Router asks the SearXNG of its machine and goes to no address of the
/// results; a thumbnail is fetched here, through the egress proxy
/// (`attach_thumbnails`).
#[async_trait::async_trait]
pub trait RouterSearch: Send + Sync {
    /// The results and what SearXNG said besides them (its answers, infoboxes
    /// and suggestions: `ai-router-client`'s `search_answer`,
    /// ai-router-web-search-w9-2026-11-08.md); `Err` with AI-Router's code of
    /// why not (`rate_limited`, `unavailable`, `invalid_categories`, ...): never
    /// its message, nor an address.
    async fn search(&self, request: &SearchRequest) -> Result<SearchAnswer, String>;
}

/// Where a turn's web search goes (step 1 of section 3 of
/// chat-product-split-2026-11-07.md).
pub enum SearchWay<'a> {
    /// The machine's own SearXNG (`[harness] searxng_url`): a machine that does
    /// not use AI-Router's search, or whose operator chose its own.
    Searxng,
    /// AI-Router's search, which AI-Router said the turn's token may use.
    Router(&'a dyn RouterSearch),
}

/// The way a search goes now: none when the operator switched the web search off
/// (`[harness] web_search`), whatever else there is; the machine's SearXNG when the
/// operator named one; else AI-Router's search when AI-Router said the turn's
/// AI-Router token may use it and it answers (`router_offers`). None: no search
/// (the tool is not offered, `Switch::WEB_SEARCH`, and a card made before says it
/// is off).
pub fn search_way(state: &ChatContext) -> Option<SearchWay<'_>> {
    let search = state.chat.deployment.search();
    if !search.enabled {
        return None;
    }
    if search.asks_searxng() {
        return Some(SearchWay::Searxng);
    }
    let router = state.router_search.as_deref()?;
    (state.liveness.router_service(ServiceKind::Search) == Some(true)).then_some(SearchWay::Router(router))
}

/// The definition as the way the search goes takes it: AI-Router's search has
/// no page and no safe-search of its own (SearXNG's defaults).
pub fn web_search_definition_for(offer: &Offer) -> ToolDef {
    if offer.liveness.deployment().search().asks_searxng() {
        web_search_tool_definition()
    } else {
        router_web_search_tool_definition()
    }
}

/// The definition of a search through AI-Router.
pub fn router_web_search_tool_definition() -> ToolDef {
    tool_def(
        WEB_SEARCH_TOOL,
        "Search the public web.",
        object_schema(
            json!({
                "query": {"type": "string", "description": "Search query."},
                "categories": {"type": "string", "description": "Comma-separated SearXNG categories such as general, news, images."},
                "language": {"type": "string", "description": "Optional language code such as en, ja, or en-US."},
                "max_results": {"type": "integer", "minimum": 1, "maximum": 10},
                "time_range": {"type": "string", "enum": ["", "day", "month", "year"]}
            }),
            &["query"],
        ),
    )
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
    let Some(way) = search_way(state) else {
        return Err("web search is turned off".to_string());
    };

    let query = field_str(args, "query")
        .or_else(|| field_str(args, "q"))
        .ok_or_else(|| "query is required".to_string())?;
    let asked_categories = field_str(args, "categories").unwrap_or("general");
    let categories = normalize_categories(asked_categories);
    let language = clean_text(field_str(args, "language").unwrap_or(""), 32);
    // AI-Router's search reads one list of results: no page, and SearXNG's own safe-search.
    let (page, safesearch) = match way {
        SearchWay::Searxng => (as_i64(args.get("page"), 1).clamp(1, 50), as_i64(args.get("safesearch"), -1).clamp(-1, 2)),
        SearchWay::Router(_) => (1, -1),
    };
    let max_results = as_usize(args.get("max_results"), 5).clamp(1, 10);
    let time_range = normalize_time_range(field_str(args, "time_range").unwrap_or(""));

    let payload = match way {
        SearchWay::Searxng => searxng_search_payload(state, query, &categories, &language, page, &time_range, safesearch).await?,
        SearchWay::Router(router) => router_search_payload(router, query, &router_categories(asked_categories), &language, &time_range, max_results).await?,
    };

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

    // A result without an address it can give is no result (as AI-Router's search
    // leaves it out), so the results shown are the first that have one.
    let top_results = results
        .iter()
        .filter_map(parse_result)
        .take(max_results)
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
        let images = match way {
            SearchWay::Searxng => searxng_search_payload(state, query, "images", &language, page, &time_range, safesearch).await,
            SearchWay::Router(router) => router_search_payload(router, query, &["images".to_string()], &language, &time_range, 12).await,
        };
        if let Ok(image_payload) = images {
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

    // Read as AI-Router's search reads them (`answer_of` and the rest are its
    // copies), so the summary is the same whichever way the search went.
    let answer_values = answers.iter().filter_map(answer_of).take(ANSWERS_MAX).collect::<Vec<_>>();
    let correction_values = corrections
        .iter()
        .take(3)
        .map(|value| Value::String(clean_text_value(value, 160)))
        .collect::<Vec<_>>();
    let suggestion_values = suggestions.iter().filter_map(suggestion_of).take(SUGGESTIONS_MAX).collect::<Vec<_>>();
    let infobox_values = infoboxes.iter().filter_map(infobox_of).take(INFOBOXES_MAX).collect::<Vec<_>>();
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
    let base_url = state.chat.deployment.search().url;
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
        .header(reqwest::header::USER_AGENT, state.chat.deployment.search().user_agent)
        .header(reqwest::header::ACCEPT, "application/json")
        .query(&params)
        .timeout(state.chat.deployment.search().timeout)
        .send()
        .await
        // Without the URL: the operator's SearXNG may carry a password or a
        // secret path, and the model reads this (SE-76).
        .map_err(|error| format!("SearXNG request failed: {}", error.without_url()))?;

    let status = response.status();
    if !status.is_success() {
        let message = clean_text(&ai_chat_base::http::read_error_body(response).await, 240);
        if status.as_u16() == 403 && message.to_ascii_lowercase().contains("format") {
            return Err(
                "SearXNG rejected JSON output. Enable json in search.formats inside settings.yml."
                    .to_string(),
            );
        }
        return Err(format!("SearXNG search failed: HTTP {status}: {message}"));
    }

    let payload = ai_chat_base::http::read_json_capped(response, SEARXNG_RESPONSE_MAX_BYTES)
        .await
        .map_err(|error| format!("SearXNG returned non-JSON output: {error}"))?;
    if !payload.is_object() {
        return Err("SearXNG returned an unexpected response shape".to_string());
    }
    Ok(payload)
}

/// The categories the model asked for, as AI-Router's search takes them: one
/// name each (`social media` keeps its space), none empty; `general` when none.
pub fn router_categories(asked: &str) -> Vec<String> {
    let mut categories: Vec<String> = Vec::new();
    for category in asked.split(',').map(|part| normalize_whitespace(&clean_text(part, 40)).to_ascii_lowercase()).filter(|part| !part.is_empty()) {
        if !categories.contains(&category) {
            categories.push(category);
        }
    }
    if categories.is_empty() {
        categories.push("general".to_string());
    }
    categories
}

/// One search through AI-Router, its answer in SearXNG's own shape (the shape of
/// the version AI-Router's installer pins: an answer's text is `answer`, an
/// infobox's title `infobox` and its page `id`), so the summary, the pictures and
/// the thumbnails are made of it as of SearXNG's answer, and read the same way.
/// AI-Router answers the results, SearXNG's answers, infoboxes and suggestions
/// (ai-router-web-search-w9-2026-11-08.md); its corrections and the engines that
/// did not answer are not there, and the summary says none.
pub async fn router_search_payload(router: &dyn RouterSearch, query: &str, categories: &[String], language: &str, time_range: &str, count: usize) -> Result<Value, String> {
    // The words as they were written (AI-Router takes 512 characters, and no control characters).
    let words: String = normalize_whitespace(&query.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect::<String>()).chars().take(512).collect();
    let request = SearchRequest {
        query: words,
        count: Some(count.clamp(1, 20) as u32),
        language: Some(language.to_string()).filter(|language| !language.is_empty()),
        categories: categories.to_vec(),
        time_range: Some(time_range.to_string()).filter(|range| !range.is_empty()),
        ..SearchRequest::default()
    };
    // AI-Router's code alone, when it is one: neither its message nor an address reaches the model.
    let answer = router.search(&request).await.map_err(|code| format!("web search failed: AI-Router answered {}", plain_code(&code).unwrap_or("an error")))?;
    let results: Vec<Value> = answer
        .results
        .into_iter()
        .map(|result| {
            json!({
                "title": result.title,
                "url": result.url,
                "content": result.snippet,
                "engine": result.engine,
                "publishedDate": result.published,
                "thumbnail_src": result.thumbnail_url,
                "img_src": result.image_url,
            })
        })
        .collect();
    let answers: Vec<Value> = answer.answers.into_iter().map(|said| json!({"answer": said.text, "url": said.url})).collect();
    let infoboxes: Vec<Value> = answer.infoboxes.into_iter().map(|infobox| json!({"infobox": infobox.title, "content": infobox.content, "id": infobox.url})).collect();
    Ok(json!({"results": results, "answers": answers, "infoboxes": infoboxes, "suggestions": answer.suggestions}))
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
    egress: &ai_chat_base::http::EgressClient,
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
        .map(|(index, url)| async move { (index, fetch_thumbnail(state.images.as_ref(), egress, &url, check, &state.chat.deployment.search().user_agent).await) })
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
    egress: &ai_chat_base::http::EgressClient,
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
        let body = ai_chat_base::http::read_capped(response, THUMBNAIL_MAX_BYTES).await?;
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

/// How many of SearXNG's answers, infoboxes and suggestions the model is told,
/// and how long each may be: as AI-Router's search answers them
/// (`router/src/search/searxng.rs`, a copy kept the same: repo-split-2026-11-02.md),
/// so the summary is the same whichever way the search went.
const ANSWERS_MAX: usize = 3;
const ANSWER_CHARS: usize = 240;
const INFOBOXES_MAX: usize = 3;
const INFOBOX_TITLE_CHARS: usize = 120;
const INFOBOX_CONTENT_CHARS: usize = 220;
const SUGGESTIONS_MAX: usize = 5;
const SUGGESTION_CHARS: usize = 160;
/// The longest address a result may give: a longer one is dropped, not cut.
const URL_MAX_CHARS: usize = 2048;

/// The text of a page SearXNG found, tidied for the model: no markup, its
/// entities read, no control character (a stranger's text: as AI-Router's search
/// tidies it), the spaces made single, cut to `limit` characters.
pub fn clean_text(value: &str, limit: usize) -> String {
    let text = html_unescape_basic(&strip_html_tags(value));
    let text: String = text.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
    let normalized = normalize_whitespace(&text);
    trim_text(&normalized, limit)
}

/// One of SearXNG's answers to the words; none without a text. An answer is an
/// object whose text is `answer` (the ones of other shapes, a weather or
/// translations, have none and are not told) or, from an older SearXNG, the
/// text itself. AI-Router's `answer_of`.
pub fn answer_of(item: &Value) -> Option<SearchInstantAnswer> {
    let (text, url) = match item {
        Value::String(text) => (clean_text(text, ANSWER_CHARS), None),
        Value::Object(obj) => (clean_text(obj.get("answer")?.as_str()?, ANSWER_CHARS), address(obj.get("url"))),
        _ => return None,
    };
    (!text.is_empty()).then_some(SearchInstantAnswer { text, url })
}

/// One of SearXNG's infoboxes; none with neither a title nor a text. Its title is
/// `infobox` (`label` or `title` of another version of SearXNG's; the pinned one's
/// `title` is empty), its page `id` (an address when the engine is Wikipedia or
/// Wikidata) or else the first address of `urls`. AI-Router's `infobox_of`, which
/// reads `infobox` and `content` alone.
pub fn infobox_of(item: &Value) -> Option<SearchInfobox> {
    let obj = item.as_object()?;
    let title = field_clean_any(obj, &["infobox", "label", "title"], INFOBOX_TITLE_CHARS);
    let content = field_clean_any(obj, &["content", "description"], INFOBOX_CONTENT_CHARS);
    if title.is_empty() && content.is_empty() {
        return None;
    }
    let listed = || obj.get("urls")?.as_array()?.iter().find_map(|link| address(link.get("url")));
    Some(SearchInfobox { title, content, url: address(obj.get("id")).or_else(listed) })
}

/// One of SearXNG's suggestions (other words to search for); none when it is not
/// a text or is empty. AI-Router's `suggestion_of`.
pub fn suggestion_of(item: &Value) -> Option<String> {
    Some(clean_text(item.as_str()?, SUGGESTION_CHARS)).filter(|text| !text.is_empty())
}

/// An address of a page SearXNG found: an absolute http or https URL as SearXNG
/// gave it (one without a scheme, `//host/...`, taken as https), no longer than
/// [`URL_MAX_CHARS`] and without spaces or control characters. AI-Router's
/// `address`: what is not one is not given to the model, nor fetched.
pub fn address(value: Option<&Value>) -> Option<String> {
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

/// The first of `keys` of `obj` that is an [`address`].
fn address_any(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| address(obj.get(*key)))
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

/// One result as the model is told it; none without an [`address`] (as
/// AI-Router's search leaves it out). The title falls back to the address, the
/// thumbnail to the picture; a picture's address is given only when it is one.
pub fn parse_result(item: &Value) -> Option<Value> {
    let obj = item.as_object()?;
    let url = address(obj.get("url"))?;
    let engines = engine_text(obj);
    let image_url = address_any(obj, &["img_src", "image_url"]).unwrap_or_default();
    // SearXNG names an image result's small picture `thumbnail_src`, which was
    // not read: an image search had no thumbnail but the full picture
    // (ai-router-web-search-w1-2026-11-07.md). AI-Router's search reads it so too.
    let thumbnail_url = address_any(obj, &["thumbnail_src", "thumbnail", "thumbnail_url", "img_src", "image_url"]).unwrap_or_default();
    let title = field_clean_any(obj, &["title"], 160);
    Some(json!({
        "title": if title.is_empty() { url.clone() } else { title },
        "url": url,
        "snippet": field_clean_any(obj, &["content", "snippet"], 360),
        "engine": engines,
        "category": field_clean_any(obj, &["category"], 40),
        "published_date": field_clean_any(obj, &["publishedDate", "published_date"], 40),
        "score": obj.get("score").cloned().unwrap_or(Value::Null),
        "image_url": image_url,
        "thumbnail_url": thumbnail_url,
    }))
}

/// One picture of the results; none without a picture's [`address`]. The page is
/// given only when it is an address too.
pub fn parse_image_result(item: &Value) -> Option<Value> {
    let obj = item.as_object()?;
    let image_url = address_any(obj, &["img_src", "image_url", "thumbnail_src", "thumbnail", "thumbnail_url"]).unwrap_or_default();
    let page_url = address_any(obj, &["url", "page_url"]).unwrap_or_default();
    let thumbnail_url = address_any(obj, &["thumbnail_src", "thumbnail", "thumbnail_url", "img_src", "image_url"]).unwrap_or_default();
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
    answers: &[SearchInstantAnswer],
    corrections: &[Value],
    suggestions: &[String],
    infoboxes: &[SearchInfobox],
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
            lines.push(format!("- {}", answer.text));
            if let Some(url) = &answer.url {
                lines.push(format!("  URL: {url}"));
            }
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
            lines.push(format!("- {suggestion}"));
        }
    }

    if !infoboxes.is_empty() {
        lines.push(String::new());
        lines.push("Infoboxes:".to_string());
        for SearchInfobox { title, content, url } in infoboxes {
            if title.is_empty() {
                lines.push(format!("- {content}"));
            } else if content.is_empty() {
                lines.push(format!("- {title}"));
            } else {
                lines.push(format!("- {title}: {content}"));
            }
            if let Some(url) = url {
                lines.push(format!("  URL: {url}"));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{test_chat_with_images, AllUp};
    use ai_router_client::search::SearchResult;

    /// SearXNG's answer, read as both copies read it (this test is the same in
    /// AI-Router's `router/src/search/searxng.rs`): the markup taken out of the text
    /// and its entities read, the spaces made single, the engines joined, the date as
    /// it came, each field cut to its length, a missing or null field empty.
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

    /// An image result's small picture is SearXNG's `thumbnail_src`: read first,
    /// so the thumbnail fetched is the small one, not the full picture.
    #[test]
    fn an_image_results_small_picture_is_its_thumbnail() {
        let image = json!({"title": "a cat", "url": "https://pics.example.com/page", "img_src": "https://pics.example.com/cat.jpg", "thumbnail_src": "https://thumbs.example.com/cat.jpg"});
        assert_eq!(parse_result(&image).unwrap()["thumbnail_url"], "https://thumbs.example.com/cat.jpg");
        let read = parse_image_result(&image).unwrap();
        assert_eq!((read["thumbnail_url"].as_str(), read["image_url"].as_str()), (Some("https://thumbs.example.com/cat.jpg"), Some("https://pics.example.com/cat.jpg")));
    }

    /// A stranger's text passes on no control character, a result's as SearXNG's
    /// answers', infoboxes' and suggestions'; what has no text is none. The lines
    /// past the first are AI-Router's `router/src/search/searxng.rs` test of the
    /// same name, as they are written there (its first reads a result as AI-Router
    /// answers one).
    #[test]
    fn the_text_passes_on_no_control_character() {
        let result = parse_result(&json!({"title": "a\u{0}b\u{1b}[2Jc\u{85}d", "url": "https://x.example.com/", "content": "\u{7f}line\u{9b}", "engine": "goo\u{8}gle"})).unwrap();
        assert_eq!((result["title"].as_str(), result["snippet"].as_str(), result["engine"].as_str()), (Some("a b [2Jc d"), Some("line"), Some("goo gle")));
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

    /// A result is told with an address it can give, or not at all; a picture's
    /// address only when it is one, a scheme's missing one as https.
    #[test]
    fn a_result_is_told_with_an_address_it_can_give() {
        let image = json!({"title": "a cat", "url": "https://pics.example.com/page", "img_src": "https://pics.example.com/cat.jpg", "thumbnail_src": "//thumbs.example.com/cat.jpg"});
        let read = parse_result(&image).unwrap();
        assert_eq!((read["image_url"].as_str(), read["thumbnail_url"].as_str()), (Some("https://pics.example.com/cat.jpg"), Some("https://thumbs.example.com/cat.jpg")));
        let untitled = parse_result(&json!({"url": "https://x.example.com/", "img_src": "data:image/png;base64,AAAA"})).unwrap();
        assert_eq!((untitled["title"].as_str(), untitled["image_url"].as_str(), untitled["thumbnail_url"].as_str()), (Some("https://x.example.com/"), Some(""), Some("")), "a data: address is not given");
        for bad in [json!({"title": "no address"}), json!({"url": "javascript:alert(1)"}), json!({"url": "ftp://x.example.com/"}), json!({"url": "/relative"}), json!({"url": "https://x.example.com/a b"}), json!({"url": format!("https://x.example.com/{}", "a".repeat(2048))})] {
            assert_eq!(parse_result(&bad), None, "{bad}");
        }
        assert_eq!(parse_image_result(&json!({"url": "https://x.example.com/", "img_src": "javascript:x"})), None, "no picture it can give");
    }

    /// SearXNG's answer as the version AI-Router's installer pins writes it
    /// (`2026.11.6-ac11e14c5`): an answer is an object whose text is `answer` (a
    /// weather has none; an older SearXNG's is a string), an infobox's title is
    /// `infobox` with an empty `title`, its page `id` or else the first address of
    /// `urls`. Five answers, five infoboxes and nine suggestions, some not text,
    /// some with control characters, markup or addresses that are none.
    fn pinned_answer() -> Value {
        json!({
            "results": [
                {"title": "<b>Rust</b>", "url": "https://www.rust-lang.org/", "content": "A language\u{0} empowering everyone", "engine": "google", "engines": ["google"]},
                {"title": "Rust book", "url": "https://doc.rust-lang.org/book/", "content": "The book", "engine": "bing", "engines": ["bing"]}
            ],
            "answers": [
                {"answer": "<b>42</b> &amp; more\u{0}", "url": "https://calc.example.com/", "engine": "calc", "template": "answer/legacy.html"},
                {"weather": {"location": "Tokyo"}, "engine": "wttr"},
                "古い形の答え",
                {"answer": "x".repeat(300), "url": "javascript:alert(1)"},
                {"answer": "四つ目の答え"}
            ],
            "infoboxes": [
                {"infobox": "Rust (programming language)", "title": "", "content": "<p>A language</p>\u{1b}[2J", "id": "https://en.wikipedia.org/wiki/Rust_(programming_language)", "engine": "wikipedia"},
                {"infobox": "錆", "title": "", "content": "辞書", "id": "jisho:錆", "urls": [{"title": "x", "url": "ftp://x.example.com/"}, {"title": "Jisho", "url": "https://jisho.org/word/錆"}]},
                {"infobox": "", "title": "", "content": "<p></p>"},
                {"infobox": "T".repeat(200), "title": "", "content": "C".repeat(300)},
                {"infobox": "五つ目の箱", "title": "", "content": "c"}
            ],
            "suggestions": ["rust book", "", 7, null, "a\u{0}b", "s3", "s4", "s5", "s6"],
            "corrections": [],
            "unresponsive_engines": []
        })
    }

    /// What AI-Router answers of [`pinned_answer`] (`POST /v1/search`, read by its
    /// `answer_of`, `infobox_of` and `suggestion_of`).
    fn routers_answer() -> SearchAnswer {
        let result = |title: &str, url: &str, snippet: &str, engine: &str| SearchResult { title: title.into(), url: url.into(), snippet: snippet.into(), engine: engine.into(), ..SearchResult::default() };
        SearchAnswer {
            results: vec![result("Rust", "https://www.rust-lang.org/", "A language empowering everyone", "google"), result("Rust book", "https://doc.rust-lang.org/book/", "The book", "bing")],
            answers: vec![
                SearchInstantAnswer { text: "42 & more".into(), url: Some("https://calc.example.com/".into()) },
                SearchInstantAnswer { text: "古い形の答え".into(), url: None },
                SearchInstantAnswer { text: "x".repeat(240), url: None },
            ],
            infoboxes: vec![
                SearchInfobox { title: "Rust (programming language)".into(), content: "A language [2J".into(), url: Some("https://en.wikipedia.org/wiki/Rust_(programming_language)".into()) },
                SearchInfobox { title: "錆".into(), content: "辞書".into(), url: Some("https://jisho.org/word/錆".into()) },
                SearchInfobox { title: "T".repeat(120), content: "C".repeat(220), url: None },
            ],
            suggestions: vec!["rust book".into(), "a b".into(), "s3".into(), "s4".into(), "s5".into()],
        }
    }

    /// A SearXNG of the machine's that answers every search with `answer`.
    async fn searxng_answering(answer: Value) -> String {
        let app = axum::Router::new().route("/search", axum::routing::get(move || std::future::ready(axum::Json(answer.clone()))));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}")
    }

    /// What SearXNG says besides the results reaches the model as the pinned
    /// version writes it: an answer's text (not the JSON of its object), an
    /// infobox's title and page, the suggestions that are text; as many and as
    /// long as AI-Router answers them, with no control character and no address
    /// that is none. Through AI-Router's search (its `search_answer`) the model is
    /// told the same, line for line.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn what_searxng_says_besides_reads_the_same_whichever_way_the_search_went() {
        let url = searxng_answering(pinned_answer()).await;
        let deployment = FixedDeployment { search: SearchConfig { enabled: true, url, ..SearchConfig::default() }, ..FixedDeployment::default() };
        let direct = ChatContext { chat: Arc::new(ChatState::new(Arc::new(deployment.clone()))), liveness: Arc::new(AllUp { deployment }), ..crate::testing::test_chat().context };
        let args = json!({"query": "rust"});
        let told = run_web_search(&direct, &args, "c1", 0, None).await.unwrap().content;

        for line in [
            "Answer:\n- 42 & more\n  URL: https://calc.example.com/\n- 古い形の答え\n",
            "Infoboxes:\n- Rust (programming language): A language [2J\n  URL: https://en.wikipedia.org/wiki/Rust_(programming_language)\n- 錆: 辞書\n  URL: https://jisho.org/word/錆\n",
            "Suggestions:\n- rust book\n- a b\n- s3\n- s4\n- s5\n\n",
            "1. Rust\n   URL: https://www.rust-lang.org/\n   Snippet: A language empowering everyone",
        ] {
            assert!(told.contains(line), "{line:?} in {told}");
        }
        assert!(told.contains(&format!("\n- {}\n", "x".repeat(240))) && !told.contains(&"x".repeat(241)), "an answer is 240 characters at most: {told}");
        assert!(told.contains(&format!("- {}: {}\n", "T".repeat(120), "C".repeat(220))), "an infobox's title 120, its text 220: {told}");
        for not in ["四つ目", "五つ目", "s6", "javascript:", "\"answer\"", "weather", "Tokyo", "ftp://", "jisho:", "\n- 7"] {
            assert!(!told.contains(not), "{not:?} in {told}");
        }
        assert!(!told.chars().any(|ch| ch.is_control() && ch != '\n'), "no control character: {told:?}");

        let router = Arc::new(FakeSearch { answer: Some(routers_answer()), ..FakeSearch::default() });
        let through = run_web_search(&through(router, Some(true)), &args, "c1", 0, None).await.unwrap().content;
        assert_eq!(through, told, "the same summary through AI-Router's search");
    }

    /// AI-Router's search, as the turn's app answers it: what it was asked, and
    /// what it says.
    #[derive(Default)]
    struct FakeSearch {
        asked: std::sync::Mutex<Vec<SearchRequest>>,
        refusal: Option<&'static str>,
        /// What it answers; none: one result.
        answer: Option<SearchAnswer>,
    }

    #[async_trait::async_trait]
    impl RouterSearch for FakeSearch {
        async fn search(&self, request: &SearchRequest) -> Result<SearchAnswer, String> {
            self.asked.lock().unwrap().push(request.clone());
            match (self.refusal, &self.answer) {
                (Some(code), _) => Err(code.to_string()),
                (None, Some(answer)) => Ok(answer.clone()),
                (None, None) => Ok(SearchAnswer {
                    results: vec![SearchResult { title: "灯台".into(), url: "https://example.com/a".into(), snippet: "海の".into(), engine: "google".into(), thumbnail_url: Some("https://example.com/t.jpg".into()), ..SearchResult::default() }],
                    ..SearchAnswer::default()
                }),
            }
        }
    }

    /// The machine whose AI-Router says `search` of the turn's token.
    struct RouterSays(FixedDeployment, Option<bool>);

    impl Reachability for RouterSays {
        fn deployment(&self) -> &dyn Deployment {
            &self.0
        }
        fn router_service(&self, kind: ServiceKind) -> Option<bool> {
            self.1.filter(|_| kind == ServiceKind::Search)
        }
    }

    /// A turn whose machine has no SearXNG of its own, the web search switched on
    /// (`switched`) or off, and AI-Router saying `says` of its search.
    fn through_switched(router: Arc<FakeSearch>, says: Option<bool>, switched: bool) -> ChatContext {
        let deployment = FixedDeployment { search: SearchConfig { enabled: switched, ..SearchConfig::default() }, ..FixedDeployment::default() };
        ChatContext { chat: Arc::new(ChatState::new(Arc::new(deployment.clone()))), liveness: Arc::new(RouterSays(deployment, says)), router_search: Some(router), ..crate::testing::test_chat().context }
    }

    fn through(router: Arc<FakeSearch>, says: Option<bool>) -> ChatContext {
        through_switched(router, says, true)
    }

    /// Without a SearXNG of the machine's, the search goes through AI-Router when
    /// AI-Router says the turn's token may use it: the model's words as one line,
    /// the count, the categories one name each, the time; the page and the
    /// safe-search are not AI-Router's. What AI-Router refuses is its code alone.
    /// Where AI-Router says no, there is no search, and the tool is not offered.
    #[tokio::test]
    async fn a_search_goes_through_ai_router_when_it_says_so() {
        let router = Arc::new(FakeSearch::default());
        let state = through(router.clone(), Some(true));
        let args = json!({"query": "灯台\n の歴史", "categories": "general, images", "max_results": 2, "time_range": "day", "page": 3, "safesearch": 2});
        let result = run_web_search(&state, &args, "c1", 0, None).await.unwrap();
        assert!(result.content.contains("https://example.com/a") && result.content.contains("灯台"), "{}", result.content);
        let asked = router.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1, "the pictures were asked for already: {asked:?}");
        assert_eq!(asked[0], SearchRequest { query: "灯台 の歴史".into(), count: Some(2), categories: vec!["general".into(), "images".into()], time_range: Some("day".into()), ..SearchRequest::default() });
        assert_eq!(result.raw.unwrap()["images"][0]["thumbnail_url"], "https://example.com/t.jpg");

        let refused = Arc::new(FakeSearch { refusal: Some("rate_limited"), ..FakeSearch::default() });
        let error = run_web_search(&through(refused, Some(true)), &json!({"query": "q"}), "c1", 0, None).await.unwrap_err();
        assert_eq!(error, "web search failed: AI-Router answered rate_limited");

        for says in [None, Some(false)] {
            let state = through(Arc::new(FakeSearch::default()), says);
            assert_eq!(run_web_search(&state, &json!({"query": "q"}), "c1", 0, None).await.unwrap_err(), "web search is turned off");
            let settings = TurnSettings::default();
            assert!(Tool::WebSearch.refusal(&Offer::new(&settings, state.liveness.as_ref(), &[])).is_some(), "{says:?}: not offered");
        }
        // The operator's switch off: no search, though AI-Router would.
        let switched_off = through_switched(Arc::new(FakeSearch::default()), Some(true), false);
        assert_eq!(run_web_search(&switched_off, &json!({"query": "q"}), "c1", 0, None).await.unwrap_err(), "web search is turned off");
        let settings = TurnSettings::default();
        assert!(Tool::WebSearch.refusal(&Offer::new(&settings, switched_off.liveness.as_ref(), &[])).is_some(), "switched off: not offered");
        let offer = Offer::new(&settings, state.liveness.as_ref(), &[]);
        assert!(Tool::WebSearch.refusal(&offer).is_none());
        let definition = (Tool::WebSearch.spec().definition)(&offer);
        assert!(definition.parameters["properties"].get("page").is_none() && definition.parameters["properties"].get("safesearch").is_none());
        let direct = AllUp { deployment: FixedDeployment { search: SearchConfig { enabled: true, url: "http://127.0.0.1:1".into(), ..SearchConfig::default() }, ..FixedDeployment::default() } };
        let definition = (Tool::WebSearch.spec().definition)(&Offer::new(&settings, &direct, &[]));
        assert!(definition.parameters["properties"].get("page").is_some(), "the machine's SearXNG reads pages");
    }

    /// A SearXNG that answers every search with one result, on an ephemeral
    /// port. It serves under `/hidden/search`, the path the test puts in
    /// SEARXNG_URL.
    async fn searxng_stub() -> String {
        let app = axum::Router::new().route(
            "/hidden/search",
            axum::routing::get(|| async {
                axum::Json(json!({"results": [{
                    "title": "公開ページ",
                    "url": "https://example.com/page",
                    "content": "本文"
                }]}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        address.to_string()
    }

    /// SE-76: a successful search wrote "Search URL: <SEARXNG_URL>/search"
    /// into its summary, and the same value into its structured results. The
    /// summary is the tool message the model gets (and its provider), and,
    /// for an approved card, the context in the response a non-admin user
    /// receives. An admin who put credentials, a secret path or an internal
    /// host name in SEARXNG_URL had it handed to every user and the model,
    /// where SR-24 and SC-50 keep it from them.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_successful_search_does_not_hand_out_the_searxng_address() {
        let address = searxng_stub().await;
        // The machine says where the search is: with credentials and a secret path.
        let deployment = FixedDeployment { search: SearchConfig { enabled: true, url: format!("http://u:p@{address}/hidden"), ..SearchConfig::default() }, ..FixedDeployment::default() };
        let state = ChatContext { chat: Arc::new(ChatState::new(Arc::new(deployment.clone()))), liveness: Arc::new(AllUp { deployment }), ..crate::testing::test_chat().context };
        let args = json!({"query": "q"});
        let result = run_web_search(&state, &args, "call-1", 0, None).await;
        let card = crate::approval::execute_web_search_operation(
            &state,
            &json!({"kind": "web_search", "arguments": {"tool": "web_search", "arguments": args}}),
        )
        .await;

        let result = result.unwrap();
        assert!(result.content.contains("https://example.com/page"), "{}", result.content);
        let message = crate::prompt::tool_result_message(&result, &ChatSessionState::default());
        let card = card.unwrap();
        for (what, text) in [
            ("content", result.content.clone()),
            ("tool message", message.to_string()),
            ("raw", result.raw.clone().unwrap().to_string()),
            ("operation_result", result.operation_result.clone().unwrap().to_string()),
            ("card response", card.to_string()),
        ] {
            for secret in ["u:p@", "/hidden", "127.0.0.1", "Search URL", "search_url"] {
                assert!(!text.contains(secret), "{what} has {secret}: {text}");
            }
        }
    }

    /// chat-ui-feedback-2026-10-29.md U7: a thumbnail is fetched (following
    /// a redirect), made again as WebP and filed under the turn's message;
    /// one that is not a picture, or has no URL, gets no `thumbnail_id`.
    #[tokio::test]
    async fn the_thumbnails_are_fetched_made_again_and_filed() {
        use axum::routing::get;
        let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR a picture".to_vec();
        let app = axum::Router::new()
            .route("/a.png", get(move || async move { ([("Content-Type", "text/html")], png) }))
            .route("/r", get(|| async { (axum::http::StatusCode::FOUND, [("Location", "/a.png")]) }))
            .route("/x", get(|| async { ([("Content-Type", "image/png")], "<html>not a picture</html>") }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let base = format!("http://{address}");

        let chat = test_chat_with_images();
        let state = chat.context.clone();
        let turn = TurnRecord { session_id: "s1".to_string(), assistant_message_id: "m1".to_string() };
        let egress = state
            .clients
            .egress_with(ai_chat_base::egress_proxy::EgressPolicy::custom(vec![address.port()], |ip| ip.is_loopback()))
            .await
            .unwrap();
        fn any_url(raw: &str) -> Result<url::Url, String> {
            url::Url::parse(raw).map_err(|error| error.to_string())
        }
        let mut images = vec![
            json!({"title": "a", "thumbnail_url": format!("{base}/a.png")}),
            json!({"title": "moved", "image_url": format!("{base}/r"), "thumbnail_url": ""}),
            json!({"title": "html", "thumbnail_url": format!("{base}/x")}),
            json!({"title": "none"}),
        ];
        attach_thumbnails(&state, &turn, &mut images, &egress, any_url).await;

        for image in &images[..2] {
            let id = image["thumbnail_id"].as_str().unwrap_or_else(|| panic!("{image}"));
            // Filed under the turn's message, as what the converter made.
            assert!(chat.files.bytes_of("s1", id).is_some(), "{image}");
        }
        assert!(images[2].get("thumbnail_id").is_none(), "{}", images[2]);
        assert!(images[3].get("thumbnail_id").is_none());
    }
}
