//! The models each GPU group has loaded, and who is using them
//! (ai-router-2026-11-01.md section 3).
//!
//! A tool used to empty its group of every other model before it ran
//! (`common::gpu_group::unload_group_endpoints`), whoever was using them. Here
//! the arbiter keeps the table instead, and whoever needs a GPU model asks
//! for a use of it first ([`GpuGroups::use_model`]). The rules:
//!
//! 1. A model that is loaded is used at once: the chat and a caption that
//!    share a model do not load it again.
//! 2. A model with a user is never unloaded.
//! 3. A different model waits for the group to be free of the others, in
//!    class order (arrival order within a class). A new use of a loaded
//!    model queues behind a waiter of the same or a more urgent class, so
//!    that the waiter is not starved by it. A user of a less urgent class
//!    (batch work) is asked to let go at its next item
//!    ([`ModelUse::yield_requested`]).
//! 4. With no sizes known (this step), the models that are not resident are
//!    loaded one at a time, as before. A group whose budget and sizes are
//!    known will take as many as fit (`router`, a later step).
//! 5. A resident model (the embedding server) is never unloaded, and never
//!    counts against rule 4.
//!
//! The table says what is loaded, or what someone holds a use of; the
//! process that uses a model loads it. Unloading is the owner's: whoever
//! built the arbiter gives it an [`Evictor`] once ([`GpuGroups::set_evictor`]).
//! Another process (the index worker) holds a use for a lease, renewed until
//! it gives it back ([`GpuGroups::use_model_leased`]).

use super::gpu::{GpuGroups, LeaseClass};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// A model on a group: the group is the device, the service is the kind of
/// server (`ollama`, `whisper`), the model is what it serves (an Ollama
/// model name; empty for a service that has just one).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelKey {
    pub group: String,
    pub service: String,
    pub model: String,
}

impl ModelKey {
    pub fn new(group: &str, service: &str, model: &str) -> Self {
        Self { group: group.to_string(), service: service.to_string(), model: model.to_string() }
    }
}

/// Unloads a model from its group. The owner of the arbiter gives it once;
/// `common::gpu_group::EndpointEvictor` is the backend's. Returns when the
/// model has let go of the device (or the owner has given up on it).
#[async_trait::async_trait]
pub trait Evictor: Send + Sync {
    async fn evict(&self, key: &ModelKey);
}

/// How a renewal of a model use ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRenewed {
    /// `false`: the use lapsed (or the arbiter forgot it when it restarted);
    /// ask for a new one.
    pub renewed: bool,
    /// Another model is waiting for the group and this use is of a less
    /// urgent class: let go at the next item.
    pub yield_requested: bool,
}

/// One model of a group, as the dashboard shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct ModelSnapshot {
    pub service: String,
    pub model: String,
    /// The uses that hold it now.
    pub users: usize,
    pub resident: bool,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub size: Option<u64>,
    /// Seconds since it was last used; `None` while it has users.
    #[cfg_attr(test, ts(type = "number | null"))]
    pub idle_seconds: Option<u64>,
    /// A use of it is asked to let go for a model that waits.
    pub yield_requested: bool,
}

#[derive(Debug)]
struct UseEntry {
    id: String,
    class: LeaseClass,
    /// Who holds it (a worker); `None` for a guard of this process.
    holder: Option<String>,
    /// When a use of another process lapses without a renewal; `None` for
    /// one of this process, given back when its guard drops.
    expires: Option<Instant>,
}

#[derive(Debug)]
struct Row {
    uses: Vec<UseEntry>,
    resident: bool,
    /// Bytes it takes on the device, when known. Not used yet.
    size: Option<u64>,
    last_used: Instant,
}

impl Row {
    fn new(now: Instant) -> Self {
        Self { uses: Vec::new(), resident: false, size: None, last_used: now }
    }
}

#[derive(Debug)]
struct Waiter {
    seq: u64,
    class: LeaseClass,
    key: ModelKey,
}

