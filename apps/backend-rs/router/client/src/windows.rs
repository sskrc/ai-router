//! The windows (ai-router-2026-11-01.md section 4): the permission to send a
//! background (`batch`) call, which a caller with a list of work asks for with
//! the size of its demand, and works under with `X-AI-Window`.
//!
//! The caller keeps its list; the router keeps the demand as numbers and the
//! window it gave. A window lapses when it is not renewed, so a caller that
//! dies leaves nothing behind.

use crate::client::{RouterClient, CONTROL_TIMEOUT};
use crate::error::Result;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

/// What the caller has waiting: the router decides which model to load next
/// from it, so it is told the sizes and nothing of what the work is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Demand {
    /// How many are still to send.
    pub pending: u64,
    /// How long the oldest of them has waited.
    pub oldest_age_seconds: u64,
}

/// What a window is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowWork {
    /// An LLM, by a row's id or a bundle's name.
    Model(String),
    /// A row of any service, by its id.
    Row(String),
}

/// A window the router gave.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Window {
    pub window_id: String,
    /// The row it holds.
    pub row: String,
    /// How many calls may run under it at once.
    pub max_in_flight: usize,
    /// How long it lasts without a renewal.
    pub lease_seconds: u64,
}

/// What a renewal says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Renew {
    /// Go on.
    Ok,
    /// Finish the calls running, send no more, give the window back.
    Yield,
}

/// Why the router asks for a window back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YieldReason {
    /// A chat or a job a user waits for needs the group.
    Urgent,
    /// The demand ran out.
    Drained,
    /// The window held the group for as long as it may, and another model waits.
    OtherModel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Renewal {
    pub state: Renew,
    #[serde(default)]
    pub reason: Option<YieldReason>,
    pub max_in_flight: usize,
    pub expires_in_seconds: u64,
}

/// The longest the router waits for a window to be free, and so the longest
/// `wait` of [`RouterClient::open_window`].
pub const MAX_WAIT_SECONDS: u64 = 20;

impl RouterClient {
    /// Ask for a window for `work` and wait up to `wait` (at most
    /// [`MAX_WAIT_SECONDS`]) for its turn. None: none was free in time, ask again.
    pub async fn open_window(&self, work: &WindowWork, demand: Demand, wait: Duration) -> Result<Option<Window>> {
        let wait_seconds = wait.as_secs().min(MAX_WAIT_SECONDS);
        let work = match work {
            WindowWork::Model(model) => json!({"model": model}),
            WindowWork::Row(row) => json!({"row": row}),
        };
        let body = json!({"work": work, "pending": demand.pending, "oldest_age_seconds": demand.oldest_age_seconds, "wait_seconds": wait_seconds});
        let request = self.request(Method::POST, "/v1/windows").json(&body);
        // The router holds the request for `wait`; the call is let wait a little longer.
        let response = self.send(request, Duration::from_secs(wait_seconds) + CONTROL_TIMEOUT).await?;
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        self.json(response).await.map(Some)
    }

    /// Renew the window `id`, with the demand as it is now. None: the router has no
    /// such window (it lapsed, or was given back): stop as for a `yield`.
    pub async fn renew_window(&self, id: &str, demand: Option<Demand>) -> Result<Option<Renewal>> {
        let mut request = self.request(Method::POST, &format!("/v1/windows/{id}/renew"));
        if let Some(demand) = demand {
            request = request.json(&demand);
        }
        match self.call(request, CONTROL_TIMEOUT).await {
            Ok(renewal) => Ok(Some(renewal)),
            Err(error) if error.code() == Some("window_not_found") => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Give the window `id` back. One the router does not have is given back too.
    pub async fn close_window(&self, id: &str) -> Result<()> {
        self.send(self.request(Method::DELETE, &format!("/v1/windows/{id}")), CONTROL_TIMEOUT).await.map(|_| ())
    }
}
