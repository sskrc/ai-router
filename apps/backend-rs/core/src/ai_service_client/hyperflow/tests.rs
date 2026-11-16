//! The client of HyperFlow against the mock of its API (`mock_hyperflow`): what it asks, what it does
//! not believe, and what it never does twice.

use super::super::mock_hyperflow::{webm_bytes, HyperflowBehavior, MockHyperflow, Output, UrlShape};
use super::*;
use axum::http::StatusCode;
use serde_json::json;

const QUICK: Duration = Duration::from_secs(5);
const KEY: &str = "a-key-of-sixteen-chars";

/// A directory of the test's own, removed when it ends.
struct Dir(std::path::PathBuf);
impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("ai-router-hyperflow-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self) -> std::path::PathBuf {
        self.0.join("out.webm")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn engine(mock: &MockHyperflow, key: Option<&str>) -> Hyperflow {
    Hyperflow::new(mock.client(), &mock.url, key)
}

fn clip() -> VideoRequest {
    VideoRequest { prompt: "a red fox walks through snow".to_string(), steps: 4, frames: 56, res: "864x480".to_string(), seed: 7, first: None }
}

/// The instant a start gives up: far off.
fn deadline() -> tokio::time::Instant {
    tokio::time::Instant::now() + Duration::from_secs(30 * 60)
}

fn fast(behavior: HyperflowBehavior) -> HyperflowBehavior {
    HyperflowBehavior { polls_to_finish: 1, ..behavior }
}

/// A clip runs to its WebM; every request carries the key as `X-API-Key` and never as a bearer.
#[tokio::test]
async fn a_clip_runs_to_its_webm_with_the_key_as_x_api_key() {
    let mock = MockHyperflow::start_keyed(KEY).await;
    mock.set(fast(HyperflowBehavior::default()));
    let hyperflow = engine(&mock, Some(KEY));
    let state = hyperflow.state(QUICK).await.unwrap();
    assert_eq!((state.busy, state.loaded, state.vram_bytes), (Some(false), Some(false), None));

    let cancel = CancellationToken::new();
    let id = hyperflow.submit(&clip(), &cancel, deadline()).await.unwrap();
    let body = mock.last_body("create").unwrap();
    assert_eq!(body, json!({"prompt": "a red fox walks through snow", "mode": "t2v", "steps": 4, "frames": 56, "res": "864x480", "seed": 7}));
    let mut seen = Vec::new();
    let done = hyperflow.await_job(&id, &cancel, QUICK, |job| seen.push(job.progress)).await.unwrap();
    assert_eq!((done.state, done.url.as_deref()), (JobState::Done, Some(format!("/out/{id}.webm").as_str())));
    assert_eq!(seen, [Some(1.0)]);
    let dir = Dir::new();
    let bytes = hyperflow.fetch_output(&done, &dir.file(), OUTPUT_MAX_BYTES, &CancellationToken::new()).await.unwrap();
    assert_eq!(std::fs::read(dir.file()).unwrap(), webm_bytes());
    assert_eq!(bytes, webm_bytes().len() as u64);

    let keys = mock.keys_seen();
    assert!(keys.len() >= 5 && keys.iter().all(|key| key.as_deref() == Some(KEY)), "{keys:?}");
    assert!(!mock.bearer_seen(), "the key goes as X-API-Key, not as a bearer");
    assert_eq!(mock.requests("unauthorized"), 0);

    // Without the row's key the engine refuses, and the state says why (it is not up).
    let refused = engine(&mock, None).state(QUICK).await.unwrap_err();
    assert!(refused.contains("401"), "{refused}");
}

/// A picture goes as base64 and makes the job `i2v`.
#[tokio::test]
async fn a_first_picture_makes_it_i2v() {
    let mock = MockHyperflow::start().await;
    let hyperflow = engine(&mock, None);
    let request = VideoRequest { first: Some(b"\x89PNG-a-picture".to_vec()), ..clip() };
    hyperflow.submit(&request, &CancellationToken::new(), deadline()).await.unwrap();
    let body = mock.last_body("create").unwrap();
    assert_eq!(body["mode"], "i2v");
    assert_eq!(body["first"], "iVBORy1hLXBpY3R1cmU=");
}

/// A request the engine does not take is not sent.
#[tokio::test]
async fn a_request_the_engine_does_not_take_is_not_sent() {
    let mock = MockHyperflow::start().await;
    let hyperflow = engine(&mock, None);
    let cancel = CancellationToken::new();
    let bad = [
        VideoRequest { prompt: "  ".to_string(), ..clip() },
        VideoRequest { prompt: "x".repeat(PROMPT_MAX_CHARS + 1), ..clip() },
        VideoRequest { steps: 5, ..clip() },
        VideoRequest { frames: 57, ..clip() },
        VideoRequest { res: "100x100".to_string(), ..clip() },
        VideoRequest { seed: SEED_MAX + 1, ..clip() },
        VideoRequest { first: Some(Vec::new()), ..clip() },
        VideoRequest { first: Some(vec![0; FIRST_PICTURE_MAX_BYTES as usize + 1]), ..clip() },
    ];
    for request in bad {
        assert!(hyperflow.submit(&request, &cancel, deadline()).await.is_err());
    }
    assert_eq!(mock.requests("create"), 0);
    assert_eq!(mock.requests("list"), 0);
}

#[test]
fn a_refusal_is_waited_as_long_as_it_asks_between_a_second_and_a_minute() {
    assert_eq!(retry_wait(None), RETRY_AFTER_DEFAULT);
    assert_eq!(retry_wait(Some("5")), Duration::from_secs(5));
    assert_eq!(retry_wait(Some(" 0 ")), RETRY_AFTER_MIN, "a zero is not a fast loop");
    assert_eq!(retry_wait(Some("100000")), RETRY_AFTER_MAX);
    for not_seconds in ["", "soon", "-1", "1.5", "Wed, 21 Oct 2026 07:28:00 GMT"] {
        assert_eq!(retry_wait(Some(not_seconds)), RETRY_AFTER_DEFAULT, "{not_seconds}");
    }
}

/// A `429` and a `503` say nothing was made: the start is tried again, and the engine has one job.
/// Any other refusal is the engine's no, or a start that is looked into, and is not tried again.
#[tokio::test]
async fn only_a_429_and_a_503_are_tried_again() {
    for status in [429, 503] {
        let mock = MockHyperflow::start().await;
        mock.set(HyperflowBehavior { refuse: 2, refuse_status: status, retry_after: Some("0".to_string()), ..Default::default() });
        let began = std::time::Instant::now();
        let id = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap();
        assert!(began.elapsed() >= RETRY_AFTER_MIN * 2, "a `Retry-After: 0` is waited a second, not looped on: {:?}", began.elapsed());
        assert_eq!((mock.requests("create"), mock.jobs()), (3, 1), "{status}");
        assert!(!id.is_empty());
    }
    // Any other answer says no job was made: not sent again, and not looked into, so that a job of
    // another caller that began in the same moment is not taken for ours and stopped.
    for status in [302, 400, 401, 404, 422, 500, 502] {
        let mock = MockHyperflow::start().await;
        mock.set(HyperflowBehavior { refuse: 1, refuse_status: status, bystanders: 1, ..Default::default() });
        let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
        assert!(said.contains(&format!("HTTP {status}")) && !said.contains("job"), "{said}");
        assert_eq!((mock.requests("create"), mock.jobs(), mock.cancel_requests(), mock.running_jobs()), (1, 1, 0, 1), "{status}: not sent again, and the other caller's job is left");
    }
    // Past its deadline a refused start is not waited for.
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { refuse: 1_000, retry_after: Some("60".to_string()), ..Default::default() });
    let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), tokio::time::Instant::now()).await.unwrap_err();
    assert!(said.contains("HTTP 429"), "{said}");
    assert_eq!(mock.requests("create"), 1);
}

