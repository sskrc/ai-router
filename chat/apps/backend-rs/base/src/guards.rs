//! What the chat's foundations may not become: a reader of the environment
//! beyond the log, a crate that builds on AI-Router's or on the chat's, a place
//! that names AI-Router's or an app's users and places, a second way to start a
//! program, make a client or run ffmpeg; and the copies of AI-Router's
//! foundations keep what they share with AI-Router (repo-split-2026-11-02.md,
//! "ずれの恐れがある写し").
//!
//! Each rule is a function that reads one source (`*_findings`), held by a test
//! over the crate's sources and by a test of samples that break it in every way
//! the rule looks for (`the_guards_find_what_they_look_for`).

use crate::source_scan::{production_code, production_said, rust_sources};
use crate::source_tokens::alias_pairs;

/// Every source of the crate but this file (its words are the patterns) and the
/// readers of the tests, with its text. There are a good many: a test that found
/// none would pass on nothing.
fn sources() -> Vec<(String, String)> {
    let found: Vec<(String, String)> = rust_sources()
        .into_iter()
        .filter(|(rel, _)| rel != "src/guards.rs")
        .map(|(rel, path)| {
            let text = std::fs::read_to_string(&path).unwrap();
            (rel, text)
        })
        .collect();
    assert!(found.len() >= 12, "only {} sources were read: the guards find them wrongly", found.len());
    found
}

/// Whether `code` has `word` as a word of its own (not the start or the end of
/// a longer name: `environ` is not in `environment_names`).
fn has_word(code: &str, word: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    code.match_indices(word).any(|(at, _)| {
        !code[..at].chars().next_back().is_some_and(ident) && !code[at + word.len()..].chars().next().is_some_and(ident)
    })
}

/// The aliases `text` makes of one of `names` (`use std::env as e`,
/// `use reqwest::{Client as C}`): a name that a rule looks for, under a name it
/// does not. `Err`: the source is not Rust's tokens.
fn aliases_of(text: &str, names: &[&str]) -> Vec<String> {
    match alias_pairs(text) {
        Ok(pairs) => pairs.into_iter().filter(|(named, _)| names.contains(&named.as_str())).map(|(named, alias)| format!("aliases `{named}` as `{alias}`")).collect(),
        Err(error) => vec![format!("is not Rust's tokens: {error}")],
    }
}

/// What of `text` (the source `rel`) reads the environment beyond `env.rs` and
/// the log (see the test below).
fn environment_findings(rel: &str, text: &str) -> Vec<String> {
    // (what of `env.rs` is named, the files that may name it)
    const MAY_NAME: &[(&str, &[&str])] = &[
        ("env_raw", &["src/env.rs", "src/logging.rs"]),
        ("environment_matching", &["src/env.rs", "src/converter.rs"]),
        ("environment_names", &["src/env.rs"]),
        ("set_for_test", &["src/env.rs"]),
    ];
    let mut found = Vec::new();
    if rel != "src/env.rs" {
        found.extend(aliases_of(text, &["env", "var", "var_os", "vars", "vars_os", "set_var", "remove_var", "getenv", "secure_getenv", "environ", "env_raw", "environment_matching", "environment_names"]));
    }
    for (n, code) in production_code(text) {
        let mut said = |what: String| found.push(format!("{rel}:{}: {what}: {}", n + 1, code.trim()));
        if rel != "src/env.rs" {
            let std_env = code.match_indices("std::env::").any(|(at, _)| !code[at..].starts_with("std::env::temp_dir()"));
            if std_env || code.contains("use std::env") {
                said("names `std::env`".to_string());
            }
            for read in ["env::var", "env::{", "set_var", "remove_var", "var_os", "vars_os"] {
                if code.contains(read) {
                    said(format!("reads the environment itself (`{read}`)"));
                }
            }
        }
        for read in ["getenv", "secure_getenv", "environ", "__environ"] {
            if has_word(&code, read) {
                said(format!("reads the environment through libc (`{read}`)"));
            }
        }
        for (name, files) in MAY_NAME {
            if has_word(&code, name) && !files.contains(&rel) {
                said(format!("names `{name}` of env"));
            }
        }
    }
    // The log asks for its own two variables, by their names' constants.
    if rel == "src/logging.rs" {
        for (n, code) in production_code(text) {
            for (at, _) in code.match_indices("env_raw(") {
                let argument = code[at + "env_raw(".len()..].split(')').next().unwrap_or_default().trim();
                if argument != "LOG_ENV" && argument != "LOG_FORMAT_ENV" {
                    found.push(format!("{rel}:{}: reads `{argument}`, not the log's own variable", n + 1));
                }
            }
        }
    }
    found
}

