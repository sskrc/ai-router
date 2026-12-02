//! What each GPU group may hold, and what each model takes
//! (ai-router-2026-11-01.md section 3, rule 4).
//!
//! The arbiter loads the models of a group one at a time until it knows two
//! things: the memory of the group's device, and what a model takes once it is
//! loaded. This is where the router learns them, in a round of its own every
//! [`INTERVAL`] (the table is read again each round, so a row the admin CLI
//! imports is followed):
//!
//! - The memory of a group: the file's `vram_mb`, or `nvidia-smi` for the
//!   file's `gpu_index`, or, for the group of this machine's own services
//!   when it has one GPU, that one. A group on another machine the file does
//!   not describe stays unknown.
//! - What a model takes: an Ollama's `/api/ps` says `size_vram` of each model it
//!   holds; an AI service's status says `vram_bytes` while its model is loaded
//!   (`apps/ai-worker/main.py`, `ai_router_core::whisper_service`). A size is kept
//!   after the model is unloaded, as what it will take the next time.
//!
//!   An AI service finds the number the driver lists its process by from what
//!   changes around a load (`ai_worker_common.VramMeter`, the same way
//!   `ai_router_core::whisper_service` does it for its child), so it can say its size
//!   inside a PID namespace of its own (a `PrivatePIDs` unit, an LXD container)
//!   (ai-router-vram-self-report-2026-11-01.md). A service that cannot say (no
//!   `nvidia-smi`, or two processes joined the driver's list in the same moment)
//!   has no size, and its model is loaded alone, as any model whose size is not
//!   known.
//!
//!   The embedding service is one of them (`ai_router_core::embedding_service`):
//!   the embedding model is a model like the others, loaded when used and
//!   unloaded for another (embedding-not-resident-2026-11-15.md).
//!
//! - What an LLM server says it holds, besides an Ollama's `/api/ps`: Strata's
//!   `GET /health` (`loaded`, and the one model it serves) and a llama-server in
//!   router mode's `GET /models` (each model's `status`) say which of their rows'
//!   models are loaded ([`follow_resident`]). A model said loaded is added to the
//!   table, so that another model of the group unloads it; one a router says is not
//!   loaded leaves it; a Strata's `loaded: false` (it says so while its engine starts,
//!   model-switch-unload-refused-2026-12-02.md), a server that does not say or does
//!   not answer change nothing. They
//!   say no size, so their group loads one model at a time unless a size is known
//!   (strata-and-router-resident-2026-11-16.md).
//!
//! - A service that says it is not loaded (its own idle time unloaded the
//!   model, which the arbiter's table does not otherwise hear of) has its model
//!   taken out of the table, unless someone uses it or used it since the status
//!   was read ([`GpuGroups::forget_unloaded`]); the size it took is kept.
//!
//! The margin of the machine (512 MB by default) is taken from every group's
//! memory, for the NVENC encode of another app on the same GPU.

use crate::config::{Config, GroupConfig};
use crate::db::Db;
use crate::size_book::{identity, Seen, SizeBook};
use ai_router_core::arbiter::gpu::GpuGroups;
use ai_router_core::config::AiEndpoint;
use ai_router_core::gpu_group::{endpoint_key, row_takes_gpu};
use ai_router_core::gpu_memory::{self, GpuMemory};
use llm_wire::llm::{LlmHttp, Resident};
use llm_wire::ollama::{same_model, Ollama};
use ai_router_core::ai_service_client::AiService;
use ai_router_core::arbiter::models::ModelKey;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Duration;
use tokio::time::Instant;

/// Between rounds.
pub const INTERVAL: Duration = Duration::from_secs(10);
/// What one question to a server waits.
const ASK_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the devices' memory is kept before `nvidia-smi` is asked again: it
/// does not change.
const TOTALS_KEPT: Duration = Duration::from_secs(300);

/// The memory a group's models may take, in bytes before the margin; `None`
/// when nothing says it. `local` is whether the group is that of this
/// machine's own services.
pub fn group_memory(group: Option<&GroupConfig>, totals: &[GpuMemory], local: bool) -> Option<u64> {
    if let Some(mebibytes) = group.and_then(|group| group.vram_mb) {
        return mebibytes.checked_mul(1 << 20);
    }
    if let Some(index) = group.and_then(|group| group.gpu_index) {
        return totals.iter().find(|gpu| gpu.index == index).map(|gpu| gpu.total_bytes);
    }
    match totals {
        [only] if local => Some(only.total_bytes),
        _ => None,
    }
}

/// The groups of the rows that use a device of ours: a group of hosted APIs
/// has none.
fn device_groups(rows: &[AiEndpoint]) -> BTreeSet<String> {
    rows.iter().filter(|row| row_takes_gpu(row)).map(|row| row.group.clone()).collect()
}

/// What `rows` and the file say of each group's memory, given to the arbiter.
/// The group of this machine's own GPU has one when the upscaler is offered
/// even if no row of the table is on this machine (`upscaler`: it runs on the
/// machine's GPU whatever the table says), and the upscaler's model has the
/// size the file says (`[upscale] vram_mb`): no server says it.
pub fn apply_budgets(gpu: &GpuGroups, config: &Config, rows: &[AiEndpoint], totals: &[GpuMemory], upscaler: bool) {
    let local = ai_router_core::arbiter::local_group(rows);
    let mut groups = device_groups(rows);
    if upscaler {
        groups.insert(local.clone());
    }
    for group in groups {
        let memory = group_memory(config.groups.get(&group), totals, group == local);
        gpu.set_budget(&group, memory, config.arbiter.margin_bytes());
    }
    if upscaler {
        gpu.observe_size(&endpoint_key(&crate::upscale::row(&local)), config.upscale.vram_bytes());
    }
}

