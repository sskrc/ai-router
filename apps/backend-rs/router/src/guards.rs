//! What the crate may not become: the plan puts it in a repository of its own
//! (ai-router-2026-11-01.md section 10), so it builds on `ai-router-core` and never
//! on the backend, and it reads its settings from the file and the database,
//! not from the environment.

use std::path::{Path, PathBuf};

fn sources() -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, found: &mut Vec<(PathBuf, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                found.push((path, text));
            }
        }
    }
    let mut found = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    found
}

/// The lines of a file that are not its tests, comments or this file's own
/// patterns.
fn code_lines(text: &str) -> impl Iterator<Item = &str> {
    let production = text.split("#[cfg(test)]").next().unwrap_or(text);
    production.lines().filter(|line| !line.trim_start().starts_with("//"))
}

#[test]
fn the_router_does_not_depend_on_the_backend() {
    let manifest = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let dependencies = manifest.split("[dependencies]").nth(1).unwrap_or_default().split("\n[").next().unwrap_or_default();
    assert!(!dependencies.lines().any(|line| line.trim_start().starts_with("fs ") || line.trim_start().starts_with("fs=")), "the router depends on fs");
    for (path, text) in sources() {
        for line in code_lines(&text) {
            assert!(!line.contains("use fs::") && !line.contains(" fs::common"), "{} uses the backend: {line}", path.display());
        }
    }
}

#[test]
fn the_router_reads_no_environment_variable() {
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        for line in code_lines(&text) {
            assert!(!line.contains("env::var") && !line.contains("env::vars"), "{} reads the environment: {line}", path.display());
        }
    }
}

/// The router reads no picture itself: what decodes or encodes a stranger's
/// bytes is `ai_router_image`, a child started as a converter
/// (ai-router-upscale-job-2026-11-01.md). Only that program's source
/// (`src/bin/`) may use the `image` crate.
#[test]
fn the_router_does_not_decode_pictures_itself() {
    let manifest = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    assert!(manifest.contains("image = {"), "the picture child is built on the `image` crate");
    for (path, text) in sources() {
        if path.components().any(|part| part.as_os_str() == "bin") || path.ends_with("guards.rs") {
            continue;
        }
        for line in code_lines(&text) {
            // `image::` as a path of its own, not the end of a longer name.
            let uses = line.match_indices("image::").any(|(at, _)| !line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_'));
            assert!(!uses && !line.contains("use image"), "{} reads a picture itself: {line}", path.display());
        }
    }
}

/// The chat is not in this repository: its host (the turn API, the harness it runs,
/// the host contract) went to the chat server's repository, `sskrc/ai-chat`
/// (chat-product-split-2026-11-07.md A1). What stood for it here is gone, and none
/// of it comes back by a path dependency: the router builds on `ai-router-core`,
/// `ai-router-client`, `llm-wire` and what they build on.
#[test]
fn the_chat_is_not_in_ai_router() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    for gone in [
        "chat",
        "apps/backend-rs/router/turns-frozen",
        "apps/backend-rs/router/src/turns",
        "apps/backend-rs/router/src/session_tokens.rs",
        "apps/backend-rs/router/src/session_tokens",
        "apps/backend-rs/router/client/src/turns.rs",
        "apps/backend-rs/router/client/src/session_tokens.rs",
        "apps/backend-rs/contract/src/tool_policy.rs",
        "apps/backend-rs/core/src/tool_policy.rs",
        "apps/ai-types/src/turn.generated.ts",
        "apps/ai-types/src/chatTools.generated.ts",
        "apps/ai-types/src/hostTools.generated.ts",
    ] {
        assert!(!root.join(gone).exists(), "{gone} is back: the chat's host is the chat server's (sskrc/ai-chat), not AI-Router's");
    }
    // The workspace's own lock names no crate of the chat, and the router has no
    // dependency on one.
    let lock = std::fs::read_to_string(root.join("apps/backend-rs/Cargo.lock")).unwrap();
    for package in ["ai-harness", "ai-host-contract", "ai-chat-base", "ai-chat-server"] {
        assert!(!lock.contains(&format!("name = \"{package}\"")), "Cargo.lock has {package}: AI-Router builds on no crate of the chat");
    }
    let manifest = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    for word in ["ai-harness", "ai-host-contract", "turns-frozen"] {
        assert!(!manifest.contains(word), "the router's Cargo.toml names {word}");
    }
}

