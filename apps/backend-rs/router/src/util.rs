use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the epoch: what the database and the answers carry.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// The keys of the configuration and of a token's policy that left with the chat (A1 of
/// chat-product-split-2026-11-07.md). The chat is the app's own (the app that calls
/// AI-Router) since 2026-11-20; the chat server that first took them is retired.
const WENT_TO_THE_CHAT: [&str; 7] = ["turns", "harness", "tools", "mcp_servers", "skip_confirmation", "session_tokens_per_user", "cors_origins"];

/// `message`, an `unknown field` of the serde readers, with where the field went when it is one of those the
/// chat took with it: a file or a policy written for the build that had them is told, not left to guess a typo.
pub fn say_where_it_went(message: String) -> String {
    if WENT_TO_THE_CHAT.iter().any(|field| message.contains(&format!("unknown field `{field}`"))) {
        format!("{message} (the chat's settings and token fields left AI-Router with A1 of chat-product-split-2026-11-07.md; the chat is the app's own, the app that calls AI-Router, and AI-Router has none of them)")
    } else {
        message
    }
}