/// The engine's own queue of 8 is a `429` too.
#[tokio::test]
async fn a_full_queue_of_the_engine_is_waited_for() {
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { polls_to_finish: 100_000, ..Default::default() });
    let hyperflow = engine(&mock, None);
    let cancel = CancellationToken::new();
    for _ in 0..8 {
        hyperflow.submit(&clip(), &cancel, deadline()).await.unwrap();
    }
    let before = mock.requests("create");
    let ninth = CancellationToken::new();
    let request = clip();
    let (result, ()) = tokio::join!(hyperflow.submit(&request, &ninth, deadline()), async {
        while mock.requests("create") == before {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        ninth.cancel();
    });
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert_eq!(mock.jobs(), 8);
}

/// An answer that is lost (cut, not an id, a `500` after the job was made) is never answered by
/// a second start; the one new job on the engine is stopped.
#[tokio::test]
async fn a_start_whose_answer_is_lost_is_not_sent_twice_and_its_job_is_stopped() {
    for behavior in [HyperflowBehavior { lose_answers: 1, ..Default::default() }, HyperflowBehavior { garbled_answers: 1, ..Default::default() }] {
        let mock = MockHyperflow::start().await;
        mock.set(behavior.clone());
        let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
        assert!(said.contains("stopped the job"), "{said}");
        assert_eq!((mock.requests("create"), mock.jobs(), mock.cancelled_jobs(), mock.running_jobs()), (1, 1, 1, 0), "{behavior:?}");
    }
}

