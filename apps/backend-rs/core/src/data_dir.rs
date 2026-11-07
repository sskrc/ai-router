//! The data directory (`AI_ROUTER_DATA_DIR`): the databases, the caches, the logs
//! and the work space live under it, beside the settings and outside every
//! pool, so adding, emptying or losing a pool never takes them with it.
//! `async-setup.sh` sets it; without it (a bare `cargo run`) the user's state
//! directory stands in, never the current one (a root-owned
//! `system_config.db` and `branding/` kept appearing in the work tree).

use std::path::PathBuf;

/// `AI_ROUTER_DATA_DIR`, when it is set.
pub fn configured() -> Option<PathBuf> {
    crate::env::env_optional_string("AI_ROUTER_DATA_DIR")
        .map(|dir| PathBuf::from(dir.trim_end_matches('/')))
}

/// The data directory: `AI_ROUTER_DATA_DIR`, or the user's state directory.
pub fn root() -> PathBuf {
    configured().unwrap_or_else(default_state_dir)
}

/// `$XDG_DATA_HOME/ai-router`, falling back to `~/.local/share/ai-router`
/// and finally to a temp directory, so an unconfigured run always has a
/// writable home that is not the source tree.
fn default_state_dir() -> PathBuf {
    use crate::env::env_path;

    env_path("XDG_DATA_HOME")
        .or_else(|| home().map(|home| home.join(".local").join("share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("ai-router")
}

/// The home of the user the process runs as (`HOME`).
pub fn home() -> Option<PathBuf> {
    crate::env::env_path("HOME")
}

/// The native programs' run logs (whisper.cpp): `<data>/logs/native`.
pub fn native_logs() -> PathBuf {
    root().join("logs").join("native")
}

/// The metadata database: `<data>/metadata/metadata.db`.
pub fn metadata_db_path() -> PathBuf {
    root().join("metadata").join("metadata.db")
}

/// The system settings database (`FS_SYSTEM_CONFIG_DB`, or
/// `<data>/system/system_config.db`), and so where `branding/` is made next
/// to it (`SettingsStore::branding_dir`).
pub fn system_config_db_path() -> PathBuf {
    crate::env::env_path("FS_SYSTEM_CONFIG_DB")
        .unwrap_or_else(|| root().join("system").join("system_config.db"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Production always sets one of the two variables, so the branch this
    /// changes is the unconfigured one: it must not put a database (and a
    /// `branding/` beside it) into whatever directory the process was started
    /// from.
    #[test]
    fn an_unconfigured_run_stays_out_of_the_working_directory() {
        use crate::env::set_for_test;
        let home = std::env::temp_dir().join(format!("ai-router-w19-{}", uuid::Uuid::new_v4()));
        set_for_test("FS_SYSTEM_CONFIG_DB", None);
        set_for_test("AI_ROUTER_DATA_DIR", None);
        set_for_test("XDG_DATA_HOME", home.to_str());

        let path = system_config_db_path();
        assert_eq!(path, home.join("ai-router/system/system_config.db"));
        assert!(
            !path.starts_with(std::env::current_dir().unwrap()),
            "an unconfigured run must not write into the work tree: {path:?}"
        );

        // Both explicit settings still win, in the documented order.
        set_for_test("AI_ROUTER_DATA_DIR", Some("/srv/app-data/"));
        assert_eq!(
            system_config_db_path(),
            PathBuf::from("/srv/app-data/system/system_config.db")
        );
        set_for_test("FS_SYSTEM_CONFIG_DB", Some("/tmp/explicit.db"));
        assert_eq!(system_config_db_path(), PathBuf::from("/tmp/explicit.db"));

        set_for_test("FS_SYSTEM_CONFIG_DB", None);
        set_for_test("AI_ROUTER_DATA_DIR", None);
        set_for_test("XDG_DATA_HOME", None);
    }
}
