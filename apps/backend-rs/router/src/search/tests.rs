//! The web search over HTTP, against a SearXNG made in the tests.

use super::LIVENESS_NAME;
use crate::liveness::Reach;
use crate::testing::{search_at, Answer, Env, Logs, Searxng};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

/// A token that may search, with room to.
const SEARCHER: &str = r#"{"services": ["search"], "concurrency": {"interactive": 50, "user_job": 50, "batch": 50}, "rate_per_minute": 100000}"#;

fn env_with(url: &str) -> Env {
    let search = search_at(url);
    Env::configured(json!([]), move |serving| serving.search = search)
}

async fn ask(env: &Env, token: &str, body: Value) -> Answer {
    env.post_json(token, "/v1/search", &[], body).await
}

fn urls(answer: &Answer) -> Vec<String> {
    answer.json()["results"].as_array().unwrap_or_else(|| panic!("{}", answer.text())).iter().map(|result| result["url"].as_str().unwrap().to_string()).collect()
}

/// A result on `host` at `/page/<n>`.
fn result(host: &str, n: usize) -> Value {
    json!({"title": format!("Page {n}"), "url": format!("https://{host}/page/{n}"), "content": format!("lines of {n}"), "engine": "google"})
}

/// The words go to SearXNG as written (their spaces made single) with
/// `format=json`, and what it found comes back tidied: no markup, the engines
/// joined, the date, a picture's addresses; a result without an address is
/// left out. The router goes to none of the addresses.
#[tokio::test]
async fn a_search_answers_what_searxng_found() {
    let searxng = Searxng::start().await;
    let at = &searxng.url;
    searxng.answers(vec![json!({"query": "rust cargo", "results": [
        {"title": "<b>Rust</b> &amp; Cargo", "url": format!("{at}/page/1"), "content": "The <em>book</em>\n of  Cargo", "engines": ["google", "bing"], "publishedDate": "2026-11-01T00:00:00", "score": 3.0},
        {"title": "A picture", "url": format!("{at}/page/2"), "img_src": format!("{at}/image/2.png"), "thumbnail_src": format!("{at}/thumb/2.png"), "engine": "bing images", "category": "images"},
        {"title": "no address", "content": "dropped"}
    ], "answers": [], "infoboxes": [], "unresponsive_engines": []})]);
    let env = env_with(at);
    let token = env.token("app", SEARCHER);
    let answer = ask(&env, &token, json!({"query": "  rust \n  cargo "})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.header("x-ai-class").as_deref(), Some("interactive"));
    assert_eq!(
        answer.json(),
        json!({"results": [
            {"title": "Rust & Cargo", "url": format!("{at}/page/1"), "snippet": "The book of Cargo", "engine": "google, bing", "published": "2026-11-01T00:00:00"},
            {"title": "A picture", "url": format!("{at}/page/2"), "snippet": "", "engine": "bing images", "thumbnail_url": format!("{at}/thumb/2.png"), "image_url": format!("{at}/image/2.png")}
        ]})
    );
    let asked = searxng.asked();
    assert_eq!(asked.len(), 2, "two results of ten: the next page was asked too, and had none");
    assert_eq!(asked[0], HashMap::from([("q".to_string(), "rust cargo".to_string()), ("format".to_string(), "json".to_string()), ("pageno".to_string(), "1".to_string())]));
    assert_eq!(asked[1]["pageno"], "2");
    assert!(searxng.seen.elsewhere.lock().is_empty(), "the router went to an address of the results: {:?}", searxng.seen.elsewhere.lock());

    // Nothing found is an empty list.
    searxng.answers(vec![json!({"results": [], "unresponsive_engines": []})]);
    let none = ask(&env, &token, json!({"query": "nothing"})).await;
    assert_eq!((none.status, none.json()), (StatusCode::OK, json!({"results": []})));
}

