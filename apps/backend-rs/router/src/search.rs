//! The web search (`search`, ai-router-web-search-2026-11-07.md section 1):
//! `POST /v1/search`, the router's own API, and [`search_for`], which the
//! route calls, and [`search_in_chat`], which the compatible API's server tool
//! `web_search` calls (`web_search`, section 2).
//!
//! The router passes the words to the SearXNG of the configuration
//! (`[search] searxng_url`) and answers what it found: a title, an address, a
//! few lines, the engines, a date, a picture's address; and what SearXNG says
//! of the words besides (its answers, infoboxes and suggestions,
//! ai-router-web-search-w9-2026-11-08.md). It never goes to an
//! address of the results (not the page, not the thumbnail): the one place it
//! reaches is that SearXNG, so a search a model wrote cannot point the router
//! at the machine's network. A caller that shows a thumbnail fetches it itself.
//!
//! The words and the results are the caller's. They are not written to the
//! log, to an error, to the liveness register or to anything kept: a failure
//! says what failed (SearXNG not reached, its status), never what was asked or
//! found.
//!
//! There is no row: the search is the machine's, like the upscaler, and uses no
//! GPU, so it waits for nothing of the arbiter. A call is held to the token's
//! policy (`services`), its running calls of the class and its minute
//! (`calls::admit_rowless`). Whether SearXNG answers is asked by the liveness
//! round (`/healthz`) and told in `GET /v1/capabilities`.

use crate::api::{ApiError, AppState, Principal};
use crate::calls::admit_rowless;
use crate::chat_request::invalid;
use crate::completion::refused;
use crate::config::SearchConfig;
use crate::liveness::Reach;
use crate::policy::ServiceKind;
use crate::tokens::TokenRecord;
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_client::extensions::{self, class_name};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;
use tokio::time::Instant;

mod searxng;

pub use ai_router_client::search::{SearchAnswer, SearchRequest, SearchResult};

/// The name the liveness round gives the SearXNG in its register: not a
/// service of the endpoint table, so no row is ever taken for it.
pub const LIVENESS_NAME: &str = "searxng";
/// The longest search, in characters (after its spaces are made single).
pub const QUERY_MAX_CHARS: usize = 512;
/// How many results a search answers when it does not say, and the most it may ask for.
pub const COUNT_DEFAULT: usize = 10;
pub const COUNT_MAX: usize = 20;
/// The most domains one list may name, and the longest one.
pub const DOMAINS_MAX: usize = 64;
const DOMAIN_MAX_CHARS: usize = 255;
/// SearXNG's categories in its default settings (`categories_as_tabs`).
pub const CATEGORIES: [&str; 10] = ["general", "images", "videos", "news", "map", "music", "it", "science", "files", "social media"];
/// The time ranges SearXNG takes.
pub const TIME_RANGES: [&str; 3] = ["day", "month", "year"];
/// The most pages of SearXNG's answer read to fill the count after the domains are kept to.
const PAGES_MAX: u32 = 3;
/// The largest body of `POST /v1/search`: the words, and two lists of domains.
pub const MAX_BODY_BYTES: usize = 1 << 16;
/// What the router says it is to SearXNG.
const USER_AGENT: &str = concat!("ai-router/", env!("CARGO_PKG_VERSION"));

/// The machine's SearXNG, as the router asks it.
#[derive(Clone)]
pub struct Search {
    /// Where its paths start, without the last `/` (`Config::parse` tidied it).
    url: String,
    /// What one search may take, its pages together.
    timeout: Duration,
    /// The client of the services that are not AI services (`Clients::support`):
    /// no token, no redirect followed.
    client: reqwest::Client,
}

impl std::fmt::Debug for Search {
    // The URL is the operator's and may carry a password: not printed.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Search").field("timeout", &self.timeout).finish_non_exhaustive()
    }
}

/// SearXNG gave no answer to a search: what the caller is told (`unavailable`).
/// Why is in the log, said by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

impl Search {
    /// The search `config` names, asked through `client`; none without a SearXNG.
    pub fn of(config: &SearchConfig, client: reqwest::Client) -> Option<Self> {
        let url = config.searxng_url.as_deref()?.trim().trim_end_matches('/');
        (!url.is_empty()).then(|| Self { url: url.to_string(), timeout: config.timeout(), client })
    }

    /// Where SearXNG answers: the liveness register's key, and nothing a caller sees.
    pub(crate) fn url(&self) -> &str {
        &self.url
    }

