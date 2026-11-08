//! What the harness may not become: the plan puts it in a repository with
//! AI-Router (ai-router-2026-11-01.md section 10), so it builds on the chat's foundations (`ai-chat-base`)
//! and never on the backend, it names none of the backend's types, and it reads
//! no environment variable (the app answers `Deployment::environment_names`).

use crate::source_tokens::{alias_pairs, followed, ident_at, is_punct, word};
use std::collections::HashSet;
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

/// What of a harness source reads the environment, `names` being what
/// `ai-chat-base` goes by: its production code (`source_tokens::production`: the
/// tests' items left out wherever they are) names the foundations' `env` (by any
/// name of the crate, in a `use` group too), aliases `env` or one of the readers
/// of a variable (`use std::env as e`, `use ai_chat_base::{env::env_raw as
/// read_it}`), names a reader (`var`, `var_os`, `getenv`, `environ`, ...) or
/// writes `env::var`. `Deployment` names the question (`fn environment_names`,
/// `deployment.rs`), and the loop asks it of the app that runs it
/// (`deployment.environment_names()`), which reads no variable's value.
fn harness_environment_findings(file: &str, text: &str, names: &HashSet<String>) -> Vec<String> {
    use crate::source_tokens::{alias_pairs, production, uses_of};
    const READERS: &[&str] = &["var", "var_os", "vars", "vars_os", "set_var", "remove_var", "getenv", "secure_getenv", "environ", "env_raw", "environment_matching", "set_for_test"];
    if file == "deployment.rs" {
        return Vec::new();
    }
    let code = match production(text) {
        Ok(code) => code,
        Err(error) => return vec![format!("is not Rust's tokens: {error}")],
    };
    let mut found = Vec::new();
    match crate_parts(&code, names) {
        Ok(parts) => found.extend(parts.into_iter().filter(|part| part == "env" || part == "*").map(|part| format!("names `ai_chat_base::{part}`"))),
        Err(error) => found.push(format!("is not Rust's tokens: {error}")),
    }
    if let Ok(pairs) = alias_pairs(&code) {
        found.extend(pairs.into_iter().filter(|(named, _)| named == "env" || named == "environment_names" || READERS.contains(&named.as_str())).map(|(named, alias)| format!("aliases `{named}` as `{alias}`")));
    }
    if let Ok(uses) = uses_of(&code, READERS) {
        found.extend(uses.into_iter().map(|(word, within)| format!("names `{word}` (in {})", within.unwrap_or_else(|| "no function".to_string()))));
    }
    let tight: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if tight.contains("env::var") {
        found.push("writes `env::var`".to_string());
    }
    if tight.replace("deployment.environment_names()", "").contains("environment_names(") {
        found.push("asks `environment_names` of no `Deployment`".to_string());
    }
    found
}

#[test]
fn the_harness_reads_no_environment_variable_itself() {
    let all = sources();
    let tests = crate::source_tokens::test_only_files(&all);
    let mut found = Vec::new();
    let names = crate_names("ai-chat-base", &chat_sources(), &mut found);
    for (path, text) in &all {
        if path.ends_with("guards.rs") || tests.contains(path) {
            continue;
        }
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        found.extend(harness_environment_findings(&file, text, &names).into_iter().map(|problem| format!("{}: {problem}", path.display())));
    }
    assert!(found.is_empty(), "the harness reads the environment:\n{}", found.join("\n"));
    // The samples: each way in is found; asking the app is not.
    let base = HashSet::from(["ai_chat_base".to_string()]);
    for sample in [
        "use ai_chat_base::{env::env_raw as read_it};\nfn f() { read_it(\"X\"); }",
        "use ai_chat_base::{http::Clients, env::environment_names};\nfn f() { environment_names(); }",
        "use std::env as e;\nfn f() { e::args(); }",
        "use std::env::var as v;\nfn f() { v(\"X\"); }",
        "fn f() { std::env::var(\"X\"); }",
        "fn f() { std :: env :: var_os(\"X\"); }",
        "fn f() { unsafe { libc::getenv(p) }; }",
        "mod m { fn f() { ai_chat_base::env::set_for_test(\"X\", None); } }",
        "#[cfg(test)]\nuse x::y;\nfn f() { ai_chat_base::env::environment_names(); }",
    ] {
        let names = followed(base.clone(), &alias_pairs(sample).unwrap());
        assert!(!harness_environment_findings("mcp.rs", sample, &names).is_empty(), "{sample:?} got past");
    }
    for quiet in [
        "fn f(deployment: &dyn Deployment) { let names = deployment.environment_names(); let here = std::env::current_dir(); }",
        "#[cfg(test)]\nmod tests { fn t() { ai_chat_base::env::set_for_test(\"X\", None); } }",
        "// std::env::var(\"X\")\nfn f() { let text = \"var\"; }",
    ] {
        assert_eq!(harness_environment_findings("mcp.rs", quiet, &base), Vec::<String>::new(), "{quiet:?} was found");
    }
}

/// Every static that holds more than a value computed once is the process's or
/// the machine's, by design, and is listed with why (the same rule as the
/// backend's `mutable_statics`): what the work keeps between calls belongs to
/// its owner (`ChatState`, the turn's state), where a test makes its own.
#[test]
fn a_static_that_changes_is_the_process_s_and_listed() {
    // (file, name): per task, never shared (who a turn is stopped for); the
    // server's bound on its runs of the model's code; the MCP servers' one user,
    // whose leftover processes are swept when the last of its servers is done.
    const PROCESS_WIDE: &[(&str, &str)] = &[
        ("turn_stop.rs", "TURN_STOP"),
        ("code_sandbox.rs", "GATE"),
        ("mcp.rs", "STDIO_RUNS"),
        // The tests' own (`test-support`): a count of the sweeps, and the lock that
        // keeps two tests from changing the one environment at once.
        ("mcp.rs", "STDIO_SWEEPS"),
        ("searxng.rs", "SEARXNG_ENV_TEST_LOCK"),
    ];
    let item = regex::Regex::new(r"^\s*(pub(\([a-z]+\))? )?static (mut )?([A-Z_0-9]+)\s*:\s*(.*)$").unwrap();
    let once = regex::Regex::new(r"^(std::sync::)?(OnceLock|LazyLock)<").unwrap();
    let mut found = Vec::new();
    for (path, text) in sources() {
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        for line in code_lines(&text) {
            let Some(captures) = item.captures(line) else { continue };
            let (name, ty) = (&captures[4], captures[5].trim());
            if once.is_match(ty) || ty.starts_with("Once") || PROCESS_WIDE.contains(&(file.as_str(), name)) {
                continue;
            }
            found.push(format!("{file}: {name}: {ty}"));
        }
    }
    assert!(found.is_empty(), "a static that changes; put the state in its owner or list it with why:\n{}", found.join("\n"));
}

/// A program is started through `ai_chat_base::converter` (a uid of its own, no
/// network), except the one the harness starts itself: `setpriv`, to kill what
/// the MCP user left. The containers of `run_code` are the sandbox broker's
/// (`only_the_sandbox_broker_reaches_docker`).
#[test]
fn a_program_is_started_through_the_converter() {
    const ELSEWHERE: &[&str] = &["mcp.rs"];
    for (path, text) in sources() {
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        if ELSEWHERE.contains(&file.as_str()) || file == "guards.rs" {
            continue;
        }
        for line in code_lines(&text) {
            assert!(!line.contains("Command::new("), "{file} starts a program itself: {line}");
        }
    }
}

