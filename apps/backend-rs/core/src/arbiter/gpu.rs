//! The GPU groups: who holds each, who waits for it, and the chat's claim to
//! go first.
//!
//! A group is one physical device. Work that loads a model onto it (a stage
//! batch, the upscaler, the chat's transcription tool) holds it exclusively:
//! one holder at a time, the waiters served by class (interactive, then a
//! job a user waits for, then batch work) and in arrival order within one.
//! Light use beside a model (an NVENC encode) is shared: counted, never
//! waiting. A chat turn does not hold the group; it claims it, and while a
//! claim is live no exclusive hold is granted, and the holder pauses at its
//! next item, marked as yielded, so the chat's model gets the device.
//!
//! Beside the holds, the group keeps the table of the models it has loaded
//! and who uses them ([`super::models`]).

use super::models::{ModelSnapshot, ModelTable};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// Who is asking, most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LeaseClass {
    /// A chat turn, or a tool the turn runs.
    Interactive,
    /// A job a user started and waits for: an upscale, a conversion.
    UserJob,
    /// Indexing.
    Batch,
}

#[derive(Debug, Clone)]
struct Hold {
    holder: String,
    class: LeaseClass,
    /// When a hold of another process lapses without a renewal; `None` for
    /// one of this process, given back when its guard drops.
    expires: Option<Instant>,
    /// Paused for a chat claim: the hold stays, the device is free.
    yielded: bool,
}

#[derive(Debug, Default)]
struct Group {
    exclusive: Option<Hold>,
    shared: HashMap<String, usize>,
    /// The live chat claims, by holder, and when each lapses.
    interactive: HashMap<String, Instant>,
    /// The exclusive requests waiting: (class, arrival, holder).
    waiting: Vec<(LeaseClass, u64, String)>,
}

impl Group {
    /// Drops what has lapsed; whether anything did.
    fn prune(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if self.exclusive.as_ref().is_some_and(|hold| hold.expires.is_some_and(|at| at <= now)) {
            self.exclusive = None;
            changed = true;
        }
        let claims = self.interactive.len();
        self.interactive.retain(|_, until| *until > now);
        changed || self.interactive.len() != claims
    }

    fn claimed(&self) -> bool {
        !self.interactive.is_empty()
    }

    /// Whether `holder` (of `class`, arrived as `seq`) may hold the group
    /// now: it holds it already, or nobody does, no chat claim is live, and
    /// no request ahead of it waits.
    fn grantable(&self, holder: &str, class: LeaseClass, seq: u64) -> bool {
        match &self.exclusive {
            Some(hold) => hold.holder == holder,
            None => {
                !self.claimed()
                    && !self.waiting.iter().any(|(other, other_seq, other_holder)| {
                        other_holder != holder && (*other, *other_seq) < (class, seq)
                    })
            }
        }
    }

    fn free(&self) -> bool {
        self.exclusive.is_none() && !self.claimed()
    }

    /// Whether a holder is on the device now (not paused for a chat).
    fn busy(&self) -> bool {
        self.exclusive.as_ref().is_some_and(|hold| !hold.yielded)
    }

    fn forget_waiter(&mut self, seq: u64) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|(_, waiting, _)| *waiting != seq);
        self.waiting.len() != before
    }
}

/// How often a wait looks again with nothing to wake it: a hold or a claim
/// lapsing is not signalled.
const RECHECK: Duration = Duration::from_secs(5);

/// The chat's claims, and the policy they answer to.
pub struct GpuGroups {
    groups: Mutex<HashMap<String, Group>>,
    changed: Notify,
    next_seq: AtomicU64,
    policy: InteractivePolicy,
    /// The models each group has loaded (`use_model`).
    pub(super) models: ModelTable,
}

impl Default for GpuGroups {
    fn default() -> Self {
        Self {
            groups: Mutex::new(HashMap::new()),
            changed: Notify::new(),
            next_seq: AtomicU64::new(0),
            policy: InteractivePolicy::default(),
            models: ModelTable::default(),
        }
    }
}

