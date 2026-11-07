//! What the server and the setup both hold, from `setup/constants.json`:
//! the converter broker's user, the place of its workspaces, its socket and
//! the group that may connect to it; the user and home of the stdio MCP
//! servers; the Caddy port the LXD proxy device connects to; where the GPU
//! inventory is. The setup makes the users and writes the units with the same
//! file (the container's installer gets its values written in,
//! setup/bundle-container.sh). Each side had its own copy, which a test
//! compares (setup_script.rs).

use std::sync::LazyLock;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupConstants {
    /// The user converters run as when this process is root.
    #[serde(rename = "AI_ROUTER_CONVERT_USER")]
    pub converter_user: String,
    /// Where the converters' workspaces go when this process is root.
    #[serde(rename = "AI_ROUTER_CONVERT_WORKSPACES")]
    pub converter_workspaces: String,
    /// Where ai-convert.socket listens.
    #[serde(rename = "AI_ROUTER_CONVERT_SOCKET")]
    pub converter_socket: String,
    /// The group the socket belongs to (`SocketGroup=`, mode 0660).
    #[serde(rename = "AI_ROUTER_CONVERT_CLIENTS_GROUP")]
    pub converter_clients_group: String,
    /// The user stdio MCP servers run as, and its home.
    #[serde(rename = "RAG_MCP_USER")]
    pub mcp_user: String,
    #[serde(rename = "RAG_MCP_HOME")]
    pub mcp_home: String,
    /// Caddy's port for the LXD proxy device (it reads a PROXY header there).
    #[serde(rename = "CADDY_PROXY_PORT_AI")]
    pub caddy_proxy_port_ai: u16,
    /// The GPUs the setup found in the container (scripts/setup/gpu_probe.py,
    /// common::gpu_inventory).
    #[serde(rename = "AI_ROUTER_GPU_FILE")]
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
