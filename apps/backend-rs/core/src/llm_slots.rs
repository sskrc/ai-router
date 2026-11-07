//! How many calls each model row takes at once, and whose turn it is when
//! they wait (chat-features-2026-10-22.md L, ai-router-2026-11-01.md A3).
//!
//! Tasks run side by side, and before this several could land on one row:
//! a llama-server with one slot queued them, and the queued ones ran out of
//! time. Now every call of a row (the conversation's step, a task's child,
//! the title, a translation, a picture's description) holds one of the row's
//! `max_parallel` slots while it calls, and only while it calls: a parent
//! waiting for its children holds none, so a row of one slot still runs the
//! parent and the children one after another. The index's captions wait in
//! the GPU arbiter's own queue and are not counted here.
//!
//! A slot is handed on by user, not by arrival. The queue was first come,
//! first served, so one user's four calls waiting ahead of another user's one
//! made that user wait for all four. Now, when a slot comes free, the user
//! who was given a slot of the row least recently goes first (one who has
//! never been given one, before anyone who has), and a user's own calls go in
//! the order they came. A user who has four waiting and one who has one take
//! the next slots in turn: theirs, the other's, theirs, theirs, theirs.
//!
//! The turns are taken at two levels ([`Caller`]): a slot goes round the
//! parties that wait, and a party's own turn goes round its users. The
//! AI-Router's compatible API makes its token the party and the end user its
//! caller names the user (chat-product-split-2026-11-07.md R1): a token that
//! names many users takes no more of the row than one that names none, so
//! what a caller says of its users divides the token's own share and never
//! reaches another token's. A plain name is a party of one user: the chat's
//! own calls (`user_of_uid`, a uid for each end user of a turn) are parties
//! of their own, as before.
//!
//! The class of a call goes before the users' turns: a call of a more urgent
//! class (`LeaseClass`) is given a slot before any of a less urgent one, and
//! the turns of the users are taken within a class. The chat's calls are all
//! `Interactive`, which leaves the order as it was. The AI-Router's embedding
//! server is kept by the same queue (`acquire_for`, ai-router-2026-11-01.md
//! section 9): its caller gives the server one batch at a time and takes a
//! slot for each, so a search's query passes the rest of an index's thousand
//! texts at the next batch.
//!
//! A wait has an end: past it, the call is refused ([`SlotTimeout`]) rather
//! than held until the connection gives up. A call that has waited a while
//! can say how many are ahead of it (`acquire_noting`).
//!
//! Which row of a bundle takes a turn asks whether a row's slots are free
//! ([`LlmSlots::is_free`], `llm_bundles`); the AI-Router holds the same
//! slots for its own callers, by token (ai-router-2026-11-01.md section 6).

use crate::arbiter::gpu::LeaseClass;
use crate::config::LlmModel;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// A call that has waited this long says how many are ahead of it.
pub const NOTICE_AFTER: Duration = Duration::from_secs(2);

/// How often a call that is noticed looks at its place again.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// The users who were given a slot of a row lately are remembered, this many
/// grants back: the memory of a busy row stays as long as its last 4,096
/// grants, and an idle row forgets everyone.
const REMEMBERED_GRANTS: u64 = 4096;

/// How long a call waits for a slot, and when it says where it stands.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// Past this the call is refused.
    pub give_up_after: Duration,
    /// Past this the call says how many are ahead of it ([`NOTICE_AFTER`]).
    pub notice_after: Duration,
}

impl Patience {
    pub fn up_to(give_up_after: Duration) -> Self {
        Self { give_up_after, notice_after: NOTICE_AFTER }
    }
}

/// No slot of the row came free in the time the call was willing to wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotTimeout {
    pub waited: Duration,
}

impl std::fmt::Display for SlotTimeout {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "the model stayed busy with other requests for {} seconds (モデルが {} 秒間、ほかの依頼で埋まっていました)",
            self.waited.as_secs(),
            self.waited.as_secs()
        )
    }
}

impl std::error::Error for SlotTimeout {}

/// The user a local caller is, for the slots' turns: the AI-Router names its
/// own (the token, and the caller's end user).
pub fn user_of_uid(uid: u32) -> String {
    format!("uid:{uid}")
}

/// Whose turn a call takes: the party whose share of the row it uses, and the
/// user within the party. A plain name is a party of its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Caller {
    party: Arc<str>,
    /// Empty for a call that names nobody within its party.
    user: Arc<str>,
}

