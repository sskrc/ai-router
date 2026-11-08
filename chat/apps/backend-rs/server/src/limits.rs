//! What a token is held to (chat-product-split-2026-11-07.md section 3): the
//! number of turns it may start in a minute, and, before any token is looked
//! at, how many refused tokens an address may send.
//!
//! How many calls of the model run at once is AI-Router's to hold, by the
//! AI-Router token bound to the chat token (its `concurrency`); how many turns
//! the machine runs at once is `[turns] max_running`.
//!
//! The counts are in the process: a restart forgets them, which only lets a
//! token start over.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::time::Duration;
use tokio::time::Instant;

const MINUTE: Duration = Duration::from_secs(60);

/// How many requests with a token the server refuses an address may make in a minute before the
/// server stops looking at what that address sends, for the rest of the minute (RS-13).
pub const AUTH_FAILURES_PER_MINUTE: u32 = 30;

/// Why a request was refused, and when to try again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    pub code: &'static str,
    pub retry_after_seconds: u64,
}

/// The start of each token's current minute, and what it counted in it.
type Minutes = Mutex<HashMap<String, (Instant, u32)>>;

#[derive(Default)]
pub struct Limits {
    /// The turns of each token's minute: a short token's are its token's.
    minutes: Minutes,
    /// The short tokens each token made in its minute, apart from its turns.
    short_tokens: Minutes,
    /// The start of an address's current window of refused tokens, and how many were refused in it.
    auth_failures: Mutex<HashMap<std::net::IpAddr, (Instant, u32)>>,
}

/// Count one of the token `token_id`'s in its current minute of `minutes`,
/// unless it has `limit` in it already.
fn count_in_minute(minutes: &Minutes, token_id: &str, limit: u32) -> Result<(), Refused> {
    let now = Instant::now();
    let mut minutes = minutes.lock();
    if minutes.len() > 4096 {
        minutes.retain(|_, (started, _)| now.duration_since(*started) < MINUTE);
    }
    let (started, count) = minutes.entry(token_id.to_string()).or_insert((now, 0));
    if now.duration_since(*started) >= MINUTE {
        (*started, *count) = (now, 0);
    }
    if *count >= limit {
        let left = MINUTE.saturating_sub(now.duration_since(*started));
        return Err(Refused { code: "rate_limited", retry_after_seconds: left.as_secs_f64().ceil().max(1.0) as u64 });
    }
    *count += 1;
    Ok(())
}

impl Limits {
    /// Count a turn of the token `token_id` against its minute (`rate_per_minute`).
    /// A short token's turn is counted as its token's: the token's id is the one given.
    pub fn admit(&self, token_id: &str, limit: u32) -> Result<(), Refused> {
        count_in_minute(&self.minutes, token_id, limit)
    }

    /// Give back a turn of the token `token_id` counted in its minute that did not
    /// start for the machine's reason (AI-Router not heard): it is not the token's.
    pub fn give_back(&self, token_id: &str) {
        if let Some((_, count)) = self.minutes.lock().get_mut(token_id) {
            *count = count.saturating_sub(1);
        }
    }

    /// Count a short token the token `token_id` makes against a minute of its own,
    /// of as many as its turns (`rate_per_minute`): an app makes a short token for
    /// a user now and then, and a flood of names is not let fill the table of them.
    pub fn admit_short_token(&self, token_id: &str, limit: u32) -> Result<(), Refused> {
        count_in_minute(&self.short_tokens, token_id, limit)
    }

    /// Whether `address` has used up its refused tokens of this minute: the seconds until its minute
    /// ends, when it has. The check comes before the token table is read, so a flood of tokens that
    /// are not tokens costs a lookup in this map and nothing of the database.
    pub fn auth_blocked(&self, address: std::net::IpAddr) -> Option<u64> {
        let now = Instant::now();
        let failures = self.auth_failures.lock();
        let (started, count) = failures.get(&address)?;
        let elapsed = now.duration_since(*started);
        (elapsed < MINUTE && *count >= AUTH_FAILURES_PER_MINUTE).then(|| MINUTE.saturating_sub(elapsed).as_secs_f64().ceil().max(1.0) as u64)
    }

    /// A request of `address` that the server refused for its token. How many this minute (the
    /// caller logs the first ones, not each of a flood).
    pub fn auth_failed(&self, address: std::net::IpAddr) -> u32 {
        let now = Instant::now();
        let mut failures = self.auth_failures.lock();
        if failures.len() > 4096 {
            failures.retain(|_, (started, _)| now.duration_since(*started) < MINUTE);
        }
        let (started, count) = failures.entry(address).or_insert((now, 0));
        if now.duration_since(*started) >= MINUTE {
            (*started, *count) = (now, 0);
        }
        *count += 1;
        *count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The minute's number: over it is refused until the minute is out.
    #[tokio::test(start_paused = true)]
    async fn turns_are_limited_per_minute() {
        let limits = Limits::default();
        for _ in 0..3 {
            limits.admit("t1", 3).unwrap();
        }
        tokio::time::advance(Duration::from_secs(20)).await;
        let refused = limits.admit("t1", 3).err().unwrap();
        assert_eq!((refused.code, refused.retry_after_seconds), ("rate_limited", 40));
        assert!(limits.admit("t2", 3).is_ok(), "another token has its own minute");
        tokio::time::advance(Duration::from_secs(41)).await;
        assert!(limits.admit("t1", 3).is_ok(), "a new minute");
    }

    /// An address is throttled once it has had its tokens refused too often, for the rest of its minute.
    #[tokio::test(start_paused = true)]
    async fn an_address_refused_too_often_waits_for_its_minute() {
        let limits = Limits::default();
        let address: std::net::IpAddr = "203.0.113.9".parse().unwrap();
        for at in 1..=AUTH_FAILURES_PER_MINUTE {
            assert_eq!(limits.auth_blocked(address), None);
            assert_eq!(limits.auth_failed(address), at);
        }
        tokio::time::advance(Duration::from_secs(10)).await;
        assert_eq!(limits.auth_blocked(address), Some(50));
        assert_eq!(limits.auth_blocked("203.0.113.10".parse().unwrap()), None, "another address is as it was");
        tokio::time::advance(Duration::from_secs(51)).await;
        assert_eq!(limits.auth_blocked(address), None, "a new minute");
    }
}