/// When it cannot tell which job is the start's, nothing is stopped and the error says a job may be left.
#[tokio::test]
async fn a_lost_start_that_cannot_be_told_stops_nothing() {
    // Two new jobs: another caller's began in the same moment.
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { lose_answers: 1, bystanders: 1, ..Default::default() });
    let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
    assert!(said.contains("may be left running") && said.contains("more than one"), "{said}");
    assert_eq!((mock.requests("create"), mock.jobs(), mock.cancel_requests()), (1, 2, 0));
    // The engine's jobs cannot be read.
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { lose_answers: 1, list_fails: true, ..Default::default() });
    let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
    assert!(said.contains("may be left running") && said.contains("not read before"), "{said}");
    assert_eq!((mock.requests("create"), mock.jobs(), mock.cancel_requests()), (1, 1, 0));
    // Nobody answers at all: nothing was sent twice either.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let said = Hyperflow::new(mock.client(), &url, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
    assert!(said.contains("did not answer"), "{said}");
    assert!(!said.contains("127.0.0.1"), "the address is not in the message: {said}");
}

/// A `500` is an answer, and says the job was not made: it is not looked into (see the refusals above).
#[tokio::test]
async fn a_500_after_the_job_was_made_is_the_engines_no_and_stops_nothing() {
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { broken_after_making: 1, ..Default::default() });
    let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
    assert!(said.contains("HTTP 500") && !said.contains("stopped"), "{said}");
    assert_eq!((mock.requests("create"), mock.cancel_requests()), (1, 0));
}

/// What the engine's list says a job was asked tells a start's job from another caller's: with it, the
/// one that agrees is stopped and the other left; where the list says nothing, two new jobs are not told apart.
#[tokio::test]
async fn the_list_that_says_what_jobs_were_asked_tells_ours_from_another_callers() {
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { lose_answers: 1, bystanders: 1, list_shows_prompts: true, ..Default::default() });
    let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
    assert!(said.contains("stopped the job"), "{said}");
    assert_eq!((mock.jobs(), mock.cancelled_jobs(), mock.running_jobs()), (2, 1, 1), "ours is stopped, the other caller's runs on");
    // A caller that asked the very same thing in the same moment cannot be told from ours.
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { lose_answers: 1, bystanders: 1, list_shows_prompts: true, ..Default::default() });
    let same = VideoRequest { prompt: "another caller's clip".to_string(), seed: 1, ..clip() };
    let said = engine(&mock, None).submit(&same, &CancellationToken::new(), deadline()).await.unwrap_err();
    assert!(said.contains("more than one"), "{said}");
    assert_eq!((mock.cancel_requests(), mock.running_jobs()), (0, 2));
}

/// A job that is stopped is waited for until its process has ended, in a start that is cancelled and
/// in one that is lost: the device is not given back before.
#[tokio::test]
async fn a_job_stopped_by_a_start_is_waited_for_until_it_has_stopped() {
    // Lost: found, stopped, waited for.
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { lose_answers: 1, stop_takes: 2, ..Default::default() });
    let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
    assert!(said.contains("stopped the job"), "{said}");
    assert_eq!(mock.running_jobs(), 0, "the engine's process had ended when the start returned");
    // Cancelled while the answer is held: stopped by its id, waited for.
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { stop_takes: 2, ..Default::default() });
    mock.hold_answers();
    let hyperflow = engine(&mock, None);
    let cancel = CancellationToken::new();
    let request = clip();
    let (result, ()) = tokio::join!(hyperflow.submit(&request, &cancel, deadline()), async {
        while mock.held() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        cancel.cancel();
        tokio::time::sleep(Duration::from_millis(100)).await;
        mock.release();
    });
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert_eq!(mock.running_jobs(), 0, "the engine's process had ended when the start returned");
    // A job the engine does not know (a 404) has nothing running: it is not waited for.
    let began = std::time::Instant::now();
    tokio::time::timeout(Duration::from_secs(10), hyperflow.stop("deadbeef")).await.expect("a forgotten job is not waited for a minute");
    assert!(began.elapsed() < Duration::from_secs(5));
}