/// The chat's settings are its configuration file and its database. Of the
/// environment, the foundations read the log's two variables (`logging`:
/// `AI_CHAT_LOG`, `AI_CHAT_LOG_FORMAT`), set before the configuration is read,
/// and nothing else by its name; the environment as a whole is read for a
/// child (a converter keeps the locale, `environment_matching`; the stdio MCP
/// servers start without the names, `environment_names`, which the server reads
/// for them). Only `env.rs` touches `std::env`'s variables (by any name: an
/// alias is a finding), nothing reads them through libc, and
/// `std::env::temp_dir` is where a converter's workspace goes when the process
/// is not root. The HTTP clients read no proxy from the environment either
/// (`http::base_builder`, its own test).
#[test]
fn the_base_reads_the_environment_only_in_env_and_the_log() {
    let mut found = Vec::new();
    for (rel, text) in sources() {
        found.extend(environment_findings(&rel, &text));
    }
    assert!(found.is_empty(), "the foundations read the environment beyond `env` and the log:\n{}", found.join("\n"));
    assert_eq!((crate::logging::LOG_ENV, crate::logging::LOG_FORMAT_ENV), ("AI_CHAT_LOG", "AI_CHAT_LOG_FORMAT"));
}

/// The dependencies of the manifest's sections (`[dependencies]`,
/// `[dev-dependencies]`, ..., and a table of one, `[dependencies.name]`): their
/// names and what each says (the rest of its line, or the lines of its table).
fn dependencies(manifest: &str) -> Vec<(String, String)> {
    enum At {
        Elsewhere,
        List,
        Table(usize),
    }
    let mut found: Vec<(String, String)> = Vec::new();
    let mut at = At::Elsewhere;
    for line in manifest.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
        if line.starts_with('[') {
            let header = line.trim_matches(['[', ']']);
            at = match header.split_once("dependencies.") {
                Some((_, name)) => {
                    found.push((name.to_string(), String::new()));
                    At::Table(found.len() - 1)
                }
                None if header.ends_with("dependencies") => At::List,
                None => At::Elsewhere,
            };
            continue;
        }
        match at {
            At::List => {
                if let Some((name, rest)) = line.split_once('=') {
                    found.push((name.trim().to_string(), rest.trim().to_string()));
                }
            }
            At::Table(index) => {
                found[index].1.push_str(line);
                found[index].1.push('\n');
            }
            At::Elsewhere => {}
        }
    }
    found
}

/// The foundations are what the chat's crates build on, and build on no crate of
/// AI-Router's (the chat reads `ai-contract`, `ai-router-client` and `llm-wire`
/// in its other crates, never here) and on none of the chat's: no dependency
/// by a path, and none of those names.
#[test]
fn the_base_builds_on_no_crate_of_ai_routers_or_the_chats() {
    let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let read = dependencies(&manifest);
    assert!(read.iter().any(|(name, _)| name == "libc") && read.iter().any(|(name, _)| name == "sha2"), "the manifest's dependencies are not read: {read:?}");
    for (name, rest) in &read {
        let package = rest.split("package").nth(1).and_then(|rest| rest.split('"').nth(1)).unwrap_or(name);
        assert!(!rest.contains("path") && !rest.contains("git"), "{name} is read by a path or from a repository: {rest}");
        assert!(!package.starts_with("ai-") && !package.starts_with("ai_") && package != "llm-wire" && package != "llm_wire", "the foundations build on {package}");
    }
    let samples = dependencies("[dependencies]\nlibc = \"0.2\"\n[dev-dependencies.ai-router-core]\npath = \"x\"\n[features]\nx = []\n");
    assert_eq!(samples.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["libc", "ai-router-core"]);
    assert!(samples[1].1.contains("path"), "{samples:?}");
}

