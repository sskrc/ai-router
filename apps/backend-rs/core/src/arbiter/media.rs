//! The arbiter's media pool: admission control for CPU-heavy media work
//! (everything that shells out to ffmpeg / ImageMagick).
//!
//! Every such job takes a slot here first, so the number of transcodes running
//! at once is bounded no matter how many triggers fire. When slots are scarce
//! the queue is drained by class, not first-come-first-served:
//!
//! 1. [`MediaJobClass::ConvertImage`] — the conversion tool, image input. The
//!    user is waiting and these finish in seconds.
//! 2. [`MediaJobClass::ConvertMedia`] — the conversion tool, video/audio.
//! 3. [`MediaJobClass::Thumbnail`] — upload pipeline, grid thumbnails.
//! 4. [`MediaJobClass::Preview`] — upload pipeline, previews / HEIC PNGs.
//! 5. [`MediaJobClass::Storyboard`] — a video's seek-bar frames.
//! 6. [`MediaJobClass::Index`] — RAG and photo index frame/audio extraction.
//!
//! Waiters of the same class are served in arrival order, so a long queue of
//! previews cannot reorder itself around a newer preview.
//!
//! There is one pool, the backend's arbiter's. Another process (the RAG index
//! worker) borrows its slots through the backend's internal API instead of
//! keeping a pool of its own, which neither knew about the other's jobs nor
//! put the index extraction behind them (PA-203): [`LeaseTable`] lends them,
//! [`RemoteGate`] borrows them, and [`acquire`] picks the one this process
//! was set up with ([`use_backend_gate`]). The Whisper service keeps none:
//! its callers cut the audio out in a slot of this pool and send it the
//! small FLAC, which it only decodes.

use super::protocol::{path, MediaLeaseGrant, MediaLeaseRef, MediaLeaseRequest};
use parking_lot::Mutex;
use std::collections::{BinaryHeap, HashMap};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::oneshot;

/// Upper bound on the slot count; more parallel transcodes than this only
/// trade throughput for latency on every one of them.
const MAX_MEDIA_JOB_SLOTS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MediaJobClass {
    /// Conversion tool, image input: fastest and explicitly user-initiated.
    ConvertImage,
    /// Conversion tool, video/audio input.
    ConvertMedia,
    /// Upload pipeline: file-grid thumbnails.
    Thumbnail,
    /// Upload pipeline: photo/video previews, HEIC high-quality PNGs, face crops.
    Preview,
    /// A video's storyboard: the frames the seek bar shows on hover. Behind
    /// the previews (a viewer waits for those), ahead of the index.
    Storyboard,
    /// RAG / photo index frame and audio extraction.
    Index,
}

impl MediaJobClass {
    /// The conversion tool's classes. They go ahead of everything else for a
    /// slot, and a conversion runs for as long as the video is long, so they
    /// may hold only part of the gate (see [`MediaJobGate::convert_cap`],
    /// security-review-2026-10-10.md SD-19).
    fn is_conversion(self) -> bool {
        matches!(self, MediaJobClass::ConvertImage | MediaJobClass::ConvertMedia)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            MediaJobClass::ConvertImage => "convert_image",
            MediaJobClass::ConvertMedia => "convert_media",
            MediaJobClass::Thumbnail => "thumbnail",
            MediaJobClass::Preview => "preview",
            MediaJobClass::Storyboard => "storyboard",
            MediaJobClass::Index => "index",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|class| class.as_str() == name)
    }

    const ALL: [MediaJobClass; 6] = [
        MediaJobClass::ConvertImage,
        MediaJobClass::ConvertMedia,
        MediaJobClass::Thumbnail,
        MediaJobClass::Preview,
        MediaJobClass::Storyboard,
        MediaJobClass::Index,
    ];
}

/// A held slot. Dropping it hands the slot to the highest-priority waiter.
pub struct MediaJobPermit {
    class: MediaJobClass,
    slot: Slot,
}

enum Slot {
    /// A slot of this process's gate.
    Local {
        gate: &'static MediaJobGate,
        /// Set while the permit is being handed to a waiter that turned out
        /// to be gone; see [`MediaJobGate::release`].
        handed_over: bool,
    },
    /// A slot of the backend's gate, borrowed through its internal API.
    Borrowed(Option<BorrowedSlot>),
}

