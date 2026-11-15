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
//! There is one pool, the arbiter's. The Whisper service keeps none: its
//! callers cut the audio out in a slot of this pool and send it the small
//! FLAC, which it only decodes.

use parking_lot::Mutex;
use std::collections::BinaryHeap;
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

/// A slot of this process's gate.
struct Slot {
    gate: &'static MediaJobGate,
    /// Set while the permit is being handed to a waiter that turned out
    /// to be gone; see [`MediaJobGate::release`].
    handed_over: bool,
}

impl MediaJobPermit {
    fn local(gate: &'static MediaJobGate, class: MediaJobClass) -> Self {
        Self {
            class,
            slot: Slot { gate, handed_over: false },
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn class(&self) -> MediaJobClass {
        self.class
    }
}

impl Drop for MediaJobPermit {
    fn drop(&mut self) {
        if !self.slot.handed_over {
            self.slot.gate.release(self.class);
        }
    }
}

struct Waiter {
    class: MediaJobClass,
    seq: u64,
    tx: oneshot::Sender<MediaJobPermit>,
}

/// A caller's place in the queue while it waits. A caller that stops waiting
/// (its future dropped: a timeout, a cancelled job) leaves the queue at once. It used to stay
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
                    permit.slot.handed_over = true;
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

/// A slot for `class` from this process's pool.
pub async fn acquire(class: MediaJobClass) -> MediaJobPermit {
    gate().acquire(class).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
