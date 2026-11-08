//! The contract says nothing of the app the chat was first made for (G12 of
//! chat-product-split-2026-11-07.md, chat-product-split-g12-2026-11-08.md): not
//! its name or its prefixes, not its routes, not its words for a file's id
//! (`uuid`), for the captions of its index or for its photos, nor the name a
//! field took for where it keeps a file (`_storage`). The contract is what every
//! app that hosts the chat, the chat's screen and the SDK read; what an app says
//! of its own is the app's.
//!
//! What is read is this crate's sources, the code and the comments (a doc
//! comment becomes a comment of the TypeScript), but not its tests, and the
//! TypeScript of `chat/apps/chat-types`, which the tests of this crate and of
//! the chat server write from the Rust: a word found there is put right in the
//! Rust it is made from. The screen's own guard is `appWords.test.ts` of
//! chat-ui, the SDK's and its example's is `appWords.test.ts` of chat-sdk-ts,
//! and the harness's is `the_harness_says_nothing_of_the_app`.
//!
//! A word that stays is in [`ALLOWED`], with why. A finding no entry lets
//! through fails, and so does an entry that lets nothing through.

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The words looked for: what each is called, its pattern, what it is, and
/// what the contract says instead.
const WORDS: &[(&str, &str, &str, &str)] = &[
    ("name", r"(?i)rag[-_ ]?system", "the app's name", "say \"the app\""),
    ("prefix", r"\bRAG\b|\bRAG_|\brag[-_A-Z]|Rag[A-Z]", "RAG, or a prefix of the app's names (its variables, crates, units, sources)", "a name of the chat's"),
    ("route", r"/api/fs\b|/api/v1/|/ai/(?:chat|status|operations)\b", "a route of the app's server", "the method of `ChatTransport` that asks it"),
    ("id", r"(?i)uuid", "the app's id of a file", "an id (`id`, as `AppFile.id`)"),
    ("caption", r"(?i)caption", "a row checked for the captions of the app's index", "what a model takes (`images`)"),
    ("photo", r"(?i)photo", "the app's photos (their search, their analysis)", "nothing: they are the app's"),
    ("place", r"_storage\b", "the name a field took for where the app keeps a file", "the app (`save_to_app`)"),
];

/// A word let through: found inside a match of `text` on its line, in one of
/// `files` (paths as [`label`] writes them).
struct Allowance {
    word: &'static str,
    text: &'static str,
    files: &'static [&'static str],
    why: &'static str,
}

const ALLOWED: &[Allowance] = &[
    Allowance {
        word: "id",
        text: r"use uuid::Uuid;|Uuid::new_v4\(\)",
        files: &["backend-rs/host-contract/src/args.rs"],
        why: "the uuid crate, which makes the chat's own id of an operation (`operation_id`) as `randomUUID` does on the screen: no id of the app's",
    },
    Allowance {
        word: "photo",
        text: r"`builtin:photos`",
        files: &["backend-rs/host-contract/src/tool_policy.rs"],
        why: "a provider of AI-Router's `ai-contract` the chat refuses (G10), named where this crate's policy says why; A1 takes it out of `ai-contract`, and the sentence with it",
    },
];

#[derive(Debug, Clone, PartialEq)]
struct Finding {
    file: String,
    line: usize,
    word: &'static str,
    found: String,
    at: usize,
}

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A file as the findings name it: from `chat/apps`.
fn label(path: &Path) -> String {
    let apps = crate_dir().join("../..").canonicalize().unwrap();
    path.canonicalize().unwrap().strip_prefix(&apps).unwrap().to_string_lossy().replace('\\', "/")
}

/// The modules `lib.rs` declares for the tests alone (`#[cfg(test)]`,
/// `#[cfg(all(test, …))]` before a `mod`): their files are tests.
fn test_modules(lib: &str) -> HashSet<String> {
    let declared = Regex::new(r"#\[cfg\((?:all\()?test\b[^\]]*\]\s*(?:pub\s+)?mod\s+(\w+)\s*;").unwrap();
    declared.captures_iter(lib).map(|found| found[1].to_string()).collect()
}

/// A source before its tests: they start at the first `#[cfg(test)]` (or
/// `#[cfg(all(test, …))]`) at the start of a line, at the end of the file.
fn before_tests(text: &str) -> &str {
    let tests = Regex::new(r"(?m)^#\[cfg\((?:all\()?test\b").unwrap();
    tests.find(text).map_or(text, |start| &text[..start.start()])
}

