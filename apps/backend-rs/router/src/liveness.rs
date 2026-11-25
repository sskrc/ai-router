//! Whether each server of the endpoint table answers, found by one background
//! round every [`INTERVAL`] and read by the requests, which never ask a server
//! themselves. The same way a calling app's liveness round does it
//! (ai-liveness-polling-2026-10-18.md): a request that waited for the slowest
//! server's answer was how one unreachable row took a model switcher away.
//!
//! The table is read again at the start of every round, so what the admin CLI
//! imports is probed without restarting the server; a row not probed yet is
//! `unknown` until then. The machine's SearXNG (`[search]`), which no row
//! stands for, is asked in the same round (`search`). Once the states are
//! out, the round asks the servers that answered what they have: the engines
//! (`engine_info`) and the LLM rows' models (`row_facts`).

use crate::db::Db;
use crate::util::now_ms;
use parking_lot::RwLock;
use ai_router_core::ai_service_client::{yue2_turbo::Yue2Turbo, AiService, ProbeOutcome, StatusProbe};
use ai_router_core::config::AiEndpoint;
use ai_router_core::embedding_server::EmbeddingServer;
use llm_wire::llm::{LlmHttp, ModelCatalog, ServerState};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Between rounds.
pub const INTERVAL: Duration = Duration::from_secs(15);
/// What one probe waits, well inside the interval.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// What the last round found of a server: the client's type, which the
/// capabilities answer carries.
pub use ai_router_client::Reach;

/// One server (a service at a URL) as the last round found it.
#[derive(Debug, Clone, PartialEq)]
pub struct Health {
    pub service: String,
    pub url: String,
    pub state: Reach,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
    pub version: Option<String>,
    /// An AI service running an inference: healthy, only occupied.
    pub busy: Option<bool>,
    /// An AI service: whether its model is in memory.
    pub loaded: Option<bool>,
    /// An Ollama: the models it holds in memory.
    pub resident: Option<Vec<String>>,
    pub checked_at: Option<i64>,
    pub changed_at: Option<i64>,
}