impl MediaJobPermit {
    fn local(gate: &'static MediaJobGate, class: MediaJobClass) -> Self {
        Self {
            class,
            slot: Slot::Local { gate, handed_over: false },
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn class(&self) -> MediaJobClass {
        self.class
    }
}

impl Drop for MediaJobPermit {
    fn drop(&mut self) {
        match &mut self.slot {
            Slot::Local { gate, handed_over } => {
                if !*handed_over {
                    gate.release(self.class);
                }
            }
            Slot::Borrowed(slot) => {
                if let Some(slot) = slot.take() {
                    slot.give_back();
                }
            }
        }
    }
}

struct Waiter {
    class: MediaJobClass,
    seq: u64,
    tx: oneshot::Sender<MediaJobPermit>,
}

/// A caller's place in the queue while it waits. A caller that stops waiting
/// (its future dropped: a timeout, a cancelled job, a borrow request that
/// asks again every `LEASE_WAIT`) leaves the queue at once. It used to stay
/// until a release found it, counted as queued and piling up behind a busy
/// gate (PA-203).
struct QueuedWaiter {
    gate: &'static MediaJobGate,
    class: MediaJobClass,
    seq: u64,
    waiting: bool,
}

impl Drop for QueuedWaiter {
    fn drop(&mut self) {
        if self.waiting {
            // Already handed a permit? Then it is in the channel, and drops
            // with it, giving the slot back.
            self.gate.forget_waiter(self.class, self.seq);
        }
    }
}

impl PartialEq for Waiter {
    fn eq(&self, other: &Self) -> bool {
        self.class == other.class && self.seq == other.seq
    }
}

impl Eq for Waiter {}

impl Ord for Waiter {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // BinaryHeap pops the greatest element, so invert: the most urgent
        // class wins, and within a class the oldest waiter does.
        other
            .class
            .cmp(&self.class)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

impl PartialOrd for Waiter {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Default)]
struct GateState {
    available: usize,
    next_seq: u64,
    waiters: BinaryHeap<Waiter>,
    running: [usize; MediaJobClass::ALL.len()],
    queued: [usize; MediaJobClass::ALL.len()],
}

impl GateState {
    /// How many slots conversions hold now.
    fn converting(&self) -> usize {
        MediaJobClass::ALL.iter().filter(|class| class.is_conversion()).map(|class| self.running[*class as usize]).sum()
    }
}

pub struct MediaJobGate {
    slots: usize,
    /// The most slots conversions may hold at once, however many are free:
    /// half the gate, one at least. They outrank the upload pipeline and the
    /// indexers for a slot, and a long video holds one for hours, so with no
    /// cap a few of them (one user's, or several users') kept every
    /// thumbnail, preview and index extraction waiting until they ended
    /// (SD-19). The rest of the gate is for those.
    convert_cap: usize,
    state: Mutex<GateState>,
}

/// What the pool is doing right now, for the dashboard.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct MediaJobSnapshot {
    pub slots: usize,
    pub running: usize,
    pub queued: usize,
    pub by_class: Vec<MediaClassSnapshot>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct MediaClassSnapshot {
    pub class: String,
    pub running: usize,
    pub queued: usize,
}

pub(super) fn configured_slot_count() -> usize {
    if let Some(value) = crate::env::env_optional_usize("FS_MEDIA_JOB_SLOTS") {
        if value > 0 {
            return value.min(MAX_MEDIA_JOB_SLOTS);
        }
    }

    // ffmpeg threads internally, so half the cores keeps a transcode from
    // starving the rest of the backend while still overlapping two of them.
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, MAX_MEDIA_JOB_SLOTS))
        .unwrap_or(2)
}

impl MediaJobGate {
    pub(super) fn new(slots: usize) -> Self {
        Self {
            slots,
            convert_cap: (slots / 2).max(1),
            state: Mutex::new(GateState {
                available: slots,
                ..GateState::default()
            }),
        }
    }

