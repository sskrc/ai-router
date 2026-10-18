fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Before anything else: its ffmpeg and whisper.cpp run as the same user,
    // and must not read its AI token from /proc/<pid>/environ
    // (security-review-2026-10-07.md SC-47).
    let undumpable = rag_core::process::forbid_inspection();
    rag_core::logging::init();
    if let Err(error) = undumpable {
        tracing::error!(%error, "the Whisper service could not make itself undumpable");
        std::process::exit(1);
    }
    // Its ffmpeg runs as a uid of its own, through the converter broker
    // (SC-18).
    rag_core::converter::use_broker();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(rag_core::whisper_service::run())
}
