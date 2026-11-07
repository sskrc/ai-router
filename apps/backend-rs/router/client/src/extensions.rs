//! The extensions of AI-Router's compatible API (`POST /v1/messages`,
//! `POST /v1/chat/completions`) and the class of every call: what a caller that
//! relays many users' conversations through one token adds to a request, what
//! the answer says back, and the wait it is told of (`docs/ai-router.md`,
//! "拡張の見出し"; chat-product-split-r-2026-11-07.md). The spellings are here,
//! once. A chat server sends its messages through its own wire (`llm-wire`,
//! which names none of them: chat-product-split-l2a-2026-11-08.md) and takes
//! the headers, and the reading of what comes back, from here.

use ai_contract::lease::LeaseClass;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;

/// The class a call is served in ([`class_name`]). None: the token's default.
pub const PRIORITY: &str = "x-ai-priority";
/// The window a `batch` call works under (`windows`).
pub const WINDOW: &str = "x-ai-window";
/// Who a request is for, among the users one token relays. ASCII only: a name
/// in any script goes in the body (Anthropic's `metadata.user_id`, OpenAI's
/// `user`), which AI-Router reads as the same name.
pub const END_USER: &str = "x-ai-end-user";
/// The row a request would like: the one that answered before ([`ROW`]).
pub const PREFER_ROW: &str = "x-ai-prefer-row";
/// `1`: a streamed request is told of its wait for a slot ([`WAIT_EVENT`]).
pub const WAIT_EVENTS: &str = "x-ai-wait-events";
/// The answer's: the row that answered.
pub const ROW: &str = "x-ai-row";
/// The answer's: the class it was served in.
pub const CLASS: &str = "x-ai-class";
/// The answer's: the fields of the request that were read and left out, named
/// as a comma-separated list.
pub const IGNORED: &str = "x-ai-ignored";
/// The event (Anthropic's form) and the comment (OpenAI's) that tells a wait,
/// before the answer's first piece ([`Wait`]).
pub const WAIT_EVENT: &str = "ai_router_wait";

/// A class as [`PRIORITY`] and a job's `priority` take it.
pub fn class_name(class: LeaseClass) -> &'static str {
    match class {
        LeaseClass::Interactive => "interactive",
        LeaseClass::UserJob => "user_job",
        LeaseClass::Batch => "batch",
    }
}

/// A class as a caller spells it: [`class_name`]'s names, in any case, with
/// `-` for `_` (`user-job`). None for any other text.
pub fn class_of(text: &str) -> Option<LeaseClass> {
    match text.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "interactive" => Some(LeaseClass::Interactive),
        "user_job" => Some(LeaseClass::UserJob),
        "batch" => Some(LeaseClass::Batch),
        _ => None,
    }
}

/// What a call to the compatible API asks of the extensions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extensions {
    /// [`PRIORITY`].
    pub class: Option<LeaseClass>,
    /// [`PREFER_ROW`]: a row's id, as an answer's [`ROW`] said it.
    pub prefer_row: Option<String>,
    /// [`WAIT_EVENTS`]: a streamed request is told of its wait.
    pub wait_events: bool,
}

impl Extensions {
    /// The headers that ask it. A row AI-Router could not read from a header
    /// (blank, or not visible ASCII, which it refuses with
    /// `400 invalid_prefer_row`) is not named. A request to a bundle that names
    /// no row goes to the row AI-Router remembers for the token's user in that
    /// bundle when it is free, and the thoughts sent back stay when that row
    /// takes it; one that names a row AI-Router does not know (not in the
    /// bundle, not the token's) goes where the bundle chooses, and the thoughts
    /// sent back are always left out (`docs/ai-router.md`, "拡張の見出し").
    pub fn headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(class) = self.class {
            headers.insert(HeaderName::from_static(PRIORITY), HeaderValue::from_static(class_name(class)));
        }
        let row = self.prefer_row.as_deref().map(str::trim).filter(|row| !row.is_empty());
        if let Some(row) = row.and_then(|row| HeaderValue::from_str(row).ok()).filter(|row| row.to_str().is_ok()) {
            headers.insert(HeaderName::from_static(PREFER_ROW), row);
        }
        if self.wait_events {
            headers.insert(HeaderName::from_static(WAIT_EVENTS), HeaderValue::from_static("1"));
        }
        headers
    }
}

/// The row that answered ([`ROW`]), when the answer says.
pub fn answered_row(headers: &HeaderMap) -> Option<String> {
    headers.get(ROW).and_then(|value| value.to_str().ok()).map(str::trim).filter(|row| !row.is_empty()).map(str::to_string)
}

/// A wait for a slot that AI-Router tells of ([`WAIT_EVENT`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait {
    /// How many calls get a slot first (`0`: this one is next).
    pub ahead: u64,
    /// The call has its slot: the answer comes next.
    pub done: bool,
}

impl Wait {
    /// The wait an event of the stream tells of (its JSON:
    /// `{"type": "ai_router_wait", "ahead": 2, "done": false}`); none for any
    /// other event.
    pub fn of(event: &Value) -> Option<Self> {
        (event.get("type").and_then(Value::as_str) == Some(WAIT_EVENT)).then(|| Self {
            ahead: event.get("ahead").and_then(Value::as_u64).unwrap_or(0),
            done: event.get("done").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_call_asks_for_its_class_its_row_and_its_waits() {
        let asked = Extensions { class: Some(LeaseClass::UserJob), prefer_row: Some(" gemma-b ".to_string()), wait_events: true }.headers();
        assert_eq!((&asked[PRIORITY], &asked[PREFER_ROW], &asked[WAIT_EVENTS]), (&HeaderValue::from_static("user_job"), &HeaderValue::from_static("gemma-b"), &HeaderValue::from_static("1")));
        assert!(Extensions::default().headers().is_empty(), "nothing asked, nothing sent");
        // A row AI-Router could not read is not named, and the rest still go.
        for row in ["", "  ", "行", "a\nb"] {
            let asked = Extensions { class: Some(LeaseClass::Interactive), prefer_row: Some(row.to_string()), wait_events: false }.headers();
            assert!(asked.get(PREFER_ROW).is_none(), "{row:?}");
            assert_eq!(asked[PRIORITY], "interactive");
        }
        assert_eq!([LeaseClass::Interactive, LeaseClass::UserJob, LeaseClass::Batch].map(class_name), ["interactive", "user_job", "batch"]);
        for class in [LeaseClass::Interactive, LeaseClass::UserJob, LeaseClass::Batch] {
            assert_eq!(class_of(class_name(class)), Some(class));
        }
        assert_eq!((class_of(" User-Job "), class_of("urgent"), class_of("")), (Some(LeaseClass::UserJob), None, None));
    }

    #[test]
    fn an_answer_says_its_row_and_a_stream_its_waits() {
        let mut headers = HeaderMap::new();
        assert_eq!(answered_row(&headers), None);
        headers.insert(ROW, HeaderValue::from_static(" gemma-a "));
        assert_eq!(answered_row(&headers).as_deref(), Some("gemma-a"));
        headers.insert(ROW, HeaderValue::from_static(" "));
        assert_eq!(answered_row(&headers), None);

        assert_eq!(Wait::of(&json!({"type": "ai_router_wait", "ahead": 2, "done": false})), Some(Wait { ahead: 2, done: false }));
        assert_eq!(Wait::of(&json!({"type": "ai_router_wait", "ahead": 0, "done": true})), Some(Wait { ahead: 0, done: true }));
        assert_eq!(Wait::of(&json!({"type": "message_start", "message": {}})), None);
    }
}