    /// Search for `query`: SearXNG's pages, read and tidied, each address once,
    /// kept to the query's domains, until the count is filled, there are no more
    /// results, [`PAGES_MAX`] pages were read or the time is up. A page after the
    /// first that fails ends the search with what was found before it. What
    /// SearXNG says of the words besides its results is the first page's
    /// ([`besides`]): the engines and plugins that say it answer no other page.
    pub async fn run(&self, query: &Query) -> Result<SearchAnswer, Unavailable> {
        let deadline = Instant::now() + self.timeout;
        let categories = query.categories.join(",");
        let mut found = SearchAnswer::default();
        let mut seen: HashSet<String> = HashSet::new();
        for page in 1..=PAGES_MAX {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let asked = searxng::Page { query: &query.words, categories: &categories, language: query.language.as_deref().unwrap_or(""), time_range: query.time_range.unwrap_or(""), page };
            let answer = match searxng::search_payload(&self.client, &self.url, USER_AGENT, &asked, left).await {
                Ok(answer) => answer,
                Err(failure) => {
                    failure.log(page);
                    if page == 1 {
                        return Err(Unavailable);
                    }
                    break;
                }
            };
            if page == 1 {
                besides(&answer, &query.domains, &mut found);
            }
            let results = list(&answer, "results");
            if results.is_empty() {
                // Nothing found while engines failed is not "there is nothing": the engines did not look.
                // An answer or an infobox is something found; other words to search for are not.
                let silent = list(&answer, "unresponsive_engines").len();
                if page == 1 && silent > 0 && found.answers.is_empty() && found.infoboxes.is_empty() {
                    tracing::warn!(engines = silent, "SearXNG found nothing for a search and some of its engines did not answer");
                    return Err(Unavailable);
                }
                break;
            }
            for result in results.iter().filter_map(searxng::result_of) {
                if !seen.insert(result.url.clone()) || !query.domains.admit(&result.url) {
                    continue;
                }
                found.results.push(result);
                if found.results.len() == query.count {
                    return Ok(found);
                }
            }
        }
        Ok(found)
    }

    /// Whether SearXNG answers its `/healthz`, for the liveness round: up when it
    /// says OK, down otherwise (the reason without the address).
    pub async fn probe(&self, timeout: Duration) -> (Reach, Option<String>) {
        let request = self.client.get(format!("{}/healthz", self.url)).header(reqwest::header::USER_AGENT, USER_AGENT).timeout(timeout);
        match request.send().await {
            Ok(response) if response.status().is_success() => (Reach::Up, None),
            Ok(response) => (Reach::Down, Some(format!("HTTP {}", response.status()))),
            Err(error) => (Reach::Down, Some(error.without_url().to_string())),
        }
    }
}

/// The list `key` of a page of SearXNG's answer; empty when it is not a list.
fn list<'a>(answer: &'a Value, key: &str) -> &'a [Value] {
    answer.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

/// What SearXNG says of the words besides its results, from `answer` (a page
/// of its answer) into `found`: its answers, infoboxes and suggestions, read
/// and tidied, the first few of each. An answer and an infobox are kept to the
/// search's domains by the address they give, as a result is; with
/// `allowed_domains`, one without an address is left out (it is not shown to be
/// on them). A suggestion is words, not a page, and is kept.
fn besides(answer: &Value, domains: &Domains, found: &mut SearchAnswer) {
    found.answers = list(answer, "answers").iter().filter_map(searxng::answer_of).filter(|item| domains.admit_from(item.url.as_deref())).take(searxng::ANSWERS_MAX).collect();
    found.infoboxes = list(answer, "infoboxes").iter().filter_map(searxng::infobox_of).filter(|item| domains.admit_from(item.url.as_deref())).take(searxng::INFOBOXES_MAX).collect();
    found.suggestions = list(answer, "suggestions").iter().filter_map(searxng::suggestion_of).take(searxng::SUGGESTIONS_MAX).collect();
}

/// A search, checked: what [`Search::run`] is given. Made by [`Query::of`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// The words, their spaces made single.
    words: String,
    count: usize,
    language: Option<String>,
    categories: Vec<&'static str>,
    time_range: Option<&'static str>,
    domains: Domains,
}

/// Which domains a search keeps to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Domains {
    Any,
    /// Only results on one of these.
    Only(Vec<Domain>),
    /// No result on any of these.
    Not(Vec<Domain>),
}

impl Domains {
    /// Whether the result at `url` is kept.
    fn admit(&self, url: &str) -> bool {
        let on = |domains: &[Domain]| url::Url::parse(url).is_ok_and(|url| domains.iter().any(|domain| domain.holds(&url)));
        match self {
            Domains::Any => true,
            Domains::Only(domains) => on(domains),
            Domains::Not(domains) => !on(domains),
        }
    }