/// An exclusive hold of this process's, given back when dropped.
pub struct GpuHold<'a> {
    groups: &'a GpuGroups,
    pub group: String,
    holder: String,
}

impl Drop for GpuHold<'_> {
    fn drop(&mut self) {
        self.groups.release(&self.group, &self.holder);
    }
}

/// A shared use (an NVENC encode), counted until dropped.
pub struct SharedUse<'a> {
    groups: &'a GpuGroups,
    group: String,
    holder: String,
}

impl Drop for SharedUse<'_> {
    fn drop(&mut self) {
        let mut groups = self.groups.groups.lock();
        if let Some(group) = groups.get_mut(&self.group) {
            if let Some(count) = group.shared.get_mut(&self.holder) {
                *count -= 1;
                if *count == 0 {
                    group.shared.remove(&self.holder);
                }
            }
        }
    }
}

/// A request's places in the groups' queues, left when it ends however it
/// ends (granted, timed out, or dropped with the connection that asked).
struct Waiting<'a> {
    groups: &'a GpuGroups,
    names: Vec<String>,
    seq: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut left = false;
        {
            let mut groups = self.groups.groups.lock();
            for name in &self.names {
                if let Some(group) = groups.get_mut(name) {
                    left |= group.forget_waiter(self.seq);
                }
            }
        }
        if left {
            // A request behind this one may be first now.
            self.groups.changed.notify_waiters();
        }
    }
}

