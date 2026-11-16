//! The models a token can name: the LLM rows and the bundles its policy lists
//! (ai-router-2026-11-01.md sections 5 and 6). A bundle is one model to a
//! caller (bundle-is-one-model-2026-11-16.md): its entry is shaped as a row's,
//! and the rows it holds are not models of their own, so neither the list nor
//! a request's `model` shows or takes them. `GET /v1/models` shows them, and
//! a request's `model` is resolved to one of them here, by the same rule as
//! `capabilities`: a row by its id, a bundle by its name, a row on a hosted API
//! only for a token that may reach one. What a row offers (its window, images,
//! thinking, tools) is what its server said in the last liveness round, read
//! with its row of the table as its calls read it (`row_facts`); a bundle offers
//! the least of its rows'.

use crate::capabilities::Availability;
use crate::liveness::{Reach, Snapshot};
use crate::policy::{Policy, ServiceKind};
use crate::row_facts::Heard;
use ai_router_core::config::{llm_models, AiEndpoint, LlmModel, RowReach, ThinkingLevel, ThinkingSupport};
use ai_router_core::llm_bundles::ModelBundle;
use llm_wire::llm::Abilities;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;

/// What a request's `model` came to.
#[derive(Debug, Clone)]
pub enum Target {
    Row(LlmModel),
    /// A bundle and its rows the token may use, in the bundle's order. Not
    /// empty.
    Bundle { bundle: ModelBundle, members: Vec<LlmModel> },
}

impl Target {
    /// The name the caller used: a row's id or the bundle's.
    pub fn name(&self) -> &str {
        match self {
            Target::Row(row) => &row.id,
            Target::Bundle { bundle, .. } => &bundle.id,
        }
    }

    /// Every row that may answer: the row, or the bundle's members.
    pub fn rows(&self) -> Vec<&LlmModel> {
        match self {
            Target::Row(row) => vec![row],
            Target::Bundle { members, .. } => members.iter().collect(),
        }
    }
}

/// What a bundle offers: the least of what its rows do (`Heard::abilities`,
/// `llm_bundles::least`). `None` for no rows.
pub fn bundle_abilities(rows: &[&LlmModel], heard: &Heard) -> Option<Abilities> {
    ai_router_core::llm_bundles::least(rows.iter().map(|row| heard.abilities(row)))
}

/// Whether what is sent to `rows` (a row, or a bundle's rows the token may
/// use) may leave the operator's network: one of them is on a hosted API.
/// `external` in `/v1/models` and in `capabilities`' bundles.
pub fn reaches_out(rows: &[&LlmModel]) -> bool {
    rows.iter().any(|row| row.reach() == RowReach::HostedApi)
}

/// The ids of the rows some bundle holds. A caller does not see them: they are
/// the bundle's, and the bundle is one model.
pub fn held_by_a_bundle(bundles: &[ModelBundle]) -> HashSet<&str> {
    bundles.iter().flat_map(|bundle| bundle.members.iter().map(String::as_str)).collect()
}

/// The bundle `name` and its usable rows, if the policy lists it and any row
/// of it can be used.
fn bundle_target(policy: &Policy, models: &[LlmModel], bundles: &[ModelBundle], name: &str) -> Option<Target> {
    let bundle = bundles.iter().find(|bundle| bundle.id == name).filter(|bundle| policy.lists(&bundle.id))?;
    let members: Vec<LlmModel> = bundle.rows(models).into_iter().filter(|row| policy.allows_url(&row.url)).cloned().collect();
    (!members.is_empty()).then(|| Target::Bundle { bundle: bundle.clone(), members })
}

fn row_target(policy: &Policy, models: &[LlmModel], bundles: &[ModelBundle], name: &str) -> Option<Target> {
    let held = held_by_a_bundle(bundles);
    models
        .iter()
        .find(|row| row.id == name)
        .filter(|row| !held.contains(row.id.as_str()) && policy.lists(&row.id) && policy.allows_url(&row.url))
        .map(|row| Target::Row(row.clone()))
}

/// What `name` is for a token with `policy`: a row it may use, or a bundle it
/// may use. `None` for a name the table does not have, one the policy does not
/// list, one a token may not reach, and a row a bundle holds (the caller cannot
/// tell which).
pub fn resolve(policy: &Policy, rows: &[AiEndpoint], bundles: &[ModelBundle], name: &str) -> Option<Target> {
    if !policy.allows_service(ServiceKind::Llm) {
        return None;
    }
    let models = llm_models(rows);
    let name = name.trim();
    row_target(policy, &models, bundles, name).or_else(|| bundle_target(policy, &models, bundles, name))
}