/// What SearXNG says of the words besides its results (in the shape the
/// pinned version writes: an answer is an object with `answer`, an infobox's
/// title is `infobox`) comes with them, tidied as a result is (no markup, no
/// control character), the first few of each, each cut to its length; an
/// address only when it is one. It is the first page's. Without any, or with
/// lists that are not SearXNG's, the answer is the results alone, as before
/// they were added (ai-router-web-search-w9-2026-11-08.md).
#[tokio::test]
async fn what_searxng_says_besides_the_results_comes_with_them() {
    let searxng = Searxng::start().await;
    let at = &searxng.url;
    searxng.answers(vec![
        json!({"query": "rust", "results": [result("example.com", 1)],
            "answers": [
                {"url": format!("{at}/wiki/Rust"), "engine": "duckduckgo", "parsed_url": ["http", "x", "/wiki/Rust", "", "", ""], "template": "answer/legacy.html", "answer": "<b>Rust</b> is a\n language &amp; more"},
                {"url": null, "engine": "wttr", "template": "answer/weather.html", "current": {"temperature": "12"}, "forecasts": []},
                "an\u{1b}[31m answer of an older SearXNG",
                {"answer": "x".repeat(300), "url": "javascript:alert(1)"},
                {"answer": "a fourth"}
            ],
            "infoboxes": [
                {"infobox": "Rust (programming language)", "id": format!("{at}/wiki/Rust_(programming_language)"), "title": "", "url": null,
                 "content": "<p>Rust is a <b>general-purpose</b>\u{7} language</p>", "img_src": format!("{at}/rust.png"),
                 "urls": [{"title": "Wikipedia", "url": format!("{at}/wiki/Rust_(programming_language)")}], "attributes": [], "engine": "wikipedia", "engines": ["wikipedia"]},
                {"infobox": "錆", "content": "rust", "urls": [{"title": "Jisho.org", "url": "not an address"}, {"title": "Jisho.org", "url": "https://jisho.org/word/錆"}]},
                {"infobox": "", "content": ""},
                {"infobox": "t".repeat(130), "content": "a model ".repeat(50), "id": "Q12345"},
                {"infobox": "a fourth", "content": "x"}
            ],
            "suggestions": ["rust lang", "<i>rust</i>\u{0} game", "", 3, null, "s".repeat(200), "s5", "s6", "s7"],
            "corrections": ["rust"], "unresponsive_engines": []}),
        json!({"results": [result("example.com", 2)], "answers": [{"answer": "of the second page"}], "infoboxes": [{"infobox": "second", "content": "page"}], "suggestions": ["second page"]}),
    ]);
    let env = env_with(at);
    let token = env.token("app", SEARCHER);
    let answer = ask(&env, &token, json!({"query": "rust", "count": 2})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let body = answer.json();
    assert_eq!(urls(&answer), ["https://example.com/page/1", "https://example.com/page/2"], "the second page was read for the results");
    assert_eq!(
        body["answers"],
        json!([
            {"text": "Rust is a language & more", "url": format!("{at}/wiki/Rust")},
            {"text": "an [31m answer of an older SearXNG"},
            {"text": "x".repeat(240)}
        ]),
        "a weather has no text; the fourth is past three"
    );
    let infoboxes = body["infoboxes"].as_array().unwrap();
    assert_eq!(infoboxes.len(), 3, "an empty one is left out; the fourth is past three: {infoboxes:?}");
    assert_eq!(infoboxes[0], json!({"title": "Rust (programming language)", "content": "Rust is a general-purpose language", "url": format!("{at}/wiki/Rust_(programming_language)")}));
    assert_eq!(infoboxes[1], json!({"title": "錆", "content": "rust", "url": "https://jisho.org/word/錆"}), "the first address of its links");
    assert_eq!((infoboxes[2]["title"].as_str().unwrap().chars().count(), infoboxes[2]["content"].as_str().unwrap().chars().count()), (120, 220));
    assert_eq!(infoboxes[2].get("url"), None, "an id that is no address is not one");
    assert_eq!(body["suggestions"], json!(["rust lang", "rust game", "s".repeat(160), "s5", "s6"]));
    let mut fields: Vec<&String> = body.as_object().unwrap().keys().collect();
    fields.sort();
    assert_eq!(fields, ["answers", "infoboxes", "results", "suggestions"], "no corrections");
    let text = answer.text();
    assert!(!text.contains("second"), "the first page's alone: {text}");
    assert!(!text.chars().any(|ch| ch.is_control()) && !text.contains("\\u00") && !text.contains('<'), "no control character, no markup: {text}");
    assert!(searxng.seen.elsewhere.lock().is_empty(), "the router went to an address: {:?}", searxng.seen.elsewhere.lock());

    // None of them, or lists that are not SearXNG's: the results alone, as before.
    for besides in [json!({}), json!({"answers": [], "infoboxes": [], "suggestions": []}), json!({"answers": "x", "infoboxes": {"infobox": "x"}, "suggestions": [null, {}, ["x"], 1]})] {
        let mut page = json!({"results": [result("example.com", 1)]});
        page.as_object_mut().unwrap().extend(besides.as_object().unwrap().clone());
        searxng.answers(vec![page]);
        let alone = ask(&env, &token, json!({"query": "q", "count": 1})).await;
        assert_eq!(alone.json(), json!({"results": [{"title": "Page 1", "url": "https://example.com/page/1", "snippet": "lines of 1", "engine": "google"}]}), "{besides}");
    }
}

/// An answer and an infobox are kept to the domains by the address they give,
/// as a result is; with `allowed_domains`, one that gives none is left out. A
/// suggestion is words, and is kept. An answer or an infobox is something
/// found: with one, a search whose engines did not all answer is answered.
#[tokio::test]
async fn what_searxng_says_besides_is_kept_to_the_domains() {
    let searxng = Searxng::start().await;
    searxng.answers(vec![json!({"results": [{"title": "d", "url": "https://docs.rs/a"}],
        "answers": [{"answer": "on docs", "url": "https://docs.rs/x"}, {"answer": "computed"}, {"answer": "elsewhere", "url": "https://en.wikipedia.org/a"}],
        "infoboxes": [{"infobox": "W", "id": "https://en.wikipedia.org/wiki/W", "content": "c"}, {"infobox": "D", "urls": [{"url": "https://docs.rs/d"}]}, {"infobox": "N", "content": "no page"}],
        "suggestions": ["s"]})]);
    let env = env_with(&searxng.url);
    let token = env.token("app", SEARCHER);
    // The answers' texts, the infoboxes' titles and the suggestions.
    let said = |answer: &Answer| {
        let body = answer.json();
        let texts = |key: &str, field: &str| body[key].as_array().map(|items| items.iter().map(|item| item[field].clone()).collect::<Vec<_>>()).unwrap_or_default();
        json!([texts("answers", "text"), texts("infoboxes", "title"), body["suggestions"]])
    };
    let all = ask(&env, &token, json!({"query": "q", "count": 1})).await;
    assert_eq!(said(&all), json!([["on docs", "computed", "elsewhere"], ["W", "D", "N"], ["s"]]));
    let on = ask(&env, &token, json!({"query": "q", "count": 1, "allowed_domains": ["docs.rs"]})).await;
    assert_eq!(said(&on), json!([["on docs"], ["D"], ["s"]]));
    let off = ask(&env, &token, json!({"query": "q", "count": 1, "blocked_domains": ["wikipedia.org"]})).await;
    assert_eq!(said(&off), json!([["on docs", "computed"], ["D", "N"], ["s"]]));

    let silent = json!([["google", "CAPTCHA"]]);
    searxng.answers(vec![json!({"results": [], "infoboxes": [{"infobox": "W", "id": "https://en.wikipedia.org/wiki/W", "content": "c"}], "suggestions": ["s"], "unresponsive_engines": silent})]);
    let found = ask(&env, &token, json!({"query": "q"})).await;
    assert_eq!((found.status, said(&found)), (StatusCode::OK, json!([[], ["W"], ["s"]])), "an infobox was found: {}", found.text());
    assert_eq!(found.json()["results"], json!([]));
    assert_eq!(ask(&env, &token, json!({"query": "q", "allowed_domains": ["docs.rs"]})).await.code(), "unavailable", "nothing on the domains, and the engines did not look");
    searxng.answers(vec![json!({"results": [], "answers": [{"answer": "4"}], "unresponsive_engines": silent})]);
    assert_eq!(ask(&env, &token, json!({"query": "q"})).await.json()["answers"], json!([{"text": "4"}]));
    searxng.answers(vec![json!({"results": [], "suggestions": ["s"], "unresponsive_engines": silent})]);
    assert_eq!(ask(&env, &token, json!({"query": "q"})).await.code(), "unavailable", "other words to search for are not something found");
}

/// The count is 10 unless said, 1 to 20; a page that does not fill it is
/// followed by the next, up to three, each address once.
#[tokio::test]
async fn the_count_is_kept_to_and_filled_from_the_next_pages() {
    let searxng = Searxng::start().await;
    searxng.answers(vec![
        json!({"results": (1..=4).map(|n| result("a.example.com", n)).collect::<Vec<_>>()}),
        json!({"results": [result("a.example.com", 4), result("b.example.com", 5), result("b.example.com", 6), result("b.example.com", 7)]}),
        json!({"results": (8..=11).map(|n| result("c.example.com", n)).collect::<Vec<_>>()}),
        json!({"results": (12..=15).map(|n| result("d.example.com", n)).collect::<Vec<_>>()}),
    ]);
    let env = env_with(&searxng.url);
    let token = env.token("app", SEARCHER);
    let numbers = |answer: &Answer| urls(answer).iter().map(|url| url.rsplit('/').next().unwrap().parse::<usize>().unwrap()).collect::<Vec<_>>();

    let three = ask(&env, &token, json!({"query": "q", "count": 3})).await;
    assert_eq!(numbers(&three), [1, 2, 3]);
    assert_eq!(searxng.asked().len(), 1, "the first page had enough");

    let ten = ask(&env, &token, json!({"query": "q"})).await;
    assert_eq!(numbers(&ten), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], "the address the second page had again is once");
    assert_eq!(searxng.asked().len(), 1 + 3);

    let twenty = ask(&env, &token, json!({"query": "q", "count": 20})).await;
    assert_eq!(numbers(&twenty), (1..=11).collect::<Vec<_>>(), "three pages, and no more");
    assert_eq!(searxng.asked().iter().map(|asked| asked["pageno"].clone()).collect::<Vec<_>>()[4..], ["1", "2", "3"]);

    let before = searxng.asked().len();
    for count in [json!(0), json!(21), json!(-1), json!(2.5), json!("3")] {
        let refused = ask(&env, &token, json!({"query": "q", "count": count})).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{count}");
        assert!(["invalid_count", "invalid_json"].contains(&refused.code().as_str()), "{count}: {}", refused.code());
    }
    assert_eq!(ask(&env, &token, json!({"query": "q", "count": 21})).await.code(), "invalid_count");
    assert_eq!(searxng.asked().len(), before, "a refused search reaches nothing");
}