/// The router hides its data directory (and `hide_paths`) from the converters, and prepares the cgroup they run in,
/// before it serves: the two calls are in `server.rs`, `serve` makes them before it opens the listener, and nothing else
/// stands for them (`router.db` holds the rows' keys and the tokens' hashes, ai-router-security-review-2026-11-01.md RS-4).
#[test]
fn the_server_hides_its_data_from_the_converters_before_it_serves() {
    let server = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/server.rs")).unwrap();
    let production = server.split("#[cfg(test)]").next().unwrap();
    let at = |needle: &str| production.find(needle).unwrap_or_else(|| panic!("server.rs has no `{needle}`"));
    assert!(at("prepare_converters(&config);") < at("TcpListener::bind"), "the converters are prepared before the listener opens");
    assert!(at("hide_data_dir_from_converters(&config.data_dir, &config.hide_paths)") > at("fn prepare_converters"), "the hiding is in prepare_converters, from the configuration's own data_dir and hide_paths");
    assert!(at("ai_router_core::converter::prepare_cgroup()") > at("fn prepare_converters"));
}

/// No converter the router starts keeps the network: yt-dlp, the one that did, was
/// the chat's (its tools went with the chat server, chat-product-split-2026-11-07.md
/// A1), so nothing in the crate starts a converter with it (`ai-router-core`'s own
/// rule for the files that crate scans is `only_yt_dlp_keeps_the_network`).
#[test]
fn no_converter_of_the_router_keeps_the_network() {
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        assert!(!code_lines(&text).any(|line| line.contains("Converter::with_network(")), "{} starts a converter with the network", path.display());
    }
}

/// The spellings of the compatible API's extensions (`X-AI-Priority`,
/// `X-AI-Window`, `X-AI-Row`, `X-AI-Class`, `ai_router_wait`, ...) are written
/// once, in `ai_router_client::extensions`, which a caller reads and the router
/// reads too (chat-product-split-l2c-2026-11-08.md). No code of the router
/// spells one out: a header or an event is named by that module's constant, so
/// the two sides cannot drift. Tests, comments and documents say them freely;
/// a test that asks in the spelling is what shows a drift
/// (`client_tests.rs`).
#[test]
fn the_router_spells_no_extension_of_its_own() {
    fn is_test_file(path: &Path) -> bool {
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        path.components().any(|part| part.as_os_str() == "tests") || stem == "tests" || stem == "testing" || stem == "guards" || stem.ends_with("_tests")
    }
    let (mut read, mut reading) = (0, std::collections::BTreeSet::new());
    for (path, text) in sources() {
        if is_test_file(&path) {
            continue;
        }
        read += 1;
        for line in code_lines(&text) {
            let lower = line.to_ascii_lowercase();
            assert!(!lower.contains("x-ai-") && !lower.contains("ai_router_wait"), "{} spells an extension of the API itself (read `ai_router_client::extensions`): {line}", path.display());
            if line.contains("extensions::") {
                reading.insert(path.file_name().unwrap().to_string_lossy().to_string());
            }
        }
    }
    // The test must have looked at the code that reads the headers, or it
    // passes on nothing: these are the files that do.
    assert!(read > 40, "this test read only {read} files of the router's code: the way it finds them is wrong");
    for file in ["completion.rs", "calls.rs", "embeddings.rs", "search.rs", "chat_request.rs", "anthropic_wire.rs", "openai_wire.rs"] {
        assert!(reading.contains(file), "{file} does not read `ai_router_client::extensions`, or this test did not read it");
    }
}

/// A multipart body is read only under the guard of `upload_guard` (a part's
/// head is not held up to the route's limit, every part is counted, and a
/// request that sends nothing is ended): no other code of the router makes a
/// `Multipart` or reads one's fields (chat-product-split-v1b-2026-11-08.md).
/// The tests' own workers read theirs as they like.
#[test]
fn a_multipart_body_is_read_under_the_guard() {
    let (mut guarded, mut read) = (false, 0);
    for (path, text) in sources() {
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        if stem == "tests" || stem == "testing" || stem == "guards" || stem.ends_with("_tests") {
            continue;
        }
        read += 1;
        let reads = code_lines(&text).any(|line| line.contains("Multipart") || line.contains("multipart::"));
        if path.ends_with("upload_guard.rs") {
            guarded = reads;
        } else {
            assert!(!reads, "{} reads a multipart body outside `upload_guard::Parts`", path.display());
        }
    }
    assert!(read > 40 && guarded, "this test did not read the router's code, or the guard itself");
}

