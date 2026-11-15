//! The data directory (`AI_ROUTER_DATA_DIR`): the databases, the caches, the logs
//! and the work space live under it. The setup sets it; without it (a bare
//! `cargo run`) the user's state directory stands in, never the current one
//! (a root-owned database kept appearing in the work tree).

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

#[cfg(test)]
mod tests {
    use super::*;

    /// Production always sets the variable, so the branch this changes is the
    /// unconfigured one: it must not put a database (or a log) into whatever
    /// directory the process was started from.
    #[test]
    fn an_unconfigured_run_stays_out_of_the_working_directory() {
        use crate::env::set_for_test;
        let home = std::env::temp_dir().join(format!("ai-router-w19-{}", uuid::Uuid::new_v4()));
        set_for_test("AI_ROUTER_DATA_DIR", None);
        set_for_test("XDG_DATA_HOME", home.to_str());

        let path = root();
        assert_eq!(path, home.join("ai-router"));
        assert!(
            !path.starts_with(std::env::current_dir().unwrap()),
            "an unconfigured run must not write into the work tree: {path:?}"
        );

        // The explicit setting still wins.
        set_for_test("AI_ROUTER_DATA_DIR", Some("/srv/app-data/"));
        assert_eq!(root(), PathBuf::from("/srv/app-data"));

        set_for_test("AI_ROUTER_DATA_DIR", None);
        set_for_test("XDG_DATA_HOME", None);
    }
}
