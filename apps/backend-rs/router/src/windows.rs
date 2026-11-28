//! Windows: what the router lets a background caller send it, and when
//! (ai-router-2026-11-01.md section 4).
//!
//! The list of what there is to do is the caller's; the router holds only what
//! it is processing, so the data comes just before it is processed and nothing
//! piles up here. A caller with work for a model says how much (a count and
//! the age of the oldest) and waits, up to 20 seconds, for a window: leave to
//! send for that model, `max_in_flight` requests at a time (`X-AI-Window`).
//! It renews the window as it works. A renewal says `ok` or `yield`; on
//! `yield` the caller finishes the request it has and gives the window back.
//!
//! A window is a use of the model the arbiter holds for the caller
//! (`GpuGroups::use_model_leased`, batch class): the model stays loaded, the
//! arbiter will not unload it for another, and it tells the window to yield
//! when a more urgent caller (a chat, a job a user waits for) waits for the
//! group. What the arbiter does not decide is which background caller goes
//! next, and that is what the table of demands is for.
//!
//! Which window is opened next, for the models that do not fit the group
//! together (rule 4; the ones that fit open at once):
//!
//! - A window is not displaced for the first `min_hold` (3 minutes), so a model
//!   just loaded is used.
//! - After that it ends when its caller has nothing left to send (`pending` 0:
//!   the demand ran out) or, while another model waits, at `max_hold`
//!   (20 minutes).
//! - Among the demands that wait, the token whose window was opened least
//!   recently goes first (the tokens take turns), and within a token the demand
//!   with the larger score, which grows with the count and with the age of the
//!   oldest.
//!
//! The router remembers nothing across a restart: a window lapses a lease
//! after its last renewal, and the caller starts again.
//!
//! A more urgent caller is heard as it comes, not at the next renewal
//! (batch-preemption-2026-11-29.md). The window starts to close then (the
//! caller is told `yield` at its renewal, as before), and gives its use of the
//! model back as soon as no request under it leans on it: at once, for an
//! interactive caller, whose wait stops the requests that may be stopped
//! (they run again later, holding a use of their own, and their callers are
//! not told); when the requests in hand end, for a job. A request that comes
//! before the caller heard `yield` is taken the same way, holding a use of its
//! own behind the more urgent caller, rather than refused.

use crate::config::ArbiterConfig;
use parking_lot::Mutex;
use ai_router_core::arbiter::gpu::{GpuGroups, LeaseClass};
use ai_router_core::arbiter::models::{ModelKey, ModelRenewed};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// The longest a request for a window waits for it.
pub const MAX_WAIT: Duration = Duration::from_secs(20);
/// How often a wait looks again with nothing to wake it: a window ageing is not
/// signalled.
const RECHECK: Duration = Duration::from_secs(1);
/// How long a demand is remembered after its caller last said it: a caller
/// asks again as soon as a request for a window has not been granted.
const DEMAND_KEPT: Duration = Duration::from_secs(60);
/// What a caller that is told to yield has to finish its request and give the
/// window back.
const YIELD_GRACE: Duration = Duration::from_secs(30);

/// The numbers of the windows ([`ArbiterConfig`]).
#[derive(Debug, Clone, Copy)]
pub struct WindowConfig {
    pub min_hold: Duration,
    pub max_hold: Duration,
    pub lease: Duration,
    pub grace: Duration,
}

impl WindowConfig {
    pub fn of(arbiter: &ArbiterConfig) -> Self {
        Self { min_hold: arbiter.min_hold(), max_hold: arbiter.max_hold(), lease: arbiter.lease(), grace: YIELD_GRACE }
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self::of(&ArbiterConfig::default())
    }
}

/// What a window is for: a model on a group.
#[derive(Debug, Clone)]
pub struct Work {
    pub key: ModelKey,
    /// The row's id, as the caller names it.
    pub row: String,
    /// Whether the model takes a device of ours: a hosted API does not, and a
    /// window for it is given at once (the batch is still sent through one).
    pub takes_gpu: bool,
}

