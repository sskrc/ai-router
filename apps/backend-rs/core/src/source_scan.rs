//! Test-only helpers for the tests that read the crate's own source to hold a
//! rule (no `std::env::var` at run time, no whole-row `save_inode` on an
//! existing inode).

use std::path::{Path, PathBuf};

/// The backend's directory (apps/backend-rs), which holds both crates: the
/// backend's sources in `src/`, rag-core's in `core/src/`
/// (architecture-review-workspace-2026-10-19.md).
pub const BACKEND_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

/// The attribute of what rag-core keeps for the tests of both crates: a scan
/// of production code skips it as it skips `#[cfg(test)]`.
pub const TEST_SUPPORT: &str = "#[cfg(any(test, feature = \"test-support\"))]";

/// Every `.rs` file of both crates, with its path relative to the backend's
/// directory (`src/api/files.rs`, `core/src/env.rs`).
pub fn rust_sources() -> Vec<(String, PathBuf)> {
    let root = Path::new(BACKEND_DIR);
    let mut files = Vec::new();
    let mut stack = vec![root.join("src"), root.join("core/src")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                files.push((rel, path));
            }
        }
    }
    files
}

/// The lines of `text` (numbered from 0) outside `#[cfg(test)]` items (and
/// [`TEST_SUPPORT`] ones). The
/// item after the attribute is skipped to its closing brace, so production
/// code after a test module is still looked at; everything after the first
/// test module used to be skipped.
pub fn production_lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut skipping = false;
    let mut depth = 0i64;
    let mut parens = 0i64;
    let mut opened = false;
    for (n, line) in text.lines().enumerate() {
        if !skipping && (line.trim_start().starts_with("#[cfg(test)]") || line.trim_start().starts_with(TEST_SUPPORT)) {
            skipping = true;
            depth = 0;
            parens = 0;
            opened = false;
            continue;
        }
        if skipping {
            depth += line.matches('{').count() as i64 - line.matches('}').count() as i64;
            parens += line.matches('(').count() as i64 - line.matches(')').count() as i64;
            opened |= line.contains('{');
            // An item without a body (`use`, a unit struct) ends at `;`, and
            // a struct field or a field in a literal at `,`, outside any
            // parentheses (a signature's parameters end in `,` too).
            let ended = line.trim_end().ends_with(';') || line.trim_end().ends_with(',');
            if (opened && depth <= 0) || (!opened && parens <= 0 && ended) {
                skipping = false;
            }
            continue;
        }
        out.push((n, line));
    }
    out
}

#[test]
fn production_lines_skip_only_the_test_items() {
    let text = "a\n#[cfg(test)]\nmod tests {\n    fn x() { y() }\n}\nb\n#[cfg(test)]\nuse z;\nc";
    let kept: Vec<&str> = production_lines(text).into_iter().map(|(_, line)| line).collect();
    assert_eq!(kept, vec!["a", "b", "c"]);
}

#[test]
fn production_lines_skip_a_test_only_field() {
    let text = "struct S {\n    a: u8,\n    #[cfg(test)]\n    hook: Option<Arc<dyn Fn() + Send>>,\n    b: u8,\n}\nimpl S {\n    fn f() {}\n}\n#[cfg(test)]\nfn g(\n    x: u8,\n) {\n    y()\n}\nz";
    let kept: Vec<&str> = production_lines(text).into_iter().map(|(_, line)| line).collect();
    assert!(kept.contains(&"    b: u8,"));
    assert!(kept.contains(&"    fn f() {}"));
    assert!(!kept.iter().any(|line| line.contains("hook") || line.contains("y()") || line.contains("x: u8")));
    assert_eq!(kept.last(), Some(&"z"));
}
