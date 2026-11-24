//! Single place where every binary in this crate installs its `tracing`
//! subscriber.
//!
//! Before this existed each binary either installed its own
//! `tracing_subscriber::fmt()` (`src/main.rs`, `src/bin/rag_index_worker.rs`)
//! or installed nothing at all, and ~240 call sites wrote to the console with
//! `eprintln!` / `println!` — a good number of them hand-serialising
//! `serde_json::json!({"level": ..., "source": ..., "message": ...})` because
//! there was no subscriber to give them structure. Both problems go away by
//! routing everything through `tracing` and letting the subscriber decide how
//! a record is rendered.
//!
//! ## Format: human-readable by default, JSON on request
//!
//! `FS_LOG_FORMAT=json` selects the `tracing-subscriber` JSON formatter;
//! anything else (including unset) selects the human-readable one.
//! Human-readable is the default because every consumer we actually have is a
//! human: `journalctl -u ai-router.service`, a `cargo run` in the dev
//! container, `lxc exec ... -- tail`. Nothing in this repository parses the
//! backend's log stream, so defaulting to JSON would trade legibility for a
//! machine reader that does not exist yet. The flag is there so that the day a
//! log shipper does show up, it is one environment variable away rather than
//! another sweep over the call sites.
//!
//! ## Level filter
//!
//! `RUST_LOG` is read by `EnvFilter` in the usual way, but with a default
//! directive of `info` instead of the library default. The two binaries that
//! used `EnvFilter::from_default_env()` were effectively silent whenever
//! `RUST_LOG` was unset — which is how the services run under systemd — so
//! their `tracing::info!` lines never reached the journal at all.
//!
//! ## Destination: stderr
//!
//! `tracing_subscriber::fmt()` writes to stdout by default, but the bulk of
//! the migrated call sites were `eprintln!`, and keeping diagnostics off
//! stdout is what lets a binary ever have a stdout contract. systemd captures
//! both streams into the journal either way.

use std::sync::Once;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::format::FmtSpan;
use tracing_subscriber::EnvFilter;

static INIT: Once = Once::new();

/// Env var selecting the output format: `json`, or anything else for the
/// human-readable formatter. Not a row of the setup's `settings_table`
/// (setup/host/10-settings.sh): the setup's `[env]` carries it to the Whisper
/// and embedding services' env files.
const LOG_FORMAT_ENV: &str = "FS_LOG_FORMAT";

fn json_requested() -> bool {
    crate::env::env_raw(LOG_FORMAT_ENV)
        .map(|value| value.trim().eq_ignore_ascii_case("json"))
        .unwrap_or(false)
}

/// Install the process-wide subscriber. Safe to call more than once and from
/// more than one thread: only the first call does anything, so a binary that
/// links another entry point cannot end up with two subscribers (and cannot
/// panic on the second `init()` the way `tracing_subscriber::fmt().init()`
/// would).
pub fn init() {
    INIT.call_once(|| {
        let filter = EnvFilter::builder()
            .with_default_directive(LevelFilter::INFO.into())
            .from_env_lossy();
        let builder = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_span_events(FmtSpan::CLOSE)
            .with_writer(std::io::stderr);
        // `try_init` rather than `init`: a subscriber set by an embedding
        // process (or by a test harness) wins instead of aborting the program.
        if json_requested() {
            let _ = builder.json().flatten_event(true).try_init();
        } else {
            let _ = builder.try_init();
        }
    });
}

#[cfg(test)]
mod tests {
    /// Console printing is the thing this module replaced:
    /// diagnostics go through `tracing`, so a new `println!` / `eprintln!` in
    /// `src/` is a regression that silently bypasses the subscriber (no level,
    /// no filter, no JSON when `FS_LOG_FORMAT=json` asks for it).
    ///
    /// The exceptions below are the only lines allowed to keep the macros, and
    /// they are pinned per file so that adding one anywhere fails here. All of
    /// them are inside `#[cfg(test)]`, where printing is a test harness's job
    /// and never reaches a running service:
    ///
    /// - `core/src/converter.rs`: the tests that need root to see the converter
    ///   become another user skip themselves out loud (one helper).
    ///
    /// (The copy of this test in the app that calls AI-Router also pins the files of
    /// its backend, `src/`; this repository has none.)
    #[test]
    fn source_tree_logs_through_tracing_not_the_console() {
        // Built at runtime so this file's own allowlist does not match.
        let needle = format!("{}{}", "print", "ln!");
        let expected: &[(&str, usize)] = &[
            ("core/src/converter.rs", 1),
        ];

        let root = std::path::Path::new(crate::source_scan::BACKEND_DIR);
        let mut found: Vec<(String, usize)> = Vec::new();
        walk(root, &root.join("core/src"), &needle, &mut found);
        found.sort();

        let expected: Vec<(String, usize)> = expected
            .iter()
            .map(|(path, count)| ((*path).to_string(), *count))
            .collect();
        assert_eq!(
            found, expected,
            "console printing in the sources changed. Use tracing::{{info,warn,error,debug}}! \
             (crate::logging installs the subscriber); if a new line really \
             belongs to a test harness, add it to the allowlist above."
        );
    }

    fn walk(
        root: &std::path::Path,
        dir: &std::path::Path,
        needle: &str,
        out: &mut Vec<(String, usize)>,
    ) {
        let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, needle, out);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            // Prose mentions (this module's own doc comment explains the
            // migration) are not call sites.
            let count = text
                .lines()
                .filter(|line| line.contains(needle) && !line.trim_start().starts_with("//"))
                .count();
            if count > 0 {
                let relative = path.strip_prefix(root).unwrap();
                out.push((relative.to_string_lossy().replace('\\', "/"), count));
            }
        }
    }
}