impl GpuGroups {
    /// Runs `look` until it answers, or until `wait` has passed (its last
    /// look is told so), waking on every change and every [`RECHECK`].
    async fn wait_for<T>(&self, wait: Duration, mut look: impl FnMut(&mut HashMap<String, Group>, Instant, bool) -> Option<T>) -> T {
        let deadline = Instant::now() + wait;
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let now = Instant::now();
            let last = now >= deadline;
            let (answer, lapsed) = {
                let mut groups = self.groups.lock();
                let lapsed = groups.values_mut().fold(false, |lapsed, group| group.prune(now) | lapsed);
                (look(&mut groups, now, last), lapsed)
            };
            if lapsed {
                self.changed.notify_waiters();
            }
            if let Some(answer) = answer {
                return answer;
            }
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep_until((now + RECHECK).min(deadline)) => {}
            }
        }
    }

    /// The first of `names` that `holder` gets to hold exclusively, waiting
    /// up to `wait` in each one's queue. `lease`: how long the hold lasts
    /// without a renewal ([`Self::renew`]), for a holder of another
    /// process; `None` holds until released.
    pub async fn acquire(
        &self,
        names: &[String],
        holder: &str,
        class: LeaseClass,
        lease: Option<Duration>,
        wait: Duration,
    ) -> Option<String> {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        let _waiting = Waiting { groups: self, names: names.to_vec(), seq };
        self.wait_for(wait, |groups, now, last| {
            for name in names {
                let group = groups.entry(name.clone()).or_default();
                if group.grantable(holder, class, seq) {
                    let yielded = group.exclusive.as_ref().is_some_and(|hold| hold.yielded);
                    group.exclusive = Some(Hold { holder: holder.to_string(), class, expires: lease.map(|lease| now + lease), yielded });
                    return Some(Some(name.clone()));
                }
            }
            if last {
                return Some(None);
            }
            for name in names {
                let group = groups.entry(name.clone()).or_default();
                if !group.waiting.iter().any(|(_, waiting, _)| *waiting == seq) {
                    group.waiting.push((class, seq, holder.to_string()));
                }
            }
            None
        })
        .await
    }

    /// [`Self::acquire`] of one group for this process, as a guard.
    pub async fn hold(&self, name: &str, holder: &str, class: LeaseClass, wait: Duration) -> Option<GpuHold<'_>> {
        let names = [name.to_string()];
        self.acquire(&names, holder, class, None, wait).await?;
        Some(GpuHold { groups: self, group: name.to_string(), holder: holder.to_string() })
    }

    /// Extends `holder`'s hold of `name` by `lease`. A hold that lapsed (or
    /// that this process forgot when it restarted) is taken again when the
    /// group is free; `false` when another has it now.
    pub fn renew(&self, name: &str, holder: &str, lease: Duration) -> bool {
        let now = Instant::now();
        let mut groups = self.groups.lock();
        let group = groups.entry(name.to_string()).or_default();
        group.prune(now);
        match group.exclusive.as_ref().map(|hold| hold.holder == holder) {
            Some(true) => {
                if let Some(hold) = group.exclusive.as_mut() {
                    hold.expires = Some(now + lease);
                }
                true
            }
            Some(false) => false,
            None if !group.claimed() && group.waiting.is_empty() => {
                group.exclusive = Some(Hold { holder: holder.to_string(), class: LeaseClass::Batch, expires: Some(now + lease), yielded: false });
                true
            }
            None => false,
        }
    }

    pub fn release(&self, name: &str, holder: &str) {
        let released = {
            let mut groups = self.groups.lock();
            match groups.get_mut(name) {
                Some(group) if group.exclusive.as_ref().is_some_and(|hold| hold.holder == holder) => {
                    group.exclusive = None;
                    true
                }
                _ => false,
            }
        };
        if released {
            self.changed.notify_waiters();
        }
    }

    /// Everything `holder` holds or claims, in every group: a worker that
    /// starts again gives back what its last run left.
    pub fn release_holder(&self, holder: &str) {
        {
            let mut groups = self.groups.lock();
            for group in groups.values_mut() {
                if group.exclusive.as_ref().is_some_and(|hold| hold.holder == holder) {
                    group.exclusive = None;
                }
                group.shared.remove(holder);
                group.interactive.remove(holder);
            }
        }
        self.release_model_holder(holder);
        self.changed.notify_waiters();
    }

    /// Whether one of `names` is free (no holder, no chat claim), waiting up
    /// to `wait` for one to be. Takes nothing.
    pub async fn wait_free(&self, names: &[String], wait: Duration) -> bool {
        self.wait_for(wait, |groups, _, last| {
            let free = names.iter().any(|name| groups.get(name).is_none_or(Group::free));
            (free || last).then_some(free)
        })
        .await
    }

    /// A shared use of `name` (see the module): counted, never waiting.
    pub fn share(&self, name: &str, holder: &str) -> SharedUse<'_> {
        *self.groups.lock().entry(name.to_string()).or_default().shared.entry(holder.to_string()).or_default() += 1;
        SharedUse { groups: self, group: name.to_string(), holder: holder.to_string() }
    }

    /// The holder of `name` paused for a chat claim (or went on again).
    pub fn set_yielded(&self, name: &str, holder: &str, yielded: bool) {
        {
            let mut groups = self.groups.lock();
            if let Some(hold) = groups.get_mut(name).and_then(|group| group.exclusive.as_mut()) {
                if hold.holder == holder {
                    hold.yielded = yielded;
                }
            }
        }
        self.changed.notify_waiters();
    }

    /// Whether the device of `name` is free of its holder now (none, or
    /// paused), waiting up to `wait` for it to be: a chat turn waits for the
    /// batch on it to reach an item boundary.
    pub async fn wait_yielded(&self, name: &str, wait: Duration) -> bool {
        self.wait_for(wait, |groups, _, last| {
            let free = groups.get(name).is_none_or(|group| !group.busy());
            (free || last).then_some(free)
        })
        .await
    }

    /// Raise or renew `holder`'s chat claim on `name` for `ttl`. `false`
    /// when the policy does not admit it (priority off, or the group's
    /// break, [`InteractivePolicy`]); a claim it no longer admits is let go.
    pub fn claim_interactive(&self, name: &str, holder: &str, ttl: Duration) -> bool {
        let admitted = self.policy.admits(name);
        {
            let mut groups = self.groups.lock();
            let group = groups.entry(name.to_string()).or_default();
            if admitted {
                group.interactive.insert(holder.to_string(), Instant::now() + ttl);
            } else {
                group.interactive.remove(holder);
            }
        }
        if !admitted {
            self.changed.notify_waiters();
        }
        admitted
    }

    /// End `holder`'s chat claim, keeping it `linger` longer so back-to-back
    /// turns are not interleaved with batch work.
    pub fn end_interactive(&self, name: &str, holder: &str, linger: Duration) {
        {
            let mut groups = self.groups.lock();
            if let Some(group) = groups.get_mut(name) {
                if linger.is_zero() {
                    group.interactive.remove(holder);
                } else if let Some(until) = group.interactive.get_mut(holder) {
                    *until = (*until).min(Instant::now() + linger);
                }
            }
        }
        self.changed.notify_waiters();
    }

    /// Whether a chat claim on `name` is live, waiting up to `wait` for it
    /// to end: a holder paused for one waits here.
    pub async fn wait_claims_over(&self, name: &str, wait: Duration) -> bool {
        self.wait_for(wait, |groups, _, last| {
            let claimed = groups.get(name).is_some_and(Group::claimed);
            (!claimed || last).then_some(claimed)
        })
        .await
    }

    pub fn policy(&self) -> &InteractivePolicy {
        &self.policy
    }

    pub fn snapshot(&self) -> Vec<GpuGroupSnapshot> {
        let now = Instant::now();
        let groups = self.groups.lock();
        let mut by_name: HashMap<String, GpuGroupSnapshot> = groups
            .iter()
            .map(|(name, group)| {
                let snapshot = GpuGroupSnapshot {
                    group: name.clone(),
                    holder: group.exclusive.as_ref().filter(|hold| hold.expires.is_none_or(|at| at > now)).map(|hold| HolderSnapshot {
                        holder: hold.holder.clone(),
                        class: hold.class,
                        yielded: hold.yielded,
                        expires_in_seconds: hold.expires.map(|at| at.saturating_duration_since(now).as_secs()),
                    }),
                    shared: group.shared.keys().cloned().collect(),
                    chat_claimed: group.interactive.values().any(|until| *until > now),
                    waiting: group.waiting.len(),
                    models: Vec::new(),
                    model_waiting: 0,
                    budget: None,
                };
                (name.clone(), snapshot)
            })
            .collect();
        drop(groups);
        for (name, found) in self.models.snapshot() {
            let entry = by_name.entry(name.clone()).or_insert_with(|| GpuGroupSnapshot {
                group: name,
                holder: None,
                shared: Vec::new(),
                chat_claimed: false,
                waiting: 0,
                models: Vec::new(),
                model_waiting: 0,
                budget: None,
            });
            entry.models = found.models;
            entry.model_waiting = found.waiting;
            entry.budget = found.budget;
        }
        let mut snapshot: Vec<GpuGroupSnapshot> = by_name
            .into_values()
            .filter(|group| group.holder.is_some() || !group.shared.is_empty() || group.chat_claimed || group.waiting > 0 || !group.models.is_empty() || group.model_waiting > 0 || group.budget.is_some())
            .collect();
        snapshot.sort_by(|a, b| a.group.cmp(&b.group));
        snapshot
    }
}

