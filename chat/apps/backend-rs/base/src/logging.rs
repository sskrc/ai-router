//! Where the chat's binary installs its `tracing` subscriber: the one setting
//! the chat reads from the environment, because it is set before the
//! configuration is read and a service's unit says it (the copy's source is
//! `core/src/logging.rs` of AI-Router's `ai-router-core`, which read `RUST_LOG`
//! and `FS_LOG_FORMAT`).
//!
//! - `AI_CHAT_LOG`: the level filter, in `EnvFilter`'s words (`debug`,
//!   `ai_harness=debug,info`). `info` when unset; a directive that does not
//!   parse is left out. `RUST_LOG` is not read: two products on one machine do
//!   not share a variable.
//! - `AI_CHAT_LOG_FORMAT`: `json` for the JSON formatter; anything else, or
//!   unset, for the human-readable one (journalctl, a run by hand).
//!
//! Records go to stderr: stdout is the command line's (`ai_chat token create`
//! prints the token there).

use std::sync::Once;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::format::FmtSpan;
use tracing_subscriber::EnvFilter;

static INIT: Once = Once::new();

/// The level filter's variable.
pub const LOG_ENV: &str = "AI_CHAT_LOG";

/// The output format's variable: `json`, or anything else for the
/// human-readable formatter.
pub const LOG_FORMAT_ENV: &str = "AI_CHAT_LOG_FORMAT";

fn json_requested() -> bool {
    crate::env::env_raw(LOG_FORMAT_ENV)
        .map(|value| value.trim().eq_ignore_ascii_case("json"))
        .unwrap_or(false)
}

/// The level filter: `AI_CHAT_LOG`'s directives over `info`.
fn filter() -> EnvFilter {
    EnvFilter::builder()
        .with_default_directive(LevelFilter::INFO.into())
        .parse_lossy(crate::env::env_raw(LOG_ENV).unwrap_or_default())
}

/// Install the process-wide subscriber. Safe to call more than once and from
/// more than one thread: only the first call does anything, and a subscriber
/// set before (a test harness's) wins instead of aborting the program.
pub fn init() {
    INIT.call_once(|| {
        let builder = tracing_subscriber::fmt()
            .with_env_filter(filter())
            .with_span_events(FmtSpan::CLOSE)
            .with_writer(std::io::stderr);
        if json_requested() {
            let _ = builder.json().flatten_event(true).try_init();
        } else {
            let _ = builder.try_init();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The log is set by the chat's own variables, and by nothing else.
    #[test]
    fn the_log_is_set_by_its_own_variables() {
        use crate::env::set_for_test;
        set_for_test(LOG_ENV, None);
        set_for_test("RUST_LOG", Some("trace"));
        assert_eq!(filter().to_string(), "info", "RUST_LOG is another program's");
        set_for_test(LOG_ENV, Some("ai_harness=debug,warn"));
        let directives = filter().to_string();
        assert!(directives.contains("ai_harness=debug") && directives.contains("warn"), "{directives}");
        set_for_test(LOG_ENV, None);
        set_for_test("RUST_LOG", None);

        set_for_test(LOG_FORMAT_ENV, Some(" JSON "));
        assert!(json_requested());
        set_for_test(LOG_FORMAT_ENV, Some("text"));
        assert!(!json_requested());
        set_for_test(LOG_FORMAT_ENV, None);
        assert!(!json_requested());
    }
}
