//! `GET /v1/capabilities`: what the calling token can use, so a caller (RAG-System,
//! another app) changes what it offers by the answer (ai-router-2026-11-01.md
//! section 5). It is built from the token's policy, the endpoint table, the
//! bundles and the last liveness round, and shows nothing a token may not use:
//! not the rows its policy leaves out, and never a URL, a group or a key.

use crate::liveness::{Reach, Snapshot};
use crate::policy::{Concurrency, ServiceKind};
use crate::tokens::TokenRecord;
use rag_core::arbiter::gpu::LeaseClass;
use rag_core::config::{llm_models, row_reach, AiEndpoint, RowReach, ThinkingLevel, ThinkingSupport};
use rag_core::llm_bundles::ModelBundle;
use serde::Serialize;
use std::collections::BTreeMap;

/// What a kind of service, or a bundle, is doing as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    /// At least one row answers.
    Up,
    /// Every row is down.
    Down,
    /// None answers and some are not asked yet.
    Unknown,
    /// The token may use no row of it (none in the table, or none its policy
    /// reaches).
    Unavailable,
}

#[derive(Debug, Serialize)]
pub struct Capabilities {
    pub router: RouterInfo,
    pub token: TokenInfo,
    pub services: Vec<ServiceInfo>,
    pub rows: Vec<RowInfo>,
    pub bundles: Vec<BundleInfo>,
    pub tools: ToolsInfo,
    pub mcp_servers: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct RouterInfo {
    pub version: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_url: Option<String>,
    /// When the last liveness round ended (ms since the epoch); none before the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct TokenInfo {
    pub id: String,
    pub name: String,
    pub default_class: LeaseClass,
    pub max_class: LeaseClass,
    /// The classes it may ask for, most urgent first.
    pub classes: Vec<LeaseClass>,
    pub concurrency: Concurrency,
    pub rate_per_minute: u32,
    pub external_providers: bool,
    pub files_bytes: u64,
    pub files_ttl_seconds: u64,
}

#[derive(Debug, Serialize)]
pub struct ServiceInfo {
    pub kind: ServiceKind,
    pub state: Availability,
    /// The rows of the kind the token may use, and how many answer.
    pub rows: usize,
    pub up: usize,
}

#[derive(Debug, Serialize)]
pub struct RowInfo {
    pub id: String,
    pub service: String,
    pub kind: ServiceKind,
    pub state: Reach,
    /// On a hosted API: what is sent to it leaves the operator's network.
    pub external: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
    /// An LLM row: its model, name and abilities (what the admin set; what a
    /// server says of its own model is the compatible API's to add).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSupport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_levels: Option<Vec<ThinkingLevel>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_parallel: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct BundleInfo {
    pub name: String,
    /// What a menu shows: the bundle's label, else its name.
    pub label: String,
    pub state: Availability,
    /// The rows of the bundle the token may use, and how many answer.
    pub rows: usize,
    pub up: usize,
    /// What the bundle offers: the least of its usable rows' (`models::bundle_abilities`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSupport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_levels: Option<Vec<ThinkingLevel>>,
}

/// The token's tool policy as it stands. The built-in tools themselves come
/// with the turn API (step R6): until then this says which providers the token
/// may use, and which tools it has switched off.
#[derive(Debug, Serialize)]
pub struct ToolsInfo {
    pub providers: BTreeMap<String, bool>,
    pub off: Vec<String>,
}

fn availability(rows: usize, up: usize, unknown: usize) -> Availability {
    match (rows, up, unknown) {
        (0, _, _) => Availability::Unavailable,
        (_, 0, 0) => Availability::Down,
        (_, 0, _) => Availability::Unknown,
        _ => Availability::Up,
    }
}

/// What the token `token` can use, from the table `rows`, the `bundles` and
/// the last round `liveness`.
pub fn build(token: &TokenRecord, rows: &[AiEndpoint], bundles: &[ModelBundle], liveness: &Snapshot, public_url: Option<&str>, upscale_offered: bool) -> Capabilities {
    let policy = &token.policy;
    let health_of = |service: &str, url: &str| {
        liveness.servers.iter().find(|health| health.service == service && health.url.trim_end_matches('/') == url.trim_end_matches('/'))
    };
    let reach = |row: &AiEndpoint| health_of(&row.service, &row.url).map_or((Reach::Unknown, None), |health| (health.state, health.latency_ms));
    let count = |states: &[Reach]| {
        (
            states.len(),
            states.iter().filter(|state| **state == Reach::Up).count(),
            states.iter().filter(|state| **state == Reach::Unknown).count(),
        )
    };

    let mut listed = Vec::new();
    for row in rows.iter().filter(|row| policy.allows_row(row)) {
        let kind = ServiceKind::of_service(&row.service).expect("a row the policy allows has a kind");
        let (state, latency_ms) = reach(row);
        let llm = row.is_llm();
        listed.push((
            kind,
            state,
            RowInfo {
                id: row.id.clone().unwrap_or_default(),
                service: row.service.clone(),
                kind,
                state,
                external: row_reach(&row.url) == RowReach::HostedApi,
                latency_ms,
                model: row.model.clone().filter(|_| llm || kind == ServiceKind::Embedding),
                label: row.label.clone().filter(|_| llm),
                context_length: row.context_length.filter(|_| llm),
                images: row.images.filter(|_| llm),
                thinking: row.thinking.filter(|_| llm),
                thinking_levels: row.thinking_levels.clone().filter(|_| llm),
                max_parallel: llm.then(|| row.max_parallel.unwrap_or(1)),
            },
        ));
    }

    let services = ServiceKind::ALL
        .into_iter()
        .filter(|kind| policy.allows_service(*kind))
        .map(|kind| {
            // The upscaler is a program of this machine, not a row: there when it is installed.
            let states: Vec<Reach> = match kind {
                ServiceKind::Upscale if upscale_offered => vec![Reach::Up],
                _ => listed.iter().filter(|(of, _, _)| *of == kind).map(|(_, state, _)| *state).collect(),
            };
            let (rows, up, unknown) = count(&states);
            ServiceInfo { kind, state: availability(rows, up, unknown), rows, up }
        })
        .collect();

    // A bundle is named in the policy; the rows in it are checked for the
    // hosted-API rule only, not by their own ids.
    let bundles = if policy.allows_service(ServiceKind::Llm) {
        let models = llm_models(rows, &Default::default());
        bundles
            .iter()
            .filter(|bundle| policy.lists(&bundle.id))
            .map(|bundle| {
                let usable: Vec<_> = bundle.rows(&models).into_iter().filter(|row| policy.allows_url(&row.url)).collect();
                let states: Vec<Reach> = usable.iter().map(|row| health_of(row.provider.as_str(), &row.url).map_or(Reach::Unknown, |health| health.state)).collect();
                let (count, up, unknown) = count(&states);
                let least = crate::models::bundle_abilities(&usable);
                BundleInfo {
                    name: bundle.id.clone(),
                    label: bundle.display_label().to_string(),
                    state: availability(count, up, unknown),
                    rows: count,
                    up,
                    context_length: least.as_ref().and_then(|least| least.context_length),
                    images: least.as_ref().and_then(|least| least.images),
                    thinking: least.as_ref().and_then(|least| least.thinking),
                    thinking_levels: least.map(|least| least.thinking_levels).filter(|levels| !levels.is_empty()),
                }
            })
            .filter(|bundle| bundle.rows > 0)
            .collect()
    } else {
        Vec::new()
    };

    Capabilities {
        router: RouterInfo { version: env!("CARGO_PKG_VERSION"), public_url: public_url.map(str::to_string), checked_at: liveness.checked_at },
        token: TokenInfo {
            id: token.id.clone(),
            name: token.name.clone(),
            default_class: policy.default_class,
            max_class: policy.max_class,
            classes: policy.classes(),
            concurrency: policy.concurrency,
            rate_per_minute: policy.rate_per_minute,
            external_providers: policy.external_providers,
            files_bytes: policy.files_bytes,
            files_ttl_seconds: policy.files_ttl_seconds,
        },
        services,
        rows: listed.into_iter().map(|(_, _, row)| row).collect(),
        bundles,
        tools: ToolsInfo {
            providers: policy.tools.builtin_providers(),
            off: policy.tools.tools.iter().filter(|(_, on)| !**on).map(|(name, _)| name.clone()).collect(),
        },
        mcp_servers: policy.mcp_servers.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::liveness::Liveness;
    use crate::policy::Policy;

    const TABLE: &str = r#"[
        {"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "context_length": 32768, "images": true, "api_key": "KEY-1", "group": "gpu1"},
        {"service": "openai", "url": "https://api.openai.com/v1", "model": "gpt-x", "id": "cloud", "api_key": "KEY-2", "group": "cloud"},
        {"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"},
        {"service": "face", "url": "http://127.0.0.1:8602", "id": "faces", "group": "gpu1"}
    ]"#;

    fn token(policy: &str) -> TokenRecord {
        TokenRecord { id: "t1".to_string(), name: "app".to_string(), policy: Policy::parse(policy).unwrap(), created_at: 0, revoked_at: None, end_user: None }
    }

    fn built(policy: &str) -> serde_json::Value {
        let rows = crate::endpoints::parse(TABLE).unwrap();
        let bundles = vec![ModelBundle { id: "gemma".to_string(), label: None, members: vec!["local".to_string(), "cloud".to_string()] }];
        let liveness = Liveness::default();
        liveness.found("ollama", "http://127.0.0.1:11434", Reach::Up);
        liveness.found("openai", "https://api.openai.com/v1", Reach::Down);
        liveness.found("yomitoku", "http://127.0.0.1:8601", Reach::Down);
        serde_json::to_value(build(&token(policy), &rows, &bundles, &liveness.snapshot(), Some("https://ai.example.com"), false)).unwrap()
    }

    fn ids(answer: &serde_json::Value) -> Vec<&str> {
        answer["rows"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect()
    }

    /// The token's policy narrows the answer: kinds of service, ids, and a
    /// hosted API only when it may reach one.
    #[test]
    fn the_answer_is_cut_to_the_policy() {
        let everything = built(r#"{"models": ["*"], "services": ["llm", "ocr", "faces"], "external_providers": true}"#);
        assert_eq!(ids(&everything), ["local", "cloud", "ocr", "faces"]);
        assert_eq!(everything["bundles"][0]["name"], "gemma");
        assert_eq!(everything["bundles"][0]["rows"], 2);
        assert_eq!(everything["bundles"][0]["up"], 1);
        assert_eq!(everything["bundles"][0]["state"], "up");

        let local = built(r#"{"models": ["*"], "services": ["llm"]}"#);
        assert_eq!(ids(&local), ["local"], "no hosted API without external_providers, no OCR without the kind");
        assert_eq!(local["bundles"][0]["rows"], 1, "the bundle's hosted row is left out of it too");

        let by_id = built(r#"{"models": ["ocr"], "services": ["llm", "ocr"]}"#);
        assert_eq!(ids(&by_id), ["ocr"]);
        assert!(by_id["bundles"].as_array().unwrap().is_empty(), "a bundle is not listed in the policy's models");

        let by_bundle = built(r#"{"models": ["gemma"], "services": ["llm"]}"#);
        assert!(ids(&by_bundle).is_empty(), "the bundle's rows are used through it, not by their own ids");
        assert_eq!(by_bundle["bundles"][0]["rows"], 1);

        let none = built("{}");
        assert!(none["rows"].as_array().unwrap().is_empty() && none["services"].as_array().unwrap().is_empty() && none["bundles"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_kind_says_whether_it_is_up_down_unknown_or_unavailable() {
        let answer = built(r#"{"models": ["*"], "services": ["llm", "ocr", "faces", "tts"]}"#);
        let state = |kind: &str| answer["services"].as_array().unwrap().iter().find(|service| service["kind"] == kind).unwrap()["state"].clone();
        assert_eq!(state("llm"), "up");
        assert_eq!(state("ocr"), "down");
        assert_eq!(state("faces"), "unknown", "not asked yet");
        assert_eq!(state("tts"), "unavailable", "no row of it");
        let rows = answer["rows"].as_array().unwrap();
        assert_eq!(rows[0]["state"], "up");
        assert_eq!(rows[0]["model"], "gemma4");
        assert_eq!(rows[0]["context_length"], 32768);
        assert_eq!(rows[0]["max_parallel"], 1);
        assert_eq!(rows[0]["external"], false);
        assert!(rows[2].get("model").is_none(), "an OCR row has no model fields");
    }

    /// The answer carries the token's limits and nothing of the table's
    /// infrastructure: no URL, no key, no group.
    #[test]
    fn the_answer_has_no_address_and_no_key() {
        let answer = built(r#"{"models": ["*"], "services": ["llm", "ocr"], "external_providers": true, "default_class": "user_job", "max_class": "user_job", "mcp_servers": ["docs"], "tools": {"providers": {"builtin:web": true}, "tools": {"run_code": false}}}"#);
        let text = answer.to_string();
        for secret in ["KEY-1", "KEY-2", "127.0.0.1", "api.openai.com", "gpu1", "\"url\"", "\"group\"", "api_key"] {
            assert!(!text.contains(secret), "{secret} is in the answer: {text}");
        }
        assert_eq!(answer["router"]["public_url"], "https://ai.example.com");
        assert_eq!(answer["token"]["classes"], serde_json::json!(["user_job", "batch"]));
        assert_eq!(answer["token"]["concurrency"]["interactive"], 4);
        assert_eq!(answer["tools"]["providers"]["builtin:web"], true);
        assert_eq!(answer["tools"]["providers"]["builtin:code"], false);
        assert_eq!(answer["tools"]["off"], serde_json::json!(["run_code"]));
        assert_eq!(answer["mcp_servers"], serde_json::json!(["docs"]));
        assert_eq!(answer["rows"][1]["external"], true);
    }
}