/// How often a chat claim is renewed (it lasts [`CLAIM_TTL`]).
const CLAIM_REFRESH: Duration = Duration::from_secs(10);

/// The lease of a group for what a user waits for in front of the screen: a
/// chat turn, a tool the turn runs (AR-43), and the other interactive work
/// (a subtitle's translation, speech, a dub's separation:
/// chat-features-2026-10-22.md S). One type, so all of them follow the same
/// rules: only the batches of the same group step aside, never another
/// group nor a user's job. Given back when dropped, however the work ends
/// (a panic included, PA-251).
///
/// The caller names the holder (`ai-chat`, `subtitle-translate-<uid>`):
/// the name the dashboard shows, with a suffix of its own so that two
/// leases of one caller never end each other's claim.
pub enum InteractiveLease {
    /// A claim (see the module): batches are granted nothing while it is
    /// live and the holder steps aside. Renewed until dropped, then let go
    /// after the policy's linger.
    Claim { group: String, holder: String, refresher: tokio::task::JoinHandle<()> },
    /// An exclusive hold, ahead of the batches that wait, when no claim is
    /// admitted (priority off, or the group's break) and the tool must
    /// still have the device to itself.
    Held(GpuHold<'static>),
    /// No claim was admitted and none was needed: a turn goes on beside the
    /// batches.
    Beside,
}

impl InteractiveLease {
    /// Work that goes on beside the model the group runs (a chat turn): a
    /// claim when the policy admits one.
    pub fn for_turn(group: &str, holder: &str) -> Self {
        Self::claim(group, holder).unwrap_or(Self::Beside)
    }

