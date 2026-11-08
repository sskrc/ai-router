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

/// Only yt-dlp keeps the network: no other code of the crate starts a converter
/// with it, and that one goes through the proxy of public addresses (the
/// backend's own rule, `ai-router-core`'s `only_yt_dlp_keeps_the_network`, for the
/// files that crate does not scan).
#[test]
fn only_yt_dlp_keeps_the_network() {
    for (path, text) in sources() {
        let uses = code_lines(&text).any(|line| line.contains("Converter::with_network("));
        let is_ytdlp = path.ends_with("turns/ytdlp.rs");
        assert!(!uses || is_ytdlp, "{} starts a converter with the network", path.display());
        if is_ytdlp {
            assert!(uses && text.contains("EgressPolicy::public_web()"), "yt-dlp runs through the proxy of public addresses");
        }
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
    // What is read of the repository, and what is left out of it: the chat's
    // harness, its images and its screens are in `chat/`, which is none of the
    // ROOTS (its own words are the chat's: C0 of chat-product-split-2026-11-07.md),
    // the turns move there too (A1), and what is generated is not written.
    const ROOTS: &[&str] = &["apps/backend-rs", "apps/ai-worker", "setup", "deploy", "scripts", "ai-router-setup.sh", "ai-router-deploy.toml.example"];
    const LEFT_OUT: &[&str] = &[
        // The turns move to the chat with A1; until then they carry its names.
        "apps/backend-rs/router/src/turns",
        // The frozen copy of the harness and the host contract the turns build on
        // (router/turns-frozen/README.md): it goes with the turns in A1, and
        // the chat's names and RAG-System's words can still be in it.
        "apps/backend-rs/router/turns-frozen",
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
        // The chat's MCP user and its home (G5 of chat-product-split-2026-11-07.md
        // renames them with the chat's installer).
        ("apps/backend-rs/core/src/setup_constants.rs", "RAG_MCP_USER", "G5"),
        ("apps/backend-rs/core/src/setup_constants.rs", "RAG_MCP_HOME", "G5"),
        ("apps/backend-rs/core/src/setup_script.rs", "RAG_MCP_USER", "G5"),
        ("apps/backend-rs/core/src/setup_script.rs", "RAG_MCP_HOME", "G5"),
        ("setup/constants.json", "RAG_MCP_USER", "G5"),
        ("setup/constants.json", "RAG_MCP_HOME", "G5"),
        ("setup/container/85-users-and-storage.sh", "RAG_MCP_USER", "G5"),
        ("setup/container/85-users-and-storage.sh", "RAG_MCP_HOME", "G5"),
        ("setup/container/92-ai-router.sh", "RAG_MCP_HOME", "G5"),
        // The MCP servers' user, and the code sandbox's image, which are the
        // chat's (A1 moves the turns, and these with them).
        ("apps/backend-rs/core/src/converter.rs", "rag-mcp", "A1"),
        ("apps/backend-rs/router/src/config.rs", "rag-code-sandbox", "A1"),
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
    // The chat's tree is left out by not being a range; it has to be there, or a
    // path that was left out by name has moved (the harness and the images were
    // read under `apps/` and `deploy/` before C0).
    for moved in ["chat/apps/backend-rs/harness", "chat/deploy/code-sandbox", "chat/deploy/yt-dlp"] {
        assert!(root.join(moved).exists(), "{moved} is not there: the chat's tree is left out of this test by being outside its ranges");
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
