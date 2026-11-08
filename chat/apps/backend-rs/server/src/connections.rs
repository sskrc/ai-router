//! The connections a turn's model is called through (chat-product-split-2026-11-07.md
//! sections 2 and 3, C2), as the server holds them: the table of the file
//! (`[[connections]]`), with the keys of the external APIs read from their files.
//!
//! A connection of the kind `ai_router` is AI-Router: its rows and bundles are
//! what the AI-Router token bound to the chat token may use, asked of AI-Router
//! when a turn starts (`turns::upstream`). One of an external API is called by
//! the server itself through `llm-wire`'s client: its models are the file's. A
//! token uses only the connections its policy names.

use crate::config::{ConnectionConfig, ConnectionKind, ModelConfig};
use crate::error::{Error, Result};
use ai_harness::ModelRow;
use llm_wire::llm::{LlmProvider, LlmRow};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// The longest key a file may hold.
const MAX_KEY_BYTES: usize = 4096;
/// The largest key file read: past this it is no key file.
const MAX_KEY_FILE_BYTES: u64 = 64 * 1024;

/// An external API's key, read from its file. Its `Debug` says nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(..)")
    }
}

/// What a connection reaches.
#[derive(Debug, Clone)]
pub enum Reach {
    /// AI-Router (`[router]`), with the AI-Router token bound to the chat token.
    Router,
    /// An external API, called by the server itself.
    Direct { provider: LlmProvider, url: String, api_key: Option<ApiKey>, models: Vec<ModelConfig> },
}

/// One connection of the file.
#[derive(Debug, Clone)]
pub struct Connection {
    pub name: String,
    /// Whether what a read returns waits for the user's click (SR-25).
    pub confirm_reads: bool,
    pub reach: Reach,
}

impl Connection {
    /// The models of an external API's connection, as a turn's rows. None for
    /// AI-Router, whose rows are asked of it.
    pub fn direct_rows(&self) -> Vec<ModelRow> {
        let Reach::Direct { provider, url, api_key, models } = &self.reach else {
            return Vec::new();
        };
        models
            .iter()
            .map(|model| {
                let wire = LlmRow {
                    // The row's key (`ModelRow::direct` writes it): what the
                    // catalog remembers of a model is by it.
                    id: String::new(),
                    provider: *provider,
                    url: url.clone(),
                    api_key: api_key.as_ref().map(|key| key.expose().to_string()),
                    model: model.model.clone(),
                    temperature: None,
                    context_length: model.context_length,
                    images: model.images,
                    thinking: model.thinking,
                    thinking_level: model.thinking_level,
                    thinking_levels: ai_contract::thinking::offered_levels(model.thinking_levels.clone()),
                    thinking_wire: None,
                };
                // What it is sent leaves the operator's network (`direct` says so). Shown
                // by the operator's label, else the name a turn gives it: never the API's
                // name of the model (`/v1/capabilities`, a card, a task's line).
                let mut row = ModelRow::direct(&self.name, &model.id, wire, self.confirm_reads);
                row.label = model.label.clone().unwrap_or_else(|| model.id.clone());
                row
            })
            .collect()
    }
}

/// The connections of the file, the keys read.
#[derive(Debug, Clone, Default)]
pub struct Connections(Vec<Connection>);

impl Connections {
    /// The file's connections (`Config::parse` checked them), each external API's
    /// key read from its file (`read_key`).
    pub fn load(configs: &[ConnectionConfig]) -> Result<Self> {
        let mut loaded = Vec::new();
        for config in configs {
            let reach = match config.kind {
                ConnectionKind::AiRouter => Reach::Router,
                ConnectionKind::Openai | ConnectionKind::Anthropic => Reach::Direct {
                    provider: if config.kind == ConnectionKind::Openai { LlmProvider::OpenAi } else { LlmProvider::Anthropic },
                    url: config.url.clone().unwrap_or_default(),
                    api_key: config.api_key_file.as_deref().map(|file| read_key(&config.name, file)).transpose()?,
                    models: config.models.clone(),
                },
            };
            loaded.push(Connection { name: config.name.clone(), confirm_reads: config.confirms_reads(), reach });
        }
        Ok(Self(loaded))
    }

    pub fn get(&self, name: &str) -> Option<&Connection> {
        self.0.iter().find(|connection| connection.name == name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|connection| connection.name.as_str())
    }
}

