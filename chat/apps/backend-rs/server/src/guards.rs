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

/// The server's own code reads no environment variable: its settings are the
/// file and the database. What is read of the process's environment is the
/// foundations' (`ai-chat-base`, whose own guard keeps it to `env` and the log):
/// the log's setup reads `AI_CHAT_LOG` and `AI_CHAT_LOG_FORMAT`
/// (`logging::init`, called first in `cli.rs`, before the configuration is
/// read), and the names of the process's variables, which a stdio MCP server is
/// started without (`env::environment_names`, `config.rs`), are names, not
/// values. The foundations' reader of a variable by its name is theirs alone
/// (`pub(crate)`). Nor does the server read one through libc, or under another
/// name (an alias of `env` or of a reader is a finding).
#[test]
fn the_server_reads_no_environment_variable() {
    const READERS: &[&str] = &["env", "var", "var_os", "vars", "vars_os", "set_var", "remove_var", "getenv", "environ"];
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        for line in code_lines(&text) {
            let reads = ["env::var", "env::vars", "env::{", "var_os", "set_var", "remove_var", "getenv", "libc::environ"].iter().any(|read| line.contains(read));
            assert!(!reads, "{} reads the environment: {line}", path.display());
        }
        let pairs = ai_harness::source_tokens::alias_pairs(&text).unwrap_or_else(|error| panic!("{} is not Rust's tokens: {error}", path.display()));
        let aliased: Vec<_> = pairs.iter().filter(|(named, _)| READERS.contains(&named.as_str())).collect();
        assert!(aliased.is_empty(), "{} reads the environment under another name: {aliased:?}", path.display());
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

/// Where the short tokens' check and its key are named in `sources` (paths as
/// the crate's, `src/…`), as Rust's tokens (`ai_harness::source_tokens`): what
/// breaks the rule of `a_short_token_is_checked_in_the_token_layer_alone`. The
/// files of the tests are not read.
fn short_token_findings(sources: &[(PathBuf, String)]) -> Vec<String> {
    use ai_harness::source_tokens::{test_only_files, uses_of};
    // The check, and the one place each may be named: `verify` by the token layer,
    // what it reads the claims with by `verify`.
    const CHECKS: &[(&str, &str, &str)] = &[("verify", "src/api.rs", "authenticate"), ("read_claims", "src/session_tokens.rs", "verify")];
    // The key's parts and the signing, which are `session_tokens.rs`'s.
    const KEY: &[&str] = &["signing_key", "SigningKey", "hkdf", "Hmac", "hmac", "Mac256", "rotate_key"];
    let tests = test_only_files(sources);
    let mut found = Vec::new();
    let mut named: Vec<(String, String, Option<String>)> = Vec::new();
    for (path, text) in sources.iter().filter(|(path, _)| !tests.contains(path)) {
        let at = path.to_string_lossy().to_string();
        let words: Vec<&str> = CHECKS.iter().map(|(word, _, _)| *word).chain(KEY.iter().copied()).collect();
        let uses = match uses_of(text, &words) {
            Ok(uses) => uses,
            Err(error) => {
                found.push(format!("{at}: is not Rust's tokens: {error}"));
                continue;
            }
        };
        for (word, within) in uses {
            if KEY.contains(&word.as_str()) {
                // The key is rotated by the admin's command too.
                let allowed = at == "src/session_tokens.rs" || (word == "rotate_key" && at == "src/cli.rs");
                if !allowed {
                    found.push(format!("{at}: names `{word}` of the short tokens' key"));
                }
            } else {
                named.push((at.clone(), word, within));
            }
        }
        if at != "src/session_tokens.rs" {
            for line in code_lines(text) {
                if line.contains("short_token_key") || line.contains(" secrets") {
                    found.push(format!("{at}: names the server's secrets: {}", line.trim()));
                }
            }
        }
    }
    for (word, file, function) in CHECKS {
        let places: Vec<String> = named.iter().filter(|(_, named, _)| named == word).map(|(at, _, within)| format!("{at} in {}", within.as_deref().unwrap_or("no function"))).collect();
        if places != [format!("{file} in {function}")] {
            found.push(format!("`{word}` is named in {places:?}, and only in {file} in {function} may it be"));
        }
    }
    found
}

/// A short token is checked in the token layer alone (`api::authenticate`), by
/// `session_tokens::verify`: a handler is given what the token stands for and
/// never reads a token itself (one that did could leave out its end, its row or
/// the token it stands on). `verify` is named once, there (a call, an import, an
/// alias of the module, a function that relays it are each a place it is named,
/// `session_tokens.rs` too), and what it reads the claims with (`read_claims`)
/// once, in `verify`. The key and the signing are `session_tokens`'s: no other
/// file names their parts or the server's secrets (the admin's command rotates
/// the key through `rotate_key`).
#[test]
fn a_short_token_is_checked_in_the_token_layer_alone() {
    let sources: Vec<(PathBuf, String)> = sources().into_iter().map(|(path, text)| (path.strip_prefix(root()).unwrap().to_path_buf(), text)).collect();
    let found = short_token_findings(&sources);
    assert!(found.is_empty(), "the short tokens are checked and signed in one place:\n{}", found.join("\n"));
}

/// The guard of the short tokens' check finds the ways round it: a `use` broken
/// over lines, a space before the call, an alias of the module, a function of
/// `session_tokens.rs` that relays the check, the key named elsewhere; and is not
/// misled by a comment, a string or the tests.
#[test]
fn the_short_tokens_guard_finds_what_it_looks_for() {
    let file = |path: &str, text: &str| (PathBuf::from(path), text.to_string());
    let lib = file("src/lib.rs", "pub mod api;\npub mod file_api;\npub mod session_tokens;\n#[cfg(test)]\nmod guards;");
    let layer = file("src/api.rs", "async fn authenticate() { let found = db.run(move |db| crate::session_tokens::verify(db, &token)); }\n// verify(db, x) in a comment\nfn other() { let _ = \"verify(\"; }");
    let check = file("src/session_tokens.rs", "pub(crate) fn verify(db: &Db) -> bool { read_claims(db) }\nfn read_claims(db: &Db) -> bool { signing_key(db) }\n#[cfg(test)]\nmod tests;");
    let tests = file("src/session_tokens/tests.rs", "fn t() { verify(db); read_claims(db); signing_key(db); }");
    let clean = vec![lib.clone(), layer.clone(), check.clone(), tests.clone()];
    assert_eq!(short_token_findings(&clean), Vec::<String>::new());
    for (bypass, with) in [
        ("a use broken over lines", vec![file("src/file_api.rs", "use crate::session_tokens::{\n    verify,\n};\nfn h() {}")]),
        ("a space before the call", vec![file("src/file_api.rs", "fn holder() { crate::session_tokens::verify (db, presented); }")]),
        ("an alias of the module", vec![file("src/file_api.rs", "use crate::session_tokens::{self as st};\nfn holder() { st::verify(db, presented); }")]),
        ("the key named elsewhere", vec![file("src/file_api.rs", "fn holder() { crate::session_tokens::signing_key(conn, false); }")]),
        ("the secrets read elsewhere", vec![file("src/file_api.rs", "fn holder() { conn.query_row(\"SELECT value FROM secrets\", [], f); }")]),
    ] {
        let mut sources = clean.clone();
        sources.extend(with);
        assert!(!short_token_findings(&sources).is_empty(), "{bypass} was not found");
    }
    let mut relayed = clean.clone();
    relayed[2] = file("src/session_tokens.rs", "pub(crate) fn verify(db: &Db) -> bool { read_claims(db) }\nfn read_claims(db: &Db) -> bool { true }\npub fn looks_good(db: &Db) -> bool { verify(db) }");
    relayed.push(file("src/file_api.rs", "fn holder() { crate::session_tokens::looks_good(db); }"));
    assert!(!short_token_findings(&relayed).is_empty(), "a relay in session_tokens.rs was not found");
    let mut skipped = clean.clone();
    skipped[1] = file("src/api.rs", "async fn other() { crate::session_tokens::verify(db, &token); }");
    assert!(!short_token_findings(&skipped).is_empty(), "a check outside the token layer was not found");
}

/// AI-Router is asked what a bound AI-Router token may use (`GET /v1/capabilities`,
/// the client's `capabilities`) by the round alone (`liveness.rs`'s `ask`): a
/// turn's start, the tools it is offered and `/v1/capabilities` read what the round
/// heard and never ask AI-Router themselves (C6). The tests are not read.
#[test]
fn ai_routers_capabilities_are_asked_by_the_round_alone() {
    let sources: Vec<(PathBuf, String)> = sources().into_iter().map(|(path, text)| (path.strip_prefix(root()).unwrap().to_path_buf(), text)).collect();
    assert_eq!(capabilities_asked(&sources), ["src/liveness.rs in ask"]);
}

/// Where a source calls something named `capabilities`, as `<file> in <function>`.
fn capabilities_asked(sources: &[(PathBuf, String)]) -> Vec<String> {
    use ai_harness::source_tokens::{calls_of, test_only_files};
    let tests = test_only_files(sources);
    let mut found = Vec::new();
    for (path, text) in sources.iter().filter(|(path, _)| !tests.contains(path)) {
        let at = path.to_string_lossy().to_string();
        match calls_of(text, &["capabilities"]) {
            Ok(calls) => found.extend(calls.into_iter().map(|(_, within)| format!("{at} in {}", within.as_deref().unwrap_or("no function")))),
            Err(error) => found.push(format!("{at}: is not Rust's tokens: {error}")),
        }
    }
    found.sort();
    found
}

/// The guard of the round finds a turn or a handler that asks AI-Router itself,
/// however the call is written, and not the reads of what the round heard.
#[test]
fn the_rounds_guard_finds_what_it_looks_for() {
    let file = |path: &str, text: &str| (PathBuf::from(path), text.to_string());
    let round = file("src/liveness.rs", "async fn ask(client: RouterClient) { client.capabilities().await; }\n#[cfg(test)]\nmod tests;");
    let tests = file("src/liveness/tests.rs", "fn t() { client.capabilities(); }");
    let reads = file("src/capabilities.rs", "pub async fn show() { let heard = upstream::heard(turns, token); side.said(); crate::capabilities::show; }");
    let clean = vec![round.clone(), tests, reads.clone()];
    assert_eq!(capabilities_asked(&clean), ["src/liveness.rs in ask"]);
    for (way, text) in [
        ("a method call", "pub async fn start() { router.capabilities().await; }"),
        ("a call through the type", "pub async fn start() { RouterClient::capabilities(&router).await; }"),
        ("a space before the arguments", "pub async fn start() { router . capabilities ().await; }"),
    ] {
        let mut sources = clean.clone();
        sources.push(file("src/turns/run.rs", text));
        assert_eq!(capabilities_asked(&sources).len(), 2, "{way} was not found");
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
