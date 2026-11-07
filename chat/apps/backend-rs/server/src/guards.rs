//! What the chat server may not become: a part of AI-Router (it is a client
//! of AI-Router's public API, chat-product-split-2026-11-07.md section 2), a
//! reader of the environment (its settings are the file and the database), or
//! a server that knows the app that calls it.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

/// Every file of the crate (the manifest, the sources, the schema), with its text.
fn files() -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, found: &mut Vec<(PathBuf, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                found.push((path, text));
            }
        }
    }
    let mut found = vec![(root().join("Cargo.toml"), std::fs::read_to_string(root().join("Cargo.toml")).unwrap())];
    walk(&root().join("src"), &mut found);
    found
}

/// The Rust sources of the crate, but this file (its words are the patterns).
/// There are a good many: a test that found none would pass on nothing.
fn sources() -> Vec<(PathBuf, String)> {
    let found: Vec<(PathBuf, String)> = files().into_iter().filter(|(path, _)| path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("guards.rs")).collect();
    assert!(found.len() > 20, "only {} sources were read: the guards find them wrongly", found.len());
    found
}

/// The lines of a file that are not its comments or its test items. An item
/// under `#[cfg(test)]` (`mod tests { … }`, `mod tests;`, a `fn`, an `impl`) is
/// left out whole, and what comes after it is read: a `#[cfg(test)]` in the
/// middle of a file does not hide the rest of it.
fn code_lines(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().collect();
    let mut kept = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        if line.trim() == "#[cfg(test)]" {
            at = end_of_item(&lines, at + 1);
            continue;
        }
        if !line.trim_start().starts_with("//") {
            kept.push(line);
        }
        at += 1;
    }
    kept
}

/// The line after the item that starts at line `from` (its attributes
/// included): the `;` of an item without a body (`mod tests;`), or the brace
/// that closes its body. The braces and semicolons of strings, characters and
/// comments are not counted.
fn end_of_item(lines: &[&str], from: usize) -> usize {
    let chars: Vec<char> = lines[from.min(lines.len())..].join("\n").chars().collect();
    let (mut depth, mut opened, mut line, mut at) = (0usize, false, from, 0usize);
    // Moves past what `skip` says (a string, a comment), counting its line ends.
    let pass = |at: &mut usize, line: &mut usize, to: usize| {
        *line += chars[*at..to.min(chars.len())].iter().filter(|ch| **ch == '\n').count();
        *at = to;
    };
    while at < chars.len() {
        let next = |offset: usize| chars.get(at + offset).copied();
        match chars[at] {
            '\n' => line += 1,
            '/' if next(1) == Some('/') => {
                let end = (at..chars.len()).find(|index| chars[*index] == '\n').unwrap_or(chars.len());
                at = end;
                continue;
            }
            '/' if next(1) == Some('*') => {
                let end = (at + 2..chars.len()).find(|index| chars[*index] == '*' && chars.get(index + 1) == Some(&'/')).map_or(chars.len(), |index| index + 2);
                pass(&mut at, &mut line, end);
                continue;
            }
            'r' if (next(1) == Some('"') || next(1) == Some('#')) && (at == 0 || !(chars[at - 1].is_alphanumeric() || chars[at - 1] == '_') || (chars[at - 1] == 'b' && (at < 2 || !chars[at - 2].is_alphanumeric()))) => {
                let hashes = (at + 1..chars.len()).take_while(|index| chars[*index] == '#').count();
                if chars.get(at + 1 + hashes) == Some(&'"') {
                    let closing: Vec<char> = std::iter::once('"').chain(std::iter::repeat_n('#', hashes)).collect();
                    let start = at + 2 + hashes;
                    let end = (start..chars.len()).find(|index| chars[*index..].starts_with(&closing)).map_or(chars.len(), |index| index + closing.len());
                    pass(&mut at, &mut line, end);
                    continue;
                }
            }
            '"' => {
                let mut index = at + 1;
                while index < chars.len() && chars[index] != '"' {
                    index += if chars[index] == '\\' { 2 } else { 1 };
                }
                pass(&mut at, &mut line, index + 1);
                continue;
            }
            '\'' => {
                // A character ('x', '\n', '\''), or a lifetime ('a), which has no closing quote.
                if next(1) == Some('\\') {
                    let end = (at + 3..chars.len()).find(|index| chars[*index] == '\'').map_or(chars.len(), |index| index + 1);
                    pass(&mut at, &mut line, end);
                    continue;
                }
                if next(2) == Some('\'') {
                    at += 3;
                    continue;
                }
            }
            '{' => {
                depth += 1;
                opened = true;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if opened && depth == 0 {
                    return line + 1;
                }
            }
            ';' if !opened => return line + 1,
            _ => {}
        }
        at += 1;
    }
    lines.len()
}

