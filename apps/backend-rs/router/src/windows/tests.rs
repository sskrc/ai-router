//! The windows against an arbiter of the test's own, on a clock that is
//! stopped: who gets the next window when the models do not fit together, when
//! a window is told to yield, and when it lapses.

use super::*;
use ai_router_core::arbiter::models::Evictor;

const MINUTE: Duration = Duration::from_secs(60);
const GB: u64 = 1 << 30;

/// What the arbiter was asked to unload.
#[derive(Default)]
struct Recorder {
    evicted: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl Evictor for Recorder {
    async fn evict(&self, key: &ModelKey) -> bool {
        self.evicted.lock().push(key.model.clone());
        true
    }
}

struct Rig {
    gpu: &'static GpuGroups,
    windows: Arc<Windows>,
    recorder: Arc<Recorder>,
}

fn new_rig() -> Rig {
    let gpu = test_groups();
    let recorder = Arc::new(Recorder::default());
    gpu.set_evictor(recorder.clone());
    Rig { gpu, windows: Windows::new(gpu, WindowConfig::default()), recorder }
}

fn key(model: &str) -> ModelKey {
    ModelKey::new("gpu1", "ollama", model)
}

fn work(model: &str) -> Work {
    Work { key: key(model), row: model.to_string(), takes_gpu: true }
}

fn ask(pending: u64) -> Ask {
    Ask { pending, oldest_age_seconds: 0 }
}

const SHORT: Duration = Duration::from_secs(2);

fn users(gpu: &GpuGroups, model: &str) -> usize {
    gpu.snapshot().into_iter().flat_map(|group| group.models).find(|shown| shown.model == model).map_or(0, |shown| shown.users)
}

impl Rig {
    /// Lets `time` pass with the caller renewing the window every 20 seconds,
    /// as a caller does (a window is a lease of a minute).
    async fn pass_renewing(&self, token: &str, id: &str, time: Duration) {
        let mut left = time;
        while !left.is_zero() {
            let step = left.min(Duration::from_secs(20));
            tokio::time::advance(step).await;
            left -= step;
            assert!(self.windows.renew(token, id, None).is_some(), "the window was kept");
        }
    }