    /// Work that needs the device for its own model (whisper, speech, a
    /// separation): a claim and the batches stepping aside, or else a hold;
    /// waiting up to `limit` either way. `on_wait` is called once when there
    /// is something to wait for. `None` when the hold did not come within
    /// `limit`.
    pub async fn for_tool(group: &str, holder: &str, limit: Duration, on_wait: impl FnOnce()) -> Option<Self> {
        if let Some(claim) = Self::claim(group, holder) {
            claim.wait_for_batches(limit, on_wait).await;
            return Some(claim);
        }
        let gpu = &super::arbiter().gpu;
        let holder = unique_holder(holder);
        if let Some(hold) = gpu.hold(group, &holder, LeaseClass::Interactive, Duration::ZERO).await {
            return Some(Self::Held(hold));
        }
        on_wait();
        gpu.hold(group, &holder, LeaseClass::Interactive, limit).await.map(Self::Held)
    }

    fn claim(group: &str, holder: &str) -> Option<Self> {
        let gpu = &super::arbiter().gpu;
        if !gpu.policy().enabled() {
            return None;
        }
        let holder = unique_holder(holder);
        if !gpu.claim_interactive(group, &holder, CLAIM_TTL) {
            return None;
        }
        let refresher = tokio::spawn({
            let (group, holder) = (group.to_string(), holder.clone());
            async move {
                loop {
                    tokio::time::sleep(CLAIM_REFRESH).await;
                    // Not admitted any more (the group's break): the claim is
                    // let go now instead of when it lapses.
                    gpu.claim_interactive(&group, &holder, CLAIM_TTL);
                }
            }
        });
        Some(Self::Claim { group: group.to_string(), holder, refresher })
    }

    /// Whether batches were asked to step aside.
    pub fn claimed(&self) -> bool {
        matches!(self, Self::Claim { .. })
    }