/// What the guards read of a file: an item under `#[cfg(test)]` is skipped whole
/// and the code after it is read, whatever braces its strings, characters and
/// comments hold.
#[test]
fn the_guards_skip_only_the_test_items() {
    let sample = r##"fn kept_one() {}
#[cfg(test)]
mod tests;
fn kept_two() {}
impl Thing {
    #[cfg(test)]
    pub fn only_for_tests() -> &'static str {
        "a } in a string { and a '}'"
    }
    fn kept_three() -> char { '}' }
}
#[cfg(test)]
#[allow(dead_code)]
mod more {
    const RAW: &str = r#"{ "x": "}" "#;
    /* a } in a comment */
    // and { another
    fn inner() { let _ = '{'; }
}
fn kept_four() {}
"##;
    let kept = code_lines(sample).join("\n");
    for name in ["kept_one", "kept_two", "kept_three", "kept_four", "impl Thing"] {
        assert!(kept.contains(name), "{name} is production code and was not read:\n{kept}");
    }
    for name in ["mod tests", "only_for_tests", "a } in a string", "RAW", "inner", "mod more"] {
        assert!(!kept.contains(name), "{name} is a test item and was read:\n{kept}");
    }
    // Every source is read past its first test item: what follows one is production code.
    let mut read = 0;
    for (path, text) in sources() {
        let lines = code_lines(&text).len();
        assert!(lines > 0, "nothing of {} was read", path.display());
        read += lines;
    }
    assert!(read > 2_000, "only {read} lines of production code were read: the guards read too little");
}

/// The chat server builds on AI-Router's public crates, never on the router
/// (`ai-router`): what it needs of AI-Router it asks over HTTP. The paths it
/// reads of AI-Router's tree are held by the harness's
/// `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router`, which reads
/// this crate too; this holds the crate's name, whatever path it is given by.
#[test]
fn the_server_is_not_ai_routers() {
    let manifest: toml::Table = std::fs::read_to_string(root().join("Cargo.toml")).unwrap().parse().unwrap();
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for (name, spec) in manifest.get(table).and_then(|deps| deps.as_table()).into_iter().flatten() {
            let package = spec.get("package").and_then(|package| package.as_str()).unwrap_or(name);
            assert!(package != "ai-router", "{table}: the server depends on the router ({name})");
        }
    }
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        assert!(!text.contains("ai_router::"), "{} names the router's crate", path.display());
    }
}

#[test]
fn the_server_reads_no_environment_variable() {
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        for line in code_lines(&text) {
            assert!(!line.contains("env::var") && !line.contains("env::vars") && !line.contains("var_os"), "{} reads the environment: {line}", path.display());
        }
    }
}

/// The chat server says nothing of the app that calls it: not its name, not its
/// prefixes (`rag-`, `RAG_`), not the crate it was (`rag_core`) — the words of
/// AI-Router's own guard (`router/src/guards.rs`). An app is one of the callers.
///
/// Comments, strings and test code are read too: what is looked for is a place
/// that knows the app, not one that runs it.
#[test]
fn the_server_says_nothing_of_the_app_that_calls_it() {
    let words = ["RAG-System", "rag-system", "rag-", "RAG_", "rag_core"];
    let files = files();
    assert!(files.len() > 15, "this test read only {} files: it finds them wrongly", files.len());
    let mut found = Vec::new();
    for (path, text) in &files {
        // This test's own words are the patterns above.
        if path.ends_with("guards.rs") {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            if let Some(hit) = words.iter().find(|word| line.contains(**word)) {
                found.push(format!("{}:{}: `{hit}`", path.strip_prefix(root()).unwrap().display(), n + 1));
            }
        }
    }
    assert!(found.is_empty(), "the chat server names the app that calls it (say \"the app\", or the caller):\n{}", found.join("\n"));
}

/// The server prints only what its command line is for (the usage, the new
/// token, the list, its own errors); the rest is logged through tracing.
#[test]
fn the_server_prints_only_in_its_command_line() {
    let needles = [format!("{}{}", "print", "ln!"), format!("{}{}", "eprint", "ln!")];
    for (path, text) in sources() {
        if path.ends_with("guards.rs") || path.ends_with("cli.rs") {
            continue;
        }
        for line in code_lines(&text) {
            assert!(!needles.iter().any(|needle| line.contains(needle.as_str())), "{} prints: {line}", path.display());
        }
    }
}

/// ffmpeg reads what it is given through the converters' input guard
/// (`Converter::ffmpeg_input`: the demuxers that open no other file or address,
/// and the `fd` protocol alone), as AI-Router's tree holds it
/// (`no_media_command_bypasses_the_input_guard`): the server names the program in
/// one place, `run_ffmpeg` of `turns/media.rs`, which hands its input through the
/// guard, and writes no `-i` of its own anywhere. The tests, which make media with
/// the host's ffmpeg, are not read.
#[test]
fn ffmpeg_starts_in_one_place_through_the_input_guard() {
    let mut found = Vec::new();
    for (path, text) in sources() {
        let at = path.strip_prefix(root()).unwrap().to_string_lossy().to_string();
        if at.contains("/tests/") || at.ends_with("tests.rs") {
            continue;
        }
        for line in code_lines(&text) {
            if line.contains("\"ffmpeg\"") || line.contains("\"ffprobe\"") || line.contains("\"-i\"") {
                found.push(format!("{at}: {}", line.trim()));
            }
        }
    }
    assert_eq!(found.len(), 1, "ffmpeg is started in one place, through the input guard:\n{}", found.join("\n"));
    assert!(found[0].starts_with("src/turns/media.rs: ") && found[0].contains("Converter::new(\"ffmpeg\")"), "{}", found[0]);
    let media = std::fs::read_to_string(root().join("src/turns/media.rs")).unwrap();
    let production = code_lines(&media).join("\n");
    let run = production.split("pub async fn run_ffmpeg").nth(1).and_then(|rest| rest.split("\n}\n").next()).expect("run_ffmpeg is there");
    assert!(run.contains("Converter::new(\"ffmpeg\")") && run.contains(".ffmpeg_input(input)"), "run_ffmpeg hands its input through the guard:\n{run}");
}
