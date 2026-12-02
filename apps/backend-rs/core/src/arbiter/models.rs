//! The models each GPU group has loaded, and who is using them
//! (ai-router-2026-11-01.md section 3).
//!
//! A tool used to empty its group of every other model before it ran,
//! whoever was using them. Here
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
//!    ([`ModelUse::yield_requested`]); one that waits to be told
//!    ([`GpuGroups::asked_to_yield`]) hears it as the waiter comes, and a
//!    `batch` call stops at once for an interactive one
//!    (batch-preemption-2026-11-29.md).
//! 4. With no sizes known, the models are loaded one at a time, as before.
//!    A group whose budget ([`GpuGroups::set_budget`])
//!    and sizes ([`GpuGroups::observe_size`]) are known takes as many as fit:
//!    a model that is not loaded is taken in beside the others when its size
//!    fits what is left of the budget, and otherwise the idle ones that
//!    were used longest ago are unloaded until it does.
//!
//! Every model follows these rules, the embedding model (BGE-M3) included: it
//! is loaded when it is used, unloaded for another model like any other, and
//! its size is what its service says it takes
//! (embedding-not-resident-2026-11-15.md).
//!
//! The table says what is loaded, or what someone holds a use of; the
//! process that uses a model loads it. Unloading is the owner's: whoever
//! built the arbiter gives it an [`Evictor`] once ([`GpuGroups::set_evictor`]).
//! A window holds a use for a lease, renewed until it gives it back
//! ([`GpuGroups::use_model_leased`]).
//!
//! A service unloads a model by itself too (its idle time): the table hears of
//! it from the service's status, and forgets a model that is no longer loaded
//! ([`GpuGroups::forget_unloaded`]).

use super::gpu::{GpuGroups, LeaseClass};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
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
/// model has let go of the device, or the owner has given up on it: whether
/// the device may be taken. `false`: the model is still held (its server is
/// busy with a turn, or still starting), and nothing else is loaded beside it
/// (model-switch-unload-refused-2026-12-02.md).
#[async_trait::async_trait]
pub trait Evictor: Send + Sync {
    async fn evict(&self, key: &ModelKey) -> bool;
}

/// How a renewal of a model use ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    /// Who holds it (a window); `None` for a guard of this process.
    holder: Option<String>,
    /// When a leased use lapses without a renewal; `None` for
    /// one of this process, given back when its guard drops.
    expires: Option<Instant>,
}

#[derive(Debug)]
struct Row {
    uses: Vec<UseEntry>,
    /// Bytes it takes on the device, when known.
    size: Option<u64>,
    last_used: Instant,
    /// When it came into the table (it was loaded for the use that made the row).
    loaded_at: Instant,
}

impl Row {
    fn new(now: Instant, size: Option<u64>) -> Self {
        Self { uses: Vec::new(), size, last_used: now, loaded_at: now }
    }
}

/// A loaded model, as `GET /admin/gpus` tells it: which group, how long it has been in the table, whether a use
/// holds it, and what it takes of the device when that is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedModel {
    pub group: String,
    pub service: String,
    pub model: String,
    pub users: usize,
    pub size: Option<u64>,
    /// Seconds since it came into the table.
    pub loaded_seconds: u64,
}

/// What a group's models may take of its device: the memory it has, less
/// what the rest of the machine keeps (the margin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Budget {
    total: u64,
    margin: u64,
}

impl Budget {
    fn available(self) -> u64 {
        self.total.saturating_sub(self.margin)
    }
}

/// What it takes to use a model now.
enum Room {
    /// It is loaded, or there is room beside what is.
    Free,
    /// These models go first (idle ones, in the order they are unloaded).
    Evict(Vec<ModelKey>),
    /// Models in use (or being unloaded) hold the room.
    Busy,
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
    /// What the models may take, when the group's memory is known.
    budget: Option<Budget>,
    /// The size each model was last seen to take, kept after it is unloaded:
    /// what a model not loaded will take is what it took.
    sizes: HashMap<ModelKey, u64>,
    /// The models in `sizes` whose size is only an estimate (read back from the
    /// last run, [`GpuGroups::seed_size`]): the first size a server says
    /// replaces it.
    estimated: HashSet<ModelKey>,
    /// The requests that cannot be granted yet.
    waiting: Vec<Waiter>,
    /// The models being unloaded now; nobody loads another meanwhile.
    evicting: Vec<ModelKey>,
    /// The models whose unload their server did not grant (busy, or still
    /// starting): they stay in the table, and a status that says they are not
    /// loaded does not take them out ([`ModelTable::forget_unloaded`]): Strata
    /// says `loaded: false` while its engine starts. An unload that goes
    /// through takes them out (model-switch-unload-refused-2026-12-02.md).
    held: HashSet<ModelKey>,
    /// When each model was last taken out of the table (unloaded for another,
    /// or forgotten): a status read before that says it is loaded when it no
    /// longer is ([`ModelTable::observe_loaded`]).
    left: HashMap<ModelKey, Instant>,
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

/// What a request that waits for a model is told of its wait ([`GpuGroups::use_model_noting`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelWait {
    /// The group's other models (or requests ahead) hold it: this many requests are ahead in the queue.
    Queued { ahead: usize },
    /// The request is the one that makes room: the models in its way are being unloaded, and the model it
    /// asks for is loaded after.
    Loading,
}

enum Step {
    /// Granted; `fresh`: the model was not in the table (it is loaded for this use).
    Granted { fresh: bool },
    /// This request unloads these models (they are marked as being unloaded).
    Evict(Vec<ModelKey>),
    Wait,
}

impl ModelGroup {
    /// Drops the leased uses that lapsed; whether any did.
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

    /// Whether a use of `key` of `class` is asked to let go: a waiter of a
    /// more urgent class wants another model.
    fn yield_requested(&self, key: &ModelKey, class: LeaseClass) -> bool {
        self.urgent_waiter(key, class).is_some()
    }

    /// The most urgent class of the waiters more urgent than `class` that wait
    /// for the room `key` holds: another model, which does not get its room
    /// with `key` in use and would with it idle. A waiter that fits beside it,
    /// or makes its room from idle models, is not one (with a budget, the
    /// models that fit are loaded together).
    fn urgent_waiter(&self, key: &ModelKey, class: LeaseClass) -> Option<LeaseClass> {
        self.waiting
            .iter()
            .filter(|waiter| waiter.key != *key && waiter.class < class)
            .filter(|waiter| matches!(self.room_with(&waiter.key, None), Room::Busy) && !matches!(self.room_with(&waiter.key, Some(key)), Room::Busy))
            .map(|waiter| waiter.class)
            .min()
    }

    fn step(&mut self, request: &Request<'_>, now: Instant) -> Step {
        let (key, class) = (request.key, request.class);
        // Rule 3: those ahead of this request in the queue (a more urgent
        // class, or the same and earlier) that want another model go first.
        if self.waiting.iter().any(|other| other.seq != request.seq && other.key != *key && (other.class, other.seq) < (class, request.seq)) {
            return Step::Wait;
        }
        match self.room_for(key) {
            Room::Free => {}
            Room::Evict(keys) => {
                self.evicting.clone_from(&keys);
                return Step::Evict(keys);
            }
            Room::Busy => return Step::Wait,
        }
        let known = self.sizes.get(key).copied();
        let fresh = !self.rows.contains_key(key);
        let row = self.rows.entry(key.clone()).or_insert_with(|| Row::new(now, known));
        row.last_used = now;
        row.uses.push(UseEntry { id: request.id.to_string(), class, holder: request.holder.map(str::to_string), expires: request.expires });
        Step::Granted { fresh }
    }

