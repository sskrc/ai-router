//! What the server and the setup both hold, from `setup/constants.json`:
//! the converter broker's user, the place of its workspaces, its socket and
//! the group that may connect to it; the Caddy port the LXD proxy device
//! connects to; where the GPU inventory is. The setup makes the users and writes the units with the same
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
    use super::get;
    use std::path::Path;

    /// A converter starts in its workspace after `/tmp`, `/var/tmp`, `/run` and
    /// `/dev` have been given their own contents in its mount namespace (the workspace
    /// bound over the scratch places, `/run` covered by an empty tmpfs, a `/dev` of
    /// its own): a workspace under one of them would be gone from its sight, and the
    /// home it is given (`HOME`, `TMPDIR`) with it. It is also what `may_cover` leaves
    /// alone (`converter_sandbox::NEEDED`).
    #[test]
    fn the_workspaces_are_not_under_a_place_a_converter_sees_replaced() {
        let workspaces = Path::new(&get().converter_workspaces);
        assert!(workspaces.is_absolute(), "{}", workspaces.display());
        for replaced in ["/tmp", "/var/tmp", "/run", "/dev"] {
            assert!(!workspaces.starts_with(replaced), "{} is under {replaced}", workspaces.display());
        }
    }
}