/// The users, the places and the variables the foundations name are the
/// chat's (`setup_constants`, `ai-chat-*`, `AI_CHAT_*`): none is AI-Router's,
/// whose names a copy brings along (a machine may have both, and they keep
/// apart), and none is the app's that was before them. The code and its strings
/// are read, not the comments (which say where a copy came from) and not the
/// tests (whose bodies are AI-Router's, word for word, below).
#[test]
fn the_base_names_no_user_or_place_but_the_chats() {
    const NOT_OURS: &[&str] = &[
        "ai-router", "ai_router", "AI_ROUTER", "ai-convert", "ai-mcp", "ai-service", "FS_", "RUST_LOG",
        "RAG", "rag-", "rag_", "Rag",
    ];
    let mut found = Vec::new();
    for (rel, text) in sources() {
        for (n, said) in production_said(&text) {
            if let Some(word) = NOT_OURS.iter().find(|word| said.contains(**word)) {
                found.push(format!("{rel}:{}: `{word}`: {}", n + 1, said.trim()));
            }
        }
    }
    assert!(found.is_empty(), "the foundations name what is not the chat's:\n{}", found.join("\n"));
}

/// What of `text` (the source `rel`) starts a program other than through
/// `converter.rs`.
fn program_findings(rel: &str, text: &str) -> Vec<String> {
    if rel == "src/converter.rs" {
        return Vec::new();
    }
    let mut found = aliases_of(text, &["Command", "process"]);
    for (n, code) in production_code(text) {
        for start in ["Command::new(", "Command::from(", "Command as", "libc::exec", "libc::fork", "libc::vfork", "posix_spawn", "libc::system(", "libc::clone("] {
            if code.contains(start) {
                found.push(format!("{rel}:{}: starts a program (`{start}`): {}", n + 1, code.trim()));
            }
        }
    }
    found
}

/// Every program the foundations start is a converter started in
/// `converter.rs` (a uid of its own, no network, an emptied environment, a
/// workspace): no other file of the crate starts one, by `Command` under any
/// name or by libc (SR-44).
#[test]
fn a_program_is_started_by_the_converter_alone() {
    let mut found = Vec::new();
    for (rel, text) in sources() {
        found.extend(program_findings(&rel, &text));
    }
    assert!(found.is_empty(), "start a program through crate::converter:\n{}", found.join("\n"));
}

/// No code of the crate names ffmpeg or ffprobe, or writes an `-i`, but
/// `ffmpeg.rs`, where a file goes in through the input guard (SR-5).
#[test]
fn no_media_command_bypasses_the_input_guard() {
    let mut found = Vec::new();
    for (rel, text) in sources() {
        if rel == "src/ffmpeg.rs" {
            continue;
        }
        for (n, said) in production_said(&text) {
            if said.contains("\"ffmpeg\"") || said.contains("\"ffprobe\"") || said.contains("\"-i\"") {
                found.push(format!("{rel}:{}: {}", n + 1, said.trim()));
            }
        }
    }
    assert!(found.is_empty(), "build ffmpeg's arguments in ffmpeg.rs:\n{}", found.join("\n"));
    // The guard is there: the input goes through the demuxer list and the `fd` protocol.
    let ffmpeg = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ffmpeg.rs")).unwrap();
    let production: String = production_said(&ffmpeg).into_iter().map(|(_, line)| line + "\n").collect();
    let input = production.split("pub fn ffmpeg_input").nth(1).and_then(|rest| rest.split("\n    }\n").next()).expect("ffmpeg_input is there");
    assert!(input.contains("fd_input_args(fd)"), "{input}");
    for argument in ["\"-format_whitelist\"", "\"-protocol_whitelist\"", "\"fd\"", "\"fd:\""] {
        assert!(production.contains(argument), "{argument} is not in ffmpeg.rs");
    }
}

