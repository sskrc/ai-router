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
//!   (`apps/ai-worker/main.py`, `rag_core::whisper_service`). A size is kept
//!   after the model is unloaded, as what it will take the next time.
//!
//! - A service that does not say (an `ai-worker` mode, whose `vram_bytes` is
//!   `null` in a PID namespace of its own) is measured from outside
//!   ([`Outside`]): the pids of its unit's cgroup, from the router's side of
//!   the namespace, against the pids `nvidia-smi` lists.
//!
//! - An embedding server says nothing of what it takes, and is resident: the
//!   arbiter is told its model is resident and its size is the file's
//!   `embedding_mb` ([`Residents`]), so it is kept out of the group's budget and
//!   never unloaded (section 3, rule 5).
//!
//! The margin of the machine (512 MB by default) is taken from every group's
//! memory, for the NVENC encode of a RAG-System on the same GPU.

use crate::config::{Config, GroupConfig};
use crate::db::Db;
use rag_core::arbiter::gpu::GpuGroups;
use rag_core::config::AiEndpoint;
use rag_core::gpu_group::{endpoint_key, takes_gpu};
use rag_core::gpu_memory::{self, GpuMemory};
use rag_core::llm::LlmHttp;
use rag_core::ollama::{same_model, Ollama};
use rag_core::ai_service_client::AiService;
use rag_core::arbiter::models::ModelKey;
use std::collections::{BTreeSet, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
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

/// Where systemd's cgroups are on this machine.
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// How the memory of some pids is asked of the devices: `rag_core::gpu_memory`'s
/// `process_memory`, or a test's.
type AskMemory = Arc<dyn Fn(Vec<u32>) -> Pin<Box<dyn Future<Output = Option<u64>> + Send>> + Send + Sync>;

/// What a service of this machine takes of the devices, measured from outside
/// the service's PID namespace (ai-router-setup-2026-11-01.md).
///
/// An `ai-worker` mode runs in a unit with `PrivatePIDs=yes`, so it does not
/// know the number the driver lists it by, and its own `vram_bytes` is `null`.
/// The router, which is not in that namespace, sees the unit's processes in the
/// unit's cgroup (`cgroup.procs`, in the router's own numbers), and
/// `nvidia-smi --query-compute-apps` lists the processes that hold memory by the
/// numbers of the namespace `nvidia-smi` runs in. Where the router and the tool
/// share a namespace, the two lists meet and the sum of the lines is the size.
/// Where they do not (an LXD container, whose `nvidia-smi` names the host's
/// pids), they do not meet, and nothing is said: the arbiter then loads that
/// service's model alone, as it does for any size it does not know.
#[derive(Clone)]
pub struct Outside {
    cgroups: PathBuf,
    ask: AskMemory,
}

impl Outside {
    /// This machine's cgroups and `nvidia-smi`.
    pub fn machine() -> Self {
        Self::with(Path::new(CGROUP_ROOT), Arc::new(|pids| Box::pin(async move { gpu_memory::process_memory(&pids).await })))
    }

    /// Nothing is measured from outside.
    pub fn nothing() -> Self {
        Self::with(Path::new("/nonexistent"), Arc::new(|_| Box::pin(async { None })))
    }

    fn with(cgroups: &Path, ask: AskMemory) -> Self {
        Self { cgroups: cgroups.to_path_buf(), ask }
    }

    /// The processes of `unit` now, in this process's own numbers; empty when
    /// the unit is not running here.
    fn pids_of(&self, unit: &str) -> Vec<u32> {
        let file = self.cgroups.join("system.slice").join(format!("{unit}.service")).join("cgroup.procs");
        std::fs::read_to_string(file).map(|text| text.lines().filter_map(|line| line.trim().parse().ok()).collect()).unwrap_or_default()
    }

    /// What the processes of `unit` hold of the devices, when the tool lists any
    /// of them.
    pub async fn size_of(&self, unit: &str) -> Option<u64> {
        let pids = self.pids_of(unit);
        if pids.is_empty() {
            return None;
        }
        (self.ask)(pids).await.filter(|size| *size > 0)
    }
}

/// The unit that runs the service of `row`, when the row is this machine's own
/// (its address is the loopback) and the list gives the service one.
fn local_unit(row: &AiEndpoint) -> Option<&'static str> {
    if !rag_core::loopback_owner::is_loopback_url(&row.url) {
        return None;
    }
    rag_core::ai_services::get(&row.service).and_then(|spec| spec.unit.as_deref())
}

