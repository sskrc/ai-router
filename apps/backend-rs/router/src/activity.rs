//! What the router remembers of the calls it answered, for the admin's screen of the latest requests
//! (admin-ui-usability-2026-11-20.md A1, J6): a ring of the latest 1,000, and when each token last called.
//!
//! It is in memory and a restart empties it. It holds who asked, which route, which row and model served it, how it
//! ended and how long it took: never the body of a call, a file or a text (router-holds-no-files-2026-11-20.md J1).
//! Nothing is written to `router.db` per request.

use axum::http::StatusCode;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};

/// How many calls the ring keeps.
pub const RING: usize = 1000;
/// The most a query returns.
pub const QUERY_MAX: usize = 500;

/// A response's note of which row served it, put on it by the handler that knows (`Call::answer`, the chat and the
/// jobs): read by the layer that records the call, and not sent.
#[derive(Debug, Clone)]
pub struct Served {
    pub row_id: String,
    pub model: Option<String>,
    /// How long the call waited for its row's turn, when the handler measured it.
    pub waited_ms: Option<u64>,
}

/// A response's note of the error it is (`ApiError`): the code and a message, put on it for the layer that records
/// the call.
#[derive(Debug, Clone)]
pub struct Failed {
    pub code: String,
    pub message: String,
}

/// One call answered.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    /// Milliseconds since the epoch.
    pub at: i64,
    pub token_name: Option<String>,
    pub route: String,
    pub row_id: Option<String>,
    pub model: Option<String>,
    pub status: u16,
    /// From the request's arrival to the answer's head (a stream's head comes first).
    pub took_ms: u64,
    pub waited_ms: Option<u64>,
    pub error: Option<ErrorNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ErrorNote {
    pub code: String,
    pub message: String,
}

/// What `GET /admin/activity` filters by.
#[derive(Debug, Default)]
pub struct Query {
    pub limit: usize,
    pub failed: bool,
    pub row_id: Option<String>,
    pub token: Option<String>,
}

#[derive(Default)]
pub struct Activity {
    ring: Mutex<VecDeque<Entry>>,
    last_used: Mutex<HashMap<String, i64>>,
}

/// Whether a call of this route is one the screen of the latest requests shows: the AI calls, not the reading of what
/// the router can do or the keeping of a window.
pub fn is_recorded(method: &axum::http::Method, route: &str) -> bool {
    if !route.starts_with("/v1/") {
        return false;
    }
    if method == axum::http::Method::GET {
        return false;
    }
    !route.starts_with("/v1/windows")
}

/// The note of a call that ended `status` with no error of the router's own: an engine's refusal passed on, or a
/// status that is no success.
pub fn status_note(status: StatusCode) -> Option<ErrorNote> {
    (status.as_u16() >= 400).then(|| ErrorNote { code: format!("http_{}", status.as_u16()), message: status.canonical_reason().unwrap_or_default().to_string() })
}

impl Activity {
    pub fn record(&self, entry: Entry) {
        let mut ring = self.ring.lock();
        if ring.len() >= RING {
            ring.pop_front();
        }
        ring.push_back(entry);
    }

    /// The token called now.
    pub fn touch(&self, token_id: &str, at: i64) {
        self.last_used.lock().insert(token_id.to_string(), at);
    }

    /// When the token last called, since the router started.
    pub fn last_used(&self, token_id: &str) -> Option<i64> {
        self.last_used.lock().get(token_id).copied()
    }

    /// The latest calls that match, newest first.
    pub fn entries(&self, query: &Query) -> Vec<Entry> {
        let limit = query.limit.clamp(1, QUERY_MAX);
        self.ring
            .lock()
            .iter()
            .rev()
            .filter(|entry| !query.failed || entry.status >= 400 || entry.error.is_some())
            .filter(|entry| query.row_id.as_deref().is_none_or(|row| entry.row_id.as_deref() == Some(row)))
            .filter(|entry| query.token.as_deref().is_none_or(|token| entry.token_name.as_deref() == Some(token)))
            .take(limit)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(at: i64, token: &str, status: u16, row: Option<&str>) -> Entry {
        Entry { at, token_name: Some(token.to_string()), route: "/v1/chat/completions".to_string(), row_id: row.map(str::to_string), model: None, status, took_ms: 5, waited_ms: None, error: None }
    }

    #[test]
    fn the_ring_keeps_the_latest_and_answers_newest_first_with_its_filters() {
        let activity = Activity::default();
        for at in 0..(RING as i64 + 5) {
            activity.record(entry(at, if at % 2 == 0 { "app" } else { "index" }, if at % 10 == 0 { 502 } else { 200 }, Some(if at % 3 == 0 { "a" } else { "b" })));
        }
        let all = activity.entries(&Query { limit: 10_000, ..Default::default() });
        assert_eq!((all.len(), all[0].at, all.last().unwrap().at), (QUERY_MAX, RING as i64 + 4, RING as i64 + 4 - QUERY_MAX as i64 + 1));
        let failed = activity.entries(&Query { limit: 3, failed: true, ..Default::default() });
        assert_eq!(failed.iter().map(|entry| entry.at).collect::<Vec<_>>(), [1000, 990, 980]);
        let mine = activity.entries(&Query { limit: 5, token: Some("index".to_string()), row_id: Some("a".to_string()), ..Default::default() });
        assert!(mine.iter().all(|entry| entry.token_name.as_deref() == Some("index") && entry.row_id.as_deref() == Some("a")) && !mine.is_empty());
        // Nothing older than the ring is there.
        assert!(activity.entries(&Query { limit: 500, ..Default::default() }).iter().all(|entry| entry.at >= 5));
    }

    #[test]
    fn a_token_is_noted_when_it_calls() {
        let activity = Activity::default();
        assert_eq!(activity.last_used("t1"), None);
        activity.touch("t1", 7);
        activity.touch("t1", 9);
        assert_eq!((activity.last_used("t1"), activity.last_used("t2")), (Some(9), None));
    }

    #[test]
    fn only_the_ai_calls_are_recorded() {
        use axum::http::Method;
        assert!(is_recorded(&Method::POST, "/v1/chat/completions") && is_recorded(&Method::POST, "/v1/jobs"));
        assert!(!is_recorded(&Method::GET, "/v1/capabilities") && !is_recorded(&Method::POST, "/v1/windows") && !is_recorded(&Method::POST, "/admin/tokens"));
    }
}