/// `allowed_domains` keeps the results on those domains (and their
/// subdomains; with a path, the pages under it), `blocked_domains` leaves them
/// out; the count is filled from the next pages after that. Both at once, or a
/// domain that is not one, is refused.
#[tokio::test]
async fn the_domains_are_kept_to() {
    let searxng = Searxng::start().await;
    let page = |urls: &[&str]| json!({"results": urls.iter().map(|url| json!({"title": url, "url": url})).collect::<Vec<_>>()});
    searxng.answers(vec![
        page(&["https://other.org/a", "https://docs.example.com/blog/x", "https://notexample.com/b", "https://example.com/blogger", "https://EXAMPLE.com/c"]),
        page(&["https://example.com/blog/y", "https://other.org/d"]),
    ]);
    let env = env_with(&searxng.url);
    let token = env.token("app", SEARCHER);
    let search = |body: Value| {
        let (env, token) = (&env, &token);
        async move { ask(env, token, body).await }
    };

    let on = search(json!({"query": "q", "allowed_domains": ["example.com"]})).await;
    assert_eq!(urls(&on), ["https://docs.example.com/blog/x", "https://example.com/blogger", "https://EXAMPLE.com/c", "https://example.com/blog/y"]);
    let under = search(json!({"query": "q", "count": 2, "allowed_domains": ["Example.com/blog/"]})).await;
    assert_eq!(urls(&under), ["https://docs.example.com/blog/x", "https://example.com/blog/y"], "the second page filled the count; /blogger is not under /blog");
    let off = search(json!({"query": "q", "blocked_domains": ["example.com", "other.org"]})).await;
    assert_eq!(urls(&off), ["https://notexample.com/b"]);
    let empty = search(json!({"query": "q", "allowed_domains": [], "blocked_domains": ["other.org"]})).await;
    assert_eq!(urls(&empty).len(), 5, "an empty list is no list: {:?}", urls(&empty));

    let before = searxng.asked().len();
    assert_eq!(search(json!({"query": "q", "allowed_domains": ["example.com"], "blocked_domains": ["other.org"]})).await.code(), "conflicting_domains");
    let many: Vec<String> = (0..65).map(|n| format!("d{n}.example.com")).collect();
    for bad in [json!(["https://example.com"]), json!(["*.example.com"]), json!(["example.com:8080"]), json!([""]), json!(["exa mple.com"]), json!(["/blog"]), json!(["user@example.com"]), json!(["example.com?x=1"]), json!(many)] {
        let refused = search(json!({"query": "q", "allowed_domains": bad.clone()})).await;
        assert_eq!((refused.status, refused.code()), (StatusCode::BAD_REQUEST, "invalid_domains".to_string()), "{bad}");
        assert_eq!(search(json!({"query": "q", "blocked_domains": bad.clone()})).await.code(), "invalid_domains", "{bad}");
    }
    assert_eq!(searxng.asked().len(), before, "a refused search reaches nothing");
}