/// What the AI services' statuses of one model (one [`ModelKey`]: rows of the
/// same service in the same group are the same model to the arbiter) said in a
/// round.
struct Said {
    /// Some row said it is loaded.
    loaded: bool,
    /// Some row did not say (it did not answer, or its status has no `loaded`):
    /// the model is not taken to be unloaded.
    unsure: bool,
    /// When the first of the readings began.
    read_at: Instant,
}

/// What the server of an LLM row (not an Ollama, whose `/api/ps` is read apart) says it
/// holds, as the table's word on the row's model ([`LlmServer::resident`]): loaded, not
/// loaded, or nothing (a server that does not say, or did not answer in a way that
/// says; the table then keeps what it had). One server is asked once a round, for all
/// its rows. A server that serves one model under a name of its own (Strata) is the
/// row's when the names are the same, or when the row is the only one at its URL (the
/// row's name is the admin's); if several rows share it and none has its name, none is
/// taken to be unloaded.
async fn follow_resident(row: &AiEndpoint, rows: &[AiEndpoint], http: &LlmHttp, residents: &mut HashMap<(String, String), (Resident, Instant)>, said: &mut HashMap<ModelKey, Said>) {
    let model = row.model.as_deref().map(str::trim).unwrap_or_default();
    if model.is_empty() {
        return;
    }
    let Some(server) = row.llm_server(http) else { return };
    let id = (row.service.clone(), row.url.clone());
    if !residents.contains_key(&id) {
        // Before the question: what was used after this moment is not in the answer.
        let read_at = Instant::now();
        let resident = server.resident(ASK_TIMEOUT).await;
        residents.insert(id.clone(), (resident, read_at));
    }
    let (resident, read_at) = &residents[&id];
    let key = endpoint_key(row);
    let (loaded, unsure) = match resident {
        Resident::NoSay => return,
        Resident::Unreachable => (false, true),
        Resident::Models { loaded, single: false } => (loaded.iter().any(|name| name == model), false),
        Resident::Models { loaded, single: true } if loaded.is_empty() => (false, false),
        Resident::Models { loaded, single: true } => {
            let siblings = || rows.iter().filter(|other| other.service == row.service && other.url == row.url && other.is_llm() && other.model.as_deref().is_some_and(|name| !name.trim().is_empty()));
            let named = siblings().any(|other| loaded.iter().any(|name| Some(name.as_str()) == other.model.as_deref().map(str::trim)));
            if loaded.iter().any(|name| name == model) {
                (true, false)
            } else if named {
                // Another row's model is the one loaded.
                (false, false)
            } else if siblings().count() == 1 {
                // The only row at its URL: the loaded model is its, under the server's name.
                (true, false)
            } else {
                // The name is no row's and several rows could be it: none is said to be unloaded.
                (false, true)
            }
        }
    };
    let entry = said.entry(key).or_insert(Said { loaded: false, unsure: false, read_at: *read_at });
    entry.read_at = entry.read_at.min(*read_at);
    entry.loaded |= loaded;
    entry.unsure |= unsure;
}

/// Ask the servers of `rows` what their loaded models take, and tell the
/// arbiter. A server that does not answer, or does not say, tells nothing.
///
/// A model an AI service says is loaded, with no row of it in the table, is
/// added (idle); one every row of it says is not loaded is taken out (unless
/// used since the reading began, [`GpuGroups::forget_unloaded`]). Returns the
/// models of embedding rows that are loaded and say no size while another service
/// shares their group: a row on the CPU in a group of the GPU's makes the whole
/// group load one model at a time, so the round says so ([`run`]).
pub async fn measure(gpu: &GpuGroups, rows: &[AiEndpoint], http: &LlmHttp) -> Vec<ModelKey> {
    measure_seen(gpu, rows, http, &mut Seen::default()).await
}

