//! `GET /v1/capabilities`: what the calling token can use, so a caller (an app, a
//! chat server, or any other) changes what it offers by the answer (ai-router-2026-11-01.md
//! section 5). It is built from the token's policy, the endpoint table, the
//! bundles and the last liveness round (the states, and what the LLM rows'
//! servers said of their models, read as `/v1/models` reads it), and shows
//! nothing a token may not use: not the rows its policy leaves out, and never
//! a URL, a group or a key.

// The answer's types are the client's: the router writes them, the app reads them.
pub use ai_router_client::capabilities::{Availability, Capabilities, RouterInfo, RowInfo, ServiceInfo, TokenInfo};
use ai_router_client::Reach;
use crate::liveness::Snapshot;
use crate::policy::ServiceKind;
use crate::row_facts::Heard;
use crate::tokens::TokenRecord;
use ai_router_core::config::{llm_models, row_reach, AiEndpoint, LlmModel, RowReach};
use ai_router_core::llm_bundles::ModelBundle;

fn availability(rows: usize, up: usize, unknown: usize) -> Availability {
    match (rows, up, unknown) {
        (0, _, _) => Availability::Unavailable,
        (_, 0, 0) => Availability::Down,
        (_, 0, _) => Availability::Unknown,
        _ => Availability::Up,
    }
}

