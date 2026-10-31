//! `ai_router serve`: the database, the liveness round and the HTTP server.

use crate::api::{self, AppState};
use crate::completion::Serving;
use crate::config::Config;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::liveness::{self, Liveness, Probes};
use rag_core::http::Clients;
use rag_core::llm::LlmHttp;
use std::sync::Arc;

/// Serve until SIGINT or SIGTERM. The signals are handled here because a
/// service that runs as PID 1 of its own PID namespace is not stopped by a
/// SIGTERM nothing handles (`PrivatePIDs`).
pub async fn serve(config: Config) -> Result<()> {
    let db = Db::open(&config.data_dir)?;
    let clients = Clients::new(None).map_err(Error::Invalid)?;
    let liveness = Arc::new(Liveness::default());
    let probes = Probes { llm: LlmHttp::of(&clients), ai: clients.ai.clone() };
    let serving = Arc::new(Serving::new(LlmHttp::of(&clients)));
    let round = tokio::spawn(liveness::run(liveness.clone(), db.clone(), probes));

    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    tracing::info!(listen = %listener.local_addr()?, version = env!("CARGO_PKG_VERSION"), "the AI-Router is up");
    let app = api::router(AppState { db, liveness, public_url: config.public_url.clone(), serving });
    axum::serve(listener, app).with_graceful_shutdown(stopped()).await?;
    round.abort();
    tracing::info!("the AI-Router stopped");
    Ok(())
}

async fn stopped() {
    use tokio::signal::unix::{signal, SignalKind};
    let mut terminate = signal(SignalKind::terminate()).expect("a SIGTERM handler");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}