/// What is read: this crate's sources before their tests, and every file of
/// `chat-types/src`, as (label, text).
fn read() -> Vec<(String, String)> {
    let src = crate_dir().join("src");
    let tests = test_modules(&std::fs::read_to_string(src.join("lib.rs")).unwrap());
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&src).unwrap() {
        let path = entry.unwrap().path();
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        if path.extension().is_some_and(|ext| ext == "rs") && !tests.contains(&stem) {
            out.push((label(&path), before_tests(&std::fs::read_to_string(&path).unwrap()).to_string()));
        }
    }
    let types = crate_dir().join("../../chat-types/src");
    for entry in std::fs::read_dir(&types).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "ts") {
            out.push((label(&path), std::fs::read_to_string(&path).unwrap()));
        }
    }
    out.sort();
    out
}

/// Every word of [`WORDS`] in `text`, the file being `file`. A `uuid` of
/// `randomUUID` is the platform's, not the app's.
fn findings_in(file: &str, text: &str) -> Vec<Finding> {
    let words: Vec<(&'static str, Regex)> = WORDS.iter().map(|(word, pattern, _, _)| (*word, Regex::new(pattern).unwrap())).collect();
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        for (word, pattern) in &words {
            for found in pattern.find_iter(line) {
                if *word == "id" && line[..found.start()].to_ascii_lowercase().ends_with("random") {
                    continue;
                }
                out.push(Finding { file: file.to_string(), line: index + 1, word, found: found.as_str().to_string(), at: found.start() });
            }
        }
    }
    out
}

/// The entry of `allowed` that lets `finding` (on `line`) through, if one does:
/// the word lies inside a match of the entry's text.
fn allowance_of<'a>(finding: &Finding, line: &str, allowed: &'a [Allowance]) -> Option<&'a Allowance> {
    let end = finding.at + finding.found.len();
    allowed.iter().find(|entry| {
        entry.word == finding.word
            && entry.files.contains(&finding.file.as_str())
            && Regex::new(entry.text).unwrap().find_iter(line).any(|lets| lets.start() <= finding.at && end <= lets.end())
    })
}

/// What of `text` no entry of `allowed` lets through, as lines to read.
fn unexcused_in(file: &str, text: &str, allowed: &[Allowance]) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    findings_in(file, text)
        .into_iter()
        .filter(|finding| allowance_of(finding, lines[finding.line - 1], allowed).is_none())
        .map(|finding| {
            let (_, _, is, instead) = WORDS.iter().find(|(word, ..)| *word == finding.word).unwrap();
            format!("{}:{}: `{}`, {is} ({instead})", finding.file, finding.line, finding.found)
        })
        .collect()
}

/// The entries of `allowed` that let nothing through in one of their files.
fn stale_in(sources: &[(String, String)], allowed: &[Allowance]) -> Vec<String> {
    let mut used: HashMap<(&str, &str), HashSet<String>> = HashMap::new();
    for (file, text) in sources {
        let lines: Vec<&str> = text.lines().collect();
        for finding in findings_in(file, text) {
            if let Some(entry) = allowance_of(&finding, lines[finding.line - 1], allowed) {
                used.entry((entry.word, entry.text)).or_default().insert(file.clone());
            }
        }
    }
    allowed
        .iter()
        .flat_map(|entry| {
            let lets = used.get(&(entry.word, entry.text));
            entry
                .files
                .iter()
                .filter(move |file| !lets.is_some_and(|files| files.contains(**file)))
                .map(move |file| format!("{} `{}`: nothing to let through in {file}", entry.word, entry.text))
        })
        .collect()
}

#[test]
fn the_guard_reads_the_contract_and_its_typescript() {
    let sources = read();
    let files: Vec<&str> = sources.iter().map(|(file, _)| file.as_str()).collect();
    assert!(files.len() > 25, "read only {} files: they are found wrongly", files.len());
    for file in [
        "backend-rs/host-contract/src/chat_api.rs",
        "backend-rs/host-contract/src/jobs.rs",
        "backend-rs/host-contract/src/result.rs",
        "backend-rs/host-contract/src/conversations.rs",
        "backend-rs/host-contract/src/testing.rs",
        "chat-types/src/chatApi.generated.ts",
        "chat-types/src/chatJobs.generated.ts",
        "chat-types/src/turn.generated.ts",
        "chat-types/src/capabilities.generated.ts",
    ] {
        assert!(files.contains(&file), "{file} is not read: {files:?}");
    }
    // The tests name what they look for.
    for test in ["backend-rs/host-contract/src/guards.rs", "backend-rs/host-contract/src/ts_tests.rs"] {
        assert!(!files.contains(&test), "{test} is a test and is read");
    }
    let tool_policy = &sources.iter().find(|(file, _)| file == "backend-rs/host-contract/src/tool_policy.rs").unwrap().1;
    assert!(!tool_policy.contains("mod tests"), "the tests of a source are read");
}

