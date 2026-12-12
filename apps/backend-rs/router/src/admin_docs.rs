//! `GET /admin/docs`: the documents the admin screen shows (the router's API, what each kind of
//! backend asks of the API behind it, and the guides), each as its Markdown, in the answer
//! (admin-docs-route-2026-11-16.md).
//!
//! **The files are in the program** (`include_str!`), so a deployment needs no `docs/` directory
//! and the screen shows the documents of the build it talks to. The router is built only from a
//! whole checkout (`setup/container/60-builds.sh` builds in `/opt/ai-router/apps/backend-rs`,
//! which the installer fills with every tracked file; CI builds from a checkout), so
//! `../../../../docs/` is where it is at compile time, the same way `ai-contract` reads
//! `deploy/ai-services.json`. The crate tarball (`scripts/pack-crates.sh`) holds `contract`,
//! `router/client` and `llm-wire`, not this crate, so it does not need them. A build whose tree
//! lacks `docs/` fails to compile, which is the loud way to be wrong. No `build.rs` is needed.
//!
//! The answer is `{pages: [{id, title, group, service?, markdown, links}]}`:
//!
//! - `group` `guide` (`connect-apps.md`, `setup.md`, `backends/README.md`), then `router-api`
//!   (`docs/api/`: README, quickstart-for-agents, reference, admin-api, glossary), then
//!   `backend-spec` (`docs/backends/<service>.md`, in the order of `deploy/ai-services.json`,
//!   then `search`, which is no row of the table). `service` is the file's stem, for
//!   `backend-spec` only.
//! - `id` is the file's stem. Two files with the same stem (`README.md` of `docs/api/` and of
//!   `docs/backends/`) both take their group in front (`router-api-README`, `guide-README`).
//! - `title` is the first `# ` heading outside a code block, without its backticks.
//! - `markdown` is the file as it is, never rewritten.
//! - `links` is for the screen, which cannot follow a relative link to a file: each relative link
//!   of the page that goes to another page of this answer is a key, **as the page writes it**
//!   with no `#fragment` (`"../backends/openai.md"`), and its value is that page's `id`. The
//!   screen reads a link's target, cuts the `#fragment` (an anchor in the page, as GitHub
//!   spells it), finds it here and opens that page; a link that is not a key goes to a file or
//!   another document that is not in the answer (`../ai-router.md`, `../../deploy/ai-services.json`,
//!   a document under `docs/AI/`), and the screen shows it as text. A key means the same in the
//!   page that has it only (relative links read from the page's own directory).
//!
//! The body is made once and kept; the token layer puts `Cache-Control: no-store` on it, so the
//! screen keeps the answer itself for as long as it is open.

use axum::body::Bytes;
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// One embedded file. `path` is under `docs/`.
struct Source {
    path: &'static str,
    group: &'static str,
    markdown: &'static str,
}

macro_rules! source {
    ($group:literal, $path:literal) => {
        Source { path: $path, group: $group, markdown: include_str!(concat!("../../../../docs/", $path)) }
    };
}

/// Every embedded file, in the order the answer gives for each group (`backend-spec` is put in
/// the order of the services by [`pages`]). `a_file_of_the_docs_is_not_left_out` keeps this list
/// as long as the directories it reads.
const SOURCES: &[Source] = &[
    source!("guide", "connect-apps.md"),
    source!("guide", "setup.md"),
    source!("guide", "backends/README.md"),
    source!("router-api", "api/README.md"),
    source!("router-api", "api/quickstart-for-agents.md"),
    source!("router-api", "api/reference.md"),
    source!("router-api", "api/admin-api.md"),
    source!("router-api", "api/glossary.md"),
    source!("backend-spec", "backends/ace-step.md"),
    source!("backend-spec", "backends/anthropic.md"),
    source!("backend-spec", "backends/birefnet.md"),
    source!("backend-spec", "backends/clip.md"),
    source!("backend-spec", "backends/embedding.md"),
    source!("backend-spec", "backends/face.md"),
    source!("backend-spec", "backends/haru-server.md"),
    source!("backend-spec", "backends/hyperflow.md"),
    source!("backend-spec", "backends/image-gen.md"),
    source!("backend-spec", "backends/kokoro.md"),
    source!("backend-spec", "backends/music-gen.md"),
    source!("backend-spec", "backends/ollama.md"),
    source!("backend-spec", "backends/openai.md"),
    source!("backend-spec", "backends/search.md"),
    source!("backend-spec", "backends/separator.md"),
    source!("backend-spec", "backends/strata.md"),
    source!("backend-spec", "backends/triposr.md"),
    source!("backend-spec", "backends/trellis2.md"),
    source!("backend-spec", "backends/tts-wrapper.md"),
    source!("backend-spec", "backends/whisper.md"),
    source!("backend-spec", "backends/yomitoku.md"),
    source!("backend-spec", "backends/yue2-turbo.md"),
];