    async fn open(&self, token: &str, model: &str, pending: u64) -> Option<Granted> {
        self.windows.open(token, &work(model), ask(pending), 4, SHORT).await
    }
}

/// A free group gives its window at once: the model is in use for as long as
/// the window lasts, and given back with it.
#[tokio::test(start_paused = true)]
async fn a_free_group_gives_its_window_at_once_and_holds_the_model() {
    let rig = new_rig();
    let granted = rig.open("a", "gemma4", 12).await.expect("a window");
    assert_eq!((granted.row.as_str(), granted.max_in_flight, granted.lease_seconds), ("gemma4", 4, 60));
    assert_eq!(users(rig.gpu, "gemma4"), 1, "the window is a use of the model");
    let again = rig.open("a", "gemma4", 11).await.unwrap();
    assert_eq!(again.id, granted.id, "a token has one window for a model");
    assert_eq!(rig.windows.snapshot().windows[0].pending, 11);

    rig.windows.close("a", &granted.id);
    assert_eq!(users(rig.gpu, "gemma4"), 0);
    assert!(rig.windows.snapshot().windows.is_empty());
    rig.windows.close("a", &granted.id);
}

/// A model another token's window holds is not displaced while the window is
/// young, nor while its caller has work; the caller that has none is told to
/// yield, and the other token's window opens when it gives the window back.
#[tokio::test(start_paused = true)]
async fn a_window_is_held_while_its_caller_has_work_and_given_on_when_it_has_none() {
    let rig = new_rig();
    let a = rig.open("a", "m1", 100).await.unwrap();
    assert!(rig.open("b", "m2", 5).await.is_none(), "m1 is held: B's request ends without a window");
    assert!(rig.recorder.evicted.lock().is_empty());

    rig.pass_renewing("a", &a.id, 3 * MINUTE + Duration::from_secs(1)).await;
    let kept = rig.windows.renew("a", &a.id, Some(ask(40))).unwrap();
    assert_eq!(kept.yield_for, None, "past the least time, with work left, A keeps it");
    assert!(rig.open("b", "m2", 5).await.is_none());

    let drained = rig.windows.renew("a", &a.id, Some(ask(0))).unwrap();
    assert_eq!(drained.yield_for, Some(Why::Drained), "A has nothing left to send");
    assert!(rig.open("b", "m2", 5).await.is_none(), "A has not given it back: B's attempt does not unload m1 under it");
    rig.windows.close("a", &a.id);
    let b = rig.open("b", "m2", 5).await.expect("B's turn");
    assert_eq!(*rig.recorder.evicted.lock(), ["m1"], "m1 went for m2");
    assert_eq!(b.row, "m2");
}

/// A window with no work left is not told to yield before the least time.
#[tokio::test(start_paused = true)]
async fn the_least_time_is_kept_even_with_no_work_left() {
    let rig = new_rig();
    let a = rig.open("a", "m1", 1).await.unwrap();
    rig.pass_renewing("a", &a.id, MINUTE).await;
    assert_eq!(rig.windows.renew("a", &a.id, Some(ask(0))).unwrap().yield_for, None, "3 minutes are not up");
    assert!(rig.open("b", "m2", 5).await.is_none());
    rig.pass_renewing("a", &a.id, 2 * MINUTE + Duration::from_secs(1)).await;
    assert_eq!(rig.windows.renew("a", &a.id, Some(ask(0))).unwrap().yield_for, Some(Why::Drained));
}

/// At the longest, a window that still has work yields to another model that
/// waits.
#[tokio::test(start_paused = true)]
async fn at_the_longest_hold_another_model_that_waits_displaces_a_window_with_work() {
    let rig = new_rig();
    let a = rig.open("a", "m1", 100_000).await.unwrap();
    // B's demand stays: a caller asks again as soon as a request ended.
    assert!(rig.open("b", "m2", 5).await.is_none());
    rig.pass_renewing("a", &a.id, 19 * MINUTE).await;
    assert!(rig.open("b", "m2", 5).await.is_none());
    assert_eq!(rig.windows.renew("a", &a.id, Some(ask(90_000))).unwrap().yield_for, None, "19 minutes");
    rig.pass_renewing("a", &a.id, MINUTE + Duration::from_secs(1)).await;
    assert!(rig.open("b", "m2", 5).await.is_none());
    let renewed = rig.windows.renew("a", &a.id, Some(ask(80_000))).unwrap();
    assert_eq!(renewed.yield_for, Some(Why::OtherModel));
    rig.windows.close("a", &a.id);
    assert!(rig.open("b", "m2", 5).await.is_some());
    // And with nobody waiting, the same window would have gone on.
    let rig = new_rig();
    let a = rig.open("a", "m1", 100_000).await.unwrap();
    rig.pass_renewing("a", &a.id, 21 * MINUTE).await;
    assert_eq!(rig.windows.renew("a", &a.id, Some(ask(80_000))).unwrap().yield_for, None);
}

/// Of the tokens that wait, the one served longest ago goes first, whatever
/// the counts: the tokens take turns.
#[tokio::test(start_paused = true)]
async fn the_tokens_take_turns_whatever_the_counts() {
    let rig = new_rig();
    // A and then B have each had a window.
    let a = rig.open("a", "m1", 1).await.unwrap();
    rig.windows.close("a", &a.id);
    tokio::time::advance(Duration::from_secs(5)).await;
    let b = rig.open("b", "m2", 1).await.unwrap();
    rig.windows.close("b", &b.id);
    tokio::time::advance(Duration::from_secs(5)).await;

    // Both ask for models that are not loaded: B has by far the more work.
    rig.windows.post("b", &work("m4"), ask(50_000));
    rig.windows.post("a", &work("m3"), ask(2));
    let first = rig.open("a", "m3", 2).await.expect("A was served longest ago");
    assert_eq!(first.row, "m3");
    assert!(rig.open("b", "m4", 50_000).await.is_none(), "B waits for A's window");
    rig.windows.close("a", &first.id);
    assert!(rig.open("b", "m4", 50_000).await.is_some());
}

/// One token's demands, with the group free: the heavier loads first, by the
/// count and by the age.
#[tokio::test(start_paused = true)]
async fn of_one_tokens_demands_the_heavier_goes_first() {
    let rig = new_rig();
    rig.windows.post("a", &work("small"), ask(3));
    rig.windows.post("a", &work("large"), ask(900));
    assert!(rig.open("a", "small", 3).await.is_none(), "the large one is before it");
    let granted = rig.open("a", "large", 900).await.unwrap();
    assert_eq!(granted.row, "large");

    // An old item weighs as a long list would: 6 hours is as much as 360
    // minutes' worth, more than 300 items.
    let rig = new_rig();
    rig.windows.post("a", &work("many"), Ask { pending: 300, oldest_age_seconds: 0 });
    rig.windows.post("a", &work("old"), Ask { pending: 3, oldest_age_seconds: 6 * 3600 });
    assert!(rig.open("a", "many", 300).await.is_none());
    assert!(rig.windows.open("a", &work("old"), Ask { pending: 3, oldest_age_seconds: 6 * 3600 }, 4, SHORT).await.is_some());
}

/// The caller says how many and how old, as large as a u64 holds: the weight does not wrap
/// (in a debug build it would panic) and the largest still weighs the most (issue-audit-fixes-2026-11-24.md).
#[tokio::test(start_paused = true)]
async fn the_largest_numbers_a_caller_can_say_do_not_wrap() {
    let rig = new_rig();
    rig.windows.post("a", &work("small"), ask(3));
    rig.windows.post("a", &work("huge"), Ask { pending: u64::MAX, oldest_age_seconds: u64::MAX });
    tokio::time::advance(Duration::from_secs(5)).await;
    let snapshot = rig.windows.snapshot();
    let huge = snapshot.demands.iter().find(|demand| demand.pending == u64::MAX).unwrap();
    assert!(huge.score.is_finite() && huge.score > 80.0, "{}", huge.score);
    assert!(rig.open("a", "small", 3).await.is_none(), "the huge one is before it");
    assert!(rig.windows.open("a", &work("huge"), Ask { pending: u64::MAX, oldest_age_seconds: u64::MAX }, 4, SHORT).await.is_some());
}

/// A chat that waits for another model makes the window yield, and is given
/// the group when the window is back; a request cannot be started under a
/// window that was told to yield.
#[tokio::test(start_paused = true)]
async fn a_chat_that_waits_makes_the_window_yield() {
    let rig = new_rig();
    let a = rig.open("a", "m1", 100).await.unwrap();
    assert_eq!(rig.windows.renew("a", &a.id, None).unwrap().yield_for, None, "nobody waits");
    let chat = {
        let gpu = rig.gpu;
        tokio::spawn(async move { gpu.use_model(&key("m2"), LeaseClass::Interactive, Duration::from_secs(120)).await.map(drop) })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let renewed = rig.windows.renew("a", &a.id, None).unwrap();
    assert_eq!(renewed.yield_for, Some(Why::Urgent), "a more urgent caller waits for the group");
    assert!(renewed.expires_in_seconds <= 30, "the window is not extended past the grace");
    let running = rig.windows.enter("a", &a.id, &["m1"]);
    assert_eq!(running.err(), Some(Refusal::Closing), "no new request under it");
    assert_eq!(rig.windows.renew("a", &a.id, None).unwrap().yield_for, Some(Why::Urgent), "it stays told");

    rig.windows.close("a", &a.id);
    chat.await.unwrap().expect("the chat has its model");
    assert_eq!(*rig.recorder.evicted.lock(), ["m1"]);
}

/// A caller that does not give the window back, told to yield, loses it at
/// the end of the grace; one that does not renew loses it a lease after.
#[tokio::test(start_paused = true)]
async fn a_window_that_is_not_given_back_lapses() {
    let rig = new_rig();
    let a = rig.open("a", "m1", 100).await.unwrap();
    let chat = {
        let gpu = rig.gpu;
        tokio::spawn(async move { gpu.use_model(&key("m2"), LeaseClass::Interactive, Duration::from_secs(600)).await.map(drop) })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.windows.renew("a", &a.id, None).unwrap().yield_for, Some(Why::Urgent));
    // The caller goes away. The grace passes; the chat gets its model.
    tokio::time::advance(Duration::from_secs(31)).await;
    chat.await.unwrap().expect("the chat has its model once the window lapsed");
    assert!(rig.windows.renew("a", &a.id, None).is_none(), "the window is gone");
    assert!(rig.windows.snapshot().windows.is_empty());

    // And a window not renewed at all.
    let b = rig.open("b", "m3", 5).await.unwrap();
    tokio::time::advance(MINUTE + Duration::from_secs(1)).await;
    assert!(rig.windows.renew("b", &b.id, None).is_none(), "a lease passed");
    assert_eq!(users(rig.gpu, "m3"), 0, "its use of the model went with it");
}

/// Models that fit the group together are given windows together; nothing is
/// unloaded for the second.
#[tokio::test(start_paused = true)]
async fn models_that_fit_the_budget_get_their_windows_together() {
    let rig = new_rig();
    rig.gpu.set_budget("gpu1", Some(12 * GB), GB / 2);
    rig.gpu.observe_size(&key("m1"), 6 * GB);
    rig.gpu.observe_size(&key("m2"), 3 * GB);
    rig.gpu.observe_size(&key("m3"), 8 * GB);
    let a = rig.open("a", "m1", 10).await.unwrap();
    let b = rig.open("b", "m2", 10).await.expect("beside m1, at once");
    assert!(rig.recorder.evicted.lock().is_empty());
    assert_eq!((users(rig.gpu, "m1"), users(rig.gpu, "m2")), (1, 1));
    // A third that fits beside neither waits.
    assert!(rig.open("c", "m3", 10).await.is_none());
    rig.windows.close("a", &a.id);
    rig.windows.close("b", &b.id);
}

/// A request under a window is counted: no more than `max_in_flight` at once,
/// only for the window's row, only for the token that holds it.
#[tokio::test(start_paused = true)]
async fn a_window_takes_as_many_requests_as_it_was_given_for() {
    let rig = new_rig();
    let granted = rig.windows.open("a", &work("m1"), ask(9), 2, SHORT).await.unwrap();
    let first = rig.windows.enter("a", &granted.id, &["m1"]).unwrap();
    let _second = rig.windows.enter("a", &granted.id, &["m1"]).unwrap();
    assert_eq!(rig.windows.enter("a", &granted.id, &["m1"]).err(), Some(Refusal::Full));
    assert_eq!(rig.windows.snapshot().windows[0].in_flight, 2);
    drop(first);
    assert!(rig.windows.enter("a", &granted.id, &["m1"]).is_ok(), "a request that ended makes room");
    assert_eq!(rig.windows.enter("a", &granted.id, &["other"]).err(), Some(Refusal::WrongRow));
    assert_eq!(rig.windows.enter("b", &granted.id, &["m1"]).err(), Some(Refusal::Unknown), "another token's window is not found");
    assert_eq!(rig.windows.enter("a", "win_nope", &["m1"]).err(), Some(Refusal::Unknown));
    assert!(rig.windows.renew("b", &granted.id, None).is_none(), "nor renewed");
    rig.windows.close("b", &granted.id);
    assert_eq!(rig.windows.snapshot().windows.len(), 1, "nor given back");
}

/// A row on a hosted API takes no device: its window is given at once, even
/// when the group is held, and holds no model.
#[tokio::test(start_paused = true)]
async fn a_hosted_row_is_given_a_window_without_a_device() {
    let rig = new_rig();
    let _held = rig.open("a", "m1", 10).await.unwrap();
    let hosted = Work { key: ModelKey::new("cloud", "openai", "gpt"), row: "cloud".to_string(), takes_gpu: false };
    let granted = rig.windows.open("b", &hosted, ask(5), 2, SHORT).await.expect("no device to wait for");
    assert_eq!(rig.windows.renew("b", &granted.id, Some(ask(0))).unwrap().max_in_flight, 2);
    rig.windows.close("b", &granted.id);
    assert!(rig.windows.snapshot().windows.iter().all(|window| window.token == "a"));
}

/// A demand not said again is forgotten, and a window shows what it has left.
#[tokio::test(start_paused = true)]
async fn a_demand_that_is_not_repeated_is_forgotten() {
    let rig = new_rig();
    rig.windows.post("a", &work("m1"), ask(9));
    assert_eq!(rig.windows.snapshot().demands.len(), 1);
    assert_eq!(rig.windows.snapshot().demands[0].pending, 9);
    tokio::time::advance(MINUTE + Duration::from_secs(1)).await;
    assert!(rig.windows.snapshot().demands.is_empty());
}

/// Two requests for the same window at once make one window.
#[tokio::test(start_paused = true)]
async fn two_requests_at_once_make_one_window() {
    let rig = new_rig();
    let windows = rig.windows.clone();
    let wanted = work("m1");
    let (first, second) = tokio::join!(rig.open("a", "m1", 1), windows.open("a", &wanted, ask(1), 4, SHORT));
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(first.id, second.id);
    assert_eq!(rig.windows.snapshot().windows.len(), 1);
    assert_eq!(users(rig.gpu, "m1"), 1);
}

/// An interactive caller that waits for another model is heard at once, not at
/// the next renewal: the window closes, a request its caller sends before it
/// hears `yield` is taken holding a use of its own, and the window's use goes
/// as soon as no request leans on it (batch-preemption-2026-11-29.md).
#[tokio::test(start_paused = true)]
async fn an_interactive_caller_is_heard_at_once_and_the_window_lets_go() {
    let rig = new_rig();
    let a = rig.open("a", "m1", 100).await.unwrap();
    let mut running = rig.windows.enter("a", &a.id, &["m1"]).unwrap();
    assert!(running.attached());
    assert_eq!(running.model_use().map(|(key, _)| key), Some(key("m1")), "the window holds the model for it");
    let chat = {
        let gpu = rig.gpu;
        tokio::spawn(async move { gpu.use_model(&key("m2"), LeaseClass::Interactive, Duration::from_secs(120)).await.map(drop) })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.windows.snapshot().windows[0].yielding, Some(Why::Urgent), "closing before any renewal");
    assert!(!chat.is_finished(), "a request leans on the window's use");

    let next = rig.windows.enter("a", &a.id, &["m1"]).expect("the caller has not heard yet");
    assert!(!next.attached() && next.model_use().is_none(), "it holds a use of its own");
    // The running request is stopped for the chat: it lets go of the window's use.
    running.detach();
    tokio::time::timeout(Duration::from_secs(1), chat).await.expect("the chat has its model at once").unwrap().expect("granted");
    assert_eq!(*rig.recorder.evicted.lock(), ["m1"]);

    tokio::time::advance(Duration::from_secs(25)).await;
    let renewed = rig.windows.renew("a", &a.id, None).expect("the grace runs from the renewal, not from the chat's coming");
    assert_eq!(renewed.yield_for, Some(Why::Urgent), "the caller hears it at its renewal");
    assert_eq!(renewed.expires_in_seconds, 30);
    assert_eq!(rig.windows.enter("a", &a.id, &["m1"]).err(), Some(Refusal::Closing), "and sends no more");
    drop((running, next));
    rig.windows.close("a", &a.id);
}

/// A job that waits for another model closes the window too, but the
/// requests in hand run to their end before the window's use goes.
#[tokio::test(start_paused = true)]
async fn a_job_waits_for_the_requests_in_hand() {
    let rig = new_rig();
    let a = rig.open("a", "m1", 100).await.unwrap();
    let running = rig.windows.enter("a", &a.id, &["m1"]).unwrap();
    let job = {
        let gpu = rig.gpu;
        tokio::spawn(async move { gpu.use_model(&key("m2"), LeaseClass::UserJob, Duration::from_secs(120)).await.map(drop) })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(rig.windows.snapshot().windows[0].yielding, Some(Why::Urgent));
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(!job.is_finished(), "the request in hand is not stopped for a job");
    drop(running);
    tokio::time::timeout(Duration::from_secs(1), job).await.expect("the job has its model once it ended").unwrap().expect("granted");
    rig.windows.close("a", &a.id);
}
