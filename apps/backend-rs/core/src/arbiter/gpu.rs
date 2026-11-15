//! The GPU groups: who holds each and who waits for it.
//!
//! A group is one physical device. Work that loads a model onto it (a stage
//! batch, the upscaler) holds it exclusively: one holder at a time, the
//! waiters served by class (interactive, then a job a user waits for, then
//! batch work) and in arrival order within one. Light use beside a model (an
//! NVENC encode) is shared: counted, never waiting.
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

pub use ai_contract::lease::LeaseClass;

#[derive(Debug, Clone)]
struct Hold {
    holder: String,
    class: LeaseClass,
    /// When a hold of another process lapses without a renewal; `None` for
    /// one of this process, given back when its guard drops.
    expires: Option<Instant>,
}

#[derive(Debug, Default)]
struct Group {
    exclusive: Option<Hold>,
    shared: HashMap<String, usize>,
    /// The exclusive requests waiting: (class, arrival, holder).
    waiting: Vec<(LeaseClass, u64, String)>,
}

impl Group {
    /// Drops what has lapsed; whether anything did.
    fn prune(&mut self, now: Instant) -> bool {
        if self.exclusive.as_ref().is_some_and(|hold| hold.expires.is_some_and(|at| at <= now)) {
            self.exclusive = None;
            return true;
        }
        false
    }

    /// Whether `holder` (of `class`, arrived as `seq`) may hold the group
    /// now: it holds it already, or nobody does and no request ahead of it
    /// waits.
    fn grantable(&self, holder: &str, class: LeaseClass, seq: u64) -> bool {
        match &self.exclusive {
            Some(hold) => hold.holder == holder,
            None => !self.waiting.iter().any(|(other, other_seq, other_holder)| other_holder != holder && (*other, *other_seq) < (class, seq)),
        }
    }

    fn free(&self) -> bool {
        self.exclusive.is_none()
    }

    fn forget_waiter(&mut self, seq: u64) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|(_, waiting, _)| *waiting != seq);
        self.waiting.len() != before
    }
}

/// How often a wait looks again with nothing to wake it: a hold lapsing is
/// not signalled.
const RECHECK: Duration = Duration::from_secs(5);

/// The GPU groups, and the models each has loaded.
pub struct GpuGroups {
    groups: Mutex<HashMap<String, Group>>,
    changed: Notify,
    next_seq: AtomicU64,
    /// The models each group has loaded (`use_model`).
    pub(super) models: ModelTable,
}

impl Default for GpuGroups {
    fn default() -> Self {
        Self {
            groups: Mutex::new(HashMap::new()),
            changed: Notify::new(),
            next_seq: AtomicU64::new(0),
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
                    group.exclusive = Some(Hold { holder: holder.to_string(), class, expires: lease.map(|lease| now + lease) });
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
            None if group.waiting.is_empty() => {
                group.exclusive = Some(Hold { holder: holder.to_string(), class: LeaseClass::Batch, expires: Some(now + lease) });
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

    /// Everything `holder` holds, in every group: a worker that
    /// starts again gives back what its last run left.
    pub fn release_holder(&self, holder: &str) {
        {
            let mut groups = self.groups.lock();
            for group in groups.values_mut() {
                if group.exclusive.as_ref().is_some_and(|hold| hold.holder == holder) {
                    group.exclusive = None;
                }
                group.shared.remove(holder);
            }
        }
        self.release_model_holder(holder);
        self.changed.notify_waiters();
    }

    /// Whether one of `names` is free (no holder), waiting up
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
                        expires_in_seconds: hold.expires.map(|at| at.saturating_duration_since(now).as_secs()),
                    }),
                    shared: group.shared.keys().cloned().collect(),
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
            .filter(|group| group.holder.is_some() || !group.shared.is_empty() || group.waiting > 0 || !group.models.is_empty() || group.model_waiting > 0 || group.budget.is_some())
            .collect();
        snapshot.sort_by(|a, b| a.group.cmp(&b.group));
        snapshot
    }
}

/// One group, as the dashboard shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct GpuGroupSnapshot {
    pub group: String,
    pub holder: Option<HolderSnapshot>,
    pub shared: Vec<String>,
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
    #[cfg_attr(test, ts(type = "number | null"))]
    pub expires_in_seconds: Option<u64>,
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

    /// The classes are served interactive, then a user's job, then batch,
    /// whoever came first: nothing but the class and the arrival orders the
    /// queue (a chat's claim used to go beside it; it is gone).
    #[tokio::test]
    async fn the_three_classes_are_served_in_order() {
        let gpu = std::sync::Arc::new(GpuGroups::default());
        gpu.acquire(&names(&["gpu1"]), "photo", LeaseClass::Batch, None, Duration::ZERO).await;
        let mut waiters = Vec::new();
        for (holder, class) in [("rag", LeaseClass::Batch), ("upscale", LeaseClass::UserJob), ("speech", LeaseClass::Interactive)] {
            let gpu = gpu.clone();
            waiters.push((holder, tokio::spawn(async move { gpu.acquire(&names(&["gpu1"]), holder, class, None, Duration::from_secs(10)).await })));
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        gpu.release("gpu1", "photo");
        for (holder, waiter) in waiters.into_iter().rev() {
            assert_eq!(waiter.await.unwrap().as_deref(), Some("gpu1"), "{holder}");
            gpu.release("gpu1", holder);
        }
    }
}