    /// Whether what says it comes from `url` is kept, as a result at `url` is;
    /// what says nothing is kept unless the search keeps to some domains.
    fn admit_from(&self, url: Option<&str>) -> bool {
        match url {
            Some(url) => self.admit(url),
            None => !matches!(self, Domains::Only(_)),
        }
    }
}

/// A domain of a list: a host, which holds its subdomains, and maybe a path,
/// which holds the pages under it (`example.com/blog` holds
/// `docs.example.com/blog/post`, not `example.com/blogger`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domain {
    host: String,
    path: Option<String>,
}

impl Domain {
    /// `example.com` or `example.com/blog`: no scheme, port, user, query or
    /// wildcard. The host is read as a URL's (lower case, punycode).
    fn parse(entry: &str) -> Option<Self> {
        let entry = entry.trim();
        let plain = !entry.is_empty() && entry.chars().count() <= DOMAIN_MAX_CHARS && !entry.contains("://") && !entry.contains('*') && !entry.starts_with(['/', '.']);
        if !plain || entry.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return None;
        }
        let parsed = url::Url::parse(&format!("http://{entry}")).ok()?;
        let host = parsed.host_str()?.trim_end_matches('.');
        if host.is_empty() || parsed.port().is_some() || !parsed.username().is_empty() || parsed.password().is_some() || parsed.query().is_some() || parsed.fragment().is_some() {
            return None;
        }
        let path = parsed.path().trim_end_matches('/');
        Some(Self { host: host.to_string(), path: (!path.is_empty()).then(|| path.to_string()) })
    }

    fn holds(&self, url: &url::Url) -> bool {
        let Some(host) = url.host_str().map(|host| host.trim_end_matches('.')) else {
            return false;
        };
        let on_host = host == self.host || host.strip_suffix(self.host.as_str()).is_some_and(|rest| rest.ends_with('.'));
        let under = |path: &str| url.path() == path || url.path().strip_prefix(path).is_some_and(|rest| rest.starts_with('/'));
        on_host && self.path.as_deref().is_none_or(under)
    }
}

/// A language as SearXNG takes it: `all`, `auto`, or two or three letters and
/// maybe a region of two (`ja`, `en-US`), spelled as SearXNG spells them.
fn language_of(text: &str) -> Option<String> {
    let text = text.trim();
    if matches!(text, "all" | "auto") {
        return Some(text.to_string());
    }
    let (language, region) = match text.split_once('-') {
        Some((language, region)) => (language, Some(region)),
        None => (text, None),
    };
    let letters = |part: &str, sizes: std::ops::RangeInclusive<usize>| sizes.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphabetic());
    if !letters(language, 2..=3) || region.is_some_and(|region| !letters(region, 2..=2)) {
        return None;
    }
    Some(match region {
        Some(region) => format!("{}-{}", language.to_ascii_lowercase(), region.to_ascii_uppercase()),
        None => language.to_ascii_lowercase(),
    })
}

/// A list of domains: none when it is not given or empty.
fn domains_of(entries: Option<&Vec<String>>) -> Result<Option<Vec<Domain>>, &'static str> {
    let Some(entries) = entries.filter(|entries| !entries.is_empty()) else {
        return Ok(None);
    };
    if entries.len() > DOMAINS_MAX {
        return Err("invalid_domains");
    }
    entries.iter().map(|entry| Domain::parse(entry).ok_or("invalid_domains")).collect::<Result<Vec<_>, _>>().map(Some)
}

impl Domains {
    /// The domains a search keeps to, from its two lists (`allowed_domains`,
    /// `blocked_domains`), or the code of what is wrong with them: one that is no
    /// domain (`invalid_domains`), both lists (`conflicting_domains`). The search's
    /// own check, and the compatible API's for a `web_search` it is told of.
    pub fn of(allowed: Option<&Vec<String>>, blocked: Option<&Vec<String>>) -> Result<Self, &'static str> {
        Ok(match (domains_of(allowed)?, domains_of(blocked)?) {
            (Some(_), Some(_)) => return Err("conflicting_domains"),
            (Some(only), None) => Domains::Only(only),
            (None, Some(not)) => Domains::Not(not),
            (None, None) => Domains::Any,
        })
    }
}

