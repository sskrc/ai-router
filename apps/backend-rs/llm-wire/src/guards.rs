//! What the wire may not become: it is the crate a chat server takes from
//! AI-Router's Release to call a model (chat-product-split-2026-11-07.md
//! section 6, step L1), so it builds on `ai-contract` alone of this
//! workspace. Not on ai-router-core, whose queue (a row's slots, a bundle's
//! choice, a GPU group's models) is AI-Router's own; not on the router or the
//! harness; and not on `ai-host-contract`, which goes with the chat to its own
//! repository and reads this crate's words from `ai-contract`. What it needs of
//! its caller comes in as values: it makes no HTTP client and reads no
//! environment.

use std::path::{Path, PathBuf};

fn sources() -> Vec<(PathBuf, String)> {
    std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("guards.rs"))
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            (path, text)
        })
        .collect()
}

/// The lines of a file before its tests, without its comments.
fn code_lines(text: &str) -> impl Iterator<Item = &str> {
    let production = text.split("#[cfg(test)]").next().unwrap_or(text);
    production.lines().filter(|line| !line.trim_start().starts_with("//"))
}

/// The crates of this workspace the wire may build on, its tests too: the
/// tarball of the Release holds this crate beside `ai-contract`, and builds and
/// tests it there alone (`scripts/check-pack-crates.sh`). The manifest is read
/// as TOML, so every table of dependencies is seen: the plain, the tests' and
/// the build's, those of a target (`[target.'cfg(..)'.dependencies]`), a
/// dependency written as a table of its own (`[dependencies.x]`) and one
/// renamed (`x = { package = ".." }`).
#[test]
fn the_wire_builds_on_the_contract_alone() {
    const KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
    const NOT_THESE: [&str; 6] = ["fs", "ai-router", "ai-router-core", "ai-harness", "ai-host-contract", "ai-router-client"];
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let manifest: toml::Table = text.parse().unwrap();
    let mut tables: Vec<(String, &toml::Table)> = KINDS.iter().filter_map(|kind| Some((kind.to_string(), manifest.get(*kind)?.as_table()?))).collect();
    for (target, of_target) in manifest.get("target").and_then(toml::Value::as_table).into_iter().flatten() {
        tables.extend(KINDS.iter().filter_map(|kind| Some((format!("target.{target}.{kind}"), of_target.get(*kind)?.as_table()?))));
    }
    assert!(tables.iter().any(|(kind, _)| kind == "dependencies"), "the manifest was not read");
    let mut paths = Vec::new();
    for (kind, table) in &tables {
        for (name, spec) in table.iter() {
            let package = spec.get("package").and_then(toml::Value::as_str).unwrap_or(name);
            assert!(!NOT_THESE.contains(&package), "the wire depends on {package} ({kind})");
            if let Some(path) = spec.get("path").and_then(toml::Value::as_str) {
                paths.push(path.to_string());
            }
        }
    }
    assert_eq!(paths, ["../contract"], "the wire's path dependencies");
}

/// The wire is any caller's, of any server of the three families: what a
/// server adds to an API (AI-Router's headers, the events it adds to a stream)
/// is that server's to name, in its own client (`ai-router-client`'s
/// `extensions`). The wire sends the headers a caller gives and hands the
/// events it does not read to the caller, as they came
/// (chat-product-split-l2a-2026-11-08.md).
#[test]
fn the_wire_names_no_extension_of_a_server() {
    for (path, text) in sources() {
        for line in code_lines(&text) {
            let line = line.to_ascii_lowercase();
            for spelling in ["x-ai-", "ai_router_wait"] {
                assert!(!line.contains(spelling), "{} names {spelling}: the caller gives it (ai-router-client's extensions)", path.display());
            }
        }
    }
}

/// The caller gives the HTTP clients (its own, which follow no redirect) and
/// whatever its settings say (the window an Ollama is asked for): a library
/// that read its own environment or made its own client would decide those
/// again, differently for each process that takes it.
#[test]
fn the_wire_makes_no_http_client_and_reads_no_environment() {
    let files = sources();
    assert!(files.len() >= 8, "the wire's files are read: {}", files.len());
    for (path, text) in files {
        for line in code_lines(&text) {
            for forbidden in ["env::var", "env!(", "Client::builder(", "reqwest::Client::new(", "ClientBuilder", "reqwest::get("] {
                assert!(!line.contains(forbidden), "{} has {forbidden}: {line}", path.display());
            }
        }
    }
}