impl Health {
    fn new(service: &str, url: &str) -> Self {
        Self {
            service: service.to_string(),
            url: url.to_string(),
            state: Reach::Unknown,
            latency_ms: None,
            error: None,
            version: None,
            busy: None,
            loaded: None,
            resident: None,
            checked_at: None,
            changed_at: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Snapshot {
    /// When the last round finished; none before the first.
    pub checked_at: Option<i64>,
    pub servers: Vec<Health>,
}

/// The register: [`run`] fills it, the handlers read it.
#[derive(Default)]
pub struct Liveness {
    snapshot: RwLock<Arc<Snapshot>>,
    /// What the engines of the rows that answered said they can do
    /// (`engine_info`), found in the same round.
    engines: RwLock<Arc<crate::engine_info::Register>>,
    /// What the servers of the LLM rows that answered said of their models
    /// (`row_facts`), found in the same round.
    row_facts: RwLock<Arc<crate::row_facts::Register>>,
    /// What the models were found to do when the admin tried them (`model_checks`): a copy of `router.db`'s,
    /// read at the start and again after each trial.
    checks: RwLock<Arc<crate::model_checks::Checks>>,
    /// The servers this router is itself in the middle of a held request to (TripoSR's
    /// `POST /generate`), by URL, with how many: an engine that answers its status only between
    /// inferences is not down while we wait for it ([`Liveness::hold`]).
    held: parking_lot::Mutex<std::collections::HashMap<String, usize>>,
    /// When a held request to a URL was last let go: a round that began while it was held, and ends
    /// after, may have been given no answer for it, so it is not found down on that round either.
    released: parking_lot::Mutex<std::collections::HashMap<String, Instant>>,
}

/// How long the time a request was let go is remembered: far longer than a round.
const RELEASED_KEPT: Duration = Duration::from_secs(600);

/// A request this router holds open to a server; the server is not found down for as long as it is held.
pub struct Held {
    liveness: Arc<Liveness>,
    url: String,
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut held = self.liveness.held.lock();
        if let Some(count) = held.get_mut(&self.url) {
            *count -= 1;
            if *count == 0 {
                held.remove(&self.url);
            }
        }
        drop(held);
        let mut released = self.liveness.released.lock();
        let now = Instant::now();
        released.retain(|_, at| now.duration_since(*at) < RELEASED_KEPT);
        released.insert(self.url.clone(), now);
    }
}

/// The choice among a bundle's rows (`ai_router_core::llm_bundles::choose_member`)
/// reads the register as it is: a server not asked yet counts as up.
impl ai_router_core::row_choice::RowLiveness for Liveness {
    fn answers(&self, service: &str, url: &str) -> bool {
        self.reach_of(service, url) != Reach::Down
    }
}

fn same_url(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

impl Liveness {
    /// What the last round found, as the handlers see it: a server that did not answer while this
    /// router holds a request open to it ([`Self::hold`]) is up and busy (the capabilities and the
    /// model list say what a new job would find).
    pub fn snapshot(&self) -> Arc<Snapshot> {
        let found = self.raw_snapshot();
        if self.held.lock().is_empty() {
            return found;
        }
        let mut servers = found.servers.clone();
        for health in &mut servers {
            self.apply_held(health, None);
        }
        Arc::new(Snapshot { checked_at: found.checked_at, servers })
    }

    /// The last round as it was found, with nothing laid over it.
    fn raw_snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.read().clone()
    }

    /// What the engines said they can do in the last round.
    pub fn engines(&self) -> Arc<crate::engine_info::Register> {
        self.engines.read().clone()
    }

    /// The tests' round: the engines said `register`.
    #[cfg(test)]
    pub fn learned(&self, register: crate::engine_info::Register) {
        *self.engines.write() = Arc::new(register);
    }

    /// What the LLM rows' servers said of their models in the last round.
    pub fn row_facts(&self) -> Arc<crate::row_facts::Register> {
        self.row_facts.read().clone()
    }

    /// What the models were found to do when tried (`model_checks`).
    pub fn checks(&self) -> Arc<crate::model_checks::Checks> {
        self.checks.read().clone()
    }

    /// Take `checks` as what the models were found to do (read from `router.db`).
    pub fn set_checks(&self, checks: crate::model_checks::Checks) {
        *self.checks.write() = Arc::new(checks);
    }

    /// The tests' round: the LLM rows' servers said `register`.
    #[cfg(test)]
    pub fn heard(&self, register: crate::row_facts::Register) {
        *self.row_facts.write() = Arc::new(register);
    }

    /// What the last round found of the server `service` at `url`.
    pub fn reach_of(&self, service: &str, url: &str) -> Reach {
        self.health_of(service, url).map_or(Reach::Unknown, |health| health.state)
    }

    /// The server `service` at `url` as the last round found it; but one that did not answer while this
    /// router holds a request open to it ([`Self::hold`]) is up and busy: it answered the request.
    pub fn health_of(&self, service: &str, url: &str) -> Option<Health> {
        let mut health = self.snapshot.read().servers.iter().find(|health| health.service == service && same_url(&health.url, url)).cloned()?;
        self.apply_held(&mut health, None);
        Some(health)
    }

    /// Note a request held open to `url` until the returned guard is dropped.
    pub fn hold(self: &Arc<Self>, url: &str) -> Held {
        let url = url.trim().trim_end_matches('/').to_string();
        *self.held.lock().entry(url.clone()).or_default() += 1;
        Held { liveness: self.clone(), url }
    }

    /// A server found down is up and busy if a request is held open to it now, or, for a round that began at
    /// `round_started`, if one was let go since: the round's question may have been left waiting by the engine.
    fn apply_held(&self, health: &mut Health, round_started: Option<Instant>) {
        let url = health.url.trim().trim_end_matches('/');
        let held = self.held.lock().contains_key(url) || round_started.is_some_and(|start| self.released.lock().get(url).is_some_and(|at| *at >= start));
        if health.state == Reach::Down && held {
            health.state = Reach::Up;
            health.busy = Some(true);
            health.error = None;
        }
    }

    /// What the last round found of the machine's SearXNG (`unknown` before it
    /// was asked, and on a machine without one).
    pub fn search_reach(&self) -> Reach {
        self.snapshot.read().servers.iter().find(|health| health.service == crate::search::LIVENESS_NAME).map_or(Reach::Unknown, |health| health.state)
    }

    /// Take a round's results (`round_ended`), or the list of what the next
    /// round will ask. A server whose state did not change keeps the time it
    /// changed.
    fn publish(&self, mut servers: Vec<Health>, now: i64, round_ended: bool) {
        let previous = self.raw_snapshot();
        for health in &mut servers {
            let before = previous.servers.iter().find(|old| old.service == health.service && same_url(&old.url, &health.url));
            health.changed_at = match before {
                Some(old) if old.state == health.state => old.changed_at,
                _ if health.state == Reach::Unknown => None,
                _ => Some(now),
            };
        }
        let asked = servers.iter().any(|health| health.checked_at.is_some());
        let checked_at = if round_ended && asked { Some(now) } else { previous.checked_at };
        *self.snapshot.write() = Arc::new(Snapshot { checked_at, servers });
    }

    /// A round's results, published: a server found down that this router held a request open to, at any time
    /// since the round began, is up and busy (the engine may have left the round's question waiting).
    fn finish_round(&self, mut found: Vec<Health>, round_started: Instant) {
        for health in &mut found {
            self.apply_held(health, Some(round_started));
        }
        self.publish(found, now_ms(), true);
    }

    /// The tests' round: the server `service` at `url` was found `state`.
    #[cfg(test)]
    pub fn found(&self, service: &str, url: &str, state: Reach) {
        let mut health = Health::new(service, url);
        health.state = state;
        health.checked_at = Some(now_ms());
        let mut servers = self.raw_snapshot().servers.clone();
        servers.retain(|old| !(old.service == service && same_url(&old.url, url)));
        servers.push(health);
        self.publish(servers, now_ms(), true);
    }
}

/// What there is to ask: one server per (service, URL), the first row's key.
/// The table lists an LLM server once per model.
fn targets(rows: &[AiEndpoint]) -> Vec<AiEndpoint> {
    let mut servers: Vec<AiEndpoint> = Vec::new();
    for row in rows {
        match servers.iter_mut().find(|seen| seen.service == row.service && same_url(&seen.url, &row.url)) {
            Some(seen) => {
                if seen.api_key.is_none() {
                    seen.api_key = row.api_key.clone();
                }
            }
            None => servers.push(row.clone()),
        }
    }
    servers
}

/// The clients a probe uses: those of the rows' calls (`ai_router_core::http`),
/// the catalog the calls keep the LLM servers' answers in, and the machine's
/// SearXNG when there is one.
#[derive(Clone)]
pub struct Probes {
    pub llm: LlmHttp,
    pub ai: reqwest::Client,
    pub catalog: Arc<ModelCatalog<crate::completion::NoPull>>,
    pub search: Option<crate::search::Search>,
}

/// Probe every server every [`INTERVAL`]. Rounds do not overlap: the next
/// starts after this one ends.
pub async fn run(liveness: Arc<Liveness>, db: Db, probes: Probes) {
    loop {
        let table = {
            let db = db.clone();
            tokio::task::spawn_blocking(move || crate::endpoints::load(&db)).await
        };
        let rows = match table {
            Ok(Ok(rows)) => rows,
            Ok(Err(error)) => {
                tracing::error!(%error, "the endpoint table could not be read; the last answers stand");
                tokio::time::sleep(INTERVAL).await;
                continue;
            }
            Err(error) => {
                tracing::error!(%error, "reading the endpoint table failed");
                tokio::time::sleep(INTERVAL).await;
                continue;
            }
        };
        let servers = targets(&rows);
        let search = probes.search.as_ref();
        // What there is to ask, before anything answered: a row just imported
        // is `unknown`, not missing.
        let asked: Vec<Health> = {
            let previous = liveness.raw_snapshot();
            let kept = |service: &str, url: &str| previous.servers.iter().find(|old| old.service == service && same_url(&old.url, url)).cloned().unwrap_or_else(|| Health::new(service, url));
            servers.iter().map(|row| kept(&row.service, &row.url)).chain(search.map(|search| kept(crate::search::LIVENESS_NAME, search.url()))).collect()
        };
        liveness.publish(asked, now_ms(), false);
        let round_started = Instant::now();
        let (mut found, searched) = tokio::join!(futures::future::join_all(servers.iter().map(|row| probe(&probes, row))), probe_search(search));
        found.extend(searched);
        liveness.finish_round(found, round_started);
        // The engines and the LLM servers that answered are asked what they have:
        // after the round is published, so a slow one does not hold the states back.
        let previous = liveness.row_facts();
        let (engines, row_facts) = tokio::join!(
            crate::engine_info::warm(&probes, &rows, |row| liveness.reach_of(&row.service, &row.url), now_ms()),
            crate::row_facts::warm(&probes, &rows, |row| liveness.reach_of(row.provider.as_str(), &row.url), &previous),
        );
        *liveness.engines.write() = Arc::new(engines);
        *liveness.row_facts.write() = Arc::new(row_facts);
        tokio::time::sleep(INTERVAL).await;
    }
}

/// What an embedding row at a server that answers 404 to `/api/ai/status` is told:
/// the row's server is not the embedding service (embedding-not-resident-2026-11-15.md).
const NOT_AN_EMBEDDING_SERVICE: &str = "this server is not an embedding_service (404 at /api/ai/status): this AI-Router's embedding rows support only its own embedding_service, not a bare llama-server, Ollama or TEI";

pub(crate) async fn probe(probes: &Probes, row: &AiEndpoint) -> Health {
    let mut health = Health::new(&row.service, &row.url);
    health.checked_at = Some(now_ms());
    let started = Instant::now();
    let (state, error) = match row.llm_server(&probes.llm) {
        Some(server) => {
            let probe = server.probe(PROBE_TIMEOUT).await;
            health.latency_ms = Some(probe.latency_ms);
            match probe.state {
                ServerState::Up { version, resident, .. } => {
                    health.version = version;
                    health.resident = resident;
                    (Reach::Up, None)
                }
                ServerState::Refused { status, message } if message.is_empty() => (Reach::Down, Some(format!("HTTP {status}"))),
                ServerState::Refused { status, message } => (Reach::Down, Some(format!("HTTP {status}: {message}"))),
                ServerState::Down(error) => (Reach::Down, Some(error)),
            }
        }
        None if ai_router_core::ai_services::family_of(&row.service) == Some(ai_router_core::ai_services::Family::Yue2Turbo) => {
            match Yue2Turbo::new(probes.ai.clone(), &row.url, row.api_key_to_send().as_deref()).load(PROBE_TIMEOUT).await {
                Ok(load) if load.ready => {
                    health.busy = Some(load.active_requests + load.queue_depth > 0);
                    health.loaded = Some(true);
                    (Reach::Up, None)
                }
                Ok(_) => (Reach::Down, Some("not ready (loading its model)".to_string())),
                Err(error) => (Reach::Down, Some(error)),
            }
        }
        None if ai_router_core::ai_services::family_of(&row.service) == Some(ai_router_core::ai_services::Family::Embedding) => match EmbeddingServer::for_endpoint(row, &probes.llm) {
            Some(server) => {
                let probe = server.probe(PROBE_TIMEOUT).await;
                // The embedding service answers `/api/ai/status`; a server that does not (a bare
                // llama-server, Ollama, TEI) has no such path: say what it is, not only the 404.
                let not_ours = !row.is_hosted_api() && matches!(&probe.outcome, ProbeOutcome::Refused(status, _) if status.as_u16() == 404);
                if not_ours {
                    health.latency_ms = Some(probe.latency_ms);
                    (Reach::Down, Some(NOT_AN_EMBEDDING_SERVICE.to_string()))
                } else {
                    ai_service_state(&mut health, probe)
                }
            }
            None => (Reach::Down, Some("not an embedding row".to_string())),
        },
        None => match ai_router_core::ai_service_client::own_api::state_of(&probes.ai, row, PROBE_TIMEOUT).await {
            // An engine of its own API (`tts-wrapper`, `triposr`, `hyperflow`): asked in its own words, by the row's family.
            Some(Ok(state)) => {
                health.busy = state.busy;
                health.loaded = state.loaded;
                (Reach::Up, None)
            }
            Some(Err(error)) => (Reach::Down, Some(error)),
            None => ai_service_state(&mut health, AiService::new(probes.ai.clone(), &row.url, row.api_key_to_send().as_deref()).probe(PROBE_TIMEOUT).await),
        },
    };
    health.latency_ms = health.latency_ms.or(Some(started.elapsed().as_millis() as u64));
    health.state = state;
    health.error = error;
    health
}

/// The machine's SearXNG, asked at its `/healthz`; nothing on a machine without one.
async fn probe_search(search: Option<&crate::search::Search>) -> Option<Health> {
    let search = search?;
    let mut health = Health::new(crate::search::LIVENESS_NAME, search.url());
    health.checked_at = Some(now_ms());
    let started = Instant::now();
    (health.state, health.error) = search.probe(PROBE_TIMEOUT).await;
    health.latency_ms = Some(started.elapsed().as_millis() as u64);
    Some(health)
}

/// What an AI service's status probe says of it: up when it answered,
/// whatever it said.
fn ai_service_state(health: &mut Health, probe: StatusProbe) -> (Reach, Option<String>) {
    health.latency_ms = Some(probe.latency_ms);
    match probe.outcome {
        ProbeOutcome::Answered(payload) => {
            health.busy = payload.get("busy").and_then(Value::as_bool);
            health.loaded = payload.get("loaded").and_then(Value::as_bool);
            (Reach::Up, None)
        }
        // It answered: it is up, whatever it said.
        ProbeOutcome::Unreadable(_) => (Reach::Up, None),
        ProbeOutcome::Refused(status, _) => (Reach::Down, Some(format!("HTTP {status}"))),
        ProbeOutcome::Down(error) => (Reach::Down, Some(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;
    use ai_router_core::http::Clients;

    fn row(service: &str, url: &str, model: Option<&str>) -> AiEndpoint {
        let mut row = AiEndpoint::new(service, url, "gpu1");
        row.model = model.map(str::to_string);
        row
    }

    /// A server keeps the time its state changed while the state stays, and a
    /// row is found by its server with or without the trailing `/`.
    #[test]
    fn a_state_keeps_the_time_it_changed() {
        let liveness = Liveness::default();
        liveness.publish(vec![Health::new("a", "http://a")], 10, true);
        assert_eq!(liveness.snapshot().checked_at, None, "nothing was asked");
        assert_eq!(liveness.reach_of("a", "http://a/"), Reach::Unknown);
        let mut up = Health::new("a", "http://a");
        up.state = Reach::Up;
        up.checked_at = Some(20);
        liveness.publish(vec![up.clone()], 20, true);
        liveness.publish(vec![up.clone()], 30, true);
        assert_eq!(liveness.snapshot().checked_at, Some(30));
        assert_eq!(liveness.health_of("a", "http://a").unwrap().changed_at, Some(20));
        up.state = Reach::Down;
        liveness.publish(vec![up], 40, true);
        assert_eq!(liveness.health_of("a", "http://a/").unwrap().changed_at, Some(40));
        assert_eq!(liveness.reach_of("a", "http://b"), Reach::Unknown);
    }

    #[test]
    fn a_server_listed_once_per_model_is_asked_once() {
        let mut keyed = row("ollama", "http://x:1/", Some("b"));
        keyed.api_key = Some("k".to_string());
        let servers = targets(&[row("ollama", "http://x:1", Some("a")), keyed, row("face", "http://x:2", None)]);
        assert_eq!(servers.len(), 2);
        assert_eq!(servers[0].api_key.as_deref(), Some("k"), "the key of any row of the server");
    }

    /// A round asks every server and fills the register: an AI service that
    /// answers is up with what it said of itself, one that does not is down.
    #[tokio::test]
    async fn a_round_fills_the_register() {
        let up = axum::Router::new().fallback(|| async { axum::Json(serde_json::json!({"status": "ok", "busy": true, "loaded": false})) });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, up).await.unwrap() });

        let db = Db::open_in_memory();
        let table = serde_json::json!([
            {"service": "yomitoku", "url": format!("http://{address}"), "group": "gpu1"},
            {"service": "face", "url": "http://127.0.0.1:9", "group": "gpu1"},
            {"service": "ollama", "url": "http://127.0.0.1:9", "model": "a", "group": "gpu1"},
            {"service": "ollama", "url": "http://127.0.0.1:9/", "model": "b", "group": "gpu1"},
        ]);
        crate::endpoints::replace(&db, &crate::endpoints::parse(&table.to_string()).unwrap()).unwrap();
        let clients = Clients::new().unwrap();
        let liveness = Arc::new(Liveness::default());
        tokio::spawn(run(liveness.clone(), db, Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: None }));
        let found = loop {
            let snapshot = liveness.snapshot();
            if snapshot.checked_at.is_some() {
                break snapshot;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert_eq!(found.servers.len(), 3, "the Ollama server is one");
        let ocr = liveness.health_of("yomitoku", &format!("http://{address}")).unwrap();
        assert_eq!((ocr.state, ocr.busy, ocr.loaded), (Reach::Up, Some(true), Some(false)));
        assert_eq!(liveness.reach_of("face", "http://127.0.0.1:9"), Reach::Down);
        assert_eq!(liveness.reach_of("ollama", "http://127.0.0.1:9"), Reach::Down);
        assert!(liveness.health_of("face", "http://127.0.0.1:9").unwrap().error.is_some());
    }

    /// The machine's SearXNG is asked in the same round, at its `/healthz`, though no row
    /// stands for it: up when it says OK, down when it does not answer, and the reason
    /// does not carry its address (which may hold a password).
    #[tokio::test]
    async fn the_machines_searxng_is_asked_in_the_round() {
        let app = axum::Router::new().route("/searx/healthz", axum::routing::get(|| async { "OK" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/searx", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let clients = Clients::new().unwrap();
        let search = |url: &str| crate::search::Search::of(&crate::config::SearchConfig { searxng_url: Some(url.to_string()), ..Default::default() }, clients.support.clone());

        let liveness = Arc::new(Liveness::default());
        assert_eq!(liveness.search_reach(), Reach::Unknown, "not asked yet");
        tokio::spawn(run(liveness.clone(), Db::open_in_memory(), Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: search(&url) }));
        while liveness.snapshot().checked_at.is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(liveness.search_reach(), Reach::Up);
        assert_eq!(liveness.snapshot().servers.len(), 1, "the SearXNG and no row");

        let (state, error) = search("http://user:password@127.0.0.1:9").unwrap().probe(PROBE_TIMEOUT).await;
        assert_eq!(state, Reach::Down);
        assert!(error.as_deref().is_some_and(|error| !error.contains("password") && !error.contains("127.0.0.1")), "{error:?}");
        let (state, error) = search(&format!("{url}/missing")).unwrap().probe(PROBE_TIMEOUT).await;
        assert_eq!((state, error.as_deref()), (Reach::Down, Some("HTTP 404 Not Found")));
    }

    /// The embedding service is probed at `GET /api/ai/status` like the other AI
    /// services (the status does not load its model, and a service that asks no
    /// key is sent none): up when it answers, whether its model is loaded or not
    /// (`loaded` is a field of its own), down when it refuses.
    #[tokio::test]
    async fn the_embedding_service_is_probed_at_its_status() {
        let refusing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = refusing.clone();
        let app = axum::Router::new().route(
            "/api/ai/status",
            axum::routing::get(move |headers: axum::http::HeaderMap| {
                let refusing = flag.load(std::sync::atomic::Ordering::SeqCst);
                async move {
                    assert!(headers.get("authorization").is_none(), "no key is sent to the embedding service");
                    if refusing {
                        (axum::http::StatusCode::SERVICE_UNAVAILABLE, "no").into_response()
                    } else {
                        axum::Json(serde_json::json!({"status": "ok", "mode": "embedding", "loaded": false, "busy": false})).into_response()
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let clients = Clients::new().unwrap();
        let probes = Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: None };
        let row = AiEndpoint { api_key: Some("not sent".to_string()), ..row("embedding", &url, None) };
        let up = probe(&probes, &row).await;
        assert_eq!((up.state, up.error, up.loaded), (Reach::Up, None, Some(false)), "up with its model not loaded");
        refusing.store(true, std::sync::atomic::Ordering::SeqCst);
        let down = probe(&probes, &row).await;
        assert_eq!((down.state, down.error.as_deref()), (Reach::Down, Some("HTTP 503 Service Unavailable")));
    }

    /// A server that has no `/api/ai/status` (a bare llama-server, Ollama, TEI) is told
    /// from one that is down: the row says what it is, not only the 404.
    #[tokio::test]
    async fn an_embedding_row_at_another_kind_of_server_is_told_so() {
        let app = axum::Router::new().route("/v1/embeddings", axum::routing::post(|| async { "{}" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let clients = Clients::new().unwrap();
        let probes = Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: None };
        let down = probe(&probes, &row("embedding", &url, None)).await;
        assert_eq!(down.state, Reach::Down);
        let said = down.error.unwrap();
        assert!(said.contains("not an embedding_service") && said.contains("/api/ai/status"), "{said}");
        // Another service that answers 404 is only a 404.
        let other = probe(&probes, &row("whisper", &url, None)).await;
        assert_eq!((other.state, other.error.as_deref()), (Reach::Down, Some("HTTP 404 Not Found")));
    }

    fn found_down(url: &str) -> Health {
        let mut health = Health::new("triposr", url);
        health.state = Reach::Down;
        health.error = Some("did not answer".to_string());
        health
    }

    /// What the handlers read (`snapshot`) is the round with a held request laid over it: the capabilities and
    /// the model list say a server up and busy while this router waits for it, as the call's own check does; and
    /// `raw_snapshot` is the round as it was found.
    #[test]
    fn the_snapshot_says_up_and_busy_while_a_request_is_held() {
        let liveness = Arc::new(Liveness::default());
        liveness.found("triposr", "http://10.0.0.5:8000", Reach::Down);
        liveness.found("whisper", "http://10.0.0.6:9000", Reach::Down);
        let reach = |service: &str| liveness.snapshot().servers.iter().find(|health| health.service == service).map(|health| (health.state, health.busy));
        assert_eq!(reach("triposr"), Some((Reach::Down, None)));
        let held = liveness.hold("http://10.0.0.5:8000/");
        assert_eq!(reach("triposr"), Some((Reach::Up, Some(true))));
        assert_eq!(reach("whisper"), Some((Reach::Down, None)), "only the server held");
        assert_eq!(liveness.raw_snapshot().servers.iter().find(|health| health.service == "triposr").unwrap().state, Reach::Down, "nothing is written over the round");
        drop(held);
        assert_eq!(reach("triposr"), Some((Reach::Down, None)));
    }

    /// A round that began while a request was held, and ends after it was let go, is not found down for it: the
    /// engine may have left the round's question waiting. The next round, which began after, stands as it finds.
    #[test]
    fn a_round_that_began_during_a_hold_is_not_found_down_for_it() {
        let liveness = Arc::new(Liveness::default());
        let url = "http://10.0.0.5:8000";
        // The round begins, with the request held; the request is let go before the round ends.
        let held = liveness.hold(url);
        let begun = Instant::now();
        drop(held);
        liveness.finish_round(vec![found_down(url)], begun);
        assert_eq!(liveness.reach_of("triposr", url), Reach::Up, "the round that was left waiting is not believed");
        assert_eq!(liveness.health_of("triposr", url).unwrap().busy, Some(true));
        // A round that begins after the request was let go is believed.
        std::thread::sleep(Duration::from_millis(5));
        liveness.finish_round(vec![found_down(url)], Instant::now());
        assert_eq!(liveness.reach_of("triposr", url), Reach::Down);
        // A server that was never held is found as it is.
        liveness.finish_round(vec![found_down("http://10.0.0.9:8000")], begun);
        assert_eq!(liveness.reach_of("triposr", "http://10.0.0.9:8000"), Reach::Down);
        // A request held more than once is let go when the last is.
        let (first, second) = (liveness.hold(url), liveness.hold(url));
        drop(first);
        liveness.finish_round(vec![found_down(url)], Instant::now());
        assert_eq!(liveness.reach_of("triposr", url), Reach::Up);
        drop(second);
    }
}
