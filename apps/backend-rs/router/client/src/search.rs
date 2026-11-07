//! The web search (`POST /v1/search`, ai-router-web-search-2026-11-07.md section 1):
//! what a search asks for and what it answers, as the router reads and writes
//! them. The router asks the SearXNG of its machine and answers the results;
//! it does not go to the addresses in them (not the pages, not the thumbnails).
//! A caller that shows a thumbnail fetches it itself.

use crate::client::{CallOptions, RouterClient};
use crate::error::Result;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// How long a search is waited for: past the router's own limit for one
/// (`[search] timeout_seconds`, 20 seconds by default).
const SEARCH_TIMEOUT: Duration = Duration::from_secs(120);

/// What a search asks for. The router checks each field and refuses what it
/// does not take with a code (`query_too_long`, `invalid_count`, ...); a
/// field it does not know is refused too (`invalid_json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    /// The words searched for: at most 512 characters.
    pub query: String,
    /// How many results: 1 to 20, 10 when not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// SearXNG's language: `all`, `auto`, or a code such as `ja` or `en-US`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// SearXNG's categories (`general`, `images`, `videos`, `news`, `map`,
    /// `music`, `it`, `science`, `files`, `social media`); none: SearXNG's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    /// `day`, `month` or `year`; none: any time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_range: Option<String>,
    /// Only results on these domains (`example.com` takes its subdomains too,
    /// `example.com/blog` the pages under that path). Not with `blocked_domains`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_domains: Option<Vec<String>>,
    /// No results on these domains, read the same way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_domains: Option<Vec<String>>,
    /// The class (`interactive`, `user_job`, `batch`); none: `X-AI-Priority`, then
    /// the token's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
}

impl SearchRequest {
    pub fn new(query: &str) -> Self {
        Self { query: query.to_string(), ..Self::default() }
    }
}

/// One result, as SearXNG found it, its text tidied (no markup).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResult {
    pub title: String,
    /// The page: an absolute `http` or `https` address.
    pub url: String,
    /// A few lines of the page, as the engine gave them; may be empty.
    #[serde(default)]
    pub snippet: String,
    /// The engines that found it (`google, bing`); may be empty.
    #[serde(default)]
    pub engine: String,
    /// When the page says it was published, as SearXNG gives it (ISO 8601).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    /// A small picture of it (the results of `images`, and some videos and news).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    /// The picture itself, for the results of `images`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
}

/// What `POST /v1/search` answers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchAnswer {
    pub results: Vec<SearchResult>,
}

impl RouterClient {
    /// Search the web through the router's SearXNG. Empty when nothing was
    /// found; [`crate::Error::Status`] with `not_configured` when the router
    /// has no SearXNG, `unavailable` when it did not answer.
    pub async fn search(&self, request: &SearchRequest, options: &CallOptions) -> Result<Vec<SearchResult>> {
        let answer: SearchAnswer = self.call(options.apply(self.request(Method::POST, "/v1/search").json(request)), SEARCH_TIMEOUT).await?;
        Ok(answer.results)
    }
}