/// One entry of `GET /v1/models`: OpenAI's fields and Anthropic's together, so
/// either family's SDK reads the same list.
#[derive(Debug, Serialize)]
pub struct ModelEntry {
    pub id: String,
    pub object: &'static str,
    #[serde(rename = "type")]
    pub kind_of_object: &'static str,
    pub created: i64,
    pub created_at: &'static str,
    pub owned_by: &'static str,
    pub display_name: String,
    /// Whether it answers now (`up`, `down`, `unknown`, `unavailable`).
    pub state: Availability,
    /// On a hosted API (a bundle: one of its rows): what is sent to it may
    /// leave the operator's network.
    pub external: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSupport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_levels: Option<Vec<ThinkingLevel>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    /// The server tools the compatible API runs for it, in the form of
    /// Anthropic's Models API: `{"server_tools": {"supported", "web_search":
    /// {"supported"}, "code_execution": {"supported": false}}}`.
    pub capabilities: Value,
}

/// Whether the compatible API runs the server tool `web_search` for a row or a
/// bundle that offers `abilities`, for a token of `policy` on a machine that
/// has a SearXNG (`searxng`): the policy lists `search`, and the model calls
/// tools, or is not known not to. A row whose model calls none is refused it
/// (`web_search_not_supported`). What `/v1/models` and `capabilities` say.
pub fn runs_web_search(policy: &Policy, searxng: bool, abilities: Option<&Abilities>) -> bool {
    policy.allows_service(ServiceKind::Search) && searxng && abilities.is_some_and(|abilities| abilities.tools != Some(false))
}

/// `capabilities` of an entry: the server tools, as Anthropic's Models API
/// says them. The router runs no code, so `code_execution` is never there.
fn capabilities_of(web_search: bool) -> Value {
    json!({"server_tools": {"supported": web_search, "web_search": {"supported": web_search}, "code_execution": {"supported": false}}})
}

fn entry(id: &str, display_name: &str, state: Availability, rows: &[&LlmModel], abilities: Option<Abilities>, web_search: bool) -> ModelEntry {
    ModelEntry {
        id: id.to_string(),
        object: "model",
        kind_of_object: "model",
        created: 0,
        created_at: "1970-01-01T00:00:00Z",
        owned_by: "ai-router",
        display_name: display_name.to_string(),
        state,
        external: reaches_out(rows),
        context_length: abilities.as_ref().and_then(|least| least.window),
        images: abilities.as_ref().and_then(|least| least.images),
        thinking: abilities.as_ref().and_then(|least| least.thinking),
        tools: abilities.as_ref().and_then(|least| least.tools),
        thinking_levels: abilities.map(|least| least.thinking_levels).filter(|levels| !levels.is_empty()),
        capabilities: capabilities_of(web_search),
    }
}

fn availability_of(states: &[Reach]) -> Availability {
    let up = states.iter().filter(|state| **state == Reach::Up).count();
    let unknown = states.iter().filter(|state| **state == Reach::Unknown).count();
    match (states.len(), up, unknown) {
        (0, _, _) => Availability::Unavailable,
        (_, 0, 0) => Availability::Down,
        (_, 0, _) => Availability::Unknown,
        _ => Availability::Up,
    }
}

fn reach(liveness: &Snapshot, row: &LlmModel) -> Reach {
    liveness
        .servers
        .iter()
        .find(|health| health.service == row.provider.as_str() && health.url.trim_end_matches('/') == row.url.trim_end_matches('/'))
        .map_or(Reach::Unknown, |health| health.state)
}