impl Caller {
    /// `user` of `party`; `None` for a call that names nobody within it.
    pub fn of(party: &str, user: Option<&str>) -> Self {
        Self { party: Arc::from(party), user: Arc::from(user.unwrap_or("")) }
    }
}

impl From<&str> for Caller {
    fn from(party: &str) -> Self {
        Self::of(party, None)
    }
}

impl From<&String> for Caller {
    fn from(party: &String) -> Self {
        Self::of(party, None)
    }
}

type Rows = Arc<Mutex<HashMap<String, Queue>>>;

/// The slots, by row id.
#[derive(Default)]
pub struct LlmSlots {
    rows: Rows,
}

#[derive(Default)]
struct Queue {
    /// The row's `max_parallel` as the latest call saw it: a raised one lets
    /// the waiting calls in at once, a lowered one lets the held ones finish.
    limit: usize,
    held: usize,
    /// In the order they came.
    waiting: Vec<Waiter>,
    /// The number of the grant each party, and each user of a party, was
    /// last given, for who is next.
    served: HashMap<Arc<str>, u64>,
    served_users: HashMap<Caller, u64>,
    grants: u64,
    arrivals: u64,
}

struct Waiter {
    ticket: u64,
    class: LeaseClass,
    caller: Caller,
    wake: oneshot::Sender<LlmSlot>,
}

/// `waiting` (in the order the calls came) in groups by `key`, the groups in
/// turn order: the one `served` longest ago first (one never served before
/// any), then the one whose first call came first. Each group keeps the order
/// its calls came in.
fn grouped<'a>(waiting: Vec<&'a Waiter>, key: impl Fn(&'a Waiter) -> &'a str, served: impl Fn(&'a Waiter) -> u64) -> Vec<Vec<&'a Waiter>> {
    let mut groups: Vec<(u64, u64, &str, Vec<&Waiter>)> = Vec::new();
    for waiter in waiting {
        let name = key(waiter);
        match groups.iter_mut().find(|group| group.2 == name) {
            Some(group) => group.3.push(waiter),
            None => groups.push((served(waiter), waiter.ticket, name, vec![waiter])),
        }
    }
    groups.sort_by_key(|(served, first, ..)| (*served, *first));
    groups.into_iter().map(|(.., calls)| calls).collect()
}

/// The first of each line in turn, then the second of each, and so on.
fn interleave<T: Copy>(lines: Vec<Vec<T>>) -> Vec<T> {
    let longest = lines.iter().map(Vec::len).max().unwrap_or(0);
    (0..longest).flat_map(|pass| lines.iter().filter_map(move |line| line.get(pass).copied())).collect()
}

/// One of a row's slots, given back when dropped.
pub struct LlmSlot {
    rows: Rows,
    row: String,
}

impl Queue {
    fn idle(&self) -> bool {
        self.held == 0 && self.waiting.is_empty()
    }

    /// The waiting calls in the order they will be given a slot: the more
    /// urgent class first, and within a class the parties in the order of
    /// their last grant (never given one first, those by who came first), and
    /// each pass takes one call of each party. A party's calls go in its
    /// users' turns, ordered the same way. A party or user given a slot goes
    /// to the back of the next pass, so the order holds from one pass to the
    /// next.
    fn order(&self) -> Vec<u64> {
        let mut order = Vec::with_capacity(self.waiting.len());
        for class in [LeaseClass::Interactive, LeaseClass::UserJob, LeaseClass::Batch] {
            order.extend(self.order_in(class));
        }
        order
    }

    fn order_in(&self, class: LeaseClass) -> Vec<u64> {
        let waiting: Vec<&Waiter> = self.waiting.iter().filter(|waiter| waiter.class == class).collect();
        let parties = grouped(waiting, |waiter| &*waiter.caller.party, |waiter| self.served.get(&waiter.caller.party).copied().unwrap_or(0));
        let lines = parties
            .into_iter()
            .map(|calls| interleave(grouped(calls, |waiter| &*waiter.caller.user, |waiter| self.served_users.get(&waiter.caller).copied().unwrap_or(0))))
            .collect();
        interleave(lines).into_iter().map(|waiter| waiter.ticket).collect()
    }

    /// Gives the free slots to the waiting calls, in their order. The slots
    /// are sent by the caller after the lock is let go: a call that was
    /// dropped meanwhile gives its slot back through the lock again.
    fn grant(&mut self, rows: &Rows, row: &str) -> Vec<(oneshot::Sender<LlmSlot>, LlmSlot)> {
        let mut granted = Vec::new();
        while self.held < self.limit && !self.waiting.is_empty() {
            let next = self.order()[0];
            let at = self.waiting.iter().position(|waiter| waiter.ticket == next).expect("the order names a waiting call");
            let waiter = self.waiting.remove(at);
            self.held += 1;
            self.grants += 1;
            self.served.insert(waiter.caller.party.clone(), self.grants);
            self.served_users.insert(waiter.caller, self.grants);
            granted.push((waiter.wake, LlmSlot { rows: rows.clone(), row: row.to_string() }));
        }
        if self.served.len() > 64 || self.served_users.len() > 64 {
            let floor = self.grants.saturating_sub(REMEMBERED_GRANTS);
            self.served.retain(|_, grant| *grant > floor);
            self.served_users.retain(|_, grant| *grant > floor);
        }
        granted
    }
}

fn hand_over(granted: Vec<(oneshot::Sender<LlmSlot>, LlmSlot)>) {
    for (wake, slot) in granted {
        // A call that has gone away drops the slot with the message, and the
        // slot goes on to the next.
        let _ = wake.send(slot);
    }
}

impl Drop for LlmSlot {
    fn drop(&mut self) {
        let granted = {
            let mut rows = self.rows.lock();
            let Some(queue) = rows.get_mut(&self.row) else { return };
            queue.held = queue.held.saturating_sub(1);
            let granted = queue.grant(&self.rows, &self.row);
            if queue.idle() {
                rows.remove(&self.row);
            }
            granted
        };
        hand_over(granted);
    }
}

/// A call's place in the queue, taken away when the call stops waiting.
struct Place<'a> {
    rows: &'a Rows,
    row: &'a str,
    ticket: u64,
}

impl Place<'_> {
    /// Leaves the queue; `false` when the call was already given its slot.
    fn leave(&self) -> bool {
        let mut rows = self.rows.lock();
        let Some(queue) = rows.get_mut(self.row) else { return false };
        let before = queue.waiting.len();
        queue.waiting.retain(|waiter| waiter.ticket != self.ticket);
        let left = queue.waiting.len() != before;
        if queue.idle() {
            rows.remove(self.row);
        }
        left
    }

    /// How many calls are ahead; `None` once the call has its slot.
    fn ahead(&self) -> Option<usize> {
        let rows = self.rows.lock();
        rows.get(self.row)?.order().iter().position(|ticket| *ticket == self.ticket)
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.leave();
    }
}

