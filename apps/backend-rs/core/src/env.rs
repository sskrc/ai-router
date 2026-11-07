//! The one place the process reads its environment.
//!
//! Before this, 16 near-identical `env_*` helpers were spread over
//! `ai_chat/`, `api/`, `common/` and `workers/`, and they did not agree:
//! some trimmed, some did not; `env_bool` meant "is one of 1/true/yes/on"
//! while `env_flag_enabled` meant "is not one of 0/false/no/off"; three
//! different `env_usize` differed on whether `0` was accepted. The variants
//! are all kept below, but under names that say which is which, so picking
//! the wrong one is a visible mistake rather than an invisible one.
//!
//! **Values are read from the environment once per name and then cached.**
//! `std::env::var` is a linear scan of `environ`, and some of these are on
//! per-event paths (`ai_chat::trace::trace_enabled` runs for every chat
//! event). The environment does not change under a running process, so the
//! cache is not an approximation — except in tests, which do set variables;
//! those call [`reset_cache`] through their own `with_env`-style helpers.
//!
//! Startup code (`main`, `bootstrap`, the launcher binaries) may still call
//! `std::env::var` directly: it runs once, before anything is cached.
//!
//! A helper is imported under its own name. A module that renamed one
//! (`env_opt_in as env_bool`, `env_positive_usize as env_usize`) changed
//! what the same-looking call meant from one module to the next (AR-39).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

fn cache() -> &'static RwLock<HashMap<String, Option<String>>> {
    static CACHE: std::sync::OnceLock<RwLock<HashMap<String, Option<String>>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// The raw value of `name`, read from the environment at most once.
///
/// A poisoned lock falls through to a direct read rather than panicking: an
/// unreadable cache must not take down a request path.
pub fn env_raw(name: &str) -> Option<String> {
    if let Ok(cached) = cache().read() {
        if let Some(value) = cached.get(name) {
            return value.clone();
        }
    }
    let value = std::env::var(name).ok();
    if let Ok(mut cached) = cache().write() {
        cached.insert(name.to_string(), value.clone());
    }
    value
}

/// Forget every cached value. Tests that set or clear variables must call
/// this after each change, on both sides of the change.
#[cfg(any(test, feature = "test-support"))]
pub fn reset_cache() {
    if let Ok(mut cached) = cache().write() {
        cached.clear();
    }
}

/// Set (`Some`) or clear (`None`) a variable *and* drop the cache, for tests
/// that exercise env-driven behaviour.
///
/// Use this instead of `std::env::set_var` / `remove_var` directly: a bare
/// `set_var` is invisible to readers that already cached the old value, and
/// the failure looks like the code under test ignoring its own setting.
#[cfg(any(test, feature = "test-support"))]
pub fn set_for_test(name: &str, value: Option<&str>) {
    match value {
        Some(value) => std::env::set_var(name, value),
        None => std::env::remove_var(name),
    }
    reset_cache();
}

/// The names of the variables the process has now, for a child that must
/// start with them taken out (`ai_chat::mcp`, security-review-2026-10-06.md
/// SR-69). Not cached: it is read at the child's start. Names that are not
/// UTF-8 are left out.
pub fn environment_names() -> Vec<String> {
    std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .collect()
}

/// The variables (name and value) of the process now whose names `keep`
/// accepts, for a child that starts with an emptied environment and gets
/// these back (`common::process::clear_environment`,
/// security-review-2026-10-06.md SR-38). Not cached, like
/// [`environment_names`]. Names that are not UTF-8 are left out.
pub fn environment_matching(keep: impl Fn(&str) -> bool) -> Vec<(String, std::ffi::OsString)> {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
        .filter(|(name, _)| keep(name))
        .collect()
}