/// How much a caller has to send for a model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ask {
    pub pending: u64,
    pub oldest_age_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Granted {
    pub id: String,
    pub row: String,
    pub max_in_flight: usize,
    pub lease_seconds: u64,
}

/// Why a window is told to yield.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// A more urgent caller waits for the group.
    Urgent,
    /// The caller has nothing left to send.
    Drained,
    /// The window has been held its longest while another model waits.
    OtherModel,
}

/// The answer to a renewal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renewed {
    /// `None` is `ok`; a reason is `yield`.
    pub yield_for: Option<Why>,
    pub max_in_flight: usize,
    pub expires_in_seconds: u64,
}

/// Why a request under a window is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No such window for the token: never given, given back or lapsed.
    Unknown,
    /// The window is for another model.
    WrongRow,
    /// The window was told to yield, and its caller heard it: no new request
    /// goes in.
    Closing,
    /// `max_in_flight` requests are running already.
    Full,
}

struct Closing {
    why: Why,
    deadline: Instant,
    /// The caller was told (a renewal answered `yield`): a request under the
    /// window is refused from then on.
    told: bool,
}

struct Window {
    id: String,
    token: String,
    key: ModelKey,
    row: String,
    started: Instant,
    pending: u64,
    oldest_age_seconds: u64,
    max_in_flight: usize,
    in_flight: usize,
    /// The requests in flight that lean on the window's use of the model
    /// (the others hold a use of their own, [`WindowPermit::detach`]).
    attached: usize,
    /// The arbiter's use of the model, until the window closes and no request
    /// leans on it.
    use_id: Option<String>,
    expires: Instant,
    closing: Option<Closing>,
}

struct Demand {
    token: String,
    key: ModelKey,
    row: String,
    ask: Ask,
    seen: Instant,
    seq: u64,
}

impl Demand {
    /// How much a demand weighs: the count and the age of the oldest, both
    /// on a logarithmic scale, so that a long list does not outweigh
    /// everything and an old item still counts.
    fn score(&self, now: Instant) -> f64 {
        // The caller says both numbers (`POST /v1/windows`), so they may be as large as a u64
        // holds: they are added without wrapping (issue-audit-fixes-2026-11-24.md).
        let age = self.ask.oldest_age_seconds.saturating_add(now.saturating_duration_since(self.seen).as_secs());
        (self.ask.pending.saturating_add(1) as f64).ln() + ((age / 60).saturating_add(1) as f64).ln()
    }
}

#[derive(Default)]
struct State {
    windows: HashMap<String, Window>,
    demands: Vec<Demand>,
    /// When the token's window was opened last: the order the tokens take turns in.
    served: HashMap<String, Instant>,
    /// The (token, model) a window is being opened for now.
    attempting: HashSet<(String, ModelKey)>,
    next_seq: u64,
}

pub struct Windows {
    gpu: &'static GpuGroups,
    config: WindowConfig,
    state: Mutex<State>,
    changed: Notify,
}

/// A request running under a window, counted until dropped.
pub struct WindowPermit {
    windows: Arc<Windows>,
    id: String,
    /// Whether the request leans on the window's use of the model.
    attached: bool,
}

impl WindowPermit {
    /// Whether the window's use of the model holds the model for this
    /// request; when not, the request takes a use of its own.
    pub fn attached(&self) -> bool {
        self.attached
    }

    /// The window's use of the model (its model and id), while it holds one
    /// for this request.
    pub fn model_use(&self) -> Option<(ModelKey, String)> {
        if !self.attached {
            return None;
        }
        let state = self.windows.state.lock();
        let window = state.windows.get(&self.id)?;
        Some((window.key.clone(), window.use_id.clone()?))
    }

    /// The request stops leaning on the window's use (it was stopped for an
    /// interactive caller and takes a use of its own when it runs again).
    pub fn detach(&mut self) {
        if std::mem::replace(&mut self.attached, false) {
            self.windows.let_go(&self.id, |window| window.attached = window.attached.saturating_sub(1));
        }
    }
}

impl Drop for WindowPermit {
    fn drop(&mut self) {
        let attached = self.attached;
        self.windows.let_go(&self.id, |window| {
            window.in_flight = window.in_flight.saturating_sub(1);
            if attached {
                window.attached = window.attached.saturating_sub(1);
            }
        });
    }
}