impl LlmSlots {
    /// One of `row`'s slots for `user`, waited for up to `wait`; let go when
    /// dropped.
    pub async fn acquire(&self, row: &LlmModel, user: impl Into<Caller>, wait: Duration) -> Result<LlmSlot, SlotTimeout> {
        self.acquire_noting(row, user, Patience::up_to(wait), |_| {}).await
    }

    /// [`Self::acquire`], saying how many calls are ahead once the wait is
    /// past `patience.notice_after`, and again when the number changes.
    pub async fn acquire_noting(
        &self,
        row: &LlmModel,
        user: impl Into<Caller>,
        patience: Patience,
        on_wait: impl FnMut(usize),
    ) -> Result<LlmSlot, SlotTimeout> {
        self.acquire_for(&row.id, row.max_parallel, user, LeaseClass::Interactive, patience, on_wait).await
    }

    /// One of the `limit` slots of the server named `key` for `user`, in
    /// `class`, with the wait and the notice of [`Self::acquire_noting`]. The
    /// chat's rows are keyed by their ids; the AI-Router keys what it keeps
    /// to one call at a time by the server's address.
    pub async fn acquire_for(
        &self,
        key: &str,
        limit: usize,
        user: impl Into<Caller>,
        class: LeaseClass,
        patience: Patience,
        mut on_wait: impl FnMut(usize),
    ) -> Result<LlmSlot, SlotTimeout> {
        let caller = user.into();
        let (wake, mut slot) = oneshot::channel();
        let ticket = {
            let mut rows = self.rows.lock();
            let queue = rows.entry(key.to_string()).or_default();
            queue.limit = limit.max(1);
            queue.arrivals += 1;
            let ticket = queue.arrivals;
            queue.waiting.push(Waiter { ticket, class, caller, wake });
            ticket
        };
        // Every call goes through the queue, so that the slots are given in
        // one order whether or not there was a free one.
        let granted = {
            let mut rows = self.rows.lock();
            rows.get_mut(key).map(|queue| queue.grant(&self.rows, key)).unwrap_or_default()
        };
        hand_over(granted);
        let place = Place { rows: &self.rows, row: key, ticket };

        let started = Instant::now();
        let mut said: Option<usize> = None;
        loop {
            let waited = started.elapsed();
            let until = if waited < patience.notice_after { patience.notice_after - waited } else { LOOK_EVERY };
            let until = until.min(patience.give_up_after.saturating_sub(waited));
            tokio::select! {
                given = &mut slot => return Ok(given.expect("a waiting call is given its slot or leaves")),
                _ = tokio::time::sleep(until) => {}
            }
            let waited = started.elapsed();
            if waited >= patience.give_up_after {
                // Given its slot in the moment between: take it.
                if !place.leave() {
                    if let Ok(given) = slot.try_recv() {
                        return Ok(given);
                    }
                }
                return Err(SlotTimeout { waited });
            }
            if waited >= patience.notice_after {
                if let Some(ahead) = place.ahead() {
                    if said != Some(ahead) {
                        said = Some(ahead);
                        on_wait(ahead);
                    }
                }
            }
        }
    }

