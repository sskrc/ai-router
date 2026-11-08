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

/// A short answer SearXNG gives the words itself (a sum, a definition, an
/// engine's instant answer), its text tidied.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchInstantAnswer {
    pub text: String,
    /// Where it comes from, when it says: an absolute `http` or `https` address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// What an encyclopedia says of the words (SearXNG's infobox: Wikipedia,
/// Wikidata and the like), its text tidied.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchInfobox {
    /// What it is about; may be empty.
    #[serde(default)]
    pub title: String,
    /// A few lines of it; may be empty (not both).
    #[serde(default)]
    pub content: String,
    /// Its page, when it gives one: an absolute `http` or `https` address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// What `POST /v1/search` answers: the results, and what SearXNG said of the
/// words besides them. Those are left out when SearXNG said none, so the
/// answer to a search without them is `{"results": [...]}` as before they were
/// added, and that reads as one with none (ai-router-web-search-w9-2026-11-08.md).
/// A field this does not know is read past, not refused.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchAnswer {
    pub results: Vec<SearchResult>,
    /// SearXNG's short answers to the words: at most 3.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<SearchInstantAnswer>,
    /// SearXNG's infoboxes: at most 3.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub infoboxes: Vec<SearchInfobox>,
    /// Other words to search for, as SearXNG's engines suggest them: at most 5.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
}

impl RouterClient {
    /// Search the web through the router's SearXNG: its results alone
    /// ([`RouterClient::search_answer`] has what SearXNG says besides them).
    /// Empty when nothing was found; [`crate::Error::Status`] with
    /// `not_configured` when the router has no SearXNG, `unavailable` when it
    /// did not answer.
    pub async fn search(&self, request: &SearchRequest, options: &CallOptions) -> Result<Vec<SearchResult>> {
        Ok(self.search_answer(request, options).await?.results)
    }

    /// Search the web through the router's SearXNG: the results, and SearXNG's
    /// answers, infoboxes and suggestions. Fails as [`RouterClient::search`] does.
    pub async fn search_answer(&self, request: &SearchRequest, options: &CallOptions) -> Result<SearchAnswer> {
        self.call(options.apply(self.request(Method::POST, "/v1/search").json(request)), SEARCH_TIMEOUT).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The answer of a router that says nothing besides the results (one from
    /// before they were added, or a search SearXNG said nothing more of) reads
    /// as one with none, and is written back the same; a field this does not
    /// know is read past (a router newer than the client).
    #[test]
    fn an_answer_without_what_searxng_says_besides_reads_and_writes_as_before() {
        let before = json!({"results": [{"title": "Rust", "url": "https://www.rust-lang.org/", "snippet": "", "engine": "google"}]});
        let read: SearchAnswer = serde_json::from_value(before.clone()).unwrap();
        assert_eq!((read.results.len(), read.answers.len(), read.infoboxes.len(), read.suggestions.len()), (1, 0, 0, 0));
        assert_eq!(serde_json::to_value(&read).unwrap(), before, "nothing besides is not written");
        assert_eq!(serde_json::to_value(SearchAnswer::default()).unwrap(), json!({"results": []}));

        let newer = json!({"results": [], "answers": [{"text": "4", "source": "calculator"}], "infoboxes": [{"content": "lines", "image": "x"}],
                           "suggestions": ["rust lang"], "corrections": ["rust"]});
        let read: SearchAnswer = serde_json::from_value(newer).unwrap();
        assert_eq!(read.answers, [SearchInstantAnswer { text: "4".to_string(), url: None }]);
        assert_eq!(read.infoboxes, [SearchInfobox { content: "lines".to_string(), ..SearchInfobox::default() }]);
        assert_eq!(read.suggestions, ["rust lang"]);
    }
}