    /// Wait for a slot. The returned permit holds it until dropped.
    pub async fn acquire(&'static self, class: MediaJobClass) -> MediaJobPermit {
        let (rx, seq) = {
            let mut state = self.state.lock();
            if state.available > 0 && !(class.is_conversion() && state.converting() >= self.convert_cap) {
                state.available -= 1;
                state.running[class as usize] += 1;
                return MediaJobPermit::local(self, class);
            }
            let (tx, rx) = oneshot::channel();
            let seq = state.next_seq;
            state.next_seq += 1;
            state.queued[class as usize] += 1;
            state.waiters.push(Waiter { class, seq, tx });
            (rx, seq)
        };
        let mut queued = QueuedWaiter { gate: self, class, seq, waiting: true };
        let received = rx.await;
        queued.waiting = false;

        match received {
            Ok(permit) => permit,
            // The gate never drops a sender without sending; this is
            // unreachable in practice, but a lost wake-up must not become a
            // silent hang.
            Err(_) => {
                let mut state = self.state.lock();
                state.running[class as usize] += 1;
                drop(state);
                MediaJobPermit::local(self, class)
            }
        }
    }

    /// Takes a waiter that gave up out of the queue.
    fn forget_waiter(&self, class: MediaJobClass, seq: u64) {
        let mut state = self.state.lock();
        let before = state.waiters.len();
        state.waiters.retain(|waiter| waiter.seq != seq);
        if state.waiters.len() < before {
            state.queued[class as usize] = state.queued[class as usize].saturating_sub(1);
        }
    }

    fn release(&'static self, class: MediaJobClass) {
        let mut state = self.state.lock();
        state.running[class as usize] = state.running[class as usize].saturating_sub(1);
        // The most urgent waiter the conversions' share lets in: while they
        // hold all of theirs, a conversion waits for one of them to end, and
        // the slot goes to the next class. Handed back to the queue after.
        let mut held_back = Vec::new();
        loop {
            let Some(waiter) = state.waiters.pop() else {
                for waiter in held_back {
                    state.waiters.push(waiter);
                }
                state.available += 1;
                return;
            };
            if waiter.class.is_conversion() && state.converting() >= self.convert_cap {
                held_back.push(waiter);
                continue;
            }
            for waiter in held_back.drain(..) {
                state.waiters.push(waiter);
            }
            state.queued[waiter.class as usize] =
                state.queued[waiter.class as usize].saturating_sub(1);
            state.running[waiter.class as usize] += 1;
            let permit = MediaJobPermit::local(self, waiter.class);
            match waiter.tx.send(permit) {
                Ok(()) => return,
                Err(mut permit) => {
                    // The waiter gave up between queueing and now. Undo the
                    // hand-over and keep the slot for the next one; the permit
                    // must not run its own Drop or it would re-enter here.
                    state.running[permit.class as usize] =
                        state.running[permit.class as usize].saturating_sub(1);
                    if let Slot::Local { handed_over, .. } = &mut permit.slot {
                        *handed_over = true;
                    }
                }
            }
        }
    }

    pub fn snapshot(&self) -> MediaJobSnapshot {
        let state = self.state.lock();
        MediaJobSnapshot {
            slots: self.slots,
            running: state.running.iter().sum(),
            queued: state.queued.iter().sum(),
            by_class: MediaJobClass::ALL
                .iter()
                .map(|class| MediaClassSnapshot {
                    class: class.as_str().to_string(),
                    running: state.running[*class as usize],
                    queued: state.queued[*class as usize],
                })
                .collect(),
        }
    }
}

/// This process's pool: the arbiter's.
pub fn gate() -> &'static MediaJobGate {
    &super::arbiter().media
}

/// A slot for `class`: from the backend's pool when this process borrows
/// from it ([`use_backend_gate`]), else from this process's.
pub async fn acquire(class: MediaJobClass) -> MediaJobPermit {
    match BACKEND_GATE.get() {
        Some(remote) => remote.acquire(class).await,
        None => gate().acquire(class).await,
    }
}

/// Makes this process borrow its media-job slots from the backend at
/// `internal_api_url` (`.../api/v1/worker`) instead of keeping a gate of
/// its own (PA-203). Called once at startup by processes other than the
/// backend.
///
/// With `listener_owner`, no request leaves for a loopback listener of
/// another uid: the token goes to the backend, which is root's, and not to
/// whoever took its port while it restarted (security-review-2026-10-12.md
/// SE-80).
pub fn use_backend_gate(internal_api_url: String, client: reqwest::Client, listener_owner: Option<u32>) {
    let remote = RemoteGate { listener_owner, ..RemoteGate::new(internal_api_url, client) };
    if BACKEND_GATE.set(remote).is_ok() {
        tracing::info!("media job slots are borrowed from the backend's gate");
    }
}