#[test]
fn the_contract_says_nothing_of_the_app_it_was_first_made_for() {
    let found: Vec<String> = read().iter().flat_map(|(file, text)| unexcused_in(file, text, ALLOWED)).collect();
    assert!(found.is_empty(), "the contract says a word of the app's (a word of the TypeScript is put right in the Rust it is made from):\n{}", found.join("\n"));
}

#[test]
fn each_word_let_through_is_there_and_says_why() {
    assert_eq!(stale_in(&read(), ALLOWED), Vec::<String>::new());
    for entry in ALLOWED {
        assert!(entry.why.split_whitespace().count() >= 8, "{} `{}`: say why it stays", entry.word, entry.text);
        assert!(!entry.files.is_empty(), "{} `{}`: name the files it is let through in", entry.word, entry.text);
        assert!(WORDS.iter().any(|(word, ..)| *word == entry.word), "{}: no such word", entry.word);
    }
}

/// What the guard sees, and what it lets pass.
#[test]
fn the_contract_words_guard_finds_what_it_looks_for() {
    let breaks = |file: &str, text: &str| assert!(!unexcused_in(file, text, ALLOWED).is_empty(), "{file}: {text:?} got past");
    let passes = |file: &str, text: &str| assert_eq!(unexcused_in(file, text, ALLOWED), Vec::<String>::new(), "{file}: {text:?}");
    let rust = "backend-rs/host-contract/src/thing.rs";
    let ts = "chat-types/src/thing.generated.ts";
    for text in [
        "    /// Checked for the RAG index's captions.",
        "    pub caption: bool,",
        "pub struct CaptionModelRow {",
        "    pub photo: FeatureState,",
        "    pub source_uuid: Option<String>,",
        "    pub save_to_storage: bool,",
        "/// As RAG-System answers it.",
        "const DIR: &str = \"/var/lib/rag-system\";",
        "const KEY: &str = \"RAG_DATA_DIR\";",
        "/// See `rag_core::config`.",
        "/// As `ragChatTransport` sends it.",
        "/// `GET /ai/status`: the models.",
        "/// `GET /api/fs/files/:id`.",
    ] {
        breaks(rust, text);
    }
    for text in [
        "export type ChatJobOutput = { name: string, uuid: string | null, ready: boolean, };",
        "export type AiStatus = { status: string, photo: FeatureState, };",
        "import { useRagChatHost } from './host';",
    ] {
        breaks(ts, text);
    }
    // What is let through, where it is not let through, and a word beside it on its line.
    breaks(rust, "use uuid::Uuid;");
    breaks(ts, "export type ToolProvider = 'builtin:web' | `builtin:photos`;");
    passes("backend-rs/host-contract/src/args.rs", "use uuid::Uuid;");
    passes("backend-rs/host-contract/src/args.rs", "        \"operation_id\": Uuid::new_v4().simple().to_string(),");
    breaks("backend-rs/host-contract/src/args.rs", "use uuid::Uuid; // the file's uuid");
    passes("backend-rs/host-contract/src/tool_policy.rs", "//! `builtin:files` and `builtin:photos` too: the classes of an app's own tools,");
    for text in [
        "    pub save_to_app: bool,",
        "    pub id: Option<String>,",
        "const id = crypto.randomUUID();",
        "onDragStart(event); const DRAG_START = 1; // drag-and-drop, a fragment of a paragraph",
        "/// The server's `GET /v1/capabilities`; the app's `/api/app/files/1`.",
        "/// A place in local storage; `localStorage`.",
        "    pub images: Option<bool>,",
        "/// What `ChatTransport.fetchStatus` answers.",
    ] {
        passes(rust, text);
    }
    // An entry is stale where it lets nothing through.
    let sources = vec![("backend-rs/host-contract/src/args.rs".to_string(), "use serde_json::Value;".to_string())];
    assert_eq!(stale_in(&sources, ALLOWED).len(), ALLOWED.iter().map(|entry| entry.files.len()).sum::<usize>());
    assert_eq!(stale_in(&[("backend-rs/host-contract/src/args.rs".to_string(), "use uuid::Uuid;".to_string())], &ALLOWED[..1]), Vec::<String>::new());
    // The tests of a source are not read, and a module of the tests is not.
    assert_eq!(before_tests("pub fn a() {}\n#[cfg(test)]\nmod tests { const X: &str = \"uuid\"; }"), "pub fn a() {}\n");
    assert_eq!(before_tests("pub fn a() {}\n#[cfg(all(test, feature = \"ts\"))]\nmod ts_tests {}"), "pub fn a() {}\n");
    assert_eq!(test_modules("pub mod jobs;\n#[cfg(test)]\nmod guards;\n#[cfg(all(test, feature = \"ts\"))]\nmod ts_tests;\n#[cfg(feature = \"ts\")]\npub mod testing;"), HashSet::from(["guards".to_string(), "ts_tests".to_string()]));
}
