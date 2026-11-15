fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Before anything else: its llama-server runs as the same user, and must
    // not read the texts of the other requests from /proc/<pid>/mem.
    let undumpable = ai_router_core::process::forbid_inspection();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    // Then the stop signals, before the start does anything that takes time:
    // this process is PID 1 of its unit, which drops a SIGTERM that has no
    // handler (early-sigterm-and-probe-warn-2026-11-15.md).
    let stop = {
        let _in_runtime = runtime.enter();
        ai_router_core::process::StopSignal::install()
    };
    ai_router_core::logging::init();
    if let Err(error) = undumpable {
        tracing::error!(%error, "the embedding service could not make itself undumpable");
        std::process::exit(1);
    }

    let ended = runtime.block_on(ai_router_core::embedding_service::run(stop));
    // Not the runtime's drop: it waits for every blocking thread.
    runtime.shutdown_timeout(std::time::Duration::from_secs(5));
    ended
}