#[derive(Debug, Default)]
struct ModelGroup {
    rows: HashMap<ModelKey, Row>,
    /// The requests that cannot be granted yet.
    waiting: Vec<Waiter>,
    /// The models being unloaded now; nobody loads another meanwhile.
    evicting: Vec<ModelKey>,
}

/// What a request is, as the table decides on it.
struct Request<'a> {
    seq: u64,
    id: &'a str,
    key: &'a ModelKey,
    class: LeaseClass,
    holder: Option<&'a str>,
    expires: Option<Instant>,
}

enum Step {
    Granted,
    /// This request unloads these models (they are marked as being unloaded).
    Evict(Vec<ModelKey>),
    Wait,
}

impl ModelGroup {
    /// Drops the uses of other processes that lapsed; whether any did.
    fn prune(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for row in self.rows.values_mut() {
            let before = row.uses.len();
            row.uses.retain(|used| used.expires.is_none_or(|at| at > now));
            if row.uses.len() != before {
                row.last_used = now;
                changed = true;
            }
        }
        changed
    }

    /// Whether a use of `key` of `class` is asked to let go: a model that is
    /// not resident, for which one of a more urgent class waits.
    fn yield_requested(&self, key: &ModelKey, class: LeaseClass) -> bool {
        let resident = self.rows.get(key).is_some_and(|row| row.resident);
        !resident && self.waiting.iter().any(|waiter| waiter.key != *key && waiter.class < class)
    }

    fn step(&mut self, request: &Request<'_>, now: Instant) -> Step {
        let (key, class) = (request.key, request.class);
        // Rule 3: those ahead of this request in the queue (a more urgent
        // class, or the same and earlier) that want another model go first.
        if self.waiting.iter().any(|other| other.seq != request.seq && other.key != *key && (other.class, other.seq) < (class, request.seq)) {
            return Step::Wait;
        }
        let loaded = self.rows.contains_key(key) && !self.evicting.contains(key);
        if !loaded {
            if !self.evicting.is_empty() {
                return Step::Wait;
            }
            // Rule 4. Rules 2 and 5: the others must be idle, and a resident
            // one stays.
            let others: Vec<(&ModelKey, &Row)> = self.rows.iter().filter(|(other, row)| *other != key && !row.resident).collect();
            if others.iter().any(|(_, row)| !row.uses.is_empty()) {
                return Step::Wait;
            }
            if !others.is_empty() {
                let keys: Vec<ModelKey> = others.into_iter().map(|(other, _)| other.clone()).collect();
                self.evicting.clone_from(&keys);
                return Step::Evict(keys);
            }
        }
        let row = self.rows.entry(key.clone()).or_insert_with(|| Row::new(now));
        row.last_used = now;
        row.uses.push(UseEntry { id: request.id.to_string(), class, holder: request.holder.map(str::to_string), expires: request.expires });
        Step::Granted
    }

    fn forget_waiter(&mut self, seq: u64) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|waiter| waiter.seq != seq);
        self.waiting.len() != before
    }
}

/// The table of every group's models, and the queue for them.
pub(super) struct ModelTable {
    groups: Mutex<HashMap<String, ModelGroup>>,
    changed: Notify,
    next_seq: AtomicU64,
    /// Tells this table's uses from a use another run of the arbiter gave
    /// out before it restarted.
    epoch: String,
    evictor: OnceLock<Arc<dyn Evictor>>,
}

impl Default for ModelTable {
    fn default() -> Self {
        Self {
            groups: Mutex::new(HashMap::new()),
            changed: Notify::new(),
            next_seq: AtomicU64::new(0),
            epoch: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(),
            evictor: OnceLock::new(),
        }
    }
}

/// How often a wait looks again with nothing to wake it: a use lapsing is
/// not signalled.
const RECHECK: Duration = Duration::from_secs(5);

