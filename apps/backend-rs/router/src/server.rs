//! `ai_router serve`: the database, the liveness round and the HTTP server.

use crate::api::{self, AppState};
use crate::completion::Serving;
use crate::config::Config;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::files::FileStore;
use crate::liveness::{self, Liveness, Probes};
use crate::vram;
use crate::windows::WindowConfig;
use rag_core::http::Clients;
use rag_core::llm::LlmHttp;
use std::sync::Arc;

/// Serve until SIGINT or SIGTERM. The signals are handled here because a
/// service that runs as PID 1 of its own PID namespace is not stopped by a
/// SIGTERM nothing handles (`PrivatePIDs`).
pub async fn serve(config: Config) -> Result<()> {
    let db = Db::open(&config.data_dir)?;
    prepare_converters(&config);
    let clients = Clients::new(None).map_err(Error::Invalid)?;
    let liveness = Arc::new(Liveness::default());
    let probes = Probes { llm: LlmHttp::of(&clients), ai: clients.ai.clone() };
    // The arbiter of this process: the groups' models, and who may use them.
    let gpu: &'static rag_core::arbiter::gpu::GpuGroups = &rag_core::arbiter::arbiter().gpu;
    let evictor_rows = db.clone();
    rag_core::arbiter::arbiter().set_evictor(rag_core::gpu_group::EndpointEvictor::new(LlmHttp::of(&clients), move || crate::endpoints::load(&evictor_rows).unwrap_or_default()));
    let mut serving = Serving::new(LlmHttp::of(&clients), gpu, WindowConfig::of(&config.arbiter));
    serving.embedding_bytes = config.arbiter.embedding_bytes();
    serving.upscale = crate::upscale::Upscaler::from_config(&config.upscale);
    if !serving.upscale.offered() {
        tracing::info!("the upscaler (realesrgan-ncnn-vulkan and ai_router_image) is not installed: no upscale jobs");
    }
    let serving = Arc::new(serving);
    let round = tokio::spawn(liveness::run(liveness.clone(), db.clone(), probes));
    let sizes = tokio::spawn(vram::run(gpu, db.clone(), LlmHttp::of(&clients), config.clone()));

    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    tracing::info!(listen = %listener.local_addr()?, version = env!("CARGO_PKG_VERSION"), "the AI-Router is up");
    // What was running when the last run stopped did not end.
    let unfinished = crate::jobs::fail_unfinished(&db)?;
    if unfinished > 0 {
        tracing::warn!(unfinished, "jobs that were running when the router stopped are failed");
    }
    let files = FileStore::open(db.clone(), config.data_dir.join("files"), config.files.clone())?;
    let turns = crate::turns::Turns::new(clients.clone(), config.turns.clone(), &config.harness);
    let sweeper = tokio::spawn(sweep_files(files.clone(), db.clone(), turns.clone()));
    let app = api::router(AppState { db, liveness, public_url: config.public_url.clone(), serving, files, jobs: Default::default(), turns }).merge(crate::admin_ui::routes(config.admin_ui_dir.clone()));
    axum::serve(listener, app).with_graceful_shutdown(stopped()).await?;
    round.abort();
    sizes.abort();
    sweeper.abort();
    tracing::info!("the AI-Router stopped");
    Ok(())
}

/// What the converters the router starts (ffmpeg, yt-dlp, the picture child, the
/// upscaler) see and use, before the first one runs.
///
/// They are not to see the data directory (`router.db` holds the rows' API keys
/// and the tokens' hashes, and the files are the callers'), and they run in a
/// cgroup with a task and memory cap of its own when the unit delegates one
/// (`Delegate=yes`), so that a converter taken over by a crafted file cannot
/// fill the router's. `rag_core` takes the data directory from `RAG_DATA_DIR`
/// (the router reads no variable itself): the setup writes it into the unit,
/// from the same setting as `data_dir`. Told apart, the converters would see
/// what is not the router's to show, so it is said loudly.
fn prepare_converters(config: &Config) {
    if rag_core::data_dir::configured().as_deref() != Some(config.data_dir.as_path()) {
        tracing::warn!(
            data_dir = %config.data_dir.display(),
            "RAG_DATA_DIR is not the data_dir of the configuration (the setup writes both from AI_ROUTER_DATA_DIR): the converters are not kept from the router's database and files"
        );
    }
    rag_core::converter_sandbox::hide_from_converters("", &[]);
    rag_core::converter::prepare_cgroup();
}

/// What has expired in the file store is removed once a minute.
async fn sweep_files(files: FileStore, db: Db, turns: Arc<crate::turns::Turns>) {
    let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
    loop {
        every.tick().await;
        let jobs = crate::jobs::sweep(&db);
        turns.sweep();
        let swept = files.sweep().await;
        if swept > 0 {
            tracing::info!(swept, jobs, "expired files were removed");
        }
    }
}

async fn stopped() {
    use tokio::signal::unix::{signal, SignalKind};
    let mut terminate = signal(SignalKind::terminate()).expect("a SIGTERM handler");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}
