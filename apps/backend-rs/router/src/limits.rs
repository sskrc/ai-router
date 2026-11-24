//! What a token is held to while it calls the compatible API
//! (ai-router-2026-11-01.md sections 2 and 5): the number of requests it may
//! make in a minute, and how many it may have running at once in each class.
//! A request over either is refused with a 429 and a `Retry-After`; none of
//! them waits here, because what waits for a row waits in its queue
//! (`ai_router_core::llm_slots`), under a limit of its own.
//!
//! The counts are in the process: a restart forgets them, which only lets a
//! token start over.

use crate::policy::Policy;
use parking_lot::Mutex;
use ai_router_core::arbiter::gpu::LeaseClass;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

const MINUTE: Duration = Duration::from_secs(60);

/// Why a request was refused, and when to try again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    pub code: &'static str,
    pub retry_after_seconds: u64,
}

#[derive(Default)]
pub struct Limits {
    running: Mutex<HashMap<(String, LeaseClass), u32>>,
    /// The start of the token's current minute, and the requests in it.
    minutes: Mutex<HashMap<String, (Instant, u32)>>,
    /// The start of an address's current window of refused tokens, and how many were refused in it.
    auth_failures: Mutex<HashMap<std::net::IpAddr, (Instant, u32)>>,
}

/// How many requests with a token the router refuses an address may make in a minute before the
/// router stops looking at what that address sends, for the rest of the minute.
pub const AUTH_FAILURES_PER_MINUTE: u32 = 30;
/// How many addresses the refusals are kept for. Past it, the older half goes, so a flood of
/// addresses within a minute neither grows the table nor makes every refusal go through all of it
/// (issue-audit-fixes-2026-11-24.md).
const AUTH_FAILURES_KEPT: usize = 4096;

/// A running request of a token's class, given back when dropped (the
/// request ends, is cancelled, or fails).
pub struct Permit {
    limits: Arc<Limits>,
    key: (String, LeaseClass),
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut running = self.limits.running.lock();
        if let Some(count) = running.get_mut(&self.key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                running.remove(&self.key);
            }
        }
    }
}

impl Limits {
    /// Count a request of the token `token_id` (its `policy`) in `class`: refuse
    /// it over the minute's number, or over the class's running requests.
    pub fn admit(self: &Arc<Self>, token_id: &str, policy: &Policy, class: LeaseClass) -> Result<Permit, Refused> {
        self.count_in_minute(token_id, policy.rate_per_minute)?;
        let key = (token_id.to_string(), class);
        let mut running = self.running.lock();
        let count = running.entry(key.clone()).or_insert(0);
        if *count >= policy.concurrency.of(class) {
            let empty = *count == 0;
            if empty {
                running.remove(&key);
            }
            return Err(Refused { code: "too_many_running", retry_after_seconds: 1 });
        }
        *count += 1;
        Ok(Permit { limits: self.clone(), key })
    }

    /// Count a request that takes no class's place (a window asked for) against
    /// the token's minute.
    pub fn check_rate(&self, token_id: &str, limit: u32) -> Result<(), Refused> {
        self.count_in_minute(token_id, limit)
    }