    /// Whether a call on `row` would not wait now: one of its slots is free
    /// and nobody waits for it (a row not called yet has all of them).
    pub fn is_free(&self, row: &LlmModel) -> bool {
        match self.rows.lock().get(&row.id) {
            Some(queue) => queue.waiting.is_empty() && queue.held < row.max_parallel.max(1),
            None => true,
        }
    }

    /// How many calls wait for `row` now.
    pub fn waiting(&self, row: &LlmModel) -> usize {
        self.waiting_for(&row.id)
    }

    /// How many calls wait for the server named `key` now.
    pub fn waiting_for(&self, key: &str) -> usize {
        self.rows.lock().get(key).map_or(0, |queue| queue.waiting.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    fn row(id: &str, max_parallel: Option<u32>) -> LlmModel {
        let mut spec = serde_json::json!({"service": "ollama", "url": "http://127.0.0.1:9", "group": "gpu1", "model": id, "id": id});
        if let Some(limit) = max_parallel {
            spec["max_parallel"] = serde_json::json!(limit);
        }
        crate::config::llm_models(&crate::config::parse_ai_endpoints(&serde_json::json!([spec]).to_string()), &Default::default()).remove(0)
    }

    async fn waits(slots: &LlmSlots, row: &LlmModel) -> bool {
        tokio::time::timeout(Duration::from_millis(50), slots.acquire(row, "someone", LONG)).await.is_err()
    }

    /// Calls queued by `(user, label)` in this order behind a slot `holder`
    /// holds, each recording its label when it is given the slot and letting
    /// go at once. Returns the labels in the order the slots were given.
    async fn given_in_order(slots: &Arc<LlmSlots>, row: &LlmModel, holder: &str, waiting: &[(&str, &str)]) -> Vec<String> {
        let waiting: Vec<(Caller, &str)> = waiting.iter().map(|(user, label)| (Caller::from(*user), *label)).collect();
        given_in_order_to(slots, row, holder, &waiting).await
    }

    /// [`given_in_order`] for callers named by party and user.
    async fn given_in_order_to(slots: &Arc<LlmSlots>, row: &LlmModel, holder: &str, waiting: &[(Caller, &str)]) -> Vec<String> {
        let held = slots.acquire(row, holder, LONG).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        for (index, (caller, label)) in waiting.iter().enumerate() {
            let (queue, called, order) = (slots.clone(), row.clone(), order.clone());
            let (user, label) = (caller.clone(), label.to_string());
            tasks.push(tokio::spawn(async move {
                let slot = queue.acquire(&called, user, LONG).await.unwrap();
                order.lock().push(label);
                drop(slot);
            }));
            while slots.waiting(row) <= index {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        drop(held);
        for task in tasks {
            task.await.unwrap();
        }
        let order = order.lock().clone();
        order
    }

    /// A row takes one call at a time by default; another row does not wait
    /// for it; a raised limit takes effect at the next call.
    #[tokio::test]
    async fn a_row_takes_its_limit_and_no_more() {
        let slots = LlmSlots::default();
        let one = row("a", None);
        let held = slots.acquire(&one, "u", LONG).await.unwrap();
        assert!(waits(&slots, &one).await, "a second call on a row of one slot waits");
        assert!(!waits(&slots, &row("b", None)).await, "another row does not wait");
        assert!(!slots.is_free(&one), "the one slot is held");
        assert!(slots.is_free(&row("b", None)), "another row is free");
        drop(held);
        assert!(slots.is_free(&one) && !waits(&slots, &one).await);

        let two = row("a", Some(2));
        let first = slots.acquire(&two, "u", LONG).await.unwrap();
        let second = slots.acquire(&two, "u", LONG).await.unwrap();
        assert!(waits(&slots, &two).await);
        drop((first, second));
    }

    /// A raised limit lets in the calls that were waiting, not only the
    /// next ones.
    #[tokio::test]
    async fn a_raised_limit_lets_the_waiting_calls_in() {
        let slots = Arc::new(LlmSlots::default());
        let one = row("a", None);
        let held = slots.acquire(&one, "u", LONG).await.unwrap();
        let waiting = tokio::spawn({
            let (slots, one) = (slots.clone(), one.clone());
            async move { slots.acquire(&one, "v", LONG).await.map(|_| ()) }
        });
        while slots.waiting(&one) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // Another call comes with the row's limit raised: both go in.
        let _third = slots.acquire(&row("a", Some(3)), "w", LONG).await.unwrap();
        tokio::time::timeout(Duration::from_secs(2), waiting).await.expect("the waiting call went in").unwrap().unwrap();
        drop(held);
    }

    /// Four calls of one user and one of another wait: the other user's call
    /// goes after the first of the four, not after all of them.
    #[tokio::test]
    async fn users_take_turns() {
        let slots = Arc::new(LlmSlots::default());
        let order = given_in_order(&slots, &row("a", None), "holder", &[("A", "a1"), ("A", "a2"), ("A", "a3"), ("A", "a4"), ("B", "b1")]).await;
        assert_eq!(order, ["a1", "b1", "a2", "a3", "a4"]);
    }

    /// The user who holds the slot was given one last: they go behind the
    /// users who wait without one, however early their call came, and a
    /// user's own calls keep their order.
    #[tokio::test]
    async fn the_user_served_last_waits_behind_the_one_waiting() {
        let slots = Arc::new(LlmSlots::default());
        let order = given_in_order(&slots, &row("a", None), "A", &[("A", "a1"), ("B", "b1"), ("A", "a2"), ("C", "c1"), ("B", "b2")]).await;
        assert_eq!(order, ["b1", "c1", "a1", "b2", "a2"]);
    }

    /// The turns go round the parties, and within a party round its users:
    /// two users of one party take turns, a party of many users takes no more
    /// than a party that names none, and a party served last waits behind
    /// the others.
    #[tokio::test]
    async fn parties_take_turns_and_their_users_take_turns_within_them() {
        let slots = Arc::new(LlmSlots::default());
        let of = |party: &str, user: &str| Caller::of(party, Some(user));
        let order = given_in_order_to(
            &slots,
            &row("a", None),
            "holder",
            &[(of("T", "alice"), "alice1"), (of("T", "alice"), "alice2"), (of("T", "bob"), "bob1"), (Caller::from("U"), "u1"), (Caller::from("U"), "u2")],
        )
        .await;
        assert_eq!(order, ["alice1", "u1", "bob1", "u2", "alice2"], "the users of T alternate, and T and U alternate");

        let many: Vec<(Caller, &str)> = ["1", "2", "3"].iter().map(|user| (of("T", user), "t")).chain((0..3).map(|_| (Caller::from("U"), "u"))).collect();
        let order = given_in_order_to(&slots, &row("b", None), "holder", &many).await;
        assert_eq!(order, ["t", "u", "t", "u", "t", "u"], "naming three users does not make three shares");

        // T holds the slot: a user of T who has not been served waits behind U, which came later.
        let order = given_in_order_to(&slots, &row("c", None), "T", &[(of("T", "alice"), "alice1"), (Caller::from("U"), "u1")]).await;
        assert_eq!(order, ["u1", "alice1"], "the party was served last, whichever of its users was");
    }

    /// The class goes before the users' turns: an interactive call that comes
    /// last is given the slot before the batch calls that came first, whoever
    /// they are, and within a class the users still take turns.
    #[tokio::test]
    async fn a_more_urgent_class_goes_first_and_the_users_take_turns_within_it() {
        let slots = Arc::new(LlmSlots::default());
        let held = slots.acquire_for("server", 1, "holder", LeaseClass::Batch, Patience::up_to(LONG), |_| {}).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        let queued = [("A", LeaseClass::Batch, "a-batch-1"), ("A", LeaseClass::Batch, "a-batch-2"), ("B", LeaseClass::Batch, "b-batch"), ("C", LeaseClass::UserJob, "c-job"), ("D", LeaseClass::Interactive, "d-chat")];
        for (index, (user, class, label)) in queued.into_iter().enumerate() {
            let (queue, order) = (slots.clone(), order.clone());
            tasks.push(tokio::spawn(async move {
                let slot = queue.acquire_for("server", 1, user, class, Patience::up_to(LONG), |_| {}).await.unwrap();
                order.lock().push(label);
                drop(slot);
            }));
            while slots.waiting_for("server") <= index {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        drop(held);
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(*order.lock(), ["d-chat", "c-job", "a-batch-1", "b-batch", "a-batch-2"]);
    }

    /// A call stops waiting at its end, leaves the queue, and the row goes
    /// on to the next.
    #[tokio::test]
    async fn a_wait_ends() {
        let slots = LlmSlots::default();
        let one = row("a", None);
        let held = slots.acquire(&one, "u", LONG).await.unwrap();
        let started = Instant::now();
        let timeout = slots.acquire(&one, "v", Duration::from_millis(120)).await.err().expect("the wait ended");
        assert!(started.elapsed() >= Duration::from_millis(120) && started.elapsed() < Duration::from_secs(5));
        assert!(timeout.waited >= Duration::from_millis(120));
        assert_eq!(slots.waiting(&one), 0, "a call that gave up is not left in the queue");
        drop(held);
        assert!(slots.is_free(&one) && !waits(&slots, &one).await, "the slot goes to the next call, not to the one that left");
    }

    /// A call dropped while it waits leaves the queue; one given its slot
    /// in the same moment gives it back.
    #[tokio::test]
    async fn a_call_that_goes_away_gives_its_place_and_its_slot_back() {
        let slots = Arc::new(LlmSlots::default());
        let one = row("a", None);
        let held = slots.acquire(&one, "u", LONG).await.unwrap();
        let gone = tokio::spawn({
            let (slots, one) = (slots.clone(), one.clone());
            async move { slots.acquire(&one, "v", LONG).await.map(|_| ()) }
        });
        while slots.waiting(&one) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        gone.abort();
        let _ = gone.await;
        assert_eq!(slots.waiting(&one), 0);
        drop(held);
        assert!(slots.is_free(&one), "nothing is held and nothing waits");
        assert!(!waits(&slots, &one).await);
    }

    /// A call that waits says how many are ahead of it once it has waited a
    /// while, and again when the number changes.
    #[tokio::test]
    async fn a_waiting_call_says_how_many_are_ahead() {
        let slots = Arc::new(LlmSlots::default());
        let one = row("a", None);
        let held = slots.acquire(&one, "holder", LONG).await.unwrap();
        // Two of A's calls wait, and B's call comes after them: it goes
        // after A's first and before A's second.
        let waiting = (0..2)
            .map(|_| {
                let (slots, one) = (slots.clone(), one.clone());
                tokio::spawn(async move { slots.acquire(&one, "A", LONG).await.map(|_| ()) })
            })
            .collect::<Vec<_>>();
        while slots.waiting(&one) < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let said = Arc::new(Mutex::new(Vec::new()));
        let patience = Patience { give_up_after: LONG, notice_after: Duration::from_millis(100) };
        let call = tokio::spawn({
            let (slots, one, said) = (slots.clone(), one.clone(), said.clone());
            async move { slots.acquire_noting(&one, "B", patience, |ahead| said.lock().push(ahead)).await.map(|_| ()) }
        });
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_eq!(*said.lock(), [1], "B's call is behind A's first and before A's second, and says so once");
        drop(held);
        call.await.unwrap().unwrap();
        for task in waiting {
            task.await.unwrap().unwrap();
        }
    }

    /// Nothing is said by a call that did not wait.
    #[tokio::test]
    async fn a_call_that_did_not_wait_says_nothing() {
        let slots = LlmSlots::default();
        let said = Mutex::new(Vec::new());
        slots.acquire_noting(&row("a", None), "A", Patience::up_to(LONG), |ahead| said.lock().push(ahead)).await.unwrap();
        assert!(said.lock().is_empty());
    }

    /// An idle row is forgotten, with who was served.
    #[tokio::test]
    async fn an_idle_row_is_forgotten() {
        let slots = LlmSlots::default();
        let one = row("a", None);
        drop(slots.acquire(&one, "A", LONG).await.unwrap());
        assert!(slots.rows.lock().is_empty());
    }
}