/// The models the token can name: the rows no bundle holds, then the bundles,
/// as the policy lists them, with what the last round found of them (`liveness`, `heard`).
/// `searxng`: the machine has a SearXNG.
pub fn listing(policy: &Policy, rows: &[AiEndpoint], bundles: &[ModelBundle], liveness: &Snapshot, heard: &Heard, searxng: bool) -> Vec<ModelEntry> {
    if !policy.allows_service(ServiceKind::Llm) {
        return Vec::new();
    }
    let models = llm_models(rows);
    let held = held_by_a_bundle(bundles);
    let mut listed: Vec<ModelEntry> = models
        .iter()
        .filter(|row| !held.contains(row.id.as_str()) && policy.lists(&row.id) && policy.allows_url(&row.url))
        .map(|row| {
            let abilities = heard.abilities(row);
            let web_search = runs_web_search(policy, searxng, Some(&abilities));
            entry(&row.id, &row.label, availability_of(&[reach(liveness, row)]), &[row], Some(abilities), web_search)
        })
        .collect();
    for bundle in bundles {
        let Some(Target::Bundle { members, .. }) = bundle_target(policy, &models, bundles, &bundle.id) else {
            continue;
        };
        let members: Vec<&LlmModel> = members.iter().collect();
        let states: Vec<Reach> = members.iter().map(|row| reach(liveness, row)).collect();
        let abilities = bundle_abilities(&members, heard);
        let web_search = runs_web_search(policy, searxng, abilities.as_ref());
        listed.push(entry(&bundle.id, bundle.display_label(), availability_of(&states), &members, abilities, web_search));
    }
    listed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<AiEndpoint> {
        crate::endpoints::parse(
            r#"[
                {"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1", "images": true, "context_length": 32768},
                {"service": "openai", "url": "https://api.openai.com/v1", "model": "gemma4", "id": "cloud", "group": "cloud", "images": false, "context_length": 8192},
                {"service": "openai", "url": "http://127.0.0.1:11435/v1", "model": "solo", "id": "solo", "group": "gpu2", "images": false, "context_length": 16384},
                {"service": "yomitoku", "url": "http://127.0.0.1:8601", "id": "ocr", "group": "gpu1"}
            ]"#,
        )
        .unwrap()
    }

    fn bundles() -> Vec<ModelBundle> {
        vec![ModelBundle { id: "gemma".into(), label: Some("Gemma 4".into()), members: vec!["local".into(), "cloud".into()] }]
    }

    fn ids(listed: &[ModelEntry]) -> Vec<&str> {
        listed.iter().map(|entry| entry.id.as_str()).collect()
    }

    /// A name is a row the policy lists, or a bundle it lists; a hosted row is
    /// the token's only with `external_providers`; the OCR row is no model; a
    /// row a bundle holds is the bundle's, and not a name of its own.
    #[test]
    fn a_name_is_resolved_by_the_policy() {
        let rows = table();
        let wide = Policy::parse(r#"{"models": ["*"], "services": ["llm", "ocr"], "external_providers": true}"#).unwrap();
        assert!(matches!(resolve(&wide, &rows, &bundles(), "solo"), Some(Target::Row(_))));
        assert!(resolve(&wide, &rows, &bundles(), "local").is_none() && resolve(&wide, &rows, &bundles(), "cloud").is_none(), "the bundle's rows are not names");
        assert!(matches!(resolve(&wide, &rows, &[], "local"), Some(Target::Row(_))), "they are, without the bundle");
        match resolve(&wide, &rows, &bundles(), "gemma") {
            Some(Target::Bundle { members, .. }) => assert_eq!(members.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["local", "cloud"]),
            other => panic!("{other:?}"),
        }
        assert!(resolve(&wide, &rows, &bundles(), "ocr").is_none(), "an OCR row is not a model");
        assert!(resolve(&wide, &rows, &bundles(), "nobody").is_none());

        let local = Policy::parse(r#"{"models": ["*"], "services": ["llm"]}"#).unwrap();
        assert!(resolve(&local, &rows, &[], "cloud").is_none(), "no hosted API without external_providers");
        match resolve(&local, &rows, &bundles(), "gemma") {
            Some(Target::Bundle { members, .. }) => assert_eq!(members.len(), 1, "the hosted member is left out of the bundle"),
            other => panic!("{other:?}"),
        }

        let by_bundle = Policy::parse(r#"{"models": ["gemma"], "services": ["llm"], "external_providers": true}"#).unwrap();
        assert!(resolve(&by_bundle, &rows, &bundles(), "local").is_none(), "the rows are used through the bundle only");
        assert!(resolve(&by_bundle, &rows, &bundles(), "gemma").is_some());

        let no_llm = Policy::parse(r#"{"models": ["*"], "services": ["ocr"]}"#).unwrap();
        assert!(resolve(&no_llm, &rows, &bundles(), "local").is_none());
    }

    /// A bundle offers the least of its rows'.
    #[test]
    fn a_bundle_offers_the_least_of_its_rows() {
        let wide = Policy::parse(r#"{"models": ["*"], "services": ["llm"], "external_providers": true}"#).unwrap();
        let listed = listing(&wide, &table(), &bundles(), &Snapshot::default(), &Heard::testing(Default::default()), false);
        assert_eq!(ids(&listed), ["solo", "gemma"], "the bundle's rows are not listed: the bundle is one model");
        let gemma = listed.last().unwrap();
        assert_eq!(gemma.display_name, "Gemma 4");
        assert_eq!(gemma.context_length, Some(8192), "the shortest window");
        assert_eq!(gemma.images, Some(false), "a row that takes no images takes them from the bundle");
        assert!(gemma.external, "one of its rows is a hosted API");
        assert_eq!(listed[0].context_length, Some(16384));
        assert!(!listed[0].external);
        let local = Policy::parse(r#"{"models": ["*"], "services": ["llm"]}"#).unwrap();
        let listed = listing(&local, &table(), &bundles(), &Snapshot::default(), &Heard::testing(Default::default()), false);
        assert!(!listed.last().unwrap().external, "the hosted row is not the token's, nor is it the bundle's for it");

        let json = serde_json::to_value(gemma).unwrap();
        assert_eq!((json["object"].as_str(), json["type"].as_str()), (Some("model"), Some("model")));
        assert_eq!(json["state"], "unknown", "not asked yet");
        assert!(json.get("tools").is_none(), "no server was heard, and a row says nothing of it");
        // Nothing of the entry says it is a bundle: it is shaped as a row's.
        let solo = serde_json::to_value(&listed[0]).unwrap();
        let (mut ours, mut theirs): (Vec<_>, Vec<_>) = (json.as_object().unwrap().keys().collect(), solo.as_object().unwrap().keys().collect());
        ours.sort();
        theirs.sort();
        assert_eq!(ours, theirs);
        assert!(json.get("kind").is_none() && json.get("members").is_none() && json.get("rows").is_none());
    }

    /// A bundle calls tools only if every row of it does, as its rows' servers
    /// said in the last round; one whose server said nothing leaves it unknown.
    #[test]
    fn a_bundle_calls_tools_if_all_its_rows_do() {
        use llm_wire::llm::ModelFacts;
        let wide = Policy::parse(r#"{"models": ["*"], "services": ["llm"], "external_providers": true}"#).unwrap();
        let rows = llm_models(&table());
        let said = |tools: [Option<bool>; 2]| {
            let heard = rows.iter().zip(tools).map(|(row, tools)| (row, ModelFacts { tools, ..ModelFacts::default() }));
            let listed = listing(&wide, &table(), &bundles(), &Snapshot::default(), &Heard::testing(crate::row_facts::Register::with(heard)), false);
            listed.iter().map(|entry| entry.tools).collect::<Vec<_>>()
        };
        assert_eq!(said([Some(true), Some(true)]), [None, Some(true)]);
        // The server tool runs for a model that calls tools or may, for a token that searches.
        let searcher = Policy::parse(r#"{"models": ["*"], "services": ["llm", "search"], "external_providers": true}"#).unwrap();
        let searching = |tools: [Option<bool>; 2], searxng: bool| {
            let heard = rows.iter().zip(tools).map(|(row, tools)| (row, ModelFacts { tools, ..ModelFacts::default() }));
            let listed = listing(&searcher, &table(), &bundles(), &Snapshot::default(), &Heard::testing(crate::row_facts::Register::with(heard)), searxng);
            listed.iter().map(|entry| entry.capabilities["server_tools"]["web_search"]["supported"].as_bool().unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(searching([Some(true), None], true), [true, true]);
        assert_eq!(searching([Some(true), Some(false)], true), [true, false], "a bundle with a row that calls no tools");
        assert_eq!(searching([Some(true), Some(true)], false), [false, false], "no SearXNG on the machine");
        let listed = listing(&wide, &table(), &bundles(), &Snapshot::default(), &Heard::testing(Default::default()), true);
        assert!(listed.iter().all(|entry| entry.capabilities["server_tools"]["web_search"]["supported"] == false), "a token whose policy does not list search");
        assert_eq!(said([Some(true), Some(false)]), [None, Some(false)]);
        assert_eq!(said([Some(true), None]), [None, None]);
    }
}