/// A request's place in its group's queue, left when it ends however it
/// ends (granted, timed out, or dropped with the connection that asked).
struct Waiting<'a> {
    table: &'a ModelTable,
    group: String,
    seq: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let left = self.table.groups.lock().get_mut(&self.group).is_some_and(|group| group.forget_waiter(self.seq));
        if left {
            // A request behind this one may be first now.
            self.table.changed.notify_waiters();
        }
    }
}

/// The models an eviction is unloading. If the request is dropped halfway,
/// the models stay in the table (the next one to need the room unloads them
/// again); finished, they leave it.
struct Evicting<'a> {
    table: &'a ModelTable,
    group: String,
    keys: Vec<ModelKey>,
    finished: bool,
}

impl Evicting<'_> {
    fn finish(mut self) {
        self.finished = true;
        self.end(true);
    }

    fn end(&self, unloaded: bool) {
        {
            let mut groups = self.table.groups.lock();
            if let Some(group) = groups.get_mut(&self.group) {
                group.evicting.retain(|key| !self.keys.contains(key));
                if unloaded {
                    for key in &self.keys {
                        group.rows.remove(key);
                    }
                }
            }
        }
        self.table.changed.notify_waiters();
    }
}

impl Drop for Evicting<'_> {
    fn drop(&mut self) {
        if !self.finished {
            self.end(false);
        }
    }
}

impl ModelTable {
    fn id_of(&self, seq: u64) -> String {
        format!("{}-{seq}", self.epoch)
    }