/// The code, the configuration and the installer of AI-Router say nothing of
/// the app that calls it: not its name, not its prefixes (`rag-`, `RAG_`), not
/// the crate it was (`rag_core`). An app is one of the callers, named in the
/// documents (`docs/`, which this does not read) and by nobody else
/// (ai-router-rag-remnants-2026-11-07.md section 4).
///
/// Comments and strings are read too, and so is test code: what is looked for
/// is a place that knows the app, not one that runs it. A word is allowed only
/// where `ALLOWED` says so, with the reason and the day it goes; anything else
/// is said another way.
#[test]
fn ai_router_says_nothing_of_the_app_that_calls_it() {
    // What is read of the repository, and what is left out of it: what is generated
    // is not written.
    const ROOTS: &[&str] = &["apps/backend-rs", "apps/ai-worker", "setup", "deploy", "scripts", "ai-router-setup.sh", "ai-router-deploy.toml.example"];
    const LEFT_OUT: &[&str] = &[
        // Generated: the lists the lock tool writes, and the build's output.
        "apps/ai-worker/locks",
        "apps/ai-worker/uv.lock",
        "apps/backend-rs/target",
        "apps/backend-rs/Cargo.lock",
    ];
    const SKIPPED_NAMES: &[&str] = &["__pycache__", ".venv", "node_modules", ".pytest_cache"];
    // Where a word is allowed: (the file, the text on the line that is allowed).
    // Each is temporary: `until` says what takes it away. Nothing else is added
    // here to get a test through; the line is written another way.
    const ALLOWED: &[(&str, &str, &str)] = &[
        // The MCP user and its home, which were the chat's: the installer's user, the
        // constants and the unit's paths are taken out with A3 of
        // chat-product-split-2026-11-07.md.
        ("apps/backend-rs/core/src/setup_constants.rs", "RAG_MCP_USER", "A3"),
        ("apps/backend-rs/core/src/setup_constants.rs", "RAG_MCP_HOME", "A3"),
        ("apps/backend-rs/core/src/setup_script.rs", "RAG_MCP_USER", "A3"),
        ("apps/backend-rs/core/src/setup_script.rs", "RAG_MCP_HOME", "A3"),
        ("setup/constants.json", "RAG_MCP_USER", "A3"),
        ("setup/constants.json", "RAG_MCP_HOME", "A3"),
        ("setup/container/85-users-and-storage.sh", "RAG_MCP_USER", "A3"),
        ("setup/container/85-users-and-storage.sh", "RAG_MCP_HOME", "A3"),
        ("setup/container/92-ai-router.sh", "RAG_MCP_HOME", "A3"),
        // The MCP servers' user, which was the chat's (A1 took the turns, and the
        // setup's user and units that held it go with A3).
        ("apps/backend-rs/core/src/converter.rs", "rag-mcp", "A3"),
    ];

    fn walk(root: &Path, dir: &Path, found: &mut Vec<(String, String)>) {
        let relative = |path: &Path| path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        if LEFT_OUT.contains(&relative(dir).as_str()) {
            return;
        }
        if dir.is_file() {
            // A file that is not text (a picture, a model) has nothing to say.
            if let Ok(text) = std::fs::read_to_string(dir) {
                found.push((relative(dir), text));
            }
            return;
        }
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if SKIPPED_NAMES.contains(&path.file_name().unwrap().to_string_lossy().as_ref()) {
                continue;
            }
            walk(root, &path, found);
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    let words = ["RAG-System", "rag-system", "rag-", "RAG_", "rag_core"];
    let mut files = Vec::new();
    for entry in ROOTS {
        let path = root.join(entry);
        assert!(path.exists(), "{entry} is not in the repository: change the ranges of this test");
        walk(&root, &path, &mut files);
    }
    assert!(files.len() > 100, "this test read only {} files: the ranges are wrong", files.len());
    // The wire of the LLM APIs is read with the rest: it goes to other apps in
    // AI-Router's Release, and names none of them (step L1 of
    // chat-product-split-2026-11-07.md). It is not one to leave out.
    assert!(files.iter().any(|(file, _)| file.starts_with("apps/backend-rs/llm-wire/src/")), "the LLM wire's sources are not read: change the ranges of this test");
    let mut found = Vec::new();
    for (file, text) in &files {
        // This test's own words are the patterns above.
        if file == "apps/backend-rs/router/src/guards.rs" {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            let mut rest = line.to_string();
            for (allowed_file, allowed, _until) in ALLOWED {
                if allowed_file == file {
                    rest = rest.replace(allowed, "");
                }
            }
            if let Some(hit) = words.iter().find(|word| rest.contains(**word)) {
                found.push(format!("{file}:{}: `{hit}`", n + 1));
            }
        }
    }
    assert!(found.is_empty(), "AI-Router names the app that calls it (say \"the app\", or the caller; an allowance goes in ALLOWED with its reason):\n{}", found.join("\n"));
}
