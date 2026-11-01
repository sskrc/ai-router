//! What the harness may not become: the plan puts it in a repository with
//! AI-Router (ai-router-2026-11-01.md section 10), so it builds on `rag-core`
//! and never on the backend, it names none of the backend's types, and it reads
//! no environment variable but through `rag_core::env`.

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

/// The lines of a file that are not its tests or comments.
fn code_lines(text: &str) -> impl Iterator<Item = &str> {
    let production = text.split("#[cfg(test)]").next().unwrap_or(text);
    production.lines().filter(|line| !line.trim_start().starts_with("//"))
}

#[test]
fn the_harness_does_not_depend_on_the_backend() {
    let manifest = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let dependencies = manifest.split("[dependencies]").nth(1).unwrap_or_default().split("\n[").next().unwrap_or_default();
    assert!(
        !dependencies.lines().any(|line| line.trim_start().starts_with("fs ") || line.trim_start().starts_with("fs=")),
        "the harness depends on fs"
    );
}

/// The backend's types and handles: a loop that names one has taken the
/// tree, a store or the pools back into the harness. What it needs of them it
/// is given through `ports`, `host_tools` or a trait of its own.
#[test]
fn the_harness_names_none_of_the_backends_types() {
    let backend = regex::Regex::new(
        r"\bAppContext\b|\bTreeStore\b|\bFileOps\b|\bAiChatStore\b|\bai_chat_store\b|\buse fs::|\bfs::common\b|\bcrate::(common|stores|storage|fsops|vfs|api|services|search|workers|benchmarks|ai_chat)\b",
    )
    .unwrap();
    let mut found = Vec::new();
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        for line in code_lines(&text) {
            let code = line.split("//").next().unwrap_or_default();
            if let Some(hit) = backend.find(code) {
                found.push(format!("{}: names `{}`: {}", path.display(), hit.as_str(), line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "the harness names the backend:\n{}", found.join("\n"));
}

#[test]
fn the_harness_reads_no_environment_variable_itself() {
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        for line in code_lines(&text) {
            assert!(!line.contains("env::var") && !line.contains("env::vars"), "{} reads the environment: {line}", path.display());
        }
    }
}