/// The kinds that are a service of the router but no row of `deploy/ai-services.json`: the
/// settings file's `[search]` (docs/backends/README.md). They come after the table's own.
const SERVICES_OUTSIDE_THE_TABLE: &[&str] = &["search"];

const GROUP_ORDER: [&str; 3] = ["guide", "router-api", "backend-spec"];

struct Page {
    id: String,
    title: String,
    group: &'static str,
    service: Option<String>,
    markdown: &'static str,
    links: BTreeMap<String, String>,
}

fn stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".md").unwrap_or(file)
}

/// The first `# ` heading outside a fenced code block (the docs have `# ` comments in their `bash`
/// blocks), with the backticks of inline code taken out.
fn title_of(markdown: &str) -> String {
    let mut in_fence = false;
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        } else if !in_fence {
            if let Some(heading) = line.strip_prefix("# ") {
                return heading.replace('`', "").trim().to_string();
            }
        }
    }
    String::new()
}

/// `base` (the directory of a page under `docs/`, `""` or `"api"`) joined with a relative `target`,
/// with `.` and `..` folded away; `None` when it climbs out of `docs/`.
fn resolve(base: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// The targets of the relative Markdown links outside code (a fenced block, or inline code),
/// without a `#fragment`, as the page wrote them.
fn relative_targets(markdown: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut in_fence = false;
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        // Inline code is not a link: take it out (an even-numbered piece is outside).
        let outside: String = line.split('`').step_by(2).collect::<Vec<_>>().join(" ");
        let mut rest = outside.as_str();
        while let Some(at) = rest.find("](") {
            rest = &rest[at + 2..];
            let Some(end) = rest.find(')') else { break };
            let target = rest[..end].split_whitespace().next().unwrap_or("");
            rest = &rest[end..];
            let path = target.split('#').next().unwrap_or("");
            let has_scheme = path.split('/').next().is_some_and(|first| first.contains(':'));
            if !path.is_empty() && !has_scheme && !path.starts_with('/') && !found.iter().any(|known| known == path) {
                found.push(path.to_string());
            }
        }
    }
    found
}

/// The pages in the order of the answer.
fn pages() -> Vec<Page> {
    let mut chosen: Vec<&Source> = Vec::new();
    for group in GROUP_ORDER {
        if group == "backend-spec" {
            // The order of the table, then the kinds outside it.
            let names = ai_router_core::ai_services::names().iter().copied().chain(SERVICES_OUTSIDE_THE_TABLE.iter().copied());
            for name in names {
                chosen.extend(SOURCES.iter().filter(|source| source.group == group && stem(source.path) == name));
            }
        } else {
            chosen.extend(SOURCES.iter().filter(|source| source.group == group));
        }
    }
    let mut ids: BTreeMap<&str, usize> = BTreeMap::new();
    for source in &chosen {
        *ids.entry(stem(source.path)).or_default() += 1;
    }
    let id_of = |source: &Source| {
        if ids[stem(source.path)] > 1 {
            format!("{}-{}", source.group, stem(source.path))
        } else {
            stem(source.path).to_string()
        }
    };
    let id_by_path: BTreeMap<&str, String> = chosen.iter().map(|source| (source.path, id_of(source))).collect();
    chosen
        .iter()
        .map(|source| {
            let base = source.path.rsplit_once('/').map_or("", |(dir, _)| dir);
            let links = relative_targets(source.markdown)
                .into_iter()
                .filter_map(|written| {
                    let to = resolve(base, &written)?;
                    id_by_path.get(to.as_str()).map(|id| (written, id.clone()))
                })
                .collect();
            Page {
                id: id_of(source),
                title: title_of(source.markdown),
                group: source.group,
                service: (source.group == "backend-spec").then(|| stem(source.path).to_string()),
                markdown: source.markdown,
                links,
            }
        })
        .collect()
}

fn page_json(page: &Page) -> Value {
    let mut value = json!({"id": page.id, "title": page.title, "group": page.group, "markdown": page.markdown, "links": page.links});
    if let Some(service) = &page.service {
        value["service"] = json!(service);
    }
    value
}

fn body() -> &'static Bytes {
    static BODY: OnceLock<Bytes> = OnceLock::new();
    BODY.get_or_init(|| {
        let pages: Vec<Value> = pages().iter().map(page_json).collect();
        Bytes::from(serde_json::to_vec(&json!({"pages": pages})).expect("the documents are JSON"))
    })
}