/// What the token `token` can use, from the table `rows`, the `bundles` and
/// the last round (`liveness`, `heard`), and the machine's own: whether the
/// upscaler is installed, and what the round found of the SearXNG (`search`,
/// none when the machine has none). What the admin has turned off (`disabled`)
/// is said `down`, as `/v1/models` says it, not left out
/// (disable-switches-2026-11-25.md).
pub fn build(token: &TokenRecord, rows: &[AiEndpoint], bundles: &[ModelBundle], disabled: &crate::disabled::Disabled, liveness: &Snapshot, heard: &Heard, public_url: Option<&str>, upscale_offered: bool, search: Option<Reach>) -> Capabilities {
    let policy = &token.policy;
    let health_of = |service: &str, url: &str| {
        liveness.servers.iter().find(|health| health.service == service && health.url.trim_end_matches('/') == url.trim_end_matches('/'))
    };
    let reach = |row: &AiEndpoint| {
        if disabled.row_off(row) {
            return (Reach::Down, None);
        }
        health_of(&row.service, &row.url).map_or((Reach::Unknown, None), |health| (health.state, health.latency_ms))
    };
    let count = |states: &[Reach]| {
        (
            states.len(),
            states.iter().filter(|state| **state == Reach::Up).count(),
            states.iter().filter(|state| **state == Reach::Unknown).count(),
        )
    };

    // A bundle is one model to the caller: the rows it holds are not listed, and
    // it is listed as a row (its entry of `/v1/models`, as a row's).
    let held = crate::models::held_by_a_bundle(bundles);
    let mut listed = Vec::new();
    for row in rows.iter().filter(|row| policy.allows_row(row) && !row.id.as_deref().is_some_and(|id| held.contains(id))) {
        let kind = ServiceKind::of_service(&row.service).expect("a row the policy allows has a kind");
        let (state, latency_ms) = reach(row);
        let llm = row.is_llm();
        // An LLM row with a model offers what `/v1/models` says it does.
        let offered = llm_models(std::slice::from_ref(row)).first().map(|model| heard.abilities(model));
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
                context_length: offered.as_ref().and_then(|offered| offered.window),
                images: offered.as_ref().and_then(|offered| offered.images),
                thinking: offered.as_ref().and_then(|offered| offered.thinking),
                tools: offered.as_ref().and_then(|offered| offered.tools),
                web_search: offered.as_ref().map(|offered| crate::models::runs_web_search(policy, search.is_some(), Some(offered))),
                thinking_levels: offered.map(|offered| offered.thinking_levels).filter(|levels| !levels.is_empty()),
                max_parallel: llm.then(|| row.max_parallel.unwrap_or(1)),
            },
        ));
    }

    // A bundle is named in the policy; the rows in it are checked for the
    // hosted-API rule only, not by their own ids.
    if policy.allows_service(ServiceKind::Llm) {
        let models = llm_models(rows);
        for bundle in bundles.iter().filter(|bundle| policy.lists(&bundle.id)) {
            let usable: Vec<_> = bundle.rows(&models).into_iter().filter(|row| policy.allows_url(&row.url)).collect();
            let Some(first) = usable.first() else { continue };
            let off = disabled.bundle_off(&bundle.id);
            let heard_of = |row: &LlmModel| health_of(row.provider.as_str(), &row.url).filter(|_| !off && !disabled.llm_off(row));
            let off_state = |row: &LlmModel| if off || disabled.llm_off(row) { Some(Reach::Down) } else { None };
            let states: Vec<Reach> = usable.iter().map(|row| off_state(row).unwrap_or_else(|| heard_of(row).map_or(Reach::Unknown, |health| health.state))).collect();
            let state = if states.contains(&Reach::Up) {
                Reach::Up
            } else if states.contains(&Reach::Unknown) {
                Reach::Unknown
            } else {
                Reach::Down
            };
            let latency_ms = usable.iter().filter_map(|row| heard_of(row).filter(|health| health.state == Reach::Up).and_then(|health| health.latency_ms)).min();
            let least = crate::models::bundle_abilities(&usable, heard);
            listed.push((
                ServiceKind::Llm,
                state,
                RowInfo {
                    id: bundle.id.clone(),
                    service: first.provider.as_str().to_string(),
                    kind: ServiceKind::Llm,
                    state,
                    external: crate::models::reaches_out(&usable),
                    latency_ms,
                    model: Some(first.model.clone()),
                    label: Some(bundle.display_label().to_string()),
                    context_length: least.as_ref().and_then(|least| least.window),
                    images: least.as_ref().and_then(|least| least.images),
                    thinking: least.as_ref().and_then(|least| least.thinking),
                    tools: least.as_ref().and_then(|least| least.tools),
                    web_search: Some(crate::models::runs_web_search(policy, search.is_some(), least.as_ref())),
                    thinking_levels: least.map(|least| least.thinking_levels).filter(|levels| !levels.is_empty()),
                    max_parallel: Some(usable.iter().map(|row| row.max_parallel as u32).sum()),
                },
            ));
        }
    }

    let services = ServiceKind::ALL
        .into_iter()
        .filter(|kind| policy.allows_service(*kind))
        .map(|kind| {
            // The upscaler is a program of this machine, not a row: there when it is installed. The
            // search is its SearXNG: there when the configuration names one, as the round found it.
            let states: Vec<Reach> = match kind {
                ServiceKind::Upscale if upscale_offered => vec![Reach::Up],
                ServiceKind::Search => search.into_iter().collect(),
                _ => listed.iter().filter(|(of, _, _)| *of == kind).map(|(_, state, _)| *state).collect(),
            };
            let (rows, up, unknown) = count(&states);
            ServiceInfo { kind, state: availability(rows, up, unknown), rows, up }
        })
        .collect();

    Capabilities {
        router: RouterInfo { version: env!("CARGO_PKG_VERSION").to_string(), public_url: public_url.map(str::to_string), checked_at: liveness.checked_at },
        token: TokenInfo {
            id: token.id.clone(),
            name: token.name.clone(),
            default_class: policy.default_class,
            max_class: policy.max_class,
            classes: policy.classes(),
            concurrency: policy.concurrency,
            rate_per_minute: policy.rate_per_minute,
            external_providers: policy.external_providers,
            jobs: policy.jobs,
            memo: policy.memo,
        },
        services,
        rows: listed.into_iter().map(|(_, _, row)| row).collect(),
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
        {"service": "ollama", "url": "http://127.0.0.1:11435", "model": "solo-model", "id": "solo", "label": "Solo", "group": "gpu2"},
        {"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"},
        {"service": "face", "url": "http://127.0.0.1:8602", "id": "faces", "group": "gpu1"}
    ]"#;

    fn token(policy: &str) -> TokenRecord {
        TokenRecord { id: "t1".to_string(), name: "app".to_string(), policy: Policy::parse(policy).unwrap(), created_at: 0, revoked_at: None, disabled_at: None }
    }

    fn built(policy: &str) -> serde_json::Value {
        built_with(policy, &crate::disabled::Disabled::default())
    }

    fn built_with(policy: &str, disabled: &crate::disabled::Disabled) -> serde_json::Value {
        let rows = crate::endpoints::parse(TABLE).unwrap();
        let bundles = vec![ModelBundle { id: "gemma".to_string(), label: None, members: vec!["local".to_string(), "cloud".to_string()] }];
        let liveness = Liveness::default();
        liveness.found("ollama", "http://127.0.0.1:11434", Reach::Up);
        liveness.found("openai", "https://api.openai.com/v1", Reach::Down);
        liveness.found("yomitoku", "http://127.0.0.1:8601", Reach::Down);
        serde_json::to_value(build(&token(policy), &rows, &bundles, disabled, &liveness.snapshot(), &Heard::testing(Default::default()), Some("https://ai.example.com"), false, None)).unwrap()
    }

    fn ids(answer: &serde_json::Value) -> Vec<&str> {
        answer["rows"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect()
    }

    /// The token's policy narrows the answer: kinds of service, ids, and a
    /// hosted API only when it may reach one.
    #[test]
    fn the_answer_is_cut_to_the_policy() {
        let everything = built(r#"{"models": ["*"], "services": ["llm", "ocr", "faces"], "external_providers": true}"#);
        // The bundle is one row to the caller; the rows it holds are not listed.
        assert_eq!(ids(&everything), ["solo", "ocr", "faces", "gemma"]);
        let gemma = &everything["rows"][3];
        assert_eq!((gemma["kind"].as_str(), gemma["state"].as_str(), gemma["external"].as_bool()), (Some("llm"), Some("up"), Some(true)), "one of its rows is a hosted API");
        assert_eq!(gemma["label"], "gemma");
        assert_eq!(gemma["max_parallel"], 2, "what its rows take at once, together");
        assert!(everything.get("bundles").is_none());
        let keys = |row: &serde_json::Value| row.as_object().unwrap().keys().cloned().collect::<std::collections::BTreeSet<_>>();
        assert_eq!(keys(gemma), keys(&everything["rows"][0]), "shaped as a row of the same kind is");
        let llm = everything["services"].as_array().unwrap().iter().find(|service| service["kind"] == "llm").unwrap();
        assert_eq!((llm["rows"].as_u64(), llm["up"].as_u64()), (Some(2), Some(1)), "a bundle counts as one: the solo row is not asked yet, the bundle answers");

        let local = built(r#"{"models": ["*"], "services": ["llm"]}"#);
        assert_eq!(ids(&local), ["solo", "gemma"], "no OCR without the kind");
        assert_eq!(local["rows"][1]["external"], false, "the bundle's hosted row is left out of it, and with it what could leave the network");

        let by_id = built(r#"{"models": ["ocr"], "services": ["llm", "ocr"]}"#);
        assert_eq!(ids(&by_id), ["ocr"], "a bundle is not listed in the policy's models");

        let by_bundle = built(r#"{"models": ["gemma"], "services": ["llm"]}"#);
        assert_eq!(ids(&by_bundle), ["gemma"], "the bundle's rows are used through it, not by their own ids");

        let none = built("{}");
        assert!(none["rows"].as_array().unwrap().is_empty() && none["services"].as_array().unwrap().is_empty());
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
        assert_eq!(rows[0]["state"], "unknown");
        assert_eq!(rows[0]["model"], "solo-model");
        assert_eq!(rows[0]["max_parallel"], 1);
        assert_eq!(rows[0]["external"], false);
        assert!(rows[1].get("model").is_none(), "an OCR row has no model fields");
        let gemma = rows.last().unwrap();
        assert_eq!((gemma["id"].as_str(), gemma["state"].as_str(), gemma["model"].as_str(), gemma["context_length"].as_u64()), (Some("gemma"), Some("up"), Some("gemma4"), Some(32768)));
    }

    /// What the admin turned off is still listed, as `down`; a bundle with a row
    /// that is not off answers through it.
    #[test]
    fn what_is_off_is_said_down() {
        let policy = r#"{"models": ["*"], "services": ["llm", "ocr"], "external_providers": true}"#;
        let mut disabled = crate::disabled::Disabled::default();
        disabled.groups.insert("gpu1".to_string());
        let answer = built_with(policy, &disabled);
        assert_eq!(ids(&answer), ["solo", "ocr", "gemma"], "nothing is left out");
        let rows = answer["rows"].as_array().unwrap();
        assert_eq!(rows[1]["state"], "down", "the OCR row is in the group");
        assert_eq!(rows[2]["state"], "down", "the bundle's row that answered is off, and the other is down");
        assert!(rows[2]["latency_ms"].is_null(), "the time of a row that is off is not the bundle's");
        disabled.bundles.insert("gemma".to_string());
        disabled.groups.clear();
        let answer = built_with(policy, &disabled);
        assert_eq!(answer["rows"][2]["state"], "down");
        assert_eq!(answer["rows"][1]["state"], "down", "as the round found it");
        assert_eq!(answer["rows"][0]["state"], "unknown");
    }

    /// The search is the machine's SearXNG: one place, there as the round found it when the
    /// configuration names one, `unavailable` when it does not, and not the token's when its
    /// policy does not list `search`.
    #[test]
    fn the_search_is_the_machines_searxng() {
        let rows = crate::endpoints::parse(TABLE).unwrap();
        let state = |policy: &str, search: Option<Reach>| {
            let answer = serde_json::to_value(build(&token(policy), &rows, &[], &crate::disabled::Disabled::default(), &Liveness::default().snapshot(), &Heard::testing(Default::default()), None, false, search)).unwrap();
            answer["services"].as_array().unwrap().iter().find(|service| service["kind"] == "search").map(|service| (service["state"].as_str().unwrap().to_string(), service["rows"].as_u64().unwrap(), service["up"].as_u64().unwrap()))
        };
        let with = r#"{"services": ["search"]}"#;
        assert_eq!(state(with, Some(Reach::Up)), Some(("up".to_string(), 1, 1)));
        assert_eq!(state(with, Some(Reach::Unknown)), Some(("unknown".to_string(), 1, 0)), "not asked yet");
        assert_eq!(state(with, Some(Reach::Down)), Some(("down".to_string(), 1, 0)));
        assert_eq!(state(with, None), Some(("unavailable".to_string(), 0, 0)), "no SearXNG on this machine");
        assert_eq!(state(r#"{"services": ["llm"]}"#, Some(Reach::Up)), None, "a token whose policy does not list it");
    }

    /// The answer carries the token's limits and nothing of the table's
    /// infrastructure: no URL, no key, no group.
    #[test]
    fn the_answer_has_no_address_and_no_key() {
        let answer = built(r#"{"models": ["*"], "services": ["llm", "ocr"], "external_providers": true, "default_class": "user_job", "max_class": "user_job"}"#);
        let text = answer.to_string();
        for secret in ["KEY-1", "KEY-2", "127.0.0.1", "api.openai.com", "gpu1", "\"url\"", "\"group\"", "api_key"] {
            assert!(!text.contains(secret), "{secret} is in the answer: {text}");
        }
        assert_eq!(answer["router"]["public_url"], "https://ai.example.com");
        assert_eq!(answer["token"]["classes"], serde_json::json!(["user_job", "batch"]));
        assert_eq!(answer["token"]["concurrency"]["interactive"], 4);
        assert_eq!(answer["rows"][2]["external"], true, "the bundle, for one of its rows is a hosted API");
    }
}