/// The groups of the rows that use a device of ours: a group of hosted APIs
/// has none.
fn device_groups(rows: &[AiEndpoint]) -> BTreeSet<String> {
    rows.iter().filter(|row| takes_gpu(&row.url)).map(|row| row.group.clone()).collect()
}

/// What `rows` and the file say of each group's memory, given to the arbiter.
/// The group of this machine's own GPU has one when the upscaler is offered
/// even if no row of the table is on this machine (`upscaler`: it runs on the
/// machine's GPU whatever the table says), and the upscaler's model has the
/// size the file says (`[upscale] vram_mb`): no server says it.
pub fn apply_budgets(gpu: &GpuGroups, config: &Config, rows: &[AiEndpoint], totals: &[GpuMemory], upscaler: bool) {
    let local = rag_core::arbiter::local_group(rows);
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

/// The resident models the arbiter was told of: the embedding rows of the
/// table. A row taken out of the table is taken back out of the arbiter, and
/// its size is no longer kept out of the budget.
#[derive(Default)]
pub struct Residents {
    declared: HashSet<ModelKey>,
}

impl Residents {
    /// Declare the table's embedding rows resident, each taking `bytes`.
    pub fn apply(&mut self, gpu: &GpuGroups, rows: &[AiEndpoint], bytes: u64) {
        let now: HashSet<ModelKey> = rows.iter().filter_map(|row| crate::embeddings::declare_resident(gpu, row, bytes)).collect();
        for gone in self.declared.difference(&now) {
            gpu.forget_resident(gone);
        }
        self.declared = now;
    }
}

/// Ask the servers of `rows` what their loaded models take, and tell the
/// arbiter. A server that does not answer, or does not say, tells nothing,
/// unless it is one of this machine's own units that `outside` can measure.
pub async fn measure(gpu: &GpuGroups, rows: &[AiEndpoint], http: &LlmHttp, outside: &Outside) {
    let mut asked: BTreeSet<String> = BTreeSet::new();
    for row in rows.iter().filter(|row| takes_gpu(&row.url)) {
        if row.is_llm() {
            // One Ollama is asked once, for all its rows.
            if row.service != "ollama" || !asked.insert(row.url.clone()) {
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
                    }
                }
            }
        } else if rag_core::ai_services::family_of(&row.service) == Some(rag_core::ai_services::Family::Embedding) {
            // Its size is the file's: it does not say.
            continue;
        } else {
            let service = AiService::for_row(http.ai.clone(), row);
            let Ok(status) = service.status(false, None, ASK_TIMEOUT).await else {
                continue;
            };
            let loaded = status.get("loaded").and_then(serde_json::Value::as_bool).unwrap_or(false);
            if !loaded {
                continue;
            }
            let said = status.get("vram_bytes").and_then(serde_json::Value::as_u64).filter(|size| *size > 0);
            let size = match (said, local_unit(row)) {
                (Some(size), _) => Some(size),
                (None, Some(unit)) => outside.size_of(unit).await,
                (None, None) => None,
            };
            if let Some(size) = size {
                gpu.observe_size(&endpoint_key(row), size);
            }
        }
    }
}

