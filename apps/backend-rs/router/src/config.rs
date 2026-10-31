//! The configuration file: the three things that belong to the machine and
//! not to the table of tokens, rows and bundles (which the database holds, so
//! the admin CLI changes them while the server runs).
//!
//! ```toml
//! listen     = "127.0.0.1:8700"
//! data_dir   = "/var/lib/ai-router"
//! public_url = "https://ai.example.com"   # optional
//! ```
//!
//! A key the file does not know is an error: a misspelt `listen` would
//! otherwise be a server on the wrong address.

use crate::error::{Error, Result};
use serde::Deserialize;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// Where the file is looked for when the CLI is not told.
pub const DEFAULT_PATH: &str = "/etc/rag-system/ai-router.toml";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The address the server listens on. Written out and never defaulted:
    /// the server is meant to be reached from other machines, and which
    /// interfaces take it is the operator's decision.
    pub listen: SocketAddr,
    /// Where `router.db` and what the router keeps live; an absolute path.
    pub data_dir: PathBuf,
    /// The URL callers reach the router by, when it is not `listen` (behind
    /// a proxy with TLS). Answered in `GET /v1/capabilities`.
    #[serde(default)]
    pub public_url: Option<String>,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|error| Error::Invalid(format!("the configuration file {} cannot be read: {error}", path.display())))?;
        Self::parse(&text).map_err(|error| Error::Invalid(format!("the configuration file {}: {error}", path.display())))
    }

    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        let mut config: Config = toml::from_str(text).map_err(|error| error.message().to_string())?;
        if !config.data_dir.is_absolute() {
            return Err("data_dir must be an absolute path".to_string());
        }
        if let Some(public_url) = config.public_url.take().map(|url| url.trim().trim_end_matches('/').to_string()).filter(|url| !url.is_empty()) {
            let parsed = url::Url::parse(&public_url).map_err(|error| format!("public_url: {error}"))?;
            if !matches!(parsed.scheme(), "http" | "https") || parsed.host().is_none() {
                return Err("public_url must be an http or https URL".to_string());
            }
            config.public_url = Some(public_url);
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_read_and_a_public_url_is_tidied() {
        let config = Config::parse("listen = \"127.0.0.1:8700\"\ndata_dir = \"/var/lib/ai-router\"\npublic_url = \"https://ai.example.com/\"\n").unwrap();
        assert_eq!(config.listen.port(), 8700);
        assert_eq!(config.data_dir, Path::new("/var/lib/ai-router"));
        assert_eq!(config.public_url.as_deref(), Some("https://ai.example.com"));
        let bare = Config::parse("listen = \"[::1]:8700\"\ndata_dir = \"/d\"").unwrap();
        assert_eq!(bare.public_url, None);
    }

    #[test]
    fn a_file_that_is_not_what_it_should_be_is_refused() {
        for bad in [
            "data_dir = \"/d\"",
            "listen = \"127.0.0.1:8700\"",
            "listen = \"127.0.0.1\"\ndata_dir = \"/d\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"relative/dir\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\npublic_url = \"ftp://x\"",
            "listen = \"127.0.0.1:8700\"\ndata_dir = \"/d\"\nlisten_on = \"x\"",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad:?} was taken");
        }
    }
}