/// [`measure`], saying too which model each server that answered said it has
/// (`seen`), for the sizes kept across a restart ([`crate::size_book`]).
pub async fn measure_seen(gpu: &GpuGroups, rows: &[AiEndpoint], http: &LlmHttp, seen: &mut Seen) -> Vec<ModelKey> {
    let mut asked: BTreeSet<String> = BTreeSet::new();
    let mut said: HashMap<ModelKey, Said> = HashMap::new();
    let mut residents: HashMap<(String, String), (Resident, Instant)> = HashMap::new();
    let mut sizeless: Vec<ModelKey> = Vec::new();
    for row in rows.iter().filter(|row| row_takes_gpu(row)) {
        if row.is_llm() {
            // A server that says what it holds (Strata's `/health`, a llama-server in router
            // mode's `/models`) tells the table which of its rows' models are loaded; it is
            // asked once for all its rows. No size: no such server says it.
            if row.service != "ollama" {
                follow_resident(row, rows, http, &mut residents, &mut said).await;
                continue;
            }
            // One Ollama is asked once, for all its rows.
            if !asked.insert(row.url.clone()) {
                continue;
            }
            let ollama = Ollama::new(http.ai.clone(), &row.url, row.api_key_to_send().as_deref());
            let Ok(loaded) = ollama.loaded(ASK_TIMEOUT).await else {
                continue;
            };
            for model in loaded {
                let Some(size) = model.size_vram.filter(|size| *size > 0) else {
                    continue;
                };
                for served in rows.iter().filter(|other| other.url == row.url && other.is_llm()) {
                    if served.model.as_deref().is_some_and(|name| same_model(name, &model.name)) {
                        gpu.observe_size(&endpoint_key(served), size);
                        let identity = identity(&served.url, served.model.as_deref().unwrap_or_default().trim());
                        seen.stated.insert(endpoint_key(served), identity.clone());
                        seen.observed.insert(endpoint_key(served), identity);
                    }
                }
            }
        } else if let Some(state) = {
            let read_at = Instant::now();
            ai_router_core::ai_service_client::own_api::state_of(&http.ai, row, ASK_TIMEOUT).await.map(|state| (state, read_at))
        } {
            let (state, read_at) = state;
            let trellis2 = ai_router_core::ai_services::family_of(&row.service) == Some(ai_router_core::ai_services::Family::Trellis2);
            // TRELLIS.2's models are the ones of its pipelines (`mesh_job::pipeline_key`): when the engine says its
            // models are off the GPU, none of them holds room (trellis2-mesh-2026-11-30.md). Which pipeline it holds
            // it does not say, so a loaded one is not added here.
            if trellis2 && state.as_ref().is_ok_and(|state| state.loaded == Some(false)) {
                for held in gpu.loaded_models().into_iter().filter(|held| held.group == row.group && held.service == row.service.trim()) {
                    gpu.forget_unloaded(&ModelKey::new(&held.group, &held.service, &held.model), read_at);
                }
            }
            // The others' one model is the row's: what the engine says of it goes to the table as a service's
            // `/api/ai/status` does, so that a model loaded before the router started, or left loaded by an
            // unload it refused, is unloaded for the next model of the group (haru-server's Haru-4B,
            // unload-every-model-2026-11-30.md).
            if !trellis2 {
                let entry = said.entry(endpoint_key(row)).or_insert(Said { loaded: false, unsure: false, read_at });
                entry.read_at = entry.read_at.min(read_at);
                match state.as_ref().map(|state| state.loaded) {
                    Ok(Some(true)) => entry.loaded = true,
                    Ok(Some(false)) => {}
                    Ok(None) | Err(_) => entry.unsure = true,
                }
            }
            // An engine of its own API says what it takes in its own words (TripoSR's
            // `/status`); the others say nothing, and their model is loaded alone.
            if let Some(size) = state.ok().filter(|state| state.loaded == Some(true)).and_then(|state| state.vram_bytes).filter(|size| *size > 0) {
                gpu.observe_size(&endpoint_key(row), size);
                seen.stated.insert(endpoint_key(row), identity(&row.url, ""));
                seen.observed.insert(endpoint_key(row), identity(&row.url, ""));
            }
        } else {
            let key = endpoint_key(row);
            let service = AiService::for_row(http.ai.clone(), row);
            // Before the question: what was used after this moment is not in the answer.
            let read_at = Instant::now();
            let entry = said.entry(key.clone()).or_insert(Said { loaded: false, unsure: false, read_at });
            entry.read_at = entry.read_at.min(read_at);
            let Ok(status) = service.status(false, None, ASK_TIMEOUT).await else {
                entry.unsure = true;
                continue;
            };
            // The model file it says it has, loaded or not: what an estimate is held to.
            let named = identity(&row.url, status.get("model").and_then(serde_json::Value::as_str).unwrap_or_default());
            seen.stated.insert(key.clone(), named.clone());
            // A status without `loaded` is not a service saying it let go.
            match status.get("loaded").and_then(serde_json::Value::as_bool) {
                Some(true) => entry.loaded = true,
                Some(false) => continue,
                None => {
                    entry.unsure = true;
                    continue;
                }
            }
            match status.get("vram_bytes").and_then(serde_json::Value::as_u64).filter(|size| *size > 0) {
                Some(size) => {
                    gpu.observe_size(&key, size);
                    seen.observed.insert(key.clone(), named);
                }
                None if ai_router_core::ai_services::family_of(&row.service) == Some(ai_router_core::ai_services::Family::Embedding) => {
                    let shared = rows.iter().any(|other| other.group == row.group && other.service != row.service && row_takes_gpu(other));
                    if shared && !sizeless.contains(&key) {
                        sizeless.push(key);
                    }
                }
                None => {}
            }
        }
    }
    for (key, said) in &said {
        if said.loaded {
            gpu.observe_loaded(key, said.read_at);
        } else if !said.unsure {
            gpu.forget_unloaded(key, said.read_at);
        }
    }
    sizeless
}

