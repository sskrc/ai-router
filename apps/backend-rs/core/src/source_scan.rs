//! Test-only helpers for the tests that read the crate's own source to hold a
//! rule (no `std::env::var` at run time, no whole-row `save_inode` on an
//! existing inode).

use std::path::{Path, PathBuf};

/// The backend's directory (apps/backend-rs), which holds the crates: the
/// backend's sources in `src/`, ai-router-core's in `core/src/`, the contract's in
/// `contract/src/`, the LLM wire's in `llm-wire/src/`
/// (architecture-review-workspace-2026-10-19.md).
pub const BACKEND_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

/// Where a generated TypeScript file is written (ai-types-package-2026-11-01.md).
/// The AI's agreements (what the chat, the tools, the arbiter, the AI settings
/// and the AI-Router's answers say) go to the workspace package
/// `apps/ai-types`, which the chat, the admin screen and the web app all
/// read; what only the web app reads stays in its own `src/types/`.
#[derive(Clone, Copy, Debug)]
pub enum GeneratedHome {
    /// `apps/frontend-web/src/types/`: the calling app's own answers and settings.
    Web,
    /// `apps/ai-types/src/` (`@sskrc/ai-router-types`).
    AiTypes,
}

impl GeneratedHome {
    fn dir(self) -> PathBuf {
        let relative = match self {
            GeneratedHome::Web => "../frontend-web/src/types",
            GeneratedHome::AiTypes => "../ai-types/src",
        };
        Path::new(BACKEND_DIR).join(relative)
    }
}

/// A generated TypeScript file is what its test makes: with
/// `AI_ROUTER_WRITE_GENERATED` set the test writes it, and either way it fails when
/// the file on disk is not `text`. One place for the path, so a file is never
/// written to a home that does not read it; the writing is the contract's
/// (`ai_contract::testing`), which the crates that own the agreements call too.
#[cfg(any(test, feature = "test-support"))]
pub fn settle_generated(home: GeneratedHome, file: &str, text: &str) {
    ai_contract::testing::settle_generated(&home.dir(), file, text);
}

/// The attribute of what ai-router-core keeps for the tests of both crates: a scan
/// of production code skips it as it skips `#[cfg(test)]`.
pub const TEST_SUPPORT: &str = "#[cfg(any(test, feature = \"test-support\"))]";

/// Whether `path` is a module its parent declares under `#[cfg(test)]`
/// (`#[cfg(test)] mod fake_turns;`), or inside one: code that only the tests
/// build, which a scan of the production code does not read.
fn only_for_tests(root: &Path, path: &Path) -> bool {
    let mut file = path.to_path_buf();
    loop {
        let Some(name) = file.file_stem().and_then(|stem| stem.to_str()).map(str::to_string) else { return false };
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        // `a/mod.rs` is the module `a`, declared in the parent of `a`.
        let (module, holder) = if name == "mod" {
            let Some(module) = dir.file_name().and_then(|name| name.to_str()).map(str::to_string) else { return false };
            (module, dir.parent().map(Path::to_path_buf).unwrap_or_default())
        } else {
            (name, dir)
        };
        if !holder.starts_with(root) || holder == root.join("..") {
            return false;
        }
        // The file that declares it: `holder/mod.rs`, `holder.rs`, or the crate's root.
        let declaring = [holder.join("mod.rs"), holder.with_extension("rs"), holder.join("lib.rs"), holder.join("main.rs")];
        let Some(text) = declaring.iter().find_map(|candidate| std::fs::read_to_string(candidate).ok()) else { return false };
        let lines: Vec<&str> = text.lines().collect();
        let declared_for_tests = lines.iter().enumerate().any(|(at, line)| {
            let line = line.trim();
            let is_mod = line.strip_prefix("pub(crate) mod ").or_else(|| line.strip_prefix("pub mod ")).or_else(|| line.strip_prefix("mod ")).is_some_and(|rest| rest.trim_end_matches(';').trim() == module && line.ends_with(';'));
            is_mod && at > 0 && lines[at - 1].trim() == "#[cfg(test)]"
        });
        if declared_for_tests {
            return true;
        }
        // Declared in the open, but is its holder a test module?
        let Some(up) = declaring.iter().find(|candidate| candidate.exists()).cloned() else { return false };
        if up.file_stem().is_some_and(|stem| stem == "lib" || stem == "main") {
            return false;
        }
        file = up;
    }
}

/// Every `.rs` file of those crates, with its path relative to the backend's
/// directory (`src/api/files.rs`, `core/src/env.rs`), except the modules only
/// the tests build ([`only_for_tests`]).
pub fn rust_sources() -> Vec<(String, PathBuf)> {
    rust_sources_all().into_iter().filter(|(_, path)| !only_for_tests(Path::new(BACKEND_DIR), path)).collect()
}

/// [`rust_sources`] with the test-only modules too.
pub fn rust_sources_all() -> Vec<(String, PathBuf)> {
    let root = Path::new(BACKEND_DIR);
    let mut files = Vec::new();
    // The crates this tree has: a repository that holds some of them (AI-Router's
    // has no backend) scans those. The wire of the LLM APIs (`llm-wire`) is
    // ai-router-core's pieces taken out, held to the same rules.
    let mut stack: Vec<PathBuf> = ["src", "core/src", "contract/src", "llm-wire/src"].iter().map(|dir| root.join(dir)).filter(|dir| dir.is_dir()).collect();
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

/// What a byte of Rust source is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Code,
    /// A string (`"…"`, `r#"…"#`, `b"…"`) or a character literal.
    Literal,
    Comment,
}