    fn count_in_minute(&self, token_id: &str, limit: u32) -> Result<(), Refused> {
        let now = Instant::now();
        let mut minutes = self.minutes.lock();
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

    /// Whether `address` has used up its refused tokens of this minute: the seconds until its minute
    /// ends, when it has. The check comes before the token table is read, so a flood of tokens that
    /// are not tokens costs a lookup in this map and nothing of the database
    /// (ai-router-security-review-2026-11-01.md RS-13).
    pub fn auth_blocked(&self, address: std::net::IpAddr) -> Option<u64> {
        let now = Instant::now();
        let failures = self.auth_failures.lock();
        let (started, count) = failures.get(&address)?;
        let elapsed = now.duration_since(*started);
        (elapsed < MINUTE && *count >= AUTH_FAILURES_PER_MINUTE).then(|| MINUTE.saturating_sub(elapsed).as_secs_f64().ceil().max(1.0) as u64)
    }

    /// A request of `address` that the router refused for its token. How many this minute (the
    /// caller logs the first ones, not each of a flood).
    pub fn auth_failed(&self, address: std::net::IpAddr) -> u32 {
        let now = Instant::now();
        let mut failures = self.auth_failures.lock();
        if failures.len() >= AUTH_FAILURES_KEPT && !failures.contains_key(&address) {
            failures.retain(|_, (started, _)| now.duration_since(*started) < MINUTE);
            if failures.len() >= AUTH_FAILURES_KEPT / 2 {
                let mut starts: Vec<Instant> = failures.values().map(|(started, _)| *started).collect();
                let middle = starts.len() / 2;
                let cut = *starts.select_nth_unstable(middle).1;
                failures.retain(|_, (started, _)| *started > cut);
            }
        }
        let (started, count) = failures.entry(address).or_insert((now, 0));
        if now.duration_since(*started) >= MINUTE {
            (*started, *count) = (now, 0);
        }
        *count += 1;
        *count
    }

    /// How many requests of `class` the token has running.
    #[cfg(test)]
    pub fn running_of(&self, token_id: &str, class: LeaseClass) -> u32 {
        self.running.lock().get(&(token_id.to_string(), class)).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(json: &str) -> Policy {
        Policy::parse(json).unwrap()
    }

    /// The classes are counted apart; a permit given back makes room.
    #[test]
    fn running_requests_are_limited_per_class() {
        let limits = Arc::new(Limits::default());
        let policy = policy(r#"{"concurrency": {"interactive": 2, "user_job": 1, "batch": 1}}"#);
        let a = limits.admit("t1", &policy, LeaseClass::Interactive).unwrap();
        let _b = limits.admit("t1", &policy, LeaseClass::Interactive).unwrap();
        let refused = limits.admit("t1", &policy, LeaseClass::Interactive).err().unwrap();
        assert_eq!((refused.code, refused.retry_after_seconds), ("too_many_running", 1));
        assert!(limits.admit("t1", &policy, LeaseClass::UserJob).is_ok(), "another class has its own count");
        assert!(limits.admit("t2", &policy, LeaseClass::Interactive).is_ok(), "another token has its own count");
        drop(a);
        assert_eq!(limits.running_of("t1", LeaseClass::Interactive), 1);
        assert!(limits.admit("t1", &policy, LeaseClass::Interactive).is_ok(), "a request that ended makes room");
    }

    #[test]
    fn a_class_with_no_room_refuses_every_request() {
        let limits = Arc::new(Limits::default());
        let policy = policy(r#"{"concurrency": {"batch": 0}}"#);
        assert!(limits.admit("t1", &policy, LeaseClass::Batch).is_err());
        assert_eq!(limits.running_of("t1", LeaseClass::Batch), 0);
    }

    /// The minute's number: over it is refused until the minute is out.
    #[tokio::test(start_paused = true)]
    async fn requests_are_limited_per_minute() {
        let limits = Arc::new(Limits::default());
        let policy = policy(r#"{"rate_per_minute": 3, "concurrency": {"interactive": 100}}"#);
        for _ in 0..3 {
            limits.admit("t1", &policy, LeaseClass::Interactive).unwrap();
        }
        tokio::time::advance(Duration::from_secs(20)).await;
        let refused = limits.admit("t1", &policy, LeaseClass::Interactive).err().unwrap();
        assert_eq!((refused.code, refused.retry_after_seconds), ("rate_limited", 40));
        assert!(limits.admit("t2", &policy, LeaseClass::Interactive).is_ok());
        tokio::time::advance(Duration::from_secs(41)).await;
        assert!(limits.admit("t1", &policy, LeaseClass::Interactive).is_ok(), "a new minute");
    }

    /// Refusals from more addresses than are kept, within a minute: the table stays at most
    /// its size and the latest addresses are still counted (issue-audit-fixes-2026-11-24.md).
    #[tokio::test(start_paused = true)]
    async fn a_flood_of_addresses_does_not_grow_the_refusals_kept() {
        let limits = Limits::default();
        for n in 0..20_000u32 {
            limits.auth_failed(std::net::IpAddr::V4(std::net::Ipv4Addr::from(0x0a00_0000 + n)));
            tokio::time::advance(Duration::from_micros(1)).await;
        }
        assert!(limits.auth_failures.lock().len() <= AUTH_FAILURES_KEPT, "{}", limits.auth_failures.lock().len());
        let last = std::net::IpAddr::V4(std::net::Ipv4Addr::from(0x0a00_0000 + 19_999));
        assert_eq!(limits.auth_failed(last), 2, "the latest address is still counted");
        for _ in 0..AUTH_FAILURES_PER_MINUTE {
            limits.auth_failed(last);
        }
        assert!(limits.auth_blocked(last).is_some());
    }
}