static BACKEND_GATE: OnceLock<RemoteGate> = OnceLock::new();

/// How long a lent slot stays lent without a heartbeat.
pub const LEASE_TTL: Duration = Duration::from_secs(30);
/// How long a borrow request waits for a slot before the borrower asks
/// again, so a borrower that went away holds a place for no longer.
pub const LEASE_WAIT: Duration = Duration::from_secs(20);
/// How often expired leases are looked for.
const LEASE_REAP_INTERVAL: Duration = Duration::from_secs(5);

/// The slots of a gate lent to other processes: each held here, by lease
/// id, until given back or no heartbeat came for [`LEASE_TTL`] (the
/// borrower died).
pub struct LeaseTable {
    gate: &'static MediaJobGate,
    leases: Mutex<HashMap<String, (MediaJobPermit, tokio::time::Instant)>>,
    ttl: Duration,
}

impl LeaseTable {
    pub fn new(gate: &'static MediaJobGate) -> Self {
        Self {
            gate,
            leases: Mutex::new(HashMap::new()),
            ttl: LEASE_TTL,
        }
    }

    /// Waits (as long as `wait`) for a slot for `class`, in the same queue
    /// and order as this process's own jobs, and lends it.
    pub async fn lend(&self, class: MediaJobClass, wait: Duration) -> Option<String> {
        let permit = tokio::time::timeout(wait, self.gate.acquire(class)).await.ok()?;
        let lease_id = uuid::Uuid::new_v4().to_string();
        self.leases
            .lock()
            .insert(lease_id.clone(), (permit, tokio::time::Instant::now() + self.ttl));
        Some(lease_id)
    }

    /// Extends the lease; `false` if it is not lent (expired, or given back).
    pub fn renew(&self, lease_id: &str) -> bool {
        match self.leases.lock().get_mut(lease_id) {
            Some((_, expires)) => {
                *expires = tokio::time::Instant::now() + self.ttl;
                true
            }
            None => false,
        }
    }

    pub fn give_back(&self, lease_id: &str) {
        let permit = self.leases.lock().remove(lease_id);
        drop(permit);
    }

    /// Takes back the slots of borrowers that stopped renewing.
    pub fn reap(&self) -> usize {
        let now = tokio::time::Instant::now();
        let expired: Vec<MediaJobPermit> = {
            let mut leases = self.leases.lock();
            let ids: Vec<String> = leases
                .iter()
                .filter(|(_, (_, expires))| *expires <= now)
                .map(|(id, _)| id.clone())
                .collect();
            ids.iter().filter_map(|id| leases.remove(id)).map(|(permit, _)| permit).collect()
        };
        if !expired.is_empty() {
            tracing::warn!(count = expired.len(), "media job leases expired without a heartbeat; taking the slots back");
        }
        expired.len()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn lent(&self) -> usize {
        self.leases.lock().len()
    }
}

/// The backend's table of lent slots, over its gate. The first use starts
/// the task that takes back expired leases.
pub fn leases() -> &'static LeaseTable {
    static TABLE: OnceLock<LeaseTable> = OnceLock::new();
    static REAPER: OnceLock<()> = OnceLock::new();
    let table = TABLE.get_or_init(|| LeaseTable::new(gate()));
    REAPER.get_or_init(|| {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(LEASE_REAP_INTERVAL).await;
                table.reap();
            }
        });
    });
    table
}

/// Borrows slots of the backend's gate over its internal API.
pub struct RemoteGate {
    /// The backend client (`Clients::backend`), which carries the full token.
    client: reqwest::Client,
    base: String,
    /// Set once the backend answered that it lends no slots (an older
    /// backend, a token it does not take): from then on this process uses a
    /// gate of its own rather than failing every job.
    unsupported: std::sync::atomic::AtomicBool,
    /// The uid a loopback listener at `base` must belong to before a request
    /// leaves with the token (SE-80); `None` where nothing is checked.
    listener_owner: Option<u32>,
}

