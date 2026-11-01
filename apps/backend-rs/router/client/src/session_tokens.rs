//! The short tokens (ai-router-2026-11-01.md section 5): what an app gives its
//! screen in place of its own token. One end user, a period, a policy narrowed.

use crate::client::{RouterClient, CONTROL_TIMEOUT};
use crate::error::Result;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The token a screen is to be given.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SessionTokenRequest {
    /// The app's own word for the user: the files and the cards of the turn are theirs.
    pub end_user: String,
    /// 1 to 86400 seconds; none is an hour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u64>,
    /// Where it is narrower than the app's token (`docs/ai-router.md`, the table of `narrow`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub narrow: Option<Value>,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct SessionToken {
    /// `airs_...`: for the screen, and not kept.
    pub token: String,
    pub end_user: String,
    /// Seconds since the epoch.
    pub expires_at: i64,
    pub ttl_seconds: u64,
}

impl std::fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionToken").field("token", &"<hidden>").field("end_user", &self.end_user).field("expires_at", &self.expires_at).finish()
    }
}

impl RouterClient {
    pub async fn create_session_token(&self, request: &SessionTokenRequest) -> Result<SessionToken> {
        self.call(self.request(Method::POST, "/v1/session-tokens").json(request), CONTROL_TIMEOUT).await
    }
}