    /// The id of the use granted, waiting up to `wait` for the models of the
    /// group to allow it.
    async fn acquire(
        &self,
        key: &ModelKey,
        class: LeaseClass,
        holder: Option<&str>,
        lease: Option<Duration>,
        wait: Duration,
    ) -> Option<String> {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        let id = self.id_of(seq);
        let _waiting = Waiting { table: self, group: key.group.clone(), seq };
        let deadline = Instant::now() + wait;
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let now = Instant::now();
            let last = now >= deadline;
            let (step, lapsed) = {
                let mut groups = self.groups.lock();
                let group = groups.entry(key.group.clone()).or_default();
                let lapsed = group.prune(now);
                let request = Request { seq, id: &id, key, class, holder, expires: lease.map(|lease| now + lease) };
                let step = group.step(&request, now);
                // Queued for as long as it waits (not on its last look: it leaves).
                let stays = match step {
                    Step::Granted => false,
                    Step::Evict(_) => true,
                    Step::Wait => !last,
                };
                if stays && !group.waiting.iter().any(|waiter| waiter.seq == seq) {
                    group.waiting.push(Waiter { seq, class, key: key.clone() });
                }
                (step, lapsed)
            };
            if lapsed {
                self.changed.notify_waiters();
            }
            match step {
                Step::Granted => return Some(id),
                Step::Evict(keys) => {
                    self.evict(&key.group, keys).await;
                }
                Step::Wait if last => return None,
                Step::Wait => {
                    tokio::select! {
                        _ = &mut notified => {}
                        _ = tokio::time::sleep_until((now + RECHECK).min(deadline)) => {}
                    }
                }
            }
        }
    }

    async fn evict(&self, group: &str, keys: Vec<ModelKey>) {
        let eviction = Evicting { table: self, group: group.to_string(), keys, finished: false };
        if let Some(evictor) = self.evictor.get() {
            for key in &eviction.keys {
                evictor.evict(key).await;
            }
        }
        eviction.finish();
    }

    /// Gives back the use `id` (of `holder`, when it names one); whether
    /// there was such a use.
    fn release(&self, id: &str, holder: Option<&str>) -> bool {
        let now = Instant::now();
        let found = {
            let mut groups = self.groups.lock();
            let mut found = false;
            for group in groups.values_mut() {
                for row in group.rows.values_mut() {
                    let before = row.uses.len();
                    row.uses.retain(|used| !(used.id == id && holder.is_none_or(|holder| used.holder.as_deref() == Some(holder))));
                    if row.uses.len() != before {
                        row.last_used = now;
                        found = true;
                    }
                }
            }
            found
        };
        if found {
            self.changed.notify_waiters();
        }
        found
    }

    fn release_holder(&self, holder: &str) {
        let now = Instant::now();
        {
            let mut groups = self.groups.lock();
            for row in groups.values_mut().flat_map(|group| group.rows.values_mut()) {
                let before = row.uses.len();
                row.uses.retain(|used| used.holder.as_deref() != Some(holder));
                if row.uses.len() != before {
                    row.last_used = now;
                }
            }
        }
        self.changed.notify_waiters();
    }

    fn renew(&self, id: &str, holder: &str, lease: Duration) -> ModelRenewed {
        let now = Instant::now();
        let (renewed, lapsed) = {
            let mut groups = self.groups.lock();
            let mut lapsed = false;
            let mut answer = ModelRenewed { renewed: false, yield_requested: false };
            for group in groups.values_mut() {
                lapsed |= group.prune(now);
                let found = group.rows.iter_mut().find_map(|(key, row)| {
                    let used = row.uses.iter_mut().find(|used| used.id == id && used.holder.as_deref() == Some(holder))?;
                    used.expires = Some(now + lease);
                    Some((key.clone(), used.class))
                });
                if let Some((key, class)) = found {
                    answer = ModelRenewed { renewed: true, yield_requested: group.yield_requested(&key, class) };
                    break;
                }
            }
            (answer, lapsed)
        };
        if lapsed {
            self.changed.notify_waiters();
        }
        renewed
    }

    fn yield_requested(&self, key: &ModelKey, id: &str) -> bool {
        let groups = self.groups.lock();
        groups.get(&key.group).is_some_and(|group| {
            group.rows.get(key).and_then(|row| row.uses.iter().find(|used| used.id == id)).is_some_and(|used| group.yield_requested(key, used.class))
        })
    }

    fn declare(&self, key: &ModelKey, resident: bool, size: Option<u64>) {
        let row_changed = {
            let mut groups = self.groups.lock();
            let group = groups.entry(key.group.clone()).or_default();
            let row = group.rows.entry(key.clone()).or_insert_with(|| Row::new(Instant::now()));
            let changed = row.resident != resident || row.size != size;
            row.resident = resident;
            row.size = size;
            changed
        };
        if row_changed {
            self.changed.notify_waiters();
        }
    }

    /// The models and the waiters of each group.
    pub(super) fn snapshot(&self) -> HashMap<String, (Vec<ModelSnapshot>, usize)> {
        let now = Instant::now();
        let groups = self.groups.lock();
        groups
            .iter()
            .map(|(name, group)| {
                let mut models: Vec<ModelSnapshot> = group
                    .rows
                    .iter()
                    .map(|(key, row)| {
                        let live: Vec<&UseEntry> = row.uses.iter().filter(|used| used.expires.is_none_or(|at| at > now)).collect();
                        ModelSnapshot {
                            service: key.service.clone(),
                            model: key.model.clone(),
                            users: live.len(),
                            resident: row.resident,
                            size: row.size,
                            idle_seconds: live.is_empty().then(|| now.saturating_duration_since(row.last_used).as_secs()),
                            yield_requested: live.iter().any(|used| group.yield_requested(key, used.class)),
                        }
                    })
                    .collect();
                models.sort_by(|a, b| (&a.service, &a.model).cmp(&(&b.service, &b.model)));
                (name.clone(), (models, group.waiting.len()))
            })
            .collect()
    }
}

/// A use of a model, counted until dropped (a panic included): the model is
/// not unloaded while it lasts.
pub struct ModelUse<'a> {
    groups: &'a GpuGroups,
    key: ModelKey,
    id: String,
}

impl ModelUse<'_> {
    pub fn key(&self) -> &ModelKey {
        &self.key
    }

    /// Whether the use is asked to be given back at the next item: a model
    /// waits for the group, and this use is of a less urgent class (batch
    /// work steps aside the way it does for a chat claim).
    pub fn yield_requested(&self) -> bool {
        self.groups.models.yield_requested(&self.key, &self.id)
    }
}

