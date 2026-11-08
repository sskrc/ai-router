//! The tests' reader of the crate's own sources, for the rules `guards.rs`
//! holds (the copy's source is `core/src/source_scan.rs` of AI-Router's
//! `ai-router-core`, which read the crates of a whole tree; this reads `src/`).

use std::path::{Path, PathBuf};

/// The attribute of what this crate keeps for the tests of the crates that
/// build on it: a scan of production code skips it as it skips `#[cfg(test)]`.
pub const TEST_SUPPORT: &str = "#[cfg(any(test, feature = \"test-support\"))]";

/// Every `.rs` file of the crate, with its path relative to the crate
/// (`src/converter.rs`), but the modules only the tests build (declared under
/// `#[cfg(test)]` or [`TEST_SUPPORT`] in `lib.rs`).
pub fn rust_sources() -> Vec<(String, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lib = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
    let lines: Vec<&str> = lib.lines().collect();
    let for_tests: Vec<String> = lines
        .windows(2)
        .filter(|pair| pair[0].trim() == "#[cfg(test)]" || pair[0].trim() == TEST_SUPPORT)
        .filter_map(|pair| pair[1].trim().trim_start_matches("pub ").strip_prefix("mod ").map(|rest| format!("src/{}.rs", rest.trim_end_matches(';').trim())))
        .collect();
    let mut files = Vec::new();
    let mut stack = vec![root.join("src")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                if !for_tests.contains(&rel) {
                    files.push((rel, path));
                }
            }
        }
    }
    files.sort();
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
/// string, a character or a comment is not one of the code's.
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
/// at. The braces are the code's ([`classify`]): one in a string of a test (a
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

/// [`production_lines`] with each line's literals and comments blanked out
/// (read off the whole text, so a string over several lines is one), for a
/// rule that looks for the code's words only.
pub fn production_code(text: &str) -> Vec<(usize, String)> {
    production_kept(text, |class| class == Class::Code)
}

/// [`production_lines`] with each line's comments blanked out: the code and its
/// literals, for a rule about what the code says (a name, a program's).
pub fn production_said(text: &str) -> Vec<(usize, String)> {
    production_kept(text, |class| class != Class::Comment)
}

fn production_kept(text: &str, keep: impl Fn(Class) -> bool) -> Vec<(usize, String)> {
    let class = classify(text);
    let mut starts = Vec::new();
    let mut offset = 0;
    for line in text.split('\n') {
        starts.push(offset);
        offset += line.len() + 1;
    }
    production_lines(text)
        .into_iter()
        .map(|(n, line)| {
            let classes = &class[starts[n]..starts[n] + line.len()];
            // A blanked byte of a character of more than one is a space each: the
            // line stays a string, and its words where they were.
            let bytes: Vec<u8> = line.bytes().zip(classes).map(|(byte, class)| if keep(*class) { byte } else { b' ' }).collect();
            (n, String::from_utf8_lossy(&bytes).into_owned())
        })
        .collect()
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
    let code = production_code("let a = \"std::env::var(\"; // env::var\nlet b = r#\"\nenv::var(\n\"#;\nenv::var(\"X\");");
    assert_eq!(code.len(), 5);
    assert!(code[..4].iter().all(|(_, line)| !line.contains("env::var")), "{code:?}");
    assert!(code[0].1.starts_with("let a =") && code[4].1.starts_with("env::var("), "{code:?}");
    let said = production_said("let a = \"ffmpeg\"; // \"ffprobe\"");
    assert!(said[0].1.contains("\"ffmpeg\"") && !said[0].1.contains("ffprobe"), "{said:?}");
}