/// A window, as the dashboard shows it.
#[derive(Debug, Clone, Serialize)]
pub struct WindowSnapshot {
    pub id: String,
    pub token: String,
    pub row: String,
    pub model: ModelKey,
    pub age_seconds: u64,
    pub pending: u64,
    pub in_flight: usize,
    pub max_in_flight: usize,
    /// Why it was told to yield, once it was.
    pub yielding: Option<Why>,
    pub expires_in_seconds: u64,
}

/// A demand that waits for a window, as the dashboard shows it.
#[derive(Debug, Clone, Serialize)]
pub struct DemandSnapshot {
    pub token: String,
    pub row: String,
    pub model: ModelKey,
    pub pending: u64,
    pub oldest_age_seconds: u64,
    pub score: f64,
    pub seen_seconds_ago: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowsSnapshot {
    pub windows: Vec<WindowSnapshot>,
    pub demands: Vec<DemandSnapshot>,
}

impl Windows {
    pub fn new(gpu: &'static GpuGroups, config: WindowConfig) -> Arc<Self> {
        Arc::new(Self { gpu, config, state: Mutex::new(State::default()), changed: Notify::new() })
    }

    pub fn config(&self) -> WindowConfig {
        self.config
    }

    /// The state with what has lapsed taken out of it: a window not renewed,
    /// a demand not said again.
    fn lock(&self) -> parking_lot::MutexGuard<'_, State> {
        let mut state = self.state.lock();
        let now = Instant::now();
        let lapsed: Vec<String> = state.windows.values().filter(|window| window.expires <= now).map(|window| window.id.clone()).collect();
        for id in &lapsed {
            self.remove(&mut state, id);
        }
        state.demands.retain(|demand| now.saturating_duration_since(demand.seen) < DEMAND_KEPT);
        if !lapsed.is_empty() {
            self.changed.notify_waiters();
        }
        state
    }

    fn post(&self, token: &str, work: &Work, ask: Ask) {
        let mut state = self.lock();
        let now = Instant::now();
        match state.demands.iter_mut().find(|demand| demand.token == token && demand.key == work.key) {
            Some(demand) => {
                demand.ask = ask;
                demand.seen = now;
                demand.row.clone_from(&work.row);
            }
            None => {
                let seq = state.next_seq;
                state.next_seq += 1;
                state.demands.push(Demand { token: token.to_string(), key: work.key.clone(), row: work.row.clone(), ask, seen: now, seq });
            }
        }
        drop(state);
        self.changed.notify_waiters();
    }

    /// Whether a window may be held until it is told to give way: before
    /// `min_hold`, or while its caller still has work and `max_hold` has not
    /// come.
    fn protected(&self, window: &Window, now: Instant) -> bool {
        if window.closing.is_some() {
            return false;
        }
        let age = now.saturating_duration_since(window.started);
        age < self.config.min_hold || !(window.pending == 0 || age >= self.config.max_hold)
    }

    /// Whether a demand for another model, one that needs room, waits on
    /// `group`.
    fn another_model_waits(&self, state: &State, key: &ModelKey) -> bool {
        state.demands.iter().any(|demand| demand.key.group == key.group && demand.key != *key && !self.gpu.fits_now(&demand.key))
    }