/// Where `code` reads a reply whole: reqwest's `.json()`, `.text()` or
/// `.bytes()` (with a turbofish or not) awaited.
fn whole_reads(code: &str) -> Vec<String> {
    let mut found = Vec::new();
    for read in [".json", ".text", ".bytes"] {
        for (at, _) in code.match_indices(read) {
            let mut rest = &code[at + read.len()..];
            if let Some(turbofish) = rest.strip_prefix("::<") {
                let Some(close) = turbofish.find(">()") else { continue };
                rest = &turbofish[close + 1..];
            }
            if let Some(after) = rest.strip_prefix("()") {
                if after.trim_start().starts_with(".await") {
                    found.push(code[at..].lines().next().unwrap_or_default().trim().to_string());
                }
            }
        }
    }
    found
}

/// What of `text` (the source `rel`) makes a client other than from
/// `http::base_builder`, or reads a reply whole.
fn client_findings(rel: &str, text: &str) -> Vec<String> {
    let mut found = aliases_of(text, &["Client", "ClientBuilder", "get", "blocking"]);
    let code = production_code(text);
    for (n, line) in &code {
        let mut said = |what: &str| found.push(format!("{rel}:{}: {what}: {}", n + 1, line.trim()));
        // A client of reqwest's defaults reads the environment's proxies and follows redirects.
        for default in ["Client::new(", "Client::default(", "reqwest::get(", "reqwest::blocking"] {
            if line.contains(default) {
                said(&format!("makes a client of reqwest's defaults (`{default}`)"));
            }
        }
        if (line.contains("Client::builder(") || line.contains("ClientBuilder")) && rel != "src/http.rs" {
            said("makes a client");
        }
    }
    let joined: String = code.into_iter().map(|(_, line)| line + "\n").collect();
    found.extend(whole_reads(&joined).into_iter().map(|read| format!("{rel}: reads a reply whole: {read}")));
    if rel == "src/http.rs" {
        // The one builder, and what it holds every client to.
        let builders = joined.matches("Client::builder(").count();
        let base = joined.split("fn base_builder()").nth(1).and_then(|rest| rest.split("\n}\n").next()).unwrap_or_default();
        if builders != 1 || !base.contains("Client::builder(") || !base.contains(".no_proxy()") || !base.contains(".redirect(reqwest::redirect::Policy::none())") {
            found.push(format!("{rel}: every client is made by `base_builder`, which reads no proxy of the environment's and follows no redirect"));
        }
    }
    found
}

