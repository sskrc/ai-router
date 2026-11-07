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
