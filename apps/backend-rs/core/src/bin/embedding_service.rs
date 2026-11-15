fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Before anything else: its llama-server runs as the same user, and must
    // not read the texts of the other requests from /proc/<pid>/mem.
    let undumpable = ai_router_core::process::forbid_inspection();
    ai_router_core::logging::init();
    if let Err(error) = undumpable {
        tracing::error!(%error, "the embedding service could not make itself undumpable");
        std::process::exit(1);
    }

    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(ai_router_core::embedding_service::run())
}