    /// What the size of a row is: what it was declared, or last seen.
    fn size_of(&self, key: &ModelKey) -> Option<u64> {
        self.rows.get(key).and_then(|row| row.size).or_else(|| self.sizes.get(key).copied())
    }

    /// What using `key` takes (rule 4). Does not change the table.
    fn room_for(&self, key: &ModelKey) -> Room {
        self.room_with(key, None)
    }

    /// [`Self::room_for`], with the model `idle` counted as if nobody used it.
    fn room_with(&self, key: &ModelKey, idle: Option<&ModelKey>) -> Room {
        let in_use = |other: &ModelKey, row: &Row| !row.uses.is_empty() && idle != Some(other);
        if self.rows.contains_key(key) && !self.evicting.contains(key) {
            return Room::Free;
        }
        if !self.evicting.is_empty() {
            return Room::Busy;
        }
        // Rule 2: the others must be idle.
        let others: Vec<(&ModelKey, &Row)> = self.rows.iter().filter(|(other, _)| *other != key).collect();
        if let Some(room) = self.room_by_size(key, &others, in_use) {
            return room;
        }
        if others.iter().any(|(other, row)| in_use(other, row)) {
            return Room::Busy;
        }
        if others.is_empty() {
            Room::Free
        } else {
            Room::Evict(others.into_iter().map(|(other, _)| other.clone()).collect())
        }
    }

    /// The sized form of rule 4; `None` when the sizes it needs are not all
    /// known, or the model would not fit the budget alone (then it is taken
    /// one at a time, as a model of unknown size is: it is not kept out).
    fn room_by_size(&self, key: &ModelKey, others: &[(&ModelKey, &Row)], in_use: impl Fn(&ModelKey, &Row) -> bool) -> Option<Room> {
        let available = self.budget?.available();
        let need = self.size_of(key)?;
        let mut used = 0u64;
        for (other, row) in &self.rows {
            used += row.size.or_else(|| self.sizes.get(other).copied())?;
        }
        if need > available {
            return None;
        }
        if used.saturating_add(need) <= available {
            return Some(Room::Free);
        }
        // Idle models, the one used longest ago first, until it fits.
        let mut idle: Vec<(&ModelKey, &Row)> = others.iter().copied().filter(|(other, row)| !in_use(other, row)).collect();
        idle.sort_by_key(|(_, row)| row.last_used);
        let mut freed = Vec::new();
        for (other, row) in idle {
            if used.saturating_add(need) <= available {
                break;
            }
            used = used.saturating_sub(row.size.or_else(|| self.sizes.get(other).copied()).unwrap_or(0));
            freed.push(other.clone());
        }
        Some(if used.saturating_add(need) <= available { Room::Evict(freed) } else { Room::Busy })
    }

    fn forget_waiter(&mut self, seq: u64) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|waiter| waiter.seq != seq);
        self.waiting.len() != before
    }
}

/// A group's models as the dashboard shows them.
pub(super) struct GroupModels {
    pub models: Vec<ModelSnapshot>,
    pub waiting: usize,
    /// What the models may take of the device, when its memory is known.
    pub budget: Option<u64>,
}

/// The table of every group's models, and the queue for them.
pub(super) struct ModelTable {
    groups: Mutex<HashMap<String, ModelGroup>>,
    changed: Notify,
    /// A request came into a group's queue ([`GpuGroups::asked_to_yield`]).
    queued: Notify,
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
            queued: Notify::new(),
            next_seq: AtomicU64::new(0),
            epoch: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(),
            evictor: OnceLock::new(),
        }
    }
}

/// How often a wait looks again with nothing to wake it: a use lapsing is
/// not signalled.
const RECHECK: Duration = Duration::from_secs(5);