/// What an AI service or a site answers is read through the bounded readers of
/// `ai_chat_base::http`: reqwest's `.json()`, `.text()` and `.bytes()` collect a body
/// of any size.
#[test]
fn replies_are_read_through_the_bounded_readers() {
    let direct = regex::Regex::new(r"\.(json|text|bytes)(::<[^;{}]*?>)?\(\)\s*\.await").unwrap();
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        let code = code_lines(&text).collect::<Vec<_>>().join("\n");
        assert!(!direct.is_match(&code), "{} reads a reply with reqwest's .json()/.text()/.bytes()", path.display());
    }
}

/// The harness prints nothing: it logs through tracing.
#[test]
fn the_harness_logs_through_tracing_and_does_not_print() {
    let needle = format!("{}{}", "print", "ln!");
    for (path, text) in sources() {
        if path.ends_with("guards.rs") {
            continue;
        }
        for line in code_lines(&text) {
            assert!(!line.contains(&needle), "{} prints: {line}", path.display());
        }
    }
}

/// What of `production` (a source's lines before its tests) names the app that
/// runs the harness, by line: the names of its tools (the files', the media's),
/// where it keeps what the user has, and its name in any spelling
/// (`RAG-System`, `rag-system`, `RagSystem`, G3 of
/// chat-product-split-2026-11-07.md). A comment line is not read.
///
/// Two of the app's words are another guard's, so that one name is one
/// finding (chat-product-split-g3-2026-11-08.md): its variables (`RAG_…`) are
/// another program's, which `the_chat_goes_by_names_of_its_own` finds in the
/// code and strings of every crate of the chat (`foreign_variable_findings`),
/// and a name the chat went by ([`GONE`], the label `rag-system.run-code`
/// among them) is that guard's, read in every line; a word here that starts one
/// of them is left to it.
fn app_word_findings(production: &str) -> Vec<(usize, String)> {
    let words = regex::Regex::new(
        r"read_file|search_rag|search_files|write_file|edit_file|open_original_file|list_files|list_chat_files|inspect_file|grep_files|move_file|delete_file|create_directory|photo_search|save_chat_files|present_files|media_transcript|video_frames|yt_dlp|yt-dlp|ffmpeg|image_upscale|generate_image|generate_music|cover_music|separate_audio|(?i:rag[-_ ]?system)|RAG/|ストレージ",
    )
    .unwrap();
    let mut found = Vec::new();
    for (n, line) in production.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        for hit in words.find_iter(line) {
            if GONE.iter().any(|(gone, _)| line[hit.start()..].starts_with(gone)) {
                continue;
            }
            found.push((n + 1, hit.as_str().to_string()));
        }
    }
    found
}

/// The harness says nothing of the app that runs it: not the names of its tools
/// (the files', the media's), not where it keeps what the user has, not its own
/// name (`app_word_findings`). What the model is told of them is the app's
/// (`AppPrompt`, the tools' own definitions and guide lines,
/// `HostToolSpec::description`).
#[test]
fn the_harness_says_nothing_of_the_app() {
    let mut found = Vec::new();
    for (path, text) in sources() {
        // `testing.rs` is the tests' stand-in for an app (its tools are made up,
        // and named as an app of the files would): it is compiled only for tests.
        if path.ends_with("guards.rs") || path.ends_with("testing.rs") {
            continue;
        }
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        let production = text.split("#[cfg(test)]").next().unwrap_or(&text);
        found.extend(app_word_findings(production).into_iter().map(|(line, word)| format!("{file}:{line}: `{word}`")));
    }
    assert!(found.is_empty(), "the harness names the app (say it through AppPrompt or the tool's own words):\n{}", found.join("\n"));
}

/// The guard above finds the app's name in any spelling, and a tool of the
/// app's, in the code and the strings of a line; not in a comment line, and
/// not what is another guard's: a variable of the app's (`RAG_…`, which
/// `foreign_variable_findings` finds) and a name the chat went by (`GONE`).
#[test]
fn the_app_words_guard_finds_what_it_looks_for() {
    for source in [
        "const APP: &str = \"rag-system\";",
        "fn f() { label(\"RagSystem\"); }",
        "const DIR: &str = \"/var/lib/rag_system\";",
        "const NAME: &str = \"RAG-System\"; // the app",
        "fn f() -> &'static str { \"search_rag\" }",
    ] {
        assert_eq!(app_word_findings(source).len(), 1, "{source:?} got past: {:?}", app_word_findings(source));
    }
    assert_eq!(app_word_findings("const A: &str = \"rag-system\";\n// RAG-System\nconst B: &str = \"rag-system.run-code=1\"; const C: &str = \"RagSystem\";"), vec![(1, "rag-system".to_string()), (3, "RagSystem".to_string())]);
    for quiet in [
        "// RAG-System's, before the chat was its own\nfn f() {}",
        "/// The files of RAG-System, the notes of a note app.\nfn f() {}",
        "const LABEL: &str = \"rag-system.run-code=1\";",
    ] {
        assert_eq!(app_word_findings(quiet), Vec::<(usize, String)>::new(), "{quiet:?} was found");
    }
    let variable = "const KEY: &str = \"RAG_DATA_DIR\";";
    assert_eq!(app_word_findings(variable), Vec::<(usize, String)>::new(), "a variable of the app's is not this guard's");
    assert_eq!(foreign_variable_findings(&production_without_docs(variable).unwrap()).len(), 1, "a variable of the app's is the names' guard's");
}