/// A client is made in `http.rs` only, from the one builder that reads no proxy
/// of the environment's and follows no redirect (no client of reqwest's defaults,
/// under any name); no reply is read whole with reqwest's `.json()`, `.text()` or
/// `.bytes()`, which collect a body of any size (SD-23, SE-60).
#[test]
fn clients_are_made_and_replies_read_in_http_alone() {
    let mut found = Vec::new();
    for (rel, text) in sources() {
        found.extend(client_findings(&rel, &text));
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// What of `text` (the source `rel`) prints.
fn print_findings(rel: &str, text: &str) -> Vec<String> {
    let mut found = aliases_of(text, &["print", "println", "eprint", "eprintln", "dbg", "stdout", "stderr"]);
    for (n, code) in production_code(text) {
        let tight: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        for print in ["print!", "println!", "dbg!", "io::stdout", "libc::printf"] {
            if tight.contains(print) {
                found.push(format!("{rel}:{}: prints (`{print}`): {}", n + 1, code.trim()));
            }
        }
        // The log's own writer.
        if tight.contains("io::stderr") && rel != "src/logging.rs" {
            found.push(format!("{rel}:{}: writes to stderr: {}", n + 1, code.trim()));
        }
    }
    found
}

/// The foundations print nothing: they log through tracing, which the binary
/// installs (`logging`, whose writer is stderr). A test that skips says so on
/// stderr (`skipped`), which is the tests' own.
#[test]
fn the_base_prints_nothing() {
    let mut found = Vec::new();
    for (rel, text) in sources() {
        found.extend(print_findings(&rel, &text));
    }
    assert!(found.is_empty(), "log through tracing:\n{}", found.join("\n"));
}

/// Each rule finds every form it looks for, an alias's too, and lets the
/// sources it allows be.
#[test]
fn the_guards_find_what_they_look_for() {
    type Finder = fn(&str, &str) -> Vec<String>;
    let broken: &[(Finder, &str, &str)] = &[
        (environment_findings, "src/http.rs", "use std::env as e;\nfn f() { e::var(\"X\"); }"),
        (environment_findings, "src/http.rs", "use std::{env as e};\nfn f() { e::args(); }"),
        (environment_findings, "src/http.rs", "fn f() { std::env::var(\"X\"); }"),
        (environment_findings, "src/http.rs", "fn f() { ::std::env::vars_os(); }"),
        (environment_findings, "src/http.rs", "use std::env::{var};\nfn f() { var(\"X\"); }"),
        (environment_findings, "src/http.rs", "use std::{env::{var}};\nfn f() { var(\"X\"); }"),
        (environment_findings, "src/http.rs", "fn f() { unsafe { libc::getenv(c\"X\".as_ptr()) }; }"),
        (environment_findings, "src/http.rs", "extern \"C\" { static environ: *const *const u8; }"),
        (environment_findings, "src/http.rs", "fn f() { std::env::set_var(\"X\", \"1\"); }"),
        (environment_findings, "src/converter.rs", "fn f() { crate::env::env_raw(\"AI_CHAT_X\"); }"),
        (environment_findings, "src/http.rs", "use crate::env::env_raw as read_it;\nfn f() { read_it(\"X\"); }"),
        (environment_findings, "src/http.rs", "fn f() { crate::env::environment_matching(|_| true); }"),
        (environment_findings, "src/logging.rs", "fn f() { crate::env::env_raw(\"RUST_LOG\"); }"),
        (program_findings, "src/http.rs", "fn f() { std::process::Command::new(\"sh\"); }"),
        (program_findings, "src/http.rs", "use std::process::Command as Cmd;\nfn f() { Cmd::new(\"sh\"); }"),
        (program_findings, "src/http.rs", "use std::process::{Command as Cmd};\nfn f() { Cmd::new(\"sh\"); }"),
        (program_findings, "src/http.rs", "fn f() { tokio::process::Command::from(c); }"),
        (program_findings, "src/http.rs", "fn f() { unsafe { libc::execv(p, a) }; }"),
        (program_findings, "src/http.rs", "fn f() { unsafe { libc::fork() }; }"),
        (program_findings, "src/http.rs", "fn f() { unsafe { libc::posix_spawn(a, b, c, d, e, f) }; }"),
        (program_findings, "src/http.rs", "fn f() { unsafe { libc::system(c) }; }"),
        (client_findings, "src/converter.rs", "fn f() { reqwest::Client::builder().build(); }"),
        (client_findings, "src/http.rs", "fn f() { reqwest::Client::new(); }"),
        (client_findings, "src/http.rs", "fn f() { reqwest::Client::default(); }"),
        (client_findings, "src/converter.rs", "async fn f() { reqwest::get(\"http://x\").await; }"),
        (client_findings, "src/converter.rs", "fn f() { reqwest::blocking::get(\"http://x\"); }"),
        (client_findings, "src/converter.rs", "use reqwest::Client as C;\nfn f() { C::builder(); }"),
        (client_findings, "src/converter.rs", "async fn f() { let a = response.json::<(A, B)>()\n    .await; }"),
        (client_findings, "src/http.rs", "fn base_builder() -> reqwest::ClientBuilder {\n    reqwest::Client::builder()\n        .redirect(reqwest::redirect::Policy::none())\n}\n"),
        (print_findings, "src/http.rs", "fn f() { println!(\"x\"); }"),
        (print_findings, "src/http.rs", "fn f() { eprintln!(\"x\"); }"),
        (print_findings, "src/http.rs", "fn f() { print!(\"x\"); }"),
        (print_findings, "src/http.rs", "fn f() { eprint !(\"x\"); }"),
        (print_findings, "src/http.rs", "fn f() { dbg!(x); }"),
        (print_findings, "src/http.rs", "use std::println as say;\nfn f() { say!(\"x\"); }"),
        (print_findings, "src/http.rs", "fn f() { std::io::Write::write_all(&mut std::io::stdout(), b\"x\"); }"),
        (print_findings, "src/converter.rs", "fn f() { let _ = std::io::stderr(); }"),
    ];
    for (finder, rel, source) in broken {
        assert!(!finder(rel, source).is_empty(), "{rel}: {source:?} got past");
    }
    let quiet: &[(Finder, &str, &str)] = &[
        (environment_findings, "src/converter.rs", "fn f() { let a = crate::env::environment_matching(keep); let b = std::env::temp_dir(); }"),
        (environment_findings, "src/logging.rs", "fn f() { crate::env::env_raw(LOG_ENV); }"),
        (environment_findings, "src/http.rs", "// std::env::var(\"X\")\nfn f() { let a = \"env::var\"; let environment = 1; }"),
        (environment_findings, "src/env.rs", "pub(crate) fn env_raw(name: &str) -> Option<String> { std::env::var(name).ok() }"),
        (program_findings, "src/converter.rs", "fn f() { std::process::Command::new(program); }"),
        (program_findings, "src/process.rs", "use std::os::unix::process::CommandExt;\nfn f(command: tokio::process::Command) {}"),
        (client_findings, "src/http.rs", "fn base_builder() -> reqwest::ClientBuilder {\n    reqwest::Client::builder()\n        .no_proxy()\n        .redirect(reqwest::redirect::Policy::none())\n}\n"),
        (client_findings, "src/logging.rs", "fn f() { builder.json().flatten_event(true); }"),
        (print_findings, "src/logging.rs", "fn f() { builder.with_writer(std::io::stderr); }"),
        (print_findings, "src/http.rs", "#[cfg(test)]\nmod tests { fn t() { println!(\"x\"); } }"),
    ];
    for (finder, rel, source) in quiet {
        assert_eq!(finder(rel, source), Vec::<String>::new(), "{rel}: {source:?} was found");
    }
    assert!(has_word("libc::getenv(x)", "getenv") && !has_word("environment_names()", "environ") && !has_word("my_getenv()", "getenv"));
}

/// The body of the test `name` in `text`, as it is compared: from `fn name(` to
/// the end of the test (its closing brace at the indentation of a test of a
/// `mod tests`), each line trimmed, the blank ones left out.
fn test_body(text: &str, name: &str) -> Option<String> {
    let start = text.find(&format!("fn {name}("))?;
    let end = start + text[start..].find("\n    }\n")?;
    Some(text[start..end].lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n"))
}

/// The first 16 hexadecimal digits of the SHA-256 of `body`.
fn fingerprint(body: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(body.as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// The copies of AI-Router's foundations that may drift apart from it keep the
/// tests they were copied with, with the same bodies: AI-Router's
/// `ai-router-core` (`apps/backend-rs/core/src/<file>`, the same file name) has
/// each of these tests with the same fingerprint (repo-split-2026-11-02.md,
/// "ずれの恐れがある写し"). The two repositories cannot read each other's files,
/// so each holds its own to the same list; a test changed on one side fails
/// here or there. When this fails, make the change in the other copy (the code
/// and the test) and replace the fingerprint in both lists.
///
/// The capped read's test is the same in AI-Router's three copies too (its
/// client's `body.rs`, the LLM wire's `http.rs`).
///
/// The body is from `fn <name>(` to the first line that is `    }` (a test of a
/// `mod tests`), each line trimmed and the blank ones left out, as one text
/// joined by `\n`; the fingerprint is the first 16 hexadecimal digits of its
/// SHA-256.
#[test]
fn the_tests_shared_with_ai_routers_copies_keep_their_bodies() {
    // (the file, the test, its fingerprint)
    const SHARED: &[(&str, &str, &str)] = &[
        // The capped read of a reply (core, the AI-Router client, the LLM wire, here).
        ("http.rs", "a_capped_read_keeps_to_its_limit_and_says_so", "c619f309e62390a7"),
        ("http.rs", "a_body_is_read_only_up_to_its_limit", "d4a5f09ee94cbfa9"),
        ("scratch.rs", "a_scratch_path_goes_when_dropped_unless_kept", "c9dc415fe7875f98"),
        // The proxy a model's own request and yt-dlp go through.
        ("egress_proxy.rs", "only_public_addresses_are_public", "efa66353621484a8"),
        ("egress_proxy.rs", "the_public_policy_refuses_what_is_not_the_public_web", "2f12624b3b4ad065"),
        ("egress_proxy.rs", "an_allowed_destination_is_carried", "6b8511dad8e2586e"),
        ("egress_proxy.rs", "a_redirect_to_a_refused_destination_does_not_get_through", "68e663a4a35ce6b0"),
        ("egress_proxy.rs", "dropping_the_proxy_stops_it", "2db43df1d703d7f6"),
        // What a converter is held to.
        ("converter.rs", "a_converter_uid_is_claimed_against_other_processes", "c7ddb8f99c8813d7"),
        ("converter.rs", "a_converter_has_no_network", "3f1a67735384f026"),
        ("converter.rs", "each_workspace_runs_as_a_uid_of_its_own", "eeda19630535357a"),
        ("converter.rs", "without_the_converter_user_nothing_starts", "9c721f4a61e40824"),
        ("converter.rs", "a_converter_starts_with_an_emptied_environment", "abff8c118207d822"),
        ("converter.rs", "only_the_descriptors_handed_over_reach_the_converter", "48a4c38f7366ee28"),
        ("converter.rs", "the_data_directory_is_out_of_the_converters_reach", "72eaa464cf969945"),
        ("converter.rs", "the_workspace_is_read_without_following_links", "b43ddee45390519f"),
        ("converter.rs", "the_workspace_is_removed_when_done", "3302295e2d27eb04"),
        ("converter.rs", "the_workspace_is_the_converters_alone", "ce01958219cc0eed"),
        ("converter.rs", "an_output_file_is_made_anew", "730722932418554e"),
        ("converter.rs", "what_a_converter_leaves_in_tmp_goes_with_its_workspace", "21de63d12255fecb"),
        ("converter.rs", "what_a_converter_leaves_in_ipc_goes_with_it", "6f33df4b77ce100e"),
        ("converter.rs", "a_converter_cannot_make_a_user_namespace", "5347cc0ea7bda1be"),
        ("converter.rs", "the_filter_is_a_program_the_kernel_takes", "c6bc7332328cd749"),
        ("converter_sandbox.rs", "a_world_writable_directory_is_found_wherever_the_search_reaches", "e4eb41a99c2042d8"),
    ];
    let mut found = Vec::new();
    for (file, test, expected) in SHARED {
        let text = std::fs::read_to_string(format!("{}/src/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        match test_body(&text, test) {
            None => found.push(format!("{file}: has no test {test}")),
            Some(body) if body.lines().count() < 3 => found.push(format!("{file}: {test} was not read whole:\n{body}")),
            Some(body) => {
                let print = fingerprint(&body);
                if print != *expected {
                    found.push(format!("{file}: {test} is {print}, not {expected}"));
                }
            }
        }
    }
    assert!(found.is_empty(), "a test kept the same as AI-Router's changed: make the change in AI-Router's copy too, then the fingerprint in both lists:\n{}", found.join("\n"));
    // The reading: a sample's body ends at its closing brace, its lines trimmed.
    let sample = "mod tests {\n    #[test]\n    fn a_sample() {\n        let a = 1;\n\n        assert_eq!(a, 1);\n    }\n\n    fn next() {}\n}\n";
    assert_eq!(test_body(sample, "a_sample").as_deref(), Some("fn a_sample() {\nlet a = 1;\nassert_eq!(a, 1);"));
    assert_eq!(fingerprint(""), "e3b0c44298fc1c14");
}

/// The declaration `name` in `text` (a `const` or a `fn`), as it is compared:
/// from `const <name>:` or `fn <name>(` (what is before it, `pub` and the
/// attributes, is not) to its end (its own line when that ends with `;`, else
/// the first line that is `];` or `}` at the indentation it starts at), each line
/// trimmed, the blank ones and the comment lines left out.
fn declaration(text: &str, name: &str) -> Option<String> {
    let start = text.find(&format!("const {name}:")).or_else(|| text.find(&format!("fn {name}(")))?;
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let indent: String = text[line_start..].chars().take_while(|c| *c == ' ').collect();
    let lines: Vec<&str> = text[start..].split('\n').collect();
    let mut kept = vec![lines[0]];
    if !lines[0].trim_end().ends_with(';') {
        for line in lines[1..].iter().copied() {
            kept.push(line);
            if line.trim_end() == format!("{indent}];") || line.trim_end() == format!("{indent}}}") {
                break;
            }
        }
    }
    Some(kept.into_iter().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("//")).collect::<Vec<_>>().join("\n"))
}

/// What the input guard of ffmpeg and the converters' seccomp filter are made of
/// is AI-Router's too, word for word: the demuxers ffmpeg may pick and the ones
/// left out (the concat list that reads another file is refused by these), the
/// arguments that open an input, the system calls a converter is refused and the
/// program that refuses them. AI-Router's `ai-router-core` (`apps/backend-rs/core/src/<file>`)
/// has each with the same fingerprint (repo-split-2026-11-02.md, "ずれの恐れがある
/// 写し"); a demuxer allowed on one side and not the other, or a call refused on
/// one side only, fails here or there. When this fails, make the change in the
/// other copy and replace the fingerprint in both lists.
///
/// The text is [`declaration`]'s, the fingerprint [`fingerprint`]'s.
#[test]
fn the_declarations_shared_with_ai_routers_copies_keep_their_text() {
    // (the file, the declaration, its fingerprint)
    const SHARED: &[(&str, &str, &str)] = &[
        ("ffmpeg.rs", "DEMUXERS", "9c6d0db8621547d8"),
        ("ffmpeg.rs", "LEFT_OUT", "ac636d7c8212ebb5"),
        ("ffmpeg.rs", "fd_input_args", "87201777931d2d78"),
        ("converter_sandbox.rs", "DENIED", "15915a574e721180"),
        ("converter_sandbox.rs", "NO_USER_NAMESPACE", "8b76eba1d90346fe"),
        ("converter_sandbox.rs", "program", "257be03d6c4ae7bb"),
    ];
    let mut found = Vec::new();
    for (file, name, expected) in SHARED {
        let text = std::fs::read_to_string(format!("{}/src/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        match declaration(&text, name) {
            None => found.push(format!("{file}: has no {name}")),
            Some(body) => {
                let print = fingerprint(&body);
                if print != *expected {
                    found.push(format!("{file}: {name} is {print}, not {expected}"));
                }
            }
        }
    }
    assert!(found.is_empty(), "a declaration kept the same as AI-Router's changed: make the change in AI-Router's copy too, then the fingerprint in both lists:\n{}", found.join("\n"));
    // The reading: a list to its `];`, a function to its `}`, a line to its `;`; comments are not text.
    let sample = "/// doc\npub const A: &[&str] = &[\n    // why\n    \"a\", \"b\",\n];\nconst B: u8 = 1;\n    fn c(x: u8) -> u8 {\n        x\n    }\nfn d() {}\n";
    assert_eq!(declaration(sample, "A").as_deref(), Some("const A: &[&str] = &[\n\"a\", \"b\",\n];"));
    assert_eq!(declaration(sample, "B").as_deref(), Some("const B: u8 = 1;"));
    assert_eq!(declaration(sample, "c").as_deref(), Some("fn c(x: u8) -> u8 {\nx\n}"));
}