/// The round: the memory of the groups and the sizes of the models, every
/// [`INTERVAL`], for as long as the server runs.
pub async fn run(gpu: &'static GpuGroups, db: Db, http: LlmHttp, config: Config) {
    let mut totals: Vec<GpuMemory> = Vec::new();
    let mut read_at: Option<Instant> = None;
    let mut residents = Residents::default();
    let outside = Outside::machine();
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
                residents.apply(gpu, &rows, config.arbiter.embedding_bytes());
                measure(gpu, &rows, &http, &outside).await;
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
    use rag_core::arbiter::gpu::LeaseClass;
    use rag_core::arbiter::models::ModelKey;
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
        let said = GroupConfig { vram_mb: Some(8192), gpu_index: Some(1) };
        assert_eq!(group_memory(Some(&said), &totals(), false), Some(8 * GB), "vram_mb wins over gpu_index");
        let indexed = GroupConfig { vram_mb: None, gpu_index: Some(1) };
        assert_eq!(group_memory(Some(&indexed), &totals(), false), Some(24 * GB));
        assert_eq!(group_memory(Some(&GroupConfig { vram_mb: None, gpu_index: Some(7) }), &totals(), true), None, "no such device");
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
        let http = LlmHttp::of(&rag_core::http::Clients::new(None).unwrap());
        let config = Config::parse("listen = \"127.0.0.1:1\"\ndata_dir = \"/d\"\n[groups.gpu1]\nvram_mb = 12288\n").unwrap();
        apply_budgets(gpu, &config, &rows, &[], false);

        // Before anything is known, the second model displaces the first.
        let gemma = endpoint_key(&rows[0]);
        let whisper = endpoint_key(&rows[1]);
        assert_eq!(gemma, ModelKey::new("gpu1", "ollama", "gemma4"));
        let held = gpu.use_model(&gemma, LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(!gpu.fits_now(&whisper), "sizes unknown: one at a time");

        measure(gpu, &rows, &http, &Outside::nothing()).await;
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
        measure(gpu, &rows, &LlmHttp::of(&rag_core::http::Clients::new(None).unwrap()), &Outside::nothing()).await;
        for row in &rows {
            let held = gpu.use_model(&endpoint_key(row), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
            assert!(gpu.snapshot()[0].models.iter().all(|model| model.size.is_none()), "{}: no size", row.id.as_deref().unwrap());
            drop(held);
        }
    }

    /// The embedding rows of the table are declared resident, each with the
    /// size the file gives; one taken out of the table is taken back out, so its
    /// size is no longer kept from the budget; a hosted API's row has no device
    /// of ours, so none is kept for it.
    #[tokio::test]
    async fn the_embedding_rows_are_resident_and_leave_with_their_rows() {
        let table = |text: &str| rows(text);
        let both = table(
            r#"[{"service": "embedding", "url": "http://127.0.0.1:6900", "id": "bge", "group": "gpu1"},
                {"service": "embedding", "url": "https://api.openai.com/v1", "id": "hosted", "group": "cloud", "api_key": "k"},
                {"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}]"#,
        );
        let gpu = gpu();
        let mut residents = Residents::default();
        residents.apply(gpu, &both, GB);
        let shown = |gpu: &GpuGroups| -> Vec<(String, String, bool, Option<u64>)> {
            gpu.snapshot().into_iter().flat_map(|group| group.models.into_iter().map(move |model| (group.group.clone(), model.service, model.resident, model.size))).collect()
        };
        assert_eq!(shown(gpu), [("gpu1".to_string(), "embedding".to_string(), true, Some(GB))]);
        residents.apply(gpu, &both, GB);
        assert_eq!(shown(gpu).len(), 1, "said again, it changes nothing");
        residents.apply(gpu, &table(r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}]"#), GB);
        assert!(shown(gpu).is_empty(), "the row left the table, and its model left the arbiter");
        // A model in use is not forgotten from under its use.
        residents.apply(gpu, &both, GB);
        let key = ModelKey::new("gpu1", "embedding", "");
        let used = gpu.use_model(&key, LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        residents.apply(gpu, &table(r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}]"#), GB);
        assert_eq!(shown(gpu).len(), 1, "in use");
        drop(used);
    }

    /// An embedding server is not asked what it takes (it has no status of the
    /// AI services' kind): the size is the file's.
    #[tokio::test]
    async fn an_embedding_server_is_not_asked_for_its_size() {
        let asked = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
        let seen = asked.clone();
        let app = Router::new().fallback(move |uri: axum::http::Uri| {
            let seen = seen.clone();
            async move {
                seen.lock().push(uri.path().to_string());
                Json(json!({"loaded": true, "vram_bytes": 5u64 << 30}))
            }
        });
        let url = serve(app).await;
        let rows = rows(&json!([{"service": "embedding", "url": url, "id": "bge", "group": "gpu1"}]).to_string());
        let gpu = gpu();
        measure(gpu, &rows, &LlmHttp::of(&rag_core::http::Clients::new(None).unwrap()), &Outside::nothing()).await;
        assert!(asked.lock().is_empty(), "asked {:?}", asked.lock());
        assert!(gpu.snapshot().is_empty());
    }

    /// A fake `/sys/fs/cgroup` with the processes of `unit`, and a fake `nvidia-smi`
    /// that lists `listed` (pid, MiB): what `Outside` reads and asks.
    fn outside_with(unit: &str, pids: &[u32], listed: &'static [(u32, u64)]) -> (Outside, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("ai-router-cgroups-{}", uuid::Uuid::new_v4()));
        let dir = root.join("system.slice").join(format!("{unit}.service"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cgroup.procs"), pids.iter().map(|pid| format!("{pid}\n")).collect::<String>()).unwrap();
        let ask: AskMemory = Arc::new(move |asked| {
            Box::pin(async move {
                let output: String = listed.iter().map(|(pid, mib)| format!("{pid}, {mib}\n")).collect();
                rag_core::gpu_memory::parse_process_memory(&output, &asked)
            })
        });
        (Outside::with(&root, ask), root)
    }

    /// A service that says it is loaded and does not say what it takes (an
    /// `ai-worker` mode in a PID namespace of its own) is measured from its
    /// unit's cgroup against the pids the tool lists; the pids that are the unit's
    /// are summed, and no other process is.
    #[tokio::test]
    async fn a_service_that_does_not_say_is_measured_from_its_units_cgroup() {
        let service = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": true, "vram_bytes": Value::Null})) }))).await;
        let rows = rows(&json!([{"service": "yomitoku", "url": service, "id": "ocr", "group": "gpu1"}]).to_string());
        let http = LlmHttp::of(&rag_core::http::Clients::new(None).unwrap());
        let key = endpoint_key(&rows[0]);
        let size = |gpu: &GpuGroups| gpu.snapshot().into_iter().flat_map(|group| group.models).find(|model| model.service == "yomitoku").and_then(|model| model.size);

        // The unit's two processes are listed (and another process is too).
        let (outside, root) = outside_with("rag-yomitoku", &[501, 502], &[(501, 800), (502, 90), (900, 4000)]);
        let gpu_a = gpu();
        measure(gpu_a, &rows, &http, &outside).await;
        let held = gpu_a.use_model(&key, LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert_eq!(size(gpu_a), Some(890 << 20), "the unit's processes, not the other one");
        drop(held);

        // The tool lists none of the unit's pids (another PID namespace): nothing is said.
        let (apart, apart_root) = outside_with("rag-yomitoku", &[501, 502], &[(7001, 800)]);
        let gpu_b = gpu();
        measure(gpu_b, &rows, &http, &apart).await;
        let held = gpu_b.use_model(&key, LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert_eq!(size(gpu_b), None, "pids that do not meet are not a size");
        drop(held);

        // A unit that does not run here, and a row that is not this machine's.
        let (empty, empty_root) = outside_with("rag-yomitoku", &[], &[(501, 800)]);
        let gpu_c = gpu();
        measure(gpu_c, &rows, &http, &empty).await;
        assert!(gpu_c.snapshot().iter().all(|group| group.models.iter().all(|model| model.size.is_none())));
        assert_eq!(local_unit(&rows[0]), Some("rag-yomitoku"));
        let remote = AiEndpoint::new("yomitoku", "http://10.0.0.9:8601", "gpu1");
        assert_eq!(local_unit(&remote), None, "a unit of another machine is not read here");
        for dir in [root, apart_root, empty_root] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// What the service itself says wins over the measure from outside.
    #[tokio::test]
    async fn what_a_service_says_is_not_measured_again() {
        let service = serve(Router::new().route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": true, "vram_bytes": 3u64 << 30})) }))).await;
        let rows = rows(&json!([{"service": "face", "url": service, "id": "face", "group": "gpu1"}]).to_string());
        let (outside, root) = outside_with("rag-face", &[601], &[(601, 100)]);
        let gpu = gpu();
        measure(gpu, &rows, &LlmHttp::of(&rag_core::http::Clients::new(None).unwrap()), &outside).await;
        let held = gpu.use_model(&endpoint_key(&rows[0]), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert_eq!(gpu.snapshot()[0].models[0].size, Some(3 * GB));
        drop(held);
        let _ = std::fs::remove_dir_all(root);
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
}