    /// The demand that loads a model next on `group`: of those whose model is
    /// not loaded, the token served least recently, and then the heavier.
    fn next_load<'a>(&self, state: &'a State, group: &str, now: Instant) -> Option<&'a Demand> {
        state.demands.iter().filter(|demand| demand.key.group == group && !self.gpu.is_loaded(&demand.key)).min_by(|a, b| {
            state
                .served
                .get(&a.token)
                .cmp(&state.served.get(&b.token))
                .then_with(|| b.score(now).total_cmp(&a.score(now)))
                .then_with(|| a.seq.cmp(&b.seq))
        })
    }

    /// Whether the demand of `token` for `key` may try to open its window now.
    ///
    /// A model that is loaded is joined at once. One that is not takes its turn
    /// among the loads of the group ([`Self::next_load`]); a model that fits
    /// beside what is loaded may go ahead of a better one that does not fit
    /// (it displaces nothing), and one that does not fit waits until no window
    /// of another model is held any more.
    fn may_try(&self, state: &State, token: &str, key: &ModelKey, now: Instant) -> bool {
        if self.gpu.is_loaded(key) {
            return true;
        }
        let first = self.next_load(state, &key.group, now);
        let ours = first.is_some_and(|demand| demand.token == token && demand.key == *key);
        if self.gpu.fits_now(key) {
            return ours || first.is_none_or(|demand| !self.gpu.fits_now(&demand.key));
        }
        ours && !state.windows.values().any(|window| window.key.group == key.group && window.key != *key && self.protected(window, now))
    }

    /// Changes the window `id` by `change`, and gives its use of the model back
    /// when it closes and no request leans on it any more.
    fn let_go(&self, id: &str, change: impl FnOnce(&mut Window)) {
        let released = {
            let mut state = self.state.lock();
            let Some(window) = state.windows.get_mut(id) else { return };
            change(window);
            self.release_if_idle(window)
        };
        if released {
            self.changed.notify_waiters();
        }
    }

    /// Gives back the use of a window that makes way for a more urgent caller
    /// and that no request leans on; whether it did. A window closing for
    /// another reason keeps it until its caller gives it back or it lapses.
    fn release_if_idle(&self, window: &mut Window) -> bool {
        if window.closing.as_ref().is_none_or(|closing| closing.why != Why::Urgent) || window.attached > 0 {
            return false;
        }
        let Some(use_id) = window.use_id.take() else { return false };
        self.gpu.release_model(&use_id, &window.id);
        true
    }

    /// A more urgent caller waits for another model of the window's group:
    /// the window closes (the caller hears `yield` at its next renewal) and
    /// gives its use back once no request leans on it.
    /// The grace runs from when the caller hears it, at its renewal, as before.
    fn urgent(&self, id: &str) {
        self.let_go(id, |window| {
            if window.closing.is_none() {
                window.closing = Some(Closing { why: Why::Urgent, deadline: window.expires, told: false });
            }
        });
        self.changed.notify_waiters();
    }

    fn granted(&self, window: &Window) -> Granted {
        Granted { id: window.id.clone(), row: window.row.clone(), max_in_flight: window.max_in_flight, lease_seconds: self.config.lease.as_secs() }
    }

    async fn try_open(self: &Arc<Self>, token: &str, work: &Work, max_in_flight: usize, ask: Ask) -> Option<Granted> {
        let marker = (token.to_string(), work.key.clone());
        {
            let mut state = self.lock();
            if let Some(window) = state.windows.values_mut().find(|window| window.token == token && window.key == work.key && window.closing.is_none()) {
                window.pending = ask.pending;
                window.oldest_age_seconds = ask.oldest_age_seconds;
                return Some(self.granted(window));
            }
            if work.takes_gpu {
                if state.attempting.contains(&marker) || !self.may_try(&state, token, &work.key, Instant::now()) {
                    return None;
                }
                state.attempting.insert(marker.clone());
            }
        }
        let id = format!("win_{:016x}", rand::random::<u64>());
        // Now, not later: what is in the way is asked to go, and the call comes
        // back when the model is ours or the room is not there yet.
        let use_id = if work.takes_gpu {
            let held = self.gpu.use_model_leased(&work.key, LeaseClass::Batch, &id, self.config.lease, Duration::ZERO).await;
            if held.is_none() {
                self.state.lock().attempting.remove(&marker);
                return None;
            }
            held
        } else {
            None
        };
        let mut state = self.lock();
        state.attempting.remove(&marker);
        let now = Instant::now();
        let window = Window {
            id,
            token: token.to_string(),
            key: work.key.clone(),
            row: work.row.clone(),
            started: now,
            pending: ask.pending,
            oldest_age_seconds: ask.oldest_age_seconds,
            max_in_flight,
            in_flight: 0,
            attached: 0,
            use_id: use_id.clone(),
            expires: now + self.config.lease,
            closing: None,
        };
        let granted = self.granted(&window);
        // A job or an interactive caller that comes to wait for another model is
        // heard at once (`GpuGroups::asked_to_yield`); the watch ends with the use.
        if let Some(use_id) = use_id {
            let (windows, key, id) = (self.clone(), work.key.clone(), window.id.clone());
            tokio::spawn(async move {
                if windows.gpu.asked_to_yield(&key, &use_id, LeaseClass::UserJob).await {
                    windows.urgent(&id);
                }
            });
        }
        state.windows.insert(window.id.clone(), window);
        state.demands.retain(|demand| !(demand.token == token && demand.key == work.key));
        state.served.insert(token.to_string(), now);
        if state.served.len() > 4096 {
            state.served.retain(|_, at| now.saturating_duration_since(*at) < Duration::from_secs(3600));
        }
        drop(state);
        self.changed.notify_waiters();
        Some(granted)
    }

    /// A window for `work` for the token: the one it holds, or a new one when
    /// its turn comes, waiting up to `wait` (at most [`MAX_WAIT`]). `None`
    /// when none was given in that time; the caller asks again.
    pub async fn open(self: &Arc<Self>, token: &str, work: &Work, ask: Ask, max_in_flight: usize, wait: Duration) -> Option<Granted> {
        let deadline = Instant::now() + wait.min(MAX_WAIT);
        self.post(token, work, ask);
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(granted) = self.try_open(token, work, max_in_flight, ask).await {
                return Some(granted);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep((deadline - now).min(RECHECK)) => {}
            }
        }
    }

    /// Takes the window `id` out, giving its use of the model back.
    fn remove(&self, state: &mut State, id: &str) {
        if let Some(window) = state.windows.remove(id) {
            if let Some(use_id) = &window.use_id {
                self.gpu.release_model(use_id, &window.id);
            }
        }
    }

    /// Renews the window `id` of `token`, which says what it has left to send
    /// (`ask`) when it can. `None`: there is no such window (it lapsed, or was
    /// given back): stop as for a `yield`.
    pub fn renew(&self, token: &str, id: &str, ask: Option<Ask>) -> Option<Renewed> {
        let mut state = self.lock();
        let now = Instant::now();
        let (key, started, use_id, closing_deadline) = {
            let window = state.windows.get_mut(id).filter(|window| window.token == token)?;
            if let Some(ask) = ask {
                window.pending = ask.pending;
                window.oldest_age_seconds = ask.oldest_age_seconds;
            }
            // Closing and not told yet: the caller hears it now, and its grace runs from here.
            if let Some(closing) = window.closing.as_mut().filter(|closing| !closing.told) {
                closing.deadline = now + self.config.grace;
            }
            (window.key.clone(), window.started, window.use_id.clone(), window.closing.as_ref().map(|closing| closing.deadline))
        };
        // A window told to yield is not extended past the time it was given.
        let lease = match closing_deadline {
            Some(deadline) if deadline <= now => {
                self.remove(&mut state, id);
                drop(state);
                self.changed.notify_waiters();
                return None;
            }
            Some(deadline) => deadline - now,
            None => self.config.lease,
        };
        let renewed = match &use_id {
            Some(use_id) => self.gpu.renew_model(use_id, id, lease),
            None => ModelRenewed { renewed: true, yield_requested: false },
        };
        if !renewed.renewed {
            // The arbiter lost it (it restarted): the window is gone.
            state.windows.remove(id);
            drop(state);
            self.changed.notify_waiters();
            return None;
        }
        let waits = self.another_model_waits(&state, &key);
        let window = state.windows.get_mut(id)?;
        window.expires = now + lease;
        let told = window.closing.is_none();
        if told {
            let age = now.saturating_duration_since(started);
            let why = if renewed.yield_requested {
                Some(Why::Urgent)
            } else if age >= self.config.min_hold && window.pending == 0 {
                Some(Why::Drained)
            } else if age >= self.config.max_hold && waits {
                Some(Why::OtherModel)
            } else {
                None
            };
            if let Some(why) = why {
                window.closing = Some(Closing { why, deadline: now + self.config.grace, told: true });
                window.expires = now + self.config.grace;
                if let Some(use_id) = &use_id {
                    self.gpu.renew_model(use_id, id, self.config.grace);
                }
            }
        }
        if let Some(closing) = window.closing.as_mut() {
            closing.told = true;
        }
        let released = self.release_if_idle(window);
        let answer = Renewed {
            yield_for: window.closing.as_ref().map(|closing| closing.why),
            max_in_flight: window.max_in_flight,
            expires_in_seconds: window.expires.saturating_duration_since(now).as_secs(),
        };
        let newly = told && answer.yield_for.is_some();
        drop(state);
        if newly || released {
            // What waits for the model may look at it again.
            self.changed.notify_waiters();
        }
        Some(answer)
    }

    /// Gives the window back (a caller that stops, or that was told to yield).
    /// Giving back one that is not there is not an error.
    pub fn close(&self, token: &str, id: &str) {
        let mut state = self.lock();
        if state.windows.get(id).is_some_and(|window| window.token == token) {
            self.remove(&mut state, id);
            drop(state);
            self.changed.notify_waiters();
        }
    }

    /// A request of `token` under the window `id`, for the model `row`: counted
    /// until the permit is dropped.
    pub fn enter(self: &Arc<Self>, token: &str, id: &str, rows: &[&str]) -> Result<WindowPermit, Refusal> {
        let mut state = self.lock();
        let window = state.windows.get_mut(id).filter(|window| window.token == token).ok_or(Refusal::Unknown)?;
        if !rows.contains(&window.row.as_str()) {
            return Err(Refusal::WrongRow);
        }
        if window.closing.as_ref().is_some_and(|closing| closing.told) {
            return Err(Refusal::Closing);
        }
        if window.in_flight >= window.max_in_flight {
            return Err(Refusal::Full);
        }
        window.in_flight += 1;
        // Closing, and the caller not told yet: the request is taken, holding a
        // use of its own behind the caller the window makes way for.
        let attached = window.closing.is_none();
        if attached {
            window.attached += 1;
        }
        Ok(WindowPermit { windows: self.clone(), id: id.to_string(), attached })
    }

    /// The row of the window `id` of `token`: what a request under it is for.
    pub fn row_of(&self, token: &str, id: &str) -> Option<String> {
        self.lock().windows.get(id).filter(|window| window.token == token).map(|window| window.row.clone())
    }

    pub fn snapshot(&self) -> WindowsSnapshot {
        let state = self.lock();
        let now = Instant::now();
        let mut windows: Vec<WindowSnapshot> = state
            .windows
            .values()
            .map(|window| WindowSnapshot {
                id: window.id.clone(),
                token: window.token.clone(),
                row: window.row.clone(),
                model: window.key.clone(),
                age_seconds: now.saturating_duration_since(window.started).as_secs(),
                pending: window.pending,
                in_flight: window.in_flight,
                max_in_flight: window.max_in_flight,
                yielding: window.closing.as_ref().map(|closing| closing.why),
                expires_in_seconds: window.expires.saturating_duration_since(now).as_secs(),
            })
            .collect();
        windows.sort_by(|a, b| a.id.cmp(&b.id));
        let mut demands: Vec<DemandSnapshot> = state
            .demands
            .iter()
            .map(|demand| DemandSnapshot {
                token: demand.token.clone(),
                row: demand.row.clone(),
                model: demand.key.clone(),
                pending: demand.ask.pending,
                oldest_age_seconds: demand.ask.oldest_age_seconds,
                score: demand.score(now),
                seen_seconds_ago: now.saturating_duration_since(demand.seen).as_secs(),
            })
            .collect();
        demands.sort_by(|a, b| (&a.token, &a.row).cmp(&(&b.token, &b.row)));
        WindowsSnapshot { windows, demands }
    }
}

/// A set of groups of a test's own: the process's `arbiter()` is one for all
/// the tests, and they would see each other's models.
#[cfg(test)]
pub(crate) fn test_groups() -> &'static GpuGroups {
    Box::leak(Box::new(GpuGroups::default()))
}

#[cfg(test)]
mod tests;