impl Query {
    /// The search `request` asks for, or the code of what is wrong with it
    /// (the caller answers it as a 400).
    pub fn of(request: &SearchRequest) -> Result<Self, &'static str> {
        if request.query.chars().any(|ch| ch.is_control() && !ch.is_whitespace()) {
            return Err("invalid_query");
        }
        let words = request.query.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() {
            return Err("invalid_query");
        }
        if words.chars().count() > QUERY_MAX_CHARS {
            return Err("query_too_long");
        }
        let count = match request.count {
            None => COUNT_DEFAULT,
            Some(count) if (1..=COUNT_MAX as u32).contains(&count) => count as usize,
            Some(_) => return Err("invalid_count"),
        };
        let language = match request.language.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
            Some(text) => Some(language_of(text).ok_or("invalid_language")?),
            None => None,
        };
        let mut categories: Vec<&'static str> = Vec::new();
        for asked in &request.categories {
            let asked = asked.trim().to_ascii_lowercase();
            let known = CATEGORIES.into_iter().find(|category| *category == asked).ok_or("invalid_categories")?;
            if !categories.contains(&known) {
                categories.push(known);
            }
        }
        let time_range = match request.time_range.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
            Some(text) => Some(TIME_RANGES.into_iter().find(|range| range.eq_ignore_ascii_case(text)).ok_or("invalid_time_range")?),
            None => None,
        };
        let domains = Domains::of(request.allowed_domains.as_ref(), request.blocked_domains.as_ref())?;
        Ok(Self { words, count, language, categories, time_range, domains })
    }
}

fn unavailable() -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable").retry_after(5)
}

/// A search of the token's, from the policy to the results: what `POST /v1/search`
/// answers, as a call of its own (the compatible API's server tool searches
/// inside its chat, [`search_in_chat`]). The class it was served in comes back
/// with the answer.
///
/// In order: the token's policy lists `search` (403 `service_not_allowed`), this
/// machine has a SearXNG (503 `not_configured`), the request is one the router
/// takes (400 with its code), the token's limits ([`admit_rowless`], 429), the
/// liveness round did not find SearXNG down and SearXNG answered (503
/// `unavailable`).
pub async fn search_for(state: &AppState, token: &TokenRecord, headers: &HeaderMap, request: &SearchRequest) -> Result<(LeaseClass, SearchAnswer), ApiError> {
    let search = offered(state, token)?;
    let query = Query::of(request).map_err(invalid)?;
    let (class, _permit) = admit_rowless(state, token, headers, ServiceKind::Search, request.priority.as_deref())?;
    Ok((class, run_unless_down(state, search, &query).await?))
}

/// A search a request of the compatible API makes for its model (the server
/// tool it declared, `web_search`): as [`search_for`], but the request is a chat
/// the token already has running in its class, so the search takes no second
/// place among them (a token allowed one at a time could never search). It is
/// counted against the token's minute, and its class and window are the chat's:
/// `priority` and the request's headers are not read. The results alone: an
/// Anthropic `web_search_tool_result` has no place for what SearXNG says
/// besides them.
pub async fn search_in_chat(state: &AppState, token: &TokenRecord, request: &SearchRequest) -> Result<Vec<SearchResult>, ApiError> {
    let search = offered(state, token)?;
    let query = Query::of(request).map_err(invalid)?;
    state.serving.limits.check_rate(&token.id, token.policy.rate_per_minute).map_err(refused)?;
    Ok(run_unless_down(state, search, &query).await?.results)
}

/// `query` asked of SearXNG, unless the liveness round found it down.
async fn run_unless_down(state: &AppState, search: &Search, query: &Query) -> Result<SearchAnswer, ApiError> {
    if state.liveness.search_reach() == Reach::Down {
        return Err(unavailable());
    }
    search.run(query).await.map_err(|Unavailable| unavailable())
}

/// The machine's search, when the token may use it: what does not depend on the request.
fn offered<'a>(state: &'a AppState, token: &TokenRecord) -> Result<&'a Search, ApiError> {
    if !token.policy.allows_service(ServiceKind::Search) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    state.serving.search.as_ref().ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "not_configured"))
}

/// `POST /v1/search`: `{"results": [...]}`, with `answers`, `infoboxes` and
/// `suggestions` when SearXNG said any, and the class it was served in (`X-AI-Class`).
pub async fn search(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    // The policy and the machine are told before the body is read.
    offered(&state, &token)?;
    let request: SearchRequest = serde_json::from_slice(&body).map_err(|_| invalid("invalid_json"))?;
    let (class, answer) = search_for(&state, &token, &headers, &request).await?;
    let mut response = Json(answer).into_response();
    response.headers_mut().insert(extensions::CLASS, HeaderValue::from_static(class_name(class)));
    Ok(response)
}

#[cfg(test)]
mod tests;
