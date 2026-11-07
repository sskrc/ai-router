//! The rules of this workspace's callers of the LLM wire (`llm-wire`): a
//! family of the LLM rows is told apart in the wire's `llm.rs` only, and
//! Ollama's native paths are written in its `ollama.rs` only. The wire is a
//! crate of its own (chat-product-split-2026-11-07.md section 6, step L1), and
//! these scans read the sources of the crates around it
//! (`source_scan::rust_sources`, which reads `llm-wire/src` too), so they stay
//! here, where the callers are.

use crate::source_scan::{production_lines, rust_sources};

/// The lines of the production code of every file but `home` that hold one of
/// `marks` (outside a comment). `home` has to be one of the files read: a
/// file moved away would let every caller through.
fn found_outside(home: &str, marks: &[&str]) -> Vec<String> {
    let sources = rust_sources();
    assert!(sources.iter().any(|(rel, _)| rel == home), "{home} is not among the sources read: change this test");
    let mut found = Vec::new();
    for (rel, file) in sources {
        if rel == home {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in production_lines(&text) {
            let code = line.split("//").next().unwrap_or_default();
            if marks.iter().any(|mark| code.contains(mark)) {
                found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    found
}

/// The families are told apart in the wire's `llm.rs` only: a caller that
/// matches on one is a second place to teach a third family. A caller asks the
/// family what it is (`LlmProvider::hosted_by_default`, `takes_sampling`,
/// `server_says_images`, ...).
#[test]
fn families_are_told_apart_in_the_wire_only() {
    let marks = [
        "LlmProvider::Ollama",
        "LlmProvider::OpenAi",
        "LlmProvider::Anthropic",
        "== \"ollama\"",
        "!= \"ollama\"",
        "== \"openai\"",
        "!= \"openai\"",
        "\"ollama\" =>",
        "\"openai\" =>",
        "== \"anthropic\"",
        "!= \"anthropic\"",
        "\"anthropic\" =>",
    ];
    let found = found_outside("llm-wire/src/llm.rs", &marks);
    assert!(found.is_empty(), "call the row through llm_wire::llm:\n{}", found.join("\n"));
}

/// Ollama's native paths are written in the wire's `ollama.rs` only: a caller
/// that builds its own request is an eighth client again.
#[test]
fn ollamas_paths_are_written_in_the_wire_only() {
    let paths = ["api/chat\"", "api/show\"", "api/pull\"", "api/ps\"", "api/version\"", "api/generate\"", "\"keep_alive\""];
    let found = found_outside("llm-wire/src/ollama.rs", &paths);
    assert!(found.is_empty(), "ask Ollama through llm_wire::ollama:\n{}", found.join("\n"));
}