/// Trimmed value, or `None` when unset or blank.
pub fn env_optional_string(name: &str) -> Option<String> {
    env_raw(name)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Trimmed value, or `default` when unset or blank.
pub fn env_string(name: &str, default: &str) -> String {
    env_optional_string(name).unwrap_or_else(|| default.to_string())
}

/// Trimmed value with any trailing `/` removed, or `default`.
pub fn env_url(name: &str, default: &str) -> String {
    env_optional_string(name)
        .map(|value| value.trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_string())
}

/// Trimmed value as a path, or `None` when unset or blank.
pub fn env_path(name: &str) -> Option<PathBuf> {
    env_optional_string(name).map(PathBuf::from)
}

/// Say once that `name` holds `value`, which is not the `expected` kind of
/// value, and that the reader falls back as if it were unset. Every reader
/// here does this rather than read a typo silently as its default (PA-15);
/// once per value, since some are read on every request.
pub fn warn_unreadable(name: &str, value: &str, expected: &str) {
    static WARNED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    let first = WARNED
        .get_or_init(Default::default)
        .lock()
        .map(|mut warned| warned.insert(format!("{name}={value}")))
        .unwrap_or(true);
    if first {
        tracing::warn!(name, value, expected, "an environment variable does not hold what it should; read as unset");
    }
}

/// `name`'s value through `parse`, or `None` when unset or blank. A value
/// `parse` refuses is warned about ([`warn_unreadable`]) and read as unset.
fn env_parsed<T>(name: &str, expected: &str, parse: impl FnOnce(&str) -> Option<T>) -> Option<T> {
    let value = env_optional_string(name)?;
    let parsed = parse(&value);
    if parsed.is_none() {
        warn_unreadable(name, &value, expected);
    }
    parsed
}

/// A boolean as the settings write it: `true` / `false`, `1` / `0`,
/// `yes` / `no`, `on` / `off`, trimmed, any case. `None` for anything else,
/// so the caller decides what a typo means instead of it silently reading as
/// false (PA-15).
pub fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Opt **in**: a switch that is off unless turned on. True only for `1` /
/// `true` / `yes` / `on`; unset, blank, or anything else — a typo
/// included — is off.
///
/// The two take no default: the default is what the kind of switch means.
/// An "opt-out read with default off" (any set value turns it on, even a
/// typo or a blank) once guarded the yt-dlp private-network check and the
/// chat trace log (AR-39).
pub fn env_opt_in(name: &str) -> bool {
    env_parsed(name, "true or false", parse_bool).unwrap_or(false)
}

/// Opt **out**: a switch that is on unless turned off. False only for `0` /
/// `false` / `no` / `off`; unset, blank, or anything else is on, so a typo
/// does not silently disable the feature.
pub fn env_opt_out(name: &str) -> bool {
    env_parsed(name, "true or false", parse_bool).unwrap_or(true)
}

pub fn env_u64(name: &str, default: u64) -> u64 {
    env_optional_u64(name).unwrap_or(default)
}

pub fn env_usize(name: &str, default: usize) -> usize {
    env_optional_usize(name).unwrap_or(default)
}

/// Like [`env_usize`] but rejects `0`, for counts where zero would mean
/// "never do the thing" and the caller has no such mode.
pub fn env_positive_usize(name: &str, default: usize) -> usize {
    env_parsed(name, "a whole number above 0", |value| value.parse::<usize>().ok().filter(|value| *value > 0))
        .unwrap_or(default)
}

/// Like [`env_u64`] but rejects `0`, for durations and limits where zero
/// would mean "immediately" or "never" and the caller has no such mode.
pub fn env_positive_u64(name: &str, default: u64) -> u64 {
    env_parsed(name, "a whole number above 0", |value| value.parse::<u64>().ok().filter(|value| *value > 0))
        .unwrap_or(default)
}

pub fn env_optional_f64(name: &str) -> Option<f64> {
    env_parsed(name, "a number", |value| value.parse::<f64>().ok())
}

pub fn env_optional_usize(name: &str) -> Option<usize> {
    env_parsed(name, "a whole number", |value| value.parse::<usize>().ok())
}

pub fn env_optional_u64(name: &str) -> Option<u64> {
    env_parsed(name, "a whole number", |value| value.parse::<u64>().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static GUARD: Mutex<()> = Mutex::new(());

    fn with_env_var(name: &str, value: Option<&str>, body: impl FnOnce()) {
        let _lock = GUARD.lock().unwrap_or_else(|error| error.into_inner());
        let previous = std::env::var(name).ok();
        set_for_test(name, value);
        body();
        set_for_test(name, previous.as_deref());
    }

    #[test]
    fn opt_in_and_opt_out_disagree_on_purpose() {
        // The distinction this module exists to make legible: a typo turns an
        // opt-in switch off and leaves an opt-out switch on.
        for unset_or_typo in [None, Some(""), Some("ture")] {
            with_env_var("AI_ROUTER_TEST_FLAG", unset_or_typo, || {
                assert!(!env_opt_in("AI_ROUTER_TEST_FLAG"), "{unset_or_typo:?}");
                assert!(env_opt_out("AI_ROUTER_TEST_FLAG"), "{unset_or_typo:?}");
            });
        }
        with_env_var("AI_ROUTER_TEST_FLAG", Some(" ON "), || {
            assert!(env_opt_in("AI_ROUTER_TEST_FLAG"));
        });
        with_env_var("AI_ROUTER_TEST_FLAG", Some("off"), || {
            assert!(!env_opt_out("AI_ROUTER_TEST_FLAG"));
        });
    }

    #[test]
    fn blank_counts_as_unset_and_values_are_trimmed() {
        with_env_var("AI_ROUTER_TEST_STR", Some("   "), || {
            assert_eq!(env_optional_string("AI_ROUTER_TEST_STR"), None);
            assert_eq!(env_string("AI_ROUTER_TEST_STR", "fallback"), "fallback");
        });
        with_env_var("AI_ROUTER_TEST_STR", Some("  http://x/  "), || {
            assert_eq!(env_url("AI_ROUTER_TEST_STR", "d"), "http://x");
        });
    }

    #[test]
    fn zero_is_a_value_for_usize_but_not_for_positive_usize() {
        with_env_var("AI_ROUTER_TEST_NUM", Some("0"), || {
            assert_eq!(env_usize("AI_ROUTER_TEST_NUM", 7), 0);
            assert_eq!(env_positive_usize("AI_ROUTER_TEST_NUM", 7), 7);
        });
        with_env_var("AI_ROUTER_TEST_NUM", Some("not a number"), || {
            assert_eq!(env_usize("AI_ROUTER_TEST_NUM", 7), 7);
            assert_eq!(env_u64("AI_ROUTER_TEST_NUM", 7), 7);
        });
    }

    /// The rule this module exists to enforce: nothing reads the environment
    /// at request/event time. Startup code may (it runs once, before anything
    /// is cached), and tests may save a value to restore it afterwards.
    #[test]
    fn nothing_outside_startup_calls_std_env_var() {
        // Startup-only: `main`, the bootstrap phase, the separate launcher
        // binaries, and this module itself. `Config::load_from_env` runs on
        // every resolve of the settings, so `common/config.rs` is not one.
        const STARTUP: &[&str] = &["src/main.rs", "src/bootstrap/", "src/bin/", "core/src/env.rs"];
        // Built at runtime so this test's own source does not match.
        let needles = [format!("std::env::{}(", "var"), format!("std::env::{}(", "var_os")];
        let mut hits = Vec::new();
        for (rel, path) in crate::source_scan::rust_sources() {
            if STARTUP.iter().any(|prefix| rel.starts_with(prefix)) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            // Tests read the old value only to put it back afterwards; they
            // set it through `set_for_test`, which drops the cache. `var_os`
            // too (PA-263): it is the same read, and was missed. Only the
            // test items are skipped: everything after a file's first test
            // module used to be.
            for (n, line) in crate::source_scan::production_lines(&text) {
                if needles.iter().any(|needle| line.contains(needle.as_str())) {
                    hits.push(format!("{rel}:{}", n + 1));
                }
            }
        }
        assert!(
            hits.is_empty(),
            "use crate::env instead of std::env::var in: {hits:?}"
        );
    }

    /// AR-39: the helpers are imported under their own names, so the same
    /// call means the same reading in every module.
    #[test]
    fn no_module_renames_an_env_helper() {
        let renamed = regex::Regex::new(r"\buse\s[^;]*common::env::[^;]*\bas\s+[a-z_]+\s*[,};]").unwrap();
        let mut hits = Vec::new();
        for (rel, path) in crate::source_scan::rust_sources() {
            let text = std::fs::read_to_string(&path).unwrap();
            let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if renamed.is_match(&joined) {
                hits.push(rel);
            }
        }
        assert!(hits.is_empty(), "import the env helpers under their own names in: {hits:?}");
    }

    #[test]
    fn a_value_is_read_from_the_environment_once() {
        with_env_var("AI_ROUTER_TEST_CACHED", Some("first"), || {
            assert_eq!(
                env_optional_string("AI_ROUTER_TEST_CACHED").as_deref(),
                Some("first")
            );
            // Changing the variable behind the cache's back is exactly what a
            // running process never does, and what tests must reset for.
            std::env::set_var("AI_ROUTER_TEST_CACHED", "second");
            assert_eq!(
                env_optional_string("AI_ROUTER_TEST_CACHED").as_deref(),
                Some("first")
            );
            reset_cache();
            assert_eq!(
                env_optional_string("AI_ROUTER_TEST_CACHED").as_deref(),
                Some("second")
            );
        });
    }
}