/// The round: the memory of the groups and the sizes of the models, every
/// [`INTERVAL`], for as long as the server runs.
pub async fn run(gpu: &'static GpuGroups, db: Db, http: LlmHttp, config: Config) {
    let mut totals: Vec<GpuMemory> = Vec::new();
    let mut read_at: Option<Instant> = None;
    let mut warned: HashSet<ModelKey> = HashSet::new();
    // What the last runs saw, an estimate for the models no server has said the size of yet.
    let mut book = SizeBook::open(&config.data_dir, crate::size_book::now_ms());
    let seeded = book.seed(gpu);
    if seeded > 0 {
        tracing::info!(models = seeded, "sizes seen by an earlier run are the estimates until a server says them");
    }
    loop {
        let table = {
            let db = db.clone();
            tokio::task::spawn_blocking(move || crate::endpoints::load(&db)).await
        };
        match table {
            Ok(Ok(rows)) => {
                if read_at.is_none_or(|at| at.elapsed() >= TOTALS_KEPT) {
                    totals = gpu_memory::totals().await;
                    read_at = Some(Instant::now());
                }
                apply_budgets(gpu, &config, &rows, &totals, crate::upscale::Upscaler::from_config(&config.upscale).offered());
                let mut seen = Seen::default();
                for key in measure_seen(gpu, &rows, &http, &mut seen).await {
                    if warned.insert(key.clone()) {
                        tracing::warn!(
                            group = %key.group,
                            "an embedding row that says no VRAM size shares its group with other services: if it runs on the CPU (-ngl 0) put it in a group of its own, or the group loads one model at a time"
                        );
                    }
                }
                let models: HashSet<ModelKey> = rows.iter().filter(|row| row_takes_gpu(row)).map(endpoint_key).collect();
                book.follow(gpu, &seen, &models, crate::size_book::now_ms());
                if let Some(write) = book.pending() {
                    let result = tokio::task::spawn_blocking(move || write.run()).await.unwrap_or_else(|error| Err(std::io::Error::other(error.to_string())));
                    book.written(result);
                }
            }
            Ok(Err(error)) => tracing::error!(%error, "the endpoint table could not be read; the sizes stand"),
            Err(error) => tracing::error!(%error, "reading the endpoint table failed"),
        }
        tokio::time::sleep(INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::endpoints;
    use axum::routing::get;
    use axum::{Json, Router};
    use ai_router_core::arbiter::gpu::LeaseClass;
    use ai_router_core::arbiter::models::ModelKey;
    use serde_json::{json, Value};

    const GB: u64 = 1 << 30;

    fn gpu() -> &'static GpuGroups {
        Box::leak(Box::new(GpuGroups::default()))
    }

    fn totals() -> Vec<GpuMemory> {
        vec![GpuMemory { index: 0, total_bytes: 12 * GB }, GpuMemory { index: 1, total_bytes: 24 * GB }]
    }

    /// The file's figure first, then its device's, then the one GPU of the
    /// local group; a group on another machine is not known by guessing.
    #[test]
    fn a_groups_memory_is_the_files_or_its_devices_or_the_only_one() {
        let said = GroupConfig { vram_mb: Some(8192), gpu_index: Some(1), label: None };
        assert_eq!(group_memory(Some(&said), &totals(), false), Some(8 * GB), "vram_mb wins over gpu_index");
        let indexed = GroupConfig { vram_mb: None, gpu_index: Some(1), label: None };
        assert_eq!(group_memory(Some(&indexed), &totals(), false), Some(24 * GB));
        assert_eq!(group_memory(Some(&GroupConfig { vram_mb: None, gpu_index: Some(7), label: None }), &totals(), true), None, "no such device");
        let one = [GpuMemory { index: 0, total_bytes: 12 * GB }];
        assert_eq!(group_memory(None, &one, true), Some(12 * GB), "the one GPU of this machine's own group");
        assert_eq!(group_memory(None, &one, false), None, "a group on another machine is not that GPU");
        assert_eq!(group_memory(None, &totals(), true), None, "which of two is not said");
        assert_eq!(group_memory(None, &[], true), None, "no nvidia-smi");
    }

    fn rows(json: &str) -> Vec<AiEndpoint> {
        endpoints::parse(json).unwrap()
    }

    #[tokio::test]
    async fn the_budgets_follow_the_table_and_the_file() {
        let rows = rows(
            r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"},
                {"service": "whisper", "url": "http://10.0.0.9:8604", "id": "whisper", "group": "remote"},
                {"service": "openai", "url": "https://api.example.com/v1", "model": "gpt", "id": "cloud", "group": "cloud"}]"#,
        );
        let config = Config::parse("listen = \"127.0.0.1:1\"\ndata_dir = \"/d\"\n[groups.remote]\nvram_mb = 24576\n").unwrap();
        let gpu = gpu();
        apply_budgets(gpu, &config, &rows, &[GpuMemory { index: 0, total_bytes: 12 * GB }], false);
        let shown: Vec<(String, Option<u64>)> = gpu.snapshot().into_iter().map(|group| (group.group, group.budget)).collect();
        // gpu1 is the loopback group with the machine's one GPU; remote is the
        // file's; the hosted API has no device, so no group.
        assert_eq!(shown, [("gpu1".to_string(), Some(12 * GB - (512 << 20))), ("remote".to_string(), Some(24 * GB - (512 << 20)))]);
    }

    async fn serve(app: Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}")
    }

    /// What an Ollama says it holds and what a service says it takes become
    /// the sizes of the rows' models: the arbiter then loads them together.
    #[tokio::test]
    async fn the_sizes_are_read_from_the_servers_and_two_models_that_fit_are_loaded_together() {
        let ollama = serve(Router::new().route(
            "/api/ps",
            get(|| async { Json(json!({"models": [{"name": "gemma4:latest", "size_vram": 6u64 << 30}, {"name": "other:latest", "size_vram": 1}]})) }),
        ))
        .await;
        let service = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": true, "vram_bytes": 3u64 << 30})) }))).await;
        let rows = rows(&json!([
            {"service": "ollama", "url": ollama, "model": "gemma4", "id": "local", "group": "gpu1"},
            {"service": "whisper", "url": service, "id": "whisper", "group": "gpu1"}
        ]).to_string());
        let gpu = gpu();
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        let config = Config::parse("listen = \"127.0.0.1:1\"\ndata_dir = \"/d\"\n[groups.gpu1]\nvram_mb = 12288\n").unwrap();
        apply_budgets(gpu, &config, &rows, &[], false);

        // Before anything is known, the second model displaces the first.
        let gemma = endpoint_key(&rows[0]);
        let whisper = endpoint_key(&rows[1]);
        assert_eq!(gemma, ModelKey::new("gpu1", "ollama", "gemma4"));
        let held = gpu.use_model(&gemma, LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(!gpu.fits_now(&whisper), "sizes unknown: one at a time");

        measure(gpu, &rows, &http).await;
        assert!(gpu.fits_now(&whisper), "6 GB and 3 GB fit 12 GB less the margin");
        let both = gpu.use_model(&whisper, LeaseClass::Interactive, Duration::ZERO).await;
        assert!(both.is_some(), "loaded together, nothing unloaded");
        let sizes: Vec<(String, Option<u64>)> = gpu.snapshot()[0].models.iter().map(|model| (model.service.clone(), model.size)).collect();
        assert_eq!(sizes, [("ollama".to_string(), Some(6 * GB)), ("whisper".to_string(), Some(3 * GB))]);
        drop((held, both));
    }

    /// A server that does not answer, a model not loaded, and a status
    /// without a size tell nothing, and nothing fails.
    #[tokio::test]
    async fn a_server_that_says_nothing_tells_nothing() {
        let silent = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": false, "vram_bytes": 5u64 << 30})) }))).await;
        let no_size = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": true, "vram_bytes": Value::Null})) }))).await;
        let rows = rows(&json!([
            {"service": "ollama", "url": "http://127.0.0.1:1", "model": "gemma4", "id": "down", "group": "gpu1"},
            {"service": "whisper", "url": silent, "id": "unloaded", "group": "gpu1"},
            {"service": "yomitoku", "url": no_size, "id": "no-size", "group": "gpu1"}
        ]).to_string());
        let gpu = gpu();
        measure(gpu, &rows, &ai_router_core::http::Clients::new().unwrap().llm()).await;
        for row in &rows {
            let held = gpu.use_model(&endpoint_key(row), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
            assert!(gpu.snapshot()[0].models.iter().all(|model| model.size.is_none()), "{}: no size", row.id.as_deref().unwrap());
            drop(held);
        }
    }

    fn models_of(gpu: &GpuGroups) -> Vec<(String, Option<u64>)> {
        gpu.snapshot().into_iter().flat_map(|group| group.models.into_iter().map(|model| (model.service, model.size))).collect()
    }

    async fn status_says(loaded: bool) -> String {
        serve(Router::new().route("/api/ai/status", get(move || async move { Json(json!({"status": "ok", "loaded": loaded, "vram_bytes": 736u64 << 20})) }))).await
    }

    /// The embedding service is asked what it takes like any AI service
    /// (`GET /api/ai/status`, nothing else): a model it has loaded is given the
    /// size it says, which the arbiter keeps after the model is unloaded.
    #[tokio::test]
    async fn the_embedding_service_is_asked_for_its_size() {
        let asked = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
        let seen = asked.clone();
        let app = Router::new().fallback(move |uri: axum::http::Uri| {
            let seen = seen.clone();
            async move {
                seen.lock().push(uri.path().to_string());
                Json(json!({"status": "ok", "mode": "embedding", "loaded": true, "busy": false, "vram_bytes": 736u64 << 20}))
            }
        });
        let url = serve(app).await;
        let rows = rows(&json!([{"service": "embedding", "url": url, "id": "bge", "group": "gpu1", "api_key": "dropped"}]).to_string());
        let gpu = gpu();
        measure(gpu, &rows, &ai_router_core::http::Clients::new().unwrap().llm()).await;
        assert_eq!(*asked.lock(), ["/api/ai/status"]);
        let key = endpoint_key(&rows[0]);
        drop(gpu.use_model(&key, LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert_eq!(models_of(gpu), [("embedding".to_string(), Some(736 << 20))]);
    }

    /// A service that says its model is not loaded loses the model's row, once
    /// nobody uses it; one that says it is loaded keeps it; a model in use stays
    /// whatever the status says; a row that is not in the table is no trouble.
    #[tokio::test]
    async fn a_model_its_service_says_is_not_loaded_leaves_the_table() {
        let (gone, kept, busy) = (status_says(false).await, status_says(true).await, status_says(false).await);
        let rows = rows(&json!([
            {"service": "embedding", "url": gone, "id": "gone", "group": "gpu1"},
            {"service": "whisper", "url": kept, "id": "kept", "group": "gpu1"},
            {"service": "yomitoku", "url": busy, "id": "busy", "group": "gpu1"},
            {"service": "face", "url": status_says(false).await, "id": "never-used", "group": "gpu1"}
        ]).to_string());
        let gpu = gpu();
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        // Loaded one after the other (the group is one at a time while no size is known).
        gpu.set_budget("gpu1", Some(100 * GB), 0);
        for size in [1u64, 2, 3] {
            gpu.observe_size(&endpoint_key(&rows[size as usize - 1]), size * GB);
        }
        let mut uses = Vec::new();
        for row in &rows[..3] {
            let used = gpu.use_model(&endpoint_key(row), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
            if row.id.as_deref() == Some("busy") {
                uses.push(used);
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        measure(gpu, &rows, &http).await;
        assert_eq!(models_of(gpu), [("whisper".to_string(), Some(736 << 20)), ("yomitoku".to_string(), Some(3 * GB))], "the embedding model was forgotten; the loaded one and the one in use stay");
        drop(uses);
        measure(gpu, &rows, &http).await;
        assert_eq!(models_of(gpu), [("whisper".to_string(), Some(736 << 20))], "the used one is forgotten once it is given back");
    }

    /// Rows of one service in one group are one model to the arbiter (the key has no
    /// model name for a service): the model is forgotten only when every row of
    /// it says it is not loaded. One that says it is, or one that did not answer,
    /// keeps it.
    #[tokio::test]
    async fn rows_of_one_model_are_forgotten_only_when_all_of_them_say_so() {
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        let (up, down, down_too) = (status_says(true).await, status_says(false).await, status_says(false).await);
        let table = |other: &str| rows(&json!([
            {"service": "whisper", "url": other, "id": "a", "group": "gpu1"},
            {"service": "whisper", "url": down, "id": "b", "group": "gpu1"}
        ]).to_string());
        let loaded_then_measured = |rows: Vec<AiEndpoint>| {
            let http = http.clone();
            async move {
                let gpu = gpu();
                drop(gpu.use_model(&endpoint_key(&rows[0]), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
                tokio::time::sleep(Duration::from_millis(20)).await;
                measure(gpu, &rows, &http).await;
                gpu.is_loaded(&endpoint_key(&rows[0]))
            }
        };
        assert!(loaded_then_measured(table(&up)).await, "one row says it is loaded: the model is");
        assert!(!loaded_then_measured(table(&down_too)).await, "every row says it is not: it is forgotten");
        assert!(loaded_then_measured(table("http://127.0.0.1:9")).await, "one row did not answer: not forgotten");
    }

    async fn health_says(loaded: bool, model: &'static str) -> String {
        serve(Router::new().route("/health", get(move || async move { Json(json!({"status": "ok", "service": "strata", "model": model, "loaded": loaded})) }))).await
    }

    /// A Strata and a llama-server in router mode say what they hold (`GET /health`,
    /// each model's `status` of `GET /models`), and the table follows: a model said
    /// loaded is added (the router restarted, or nobody here asked for the load), so
    /// that another model of the group unloads it; one a router says is not loaded
    /// leaves; a Strata's `loaded: false` (said while it starts), a server that does
    /// not say, or does not answer, change nothing.
    #[tokio::test]
    async fn strata_and_a_router_say_what_they_hold_and_the_table_follows() {
        let new_gpu = gpu;
        use ai_router_core::ai_service_client::mock_llama_router::MockLlamaRouter;
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        // Strata serves one model under its own name; the row is the admin's name for it.
        let strata = health_says(true, "qwen-x").await;
        let table = rows(&json!([{"service": "strata", "url": strata, "id": "s", "group": "V100", "model": "Qwen (mine)"}]).to_string());
        let gpu = new_gpu();
        measure(gpu, &table, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&table[0])), "Strata says it holds a model, and it is the row's alone");
        assert_eq!(gpu.snapshot()[0].models[0].users, 0, "idle");
        // `loaded: false` is no word: Strata says so while its engine starts and fills the GPU
        // (model-switch-unload-refused-2026-12-02.md). The model stays until an unload's answer takes it out.
        let table = rows(&json!([{"service": "strata", "url": health_says(false, "qwen-x").await, "id": "s", "group": "V100", "model": "Qwen (mine)"}]).to_string());
        measure(gpu, &table, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&table[0])), "a Strata that says it holds none may be starting: the row stays");

        // Two rows at one Strata: the one named as the server names it is loaded, the other is not;
        // a name that is neither's says nothing of either.
        let url = health_says(true, "b").await;
        let two = rows(&json!([
            {"service": "strata", "url": url, "id": "a", "group": "V100", "model": "a"},
            {"service": "strata", "url": url, "id": "b", "group": "V100", "model": "b"}
        ]).to_string());
        let gpu = new_gpu();
        measure(gpu, &two, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&two[1])) && !gpu.is_loaded(&endpoint_key(&two[0])));
        let url = health_says(true, "c").await;
        let strangers = rows(&json!([
            {"service": "strata", "url": url, "id": "a", "group": "V100", "model": "a"},
            {"service": "strata", "url": url, "id": "b", "group": "V100", "model": "b"}
        ]).to_string());
        let gpu = new_gpu();
        drop(gpu.use_model(&endpoint_key(&strangers[0]), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
        measure(gpu, &strangers, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&strangers[0])) && !gpu.is_loaded(&endpoint_key(&strangers[1])), "the one that was used stays: the server's name is no row's");

        // A llama-server in router mode: each model's own `status`.
        let router = MockLlamaRouter::start(&[("m1", "loaded"), ("m2", "unloaded"), ("m3", "loading")], "").await;
        let rows3 = rows(&json!([
            {"service": "openai", "url": format!("{}/v1", router.url), "id": "r1", "group": "V100", "model": "m1", "router_mode": true},
            {"service": "openai", "url": format!("{}/v1", router.url), "id": "r2", "group": "V100", "model": "m2", "router_mode": true},
            {"service": "openai", "url": format!("{}/v1", router.url), "id": "r3", "group": "V100", "model": "m3", "router_mode": true}
        ]).to_string());
        let gpu = new_gpu();
        drop(gpu.use_model(&endpoint_key(&rows3[1]), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
        measure(gpu, &rows3, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&rows3[0])) && gpu.is_loaded(&endpoint_key(&rows3[2])), "loaded and loading are held");
        assert!(!gpu.is_loaded(&endpoint_key(&rows3[1])), "unloaded: it leaves");

        // Not a router (no `status`), not told it is one, or not answering: nothing is learned.
        let single = MockLlamaRouter::start(&[("m", "loaded")], "").await;
        single.set(ai_router_core::ai_service_client::mock_llama_router::LlamaBehavior { single_model: true, ..Default::default() });
        for row in [
            json!({"service": "openai", "url": format!("{}/v1", single.url), "id": "x", "group": "V100", "model": "m", "router_mode": true}),
            json!({"service": "openai", "url": format!("{}/v1", router.url), "id": "y", "group": "V100", "model": "m1"}),
            json!({"service": "strata", "url": "http://127.0.0.1:9", "id": "z", "group": "V100", "model": "m"}),
        ] {
            let table = rows(&json!([row]).to_string());
            let gpu = new_gpu();
            measure(gpu, &table, &http).await;
            assert!(!gpu.is_loaded(&endpoint_key(&table[0])), "{}", table[0].id.as_deref().unwrap());
        }
        // One that did not answer does not forget a model the table holds.
        let table = rows(&json!([{"service": "strata", "url": "http://127.0.0.1:9", "id": "z", "group": "V100", "model": "m"}]).to_string());
        let gpu = new_gpu();
        drop(gpu.use_model(&endpoint_key(&table[0]), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
        measure(gpu, &table, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&table[0])), "a server that is down is not taken for one that let go");
    }

    /// Two `strata` rows at one llama-swap (strata-llama-swap-2026-11-28.md, #21):
    /// its `/health` is a plain `OK`, and `/running` names each running model as the
    /// rows do. The one it runs is loaded, the other leaves.
    #[tokio::test]
    async fn strata_rows_behind_llama_swap_say_what_it_runs() {
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        let swap = serve(
            Router::new()
                .route("/health", get(|| async { "OK" }))
                .route("/running", get(|| async { Json(json!({"running": [{"model": "b", "state": "ready"}]})) })),
        )
        .await;
        let two = rows(&json!([
            {"service": "strata", "url": swap, "id": "a", "group": "V100", "model": "a"},
            {"service": "strata", "url": swap, "id": "b", "group": "V100", "model": "b"}
        ]).to_string());
        let gpu = gpu();
        drop(gpu.use_model(&endpoint_key(&two[0]), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        tokio::time::sleep(Duration::from_millis(20)).await;
        measure(gpu, &two, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&two[1])), "the model it runs is added");
        assert!(!gpu.is_loaded(&endpoint_key(&two[0])), "the one it does not run leaves");
    }

    /// The case that was missed: a Strata that holds a model the router did not load (it
    /// restarted since), in the group of another model. The round puts it in the table;
    /// the call of the other model then has the arbiter unload it, through Strata's own
    /// `POST /v1/unload`.
    #[tokio::test]
    async fn another_model_of_the_group_unloads_the_strata_the_round_found() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::Arc;
        let (loaded, unloads) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicU32::new(0)));
        let (l1, l2, u) = (loaded.clone(), loaded.clone(), unloads.clone());
        let strata = serve(
            Router::new()
                .route("/health", get(move || { let loaded = l1.clone(); async move { Json(json!({"service": "strata", "model": "qwen-x", "loaded": loaded.load(Ordering::SeqCst)})) } }))
                .route("/v1/unload", axum::routing::post(move || { let (loaded, unloads) = (l2.clone(), u.clone()); async move { unloads.fetch_add(1, Ordering::SeqCst); loaded.store(false, Ordering::SeqCst); Json(json!({"unloaded": true})) } })),
        )
        .await;
        let table = rows(&json!([
            {"service": "strata", "url": strata, "id": "s", "group": "V100", "model": "qwen-x"},
            {"service": "openai", "url": "http://127.0.0.1:9/v1", "id": "g", "group": "V100", "model": "gemma", "router_mode": true}
        ]).to_string());
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        let gpu = gpu();
        let shared = table.clone();
        gpu.set_evictor(ai_router_core::gpu_group::EndpointEvictor::new(http.clone(), move || shared.clone()));
        measure(gpu, &table, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&table[0])));
        let used = gpu.use_model(&endpoint_key(&table[1]), LeaseClass::Interactive, Duration::from_secs(5)).await.expect("the room is made");
        assert_eq!(unloads.load(Ordering::SeqCst), 1, "Strata was asked to let go");
        assert!(!loaded.load(Ordering::SeqCst) && !gpu.is_loaded(&endpoint_key(&table[0])) && gpu.is_loaded(&endpoint_key(&table[1])));
        drop(used);
    }

    /// An engine of its own API is followed like a service of the protocols
    /// (unload-every-model-2026-11-30.md): haru-server says `ready` with no session
    /// through the router (it was loaded before the router restarted), the round
    /// puts Haru-4B in the table, and another model of the group has it unloaded
    /// (`POST /unload`) to take its room. A Haru that says it let go by itself leaves
    /// the table.
    #[tokio::test]
    async fn another_model_of_the_group_unloads_the_haru_the_round_found() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::Arc;
        let (ready, unloads) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicU32::new(0)));
        let (r1, r2, u) = (ready.clone(), ready.clone(), unloads.clone());
        let health = move || {
            let ready = r1.clone();
            async move {
                let ready = ready.load(Ordering::SeqCst);
                Json(json!({"ready": ready, "busy": false, "sessions": 0, "max_sessions": 1, "vram_bytes": if ready { json!(12u64 << 30) } else { json!(0) }, "model": "m", "voices": [], "default_voice": null}))
            }
        };
        let unload = move || {
            let (ready, unloads) = (r2.clone(), u.clone());
            async move {
                unloads.fetch_add(1, Ordering::SeqCst);
                ready.store(false, Ordering::SeqCst);
                Json(json!({"ok": true}))
            }
        };
        let haru = serve(Router::new().route("/health", get(health)).route("/unload", axum::routing::post(unload))).await;
        let table = rows(&json!([
            {"service": "haru-server", "url": haru, "id": "haru", "group": "V100"},
            {"service": "music-gen", "url": status_says(false).await, "id": "music", "group": "V100"}
        ]).to_string());
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        let gpu = gpu();
        let shared = table.clone();
        gpu.set_evictor(ai_router_core::gpu_group::EndpointEvictor::new(http.clone(), move || shared.clone()));
        measure(gpu, &table, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&table[0])), "the round found Haru loaded");
        assert_eq!(models_of(gpu), [("haru-server".to_string(), Some(12 * GB))]);
        let used = gpu.use_model(&endpoint_key(&table[1]), LeaseClass::Interactive, Duration::from_secs(5)).await.expect("the room is made");
        assert_eq!(unloads.load(Ordering::SeqCst), 1, "haru-server was asked to let go");
        assert!(!ready.load(Ordering::SeqCst) && !gpu.is_loaded(&endpoint_key(&table[0])));
        drop(used);

        // Loaded again, then let go by itself (its idle time): the round forgets it.
        let gpu = super::tests::gpu();
        ready.store(true, Ordering::SeqCst);
        measure(gpu, &table, &http).await;
        assert!(gpu.is_loaded(&endpoint_key(&table[0])));
        ready.store(false, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(20)).await;
        measure(gpu, &table, &http).await;
        assert!(!gpu.is_loaded(&endpoint_key(&table[0])), "it said it let go");
    }

    /// A model its service says is loaded, with no row in the table (the router
    /// restarted, a load nobody here asked for), is added idle with its size, and
    /// takes its room: the next model that does not fit beside it unloads it.
    #[tokio::test]
    async fn a_loaded_model_the_table_does_not_know_is_added() {
        let url = status_says(true).await;
        let rows = rows(&json!([{"service": "whisper", "url": url, "id": "w", "group": "gpu1"}]).to_string());
        let gpu = gpu();
        gpu.set_budget("gpu1", Some(12 * GB), 0);
        measure(gpu, &rows, &ai_router_core::http::Clients::new().unwrap().llm()).await;
        let key = endpoint_key(&rows[0]);
        assert!(gpu.is_loaded(&key));
        assert_eq!(models_of(gpu), [("whisper".to_string(), Some(736 << 20))]);
        assert_eq!(gpu.snapshot()[0].models[0].users, 0, "idle");
    }

    /// An embedding row that is loaded and says no size, in a group another service
    /// shares, is named (a row on the CPU in the GPU's group loads the group one
    /// model at a time); one that says its size, or has its group alone, is not.
    #[tokio::test]
    async fn an_embedding_row_without_a_size_in_a_shared_group_is_named() {
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        let no_size = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": true, "vram_bytes": Value::Null})) }))).await;
        let sized = status_says(true).await;
        let named = |embedding_url: &str, group: &str| {
            rows(&json!([
                {"service": "embedding", "url": embedding_url, "id": "bge", "group": group},
                {"service": "ollama", "url": "http://127.0.0.1:9", "model": "gemma4", "id": "chat", "group": "gpu1"}
            ]).to_string())
        };
        assert_eq!(measure(gpu(), &named(&no_size, "gpu1"), &http).await, [ModelKey::new("gpu1", "embedding", "")]);
        assert!(measure(gpu(), &named(&no_size, "cpu"), &http).await.is_empty(), "a group of its own");
        assert!(measure(gpu(), &named(&sized, "gpu1"), &http).await.is_empty(), "it says its size");
    }

    /// A model used while the status is being read is not in that status: the
    /// round does not take it out of the table (the service had not loaded it
    /// yet, or had not been asked).
    #[tokio::test]
    async fn a_model_used_while_its_status_is_read_is_not_forgotten() {
        let gpu = gpu();
        let key = ModelKey::new("gpu1", "embedding", "");
        let used_meanwhile = key.clone();
        let url = serve(Router::new().route(
            "/api/ai/status",
            get(move || {
                let key = used_meanwhile.clone();
                async move {
                    drop(gpu.use_model(&key, LeaseClass::Interactive, Duration::ZERO).await.unwrap());
                    Json(json!({"status": "ok", "loaded": false}))
                }
            }),
        ))
        .await;
        let rows = rows(&json!([{"service": "embedding", "url": url, "id": "bge", "group": "gpu1"}]).to_string());
        measure(gpu, &rows, &ai_router_core::http::Clients::new().unwrap().llm()).await;
        assert!(gpu.is_loaded(&key), "its use came after the status was read began");
        // The next round, with nothing used since, forgets it.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let quiet = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": false})) }))).await;
        let rows = self::rows(&json!([{"service": "embedding", "url": quiet, "id": "bge", "group": "gpu1"}]).to_string());
        measure(gpu, &rows, &ai_router_core::http::Clients::new().unwrap().llm()).await;
        assert!(!gpu.is_loaded(&key));
    }

    /// The upscaler is a program of this machine: with no row of the table on it,
    /// the group of its GPU (`local`) still has the machine's memory, and its
    /// model has the size the file gives, so the models of the group are not
    /// loaded without knowing it. Without the upscaler, nothing is made.
    #[tokio::test]
    async fn the_upscaler_gets_the_local_groups_budget_and_a_size() {
        let hosted = rows(r#"[{"service": "openai", "url": "https://api.example.com/v1", "model": "gpt", "id": "cloud", "group": "cloud"}]"#);
        let one = [GpuMemory { index: 0, total_bytes: 12 * GB }];
        let config = Config::parse("listen = \"127.0.0.1:1\"\ndata_dir = \"/d\"\n[upscale]\nvram_mb = 2048\n").unwrap();

        let without = gpu();
        apply_budgets(without, &config, &hosted, &one, false);
        assert!(without.snapshot().is_empty(), "no upscaler and no row on a device: no group");

        let with = gpu();
        apply_budgets(with, &config, &hosted, &one, true);
        let local = with.snapshot();
        assert_eq!(local.len(), 1);
        assert_eq!((local[0].group.as_str(), local[0].budget), ("local", Some(12 * GB - (512 << 20))));
        let key = endpoint_key(&crate::upscale::row("local"));
        let held = with.use_model(&key, LeaseClass::UserJob, Duration::ZERO).await.unwrap();
        assert_eq!(with.snapshot()[0].models[0].size, Some(2 * GB), "the file's size, which no server says");
        drop(held);

        // The table has a service on this machine: its group is the local one.
        let table = rows(r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}]"#);
        let there = gpu();
        apply_budgets(there, &config, &table, &one, true);
        assert_eq!(there.snapshot().iter().map(|group| group.group.as_str()).collect::<Vec<_>>(), ["gpu1"], "the upscaler goes in the table's local group");
    }

    /// The round says which model each server that answered has, loaded or not,
    /// and for which it said a size: the sizes kept across a restart are held to it.
    #[tokio::test]
    async fn the_round_says_the_model_each_service_has() {
        let idle = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": false, "model": "bge-m3.gguf"})) }))).await;
        let loaded = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": true, "model": "whisper.bin", "vram_bytes": 3u64 << 30})) }))).await;
        let rows = rows(&json!([
            {"service": "embedding", "url": idle, "id": "embedding", "group": "gpu1"},
            {"service": "whisper", "url": loaded, "id": "whisper", "group": "gpu1"}
        ]).to_string());
        let http = ai_router_core::http::Clients::new().unwrap().llm();
        let mut seen = Seen::default();
        measure_seen(gpu(), &rows, &http, &mut seen).await;
        let embedding = ModelKey::new("gpu1", "embedding", "");
        let whisper = ModelKey::new("gpu1", "whisper", "");
        assert_eq!(seen.stated[&embedding], identity(&idle, "bge-m3.gguf"), "named while it is not loaded");
        assert!(!seen.observed.contains_key(&embedding), "no size said");
        assert_eq!(seen.observed[&whisper], identity(&loaded, "whisper.bin"));
    }
}