/// The key in `file`, trimmed: printable ASCII, one line. The key is the
/// operator's and the server's user alone needs it, so the file is refused when
/// it is not a regular file (a directory, a FIFO, a device), when anyone but its
/// owner may read or write it (`mode & 0o077`), when its owner is neither the
/// server's user nor root, and when it is larger than a key file
/// (`MAX_KEY_FILE_BYTES`, looked at before reading). A symbolic link is followed:
/// what is checked is the file it opens to (the operator's credentials are often
/// links into a place of their own), and the checks and the read are of the one
/// opened file, so it cannot be changed between them. It is opened without
/// waiting, so a FIFO does not hold the start.
fn read_key(connection: &str, file: &Path) -> Result<ApiKey> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let shown = file.display();
    let refused = |why: String| Error::Invalid(format!("connections.{connection}: the key file {shown} {why}"));
    let mut opened = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(file).map_err(|error| refused(format!("cannot be read: {error}")))?;
    let metadata = opened.metadata().map_err(|error| refused(format!("cannot be read: {error}")))?;
    if !metadata.is_file() {
        return Err(refused("is not a regular file".to_string()));
    }
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(refused("may be read or written by others than its owner; make it the owner's alone (chmod 600)".to_string()));
    }
    // SAFETY: geteuid only reads the process's own user.
    let me = unsafe { libc::geteuid() };
    if metadata.uid() != me && metadata.uid() != 0 {
        return Err(refused("belongs to neither the server's user nor root".to_string()));
    }
    if metadata.len() > MAX_KEY_FILE_BYTES {
        return Err(refused(format!("is larger than {MAX_KEY_FILE_BYTES} bytes, which no key is")));
    }
    let mut text = String::new();
    opened.by_ref().take(MAX_KEY_FILE_BYTES + 1).read_to_string(&mut text).map_err(|error| refused(format!("cannot be read: {error}")))?;
    let key = text.trim();
    if key.is_empty() || key.len() > MAX_KEY_BYTES || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(refused(format!("does not hold one key (1 to {MAX_KEY_BYTES} printable ASCII characters)")));
    }
    Ok(ApiKey(key.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn config_with(dir: &Path, key_mode: u32) -> Config {
        let key = dir.join("cloud.key");
        std::fs::write(&key, "sk-test-key\n").unwrap();
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(key_mode)).unwrap();
        Config::parse(&format!(
            "[server]\nlisten = \"127.0.0.1:0\"\n[router]\nurl = \"http://127.0.0.1:8700\"\n\
             [[connections]]\nname = \"router\"\nkind = \"ai_router\"\n\
             [[connections]]\nname = \"cloud\"\nkind = \"openai\"\nurl = \"https://api.example.com/v1\"\napi_key_file = \"{}\"\n\
             [[connections.models]]\nid = \"gpt\"\nmodel = \"gpt-x\"\nimages = true\nthinking_levels = [\"high\", \"low\"]\n",
            key.display()
        ))
        .unwrap()
    }

    /// An external API's models are rows of their own connection, on a hosted
    /// API, with the key read from its file, kept out of every `Debug`; AI-Router's
    /// connection has no rows of the file's.
    #[test]
    fn an_external_apis_models_are_its_rows() {
        let dir = crate::db::test_dir();
        let connections = Connections::load(&config_with(&dir, 0o600).connections).unwrap();
        assert_eq!(connections.names().collect::<Vec<_>>(), ["router", "cloud"]);
        assert!(connections.get("router").unwrap().direct_rows().is_empty());
        let cloud = connections.get("cloud").unwrap();
        let rows = cloud.direct_rows();
        let row = &rows[0];
        assert_eq!((row.id.as_str(), row.name.as_str(), row.connection.as_str(), row.wire.model.as_str(), row.wire.id.as_str()), ("cloud/gpt", "gpt", "cloud", "gpt-x", "cloud/gpt"));
        assert_eq!(row.label, "gpt", "no label: its name, never the API's name of the model");
        assert_eq!((row.wire.provider, row.wire.api_key.as_deref(), row.external, row.confirm_reads, row.on_router()), (LlmProvider::OpenAi, Some("sk-test-key"), true, false, false));
        assert_eq!(row.wire.thinking_levels, [ai_contract::thinking::ThinkingLevel::Low, ai_contract::thinking::ThinkingLevel::High]);
        assert!(!format!("{connections:?}").contains("sk-test-key") && !format!("{row:?}").contains("sk-test-key"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A key file others than its owner may read or write is refused (the group
    /// too), and so is one that is no regular file, one too large, and one that
    /// holds no key; a link to a file that passes is followed.
    #[test]
    fn a_key_file_is_its_owners_alone() {
        let dir = crate::db::test_dir();
        for mode in [0o644, 0o640, 0o620, 0o604] {
            let error = Connections::load(&config_with(&dir, mode).connections).unwrap_err().to_string();
            assert!(error.contains("others than its owner"), "{mode:o}: {error}");
        }
        let config = config_with(&dir, 0o600);
        let key = dir.join("cloud.key");
        assert!(Connections::load(&config.connections).is_ok());
        // A link to the key file is followed; a link to a directory is not a key file.
        let linked = Config::parse(&format!(
            "[server]\nlisten = \"127.0.0.1:0\"\n[[connections]]\nname = \"cloud\"\nkind = \"openai\"\nurl = \"https://x/v1\"\napi_key_file = \"{}\"\n[[connections.models]]\nid = \"m\"\nmodel = \"m\"\n",
            dir.join("link.key").display()
        ))
        .unwrap();
        std::os::unix::fs::symlink(&key, dir.join("link.key")).unwrap();
        assert_eq!(Connections::load(&linked.connections).unwrap().get("cloud").unwrap().direct_rows()[0].wire.api_key.as_deref(), Some("sk-test-key"));
        std::fs::remove_file(dir.join("link.key")).unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("link.key")).unwrap();
        assert!(Connections::load(&linked.connections).unwrap_err().to_string().contains("not a regular file"));
        std::fs::remove_file(dir.join("link.key")).unwrap();
        // A FIFO does not hold the start.
        let fifo = std::ffi::CString::new(dir.join("link.key").to_string_lossy().as_bytes()).unwrap();
        // SAFETY: mkfifo makes a FIFO at a path of the test's own directory.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(Connections::load(&linked.connections).unwrap_err().to_string().contains("not a regular file"));
        std::fs::remove_file(dir.join("link.key")).unwrap();
        // Too large, read no further; no key in it.
        std::fs::write(&key, "k".repeat(MAX_KEY_FILE_BYTES as usize + 1)).unwrap();
        assert!(Connections::load(&config.connections).unwrap_err().to_string().contains("larger than"));
        std::fs::write(&key, "two words").unwrap();
        assert!(Connections::load(&config.connections).unwrap_err().to_string().contains("does not hold one key"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