/// The time range, the language and the categories reach SearXNG as it spells
/// them; what it does not take is refused before it is asked, and so are words
/// it cannot be given.
#[tokio::test]
async fn what_is_asked_for_reaches_searxng_or_is_refused() {
    let searxng = Searxng::start().await;
    searxng.answers(vec![json!({"results": [result("example.com", 1)]})]);
    let env = env_with(&searxng.url);
    let token = env.token("app", SEARCHER);
    let answer = ask(&env, &token, json!({"query": "q", "count": 1, "time_range": " Month ", "language": "EN-us", "categories": ["news", " Images ", "news", "social media"]})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let asked = searxng.asked().pop().unwrap();
    assert_eq!((asked["time_range"].as_str(), asked["language"].as_str(), asked["categories"].as_str()), ("month", "en-US", "news,images,social media"));
    for language in ["ja", "all", "auto", "zh-TW", "fil"] {
        assert_eq!(ask(&env, &token, json!({"query": "q", "count": 1, "language": language})).await.status, StatusCode::OK, "{language}");
        assert_eq!(searxng.asked().pop().unwrap()["language"], language);
    }

    let before = searxng.asked().len();
    let long = "語".repeat(super::QUERY_MAX_CHARS + 1);
    for (body, code) in [
        (json!({"query": ""}), "invalid_query"),
        (json!({"query": " \n\t "}), "invalid_query"),
        (json!({"query": "a\u{0}b"}), "invalid_query"),
        (json!({"query": long}), "query_too_long"),
        (json!({"query": "q", "time_range": "week"}), "invalid_time_range"),
        (json!({"query": "q", "language": "english"}), "invalid_language"),
        (json!({"query": "q", "language": "en_US"}), "invalid_language"),
        (json!({"query": "q", "language": "../x"}), "invalid_language"),
        (json!({"query": "q", "language": "e"}), "invalid_language"),
        (json!({"query": "q", "categories": ["weather"]}), "invalid_categories"),
        (json!({"query": "q", "priority": "urgent"}), "invalid_priority"),
        (json!({"query": "q", "safesearch": 1}), "invalid_json"),
        (json!({"words": "q"}), "invalid_json"),
        (json!("q"), "invalid_json"),
    ] {
        let refused = ask(&env, &token, body.clone()).await;
        assert_eq!((refused.status, refused.code()), (StatusCode::BAD_REQUEST, code.to_string()), "{body}");
    }
    let at_most = "語".repeat(super::QUERY_MAX_CHARS);
    assert_eq!(searxng.asked().len(), before, "a refused search reaches nothing");
    assert_eq!(ask(&env, &token, json!({"query": at_most, "count": 1})).await.status, StatusCode::OK, "the longest words are taken");
    let windowed = env.post_json(&token, "/v1/search", &[("x-ai-window", "win_1")], json!({"query": "q"})).await;
    assert_eq!(windowed.code(), "window_not_supported", "a window is for a row of the table");
}

/// SearXNG not reached, answering an error or what is not its JSON, or finding
/// nothing while its engines did not answer: 503 `unavailable`. A later page
/// that fails leaves what the first ones found.
#[tokio::test]
async fn a_searxng_that_does_not_answer_is_unavailable() {
    let gone = env_with("http://127.0.0.1:9");
    let token = gone.token("app", SEARCHER);
    let refused = ask(&gone, &token, json!({"query": "q"})).await;
    assert_eq!((refused.status, refused.code(), refused.header("retry-after").as_deref()), (StatusCode::SERVICE_UNAVAILABLE, "unavailable".to_string(), Some("5")));

    let searxng = Searxng::start().await;
    let env = env_with(&searxng.url);
    let token = env.token("app", SEARCHER);
    for (status, body) in [(500, "an error"), (403, "format not allowed"), (429, "too many"), (200, "<html>not json</html>"), (200, "[1, 2]")] {
        searxng.refuses(status, body, 1);
        let refused = ask(&env, &token, json!({"query": "q"})).await;
        assert_eq!((refused.status, refused.code()), (StatusCode::SERVICE_UNAVAILABLE, "unavailable".to_string()), "{status} {body}");
    }
    *searxng.seen.refuse.lock() = None;

    searxng.answers(vec![json!({"results": [], "unresponsive_engines": [["google", "timeout"], ["bing", "CAPTCHA"]]})]);
    assert_eq!(ask(&env, &token, json!({"query": "q"})).await.code(), "unavailable", "the engines did not look");

    searxng.answers(vec![json!({"results": [result("example.com", 1), result("example.com", 2)]})]);
    searxng.refuses(500, "an error", 2);
    let partly = ask(&env, &token, json!({"query": "q"})).await;
    assert_eq!((partly.status, urls(&partly).len()), (StatusCode::OK, 2), "what the first page found stands: {}", partly.text());
    *searxng.seen.refuse.lock() = None;

    // The round found it down: the caller is told so without a request to it.
    env.found(LIVENESS_NAME, &searxng.url, Reach::Down);
    let before = searxng.asked().len();
    assert_eq!(ask(&env, &token, json!({"query": "q"})).await.code(), "unavailable");
    assert_eq!(searxng.asked().len(), before);
    env.found(LIVENESS_NAME, &searxng.url, Reach::Up);
    assert_eq!(ask(&env, &token, json!({"query": "q"})).await.status, StatusCode::OK);
}

/// A machine without a SearXNG says so (503 `not_configured`, nothing to wait
/// for) and offers no search; a token whose policy does not list `search` is
/// refused first, and SearXNG is not asked.
#[tokio::test]
async fn the_search_is_the_tokens_and_the_machines() {
    let bare = Env::new(json!([]));
    let token = bare.token("app", SEARCHER);
    let refused = ask(&bare, &token, json!({"query": "q"})).await;
    assert_eq!((refused.status, refused.code(), refused.header("retry-after")), (StatusCode::SERVICE_UNAVAILABLE, "not_configured".to_string(), None));
    assert_eq!(ask(&bare, &token, json!("not even a search")).await.code(), "not_configured", "the machine is told before the body is read");
    let state = |answer: &Answer| answer.json()["services"].as_array().unwrap().iter().find(|service| service["kind"] == "search").map(|service| service["state"].as_str().unwrap().to_string());
    assert_eq!(state(&bare.get(&token, "/v1/capabilities").await).as_deref(), Some("unavailable"));

    let searxng = Searxng::start().await;
    let env = env_with(&searxng.url);
    let without = env.token("without", r#"{"models": ["*"], "services": ["llm"]}"#);
    assert_eq!(ask(&env, &without, json!({"query": "q"})).await.code(), "service_not_allowed");
    assert_eq!(ask(&bare, &bare.token("without", r#"{"services": ["llm"]}"#), json!({"query": "q"})).await.code(), "service_not_allowed", "before the machine");
    assert_eq!(state(&env.get(&without, "/v1/capabilities").await), None, "not the token's");
    assert!(searxng.asked().is_empty());

    let token = env.token("app", SEARCHER);
    assert_eq!(state(&env.get(&token, "/v1/capabilities").await).as_deref(), Some("unknown"), "not asked yet");
    env.found(LIVENESS_NAME, &searxng.url, Reach::Up);
    let capabilities = env.get(&token, "/v1/capabilities").await;
    assert_eq!(state(&capabilities).as_deref(), Some("up"));
    assert!(!capabilities.text().contains(&searxng.url), "the address is not the caller's");
    env.found(LIVENESS_NAME, &searxng.url, Reach::Down);
    assert_eq!(state(&env.get(&token, "/v1/capabilities").await).as_deref(), Some("down"));
}

/// The token's minute and its running calls of the class hold the search as
/// they hold the other calls; a `batch` search needs no window.
#[tokio::test]
async fn the_tokens_limits_hold() {
    let searxng = Searxng::start().await;
    let env = env_with(&searxng.url);
    let slow = env.token("slow", r#"{"services": ["search"], "rate_per_minute": 2}"#);
    for _ in 0..2 {
        assert_eq!(ask(&env, &slow, json!({"query": "q"})).await.status, StatusCode::OK);
    }
    let over = ask(&env, &slow, json!({"query": "q"})).await;
    assert_eq!((over.status, over.code()), (StatusCode::TOO_MANY_REQUESTS, "rate_limited".to_string()));
    assert!(over.header("retry-after").is_some());

    let one = env.token("one", r#"{"services": ["search"], "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}}"#);
    let gate = searxng.gate();
    let held = searxng.asked().len();
    let (first, second) = tokio::join!(ask(&env, &one, json!({"query": "first"})), async {
        while searxng.asked().len() == held {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let second = ask(&env, &one, json!({"query": "second"})).await;
        gate.add_permits(100);
        second
    });
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    assert_eq!((second.status, second.code()), (StatusCode::TOO_MANY_REQUESTS, "too_many_running".to_string()));
    assert_eq!(ask(&env, &one, json!({"query": "third"})).await.status, StatusCode::OK, "the first one's place was given back");
    *searxng.seen.gate.lock() = None;

    let batch = env.post_json(&one, "/v1/search", &[("x-ai-priority", "batch")], json!({"query": "q"})).await;
    assert_eq!((batch.status, batch.header("x-ai-class").as_deref()), (StatusCode::OK, Some("batch")));
    let body_class = ask(&env, &one, json!({"query": "q", "priority": "user_job"})).await;
    assert_eq!(body_class.header("x-ai-class").as_deref(), Some("user_job"));
}

/// The words and the results are the caller's: not in the log, whether the
/// search is answered or fails, while the failures are logged.
#[tokio::test]
async fn the_words_and_the_results_stay_out_of_the_log() {
    let logs = Logs::capture();
    let searxng = Searxng::start().await;
    searxng.answers(vec![json!({"results": [{"title": "TITLE-MARK-7f3a", "url": "https://result-mark-7f3a.example.com/", "content": "SNIPPET-MARK-7f3a", "engine": "google"}],
        "answers": [{"answer": "ANSWER-MARK-7f3a"}], "infoboxes": [{"infobox": "INFOBOX-MARK-7f3a", "content": "c"}], "suggestions": ["SUGGESTION-MARK-7f3a"]})]);
    let env = env_with(&searxng.url);
    let token = env.token("app", SEARCHER);
    let words = json!({"query": "QUERY-MARK-7f3a WORDS-MARK-7f3a"});
    assert_eq!(ask(&env, &token, words.clone()).await.status, StatusCode::OK);
    for (status, body) in [(500, "QUERY-MARK-7f3a was searched"), (403, "QUERY-MARK-7f3a"), (200, "<p>QUERY-MARK-7f3a</p>")] {
        searxng.refuses(status, body, 1);
        assert_eq!(ask(&env, &token, words.clone()).await.code(), "unavailable");
    }
    *searxng.seen.refuse.lock() = None;
    searxng.answers(vec![json!({"results": [], "unresponsive_engines": [["google", "QUERY-MARK-7f3a"]]})]);
    assert_eq!(ask(&env, &token, words.clone()).await.code(), "unavailable");
    let gone = env_with("http://127.0.0.1:9");
    let token = gone.token("app", SEARCHER);
    assert_eq!(ask(&gone, &token, words.clone()).await.code(), "unavailable");
    assert_eq!(ask(&gone, &token, json!({"query": "QUERY-MARK-7f3a", "language": "QUERY-MARK-7f3a"})).await.code(), "invalid_language");

    let text = logs.text();
    assert!(text.contains("SearXNG did not answer a search") && text.contains("SearXNG refused a search") && text.contains("could not be read"), "the failures are logged: {text}");
    let lower = text.to_lowercase();
    for mark in ["query-mark-7f3a", "words-mark-7f3a", "title-mark-7f3a", "snippet-mark-7f3a", "result-mark-7f3a", "answer-mark-7f3a", "infobox-mark-7f3a", "suggestion-mark-7f3a"] {
        assert!(!lower.contains(mark), "{mark} is in the log: {text}");
    }
    assert!(!format!("{:?}", search_at("http://user:password@127.0.0.1:9").unwrap()).contains("password"), "nor is the address");
}
