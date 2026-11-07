fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Before anything else: its whisper.cpp runs as the same user, and must
    // not read the other requests' media from /proc/<pid>/mem
    // (security-review-2026-10-07.md SC-47).
    let undumpable = ai_router_core::process::forbid_inspection();
    ai_router_core::logging::init();
    if let Err(error) = undumpable {
        tracing::error!(%error, "the Whisper service could not make itself undumpable");
        std::process::exit(1);
    }
    // Its ffmpeg runs as a uid of its own, through the converter broker
    // (SC-18).
    ai_router_core::converter::use_broker();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(ai_router_core::whisper_service::run())
}