impl Drop for ModelUse<'_> {
    fn drop(&mut self) {
        self.groups.models.release(&self.id, None);
    }
}

impl GpuGroups {
    /// A use of `key` for this process, waiting up to `wait` for the group
    /// (rules in the module). `None` when it was not granted in time. Do not
    /// ask for a second model while holding a use of the first one: the
    /// second waits for the first to be given back.
    pub async fn use_model(&self, key: &ModelKey, class: LeaseClass, wait: Duration) -> Option<ModelUse<'_>> {
        let id = self.models.acquire(key, class, None, None, wait).await?;
        Some(ModelUse { groups: self, key: key.clone(), id })
    }

    /// A use of `key` for another process's `holder`: it lapses after
    /// `lease` without a renewal ([`Self::renew_model`]). The id to renew
    /// and give back with.
    pub async fn use_model_leased(&self, key: &ModelKey, class: LeaseClass, holder: &str, lease: Duration, wait: Duration) -> Option<String> {
        self.models.acquire(key, class, Some(holder), Some(lease), wait).await
    }

    /// Extends the use `id` of `holder` by `lease`.
    pub fn renew_model(&self, id: &str, holder: &str, lease: Duration) -> ModelRenewed {
        self.models.renew(id, holder, lease)
    }

    /// Gives back the use `id` of `holder`.
    pub fn release_model(&self, id: &str, holder: &str) {
        self.models.release(id, Some(holder));
    }

    /// States what a model is: resident (never unloaded, not counted against
    /// the one-at-a-time rule) and its size when known. The model is taken
    /// as loaded.
    pub fn declare_model(&self, key: &ModelKey, resident: bool, size: Option<u64>) {
        self.models.declare(key, resident, size);
    }

    /// The one who unloads: given once; a second is ignored.
    pub fn set_evictor(&self, evictor: Arc<dyn Evictor>) {
        let _ = self.models.evictor.set(evictor);
    }

    pub(super) fn release_model_holder(&self, holder: &str) {
        self.models.release_holder(holder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAIT: Duration = Duration::from_secs(30);

    fn key(model: &str) -> ModelKey {
        ModelKey::new("gpu1", "ollama", model)
    }

    /// Records what it was asked to unload; one model's unloading can be
    /// made to take long.
    #[derive(Default)]
    struct Recorder {
        evicted: Mutex<Vec<String>>,
        slow: std::sync::atomic::AtomicBool,
    }

    #[async_trait::async_trait]
    impl Evictor for Recorder {
        async fn evict(&self, key: &ModelKey) {
            if self.slow.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
            self.evicted.lock().push(key.model.clone());
        }
    }

    fn table() -> (Arc<GpuGroups>, Arc<Recorder>) {
        let gpu = Arc::new(GpuGroups::default());
        let recorder = Arc::new(Recorder::default());
        gpu.set_evictor(recorder.clone());
        (gpu, recorder)
    }

    fn users(gpu: &GpuGroups, model: &str) -> Option<usize> {
        gpu.snapshot().into_iter().flat_map(|group| group.models).find(|snapshot| snapshot.model == model).map(|snapshot| snapshot.users)
    }

    /// Rule 1: a model that is loaded is used at once, by several together,
    /// and again after it was given back, without unloading anything.
    #[tokio::test(start_paused = true)]
    async fn a_loaded_model_is_used_at_once_and_never_loaded_again() {
        let (gpu, recorder) = table();
        let first = gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        let second = gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        assert_eq!(users(&gpu, "gemma4"), Some(2));
        drop(first);
        drop(second);
        assert_eq!(users(&gpu, "gemma4"), Some(0), "loaded, idle");
        assert!(gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.is_some());
        assert!(recorder.evicted.lock().is_empty());
    }

    /// Rule 2: a model with a user is not unloaded for another.
    #[tokio::test(start_paused = true)]
    async fn a_model_in_use_is_not_unloaded() {
        let (gpu, recorder) = table();
        let used = gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::from_secs(20)).await.is_none(), "waits, then gives up");
        assert!(recorder.evicted.lock().is_empty());
        assert_eq!(users(&gpu, "gemma4"), Some(1));
        drop(used);
    }

    /// Rule 3 and 4: when the user lets go, the other model takes the room
    /// and the first is unloaded; only one non-resident model is loaded.
    #[tokio::test(start_paused = true)]
    async fn another_model_takes_the_room_once_the_first_is_free() {
        let (gpu, recorder) = table();
        let first = gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::Interactive, WAIT).await.map(|used| used.key().model.clone()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiter.is_finished());
        drop(first);
        assert_eq!(waiter.await.unwrap().as_deref(), Some("qwen"));
        assert_eq!(*recorder.evicted.lock(), ["gemma4"]);
        let models: Vec<String> = gpu.snapshot().into_iter().flat_map(|group| group.models).map(|snapshot| snapshot.model).collect();
        assert_eq!(models, ["qwen"], "gemma4 is gone from the table");
    }

    /// Rule 3: the waiters of other models are served by class, not by
    /// arrival.
    #[tokio::test(start_paused = true)]
    async fn other_models_wait_in_class_order() {
        let (gpu, recorder) = table();
        let first = gpu.use_model(&key("gemma4"), LeaseClass::UserJob, Duration::ZERO).await.unwrap();
        let spawn = |model: &'static str, class: LeaseClass| {
            let gpu = gpu.clone();
            tokio::spawn(async move {
                let used = gpu.use_model(&key(model), class, WAIT).await?;
                // Hold it a moment, as work would.
                tokio::time::sleep(Duration::from_secs(1)).await;
                Some(used.key().model.clone())
            })
        };
        let batch = spawn("batch-model", LeaseClass::Batch);
        tokio::time::sleep(Duration::from_millis(50)).await;
        let interactive = spawn("chat-model", LeaseClass::Interactive);
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(first);
        assert_eq!(interactive.await.unwrap().as_deref(), Some("chat-model"));
        assert!(!batch.is_finished(), "the batch waited behind the chat");
        assert_eq!(batch.await.unwrap().as_deref(), Some("batch-model"));
        assert_eq!(*recorder.evicted.lock(), ["gemma4", "chat-model"]);
    }

    /// Rule 3: a new use of the loaded model queues behind a waiter of the
    /// same or a more urgent class; a more urgent new use does not.
    #[tokio::test(start_paused = true)]
    async fn a_new_use_queues_behind_a_waiter_that_is_ahead_of_it() {
        let (gpu, _recorder) = table();
        let loaded = gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::UserJob, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        let quick = |class| {
            let gpu = gpu.clone();
            async move { gpu.use_model(&key("gemma4"), class, Duration::ZERO).await.is_some() }
        };
        assert!(!quick(LeaseClass::UserJob).await, "the same class waits behind the waiter");
        assert!(!quick(LeaseClass::Batch).await, "a less urgent class waits behind it");
        assert!(quick(LeaseClass::Interactive).await, "a more urgent one goes first");
        drop(loaded);
        waiter.await.unwrap().unwrap();
    }

    /// Batch work is asked to let go for a more urgent waiter of another
    /// model: only that, not for the same model, not for an equal class,
    /// never for a resident model.
    #[tokio::test(start_paused = true)]
    async fn batch_work_is_asked_to_yield_to_a_more_urgent_model() {
        let (gpu, _recorder) = table();
        let batch = gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        let job = gpu.use_model(&key("gemma4"), LeaseClass::UserJob, Duration::ZERO).await.unwrap();
        assert!(!batch.yield_requested());
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::UserJob, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(batch.yield_requested(), "the batch is asked to let go");
        assert!(!job.yield_requested(), "a job of the waiter's own class is not");
        let shown = gpu.snapshot().into_iter().flat_map(|group| group.models).find(|snapshot| snapshot.model == "gemma4").unwrap();
        assert!(shown.yield_requested);
        waiter.abort();
        let _ = waiter.await;
        assert!(!batch.yield_requested(), "nobody waits any more");
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::Interactive, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(batch.yield_requested() && job.yield_requested());
        drop(batch);
        drop(job);
        waiter.await.unwrap().unwrap();

        // A resident model has nothing to give back.
        let embedding = ModelKey::new("gpu1", "embedding", "bge-m3");
        gpu.declare_model(&embedding, true, None);
        let resident = gpu.use_model(&embedding, LeaseClass::Batch, Duration::ZERO).await.unwrap();
        let held = gpu.use_model(&key("qwen"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("other"), LeaseClass::Interactive, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(held.yield_requested());
        assert!(!resident.yield_requested());
        drop(held);
        waiter.await.unwrap().unwrap();
    }

    /// A use is given back when its holder panics.
    #[tokio::test(start_paused = true)]
    async fn a_use_is_given_back_when_its_holder_panics() {
        let (gpu, _recorder) = table();
        let used = gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        assert_eq!(users(&gpu, "gemma4"), Some(1));
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _used = used;
            panic!("the work failed");
        }));
        assert!(outcome.is_err());
        assert_eq!(users(&gpu, "gemma4"), Some(0));
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Batch, Duration::ZERO).await.is_some(), "the room is free");
    }

    /// Rule 5: a resident model is never unloaded and does not count
    /// against the one-at-a-time rule.
    #[tokio::test(start_paused = true)]
    async fn a_resident_model_stays_and_does_not_count() {
        let (gpu, recorder) = table();
        let embedding = ModelKey::new("gpu1", "embedding", "bge-m3");
        gpu.declare_model(&embedding, true, Some(600_000_000));
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        drop(gpu.use_model(&key("qwen"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        assert_eq!(*recorder.evicted.lock(), ["gemma4"], "only the other model is unloaded");
        let shown = gpu.snapshot().into_iter().flat_map(|group| group.models).find(|snapshot| snapshot.model == "bge-m3").unwrap();
        assert!(shown.resident);
        assert_eq!(shown.size, Some(600_000_000));
        // A resident model is used beside a model that is in use.
        let used = gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(gpu.use_model(&embedding, LeaseClass::Interactive, Duration::ZERO).await.is_some());
        drop(used);
    }

    /// A use of another process lapses without renewals, is kept by them, and
    /// is given back by its holder's reset.
    #[tokio::test(start_paused = true)]
    async fn a_leased_use_lapses_unless_it_is_renewed() {
        let (gpu, recorder) = table();
        let lease = Duration::from_secs(10);
        let id = gpu.use_model_leased(&key("gemma4"), LeaseClass::Batch, "rag-index-worker", lease, Duration::ZERO).await.unwrap();
        tokio::time::advance(Duration::from_secs(8)).await;
        assert_eq!(gpu.renew_model(&id, "rag-index-worker", lease), ModelRenewed { renewed: true, yield_requested: false });
        assert!(!gpu.renew_model(&id, "someone-else", lease).renewed, "another holder does not renew it");
        tokio::time::advance(Duration::from_secs(8)).await;
        assert_eq!(users(&gpu, "gemma4"), Some(1), "renewed, so it still holds");
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.is_none());
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(!gpu.renew_model(&id, "rag-index-worker", lease).renewed, "it lapsed");
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.is_some());
        assert_eq!(*recorder.evicted.lock(), ["gemma4"]);

        let id = gpu.use_model_leased(&key("qwen"), LeaseClass::Batch, "rag-index-worker", lease, Duration::ZERO).await.unwrap();
        gpu.release_model(&id, "someone-else");
        assert_eq!(users(&gpu, "qwen"), Some(1), "only the holder gives it back");
        gpu.release_model(&id, "rag-index-worker");
        assert_eq!(users(&gpu, "qwen"), Some(0));
        let id = gpu.use_model_leased(&key("qwen"), LeaseClass::Batch, "rag-index-worker", lease, Duration::ZERO).await.unwrap();
        gpu.release_holder("rag-index-worker");
        assert!(!gpu.renew_model(&id, "rag-index-worker", lease).renewed, "the holder's reset gave it back");
    }

    /// The renewal of a leased use tells the batch to let go.
    #[tokio::test(start_paused = true)]
    async fn a_renewal_tells_the_batch_to_yield() {
        let (gpu, _recorder) = table();
        let lease = Duration::from_secs(10);
        let id = gpu.use_model_leased(&key("gemma4"), LeaseClass::Batch, "rag-index-worker", lease, Duration::ZERO).await.unwrap();
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::Interactive, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(gpu.renew_model(&id, "rag-index-worker", lease).yield_requested);
        gpu.release_model(&id, "rag-index-worker");
        waiter.await.unwrap().unwrap();
    }

    /// A request dropped while it unloads another model does not leave the
    /// group closed: the next one unloads again and goes on.
    #[tokio::test(start_paused = true)]
    async fn a_request_dropped_halfway_through_an_unload_leaves_the_group_open() {
        let (gpu, recorder) = table();
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        recorder.slow.store(true, Ordering::Relaxed);
        let stuck = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::Batch, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!stuck.is_finished());
        stuck.abort();
        let _ = stuck.await;
        recorder.slow.store(false, Ordering::Relaxed);
        let used = gpu.use_model(&key("qwen"), LeaseClass::Batch, Duration::from_secs(1)).await;
        assert!(used.is_some(), "the group was left open");
        assert_eq!(*recorder.evicted.lock(), ["gemma4"]);
    }

    /// Nothing waits behind a request that gave up.
    #[tokio::test(start_paused = true)]
    async fn a_request_that_gives_up_leaves_the_queue() {
        let (gpu, _recorder) = table();
        let first = gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::from_secs(1)).await.is_none());
        assert_eq!(gpu.snapshot()[0].model_waiting, 0);
        assert!(gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.is_some(), "not held back by the one that left");
        drop(first);
    }

    /// Without an evictor the table still keeps the one-at-a-time rule (the
    /// owner has nothing to unload with).
    #[tokio::test(start_paused = true)]
    async fn without_an_evictor_the_table_is_still_kept() {
        let gpu = GpuGroups::default();
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        drop(gpu.use_model(&key("qwen"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        assert_eq!(users(&gpu, "gemma4"), None);
        assert_eq!(users(&gpu, "qwen"), Some(0));
    }

    /// The groups are separate devices.
    #[tokio::test(start_paused = true)]
    async fn the_groups_do_not_wait_for_each_other() {
        let (gpu, recorder) = table();
        let _first = gpu.use_model(&ModelKey::new("gpu1", "ollama", "gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        let _second = gpu.use_model(&ModelKey::new("gpu2", "ollama", "qwen"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        assert!(recorder.evicted.lock().is_empty());
    }

    /// The groups' queue for models is the backend's to hand over to another
    /// process through `GpuClient`.
    #[tokio::test(start_paused = true)]
    async fn the_protocol_hands_a_use_to_another_process() {
        use super::super::protocol::{GpuClient, ModelRequest};
        let (gpu, _recorder) = table();
        let request = ModelRequest {
            key: key("gemma4"),
            holder: "rag-index-worker".to_string(),
            class: LeaseClass::Batch,
            lease_seconds: 30,
            wait_seconds: 0,
        };
        let id = GpuClient::acquire_model(&*gpu, &request).await.unwrap().unwrap();
        assert!(GpuClient::renew_model(&*gpu, &id, "rag-index-worker", 30).await.unwrap().renewed);
        assert_eq!(users(&gpu, "gemma4"), Some(1));
        GpuClient::release_model(&*gpu, &id, "rag-index-worker").await.unwrap();
        assert_eq!(users(&gpu, "gemma4"), Some(0));
    }
}