/// How long a request whose eviction was not granted waits before it asks
/// again (the server's own wait, `?wait=` of Strata, has passed by then).
const EVICT_AGAIN: Duration = Duration::from_secs(2);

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
    /// The eviction ran: the models in `kept` are still held by their servers
    /// and stay in the table ([`ModelGroup::held`]); the others leave it.
    fn finish(mut self, kept: &[ModelKey]) {
        self.finished = true;
        self.end(Some(kept));
    }

    /// `None`: the request was dropped halfway, and every model stays.
    fn end(&self, kept: Option<&[ModelKey]>) {
        {
            let mut groups = self.table.groups.lock();
            if let Some(group) = groups.get_mut(&self.group) {
                group.evicting.retain(|key| !self.keys.contains(key));
                if let Some(kept) = kept {
                    let now = Instant::now();
                    for key in &self.keys {
                        if kept.contains(key) {
                            group.held.insert(key.clone());
                        } else {
                            group.rows.remove(key);
                            group.held.remove(key);
                            group.left.insert(key.clone(), now);
                        }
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
            self.end(None);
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
        noting: &mut (dyn FnMut(ModelWait) + Send),
    ) -> Option<(String, bool)> {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        let id = self.id_of(seq);
        let _waiting = Waiting { table: self, group: key.group.clone(), seq };
        let deadline = Instant::now() + wait;
        let mut told: Option<ModelWait> = None;
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let now = Instant::now();
            let last = now >= deadline;
            let (step, lapsed, waits, came) = {
                let mut groups = self.groups.lock();
                let group = groups.entry(key.group.clone()).or_default();
                let lapsed = group.prune(now);
                let request = Request { seq, id: &id, key, class, holder, expires: lease.map(|lease| now + lease) };
                let step = group.step(&request, now);
                // Queued for as long as it waits (not on its last look: it leaves).
                let stays = match step {
                    Step::Granted { .. } => false,
                    Step::Evict(_) => true,
                    Step::Wait => !last,
                };
                let came = stays && !group.waiting.iter().any(|waiter| waiter.seq == seq);
                if came {
                    group.waiting.push(Waiter { seq, class, key: key.clone() });
                }
                let waits = match step {
                    Step::Granted { .. } => None,
                    Step::Evict(_) => Some(ModelWait::Loading),
                    Step::Wait => Some(ModelWait::Queued { ahead: group.waiting.iter().filter(|other| other.seq != seq && (other.class, other.seq) < (class, seq)).count() }),
                };
                (step, lapsed, waits, came)
            };
            if came {
                self.queued.notify_waiters();
            }
            // What the request is told changes only when its wait does.
            if let Some(waits) = waits {
                if told != Some(waits) {
                    told = Some(waits);
                    noting(waits);
                }
            }
            if lapsed {
                self.changed.notify_waiters();
            }
            match step {
                Step::Granted { fresh } => return Some((id, fresh)),
                Step::Evict(keys) => {
                    // A model its server still holds stays: this request looks again a little
                    // later, and gives up at its deadline (model-switch-unload-refused-2026-12-02.md).
                    if !self.evict(&key.group, keys).await {
                        let now = Instant::now();
                        if now >= deadline {
                            return None;
                        }
                        tokio::time::sleep_until((now + EVICT_AGAIN).min(deadline)).await;
                    }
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

    /// Unloads `keys`; whether they all let go of the device.
    async fn evict(&self, group: &str, keys: Vec<ModelKey>) -> bool {
        let eviction = Evicting { table: self, group: group.to_string(), keys, finished: false };
        let mut kept = Vec::new();
        if let Some(evictor) = self.evictor.get() {
            for key in &eviction.keys {
                if !evictor.evict(key).await {
                    kept.push(key.clone());
                }
            }
        }
        eviction.finish(&kept);
        kept.is_empty()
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

    /// For the use `id` of `key`: `None` when it is not held any more, else the
    /// most urgent class of a waiter for another model that is more urgent
    /// than the use.
    fn urgency(&self, key: &ModelKey, id: &str) -> Option<Option<LeaseClass>> {
        let groups = self.groups.lock();
        let group = groups.get(&key.group)?;
        let used = group.rows.get(key)?.uses.iter().find(|used| used.id == id)?;
        Some(group.urgent_waiter(key, used.class))
    }

    fn yield_requested(&self, key: &ModelKey, id: &str) -> bool {
        let groups = self.groups.lock();
        groups.get(&key.group).is_some_and(|group| {
            group.rows.get(key).and_then(|row| row.uses.iter().find(|used| used.id == id)).is_some_and(|used| group.yield_requested(key, used.class))
        })
    }

    /// Takes `key` out of the table when its service said, in a status it began
    /// to read at `read_at`, that the model is not loaded (it let go on its own
    /// time, which the table does not otherwise hear of). Only a row nobody
    /// uses and nobody used since `read_at`: a model loaded for a use granted
    /// after the status was read is not in that status. The size it was seen to
    /// take is kept.
    fn forget_unloaded(&self, key: &ModelKey, read_at: Instant) -> bool {
        let forgotten = {
            let mut groups = self.groups.lock();
            groups.get_mut(&key.group).is_some_and(|group| {
                let stale = !group.evicting.contains(key) && !group.held.contains(key) && group.rows.get(key).is_some_and(|row| row.uses.is_empty() && row.last_used < read_at);
                let removed = stale && group.rows.remove(key).is_some();
                if removed {
                    group.left.insert(key.clone(), Instant::now());
                }
                removed
            })
        };
        if forgotten {
            self.changed.notify_waiters();
        }
        forgotten
    }

    /// Adds `key` to the table, idle, when its service said, in a status it began
    /// to read at `read_at`, that the model is loaded and the table has no row of
    /// it (the router restarted, or a load finished that nobody here asked for):
    /// what is loaded takes its room whether or not a use asked for it. Not
    /// for a model that is being unloaded, or that left the table after
    /// `read_at` (the status was of before). Whether a row was added.
    fn observe_loaded(&self, key: &ModelKey, read_at: Instant) -> bool {
        let added = {
            let mut groups = self.groups.lock();
            let group = groups.entry(key.group.clone()).or_default();
            let gone_since = group.left.get(key).is_some_and(|left| *left >= read_at);
            if group.rows.contains_key(key) || group.evicting.contains(key) || gone_since {
                false
            } else {
                let known = group.sizes.get(key).copied();
                group.rows.insert(key.clone(), Row::new(Instant::now(), known));
                true
            }
        };
        if added {
            self.changed.notify_waiters();
        }
        added
    }

    /// The size `key` was seen to take. Kept for the model after it is
    /// unloaded, and given to its row while it is loaded.
    fn observe_size(&self, key: &ModelKey, size: u64) {
        let changed = {
            let mut groups = self.groups.lock();
            let group = groups.entry(key.group.clone()).or_default();
            let was = group.sizes.insert(key.clone(), size);
            let estimate_was = group.estimated.remove(key);
            let row_was = group.rows.get_mut(key).map(|row| row.size.replace(size));
            estimate_was || was != Some(size) || row_was.is_some_and(|row_was| row_was != Some(size))
        };
        if changed {
            self.changed.notify_waiters();
        }
    }

    /// An estimate of what `key` takes, for a model no server has said the size
    /// of yet. Never replaces a size that was seen (or an estimate already
    /// there); a row of the model in the table gets it too, as it does a seen
    /// size. Whether it was taken.
    fn seed_size(&self, key: &ModelKey, size: u64) -> bool {
        let taken = {
            let mut groups = self.groups.lock();
            let group = groups.entry(key.group.clone()).or_default();
            if group.sizes.contains_key(key) {
                false
            } else {
                group.sizes.insert(key.clone(), size);
                group.estimated.insert(key.clone());
                if let Some(row) = group.rows.get_mut(key) {
                    row.size.get_or_insert(size);
                }
                true
            }
        };
        if taken {
            self.changed.notify_waiters();
        }
        taken
    }

    /// Takes back the estimate of `key` (what it was an estimate of is not what
    /// the model is now). A size that was seen stays. Whether one was taken back.
    fn drop_estimate(&self, key: &ModelKey) -> bool {
        let dropped = {
            let mut groups = self.groups.lock();
            let Some(group) = groups.get_mut(&key.group) else {
                return false;
            };
            let dropped = group.estimated.remove(key);
            if dropped {
                let estimate = group.sizes.remove(key);
                if let Some(row) = group.rows.get_mut(key).filter(|row| row.size == estimate) {
                    row.size = None;
                }
            }
            dropped
        };
        if dropped {
            self.changed.notify_waiters();
        }
        dropped
    }

    /// The sizes servers said, in every group (not the estimates).
    fn seen_sizes(&self) -> Vec<(ModelKey, u64)> {
        let groups = self.groups.lock();
        groups.values().flat_map(|group| group.sizes.iter().filter(|(key, _)| !group.estimated.contains(*key)).map(|(key, size)| (key.clone(), *size))).collect()
    }

    fn set_budget(&self, group: &str, budget: Option<Budget>) {
        let changed = {
            let mut groups = self.groups.lock();
            let group = groups.entry(group.to_string()).or_default();
            let changed = group.budget != budget;
            group.budget = budget;
            changed
        };
        if changed {
            self.changed.notify_waiters();
        }
    }

    /// Whether `key` is loaded (a row of it is in the table, and it is not
    /// being unloaded).
    fn is_loaded(&self, key: &ModelKey) -> bool {
        self.groups.lock().get(&key.group).is_some_and(|group| group.rows.contains_key(key) && !group.evicting.contains(key))
    }

    /// Whether a use of `key` would be granted at once, with nothing
    /// unloaded and nobody ahead of it: it is loaded, or there is room beside
    /// what is.
    fn fits_now(&self, key: &ModelKey) -> bool {
        let mut groups = self.groups.lock();
        let group = groups.entry(key.group.clone()).or_default();
        matches!(group.room_for(key), Room::Free) && group.waiting.iter().all(|waiter| waiter.key == *key)
    }

    /// Whether a use of `key` would have to wait for another model that is
    /// currently in use (or being unloaded), or for a waiter ahead of it.
    /// An idle model that would only be unloaded (`Room::Evict`) does not
    /// count as waiting.
    fn would_wait(&self, key: &ModelKey) -> bool {
        let now = Instant::now();
        let mut groups = self.groups.lock();
        let Some(group) = groups.get_mut(&key.group) else {
            return false;
        };
        group.prune(now);
        matches!(group.room_for(key), Room::Busy) || group.waiting.iter().any(|waiter| waiter.key != *key)
    }

    fn loaded_models(&self) -> Vec<LoadedModel> {
        let now = Instant::now();
        let groups = self.groups.lock();
        let mut loaded: Vec<LoadedModel> = groups
            .iter()
            .flat_map(|(name, group)| {
                group.rows.iter().map(move |(key, row)| LoadedModel {
                    group: name.clone(),
                    service: key.service.clone(),
                    model: key.model.clone(),
                    users: row.uses.iter().filter(|used| used.expires.is_none_or(|at| at > now)).count(),
                    size: row.size,
                    loaded_seconds: now.saturating_duration_since(row.loaded_at).as_secs(),
                })
            })
            .collect();
        loaded.sort_by(|a, b| (&a.group, &a.service, &a.model).cmp(&(&b.group, &b.service, &b.model)));
        loaded
    }

    fn device_totals(&self) -> HashMap<String, u64> {
        self.groups.lock().iter().filter_map(|(name, group)| group.budget.map(|budget| (name.clone(), budget.total))).collect()
    }

    /// The models and the waiters of each group.
    pub(super) fn snapshot(&self) -> HashMap<String, GroupModels> {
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
                            size: row.size,
                            idle_seconds: live.is_empty().then(|| now.saturating_duration_since(row.last_used).as_secs()),
                            // Only batch work gives way: a job or an interactive call runs to its end
                            // (batch-preemption-2026-11-29.md).
                            yield_requested: live.iter().any(|used| used.class == LeaseClass::Batch && group.yield_requested(key, used.class)),
                        }
                    })
                    .collect();
                models.sort_by(|a, b| (&a.service, &a.model).cmp(&(&b.service, &b.model)));
                (name.clone(), GroupModels { models, waiting: group.waiting.len(), budget: group.budget.map(Budget::available) })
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
    /// work steps aside for the more urgent).
    pub fn yield_requested(&self) -> bool {
        self.groups.models.yield_requested(&self.key, &self.id)
    }

    /// [`GpuGroups::asked_to_yield`] for this use.
    pub async fn asked_to_yield(&self, by: LeaseClass) -> bool {
        self.groups.asked_to_yield(&self.key, &self.id, by).await
    }
}

impl Drop for ModelUse<'_> {
    fn drop(&mut self) {
        self.groups.models.release(&self.id, None);
    }
}

impl GpuGroups {
    /// Every model the table holds, by group.
    pub fn loaded_models(&self) -> Vec<LoadedModel> {
        self.models.loaded_models()
    }

    /// The memory of each group's device, in bytes (before the margin), where it is known.
    pub fn device_totals(&self) -> HashMap<String, u64> {
        self.models.device_totals()
    }

    /// A use of `key` for this process, waiting up to `wait` for the group
    /// (rules in the module). `None` when it was not granted in time. Do not
    /// ask for a second model while holding a use of the first one: the
    /// second waits for the first to be given back.
    pub async fn use_model(&self, key: &ModelKey, class: LeaseClass, wait: Duration) -> Option<ModelUse<'_>> {
        self.use_model_noting(key, class, wait, |_| {}).await.map(|(used, _)| used)
    }

    /// [`Self::use_model`] that says how it waits: `on_wait` hears how many requests are ahead
    /// (`ModelWait::Queued`) and again whenever that changes, and when this request is the one that unloads
    /// what is in its way (`ModelWait::Loading`). With the use comes whether the model was not in the
    /// group's table before it (its server loads it for this use).
    pub async fn use_model_noting(&self, key: &ModelKey, class: LeaseClass, wait: Duration, mut on_wait: impl FnMut(ModelWait) + Send) -> Option<(ModelUse<'_>, bool)> {
        let (id, fresh) = self.models.acquire(key, class, None, None, wait, &mut on_wait).await?;
        Some((ModelUse { groups: self, key: key.clone(), id }, fresh))
    }

    /// A use of `key` for `holder` (a window): it lapses after
    /// `lease` without a renewal ([`Self::renew_model`]). The id to renew
    /// and give back with.
    pub async fn use_model_leased(&self, key: &ModelKey, class: LeaseClass, holder: &str, lease: Duration, wait: Duration) -> Option<String> {
        self.models.acquire(key, class, Some(holder), Some(lease), wait, &mut |_| {}).await.map(|(id, _)| id)
    }

    /// Waits until a request of `by` or a more urgent class waits for another
    /// model of the group than `key`, which the use `id` is of a less urgent
    /// class than: `true` then, `false` once the use is not held any more.
    /// Heard as the request comes into the queue, not at a renewal
    /// (batch-preemption-2026-11-29.md).
    pub async fn asked_to_yield(&self, key: &ModelKey, id: &str, by: LeaseClass) -> bool {
        loop {
            let (queued, changed) = (self.models.queued.notified(), self.models.changed.notified());
            tokio::pin!(queued, changed);
            queued.as_mut().enable();
            changed.as_mut().enable();
            match self.models.urgency(key, id) {
                None => return false,
                Some(Some(class)) if class <= by => return true,
                Some(_) => {}
            }
            tokio::select! {
                _ = &mut queued => {}
                _ = &mut changed => {}
                _ = tokio::time::sleep(RECHECK) => {}
            }
        }
    }

    /// Extends the use `id` of `holder` by `lease`.
    pub fn renew_model(&self, id: &str, holder: &str, lease: Duration) -> ModelRenewed {
        self.models.renew(id, holder, lease)
    }

    /// Gives back the use `id` of `holder`.
    pub fn release_model(&self, id: &str, holder: &str) {
        self.models.release(id, Some(holder));
    }

    /// Takes `key` out of the table when its service says it is not loaded
    /// (see [`ModelTable::forget_unloaded`]): `read_at` is when the reading
    /// of the service's status began. Whether the model was forgotten.
    pub fn forget_unloaded(&self, key: &ModelKey, read_at: Instant) -> bool {
        self.models.forget_unloaded(key, read_at)
    }

    /// Adds `key` to the table, idle, when its service says it is loaded and the
    /// table has no row of it (see [`ModelTable::observe_loaded`]): `read_at`
    /// is when the reading of the service's status began. Whether a row was
    /// added.
    pub fn observe_loaded(&self, key: &ModelKey, read_at: Instant) -> bool {
        self.models.observe_loaded(key, read_at)
    }

    /// States what the models of `group` may take: the device's memory and
    /// what is kept for the rest of the machine. Given again, it replaces
    /// what was said (the memory is read again, or the operator's setting
    /// changed); `None` takes it back (rule 4 is then the one-at-a-time form).
    pub fn set_budget(&self, group: &str, total_bytes: Option<u64>, margin_bytes: u64) {
        self.models.set_budget(group, total_bytes.map(|total| Budget { total, margin: margin_bytes }));
    }

    /// Tells the table what `key` takes on the device (the server says: the
    /// bytes in video memory). It is the size the model is taken to have the
    /// next time it is loaded, too.
    pub fn observe_size(&self, key: &ModelKey, size_bytes: u64) {
        self.models.observe_size(key, size_bytes);
    }

    /// An estimate of what `key` takes, from a run before this one (the router
    /// keeps what it saw across a restart), for a model no server has said the
    /// size of yet: the first size a server says ([`Self::observe_size`])
    /// replaces it, and one already seen is never replaced by it. With the
    /// estimate, the first use of a model beside a busy one is granted at once
    /// when both fit, instead of waiting for the busy one to finish
    /// (rule 4 needs both sizes). Whether it was taken.
    pub fn seed_size(&self, key: &ModelKey, size_bytes: u64) -> bool {
        self.models.seed_size(key, size_bytes)
    }

    /// Takes back the estimate [`Self::seed_size`] gave `key`: the model is not
    /// what it was an estimate of. A size a server said stays.
    pub fn drop_estimate(&self, key: &ModelKey) -> bool {
        self.models.drop_estimate(key)
    }

    /// The sizes servers said ([`Self::observe_size`]), without the estimates:
    /// what is worth keeping across a restart.
    pub fn seen_sizes(&self) -> Vec<(ModelKey, u64)> {
        self.models.seen_sizes()
    }

    /// Whether `key` is loaded: a use of it takes nothing to load.
    pub fn is_loaded(&self, key: &ModelKey) -> bool {
        self.models.is_loaded(key)
    }

    /// Whether a use of `key` would be granted at once: loaded, or room
    /// beside what is loaded, and no other model waits ahead of it. The window
    /// scheduler asks it to see whether a demand displaces anything.
    pub fn fits_now(&self, key: &ModelKey) -> bool {
        self.models.fits_now(key)
    }

    /// Whether a use of `key` would wait for another model in use on its group
    /// (or being unloaded, or already waiting in the queue).
    pub fn would_wait(&self, key: &ModelKey) -> bool {
        self.models.would_wait(key)
    }

    /// The one who unloads: given once; a second is ignored.
    pub fn set_evictor(&self, evictor: Arc<dyn Evictor>) {
        let _ = self.models.evictor.set(evictor);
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
    /// made to take long, and the next `refusals` unloads not to be granted
    /// (the server still holds the model).
    #[derive(Default)]
    struct Recorder {
        evicted: Mutex<Vec<String>>,
        slow: std::sync::atomic::AtomicBool,
        refusals: std::sync::atomic::AtomicU32,
    }

    #[async_trait::async_trait]
    impl Evictor for Recorder {
        async fn evict(&self, key: &ModelKey) -> bool {
            if self.slow.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
            self.evicted.lock().push(key.model.clone());
            self.refusals.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(1)).is_err()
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

    /// A request that waits is told how many are ahead of it, and again when that changes; one that
    /// makes room is told it loads; and the use says whether the model was loaded for it.
    #[tokio::test(start_paused = true)]
    async fn a_request_that_waits_is_told_how_it_waits() {
        let (gpu, recorder) = table();
        let (first, fresh) = gpu.use_model_noting(&key("gemma4"), LeaseClass::Interactive, WAIT, |_| panic!("granted at once: nothing to tell")).await.unwrap();
        assert!(fresh, "the model was not in the table");
        let (again, fresh) = gpu.use_model_noting(&key("gemma4"), LeaseClass::Interactive, WAIT, |_| panic!("loaded: nothing to tell")).await.unwrap();
        assert!(!fresh, "it was loaded already");
        drop(again);
        // Another model waits for the first, which is in use.
        let told = Mutex::new(Vec::new());
        let qwen = key("qwen");
        let waiting = gpu.use_model_noting(&qwen, LeaseClass::Interactive, WAIT, |wait| told.lock().push(wait));
        tokio::pin!(waiting);
        tokio::select! {
            _ = &mut waiting => panic!("it was granted while the other model was in use"),
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        assert_eq!(*told.lock(), [ModelWait::Queued { ahead: 0 }], "in the queue with nobody before it");
        drop(first);
        let (_, fresh) = waiting.await.unwrap();
        assert!(fresh, "its model is loaded for it");
        assert_eq!(*told.lock(), [ModelWait::Queued { ahead: 0 }, ModelWait::Loading], "it unloaded what was in its way");
        assert_eq!(*recorder.evicted.lock(), ["gemma4"]);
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
    /// and the first is unloaded; only one model is loaded.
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

    /// A model whose server did not let go (Strata busy with the turn it was
    /// stopped in, or still starting) stays in the table, and nothing else is
    /// loaded beside it: the waiter asks again until the server lets go
    /// (model-switch-unload-refused-2026-12-02.md).
    #[tokio::test(start_paused = true)]
    async fn a_model_its_server_still_holds_keeps_the_room_until_it_lets_go() {
        let (gpu, recorder) = table();
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        recorder.refusals.store(2, Ordering::Relaxed);
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::Interactive, WAIT).await.map(|used| used.key().model.clone()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiter.is_finished(), "not granted while gemma4 is held");
        let models: Vec<String> = gpu.snapshot().into_iter().flat_map(|group| group.models).map(|snapshot| snapshot.model).collect();
        assert_eq!(models, ["gemma4"], "gemma4 stays in the table");
        // The status round reads `loaded: false` (a Strata that starts says so): the model stays.
        assert!(!gpu.forget_unloaded(&key("gemma4"), Instant::now()), "a model whose unload was refused is not forgotten on a status");
        assert_eq!(waiter.await.unwrap().as_deref(), Some("qwen"), "granted once the server let go");
        assert_eq!(*recorder.evicted.lock(), ["gemma4", "gemma4", "gemma4"], "asked again until it let go");
        let models: Vec<String> = gpu.snapshot().into_iter().flat_map(|group| group.models).map(|snapshot| snapshot.model).collect();
        assert_eq!(models, ["qwen"]);
    }

    /// A server that never lets go: the waiter gives up at its deadline (the
    /// caller hears `model_busy`), and the model is still in the table for the
    /// next one to unload.
    #[tokio::test(start_paused = true)]
    async fn a_model_that_is_never_let_go_ends_the_wait_at_its_deadline() {
        let (gpu, recorder) = table();
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        recorder.refusals.store(u32::MAX, Ordering::Relaxed);
        let started = Instant::now();
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::from_secs(10)).await.is_none());
        let waited = started.elapsed();
        assert!(waited >= Duration::from_secs(10) && waited < Duration::from_secs(13), "{waited:?}");
        assert!(recorder.evicted.lock().len() >= 3, "asked again while it waited: {:?}", recorder.evicted.lock());
        let models: Vec<String> = gpu.snapshot().into_iter().flat_map(|group| group.models).map(|snapshot| snapshot.model).collect();
        assert_eq!(models, ["gemma4"]);
        // Let go: the model leaves, and the round may forget what it says is gone again.
        recorder.refusals.store(0, Ordering::Relaxed);
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, WAIT).await.is_some());
        assert!(gpu.is_loaded(&key("qwen")) && !gpu.is_loaded(&key("gemma4")));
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
    /// model: only that, not for the same model, not for an equal class.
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
        let shown = gpu.snapshot().into_iter().flat_map(|group| group.models).find(|snapshot| snapshot.model == "gemma4").unwrap();
        assert!(!shown.yield_requested, "the board does not say a job gives way: it runs to its end");
        drop(job);
        waiter.await.unwrap().unwrap();

        // The embedding model is a model like these: its batch use is asked to
        // let go for a more urgent model that waits.
        let batch = gpu.use_model(&embedding(), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("other"), LeaseClass::Interactive, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(batch.yield_requested(), "an embedding's batch work gives way too");
        drop(batch);
        waiter.await.unwrap().unwrap();
    }

    /// A use that waits to be asked to yield hears it as soon as a request of
    /// the class it names waits for another model, not for a less urgent one,
    /// and stops waiting once it is given back.
    #[tokio::test(start_paused = true)]
    async fn a_use_hears_at_once_that_a_more_urgent_request_waits() {
        let (gpu, _recorder) = table();
        let batch = gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        let mut interactive = Box::pin(batch.asked_to_yield(LeaseClass::Interactive));
        let job = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::UserJob, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(futures::FutureExt::now_or_never(&mut interactive).is_none(), "a job is not interactive");
        assert!(batch.asked_to_yield(LeaseClass::UserJob).await, "but a job is asked for");
        let chat = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::Interactive, WAIT).await.map(|_| ()) })
        };
        assert!(tokio::time::timeout(Duration::from_secs(1), &mut interactive).await.expect("heard before a recheck"));
        drop(interactive);
        let (key_of, id) = (batch.key().clone(), batch.id.clone());
        drop(batch);
        chat.await.unwrap().unwrap();
        job.await.unwrap().unwrap();
        assert!(!gpu.asked_to_yield(&key_of, &id, LeaseClass::Interactive).await, "a use given back is not asked");
    }

    /// With a budget, a waiter that makes its room by unloading an idle model
    /// does not ask a batch use to yield, not even for the moment it unloads:
    /// only one that needs the batch model's room does.
    #[tokio::test(start_paused = true)]
    async fn only_a_waiter_that_needs_the_room_asks_a_batch_use_to_yield() {
        let (gpu, recorder) = table();
        gpu.set_budget("gpu1", Some(12 << 30), 0);
        for (model, gb) in [("m1", 6u64), ("m2", 5), ("m3", 4), ("big", 10)] {
            gpu.observe_size(&key(model), gb << 30);
        }
        let batch = gpu.use_model(&key("m1"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        // m3 is loaded and idle; m1 and m3 take 10 of 12, and m2 (5) fits once m3 goes.
        drop(gpu.use_model(&key("m3"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        let watch = {
            let (gpu, key, id) = (gpu.clone(), key("m1"), batch.id.clone());
            tokio::spawn(async move { gpu.asked_to_yield(&key, &id, LeaseClass::Interactive).await })
        };
        tokio::task::yield_now().await;
        // m3 takes long to unload: m2 waits in the queue all that time.
        recorder.slow.store(true, Ordering::Relaxed);
        let chat = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("m2"), LeaseClass::Interactive, WAIT).await.map(drop) })
        };
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(gpu.snapshot()[0].model_waiting, 1, "m2 waits while m3 is unloaded");
        assert!(!watch.is_finished() && !batch.yield_requested(), "m1 is not in m2's way");
        chat.abort();
        let _ = chat.await;
        recorder.slow.store(false, Ordering::Relaxed);
        // A model that needs m1's room does ask it.
        let big = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("big"), LeaseClass::Interactive, WAIT).await.map(drop) })
        };
        assert!(tokio::time::timeout(Duration::from_secs(1), watch).await.expect("heard at once").unwrap(), "big needs m1's room");
        drop(batch);
        big.await.unwrap().expect("granted");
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

    fn embedding() -> ModelKey {
        ModelKey::new("gpu1", "embedding", "bge-m3")
    }

    /// The embedding model is loaded when it is used and unloaded for another
    /// model, as any model is; the size it is given is kept for its row.
    #[tokio::test(start_paused = true)]
    async fn the_embedding_model_is_unloaded_for_another_model_like_any_model() {
        let (gpu, recorder) = table();
        drop(gpu.use_model(&embedding(), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        gpu.observe_size(&embedding(), 600_000_000);
        assert!(gpu.is_loaded(&embedding()), "loaded by its use");
        let shown = gpu.snapshot().into_iter().flat_map(|group| group.models).find(|snapshot| snapshot.model == "bge-m3").unwrap();
        assert_eq!((shown.users, shown.size), (0, Some(600_000_000)));
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        assert_eq!(*recorder.evicted.lock(), ["bge-m3"], "it counts as the one model of the group");
        assert!(!gpu.is_loaded(&embedding()));
        drop(gpu.use_model(&embedding(), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert_eq!(*recorder.evicted.lock(), ["bge-m3", "gemma4"], "and it takes the room back from the other like any model");
    }

    /// A use of the embedding model keeps it loaded: nothing is unloaded under
    /// a search, and the model that wants the room waits for the use to end.
    #[tokio::test(start_paused = true)]
    async fn the_embedding_model_in_use_is_not_unloaded() {
        let (gpu, recorder) = table();
        let used = gpu.use_model(&embedding(), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::from_secs(20)).await.is_none(), "waits, then gives up");
        assert!(recorder.evicted.lock().is_empty());
        assert_eq!(users(&gpu, "bge-m3"), Some(1));
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("gemma4"), LeaseClass::Interactive, WAIT).await.map(|used| used.key().model.clone()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiter.is_finished());
        drop(used);
        assert_eq!(waiter.await.unwrap().as_deref(), Some("gemma4"));
        assert_eq!(*recorder.evicted.lock(), ["bge-m3"]);
    }

    /// The search's embedding is in the queue like any model's use, by class:
    /// it passes a waiter of a less urgent class (when it is loaded, the model
    /// takes nothing the waiter needs), and stands behind one of its own class
    /// that came first.
    #[tokio::test(start_paused = true)]
    async fn the_embedding_models_use_is_queued_by_class_like_any_other() {
        let (gpu, _recorder) = sized();
        gpu.observe_size(&embedding(), GB);
        drop(gpu.use_model(&embedding(), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        let held = gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap();
        // qwen (8 GB) cannot go in beside gemma4 (6): it waits for it.
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::UserJob, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        let embed = |class| {
            let gpu = gpu.clone();
            async move { gpu.use_model(&embedding(), class, Duration::ZERO).await.is_some() }
        };
        assert!(embed(LeaseClass::Interactive).await, "a search goes first, as a use of a loaded model does");
        assert!(!embed(LeaseClass::UserJob).await, "the same class waits behind the waiter that came first");
        assert!(!embed(LeaseClass::Batch).await, "a less urgent one too");
        drop(held);
        waiter.await.unwrap().unwrap();
    }

    /// Waiting for the room, the embedding model is served by class with the
    /// other models: a search's embedding takes the room before a batch of
    /// another model that was waiting before it.
    #[tokio::test(start_paused = true)]
    async fn an_interactive_embedding_takes_the_room_before_a_batch_waiter() {
        let (gpu, recorder) = table();
        let first = gpu.use_model(&key("gemma4"), LeaseClass::UserJob, Duration::ZERO).await.unwrap();
        let spawn = |model: ModelKey, class: LeaseClass| {
            let gpu = gpu.clone();
            tokio::spawn(async move {
                let used = gpu.use_model(&model, class, WAIT).await?;
                tokio::time::sleep(Duration::from_secs(1)).await;
                Some(used.key().model.clone())
            })
        };
        let batch = spawn(key("qwen"), LeaseClass::Batch);
        tokio::time::sleep(Duration::from_millis(50)).await;
        let search = spawn(embedding(), LeaseClass::Interactive);
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(first);
        assert_eq!(search.await.unwrap().as_deref(), Some("bge-m3"));
        assert!(!batch.is_finished(), "the batch waited behind the search's embedding");
        assert_eq!(batch.await.unwrap().as_deref(), Some("qwen"));
        assert_eq!(*recorder.evicted.lock(), ["gemma4", "bge-m3"]);
    }

    /// A model its service says is not loaded leaves the table when nobody
    /// uses it and nobody did since the status was read; the size it was seen
    /// to take stays. One in use, one used after the read began (its status
    /// cannot say what was loaded for that use), and one that is being
    /// unloaded are left alone.
    #[tokio::test(start_paused = true)]
    async fn an_idle_model_its_service_says_is_not_loaded_is_forgotten() {
        let (gpu, recorder) = sized();
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        let held = gpu.use_model(&whisper(), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        tokio::time::advance(Duration::from_secs(10)).await;
        let read_at = Instant::now();
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(!gpu.forget_unloaded(&whisper(), read_at), "in use");
        assert!(gpu.forget_unloaded(&key("gemma4"), read_at));
        assert!(!gpu.is_loaded(&key("gemma4")));
        assert!(!gpu.forget_unloaded(&key("gemma4"), read_at), "not there any more");
        // Its room is free at once, and its size is still known: qwen (8) goes in beside
        // whisper (3, in use) without unloading anything (3 + 8 <= 11.5).
        drop(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert!(recorder.evicted.lock().is_empty(), "{:?}", recorder.evicted.lock());
        // Used after the read began: left.
        let read_at = Instant::now();
        tokio::time::advance(Duration::from_secs(1)).await;
        drop(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert!(!gpu.forget_unloaded(&key("qwen"), read_at), "used since the status was read");
        assert!(gpu.is_loaded(&key("qwen")));
        drop(held);
    }

    /// A model its service says is loaded, and the table has no row of, is added
    /// idle (a restart of the router, a load nobody here asked for), with the size
    /// it was seen to take; one already in the table is left as it is; one that
    /// left the table after the status began to be read is not brought back by
    /// that status.
    #[tokio::test(start_paused = true)]
    async fn a_model_its_service_says_is_loaded_takes_its_room_in_the_table() {
        let (gpu, recorder) = sized();
        let read_at = Instant::now();
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(gpu.observe_loaded(&key("gemma4"), read_at));
        assert!(gpu.is_loaded(&key("gemma4")));
        assert_eq!(users(&gpu, "gemma4"), Some(0), "idle");
        let shown = gpu.snapshot().into_iter().flat_map(|group| group.models).find(|snapshot| snapshot.model == "gemma4").unwrap();
        assert_eq!(shown.size, Some(6 * GB), "the size it was seen to take");
        assert!(!gpu.observe_loaded(&key("gemma4"), read_at), "already there");
        // Its room counts: qwen (8) does not fit beside it (6) and unloads it.
        drop(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert_eq!(*recorder.evicted.lock(), ["gemma4"]);
        // It left after this status began to be read: the status is of before.
        assert!(!gpu.observe_loaded(&key("gemma4"), read_at), "unloaded since");
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(gpu.observe_loaded(&key("gemma4"), Instant::now()), "a later status says it is loaded again");
    }

    /// A model that is being unloaded is not forgotten by a status (the
    /// unload takes it out when it is done, or leaves it if it is dropped).
    #[tokio::test(start_paused = true)]
    async fn a_model_being_unloaded_is_not_forgotten_under_the_unload() {
        let (gpu, recorder) = table();
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Batch, Duration::ZERO).await.unwrap());
        recorder.slow.store(true, Ordering::Relaxed);
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::Batch, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        let read_at = Instant::now();
        assert!(!gpu.forget_unloaded(&key("gemma4"), read_at), "being unloaded: the unload's to take out");
        waiter.abort();
        let _ = waiter.await;
    }

    /// A leased use lapses without renewals, is kept by them, and is given
    /// back by its holder.
    #[tokio::test(start_paused = true)]
    async fn a_leased_use_lapses_unless_it_is_renewed() {
        let (gpu, recorder) = table();
        let lease = Duration::from_secs(10);
        let id = gpu.use_model_leased(&key("gemma4"), LeaseClass::Batch, "window-1", lease, Duration::ZERO).await.unwrap();
        tokio::time::advance(Duration::from_secs(8)).await;
        assert_eq!(gpu.renew_model(&id, "window-1", lease), ModelRenewed { renewed: true, yield_requested: false });
        assert!(!gpu.renew_model(&id, "someone-else", lease).renewed, "another holder does not renew it");
        tokio::time::advance(Duration::from_secs(8)).await;
        assert_eq!(users(&gpu, "gemma4"), Some(1), "renewed, so it still holds");
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.is_none());
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(!gpu.renew_model(&id, "window-1", lease).renewed, "it lapsed");
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.is_some());
        assert_eq!(*recorder.evicted.lock(), ["gemma4"]);

        let id = gpu.use_model_leased(&key("qwen"), LeaseClass::Batch, "window-1", lease, Duration::ZERO).await.unwrap();
        gpu.release_model(&id, "someone-else");
        assert_eq!(users(&gpu, "qwen"), Some(1), "only the holder gives it back");
        gpu.release_model(&id, "window-1");
        assert_eq!(users(&gpu, "qwen"), Some(0));
    }

    /// The renewal of a leased use tells the batch to let go.
    #[tokio::test(start_paused = true)]
    async fn a_renewal_tells_the_batch_to_yield() {
        let (gpu, _recorder) = table();
        let lease = Duration::from_secs(10);
        let id = gpu.use_model_leased(&key("gemma4"), LeaseClass::Batch, "window-1", lease, Duration::ZERO).await.unwrap();
        let waiter = {
            let gpu = gpu.clone();
            tokio::spawn(async move { gpu.use_model(&key("qwen"), LeaseClass::Interactive, WAIT).await.map(|_| ()) })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(gpu.renew_model(&id, "window-1", lease).yield_requested);
        gpu.release_model(&id, "window-1");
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

    const GB: u64 = 1 << 30;

    /// The sizes the tests of rule 4 give: a 12 GB device with 512 MB kept
    /// for the machine. `gemma4` (6 GB) and `whisper` (3 GB) fit beside each
    /// other; `qwen` (8 GB) does not fit beside `gemma4`.
    fn sized() -> (Arc<GpuGroups>, Arc<Recorder>) {
        let (gpu, recorder) = table();
        gpu.set_budget("gpu1", Some(12 * GB), GB / 2);
        gpu.observe_size(&key("gemma4"), 6 * GB);
        gpu.observe_size(&ModelKey::new("gpu1", "whisper", ""), 3 * GB);
        gpu.observe_size(&key("qwen"), 8 * GB);
        (gpu, recorder)
    }

    fn whisper() -> ModelKey {
        ModelKey::new("gpu1", "whisper", "")
    }

    /// Rule 4, sized: two models whose sizes fit the budget are loaded
    /// together, and nothing is unloaded for the second.
    #[tokio::test(start_paused = true)]
    async fn two_models_that_fit_the_budget_are_loaded_together() {
        let (gpu, recorder) = sized();
        let first = gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        let second = gpu.use_model(&whisper(), LeaseClass::Interactive, Duration::ZERO).await.expect("beside the first, at once");
        assert!(recorder.evicted.lock().is_empty());
        assert_eq!((users(&gpu, "gemma4"), users(&gpu, "")), (Some(1), Some(1)));
        assert_eq!(gpu.snapshot()[0].budget, Some(12 * GB - GB / 2));
        // A third that does not fit beside both waits for them.
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::from_secs(5)).await.is_none());
        drop((first, second));
    }

    /// What does not fit the budget goes in when the models in the way are
    /// idle: the one used longest ago goes first, and only as many as it takes.
    #[tokio::test(start_paused = true)]
    async fn the_idle_model_used_longest_ago_makes_room() {
        let (gpu, recorder) = sized();
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        tokio::time::advance(Duration::from_secs(10)).await;
        drop(gpu.use_model(&whisper(), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        tokio::time::advance(Duration::from_secs(10)).await;
        // qwen (8) needs 11.5 - 8 = 3.5 GB freed of the 9 in use: gemma4 (6) is
        // the older, and its leaving is enough.
        let used = gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert_eq!(*recorder.evicted.lock(), ["gemma4"], "whisper stays: it was not in the way");
        assert_eq!(users(&gpu, ""), Some(0), "whisper is still loaded");
        drop(used);
    }

    /// A model in use is not unloaded to make room, sized or not.
    #[tokio::test(start_paused = true)]
    async fn a_model_in_use_keeps_its_room_under_a_budget() {
        let (gpu, recorder) = sized();
        let held = gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::from_secs(5)).await.is_none());
        assert!(recorder.evicted.lock().is_empty());
        drop(held);
        assert!(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.is_some());
        assert_eq!(*recorder.evicted.lock(), ["gemma4"]);
    }

    /// The embedding model counts against the budget by the size its service
    /// says, and is unloaded for room like any idle model, the one used
    /// longest ago first.
    #[tokio::test(start_paused = true)]
    async fn the_embedding_model_takes_its_size_from_the_budget_and_goes_by_age() {
        let (gpu, recorder) = sized();
        gpu.observe_size(&embedding(), GB);
        drop(gpu.use_model(&embedding(), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        tokio::time::advance(Duration::from_secs(10)).await;
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        tokio::time::advance(Duration::from_secs(10)).await;
        // 1 + 6 + 3 = 10 <= 11.5: whisper joins the two.
        drop(gpu.use_model(&whisper(), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert!(recorder.evicted.lock().is_empty());
        tokio::time::advance(Duration::from_secs(10)).await;
        // qwen (8) needs 10 + 8 - 11.5 = 6.5 GB freed: the embedding model (1), the
        // oldest, is not enough; gemma4 (6) is next, and whisper stays.
        drop(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert_eq!(*recorder.evicted.lock(), ["bge-m3", "gemma4"], "the embedding model first, as the one used longest ago");
        assert_eq!(users(&gpu, ""), Some(0), "whisper is still loaded");
    }

    /// An estimate read back from the last run (embedding-not-resident-e7-2026-11-15.md)
    /// stands for a size no server has said yet: the embedding model is loaded
    /// beside a chat model that is in use, which without it waits for the chat.
    /// A size that was seen replaces the estimate and is never replaced by one.
    #[tokio::test(start_paused = true)]
    async fn an_estimate_stands_for_a_size_until_a_server_says_it() {
        let (gpu, recorder) = table();
        gpu.set_budget("gpu1", Some(12 * GB), GB / 2);
        gpu.observe_size(&key("gemma4"), 6 * GB);
        let chat = gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        // Nothing says what the embedding model takes: it waits for the chat to end.
        assert!(gpu.use_model(&embedding(), LeaseClass::Interactive, Duration::from_secs(2)).await.is_none());

        assert!(gpu.seed_size(&embedding(), GB), "taken");
        assert!(gpu.seen_sizes().iter().all(|(seen, _)| *seen != embedding()), "an estimate is not a size that was seen");
        let beside = gpu.use_model(&embedding(), LeaseClass::Interactive, Duration::ZERO).await;
        assert!(beside.is_some(), "6 + 1 GB fit: beside the chat at once");
        assert!(recorder.evicted.lock().is_empty());
        drop(beside);

        // The server says another size: it replaces the estimate, and counts as seen.
        gpu.observe_size(&embedding(), 7 * GB);
        assert!(gpu.seen_sizes().contains(&(embedding(), 7 * GB)));
        assert!(!gpu.seed_size(&embedding(), GB), "an estimate never replaces a size that was seen");
        assert!(!gpu.drop_estimate(&embedding()), "nor does taking an estimate back remove one that was seen");
        assert!(gpu.seen_sizes().contains(&(embedding(), 7 * GB)));
        drop(chat);
    }

    /// A model that is not what the estimate was of has it taken back: the
    /// room is judged as unknown again (one at a time).
    #[tokio::test(start_paused = true)]
    async fn an_estimate_taken_back_is_unknown_again() {
        let (gpu, _recorder) = table();
        gpu.set_budget("gpu1", Some(12 * GB), GB / 2);
        gpu.observe_size(&key("gemma4"), 6 * GB);
        gpu.seed_size(&embedding(), GB);
        let _chat = gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(gpu.fits_now(&embedding()));
        assert!(gpu.drop_estimate(&embedding()));
        assert!(!gpu.fits_now(&embedding()), "no size: waits for the chat");
        assert!(!gpu.drop_estimate(&embedding()), "once");
    }

    /// Without a size for the model, or for a model that is loaded, the
    /// group keeps to one at a time as before; a size learnt is kept after
    /// the model is unloaded.
    #[tokio::test(start_paused = true)]
    async fn an_unknown_size_keeps_the_one_at_a_time_rule() {
        let (gpu, recorder) = table();
        gpu.set_budget("gpu1", Some(12 * GB), GB / 2);
        gpu.observe_size(&key("gemma4"), 6 * GB);
        // `whisper` has no size: gemma4 goes for it.
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        drop(gpu.use_model(&whisper(), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert_eq!(*recorder.evicted.lock(), ["gemma4"]);
        // Its size is learnt while it is loaded, and kept when it is gone.
        gpu.observe_size(&whisper(), 3 * GB);
        drop(gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert_eq!(recorder.evicted.lock().len(), 1, "both sizes are known: gemma4 comes in beside whisper");
        // A budget taken back: one at a time again.
        gpu.set_budget("gpu1", None, 0);
        drop(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert_eq!(recorder.evicted.lock().len(), 3);
    }

    /// A model that would not fit the budget even alone is taken one at a
    /// time, not kept out for good.
    #[tokio::test(start_paused = true)]
    async fn a_model_larger_than_the_budget_is_not_kept_out() {
        let (gpu, recorder) = table();
        gpu.set_budget("gpu1", Some(4 * GB), 0);
        gpu.observe_size(&key("gemma4"), 6 * GB);
        gpu.observe_size(&key("qwen"), GB);
        drop(gpu.use_model(&key("qwen"), LeaseClass::Interactive, Duration::ZERO).await.unwrap());
        assert!(gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.is_some());
        assert_eq!(*recorder.evicted.lock(), ["qwen"]);
    }

    /// `fits_now` says whether a use needs nothing unloaded and nobody ahead.
    #[tokio::test(start_paused = true)]
    async fn fits_now_says_whether_a_use_displaces_anything() {
        let (gpu, _recorder) = sized();
        let held = gpu.use_model(&key("gemma4"), LeaseClass::Interactive, Duration::ZERO).await.unwrap();
        assert!(gpu.fits_now(&key("gemma4")), "loaded");
        assert!(gpu.fits_now(&whisper()), "room beside it");
        assert!(!gpu.fits_now(&key("qwen")), "the other model is in the way");
        drop(held);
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
}