/// What `chat/` may read of AI-Router's tree (chat-product-split-2026-11-07.md
/// section 6, "Ways to split" step 1). `chat/` is the tree of a repository of its
/// own (D1), so what it reads outside itself is what that repository will take
/// from AI-Router's Release: `ai-contract`, `ai-router-client`, `llm-wire` (and
/// `@sskrc/ui-kit` on the screen side, which is no path of the repository's).
/// Every `path` of a member's `Cargo.toml` and every path a member's source
/// builds from `CARGO_MANIFEST_DIR` is read; one that leaves `chat/` has to be in
/// [`ALLOWED`] (the screen packages' same rule is `chatWorkspaceBoundary.test.ts`
/// of chat-ui). AI-Router's router (`apps/backend-rs/router`) is not in it: the
/// chat server is a client of AI-Router, and its own guard
/// (`server/src/guards.rs`) holds the router's crate name out too.
///
/// An entry for a day is not a place to put what a test needs: the line is
/// written another way. Each says what ends it, and the test fails when one of them
/// is no longer used, so that the step that ends it takes the entry away with it.
#[test]
fn the_chat_reads_only_the_crates_it_is_allowed_of_ai_router() {
    // (the path from the root of AI-Router's tree, why it is read, the step that ends it)
    // `None` for what stays: the chat is a client of AI-Router.
    const ALLOWED: &[(&str, &str, Option<&str>)] = &[
        ("apps/backend-rs/contract", "ai-contract: the services and the jobs", None),
        ("apps/backend-rs/router/client", "ai-router-client: AI-Router's HTTP client", None),
        ("apps/backend-rs/llm-wire", "llm-wire: the wire of the LLM APIs", None),
        // No entry for a day is left: AI-Router's `core` went with B1 (the
        // foundations are the chat's own `base`, `ai-chat-base`; the queue and the
        // endpoint table went with C2), AI-Router's types with P1, its e2e-kit with P4.
    ];

    /// `a/b/../c` as `a/c`, with no file system (a path that is not there is a finding, not a panic).
    fn lexical(path: &Path) -> PathBuf {
        let mut out = PathBuf::new();
        for part in path.components() {
            match part {
                std::path::Component::ParentDir => {
                    out.pop();
                }
                std::path::Component::CurDir => {}
                other => out.push(other),
            }
        }
        out
    }

    let chat = lexical(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
    let ai_router = chat.parent().expect("chat/ is in a tree").to_path_buf();
    assert!(chat.join("apps/backend-rs/Cargo.toml").is_file(), "{} is not the workspace of the chat: the test finds it from the crate", chat.display());
    let members = chat_members();

    let paths = regex::Regex::new(r#"path\s*=\s*"([^"]+)""#).unwrap();
    let literals = regex::Regex::new(r#"\.join\("([^"]*\.\./[^"]*)"\)"#).unwrap();
    let mut used = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    let mut read_files = 0;
    for member in &members {
        let dir = chat.join("apps/backend-rs").join(member);
        let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_else(|error| panic!("{member}/Cargo.toml is a member's manifest and cannot be read: {error}"));
        let mut reads: Vec<(PathBuf, String)> = paths.captures_iter(&manifest).map(|path| (lexical(&dir.join(&path[1])), format!("{member}/Cargo.toml: path = \"{}\"", &path[1]))).collect();
        let mut stack = vec![dir.join("src")];
        while let Some(at) = stack.pop() {
            for entry in std::fs::read_dir(&at).unwrap_or_else(|error| panic!("{} is read and is not there: {error}", at.display())) {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("guards.rs") {
                    read_files += 1;
                    for line in std::fs::read_to_string(&path).unwrap().lines().filter(|line| line.contains("CARGO_MANIFEST_DIR") && !line.trim_start().starts_with("//")) {
                        for literal in literals.captures_iter(line) {
                            reads.push((lexical(&dir.join(&literal[1])), format!("{}: .join(\"{}\")", path.strip_prefix(&chat).unwrap().display(), &literal[1])));
                        }
                    }
                }
            }
        }
        for (target, what) in reads {
            if target.starts_with(&chat) {
                continue;
            }
            let relative = target.strip_prefix(&ai_router).map(|path| path.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            match ALLOWED.iter().find(|(allowed, _, _)| *allowed == relative) {
                Some((allowed, _, _)) => {
                    assert!(target.exists(), "{what} reads {allowed}, which is not there");
                    used.insert(*allowed);
                }
                None => found.push(format!("{what} leaves chat/ for {}", target.display())),
            }
        }
    }
    assert!(read_files > 50, "this test read only {read_files} source files of the chat's crates: it finds them wrongly");
    assert!(found.is_empty(), "the chat reads what it may not of AI-Router's tree (the allowed ones are in this test, each with the step that ends it):\n{}", found.join("\n"));
    // A temporary entry that nothing uses is the step's to take away; one that stays is not (the client is for the server, C1).
    let stale: Vec<&str> = ALLOWED.iter().filter(|(allowed, _, until)| until.is_some() && !used.contains(allowed)).map(|(allowed, _, _)| *allowed).collect();
    assert!(stale.is_empty(), "nothing of the chat reads {stale:?} any more: take it out of ALLOWED");
}

/// The members of the chat's workspace (`chat/apps/backend-rs/Cargo.toml`), the
/// one list of its crates the guards read: a crate a later step adds (`base`,
/// `client`) is read as soon as it is a member.
fn chat_members() -> Vec<String> {
    let workspace = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml")).expect("the chat's workspace");
    let list = workspace.split("members = [").nth(1).and_then(|rest| rest.split(']').next()).expect("the workspace lists its members");
    let members: Vec<String> = regex::Regex::new(r#""([^"]+)""#).unwrap().captures_iter(list).map(|found| found[1].to_string()).collect();
    for needed in ["base", "harness", "host-contract", "sandbox-broker", "server"] {
        assert!(members.iter().any(|member| member == needed), "{needed} is not a member of the chat's workspace: {members:?}");
    }
    members
}

/// Every Rust source of the chat's crates (every member of its workspace, its
/// tests too), but the guards'.
fn chat_sources() -> Vec<(PathBuf, String)> {
    let chat = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut sources = Vec::new();
    for member in chat_members() {
        let mut stack = vec![chat.join(&member).join("src")];
        while let Some(at) = stack.pop() {
            for entry in std::fs::read_dir(&at).unwrap_or_else(|error| panic!("{} is read and is not there: {error}", at.display())) {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("guards.rs") {
                    let source = std::fs::read_to_string(&path).unwrap();
                    sources.push((path, source));
                }
            }
        }
    }
    sources
}

/// The names a manifest gives the package `package` (`ai-contract`): its own
/// (`ai_contract`), and the key of a dependency that names it by
/// `package = "…"`, inline or as a table of its own. A renamed dependency is
/// otherwise a name no path of the manifest and no word of the sources gives
/// away.
fn manifest_names(manifest: &str, package: &str) -> HashSet<String> {
    let mut names = HashSet::from([package.replace('-', "_")]);
    let table = regex::Regex::new(r"^\s*\[(?:.*\.)?(?:dependencies|dev-dependencies|build-dependencies)\.([A-Za-z0-9_-]+)\]\s*$").unwrap();
    let inline = regex::Regex::new(r"^\s*([A-Za-z0-9_-]+)\s*=\s*\{(.*)\}\s*$").unwrap();
    let renamed = regex::Regex::new(r#"\bpackage\s*=\s*"([^"]+)""#).unwrap();
    let names_it = |text: &str| renamed.captures(text).is_some_and(|found| &found[1] == package);
    let mut in_table: Option<String> = None;
    for line in manifest.lines() {
        if line.trim_start().starts_with('[') {
            in_table = table.captures(line).map(|found| found[1].to_string());
            continue;
        }
        match (&in_table, inline.captures(line)) {
            (Some(key), _) if names_it(line) => {
                names.insert(key.replace('-', "_"));
            }
            (None, Some(found)) if names_it(&found[2]) => {
                names.insert(found[1].replace('-', "_"));
            }
            _ => {}
        }
    }
    names
}

/// What the package `package` goes by in the chat's crates: its names in the
/// members' manifests (`manifest_names`), and every alias the sources make of
/// them (`alias_pairs`), in any file (an alias may be made in one file and used
/// in another: `crate::core::config`). A source that is not Rust's tokens is a
/// finding.
fn crate_names(package: &str, sources: &[(PathBuf, String)], found: &mut Vec<String>) -> HashSet<String> {
    let chat = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut names = HashSet::new();
    for member in chat_members() {
        let manifest = std::fs::read_to_string(chat.join(&member).join("Cargo.toml")).unwrap_or_else(|error| panic!("{member}/Cargo.toml cannot be read: {error}"));
        names.extend(manifest_names(&manifest, package));
    }
    let mut pairs = Vec::new();
    for (path, source) in sources {
        match alias_pairs(source) {
            Ok(found_pairs) => pairs.extend(found_pairs),
            Err(error) => found.push(format!("{}: is not Rust's tokens: {error}", path.display())),
        }
    }
    followed(names, &pairs)
}

/// The names `krate` goes by in one source (a guard's test of a sample).
fn names_in(source: &str, krate: &str) -> HashSet<String> {
    followed(HashSet::from([krate.to_string()]), &alias_pairs(source).expect("a sample is Rust's tokens"))
}

/// The parts of a crate a source names by one of `names` (`crate_names`),
/// read off its Rust tokens: a string or a comment names nothing, and a `use`
/// group (`ai_router_core::{config::X, http::Y}`), an alias's path
/// (`core::config::X`), a raw identifier (`r#config`) and a path in a macro's
/// body do. A glob is the part `*`. `Err`: the source is not Rust's tokens.
fn crate_parts(source: &str, names: &HashSet<String>) -> Result<Vec<String>, String> {
    use proc_macro2::{Delimiter, TokenStream, TokenTree};
    use std::str::FromStr;
    /// The first name of each item of a `use` group: `{a::X, b, *}` is `a`, `b`, `*`.
    fn heads(stream: TokenStream) -> Vec<String> {
        let mut found = Vec::new();
        let mut first = true;
        for token in stream {
            match &token {
                TokenTree::Punct(punct) if punct.as_char() == ',' => first = true,
                TokenTree::Ident(ident) if first => {
                    first = false;
                    if word(ident) != "self" {
                        found.push(word(ident));
                    }
                }
                TokenTree::Punct(punct) if first && punct.as_char() == '*' => {
                    first = false;
                    found.push("*".to_string());
                }
                _ => first = false,
            }
        }
        found
    }
    fn walk(stream: TokenStream, names: &HashSet<String>, parts: &mut Vec<String>) {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                TokenTree::Group(group) => walk(group.stream(), names, parts),
                TokenTree::Ident(ident) if names.contains(&word(ident)) && is_punct(tokens.get(at + 1), ':') && is_punct(tokens.get(at + 2), ':') => match tokens.get(at + 3) {
                    Some(TokenTree::Ident(part)) => parts.push(word(part)),
                    Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace => parts.extend(heads(group.stream())),
                    Some(TokenTree::Punct(punct)) if punct.as_char() == '*' => parts.push("*".to_string()),
                    _ => {}
                },
                _ => {}
            }
        }
    }
    let stream = TokenStream::from_str(source).map_err(|error| error.to_string())?;
    let mut parts = Vec::new();
    walk(stream, names, &mut parts);
    Ok(parts)
}

/// What of a source's macros could make a path of the crate `names` stand for
/// that `crate_parts` does not read as one: the crate given to a macro as a
/// word of its own (`m!(ai_contract)`, which the macro may put before `::`), a
/// path whose part is a macro's fragment (`ai_contract::$part`), and, in a
/// macro's rules, a fragment put before a guarded part (`$krate::tool_policy`;
/// `$crate` is the chat's own). `Err`: the source is not Rust's tokens.
fn macro_findings(source: &str, names: &HashSet<String>, guarded: &[&str]) -> Result<Vec<String>, String> {
    use proc_macro2::{Delimiter, TokenStream, TokenTree};
    use std::str::FromStr;
    fn walk(stream: TokenStream, in_macro: bool, in_rules: bool, names: &HashSet<String>, guarded: &[&str], out: &mut Vec<String>) {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                TokenTree::Group(group) => {
                    // `name!( … )`: a macro's call; `macro_rules! name { … }`: a macro's rules.
                    let call = at >= 2 && is_punct(tokens.get(at - 1), '!') && ident_at(&tokens, at - 2).is_some();
                    let rules = at >= 3 && ident_at(&tokens, at - 1).is_some() && is_punct(tokens.get(at - 2), '!') && ident_at(&tokens, at - 3).as_deref() == Some("macro_rules");
                    walk(group.stream(), in_macro || call || rules, in_rules || rules, names, guarded, out);
                }
                TokenTree::Ident(ident) if in_macro && names.contains(&word(ident)) => {
                    if !(is_punct(tokens.get(at + 1), ':') && is_punct(tokens.get(at + 2), ':')) {
                        out.push(format!("gives `{}` to a macro as a word of its own, which the macro may make a path of", word(ident)));
                    } else if is_punct(tokens.get(at + 3), '$') {
                        out.push(format!("makes a path of `{}` and a macro's fragment", word(ident)));
                    }
                }
                TokenTree::Punct(punct) if in_rules && punct.as_char() == '$' => {
                    let Some(fragment) = ident_at(&tokens, at + 1).filter(|fragment| fragment != "crate") else { continue };
                    if !(is_punct(tokens.get(at + 2), ':') && is_punct(tokens.get(at + 3), ':')) {
                        continue;
                    }
                    let parts = match tokens.get(at + 4) {
                        Some(TokenTree::Ident(part)) => vec![word(part)],
                        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace => group.stream().into_iter().filter_map(|token| match token {
                            TokenTree::Ident(part) => Some(word(&part)),
                            _ => None,
                        }).collect(),
                        _ => Vec::new(),
                    };
                    for part in parts.iter().filter(|part| guarded.contains(&part.as_str())) {
                        out.push(format!("makes a path of the macro's fragment `${fragment}` and `{part}`"));
                    }
                }
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(TokenStream::from_str(source).map_err(|error| error.to_string())?, false, false, names, guarded, &mut found);
    Ok(found)
}

/// The parts of AI-Router's queue and of its endpoint table (`ai-router-core`'s).
const QUEUE: &[&str] = &["arbiter", "llm_slots", "row_choice", "gpu_group", "ai_backends", "llm_bundles", "ai_service_client", "config"];

/// What of a source breaks the rule of `the_chat_names_none_of_ai_routers_queue`,
/// `names` being what `ai-router-core` goes by (`crate_names`).
fn queue_findings(source: &str, names: &HashSet<String>, foundations: &[&str]) -> (Vec<String>, Vec<String>) {
    let mut found = Vec::new();
    let mut used = Vec::new();
    match macro_findings(source, names, QUEUE) {
        Err(error) => found.push(format!("is not Rust's tokens: {error}")),
        Ok(problems) => found.extend(problems),
    }
    match crate_parts(source, names) {
        Err(error) => found.push(format!("is not Rust's tokens: {error}")),
        Ok(parts) => {
            for part in parts {
                if QUEUE.contains(&part.as_str()) {
                    found.push(format!("names `{part}` of AI-Router's queue or its table"));
                } else if foundations.contains(&part.as_str()) {
                    used.push(part);
                } else {
                    found.push(format!("names `ai_router_core::{part}`, which is not a foundation the chat may read"));
                }
            }
        }
    }
    (found, used)
}

/// The chat calls a model through a connection (`rows`, `router_call`): which
/// row of a bundle answers, a row's slots and its GPU are AI-Router's, asked
/// for by its compatible API (chat-product-split-2026-11-07.md section 2, C2).
/// No source of the chat's crates (every member of its workspace, their tests
/// too) names AI-Router's queue or its endpoint table, by the crate they were in
/// (`ai-router-core`, of which the chat names no part at all since B1: its
/// foundations are its own, `ai-chat-base`) or by the chat's foundations (which
/// have none of them). The names are read off the sources' tokens
/// (`crate_parts`), so a `use` group, an alias, a macro's body and a line with a
/// URL in a string are read as what they are.
#[test]
fn the_chat_names_none_of_ai_routers_queue() {
    let sources = chat_sources();
    let files = sources.len();
    let mut found = Vec::new();
    let core = crate_names("ai-router-core", &sources, &mut found);
    let base = crate_names("ai-chat-base", &sources, &mut found);
    for (path, source) in &sources {
        // Every part of `ai-router-core` is a finding: there is no foundation of it left to read.
        let (problems, _) = queue_findings(source, &core, &[]);
        found.extend(problems.into_iter().map(|problem| format!("{}: {problem}", path.display())));
        found.extend(base_queue_findings(source, &base).into_iter().map(|problem| format!("{}: {problem}", path.display())));
    }
    assert!(files > 60, "this test read only {files} source files of the chat's crates: it finds them wrongly");
    assert!(found.is_empty(), "the chat reads AI-Router's queue or a part of ai-router-core:\n{}", found.join("\n"));
}

/// What of a source names a part of AI-Router's queue or its table through the
/// chat's foundations (`names`: what `ai-chat-base` goes by): the foundations
/// have none of them, and a part of that name is one copied back.
fn base_queue_findings(source: &str, names: &HashSet<String>) -> Vec<String> {
    let mut found = Vec::new();
    match macro_findings(source, names, QUEUE) {
        Err(error) => found.push(format!("is not Rust's tokens: {error}")),
        Ok(problems) => found.extend(problems),
    }
    match crate_parts(source, names) {
        Err(error) => found.push(format!("is not Rust's tokens: {error}")),
        Ok(parts) => found.extend(parts.into_iter().filter(|part| QUEUE.contains(&part.as_str()) || part == "*").map(|part| format!("names `ai_chat_base::{part}`: the foundations carry none of AI-Router's queue or its table"))),
    }
    found
}

/// The guard above reads names as Rust does: a `use` group, an alias (made in
/// the file or in another, `{self as c}`, an alias of an alias), a raw
/// identifier, a glob and a macro's body are found, and a line with a URL in a
/// string still is; so is the crate given to a macro as a word of its own; a
/// string, a raw string and a comment name nothing.
#[test]
fn the_queues_guard_finds_what_it_looks_for() {
    let foundations = ["http"];
    let finds = |source: &str| queue_findings(source, &names_in(source, "ai_router_core"), &foundations).0;
    for source in [
        "use ai_router_core::{config::LlmModel, http::Clients};",
        "use ai_router_core as core;\nfn row() -> core::config::LlmModel { todo!() }",
        "extern crate ai_router_core as c;\nfn f() { c::arbiter::arbiter(); }",
        "fn f() { let url = \"http://x\"; let slots = ai_router_core::llm_slots::LlmSlots::default(); }",
        "fn f() { assert!(ai_router_core::gpu_group::use_llm()); }",
        "use ai_router_core::*;",
        "use ai_router_core::{self, row_choice::RowUse};",
        "fn f() { ai_router_core::tool_policy::check(); }",
        "use ai_router_core::{self as c};\nfn f() { c::arbiter::arbiter(); }",
        "use ai_router_core as c;\nuse c as d;\nfn f() { d::config::load(); }",
        "fn f() { ai_router_core::r#config::load(); }",
        "fn f() { m!(ai_router_core); }",
        "macro_rules! m { ($krate:ident) => { $krate::arbiter::arbiter() }; }",
    ] {
        assert_eq!(finds(source).len(), 1, "{source:?} got past: {:?}", finds(source));
    }
    let quiet = "// ai_router_core::arbiter\nfn f() { let a = \"ai_router_core::gpu_group\"; let b = r#\"ai_router_core::row_choice\"#; let c = ai_router_core::http::Clients::new(None); assert!(ai_router_core::http::ok()); }";
    assert_eq!(finds(quiet), Vec::<String>::new());
    assert_eq!(queue_findings(quiet, &names_in(quiet, "ai_router_core"), &foundations).1, ["http", "http"]);
    let plain = "use std::fmt; fn f() { core::mem::drop(1) }";
    assert_eq!(crate_parts(plain, &names_in(plain, "ai_router_core")).unwrap(), Vec::<String>::new(), "`core` is no name of ai-router-core without the alias");
    // An alias made in lib.rs, used in another file.
    let made = names_in("pub use ai_router_core as base;", "ai_router_core");
    assert_eq!(queue_findings("fn f() { crate::base::config::load(); }", &made, &foundations).0.len(), 1);
    // With no foundation of `ai-router-core` left, any part of it is a finding.
    let core = "use ai_router_core::http::Clients;";
    assert_eq!(queue_findings(core, &names_in(core, "ai_router_core"), &[]).0.len(), 1);
    // Through the chat's own foundations: a part of the queue's name, or a glob, is one.
    let finds = |source: &str| base_queue_findings(source, &names_in(source, "ai_chat_base"));
    for source in [
        "use ai_chat_base::arbiter::media;",
        "use ai_chat_base::{http::Clients, config::LlmModel};",
        "use ai_chat_base as b;\nfn f() { b::llm_slots::take(); }",
        "use ai_chat_base::*;",
        "macro_rules! m { ($krate:ident) => { $krate::gpu_group::use_llm() }; }",
    ] {
        assert_eq!(finds(source).len(), 1, "{source:?} got past: {:?}", finds(source));
    }
    assert_eq!(finds("use ai_chat_base::{http::Clients, converter::Converter, ffmpeg::CONVERSIONS};"), Vec::<String>::new());
}

/// What of a source names the module `module` of `ai-contract`, `names` being
/// what the crate goes by (`crate_names`): the module, a glob that brings it, or
/// a macro that could make a path to it (`macro_findings`). `instead` says what
/// the chat reads in its place.
fn contract_module_findings(source: &str, names: &HashSet<String>, module: &str, instead: &str) -> Vec<String> {
    let (Ok(parts), Ok(macros)) = (crate_parts(source, names), macro_findings(source, names, &[module])) else {
        return vec!["is not Rust's tokens".to_string()];
    };
    parts
        .into_iter()
        .filter(|part| part == module || part == "*")
        .map(|part| format!("names `ai_contract::{part}`: {instead}"))
        .chain(macros)
        .collect()
}

/// What of a source names AI-Router's tool policy (`contract_module_findings`).
fn tool_policy_findings(source: &str, names: &HashSet<String>) -> Vec<String> {
    contract_module_findings(source, names, "tool_policy", "the chat's tool policy is `ai_host_contract::tool_policy`")
}

/// Which built-in tools a turn may have is the chat's (section 3 and C2b of
/// chat-product-split-2026-11-07.md): its providers, a token's grant, a short
/// token's narrowing and a turn's policy are `ai_host_contract::tool_policy`.
/// AI-Router's `ai-contract` keeps a `tool_policy` of its own, with the providers
/// of an app's own tools (`builtin:files`, `builtin:photos`, G10) among them,
/// which its router and that app read until A1 takes it out. No source of the chat's crates
/// (every member of its workspace, their tests too) names it, however
/// `ai_contract` is aliased; the names are read off the tokens, as
/// `the_chat_names_none_of_ai_routers_queue` reads them.
#[test]
fn the_chat_reads_the_tool_policy_of_its_own_contract() {
    let sources = chat_sources();
    assert!(sources.len() > 60, "this test read only {} source files of the chat's crates: it finds them wrongly", sources.len());
    let mut found = Vec::new();
    let names = crate_names("ai-contract", &sources, &mut found);
    for (path, source) in &sources {
        found.extend(tool_policy_findings(source, &names).into_iter().map(|problem| format!("{}: {problem}", path.display())));
    }
    assert!(found.is_empty(), "the chat reads AI-Router's tool policy:\n{}", found.join("\n"));
    let providers: Vec<&str> = ai_host_contract::tool_policy::ToolProvider::ALL.iter().map(|provider| provider.key()).collect();
    assert!(!providers.contains(&"builtin:files") && !providers.contains(&"builtin:photos"), "the chat's providers are its own tools' (G10): {providers:?}");
}

/// The guard above finds `ai_contract::tool_policy` in a `use` group, by an
/// alias (`{self as c}`, an alias of an alias, a dependency renamed in a
/// manifest), as a raw identifier, behind a glob and through a macro (the crate
/// given to one, a fragment for its part, a fragment before it), and not in a
/// comment, a string, another part of the crate or a macro that only uses a path.
#[test]
fn the_tool_policy_guard_finds_what_it_looks_for() {
    let finds = |source: &str| tool_policy_findings(source, &names_in(source, "ai_contract"));
    for source in [
        "use ai_contract::tool_policy::ToolPolicy;",
        "use ai_contract::{lease::LeaseClass, tool_policy::{mcp_provider, ToolProvider}};",
        "use ai_contract as contract;\nfn f() -> contract::tool_policy::ToolProvider { todo!() }",
        "use ai_contract::*;",
        "fn f() { let provider = ai_contract::tool_policy::mcp_provider(\"x\"); }",
        "use ai_contract::{self as c};\nfn f() -> c::tool_policy::ToolProvider { todo!() }",
        "use ai_contract as c;\nuse c as d;\nfn f() -> d::tool_policy::ToolProvider { todo!() }",
        "use ai_contract::r#tool_policy::ToolPolicy;",
        "fn f() { m!(ai_contract); }",
        "macro_rules! m { ($part:ident) => { use ai_contract::$part::ToolPolicy; }; }",
        "macro_rules! m { ($krate:ident) => { use $krate::tool_policy::ToolPolicy; }; }",
        "macro_rules! m { ($krate:ident) => { use $krate::{lease, tool_policy}; }; }",
    ] {
        assert_eq!(finds(source).len(), 1, "{source:?}: {:?}", finds(source));
    }
    for quiet in [
        "use ai_contract::lease::LeaseClass;",
        "use ai_host_contract::tool_policy::ToolPolicy;",
        "// ai_contract::tool_policy\nfn f() { let text = \"ai_contract::tool_policy\"; }",
        "fn f() { assert_eq!(x, ai_contract::lease::LeaseClass::Interactive); }",
        "macro_rules! tools { ($($tool:ident),*) => { const ALL: &[Tool] = &[$(Tool::$tool),*]; }; }",
        "macro_rules! m { () => { $crate::tool_policy::ToolPolicy::default() }; }",
        "fn f() { if !(ready) { use_lease(); } }",
    ] {
        assert_eq!(finds(quiet), Vec::<String>::new(), "{quiet:?} was found");
    }
    // A dependency renamed in a manifest, inline or as a table of its own, is a name of the crate.
    let manifest = "[dependencies]\ncontract2 = { package = \"ai-contract\", path = \"../c\" }\nserde = \"1\"\n[dev-dependencies.contract3]\npackage = \"ai-contract\"\npath = \"../c\"\n[features]\nts = []\n";
    let renamed = manifest_names(manifest, "ai-contract");
    assert_eq!(renamed, HashSet::from(["ai_contract".to_string(), "contract2".to_string(), "contract3".to_string()]));
    for source in ["use contract2::tool_policy::ToolPolicy;", "fn f() { contract3::tool_policy::mcp_provider(\"x\"); }"] {
        assert_eq!(tool_policy_findings(source, &renamed).len(), 1, "{source:?}");
    }
    assert_eq!(manifest_names("[dependencies]\nai-contract = { path = \"../c\" }\n", "ai-contract"), HashSet::from(["ai_contract".to_string()]));
}

/// What `run_code` leaves on a machine, by name: the label its containers carry,
/// what the containers' names start with, and what the names of the run
/// directories the sweep at the start removes start with.
struct SandboxNames {
    label: String,
    containers: Vec<String>,
    swept: Vec<String>,
}

/// RAG-System's, from when the sandbox was its own (its `common/code_sandbox.rs`,
/// which went with the AI in C5 of 2026-11-01): the harness came from there with
/// them.
fn rag_systems_sandbox_names() -> SandboxNames {
    SandboxNames { label: "rag-system.run-code=1".to_string(), containers: vec!["rag-code-".to_string()], swept: vec!["rag-code-".to_string()] }
}

/// The source of AI-Router's frozen copy of the harness's sandbox, while the
/// chat's tree is in AI-Router's and its router reads the copy (until D1 moves
/// the chat out, or A1 takes `turns` and the copy away); `None` elsewhere. While
/// the router names the copy, the copy is there: a path this test makes wrongly
/// fails rather than skips.
fn frozen_sandbox_source() -> Option<String> {
    let ai_router = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let router = std::fs::read_to_string(ai_router.join("apps/backend-rs/router/Cargo.toml")).ok()?;
    if !router.contains("turns-frozen/harness") {
        return None;
    }
    let frozen = ai_router.join("apps/backend-rs/router/turns-frozen/harness/src/code_sandbox.rs");
    Some(std::fs::read_to_string(&frozen).unwrap_or_else(|error| panic!("the router reads the frozen copy of the harness, which is not at {}: {error}", frozen.display())))
}

/// The frozen copy's names, read off its source: the label it gives
/// `CONTAINER_LABEL`, the literal before `{run_id}` in a `format!` (the
/// container's and the run directory's), and what a file's name
/// `starts_with` in the sweep. `Err` when one is not found: the copy is read
/// wrongly, and a guard that compares nothing is no guard.
fn frozen_sandbox_names(source: &str) -> Result<SandboxNames, String> {
    let all = |pattern: &str| -> Vec<String> { regex::Regex::new(pattern).unwrap().captures_iter(source).map(|found| found[1].to_string()).collect() };
    let labels = all(r#"const CONTAINER_LABEL: &str = "([^"]+)";"#);
    let containers = all(r#"format!\("([^"{]+)\{run_id\}"\)"#);
    let swept = all(r#"file_name\(\)\.to_string_lossy\(\)\.starts_with\("([^"]+)"\)"#);
    match labels.as_slice() {
        [label] if !containers.is_empty() && !swept.is_empty() => Ok(SandboxNames { label: label.clone(), containers, swept }),
        _ => Err(format!("labels {labels:?}, names before a run's id {containers:?}, names the sweep takes {swept:?}")),
    }
}

/// The names of the other sandboxes a machine may have beside the chat's:
/// RAG-System's, and AI-Router's frozen copy's where it is (said to have been
/// skipped where it is not).
fn other_sandboxes() -> Vec<(&'static str, SandboxNames)> {
    let mut others = vec![("RAG-System", rag_systems_sandbox_names())];
    match frozen_sandbox_source() {
        Some(source) => others.push(("AI-Router's frozen copy of the harness", frozen_sandbox_names(&source).unwrap_or_else(|problem| panic!("the frozen copy's names are not found: {problem}")))),
        None => ai_chat_base::converter::skipped("AI-Router's frozen copy of the harness is not in this tree (the chat's own repository, or A1 took it out): RAG-System's names alone are compared"),
    }
    others
}

/// What `run_code` leaves on the machine goes by the chat's own names (G5 of
/// chat-product-split-2026-11-07.md, chat-product-split-g5-2026-11-08.md). The
/// sweeps go by them: `sweep_containers` removes every container of the label
/// that is not one of this process's runs, and `sweep_run_directories`, at the
/// start, every run directory of the prefix under the temporary directory,
/// unmounting its workspace. AI-Router's frozen copy of the harness (until A1),
/// and RAG-System before it, had names of their own for the same, and on one
/// machine a sweep that went by the other's would remove its running containers
/// and workspaces. So the chat's label is not of their label's key (docker's
/// filter `label=<key>=<value>` reads the key), and its prefix is neither a
/// start of theirs nor starts with one of theirs; and every name is the chat's
/// (`ai-chat`). The frozen copy's names are read off its source.
#[test]
fn the_sandboxs_names_are_neither_ai_routers_nor_rag_systems() {
    use ai_chat_sandbox_broker::wire::{CONTAINER_LABEL, IMAGE, RUN_PREFIX};
    let key = |label: &str| label.split_once('=').map_or(label, |(key, _)| key).to_string();
    let meets = |ours: &str, theirs: &str| ours.starts_with(theirs) || theirs.starts_with(ours);
    for name in [CONTAINER_LABEL, RUN_PREFIX, IMAGE] {
        assert!(name.starts_with("ai-chat.") || name.starts_with("ai-chat-"), "{name} is not a name of the chat's");
    }
    let others = other_sandboxes();
    for (who, theirs) in &others {
        assert_ne!(key(CONTAINER_LABEL), key(&theirs.label), "the containers' label is {who}'s: one's sweep lists the other's containers");
        for prefix in theirs.containers.iter().chain(&theirs.swept) {
            assert!(!meets(RUN_PREFIX, prefix), "{RUN_PREFIX} meets {who}'s {prefix}: one's sweep takes the other's run directories, or the names of the containers meet");
        }
    }
}

/// The sweep at the start removes a run directory the chat left behind, and
/// leaves those of the other sandboxes alone, whatever follows their prefix: a
/// run of theirs may be going on in one. It is the sweep the chat runs now that
/// is looked at; what the chat's sandbox left under its names before G5 is
/// neither moved nor removed (a machine is set up anew).
#[test]
fn the_sweep_at_the_start_leaves_the_other_sandboxes_run_directories_alone() {
    use ai_chat_sandbox_broker::wire::RUN_PREFIX;
    use ai_chat_sandbox_broker::workspace::sweep_run_directories;
    let base = ai_chat_base::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-chat-g5-sweep").unwrap();
    let ours = base.path().join(format!("{RUN_PREFIX}left"));
    std::fs::create_dir_all(ours.join("workspace")).unwrap();
    let mut theirs = Vec::new();
    for (who, names) in other_sandboxes() {
        for prefix in names.swept.iter().chain(&names.containers) {
            let dir = base.path().join(format!("{prefix}running"));
            std::fs::create_dir_all(dir.join("workspace")).unwrap();
            std::fs::write(dir.join("workspace/main.py"), b"print(1)").unwrap();
            theirs.push((who, dir));
        }
    }
    assert!(!theirs.is_empty());
    sweep_run_directories(base.path(), RUN_PREFIX, |_| false);
    assert!(!ours.exists(), "the chat's run directory is left");
    for (who, dir) in &theirs {
        assert!(dir.join("workspace/main.py").exists(), "{who}'s {} was taken by the chat's sweep", dir.display());
    }
}

/// The crate of the sandbox broker, the one of the chat's that reaches docker.
const SANDBOX_BROKER: &str = "sandbox-broker";

/// What of `production` (a source's code and strings, its docs and tests left
/// out: `production_without_docs`) reaches docker or a container runtime: the
/// program by its name (`"docker"`, `"/usr/bin/docker"`), its socket, the
/// variable that points the client at another, containerd's socket, gVisor's
/// program.
fn docker_findings(production: &str) -> Vec<String> {
    regex::Regex::new(r#""(?:[^"\\]*/)?(?:docker|runsc|containerd|ctr|nerdctl|podman)"|docker\.sock|containerd\.sock|DOCKER_HOST"#)
        .unwrap()
        .find_iter(production)
        .map(|found| format!("reaches docker: `{}`", found.as_str()))
        .collect()
}

/// The chat server is not given docker's socket, which is as good as root (K2 of
/// chat-product-split-2026-11-07.md, chat-product-split-k2-2026-11-08.md): only
/// the sandbox broker (`ai-chat-sandbox-broker`, a unit of its own that holds a
/// run to fixed restrictions) starts containers, and the server asks it over its
/// socket. No other crate of the chat names docker's program or socket in its
/// production code (a way around the broker, a fallback to docker where the
/// broker is not, is a finding), and none builds on the broker's own half (its
/// feature `broker`) but in its tests: the harness reads the broker's words and
/// client alone.
#[test]
fn only_the_sandbox_broker_reaches_docker() {
    let chat = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let sources = chat_sources();
    let test_only = crate::source_tokens::test_only_files(&sources);
    let mut found = Vec::new();
    let broker = chat.join(SANDBOX_BROKER);
    for (path, source) in &sources {
        if path.starts_with(&broker) || test_only.contains(path) {
            continue;
        }
        match production_without_docs(source) {
            Ok(code) => found.extend(docker_findings(&code).into_iter().map(|problem| format!("{}: {problem}", path.display()))),
            Err(error) => found.push(format!("{}: is not Rust's tokens: {error}", path.display())),
        }
    }
    for member in chat_members().iter().filter(|member| *member != SANDBOX_BROKER) {
        let manifest: String = std::fs::read_to_string(chat.join(member).join("Cargo.toml")).unwrap();
        let dependencies = manifest.split("[dependencies]").nth(1).unwrap_or_default().split("\n[").next().unwrap_or_default();
        for line in dependencies.lines().filter(|line| !line.trim_start().starts_with('#') && line.contains("sandbox-broker")) {
            if !line.contains("default-features = false") || line.contains("\"broker\"") {
                found.push(format!("{member}/Cargo.toml builds on the broker's own half: {line}"));
            }
        }
    }
    assert!(found.is_empty(), "a crate of the chat but the sandbox broker reaches docker:\n{}", found.join("\n"));
    // The samples: each way to docker is found; the words of a comment, the broker's client and a test are not.
    for sample in [
        "fn f() { Command::new(\"docker\").arg(\"run\"); }",
        "const DOCKER: &str = \"/usr/bin/docker\";",
        "fn f() { connect(\"/var/run/docker.sock\"); }",
        "fn f() { cmd.env(\"DOCKER_HOST\", x); }",
        "fn f() { Command::new(\"runsc\"); }",
        "fn f() { Command::new(\"podman\"); }",
    ] {
        assert_eq!(docker_findings(&production_without_docs(sample).unwrap()).len(), 1, "{sample:?} got past");
    }
    for quiet in [
        "/// docker's socket is the broker's.\nfn f() { client::run(&socket, &request, code, &inputs, hold); }",
        "// Command::new(\"docker\")\nfn f() {}",
        "fn f() {}\n#[cfg(test)]\nmod tests { fn t() { Command::new(\"docker\"); } }",
        "const SOCKET: &str = \"/run/ai-chat-sandbox-broker.sock\";",
    ] {
        assert_eq!(docker_findings(&production_without_docs(quiet).unwrap()), Vec::<String>::new(), "{quiet:?} was found");
    }
}

/// What the chat went by while it was RAG-System's and AI-Router's, and what it
/// went by in G5's place: no source of the chat's crates (every member, its tests
/// and comments too) names one again.
const GONE: &[(&str, &str)] = &[
    ("rag-system.run-code", "the containers' label (the sandbox broker's `wire::CONTAINER_LABEL`)"),
    ("rag-code", "the containers' and the run directories' names and the image's (`RUN_PREFIX`, `IMAGE`)"),
    ("rag_ai_chat_trace", "the trace's file (`TraceSettings`)"),
    ("RAG_MCP", "what a stdio MCP server's shell is told to cover (`AI_CHAT_MCP_HIDE`)"),
    ("rag-mcp", "the MCP servers' user and where their `/dev` is put together (`/run/ai-chat-mcp-dev.*`)"),
    ("rag-yt-dlp", "yt-dlp's uv project (`ai-chat-yt-dlp`)"),
    ("AI_MCP_", "AI-Router's variables of MCP: the harness reads none (the app answers `Deployment`)"),
    ("ai-convert@", "AI-Router's unit of a converter"),
    ("/var/lib/ai-router", "AI-Router's data directory"),
    ("AI_ROUTER_TEST_", "the tests' secrets in the environment (`AI_CHAT_TEST_`)"),
    ("AI_ROUTER_WRITE_GENERATED", "the switch that writes the generated TypeScript (`AI_CHAT_WRITE_GENERATED`)"),
];

/// The production code of `source` (`source_tokens::production`: the tests
/// left out) without its doc comments, which are tokens too (`#[doc = "…"]`,
/// `#![doc = "…"]`): its code and its strings. `Err`: the source is not Rust's
/// tokens.
fn production_without_docs(source: &str) -> Result<String, String> {
    use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
    use std::str::FromStr;
    fn keep(stream: TokenStream) -> TokenStream {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        let mut out = Vec::new();
        let mut at = 0;
        while at < tokens.len() {
            if is_punct(tokens.get(at), '#') {
                let attribute = at + if is_punct(tokens.get(at + 1), '!') { 2 } else { 1 };
                if let Some(TokenTree::Group(group)) = tokens.get(attribute) {
                    if group.delimiter() == Delimiter::Bracket && matches!(group.stream().into_iter().next(), Some(TokenTree::Ident(ident)) if ident == "doc") {
                        at = attribute + 1;
                        continue;
                    }
                }
            }
            match &tokens[at] {
                TokenTree::Group(group) => {
                    let mut kept = Group::new(group.delimiter(), keep(group.stream()));
                    kept.set_span(group.span());
                    out.push(TokenTree::Group(kept));
                }
                token => out.push(token.clone()),
            }
            at += 1;
        }
        out.into_iter().collect()
    }
    let code = crate::source_tokens::production(source)?;
    Ok(keep(TokenStream::from_str(&code).map_err(|error| error.to_string())?).to_string())
}

/// The variables of another program in the code and strings of `production`
/// (`production_without_docs`): RAG-System's (`RAG_`, and `FS_` of the backend
/// it was), AI-Router's (`AI_ROUTER_`, and `AI_MCP_` of its turns), and
/// `RUST_LOG`, which every Rust program on the machine reads. A test may name
/// one, to show it is not read, and a comment, to say what was.
fn foreign_variable_findings(production: &str) -> Vec<String> {
    regex::Regex::new(r"\b(?:RAG|FS|AI_ROUTER|AI_MCP)_[A-Z0-9_]*|\bRUST_LOG\b").unwrap().find_iter(production).map(|found| format!("names another program's variable `{}`", found.as_str())).collect()
}

/// The chat goes by names of its own on a machine (G5,
/// chat-product-split-g5-2026-11-08.md): the variables it reads (`AI_CHAT_LOG`,
/// `AI_CHAT_LOG_FORMAT`; the tests' `AI_CHAT_WRITE_GENERATED`) and hands its
/// children (`AI_CHAT_MCP_HIDE`), its users and places (`ai-chat-base`'s
/// `setup_constants`, whose own guard holds them), what `run_code` leaves, and
/// its uv projects. No source names one of what it went by before ([`GONE`]),
/// none reads or hands on another program's variable in production code, and
/// none writes the generated TypeScript through `ai-contract`'s writer, which
/// goes by AI-Router's switch: there is no way left that reads an old name.
#[test]
fn the_chat_goes_by_names_of_its_own() {
    let sources = chat_sources();
    assert!(sources.len() > 60, "this test read only {} source files of the chat's crates: it finds them wrongly", sources.len());
    let test_only = crate::source_tokens::test_only_files(&sources);
    let mut found = Vec::new();
    for (path, source) in &sources {
        for (n, line) in source.lines().enumerate() {
            for (gone, what) in GONE {
                if line.contains(gone) {
                    found.push(format!("{}:{}: `{gone}` ({what})", path.display(), n + 1));
                }
            }
        }
        if test_only.contains(path) {
            continue;
        }
        match production_without_docs(source) {
            Ok(code) => found.extend(foreign_variable_findings(&code).into_iter().map(|problem| format!("{}: {problem}", path.display()))),
            Err(error) => found.push(format!("{}: is not Rust's tokens: {error}", path.display())),
        }
    }
    let names = crate_names("ai-contract", &sources, &mut found);
    for (path, source) in &sources {
        found.extend(generated_writer_findings(source, &names).into_iter().map(|problem| format!("{}: {problem}", path.display())));
    }
    let chat = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let project_name = regex::Regex::new(r#"(?m)^name = "([^"]+)""#).unwrap();
    for project in ["code-sandbox", "yt-dlp"] {
        let manifest = std::fs::read_to_string(chat.join("deploy").join(project).join("pyproject.toml")).unwrap_or_else(|error| panic!("deploy/{project}/pyproject.toml: {error}"));
        let name = project_name.captures(&manifest).map(|found| found[1].to_string());
        if name.as_deref() != Some(&format!("ai-chat-{project}")) {
            found.push(format!("deploy/{project}/pyproject.toml: the uv project is {name:?}, not the chat's (`ai-chat-{project}`)"));
        }
    }
    assert!(found.is_empty(), "the chat goes by a name that is not its own:\n{}", found.join("\n"));
}

/// What of a source writes the generated TypeScript through `ai-contract`'s
/// writer (`ai_contract::testing`, which goes by AI-Router's switch,
/// `AI_ROUTER_WRITE_GENERATED`): the chat's is
/// `ai_host_contract::testing::settle_generated`.
fn generated_writer_findings(source: &str, names: &HashSet<String>) -> Vec<String> {
    contract_module_findings(source, names, "testing", "the chat writes its generated TypeScript with `ai_host_contract::testing`, by its own switch")
}

/// The guards of the chat's names find what they look for: another program's
/// variable in production code (a string, a constant, a raw string of a shell),
/// not in a comment, a test or the chat's own names; and `ai-contract`'s writer
/// of the generated files however it is reached, not the chat's.
#[test]
fn the_names_guards_find_what_they_look_for() {
    let variables = |source: &str| foreign_variable_findings(&production_without_docs(source).expect("a sample is Rust's tokens"));
    for source in [
        "fn f() { let hide = format!(\"RAG_MCP_HIDE={}\", x); }",
        "const KEY: &str = \"AI_ROUTER_TEST_KEY\";",
        "const SHELL: &str = r#\"unset AI_MCP_CONFIG_JSON\"#;",
        "fn f() { std::env::var(\"FS_LOG_FORMAT\"); }",
        "fn f() { read(\"RUST_LOG\"); }",
        "fn f() {}\n#[cfg(test)]\nmod tests {}\nfn g() { read(\"RAG_DATA_DIR\"); }",
        "/// The key.\n#[derive(Debug)]\nstruct K { name: [u8; 0] }\nconst NAME: &str = \"AI_MCP_IDLE_SECONDS\";",
    ] {
        assert_eq!(variables(source).len(), 1, "{source:?} got past: {:?}", variables(source));
    }
    for quiet in [
        "// RAG_MCP_HIDE was the name\nfn f() { let hide = format!(\"AI_CHAT_MCP_HIDE={}\", x); }",
        "//! What read `RUST_LOG` and `FS_LOG_FORMAT`.\n/// Not `RAG_X`.\n#[doc(hidden)]\nfn f() {}",
        "#[cfg(test)]\nmod tests { fn t() { set_for_test(\"RUST_LOG\", Some(\"trace\")); } }",
        "const LOG: &str = \"AI_CHAT_LOG\"; const AI_ROUTERS: u32 = 0; fn drag_on() {}",
    ] {
        assert_eq!(variables(quiet), Vec::<String>::new(), "{quiet:?} was found");
    }
    let writer = |source: &str| generated_writer_findings(source, &names_in(source, "ai_contract"));
    for source in [
        "pub use ai_contract::testing::settle_generated;",
        "use ai_contract::{lease::LeaseClass, testing};",
        "use ai_contract as c;\nfn f() { c::testing::settle_generated(a, b, c); }",
        "macro_rules! m { ($krate:ident) => { $krate::testing::settle_generated(a, b, c) }; }",
    ] {
        assert_eq!(writer(source).len(), 1, "{source:?} got past: {:?}", writer(source));
    }
    for quiet in ["use ai_host_contract::testing::settle_generated;", "use ai_contract::thinking::ThinkingLevel;", "// ai_contract::testing\nfn f() {}"] {
        assert_eq!(writer(quiet), Vec::<String>::new(), "{quiet:?} was found");
    }
    let frozen = frozen_sandbox_names(
        "pub const CONTAINER_LABEL: &str = \"x.run=1\";\nfn a() { let r = base.join(format!(\"x-run-{run_id}\")); }\nfn b() { if !entry.file_name().to_string_lossy().starts_with(\"x-run-\") {} }",
    )
    .expect("the sample's names");
    assert_eq!((frozen.label.as_str(), frozen.containers, frozen.swept), ("x.run=1", vec!["x-run-".to_string()], vec!["x-run-".to_string()]));
    assert!(frozen_sandbox_names("pub const CONTAINER_LABEL: &str = \"x.run=1\";").is_err(), "a copy whose names are not all found is read wrongly");
}
