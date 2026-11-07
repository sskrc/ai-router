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
use ai_router_core::http::Clients;
use std::sync::Arc;

/// Serve until SIGINT or SIGTERM. The signals are handled here because a
/// service that runs as PID 1 of its own PID namespace is not stopped by a
/// SIGTERM nothing handles (`PrivatePIDs`).
pub async fn serve(config: Config) -> Result<()> {
    let db = Db::open(&config.data_dir)?;
    let hidden = prepare_converters(&config);
    let clients = Clients::new(None).map_err(Error::Invalid)?;
    let liveness = Arc::new(Liveness::default());
    // The web search's SearXNG, asked through the client of the services that are not AI services.
    let search = crate::search::Search::of(&config.search, clients.support.clone());
    if search.is_none() {
        tracing::info!("no SearXNG in [search]: no web search");
    }
    // The arbiter of this process: the groups' models, and who may use them.
    let gpu: &'static ai_router_core::arbiter::gpu::GpuGroups = &ai_router_core::arbiter::arbiter().gpu;
    let evictor_rows = db.clone();
    ai_router_core::arbiter::arbiter().set_evictor(ai_router_core::gpu_group::EndpointEvictor::new(clients.llm(), move || crate::endpoints::load(&evictor_rows).unwrap_or_default()));
    let mut serving = Serving::new(clients.llm(), gpu, WindowConfig::of(&config.arbiter));
    serving.embedding_bytes = config.arbiter.embedding_bytes();
    serving.upscale = crate::upscale::Upscaler::from_config(&config.upscale);
    if !serving.upscale.offered() {
        tracing::info!("the upscaler (realesrgan-ncnn-vulkan and ai_router_image) is not installed: no upscale jobs");
    }
    // The round asks the LLM servers through the calls' catalog: what it hears serves them.
    let probes = Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: serving.catalog.clone(), search: search.clone() };
    serving.search = search;
    let serving = Arc::new(serving);
    let round = tokio::spawn(liveness::run(liveness.clone(), db.clone(), probes));
    let sizes = tokio::spawn(vram::run(gpu, db.clone(), clients.llm(), config.clone()));

    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    tracing::info!(listen = %listener.local_addr()?, version = env!("CARGO_PKG_VERSION"), "the AI-Router is up");
    // What was running when the last run stopped did not end.
    let unfinished = crate::jobs::fail_unfinished(&db)?;
    if unfinished > 0 {
        tracing::warn!(unfinished, "jobs that were running when the router stopped are failed");
    }
    let files = FileStore::open(db.clone(), config.data_dir.join("files"), config.files.clone())?;
    let turns = crate::turns::Turns::new(clients.clone(), config.turns.clone(), &config.harness, hidden);
    let sweeper = tokio::spawn(sweep_files(files.clone(), db.clone(), turns.clone()));
    let app = api::router(AppState { db, liveness, public_url: config.public_url.clone(), serving, files, jobs: Default::default(), turns }).merge(crate::admin_ui::routes(config.admin_ui_dir.clone()));
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(stopped()).await?;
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
/// fill the router's. The data directory is the configuration's `data_dir`,
/// passed to `ai_router_core`, not a second value of the environment's that could
/// differ (ai-router-client-and-capabilities-2026-11-01.md). What else the
/// configuration says to hide (`hide_paths`: the storage of the app beside
/// this router) is hidden from them too, and the places covered are returned for
/// the stdio MCP servers, which are started in a mount namespace of their own
/// and get the same cover (ai-router-security-review-2026-11-01.md RS-4).
fn prepare_converters(config: &Config) -> Vec<std::path::PathBuf> {
    let covered = ai_router_core::converter_sandbox::hide_data_dir_from_converters(&config.data_dir, &config.hide_paths);
    ai_router_core::converter::prepare_cgroup();
    covered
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