/// `GET /admin/docs`.
pub async fn show() -> Response {
    let mut response = body().clone().into_response();
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Env;
    use axum::http::StatusCode;
    use std::collections::BTreeSet;
    use std::path::Path;

    const ADMIN: &str = r#"{"admin": true, "services": ["llm"], "models": ["*"]}"#;
    const APP: &str = r#"{"services": ["llm"], "models": ["*"]}"#;

    fn docs_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs")
    }

    async fn answer() -> Value {
        let env = Env::new(json!([]));
        let admin = env.token("admin", ADMIN);
        let got = env.get(&admin, "/admin/docs").await;
        assert_eq!(got.status, StatusCode::OK);
        assert_eq!(got.header("content-type").as_deref(), Some("application/json"));
        got.json()
    }

    fn ids_of(answer: &Value, group: &str) -> Vec<String> {
        answer["pages"].as_array().unwrap().iter().filter(|page| page["group"] == group).map(|page| page["id"].as_str().unwrap().to_string()).collect()
    }

    /// The pages are what the contract says: every field there, ids that name one page each, a title
    /// for each, the groups in the fixed order, `service` for a spec only.
    #[tokio::test]
    async fn every_page_is_there_with_its_fields() {
        let answer = answer().await;
        let pages = answer["pages"].as_array().unwrap();
        assert_eq!(pages.len(), SOURCES.len());
        let ids: BTreeSet<&str> = pages.iter().map(|page| page["id"].as_str().unwrap()).collect();
        assert_eq!(ids.len(), pages.len(), "an id is one page's");
        for page in pages {
            let id = page["id"].as_str().unwrap();
            assert!(!page["title"].as_str().unwrap().trim().is_empty(), "{id} has no title");
            assert!(page["markdown"].as_str().unwrap().starts_with("# "), "{id}");
            assert!(page["links"].is_object(), "{id}");
            match page["group"].as_str().unwrap() {
                "backend-spec" => assert_eq!(page["service"], json!(id), "{id}: the service is the file's stem"),
                "guide" | "router-api" => assert!(page.get("service").is_none(), "{id}"),
                other => panic!("{id}: group {other}"),
            }
        }
        let groups: Vec<&str> = pages.iter().map(|page| page["group"].as_str().unwrap()).collect();
        let mut sorted = groups.clone();
        sorted.sort_by_key(|group| GROUP_ORDER.iter().position(|known| known == group));
        assert_eq!(groups, sorted, "guide, router-api, backend-spec");
        assert_eq!(ids_of(&answer, "guide"), ["connect-apps", "setup", "guide-README"]);
        assert_eq!(ids_of(&answer, "router-api"), ["router-api-README", "quickstart-for-agents", "reference", "admin-api", "glossary"]);
    }

    /// A kind that is added to `deploy/ai-services.json` has to have its spec; a spec has to be of a
    /// kind (or of the ones outside the table), and they come in the table's order.
    #[tokio::test]
    async fn each_service_has_a_backend_spec_in_the_order_of_the_table() {
        let answer = answer().await;
        let specs = ids_of(&answer, "backend-spec");
        let mut wanted: Vec<String> = ai_router_core::ai_services::names().iter().map(|name| name.to_string()).collect();
        wanted.extend(SERVICES_OUTSIDE_THE_TABLE.iter().map(|name| name.to_string()));
        assert_eq!(specs, wanted, "a service of deploy/ai-services.json without docs/backends/<service>.md (and a line in SOURCES) is here");
    }

    /// `docs/` may not get a file the answer does not have: a new spec for a kind that is no service
    /// (or a file that was not added to `SOURCES`) fails here.
    #[test]
    fn a_file_of_the_docs_is_not_left_out() {
        let embedded: BTreeSet<&str> = SOURCES.iter().map(|source| source.path).collect();
        let mut on_disk = BTreeSet::new();
        for dir in ["api", "backends"] {
            for entry in std::fs::read_dir(docs_dir().join(dir)).unwrap() {
                let name = entry.unwrap().file_name().into_string().unwrap();
                assert!(name.ends_with(".md"), "{dir}/{name} is no Markdown file; the screen shows Markdown only");
                on_disk.insert(format!("{dir}/{name}"));
            }
        }
        for name in ["connect-apps.md", "setup.md"] {
            on_disk.insert(name.to_string());
        }
        let embedded: BTreeSet<String> = embedded.into_iter().map(str::to_string).collect();
        assert_eq!(embedded, on_disk, "SOURCES and docs/{{api,backends}} differ");
        // The embedded text is the file's.
        for source in SOURCES {
            assert_eq!(std::fs::read_to_string(docs_dir().join(source.path)).unwrap(), source.markdown, "{}", source.path);
        }
        // Each backend-spec is of a service of the table or one outside it.
        let services: BTreeSet<&str> = ai_router_core::ai_services::names().iter().copied().chain(SERVICES_OUTSIDE_THE_TABLE.iter().copied()).collect();
        for source in SOURCES.iter().filter(|source| source.group == "backend-spec") {
            assert!(services.contains(stem(source.path)), "{} is the spec of no service", source.path);
        }
        // Where a file is says its group: `backends/README.md` is the guide, the rest of `backends/` the specs.
        for source in SOURCES {
            let expected = match source.path {
                "backends/README.md" | "connect-apps.md" | "setup.md" => "guide",
                path if path.starts_with("api/") => "router-api",
                _ => "backend-spec",
            };
            assert_eq!(source.group, expected, "{}", source.path);
        }
    }

    #[tokio::test]
    async fn the_links_map_a_relative_path_to_a_page() {
        let answer = answer().await;
        let page = |id: &str| answer["pages"].as_array().unwrap().iter().find(|page| page["id"] == id).unwrap().clone();
        let ids: BTreeSet<String> = answer["pages"].as_array().unwrap().iter().map(|page| page["id"].as_str().unwrap().to_string()).collect();
        // Across the two directories, and into the same one, the key as it is written.
        assert_eq!(page("router-api-README")["links"]["../connect-apps.md"], "connect-apps");
        assert_eq!(page("quickstart-for-agents")["links"]["reference.md"], "reference");
        assert_eq!(page("guide-README")["links"]["openai.md"], "openai");
        assert_eq!(page("openai")["links"]["README.md"], "guide-README", "the backends' README, not the API's");
        assert_eq!(page("router-api-README")["links"]["quickstart-for-agents.md"], "quickstart-for-agents");
        // A file that is not a page is not a key (docs/ai-router.md is a document of its own, outside the answer).
        assert!(page("reference")["links"].get("../ai-router.md").is_none());
        // Every value is a page, and every key is a link the page has.
        for page in answer["pages"].as_array().unwrap() {
            for (written, id) in page["links"].as_object().unwrap() {
                assert!(ids.contains(id.as_str().unwrap()), "{}: {written} -> {id}", page["id"]);
                assert!(page["markdown"].as_str().unwrap().contains(&format!("]({written}")), "{}: {written}", page["id"]);
            }
        }
    }

    #[test]
    fn links_are_read_outside_code_and_resolved_from_the_page() {
        let text = "# T\n[a](a.md#x) [b](../b/c.md) `[no](code.md)` [web](https://e.com/x.md) [mail](mailto:a@b)\n```\n[no](fenced.md)\n```\n[a again](a.md)\n[anchor](#here) [abs](/x.md)\n";
        assert_eq!(relative_targets(text), ["a.md", "../b/c.md"]);
        assert_eq!(resolve("api", "../backends/openai.md").as_deref(), Some("backends/openai.md"));
        assert_eq!(resolve("", "api/./reference.md").as_deref(), Some("api/reference.md"));
        assert_eq!(resolve("", "../x.md"), None);
        assert_eq!(title_of("```\n# not this\n```\n# `Real` one \n"), "Real one");
    }

    #[tokio::test]
    async fn only_an_admin_token_reads_the_docs() {
        let env = Env::new(json!([]));
        let app = env.token("app", APP);
        assert_eq!(env.get(&app, "/admin/docs").await.code(), "admin_required");
        let none = env.send("", "GET", "/admin/docs", &[], None, Vec::new()).await;
        assert_eq!(none.status, StatusCode::UNAUTHORIZED);
        let wrong = env.get("air_wrong", "/admin/docs").await;
        assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
        let admin = env.token("admin", ADMIN);
        let got = env.get(&admin, "/admin/docs").await;
        assert_eq!(got.header("cache-control").as_deref(), Some("no-store"));
        // A non-GET is not a way in.
        assert_eq!(env.send(&admin, "POST", "/admin/docs", &[], None, Vec::new()).await.status, StatusCode::METHOD_NOT_ALLOWED);
    }

    /// The size the screen has to take in one answer (the number written in the record).
    #[tokio::test]
    async fn the_answer_is_one_body_of_the_documents() {
        let env = Env::new(json!([]));
        let admin = env.token("admin", ADMIN);
        let got = env.get(&admin, "/admin/docs").await;
        let markdown: usize = SOURCES.iter().map(|source| source.markdown.len()).sum();
        assert!(got.body.len() >= markdown && got.body.len() < markdown * 11 / 10, "{} bytes for {markdown} bytes of Markdown", got.body.len());
        eprintln!("GET /admin/docs: {} bytes ({markdown} bytes of Markdown, {} pages)", got.body.len(), SOURCES.len());
    }
}
