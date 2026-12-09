//! What a chat call failed with: the line said of it, and whether the same
//! call asked again may pass (stream-whole-timeout-2026-12-09.md).
//!
//! A caller that tries a call again (a chat's step, at most a few times) needs
//! to tell a request the model's server refuses, which it refuses again, from a
//! connection that broke, which the next call may not meet. The line is for
//! the logs and the admin; the kind is what the caller acts on.

use reqwest::StatusCode;

/// Of what kind a chat call's failure is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatFailure {
    /// The request itself, or the row as it is set up: the model's server
    /// answered it with a refusal (a 4xx other than 408 and 429), or the row
    /// cannot take it. Asked again, it fails the same.
    Refused,
    /// The model's server said nothing for the call's idle limit
    /// ([`crate::http::INFERENCE_STREAM_IDLE`]). Asked again, it may hang as long.
    Silent,
    /// The rest: the server not reached, a 5xx, 408 or 429, a stream that broke
    /// off, an answer that could not be read. Asked again, it may pass.
    Broken,
}

/// A chat call's failure: [`ChatError::said`] for the logs, [`ChatError::failure`]
/// for the caller.
///
/// It reads as its line (`Deref<Target = str>`, `Display`) and turns into it
/// (`String::from`), so a caller that only says what went wrong says it as before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatError {
    pub said: String,
    pub failure: ChatFailure,
}

impl ChatError {
    pub fn refused(said: impl Into<String>) -> Self {
        Self { said: said.into(), failure: ChatFailure::Refused }
    }

    pub fn silent(said: impl Into<String>) -> Self {
        Self { said: said.into(), failure: ChatFailure::Silent }
    }

    pub fn broken(said: impl Into<String>) -> Self {
        Self { said: said.into(), failure: ChatFailure::Broken }
    }

    /// The server answered `status`, not a success.
    pub fn of_status(status: StatusCode, said: impl Into<String>) -> Self {
        Self { said: said.into(), failure: failure_of_status(status) }
    }
}

/// What a status that is not a success says of the request: a 4xx is the
/// request's, but a timeout of the request (408) and a limit of the rate (429)
/// are the server's at the time.
pub fn failure_of_status(status: StatusCode) -> ChatFailure {
    match status.as_u16() {
        408 | 429 => ChatFailure::Broken,
        400..=499 => ChatFailure::Refused,
        _ => ChatFailure::Broken,
    }
}

/// A line with nothing more known of it: may pass when asked again.
impl From<String> for ChatError {
    fn from(said: String) -> Self {
        Self::broken(said)
    }
}

impl From<ChatError> for String {
    fn from(error: ChatError) -> Self {
        error.said
    }
}

impl std::fmt::Display for ChatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.said)
    }
}

impl std::ops::Deref for ChatError {
    type Target = str;

    fn deref(&self) -> &str {
        &self.said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_says_whether_the_request_is_refused_again() {
        for (status, failure) in [
            (400, ChatFailure::Refused),
            (401, ChatFailure::Refused),
            (404, ChatFailure::Refused),
            (413, ChatFailure::Refused),
            (408, ChatFailure::Broken),
            (429, ChatFailure::Broken),
            (500, ChatFailure::Broken),
            (502, ChatFailure::Broken),
            (503, ChatFailure::Broken),
        ] {
            assert_eq!(failure_of_status(StatusCode::from_u16(status).unwrap()), failure, "{status}");
        }
    }

    #[test]
    fn it_reads_as_its_line() {
        let error = ChatError::refused("HTTP 400: Failed to load image");
        assert!(error.contains("Failed to load image"));
        assert_eq!(error.to_string(), "HTTP 400: Failed to load image");
        assert_eq!(String::from(error), "HTTP 400: Failed to load image");
        assert_eq!(ChatError::from("x".to_string()).failure, ChatFailure::Broken);
    }
}