/// A cancel in a download ends it at once (the engine runs nothing for the job), and what was written goes.
#[tokio::test]
async fn a_cancel_in_the_download_lets_go_at_once() {
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { output: Output::Stalls, ..Default::default() });
    let dir = Dir::new();
    let job = done_job("abcdef", Some("/out/abcdef.webm".to_string()));
    let hyperflow = engine(&mock, None);
    let cancel = CancellationToken::new();
    let file = dir.file();
    let (result, ()) = tokio::join!(hyperflow.fetch_output(&job, &file, OUTPUT_MAX_BYTES, &cancel), async {
        while mock.requests("out") == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel.cancel();
    });
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert!(!dir.file().exists());
}

/// A cancel in the moment the engine has made the job, with its answer still on the way: the
/// request is not dropped, so the job's id is not lost, and the job is stopped by it.
#[tokio::test]
async fn a_cancel_while_the_answer_is_held_stops_the_job_it_made() {
    let mock = MockHyperflow::start().await;
    mock.hold_answers();
    let hyperflow = engine(&mock, None);
    let cancel = CancellationToken::new();
    let request = clip();
    let (result, ()) = tokio::join!(hyperflow.submit(&request, &cancel, deadline()), async {
        while mock.held() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(mock.jobs(), 1, "the engine has the job and the backend has not heard its id");
        cancel.cancel();
        tokio::time::sleep(Duration::from_millis(100)).await;
        mock.release();
    });
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert_eq!((mock.requests("create"), mock.cancelled_jobs(), mock.running_jobs()), (1, 1, 0));
}

/// A cancel before the first request sends nothing, and one in a refusal's wait ends it at once.
#[tokio::test]
async fn a_cancel_before_sending_or_in_a_wait_sends_no_more() {
    let mock = MockHyperflow::start().await;
    let hyperflow = engine(&mock, None);
    let early = CancellationToken::new();
    early.cancel();
    assert_eq!(hyperflow.submit(&clip(), &early, deadline()).await.unwrap_err(), "cancelled");
    assert_eq!(mock.requests("create"), 0);

    mock.set(HyperflowBehavior { refuse: 1_000, retry_after: Some("60".to_string()), ..Default::default() });
    let cancel = CancellationToken::new();
    let request = clip();
    let (result, ()) = tokio::join!(hyperflow.submit(&request, &cancel, deadline()), async {
        while mock.requests("create") == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        cancel.cancel();
    });
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert_eq!((mock.requests("create"), mock.jobs()), (1, 0));
}

/// A cancel of a running job stops it on the engine and waits until it is stopped, so the
/// device is the engine's no longer when the call returns.
#[tokio::test]
async fn a_running_job_is_stopped_by_a_cancel_and_waited_for() {
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { polls_to_finish: 100_000, ..Default::default() });
    let hyperflow = engine(&mock, None);
    let id = hyperflow.submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap();
    let cancel = CancellationToken::new();
    let (result, ()) = tokio::join!(hyperflow.await_job(&id, &cancel, QUICK, |_| ()), async {
        while mock.requests("job") == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        cancel.cancel();
    });
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert_eq!((mock.running_jobs(), mock.cancelled_jobs()), (0, 1), "the job is stopped when the call has returned");
}

/// A job that is too slow is stopped, not left on the engine.
#[tokio::test]
async fn a_job_that_never_finishes_is_given_up_on_and_stopped() {
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { polls_to_finish: 100_000, ..Default::default() });
    let hyperflow = engine(&mock, None);
    let id = hyperflow.submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap();
    let said = hyperflow.await_job(&id, &CancellationToken::new(), Duration::from_millis(1), |_| ()).await.unwrap_err().to_string();
    assert!(said.contains("did not finish"), "{said}");
    assert_eq!(mock.running_jobs(), 0);
}

#[tokio::test]
async fn a_failed_job_says_why_and_the_engines_words_are_cut() {
    let mock = MockHyperflow::start().await;
    mock.set(fast(HyperflowBehavior { fail_with: Some("CUDA out of memory\u{7}".repeat(300)), ..Default::default() }));
    let hyperflow = engine(&mock, None);
    let id = hyperflow.submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap();
    let said = hyperflow.await_job(&id, &CancellationToken::new(), QUICK, |_| ()).await.unwrap_err().to_string();
    assert!(said.starts_with("the engine failed the job: CUDA out of memory"), "{said}");
    assert!(said.chars().count() < 1_100 && !said.contains('\u{7}'), "{}", said.len());
}