    /// Wait (at most `limit`) for the batch holding the group to reach an
    /// item boundary and yield to this claim; `on_wait` is called once if
    /// there is anything to wait for. Nothing to wait for without a claim.
    pub async fn wait_for_batches(&self, limit: Duration, on_wait: impl FnOnce()) {
        let Self::Claim { group, .. } = self else {
            return;
        };
        let gpu = &super::arbiter().gpu;
        if gpu.wait_yielded(group, Duration::ZERO).await {
            return;
        }
        on_wait();
        gpu.wait_yielded(group, limit).await;
    }
}

/// `name` and a suffix of its own.
fn unique_holder(name: &str) -> String {
    format!("{name}-{}", uuid::Uuid::new_v4().simple())
}

impl Drop for InteractiveLease {
    fn drop(&mut self) {
        if let Self::Claim { group, holder, refresher } = self {
            refresher.abort();
            let gpu = &super::arbiter().gpu;
            gpu.end_interactive(group, holder, gpu.policy().linger());
        }
    }
}

/// One group, as the dashboard shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct GpuGroupSnapshot {
    pub group: String,
    pub holder: Option<HolderSnapshot>,
    pub shared: Vec<String>,
    pub chat_claimed: bool,
    pub waiting: usize,
    /// The models loaded on the group, and how many uses hold each.
    pub models: Vec<ModelSnapshot>,
    /// The requests that wait for the group's models.
    pub model_waiting: usize,
    /// What the models may take of the device (its memory less the margin),
    /// when that is known.
    #[cfg_attr(test, ts(type = "number | null"))]
    pub budget: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct HolderSnapshot {
    pub holder: String,
    pub class: LeaseClass,
    pub yielded: bool,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub expires_in_seconds: Option<u64>,
}

/// Serializes the tests that change the chat policy's environment
/// (`AI_CHAT_GPU_PRIORITY*`): it is the process's, as the arbiter is.
#[cfg(any(test, feature = "test-support"))]
pub static POLICY_ENV_TEST: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How long chat claims may keep a group's batch work paused without a
/// break, and how long the break is (security-review-fixes-2026-10-06.md
/// SR-68). Chat goes first by design, but a user who kept typing (or
/// sending) held every user's indexing, captions and transcription back for
/// as long as they kept at it. After `MAX_RUN` of claims with no gap, no
/// claim on the group is admitted for `COOLDOWN`, so the batch work gets
/// the device back for a while.
const MAX_RUN: Duration = Duration::from_secs(10 * 60);
const COOLDOWN: Duration = Duration::from_secs(60);
/// A run of claims ends when none came for this long: every claim has
/// lapsed by then (a turn's lasts 30 s, renewed every 10 s).
pub const CLAIM_TTL: Duration = Duration::from_secs(30);

/// Whether chat claims are admitted: the switch (`AI_CHAT_GPU_PRIORITY`,
/// on unless turned off) and each group's run of claims.
#[derive(Default)]
pub struct InteractivePolicy {
    runs: Mutex<HashMap<String, PriorityRun>>,
}

impl InteractivePolicy {
    /// Whether chat claims go first at all.
    pub fn enabled(&self) -> bool {
        crate::env::env_raw("AI_CHAT_GPU_PRIORITY")
            .map(|value| !matches!(value.trim().to_lowercase().as_str(), "0" | "false" | "no" | "off"))
            .unwrap_or(true)
    }

    /// How long a claim stays after its turn ends.
    pub fn linger(&self) -> Duration {
        Duration::from_secs(crate::env::env_u64("AI_CHAT_GPU_PRIORITY_LINGER_SECONDS", 15))
    }