enum BorrowOutcome {
    Granted(String),
    /// No slot within the wait: ask again.
    NotYet,
    /// Not reachable right now (restarting): wait and ask again.
    Unreachable(String),
    /// This backend lends no slots to us.
    Refused(String),
}

impl RemoteGate {
    pub fn new(internal_api_url: String, client: reqwest::Client) -> Self {
        Self {
            client,
            base: internal_api_url.trim_end_matches('/').to_string(),
            unsupported: std::sync::atomic::AtomicBool::new(false),
            listener_owner: None,
        }
    }

    fn post(&self, path: &str) -> Result<reqwest::RequestBuilder, String> {
        if let Some(owner) = self.listener_owner {
            crate::loopback_owner::require_listener_owner(&self.base, owner)
                .map_err(|reason| format!("not sending to {}: {reason}", self.base))?;
        }
        Ok(self
            .client
            .post(format!("{}/{path}", self.base))
            .timeout(LEASE_WAIT + Duration::from_secs(10)))
    }

    async fn borrow(&self, class: MediaJobClass) -> BorrowOutcome {
        let request = match self.post(path::MEDIA_ACQUIRE) {
            Ok(request) => request,
            Err(error) => return BorrowOutcome::Unreachable(error),
        };
        let response = request.json(&MediaLeaseRequest { class: class.as_str().to_string() }).send().await;
        let response = match response {
            Ok(response) => response,
            Err(error) => return BorrowOutcome::Unreachable(error.to_string()),
        };
        match response.status() {
            status if status == reqwest::StatusCode::NO_CONTENT => BorrowOutcome::NotYet,
            status if status.is_success() => match crate::http::read_json_as_capped::<MediaLeaseGrant>(response, crate::http::AI_STATUS_MAX_BYTES).await {
                Ok(grant) => BorrowOutcome::Granted(grant.lease_id),
                Err(error) => BorrowOutcome::Unreachable(error.to_string()),
            },
            status if status.is_server_error() => BorrowOutcome::Unreachable(status.to_string()),
            status => BorrowOutcome::Refused(status.to_string()),
        }
    }

