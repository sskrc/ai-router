//! What the backend and the setup both hold, from `setup/constants.json`:
//! the converter broker's user, the place of its workspaces, its socket and
//! the group that may connect to it; the user and home of the stdio MCP
//! servers; the tool that hides the storage from the AI units; the Caddy ports
//! the LXD proxy devices connect to; the support services' ports and
//! Authentik's application; where the GPU inventory is. The setup makes the users and writes the
//! units with the same file (the container's installer gets its values written
//! in, setup/bundle-container.sh). Each side had its own copy, which a test
//! compared (architecture-review-setup-render-2026-10-18.md).

use std::sync::LazyLock;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupConstants {
    /// The user converters run as when this process is root.
    #[serde(rename = "RAG_CONVERT_USER")]
    pub converter_user: String,
    /// Where the converters' workspaces go when this process is root.
    #[serde(rename = "RAG_CONVERT_WORKSPACES")]
    pub converter_workspaces: String,
    /// Where rag-convert.socket listens.
    #[serde(rename = "RAG_CONVERT_SOCKET")]
    pub converter_socket: String,
    /// The group the socket belongs to (`SocketGroup=`, mode 0660).
    #[serde(rename = "RAG_CONVERT_CLIENTS_GROUP")]
    pub converter_clients_group: String,
    /// The user stdio MCP servers run as, and its home.
    #[serde(rename = "RAG_MCP_USER")]
    pub mcp_user: String,
    #[serde(rename = "RAG_MCP_HOME")]
    pub mcp_home: String,
    /// The tool the backend runs to hide what lies outside the data directory
    /// from the AI units (`install_storage_hide_tool`).
    #[serde(rename = "RAG_STORAGE_HIDE_TOOL")]
    pub storage_hide_tool: String,
    /// Caddy's ports for the LXD proxy devices (app, Authentik, AI gateway).
    #[serde(rename = "CADDY_PROXY_PORT_APP")]
    pub caddy_proxy_port_app: u16,
    #[serde(rename = "CADDY_PROXY_PORT_AUTH")]
    pub caddy_proxy_port_auth: u16,
    #[serde(rename = "CADDY_PROXY_PORT_AI")]
    pub caddy_proxy_port_ai: u16,
    /// The support services' ports on the container's loopback (compose
    /// publishes them there), and Authentik's application for this app.
    #[serde(rename = "QDRANT_PORT")]
    pub qdrant_port: u16,
    #[serde(rename = "COLLABORA_PORT")]
    pub collabora_port: u16,
    #[serde(rename = "AUTHENTIK_HTTP_PORT")]
    pub authentik_http_port: u16,
    #[serde(rename = "AUTHENTIK_HTTPS_PORT")]
    pub authentik_https_port: u16,
    #[serde(rename = "AUTHENTIK_APP_SLUG")]
    pub authentik_app_slug: String,
    /// The GPUs the setup found in the container (scripts/setup/gpu_probe.py,
    /// common::gpu_inventory).
    #[serde(rename = "RAG_GPU_FILE")]
    pub gpu_file: String,
}

static CONSTANTS: LazyLock<SetupConstants> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../setup/constants.json")).expect("setup/constants.json")
});

/// The constants (read once).
pub fn get() -> &'static SetupConstants {
    &CONSTANTS
}

#[cfg(test)]
mod tests {
}
