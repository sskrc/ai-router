//! `ai_chat serve`: the database, the turns and the HTTP server.

use crate::api::{self, AppState};
use crate::config::Config;
use crate::db::Db;
use crate::error::{Error, Result};
use ai_chat_base::http::Clients;
use std::sync::Arc;

/// Serve until SIGINT or SIGTERM. The signals are handled here because a
/// service that runs as PID 1 of its own PID namespace is not stopped by a
/// SIGTERM nothing handles (`PrivatePIDs`).
pub async fn serve(config: Config) -> Result<()> {
    let db = Db::open(&config.server.data_dir)?;
    // The rows of what ran out stay until the first sweep; what a killed run left half-written goes now.
    let files = crate::files::Files::open(db.clone(), config.files.clone())?;
    let hidden = prepare_converters(&config);
    let clients = Clients::new().map_err(Error::Invalid)?;
    // The external APIs' keys are read now, from files of the server's user's alone.
    let connections = crate::connections::Connections::load(&config.connections)?;
    // A picture a caller gives a turn is not shown to the model until the installer brings the child that copies it (I1).
    let turns = crate::turns::Turns::new(clients, &config, connections, hidden, None);
    let names: Vec<&str> = turns.connections.names().collect();
    if names.is_empty() {
        tracing::warn!("the configuration names no connection ([[connections]]): every turn is refused");
    } else {
        tracing::info!(connections = %names.join(","), "the connections a token may call a model through");
    }
    let listener = tokio::net::TcpListener::bind(config.server.listen).await?;
    tracing::info!(listen = %listener.local_addr()?, version = env!("CARGO_PKG_VERSION"), "the chat server is up");
    let sweeper = tokio::spawn(sweep(turns.clone(), db.clone()));
    // What a turn and `/v1/capabilities` read of AI-Router and of the external APIs.
    let round = tokio::spawn(crate::liveness::Liveness::run(turns.clone(), db.clone()));
    let file_sweeper = tokio::spawn(sweep_files(files.clone()));
    // Whether `run_code` can run: asked of the sandbox broker, the one way the code runs.
    let sandbox = config.turns.code_sandbox.then(|| tokio::spawn(turns.clone().watch_sandbox()));
    let app = api::router(AppState { db, limits: Arc::default(), turns, files });
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(stopped()).await?;
    sweeper.abort();
    file_sweeper.abort();
    round.abort();
    if let Some(sandbox) = sandbox {
        sandbox.abort();
    }
    tracing::info!("the chat server stopped");
    Ok(())
}

/// What the converters and the stdio MCP servers the harness starts see and
/// use, before the first one runs.
///
/// They are not to see the data directory (`chat.db` holds the AI-Router tokens
/// bound to the chat's) or the chat's files (the callers'), and they run in
/// a cgroup with a task and memory cap of its own when the unit delegates one
/// (`Delegate=yes`). What else the configuration says to hide (`hide_paths`) is
/// hidden from them too, and the places covered are returned for the stdio MCP
/// servers, which are started in a mount namespace of their own and get the
/// same cover (ai-router-security-review-2026-11-01.md RS-4).
fn prepare_converters(config: &Config) -> Vec<std::path::PathBuf> {
    let mut hide = config.server.hide_paths.clone();
    let files = config.files.place();
    if !files.starts_with(&config.server.data_dir) {
        hide.push(files);
    }
    let covered = ai_chat_base::converter_sandbox::hide_data_dir_from_converters(&config.server.data_dir, &hide);
    ai_chat_base::converter::prepare_cgroup();
    covered
}

/// Once a minute, the turns that ended a while ago are forgotten, the cards
/// that ran out are taken out of `chat.db` with what they show, and so are the
/// rows of the short tokens that ran out (they were refused already).
async fn sweep(turns: Arc<crate::turns::Turns>, db: Db) {
    let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
    loop {
        every.tick().await;
        turns.sweep();
        match db.run(|db| crate::turns::ports::sweep_cards(db, crate::util::now_ms())).await {
            Ok(0) => {}
            Ok(swept) => tracing::info!(swept, "cards that ran out were removed"),
            Err(error) => tracing::warn!(%error, "the cards that ran out could not be removed"),
        }
        if let Err(error) = db.run(|db| crate::session_tokens::sweep(db, crate::util::now_ms())).await {
            tracing::warn!(%error, "the short tokens that ran out could not be removed");
        }
    }
}

/// Every `[files] sweep_seconds`, the chat's files that ran out are removed, rows
/// and bytes: what ran out is never read again in the meantime (every read asks
/// for a file that has not), so the sweep only frees the room and the disk.
async fn sweep_files(files: crate::files::Files) {
    let mut every = tokio::time::interval(files.config().sweep_every());
    loop {
        every.tick().await;
        let swept = files.sweep().await;
        if swept > 0 {
            tracing::info!(swept, "files of the chat's that ran out were removed");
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