    /// Waits for a slot of the backend's gate, for as long as it takes: the
    /// backend's own jobs of a more urgent class go first.
    pub async fn acquire(&'static self, class: MediaJobClass) -> MediaJobPermit {
        let mut warned = false;
        loop {
            if self.unsupported.load(std::sync::atomic::Ordering::Relaxed) {
                return gate().acquire(class).await;
            }
            match self.borrow(class).await {
                BorrowOutcome::Granted(lease_id) => {
                    return MediaJobPermit {
                        class,
                        slot: Slot::Borrowed(Some(BorrowedSlot::start(self, lease_id))),
                    };
                }
                BorrowOutcome::NotYet => {}
                BorrowOutcome::Unreachable(error) => {
                    if !warned {
                        tracing::warn!(%error, class = class.as_str(), "the backend's media job gate is unreachable; retrying");
                        warned = true;
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                BorrowOutcome::Refused(status) => {
                    tracing::error!(
                        %status,
                        "the backend does not lend media job slots; this process uses a gate of its own"
                    );
                    self.unsupported.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
    }
}

/// A borrowed slot: renewed every third of the TTL while held, given back
/// when dropped.
struct BorrowedSlot {
    gate: &'static RemoteGate,
    lease_id: String,
    heartbeat: tokio::task::JoinHandle<()>,
}

impl BorrowedSlot {
    fn start(gate: &'static RemoteGate, lease_id: String) -> Self {
        let renewed = lease_id.clone();
        let heartbeat = tokio::spawn(async move {
            loop {
                tokio::time::sleep(LEASE_TTL / 3).await;
                let response = match gate.post(path::MEDIA_RENEW) {
                    Ok(request) => request.json(&MediaLeaseRef { lease_id: renewed.clone() }).send().await.ok(),
                    Err(_) => None,
                };
                if let Some(response) = response {
                    if response.status() == reqwest::StatusCode::NOT_FOUND {
                        // The backend restarted or took the slot back: the job
                        // finishes anyway, now outside the backend's count.
                        tracing::warn!(lease = renewed, "the backend no longer holds this media job slot");
                        return;
                    }
                }
            }
        });
        Self { gate, lease_id, heartbeat }
    }

    fn give_back(self) {
        self.heartbeat.abort();
        // Without a runtime (the process is going down) the lease expires.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let gate = self.gate;
            let lease_id = self.lease_id;
            runtime.spawn(async move {
                if let Ok(request) = gate.post(path::MEDIA_RELEASE) {
                    let _ = request.json(&MediaLeaseRef { lease_id }).send().await;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_gate(slots: usize) -> &'static MediaJobGate {
        Box::leak(Box::new(MediaJobGate::new(slots)))
    }

    /// SD-19: conversions, which outrank every other class, hold no more
    /// than half the gate (one at least). The slots they may not take are for
    /// the thumbnails, previews and index extraction, even while conversions
    /// wait; and a slot that comes free goes to the next class, not to a
    /// conversion that is over its share.
    #[tokio::test]
    async fn conversions_hold_only_part_of_the_gate() {
        let wait = |future: &mut std::pin::Pin<Box<dyn std::future::Future<Output = MediaJobPermit>>>| {
            futures::FutureExt::now_or_never(future.as_mut())
        };
        let gate = test_gate(4);
        assert_eq!(gate.convert_cap, 2);
        let first = gate.acquire(MediaJobClass::ConvertMedia).await;
        let second = gate.acquire(MediaJobClass::ConvertImage).await;
        // A third conversion waits, with two slots free.
        let mut third: std::pin::Pin<Box<dyn std::future::Future<Output = MediaJobPermit>>> = Box::pin(gate.acquire(MediaJobClass::ConvertMedia));
        assert!(wait(&mut third).is_none(), "over the conversions' share");
        assert_eq!(gate.snapshot().queued, 1);
        // The other classes are not kept waiting behind it.
        let thumbnail = tokio::time::timeout(Duration::from_secs(1), gate.acquire(MediaJobClass::Thumbnail)).await.expect("a slot for a thumbnail");
        let index = tokio::time::timeout(Duration::from_secs(1), gate.acquire(MediaJobClass::Index)).await.expect("a slot for the index");
        assert_eq!(gate.snapshot().running, 4);
        // A slot freed by a thumbnail goes to a preview that waits, not to
        // the conversion that is over its share.
        let mut preview: std::pin::Pin<Box<dyn std::future::Future<Output = MediaJobPermit>>> = Box::pin(gate.acquire(MediaJobClass::Preview));
        assert!(wait(&mut preview).is_none());
        drop(thumbnail);
        let preview = tokio::time::timeout(Duration::from_secs(1), preview).await.expect("the preview gets the slot");
        assert!(wait(&mut third).is_none(), "the conversion still waits");
        // One of the conversions ends: the one that waits runs.
        drop(first);
        let third = tokio::time::timeout(Duration::from_secs(1), third).await.expect("the conversion runs once one ends");
        assert_eq!(third.class(), MediaJobClass::ConvertMedia);
        drop((second, index, preview, third));
        assert_eq!(gate.snapshot().running, 0);

        // A gate of one slot still lets a conversion run.
        let one = test_gate(1);
        assert_eq!(one.convert_cap, 1);
        drop(one.acquire(MediaJobClass::ConvertMedia).await);
    }

    /// PA-203: a lent slot is the gate's slot until given back, a renewal
    /// keeps it, and one nobody renews comes back by itself. On a paused
    /// clock: the leases' ages are tens of milliseconds, which a loaded
    /// machine stretched past the lease before it was renewed.
    #[tokio::test(start_paused = true)]
    async fn lent_slots_come_back() {
        let gate = test_gate(2);
        let mut table = LeaseTable::new(gate);
        table.ttl = Duration::from_millis(50);
        let table: &'static LeaseTable = Box::leak(Box::new(table));

        let kept = table.lend(MediaJobClass::Index, Duration::from_secs(1)).await.unwrap();
        let forgotten = table.lend(MediaJobClass::Index, Duration::from_secs(1)).await.unwrap();
        assert_eq!(gate.snapshot().running, 2);
        // No slot left: the third borrower is told to ask again.
        assert!(table.lend(MediaJobClass::Index, Duration::from_millis(50)).await.is_none());
        assert_eq!(gate.snapshot().queued, 0, "the waiter that timed out left the queue");

        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(table.renew(&kept));
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(table.reap(), 1, "only the one nobody renewed");
        assert!(!table.renew(&forgotten));
        assert_eq!(gate.snapshot().running, 1);
        table.give_back(&kept);
        table.give_back(&kept);
        assert_eq!(gate.snapshot().running, 0);
    }

    /// A backend lending `table`'s slots at the arbiter's paths, without the
    /// internal-token check of the real routes; `wait` is how long a borrow
    /// request waits. Answers 404 to everything when `lends` is false.
    fn fake_backend(table: &'static LeaseTable, wait: Duration, lends: bool) -> String {
        use axum::routing::post;
        let app = if lends {
            axum::Router::new()
                .route(
                    &format!("/{}", path::MEDIA_ACQUIRE),
                    post(move |axum::Json(request): axum::Json<MediaLeaseRequest>| async move {
                        use axum::response::IntoResponse;
                        let class = MediaJobClass::parse(&request.class).unwrap();
                        match table.lend(class, wait).await {
                            Some(lease_id) => axum::Json(MediaLeaseGrant { lease_id, ttl_seconds: 30 }).into_response(),
                            None => axum::http::StatusCode::NO_CONTENT.into_response(),
                        }
                    }),
                )
                .route(
                    &format!("/{}", path::MEDIA_RELEASE),
                    post(move |axum::Json(lease): axum::Json<MediaLeaseRef>| async move {
                        table.give_back(&lease.lease_id);
                        axum::http::StatusCode::NO_CONTENT
                    }),
                )
        } else {
            axum::Router::new()
        };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{address}")
    }

    /// PA-203: a job borrowing from the backend waits in the backend's queue
    /// by its class — a more urgent job of the backend's own goes first even
    /// though it asked later — and the slot comes back when it is dropped.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_borrowed_slot_waits_its_turn_in_the_backend_queue() {
        let gate = test_gate(1);
        let table: &'static LeaseTable = Box::leak(Box::new(LeaseTable::new(gate)));
        let base = fake_backend(table, Duration::from_millis(200), true);
        let remote: &'static RemoteGate = Box::leak(Box::new(RemoteGate::new(base, crate::http::Clients::new(None, None).unwrap().backend)));

        let held = gate.acquire(MediaJobClass::Preview).await;
        let order = std::sync::Arc::new(Mutex::new(Vec::new()));
        let index = {
            let order = order.clone();
            tokio::spawn(async move {
                let permit = remote.acquire(MediaJobClass::Index).await;
                order.lock().push("index (other process)");
                tokio::time::sleep(Duration::from_millis(50)).await;
                drop(permit);
            })
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        let convert = {
            let order = order.clone();
            tokio::spawn(async move {
                let permit = gate.acquire(MediaJobClass::ConvertImage).await;
                order.lock().push("convert (backend)");
                tokio::time::sleep(Duration::from_millis(50)).await;
                drop(permit);
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(held);
        convert.await.unwrap();
        index.await.unwrap();
        assert_eq!(*order.lock(), vec!["convert (backend)", "index (other process)"]);

        // Given back over HTTP after the drop.
        for _ in 0..50 {
            if gate.snapshot().running == 0 && table.lent() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!((gate.snapshot().running, table.lent()), (0, 0));
    }

    /// SE-80: no slot is asked of a loopback listener that is not the
    /// backend's uid (the token goes with the request), and one that is, is.
    #[tokio::test]
    async fn a_slot_is_not_asked_of_a_listener_that_is_not_the_backend() {
        let table: &'static LeaseTable = Box::leak(Box::new(LeaseTable::new(test_gate(1))));
        let base = fake_backend(table, Duration::from_millis(10), true);
        let me = users::get_effective_uid();
        let squatted = RemoteGate { listener_owner: Some(me + 1), ..RemoteGate::new(base.clone(), crate::http::Clients::new(None, Some("full")).unwrap().backend) };
        match squatted.borrow(MediaJobClass::Index).await {
            BorrowOutcome::Unreachable(reason) => assert!(reason.contains("not sending"), "{reason}"),
            _ => panic!("a request went to a listener that is not the backend's"),
        }
        assert_eq!(table.lent(), 0);
        assert!(squatted.post(path::MEDIA_RELEASE).is_err());
        let backend = RemoteGate { listener_owner: Some(me), ..RemoteGate::new(base, crate::http::Clients::new(None, Some("full")).unwrap().backend) };
        assert!(matches!(backend.borrow(MediaJobClass::Index).await, BorrowOutcome::Granted(_)));
    }

    /// A backend that lends nothing (older, or refusing the token): the
    /// process falls back to a gate of its own instead of stopping.
    #[tokio::test]
    async fn a_backend_that_lends_nothing_leaves_the_local_gate() {
        let table: &'static LeaseTable = Box::leak(Box::new(LeaseTable::new(test_gate(1))));
        let base = fake_backend(table, Duration::from_millis(10), false);
        let remote: &'static RemoteGate = Box::leak(Box::new(RemoteGate::new(base, crate::http::Clients::new(None, None).unwrap().backend)));
        let permit = tokio::time::timeout(Duration::from_secs(5), remote.acquire(MediaJobClass::Index))
            .await
            .expect("fell back instead of waiting forever");
        assert!(matches!(permit.slot, Slot::Local { .. }));
    }

    #[tokio::test]
    async fn the_most_urgent_class_is_served_first() {
        let gate = test_gate(1);
        let held = gate.acquire(MediaJobClass::Preview).await;

        let order = std::sync::Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for class in [
            MediaJobClass::Index,
            MediaJobClass::Storyboard,
            MediaJobClass::Preview,
            MediaJobClass::ConvertMedia,
            MediaJobClass::ConvertImage,
        ] {
            let order = order.clone();
            handles.push(tokio::spawn(async move {
                let permit = gate.acquire(class).await;
                order.lock().push(class);
                drop(permit);
            }));
            // Queue them one at a time so the heap order is the class order,
            // not a race between spawns.
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }

        drop(held);
        for handle in handles {
            handle.await.unwrap();
        }

        assert_eq!(
            *order.lock(),
            vec![
                MediaJobClass::ConvertImage,
                MediaJobClass::ConvertMedia,
                MediaJobClass::Preview,
                MediaJobClass::Storyboard,
                MediaJobClass::Index,
            ]
        );
    }

    #[tokio::test]
    async fn same_class_waiters_keep_arrival_order() {
        let gate = test_gate(1);
        let held = gate.acquire(MediaJobClass::Preview).await;

        let order = std::sync::Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for id in 0..4u32 {
            let order = order.clone();
            handles.push(tokio::spawn(async move {
                let permit = gate.acquire(MediaJobClass::Preview).await;
                order.lock().push(id);
                drop(permit);
            }));
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }

        drop(held);
        for handle in handles {
            handle.await.unwrap();
        }

        assert_eq!(*order.lock(), vec![0, 1, 2, 3]);
    }

    #[tokio::test]
    async fn slots_are_bounded_and_returned() {
        let gate = test_gate(2);
        let first = gate.acquire(MediaJobClass::Thumbnail).await;
        let second = gate.acquire(MediaJobClass::Thumbnail).await;
        assert_eq!(gate.snapshot().running, 2);

        let third = tokio::spawn(async move { gate.acquire(MediaJobClass::Thumbnail).await });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert_eq!(gate.snapshot().queued, 1);

        drop(first);
        let third = third.await.unwrap();
        assert_eq!(gate.snapshot().running, 2);
        drop(second);
        drop(third);
        assert_eq!(gate.snapshot().running, 0);
        assert_eq!(gate.snapshot().queued, 0);
    }

    #[tokio::test]
    async fn a_waiter_that_gives_up_does_not_leak_its_slot() {
        let gate = test_gate(1);
        let held = gate.acquire(MediaJobClass::Preview).await;

        let abandoned = tokio::spawn(async move { gate.acquire(MediaJobClass::Preview).await });
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        abandoned.abort();
        let _ = abandoned.await;

        drop(held);
        // The slot must come back even though the queued waiter vanished.
        let next = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            gate.acquire(MediaJobClass::Preview),
        )
        .await
        .expect("the abandoned waiter swallowed the slot");
        drop(next);
        assert_eq!(gate.snapshot().running, 0);
    }
}
