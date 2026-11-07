//! How a tool call failed, as the model and the loop are told.

/// Why a tool call failed, and whether the same call could succeed if tried
/// again (AR-8). The model is told `retryable`; a call that cannot succeed
/// as it is (no permission, a switch that is off, a file that is not text, a
/// limit, the loop guard) says so, and the loop does not wait for a retry.
/// It used to be decided from the wording of the message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolError {
    pub message: String,
    pub kind: Failure,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Failure {
    /// Other arguments or another tool may do it.
    #[default]
    Retryable,
    /// The same call will meet it again.
    Final,
    /// The loop guard's refusal of a call that keeps failing
    /// (`RepeatGuard`): final, and not a failure of its own to remember.
    Repeated,
}

impl ToolError {
    /// A failure that the same call will meet again.
    pub fn final_error(message: impl Into<String>) -> Self {
        Self { message: message.into(), kind: Failure::Final }
    }

    pub fn repeated(message: String) -> Self {
        Self { message, kind: Failure::Repeated }
    }
}

impl From<String> for ToolError {
    fn from(message: String) -> Self {
        Self { message, kind: Failure::Retryable }
    }
}

impl From<&str> for ToolError {
    fn from(message: &str) -> Self {
        Self::from(message.to_string())
    }
}

/// A failure reads as its message (`error.contains(..)`).
impl std::ops::Deref for ToolError {
    type Target = str;

    fn deref(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
