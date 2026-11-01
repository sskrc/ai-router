//! What a call to the router can fail with.

use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// Why a call did not give its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The router did not answer: the connection, the name, the time. An app
    /// takes it as "the AI features are away" and goes on with its own.
    Unreachable(String),
    /// The router answered with an error. `code` is the router's own (`window_required`,
    /// `model_down`, `files_full`, ...; `invalid_token` for a token it does not know), the
    /// thing to decide by; empty for an answer that was not the router's error shape.
    Status { status: u16, code: String, retry_after_seconds: Option<u64> },
    /// The router answered, but not with what this client reads: a version that
    /// does not match, or something in between (a proxy's page).
    Unreadable(String),
}

impl Error {
    /// The router's code of the error, when it gave one.
    pub fn code(&self) -> Option<&str> {
        match self {
            Error::Status { code, .. } if !code.is_empty() => Some(code),
            _ => None,
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Error::Status { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Whether the router could not be reached at all (not: it said no).
    pub fn is_unreachable(&self) -> bool {
        matches!(self, Error::Unreachable(_))
    }

    /// Whether the token is not one the router knows (a wrong, an unset or a revoked one).
    pub fn is_invalid_token(&self) -> bool {
        self.status() == Some(401)
    }

    /// Whether it is worth asking again later: the router is away or busy
    /// (`429`, `503`, `502`), not the request that is wrong.
    pub fn is_temporary(&self) -> bool {
        match self {
            Error::Unreachable(_) => true,
            Error::Status { status, .. } => matches!(status, 429 | 502 | 503 | 504),
            Error::Unreadable(_) => false,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unreachable(error) => write!(f, "AI-Router did not answer: {error}"),
            Error::Status { status, code, .. } if code.is_empty() => write!(f, "AI-Router answered HTTP {status}"),
            Error::Status { status, code, .. } => write!(f, "AI-Router answered HTTP {status} ({code})"),
            Error::Unreadable(error) => write!(f, "AI-Router's answer could not be read: {error}"),
        }
    }
}

impl std::error::Error for Error {}

/// The code in an error body (`{"error": {"code": "..."}}`), when it has one.
pub(crate) fn code_of(body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|value| value.pointer("/error/code").and_then(|code| code.as_str()).map(str::to_string))
        .unwrap_or_default()
}