/// What each byte of `text` is: code, a literal or a comment. A brace in a
/// string, a character or a comment is not one of the code's
/// (architecture-review-lib-surface-2026-10-19.md).
pub fn classify(text: &str) -> Vec<Class> {
    let bytes = text.as_bytes();
    let mut class = vec![Class::Code; bytes.len()];
    let ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        let end = if byte == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let end = text[i..].find('\n').map_or(bytes.len(), |at| i + at);
            class[i..end].fill(Class::Comment);
            end
        } else if byte == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let (mut j, mut depth) = (i, 0usize);
            while j < bytes.len() {
                if bytes[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if bytes[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            let end = j.min(bytes.len());
            class[i..end].fill(Class::Comment);
            end
        } else if let Some(end) = raw_string_end(text, i).filter(|_| i == 0 || !ident(bytes[i - 1])) {
            class[i..end].fill(Class::Literal);
            end
        } else if byte == b'"' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'"' {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(bytes.len());
            class[i..end].fill(Class::Literal);
            end
        } else if byte == b'\'' {
            // A character literal ('x', '\n', '\u{1F600}', '{'), or a lifetime ('a).
            let rest = &text[i + 1..];
            let length = if rest.starts_with('\\') {
                rest.get(2..).and_then(|tail| tail.find('\'')).map(|at| at + 4)
            } else {
                rest.chars().next().filter(|c| rest[c.len_utf8()..].starts_with('\'')).map(|c| c.len_utf8() + 2)
            };
            match length {
                Some(length) => {
                    class[i..i + length].fill(Class::Literal);
                    i + length
                }
                None => i + 1,
            }
        } else {
            i + 1
        };
        i = end;
    }
    class
}

/// Where a raw string (`r"…"`, `r#"…"#`, `br"…"`) that starts at `at` ends.
fn raw_string_end(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let r = if bytes.get(at) == Some(&b'b') { at + 1 } else { at };
    if bytes.get(r) != Some(&b'r') {
        return None;
    }
    let hashes = bytes[r + 1..].iter().take_while(|&&byte| byte == b'#').count();
    if bytes.get(r + 1 + hashes) != Some(&b'"') {
        return None;
    }
    let body = r + 2 + hashes;
    let close = format!("\"{}", "#".repeat(hashes));
    Some(text[body..].find(&close).map_or(text.len(), |found| body + found + close.len()))
}

/// The lines of `text` (numbered from 0) outside `#[cfg(test)]` items (and
/// [`TEST_SUPPORT`] ones). The item after the attribute is skipped to its
/// closing brace, so production code after a test module is still looked
/// at; everything after the first test module used to be skipped. The
/// braces are the code's ([`classify`]): one in a string of a test (a
/// fixture of source) does not end the item.
pub fn production_lines(text: &str) -> Vec<(usize, &str)> {
    let class = classify(text);
    let mut out = Vec::new();
    let mut skipping = false;
    let mut depth = 0i64;
    let mut parens = 0i64;
    let mut opened = false;
    let mut offset = 0;
    for (n, line) in text.split('\n').enumerate() {
        let classes = &class[offset..offset + line.len()];
        offset += line.len() + 1;
        let code: String = line.bytes().zip(classes).map(|(byte, class)| if *class == Class::Code { byte as char } else { ' ' }).collect();
        let starts_code = line.bytes().zip(classes).find(|(byte, _)| !byte.is_ascii_whitespace()).is_some_and(|(_, class)| *class == Class::Code);
        let trimmed = line.trim_start();
        if !skipping && starts_code && (trimmed.starts_with("#[cfg(test)]") || trimmed.starts_with(TEST_SUPPORT)) {
            skipping = true;
            depth = 0;
            parens = 0;
            opened = false;
            continue;
        }
        if skipping {
            depth += code.matches('{').count() as i64 - code.matches('}').count() as i64;
            parens += code.matches('(').count() as i64 - code.matches(')').count() as i64;
            opened |= code.contains('{');
            // An item without a body (`use`, a unit struct) ends at `;`, and
            // a struct field or a field in a literal at `,`, outside any
            // parentheses (a signature's parameters end in `,` too).
            let ended = code.trim_end().ends_with(';') || code.trim_end().ends_with(',');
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

#[test]
fn a_brace_in_a_literal_or_a_comment_does_not_end_a_test_item() {
    let text = "#[cfg(test)]\nmod tests {\n    let s = \"}\";\n    let raw = r#\"}}\n#[cfg(test)]\n\"#;\n    let c = '}';\n    // }\n    let e = '\\'';\n}\nkept";
    let kept: Vec<&str> = production_lines(text).into_iter().map(|(_, line)| line).collect();
    assert_eq!(kept, vec!["kept"]);
    let class = classify("a \"{\" '}' // }\nb");
    assert_eq!(class.iter().filter(|class| **class == Class::Code).count(), 6, "a, three spaces, the newline, b");
}
