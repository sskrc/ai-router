//! What the harness may not become: the plan puts it in a repository with
//! AI-Router (ai-router-2026-11-01.md section 10), so it builds on `ai-router-core`
//! and never on the backend, it names none of the backend's types, and it reads
//! no environment variable but through `ai_router_core::env`.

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
            let reads = ["env::var", "env::vars", "var_os", "ai_router_core::env", "environment_names()"].iter().any(|pattern| line.contains(pattern));
            // `Deployment` names the question (`fn environment_names`); the app that
            // runs the harness answers it.
            let asks = path.ends_with("deployment.rs") || line.contains("deployment.environment_names()");
            assert!(!reads || asks, "{} reads the environment: {line}", path.display());
        }
    }
}

/// Every static that holds more than a value computed once is the process's or
/// the machine's, by design, and is listed with why (the same rule as the
/// backend's `mutable_statics`): what the work keeps between calls belongs to
/// its owner (`ChatState`, the turn's state), where a test makes its own.
#[test]
fn a_static_that_changes_is_the_process_s_and_listed() {
    // (file, name): per task, never shared (who a turn is stopped for); the
    // sandbox's bound on the machine's containers; the MCP servers' one user,
    // whose leftover processes are swept when the last of its servers is done.
    const PROCESS_WIDE: &[(&str, &str)] = &[
        ("turn_stop.rs", "TURN_STOP"),
        ("code_sandbox.rs", "GATE"),
        ("code_sandbox.rs", "ACTIVE"),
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

/// A program is started through `ai_router_core::converter` (a uid of its own, no
/// network), except the two the harness starts itself: docker, for the sandbox
/// of `run_code`, and `setpriv`, to kill what the MCP user left.
#[test]
fn a_program_is_started_through_the_converter() {
    const ELSEWHERE: &[&str] = &["code_sandbox.rs", "mcp.rs"];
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
/// `ai_router_core::http`: reqwest's `.json()`, `.text()` and `.bytes()` collect a body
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

/// The harness says nothing of the app that runs it: not the names of its tools
/// (the files', the media's), not where it keeps what the user has, not its own
/// name. What the model is told of them is the app's (`AppPrompt`, the tools'
/// own definitions and guide lines, `HostToolSpec::description`).
#[test]
fn the_harness_says_nothing_of_the_app() {
    let words = regex::Regex::new(
        r"read_file|search_rag|search_files|write_file|edit_file|open_original_file|list_files|list_chat_files|inspect_file|grep_files|move_file|delete_file|create_directory|photo_search|save_chat_files|present_files|media_transcript|video_frames|yt_dlp|yt-dlp|ffmpeg|image_upscale|generate_image|generate_music|cover_music|separate_audio|RAG-System|RAG/|ストレージ",
    )
    .unwrap();
    let mut found = Vec::new();
    for (path, text) in sources() {
        // `testing.rs` is the tests' stand-in for an app (its tools are made up,
        // and named as an app of the files would): it is compiled only for tests.
        if path.ends_with("guards.rs") || path.ends_with("testing.rs") {
            continue;
        }
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        let production = text.split("#[cfg(test)]").next().unwrap_or(&text);
        for (n, line) in production.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if let Some(hit) = words.find(line) {
                found.push(format!("{file}:{}: `{}`", n + 1, hit.as_str()));
            }
        }
    }
    assert!(found.is_empty(), "the harness names the app (say it through AppPrompt or the tool's own words):\n{}", found.join("\n"));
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
        // The loop still builds on the foundations and on the queue's parts (the harness
        // takes the rows through `LlmClient` and `llm_slots`), and the server gives the
        // loop what it asks for of them (the rows, `Clients`, the converters' cover); the
        // chat does not read them from AI-Router in the end.
        ("apps/backend-rs/core", "ai-router-core: the loop's foundations (`converter`, `http`, `env`, the rows' queue), and the server's for the loop", Some("C2 (the queue and the rows) and B1 (the foundations are copied to `base`)")),
        // The TypeScript the tests write: `ai-types` is split by owner in P1.
        ("apps/ai-types/src/hostTools.generated.ts", "the types the tools' wire is written to", Some("P1 (`chat/apps/chat-types`)")),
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
    let workspace = std::fs::read_to_string(chat.join("apps/backend-rs/Cargo.toml")).unwrap();
    let list = workspace.split("members = [").nth(1).and_then(|rest| rest.split(']').next()).expect("the workspace lists its members");
    let members: Vec<String> = regex::Regex::new(r#""([^"]+)""#).unwrap().captures_iter(list).map(|found| found[1].to_string()).collect();
    for needed in ["harness", "host-contract", "server"] {
        assert!(members.iter().any(|member| member == needed), "{needed} is not a member of the chat's workspace: {members:?}");
    }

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
