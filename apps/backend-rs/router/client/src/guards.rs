//! What the client may not become: it is the crate an app takes from AI-Router's
//! repository (ai-router-2026-11-01.md section 10), so it builds on `ai-contract`
//! alone (not on ai-router-core, which an app has a copy of its own), and the one
//! thing it adds to a call is the token it was given.

use std::path::{Path, PathBuf};

fn sources() -> Vec<(PathBuf, String)> {
    std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs") && !path.ends_with("guards.rs"))
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            (path, text)
        })
        .collect()
}

/// The lines of a file that are not its tests or comments.
fn code_lines(text: &str) -> impl Iterator<Item = &str> {
    let production = text.split("#[cfg(test)]").next().unwrap_or(text);
    production.lines().filter(|line| !line.trim_start().starts_with("//"))
}

#[test]
fn the_client_depends_on_the_contract_alone() {
    let manifest = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let dependencies = manifest.split("[dependencies]").nth(1).unwrap_or_default().split("\n[").next().unwrap_or_default();
    for crate_name in ["fs", "ai-router", "ai-harness", "ai-router-core"] {
        assert!(
            !dependencies.lines().any(|line| line.trim_start().starts_with(&format!("{crate_name} ")) || line.trim_start().starts_with(&format!("{crate_name}="))),
            "the client depends on {crate_name}"
        );
    }
}

/// The caller gives the HTTP client (its `Clients::ai`, which follows no
/// redirect), and the token is in the one place that makes a request.
#[test]
fn the_client_makes_no_http_client_and_reads_no_environment() {
    for (path, text) in sources() {
        for line in code_lines(&text) {
            for forbidden in ["env::var", "Client::builder(", "reqwest::Client::new(", "ClientBuilder"] {
                assert!(!line.contains(forbidden), "{} has {forbidden}: {line}", path.display());
            }
        }
    }
    let token_in_requests: Vec<_> = sources().into_iter().filter(|(_, text)| code_lines(text).any(|line| line.contains("bearer_auth("))).map(|(path, _)| path).collect();
    assert_eq!(token_in_requests.len(), 1, "the token is added in one place: {token_in_requests:?}");
    assert!(token_in_requests[0].ends_with("client.rs"));
}

/// A field of an answer that holds a `ServiceKind` is read by
/// `deserialize_known_kinds`, so that a kind a newer router adds does not make
/// the whole answer unreadable (ai-router-service-kind-unknown-2026-11-13.md).
/// A new type with a `kind: ServiceKind` has its list read the same way.
#[test]
fn every_list_of_kinds_in_an_answer_skips_the_kinds_it_does_not_know() {
    let mut fields = 0;
    let mut readers = 0;
    for (_, text) in sources() {
        for line in code_lines(&text) {
            if line.trim() == "pub kind: ServiceKind," {
                fields += 1;
            }
            if line.contains("deserialize_with = \"deserialize_known_kinds\"") {
                readers += 1;
            }
        }
    }
    assert!(fields > 0);
    assert_eq!(readers, fields, "a list of {fields} types with a kind, read by {readers} lists");
}