    fn admits(&self, group: &str) -> bool {
        self.enabled() && self.runs.lock().entry(group.to_string()).or_default().admit(std::time::Instant::now(), CLAIM_TTL)
    }
}

/// A group's current run of chat claims.
#[derive(Debug, Default)]
struct PriorityRun {
    started: Option<std::time::Instant>,
    last: Option<std::time::Instant>,
    cooldown_until: Option<std::time::Instant>,
}

impl PriorityRun {
    /// Whether a claim may be raised or renewed at `now`. A run ends when no
    /// claim came for longer than `gap`.
    fn admit(&mut self, now: std::time::Instant, gap: Duration) -> bool {
        if self.cooldown_until.is_some_and(|until| now < until) {
            return false;
        }
        self.cooldown_until = None;
        let lapsed = self.last.is_none_or(|last| now.saturating_duration_since(last) > gap);
        let started = match self.started {
            Some(started) if !lapsed => started,
            _ => now,
        };
        if now.saturating_duration_since(started) >= MAX_RUN {
            *self = Self { cooldown_until: Some(now + COOLDOWN), ..Self::default() };
            return false;
        }
        self.started = Some(started);
        self.last = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(groups: &[&str]) -> Vec<String> {
        groups.iter().map(|group| group.to_string()).collect()
    }

    /// One holder per group; the first free group of the list is granted;
    /// a waiter gets the group when it is given back.
    #[tokio::test]
    async fn a_group_has_one_holder_and_hands_over_on_release() {
        let gpu = std::sync::Arc::new(GpuGroups::default());
        let wait = Duration::from_millis(0);
        assert_eq!(gpu.acquire(&names(&["gpu1"]), "photo", LeaseClass::Batch, None, wait).await.as_deref(), Some("gpu1"));
        assert_eq!(gpu.acquire(&names(&["gpu1"]), "rag", LeaseClass::Batch, None, wait).await, None);
        assert_eq!(gpu.acquire(&names(&["gpu1", "H100"]), "rag", LeaseClass::Batch, None, wait).await.as_deref(), Some("H100"));
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.acquire(&names(&["gpu1"]), "upscale", LeaseClass::UserJob, None, Duration::from_secs(10)).await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        gpu.release("gpu1", "photo");
        assert_eq!(waiter.await.unwrap().as_deref(), Some("gpu1"));
    }

    /// The more urgent class goes first, whoever came first.
    #[tokio::test]
    async fn the_more_urgent_class_is_served_first() {
        let gpu = std::sync::Arc::new(GpuGroups::default());
        gpu.acquire(&names(&["gpu1"]), "photo", LeaseClass::Batch, None, Duration::ZERO).await;
        let batch = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.acquire(&names(&["gpu1"]), "rag", LeaseClass::Batch, None, Duration::from_secs(10)).await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        let job = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.acquire(&names(&["gpu1"]), "upscale", LeaseClass::UserJob, None, Duration::from_secs(10)).await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        gpu.release("gpu1", "photo");
        assert_eq!(job.await.unwrap().as_deref(), Some("gpu1"));
        assert!(!batch.is_finished(), "the batch waits behind the user's job");
        gpu.release("gpu1", "upscale");
        assert_eq!(batch.await.unwrap().as_deref(), Some("gpu1"));
    }

    /// A request that stops waiting leaves the queue, so the one behind it
    /// is not held back by a ghost.
    #[tokio::test]
    async fn a_request_that_gives_up_leaves_the_queue() {
        let gpu = GpuGroups::default();
        gpu.acquire(&names(&["gpu1"]), "photo", LeaseClass::Batch, None, Duration::ZERO).await;
        assert_eq!(gpu.acquire(&names(&["gpu1"]), "upscale", LeaseClass::UserJob, None, Duration::from_millis(30)).await, None);
        gpu.release("gpu1", "photo");
        assert!(gpu.groups.lock().get("gpu1").unwrap().waiting.is_empty());
        assert!(gpu.acquire(&names(&["gpu1"]), "rag", LeaseClass::Batch, None, Duration::ZERO).await.is_some());
    }

    /// A chat claim refuses new holds, the holder pauses and marks itself
    /// yielded, the chat goes on; the claim's end (after its linger) lets
    /// the batch go on.
    #[tokio::test]
    async fn a_chat_claim_pauses_the_batch_until_it_ends() {
        let gpu = std::sync::Arc::new(GpuGroups::default());
        gpu.acquire(&names(&["gpu1"]), "rag", LeaseClass::Batch, Some(Duration::from_secs(60)), Duration::ZERO).await;
        assert!(gpu.claim_interactive("gpu1", "chat-1", CLAIM_TTL));
        assert_eq!(gpu.acquire(&names(&["gpu1"]), "photo", LeaseClass::Batch, None, Duration::ZERO).await, None, "no new hold during a claim");
        assert!(!gpu.wait_yielded("gpu1", Duration::ZERO).await, "the batch is on the device");
        let chat = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.wait_yielded("gpu1", Duration::from_secs(10)).await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        gpu.set_yielded("gpu1", "rag", true);
        assert!(chat.await.unwrap(), "the chat goes on once the batch yields");
        assert!(gpu.wait_claims_over("gpu1", Duration::ZERO).await, "the claim is live");
        gpu.end_interactive("gpu1", "chat-1", Duration::ZERO);
        assert!(!gpu.wait_claims_over("gpu1", Duration::ZERO).await);
        assert!(gpu.renew("gpu1", "rag", Duration::from_secs(60)), "the batch kept its hold");
    }

    /// A hold of another process lapses without renewals; a renewal after a
    /// restart takes a free group again.
    #[tokio::test(start_paused = true)]
    async fn a_lapsed_hold_frees_the_group_and_a_renewal_takes_it_again() {
        let gpu = GpuGroups::default();
        gpu.acquire(&names(&["gpu1"]), "rag", LeaseClass::Batch, Some(Duration::from_secs(5)), Duration::ZERO).await;
        tokio::time::advance(Duration::from_secs(6)).await;
        assert!(gpu.wait_free(&names(&["gpu1"]), Duration::ZERO).await);
        assert!(gpu.renew("gpu1", "rag", Duration::from_secs(5)));
        assert!(!gpu.renew("gpu1", "photo", Duration::from_secs(5)), "another holds it now");
    }

    /// Shared use is counted and waits for nothing.
    #[tokio::test]
    async fn a_shared_use_waits_for_nothing() {
        let gpu = GpuGroups::default();
        gpu.acquire(&names(&["gpu1"]), "rag", LeaseClass::Batch, None, Duration::ZERO).await;
        let encode = gpu.share("gpu1", "convert-1");
        assert_eq!(gpu.snapshot()[0].shared, ["convert-1"]);
        drop(encode);
        assert!(gpu.snapshot()[0].shared.is_empty());
    }

    /// security-review-fixes-2026-10-06.md SR-68: claims renewed without a
    /// gap stop being admitted after `MAX_RUN`, stay refused for the
    /// cooldown, and are admitted again after it.
    #[test]
    fn a_run_of_claims_takes_a_break() {
        let gap = CLAIM_TTL;
        let start = std::time::Instant::now();
        let mut run = PriorityRun::default();
        let mut at = start;
        while at.duration_since(start) < MAX_RUN {
            assert!(run.admit(at, gap), "{:?}", at.duration_since(start));
            at += Duration::from_secs(10);
        }
        assert!(!run.admit(at, gap), "the run is over");
        assert!(!run.admit(at + Duration::from_secs(30), gap), "still in the break");
        assert!(run.admit(at + COOLDOWN, gap), "a new run after the break");
    }

    /// The caller names the interactive lease's holder (chat-features-2026-10-22.md
    /// S): the dashboard shows that name, and two leases of one name are two
    /// claims, so that one ending does not end the other.
    #[tokio::test]
    async fn the_caller_names_the_interactive_holder() {
        let _env = POLICY_ENV_TEST.lock().await;
        let gpu = &super::super::arbiter().gpu;
        let group = "gpu-holder-name-test";

        crate::env::set_for_test("AI_CHAT_GPU_PRIORITY", Some("off"));
        let held = InteractiveLease::for_tool(group, "subtitle-translate-7", Duration::ZERO, || {}).await.unwrap();
        let shown = gpu.snapshot().into_iter().find(|snapshot| snapshot.group == group).and_then(|snapshot| snapshot.holder).unwrap();
        assert!(shown.holder.starts_with("subtitle-translate-7-"), "{}", shown.holder);
        assert_eq!(shown.class, LeaseClass::Interactive);
        drop(held);

        crate::env::set_for_test("AI_CHAT_GPU_PRIORITY", None);
        let first = InteractiveLease::for_turn(group, "subtitle-translate-7");
        let second = InteractiveLease::for_turn(group, "subtitle-translate-7");
        assert!(first.claimed() && second.claimed());
        let claims = |prefix: &str| {
            gpu.groups.lock().get(group).map_or(0, |state| state.interactive.keys().filter(|holder| holder.starts_with(prefix)).count())
        };
        assert_eq!(claims("subtitle-translate-7-"), 2);
        drop(first);
        drop(second);
    }

    #[test]
    fn a_gap_longer_than_a_lease_starts_a_new_run() {
        let gap = CLAIM_TTL;
        let start = std::time::Instant::now();
        let mut run = PriorityRun::default();
        assert!(run.admit(start, gap));
        let late = start + MAX_RUN - Duration::from_secs(5);
        assert!(run.admit(late, gap));
        // Quiet for longer than a lease: the claims had all run out.
        assert!(run.admit(late + gap + Duration::from_secs(1), gap));
        assert!(run.admit(late + gap + Duration::from_secs(60), gap), "counted from the new start");
    }
}
