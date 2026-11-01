//! The limits the loop and the tools read their defaults from.

// Non-zero default so a looping or injection-driven model cannot run the
// tool/LLM loop unbounded. Operators can override via AI_AGENT_MAX_STEPS (set
// it to 0 to explicitly opt into an unbounded loop).
pub const DEFAULT_AGENT_MAX_STEPS: usize = 40;
pub const DEFAULT_MAX_SEARCH_RESULTS: usize = 12;
pub const DEFAULT_MAX_SCAN_DIRS: usize = 500;
pub const DEFAULT_MAX_SEARCH_DEPTH: usize = 8;
pub const DEFAULT_MAX_READ_CHARS: usize = 16_000;
pub const DEFAULT_MAX_ATTACHMENT_BYTES: usize = 12 * 1024 * 1024;
pub const DEFAULT_MAX_ATTACHMENT_TEXT_CHARS: usize = 12_000;
pub const DEFAULT_MAX_ATTACHMENT_TOTAL_TEXT_CHARS: usize = 32_000;

pub fn direct_image_input_enabled() -> bool {
    rag_core::env::env_opt_out("AI_CHAT_DIRECT_IMAGE_INPUT")
}

pub fn direct_image_max_bytes() -> usize {
    rag_core::env::env_usize("AI_CHAT_DIRECT_IMAGE_MAX_BYTES", 20 * 1024 * 1024)
}
