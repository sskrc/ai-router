//! The users and the places of the machine that the chat's installer makes and
//! the chat server uses: the converters' user and where their workspaces go, and
//! the user the stdio MCP servers run as and its home.
//!
//! The names are the chat's own (`ai-chat-*`), never AI-Router's: the two may be
//! installed on one machine, and a converter or an MCP server of one must not run
//! as the other's user, reach the other's workspaces, or take a uid the other
//! has leased (`converter`'s pool is the chat's too). The chat's installer (I1 of
//! chat-product-split-2026-11-07.md) makes these users and places with the same
//! names; when it comes, it reads them from here, or the two read one file and a
//! test compares them (the copy's source, `core/src/setup_constants.rs` of
//! AI-Router's `ai-router-core`, reads AI-Router's `setup/constants.json`).

/// The user converters run as when this process is root: a system user without
/// a login or a home, in no group but its own.
pub const CONVERTER_USER: &str = "ai-chat-convert";

/// Where the converters' workspaces go when this process is root: root's and
/// 0711, on disk rather than the RAM-backed /tmp (a conversion's output, a
/// download).
pub const CONVERTER_WORKSPACES: &str = "/var/lib/ai-chat-convert";

/// Where a process claims a uid of the converters' pool against the other
/// processes of this machine (`converter::claim_uid`).
pub const CONVERTER_UID_CLAIMS: &str = "/run/ai-chat/converter-uids";

/// The user stdio MCP servers run as when this process is root, and its home.
pub const MCP_USER: &str = "ai-chat-mcp";
pub const MCP_HOME: &str = "/var/lib/ai-chat-mcp";

#[cfg(test)]
mod tests {
    use super::*;

    /// The users and places are the chat's own: none is AI-Router's (or the app's
    /// that was before it), so the two products on one machine keep apart.
    #[test]
    fn the_users_and_places_are_the_chats_own() {
        for name in [CONVERTER_USER, MCP_USER] {
            assert!(name.starts_with("ai-chat-") && name.len() <= 32, "{name}");
        }
        for place in [CONVERTER_WORKSPACES, CONVERTER_UID_CLAIMS, MCP_HOME] {
            assert!(place.starts_with('/') && place.contains("/ai-chat"), "{place}");
        }
        // AI-Router's (its `setup/constants.json`): the converters' user and
        // workspaces, the MCP servers' user and home, its uid claims.
        for theirs in ["ai-convert", "/var/lib/ai-convert", "ai-mcp", "/var/lib/ai-mcp", "/run/ai-router/converter-uids"] {
            for ours in [CONVERTER_USER, CONVERTER_WORKSPACES, CONVERTER_UID_CLAIMS, MCP_USER, MCP_HOME] {
                assert_ne!(ours, theirs);
            }
        }
    }
}