/// An engine that answers in shapes it does not document is not believed.
#[tokio::test]
async fn what_the_engine_says_of_a_job_is_checked() {
    async fn canned(body: Value) -> Hyperflow {
        let app = axum::Router::new().fallback(move || {
            let body = body.clone();
            async move { axum::Json(body) }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Hyperflow::new(reqwest::Client::new(), &url, None)
    }
    let said = |job: Value| async move { canned(job).await.job("abc123", QUICK).await };
    assert_eq!(said(json!({"id": "abc123", "state": "running", "progress": 0.55})).await.unwrap().progress, Some(0.55));
    assert_eq!(said(json!({"id": "abc123", "state": "running", "progress": 55})).await.unwrap().progress, None, "an integer is not a fraction");
    assert_eq!(said(json!({"id": "abc123", "state": "running", "progress": 1})).await.unwrap().progress, None, "a 1 is as likely 1 % as all of it");
    assert_eq!(said(json!({"id": "abc123", "state": "running", "progress": 1.0})).await.unwrap().progress, Some(1.0));
    assert_eq!(said(json!({"id": "abc123", "status": "queued", "progress": 0.25})).await.unwrap().progress, Some(0.25));
    assert_eq!(said(json!({"id": "abc123", "state": "queued", "progress": 1000})).await.unwrap().progress, None);
    assert_eq!(said(json!({"id": "abc123", "state": "queued", "progress": "half"})).await.unwrap().progress, None);
    assert!(said(json!({"id": "other", "state": "done"})).await.unwrap_err().contains("another job"));
    assert!(said(json!({"id": "abc123", "state": "exploded"})).await.unwrap_err().contains("outside"));
    assert!(said(json!({"id": "abc123"})).await.is_err());
    assert!(said(json!({"state": "done"})).await.is_err());
    let odd = canned(json!({"id": "../etc/passwd", "state": "done"})).await;
    assert!(odd.job("../etc/passwd", QUICK).await.is_err(), "an id with a path in it is not asked about");
    let wrong = canned(json!({"id": "a/b", "state": "done"})).await;
    assert!(wrong.job("abc123", QUICK).await.is_err());

    // A start whose answer names an id outside the documented form is no start.
    let app = axum::Router::new()
        .route("/api/jobs", axum::routing::post(|| async { (StatusCode::ACCEPTED, axum::Json(json!({"id": "../x"}))) }).get(|| async { axum::Json(json!({"jobs": []})) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let started = Hyperflow::new(reqwest::Client::new(), &url, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
    assert!(started.contains("outside"), "{started}");
}

/// The one path a video is taken by.
#[test]
fn the_output_path_is_the_jobs_own_file_and_nothing_else() {
    assert_eq!(output_path("1a2b3c4d5e6f", "/out/1a2b3c4d5e6f.webm").unwrap(), "/out/1a2b3c4d5e6f.webm");
    for url in [
        "http://127.0.0.1:7861/out/1a2b3c4d5e6f.webm",
        "https://example.com/out/1a2b3c4d5e6f.webm",
        "//example.com/out/1a2b3c4d5e6f.webm",
        "/out/../etc/passwd",
        "/out/../out/1a2b3c4d5e6f.webm",
        "/out/%2e%2e/1a2b3c4d5e6f.webm",
        "/out/1a2b3c4d5e6f.webm?x=1",
        "/out/1a2b3c4d5e6f.webm#x",
        "/out/1a2b3c4d5e6f.webm/",
        "/out/1a2b3c4d5e6f.WEBM",
        "/out/1a2b3c4d5e6f.mp4",
        "/out/someone-elses.webm",
        "/out/1a2b3c4d5e6f",
        "out/1a2b3c4d5e6f.webm",
        "/api/jobs",
        "\\out\\1a2b3c4d5e6f.webm",
        " /out/1a2b3c4d5e6f.webm",
        "/out/1a2b3c4d5e6f.webm\n",
        "",
    ] {
        assert!(output_path("1a2b3c4d5e6f", url).is_err(), "{url:?} was taken");
    }
    // The job's id is the router's own, and checked too.
    assert!(output_path("../x", "/out/../x.webm").is_err());
    assert!(output_path("", "/out/.webm").is_err());
}

fn done_job(id: &str, url: Option<String>) -> HyperflowJob {
    HyperflowJob { id: id.to_string(), state: JobState::Done, progress: Some(1.0), error: None, code: None, url }
}

/// An output the engine puts elsewhere (another host, a redirect) is not followed: a server
/// that is not the row is never asked, with the key or without.
#[tokio::test]
async fn an_output_that_points_elsewhere_is_never_fetched() {
    let evil = MockHyperflow::start_keyed("not-the-rows-key").await;
    let dir = Dir::new();
    for said in [format!("{}/out/abcdef.webm", evil.url), format!("//{}/out/abcdef.webm", evil.url.trim_start_matches("http://")), "/out/../api/status".to_string(), "/out/another.webm".to_string()] {
        let mock = MockHyperflow::start_keyed(KEY).await;
        mock.set(fast(HyperflowBehavior { url: UrlShape::Said(said.clone()), ..Default::default() }));
        let hyperflow = engine(&mock, Some(KEY));
        let cancel = CancellationToken::new();
        let id = hyperflow.submit(&clip(), &cancel, deadline()).await.unwrap();
        let done = hyperflow.await_job(&id, &cancel, QUICK, |_| ()).await.unwrap();
        let refused = hyperflow.fetch_output(&done, &dir.file(), OUTPUT_MAX_BYTES, &CancellationToken::new()).await.unwrap_err();
        assert!(refused.contains("not its own file"), "{said}: {refused}");
        assert_eq!(mock.requests("out"), 0, "{said}");
        assert!(!dir.file().exists());
    }
    // A job that says it is done and names nothing.
    let mock = MockHyperflow::start().await;
    mock.set(fast(HyperflowBehavior { url: UrlShape::Missing, ..Default::default() }));
    let hyperflow = engine(&mock, None);
    let id = hyperflow.submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap();
    let done = hyperflow.await_job(&id, &CancellationToken::new(), QUICK, |_| ()).await.unwrap();
    assert!(hyperflow.fetch_output(&done, &dir.file(), OUTPUT_MAX_BYTES, &CancellationToken::new()).await.is_err());

    // The right path that answers with a redirect to the other server: not followed.
    let mock = MockHyperflow::start_keyed(KEY).await;
    mock.set(HyperflowBehavior { output: Output::Redirect(format!("{}/out/abcdef.webm", evil.url)), ..Default::default() });
    let hyperflow = engine(&mock, Some(KEY));
    let job = done_job("abcdef", Some("/out/abcdef.webm".to_string()));
    let refused = hyperflow.fetch_output(&job, &dir.file(), OUTPUT_MAX_BYTES, &CancellationToken::new()).await.unwrap_err();
    assert!(refused.contains("302"), "{refused}");
    assert_eq!((mock.requests("out"), evil.requests("out"), evil.requests("other"), evil.keys_seen().len()), (1, 0, 0, 0));
    // And a job that is not done has no output to take.
    let running = HyperflowJob { state: JobState::Running, ..done_job("abcdef", Some("/out/abcdef.webm".to_string())) };
    assert!(hyperflow.fetch_output(&running, &dir.file(), OUTPUT_MAX_BYTES, &CancellationToken::new()).await.is_err());
}

/// What comes back from the right path is checked: its length, its end, its first bytes.
#[tokio::test]
async fn a_video_that_is_too_large_cut_or_not_a_webm_is_not_kept() {
    let dir = Dir::new();
    let job = done_job("abcdef", Some("/out/abcdef.webm".to_string()));
    let size = webm_bytes().len() as u64;
    for (output, max, why) in [
        (Output::NotWebm, OUTPUT_MAX_BYTES, "not a WebM"),
        (Output::Webm, size - 1, "larger than its limit"),
        (Output::ClaimsHuge, OUTPUT_MAX_BYTES, "larger than its limit"),
        (Output::NoLength, OUTPUT_MAX_BYTES, "does not say how long"),
        (Output::Cut, OUTPUT_MAX_BYTES, "did not answer"),
    ] {
        let mock = MockHyperflow::start().await;
        mock.set(HyperflowBehavior { output: output.clone(), ..Default::default() });
        let refused = engine(&mock, None).fetch_output(&job, &dir.file(), max, &CancellationToken::new()).await.unwrap_err();
        assert!(refused.contains(why), "{output:?}: {refused}");
        assert!(!dir.file().exists(), "{output:?}: what was written is removed");
    }
    // A body that ends before the length it gave (the connection closes).
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut head = vec![0u8; 1024];
        let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut head).await;
        let mut answer = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", webm_bytes().len() * 2).into_bytes();
        answer.extend(webm_bytes());
        let _ = stream.write_all(&answer).await;
    });
    let short = Hyperflow::new(reqwest::Client::new(), &url, None).fetch_output(&job, &dir.file(), OUTPUT_MAX_BYTES, &CancellationToken::new()).await.unwrap_err();
    assert!(short.contains("did not answer") || short.contains("ended short"), "{short}");
    assert!(!dir.file().exists());
}

#[test]
fn a_webm_is_known_by_its_ebml_header() {
    let webm = webm_bytes();
    assert!(is_webm_head(&webm[..64]));
    assert!(is_webm_head(&webm));
    assert!(!is_webm_head(&[]));
    assert!(!is_webm_head(&webm[..10]), "a header cut short");
    assert!(!is_webm_head(b"<html><body>not a video</body></html>"));
    assert!(!is_webm_head(b"\x89PNG\r\n\x1a\n and more bytes after it, enough to fill"));
    let mut bad_magic = webm[..64].to_vec();
    bad_magic[0] ^= 0xFF;
    assert!(!is_webm_head(&bad_magic));
    // The DocType is webm or matroska and nothing else.
    let at = webm.windows(4).position(|window| window == b"webm").unwrap();
    let mut other = webm[..64].to_vec();
    other[at..at + 4].copy_from_slice(b"mkv?");
    assert!(!is_webm_head(&other));
    let mut matroska = webm[..at].to_vec();
    // `matroska` is 8 bytes: the header grows by 4 (its size byte too).
    matroska[4] += 4;
    matroska[at - 1] = 0x88;
    matroska.extend_from_slice(b"matroska");
    matroska.extend_from_slice(&webm[at + 4..64]);
    assert!(is_webm_head(&matroska));
    // A header that says it is larger than what was read, or has no DocType.
    let mut long = webm[..64].to_vec();
    long[4] = 0xBF;
    assert!(!is_webm_head(&long));
    assert!(!is_webm_head(&[0x1A, 0x45, 0xDF, 0xA3, 0x80]));
}

/// The status is what a job's running says; the offload asks the GPU only and a running job is not a failure.
#[tokio::test]
async fn the_state_follows_a_job_and_the_offload_asks_the_gpu_only() {
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { polls_to_finish: 100_000, ..Default::default() });
    let hyperflow = engine(&mock, None);
    hyperflow.unload(QUICK).await.unwrap();
    assert_eq!(mock.last_body("offload").unwrap(), json!({"target": "gpu", "force": false}));
    let id = hyperflow.submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap();
    assert_eq!(hyperflow.state(QUICK).await.unwrap().busy, Some(true), "a job that waits in the queue is work too");
    let _ = hyperflow.job(&id, QUICK).await.unwrap();
    let state = hyperflow.state(QUICK).await.unwrap();
    assert_eq!((state.busy, state.loaded), (Some(true), Some(true)));
    hyperflow.unload(QUICK).await.expect("a running job is the engine's 409, which is no failure");
    assert_eq!(mock.last_body("offload").unwrap()["force"], false);
    // A status that is not an object is not a state.
    let app = axum::Router::new().fallback(|| async { axum::Json(json!([1, 2])) });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    assert!(Hyperflow::new(reqwest::Client::new(), &url, None).state(QUICK).await.is_err());
    // A status that names neither says nothing of whether it works.
    let app = axum::Router::new().fallback(|| async { axum::Json(json!({"gpu": {}})) });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    assert_eq!(Hyperflow::new(reqwest::Client::new(), &url, None).state(QUICK).await.unwrap().busy, None);
}

/// The frames are cut by the row's longest clip: every one by default, none above the limit.
#[test]
fn the_frames_are_cut_by_the_longest_clip() {
    assert_eq!(frames_within(crate::config::DEFAULT_MAX_VIDEO_SECONDS), FRAMES);
    assert_eq!(frames_within(5), [56, 73, 90, 107], "124 frames last 5.2 seconds");
    assert_eq!(frames_within(3), [56], "73 frames last 3.04 seconds");
    assert_eq!(frames_within(4), [56, 73, 90]);
    assert!(frames_within(2).is_empty());
    assert!(FRAMES.iter().all(|frames| (frames - 5) % 17 == 0), "17 n + 5");
    assert!(STEPS.contains(&STEPS_DEFAULT) && FRAMES.contains(&FRAMES_DEFAULT) && RESOLUTIONS.contains(&RESOLUTION_DEFAULT));
}

/// A job's `code` says the kind of failure: `out_of_memory` is its own end (as `mesh`'s 507), the others are failures with
/// the code in the line; `error` as the protocol's object is read too.
#[tokio::test]
async fn a_job_that_ran_out_of_memory_is_told_by_its_code() {
    let mock = MockHyperflow::start().await;
    let hyperflow = engine(&mock, None);
    for (code, memory) in [("out_of_memory", true), ("timeout", false), ("invalid_input", false), ("failed", false)] {
        mock.set(fast(HyperflowBehavior { fail_with: Some("sd-cli ended".to_string()), fail_code: Some(code.to_string()), ..Default::default() }));
        let id = hyperflow.submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap();
        let end = hyperflow.await_job(&id, &CancellationToken::new(), QUICK, |_| ()).await.unwrap_err();
        assert_eq!(end.is_out_of_memory(), memory, "{code}: {end}");
        assert_eq!(end.to_string(), format!("the engine failed the job ({code}): sd-cli ended"));
    }
    // An older engine says no code: a failure, whatever its words.
    mock.set(fast(HyperflowBehavior { fail_with: Some("CUDA out of memory".to_string()), ..Default::default() }));
    let id = hyperflow.submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap();
    let end = hyperflow.await_job(&id, &CancellationToken::new(), QUICK, |_| ()).await.unwrap_err();
    assert!(!end.is_out_of_memory() && end.to_string() == "the engine failed the job: CUDA out of memory", "{end}");
    // The wire: `code` beside a line, a word that is not a token is not a code, and `error` as an object is read.
    let wire = |text: &str| serde_json::from_value::<JobWire>(serde_json::from_str(text).unwrap()).unwrap().checked().unwrap();
    let job = wire(r#"{"id":"a1","state":"error","error":"no memory","code":"out_of_memory"}"#);
    assert!(job.is_out_of_memory() && job.error.as_deref() == Some("no memory"));
    assert_eq!(wire(r#"{"id":"a1","state":"error","error":"x","code":"out of memory; rm -rf"}"#).code, None);
    let nested = wire(r#"{"id":"a1","state":"error","error":{"code":"out_of_memory","message":"no memory"}}"#);
    assert!(nested.is_out_of_memory() && nested.error.as_deref() == Some("no memory"));
}

/// A refusal is written with the engine's code, which is the line a refusal is read back from; a full queue still waits.
#[tokio::test]
async fn a_refusals_code_and_message_are_in_the_line() {
    let mock = MockHyperflow::start().await;
    mock.set(HyperflowBehavior { refuse: 1, refuse_status: 400, ..Default::default() });
    let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), deadline()).await.unwrap_err();
    assert_eq!(said, "HTTP 400 queue_full: the queue is full");
    let refusal = crate::ai_service_client::heavy::Refusal::of(&said).unwrap();
    assert_eq!((refusal.status, refusal.code.as_str()), (400, "queue_full"));
    // Past its deadline a full queue is the engine's `429 queue_full`, and is not a refusal of what was asked.
    mock.set(HyperflowBehavior { refuse: 1, retry_after: Some("60".to_string()), ..Default::default() });
    let said = engine(&mock, None).submit(&clip(), &CancellationToken::new(), tokio::time::Instant::now()).await.unwrap_err();
    assert!(said.starts_with("HTTP 429 queue_full") && crate::ai_service_client::heavy::Refusal::of(&said).is_none(), "{said}");
}

/// A taken clip's job is let go (`DELETE`); an engine with no such route, a job that is not over and a failure are
/// all `false` and fail nothing.
#[tokio::test]
async fn a_taken_job_is_deleted_and_no_answer_fails_anything() {
    let mock = MockHyperflow::start().await;
    mock.set(fast(HyperflowBehavior::default()));
    let hyperflow = engine(&mock, None);
    let cancel = CancellationToken::new();
    let id = hyperflow.submit(&clip(), &cancel, deadline()).await.unwrap();
    // Not over yet: `409`.
    assert!(!hyperflow.delete_job(&id, QUICK).await);
    let done = hyperflow.await_job(&id, &cancel, QUICK, |_| ()).await.unwrap();
    let dir = Dir::new();
    hyperflow.fetch_output(&done, &dir.file(), OUTPUT_MAX_BYTES, &cancel).await.unwrap();
    assert!(hyperflow.delete_job(&done.id, QUICK).await);
    assert_eq!((mock.deleted_jobs(), mock.jobs()), (1, 0));
    assert!(!hyperflow.delete_job(&done.id, QUICK).await, "a job the engine has forgotten");
    assert!(!hyperflow.delete_job("../x", QUICK).await, "not a job id: nothing is sent");
    for behavior in [HyperflowBehavior { no_delete: true, ..Default::default() }, HyperflowBehavior { delete_fails: true, ..Default::default() }] {
        mock.set(fast(behavior));
        let id = hyperflow.submit(&clip(), &cancel, deadline()).await.unwrap();
        let done = hyperflow.await_job(&id, &cancel, QUICK, |_| ()).await.unwrap();
        assert!(!hyperflow.delete_job(&done.id, QUICK).await);
    }
}
