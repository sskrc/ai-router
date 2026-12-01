//! The benchmark over HTTP, against servers made in the tests: an LLM that streams at a speed the
//! test sets, and the mocks of the engines. What is checked is what was decided (benchmarks-2026-11-16.md):
//! what is read of a stream, the grades, a failed row that stays and a run that goes on, the rows a run
//! takes by default, one run at a time and the cancel, what is kept and what is dropped, and that the
//! benchmark waits its turn at the arbiter.

use super::*;
use crate::api::{self, AppState};
use crate::completion::Serving;
use crate::liveness::{Liveness, Reach};
use crate::testing::{Answer, Env, Worker};
use ai_router_core::ai_service_client::mock::{timed_music, Behavior, MockEngine};
use ai_router_core::ai_service_client::mock_hyperflow::MockHyperflow;
use ai_router_core::ai_service_client::mock_triposr::MockTriposr;
use ai_router_core::ai_service_client::mock_tts_wrapper::MockTtsWrapper;
use ai_router_core::ai_service_client::mock_turbo::MockTurbo;
use ai_router_core::arbiter::models::ModelKey;
use axum::body::{Body, Bytes};
use axum::extract::State as AxumState;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use futures::StreamExt;
use serde_json::{json, Value};
use std::convert::Infallible;

const ADMIN: &str = r#"{"admin": true, "services": ["llm"], "models": ["*"]}"#;

// ------------------------------------------------------------ an LLM server

/// An OpenAI-compatible server that streams `pieces` pieces, the first after `first_delay` and the others
/// `gap` apart, and says it made `pieces` tokens. A request for one token (the warm-up) gets one piece.
#[derive(Clone)]
struct Llm {
    requests: Arc<Mutex<Vec<Value>>>,
    first_delay: Duration,
    gap: Duration,
    pieces: usize,
    /// Whether the last event says how many tokens were made.
    usage: bool,
    fail: bool,
}

impl Llm {
    fn new(first_delay_ms: u64, gap_ms: u64, pieces: usize) -> Self {
        Self { requests: Arc::default(), first_delay: Duration::from_millis(first_delay_ms), gap: Duration::from_millis(gap_ms), pieces, usage: true, fail: false }
    }

    fn failing() -> Self {
        Self { fail: true, ..Self::new(0, 0, 1) }
    }

    fn count(&self) -> usize {
        self.requests.lock().len()
    }

    async fn start(self) -> String {
        async fn chat(AxumState(llm): AxumState<Llm>, Json(body): Json<Value>) -> Response {
            llm.requests.lock().push(body.clone());
            if llm.fail {
                return (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response();
            }
            let pieces = match body["max_tokens"].as_u64() {
                Some(max) if max <= 1 => 1,
                Some(max) => llm.pieces.min(max as usize),
                None => llm.pieces,
            };
            let (first_delay, gap, usage) = (llm.first_delay, llm.gap, llm.usage);
            let events = futures::stream::iter(0..=pieces).then(move |index| async move {
                if index == 0 {
                    tokio::time::sleep(first_delay).await;
                } else if index > 1 {
                    tokio::time::sleep(gap).await;
                }
                let event = if index < pieces {
                    json!({"choices": [{"delta": {"content": format!("w{index} ")}}]})
                } else {
                    let mut last = json!({"choices": [{"delta": {}, "finish_reason": "length"}]});
                    if usage {
                        last["usage"] = json!({"prompt_tokens": 9, "completion_tokens": pieces});
                    }
                    last
                };
                Ok::<_, Infallible>(Bytes::from(format!("data: {event}\n\n")))
            });
            let end = futures::stream::once(async { Ok::<_, Infallible>(Bytes::from("data: [DONE]\n\n")) });
            Response::builder().header("content-type", "text/event-stream").body(Body::from_stream(events.chain(end))).unwrap()
        }
        let app = Router::new().route("/v1/chat/completions", post(chat)).with_state(self);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}/v1")
    }
}

fn llm_row(id: &str, url: &str, model: &str) -> Value {
    json!({"service": "openai", "url": url, "model": model, "id": id, "group": "gpu1"})
}

// ---------------------------------------------------------------- helpers

async fn admin(env: &Env) -> String {
    env.token("admin", ADMIN)
}

async fn post_run(env: &Env, token: &str, body: Value) -> Answer {
    env.post_json(token, "/admin/benchmarks", &[], body).await
}

async fn report(env: &Env, token: &str) -> Value {
    let answer = env.get(token, "/admin/benchmarks").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    answer.json()
}

/// Wait for the run to end: `running` false.
async fn settled(env: &Env, token: &str) -> Value {
    for _ in 0..1000 {
        let report = report(env, token).await;
        if report["running"] == false {
            return report;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not end");
}

async fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what}");
}

/// A run over `ids` (or the defaults), waited for; the report.
async fn run(env: &Env, token: &str, ids: Option<&[&str]>) -> Value {
    let body = match ids {
        Some(ids) => json!({"row_ids": ids}),
        None => json!({}),
    };
    let started = post_run(env, token, body).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
    assert!(started.json()["run_id"].as_str().unwrap().starts_with("bench_"));
    settled(env, token).await
}

fn result<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["results"].as_array().unwrap().iter().find(|result| result["row_id"] == id).unwrap_or_else(|| panic!("no result for {id} in {report}"))
}

fn metric(result: &Value, key: &str) -> f64 {
    result["metrics"].as_array().unwrap().iter().find(|metric| metric["key"] == key).unwrap_or_else(|| panic!("no metric {key} in {result}"))["value"].as_f64().unwrap()
}

// -------------------------------------------------------------------- LLM

/// What is read of a stream: the time to the first piece, and the tokens after the first over the time from the
/// first to the end (the server's own count of tokens, when it says it). The grade follows the speed. The call
/// that is timed asks for 128 tokens and a short question, after a call of one token that is dropped.
#[tokio::test]
async fn an_llm_is_measured_for_its_first_token_and_its_speed() {
    let (fast, slow) = (Llm::new(120, 0, 20), Llm::new(0, 60, 10));
    let env = Env::new(json!([llm_row("fast", &fast.clone().start().await, "m-fast"), llm_row("slow", &slow.clone().start().await, "m-slow")]));
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;

    let fast_result = result(&report, "fast");
    assert_eq!((fast_result["status"].as_str(), fast_result["kind"].as_str(), fast_result["model"].as_str()), (Some("ok"), Some("llm"), Some("m-fast")), "{fast_result}");
    assert!(metric(fast_result, "first_token_ms") >= 120.0, "the first piece came after the server's delay: {fast_result}");
    assert_eq!(metric(fast_result, "output_tokens"), 20.0, "what the server counted");
    assert!(metric(fast_result, "tokens_per_second") > 100.0, "{fast_result}");
    assert_eq!(fast_result["grade"], "A");
    assert_eq!(fast_result["metrics"][0]["key"], "tokens_per_second", "the graded number is the first");
    assert_eq!(fast_result["metrics"][0]["unit"], "tokens/s");
    assert!(fast_result["measured_at"].as_i64().unwrap() > 1_700_000_000 && fast_result["took_ms"].as_u64().unwrap() >= 120);
    assert!(fast_result.get("error").is_none());

    let slow_result = result(&report, "slow");
    // Ten tokens, nine of them 60 ms apart: about 17 tokens a second.
    let rate = metric(slow_result, "tokens_per_second");
    assert!((8.0..30.0).contains(&rate), "{slow_result}");
    assert_eq!(slow_result["grade"], "D");

    let sent = fast.requests.lock().clone();
    assert_eq!(sent.len(), 2, "one token first, then the question");
    assert_eq!((sent[0]["max_tokens"].as_u64(), sent[1]["max_tokens"].as_u64()), (Some(1), Some(128)));
    assert!(sent.iter().all(|body| body["stream"] == true && body["messages"][0]["content"] == measure::LLM_PROMPT && body["model"] == "m-fast"));
    assert_eq!(report["results"].as_array().unwrap().iter().map(|result| result["row_id"].as_str().unwrap()).collect::<Vec<_>>(), ["fast", "slow"], "in the table's order");
}

/// A server that does not count its tokens is read by the pieces it sent, and the summary says so.
#[tokio::test]
async fn a_server_that_does_not_count_tokens_is_read_by_its_pieces() {
    let env = Env::new(json!([llm_row("plain", &Llm { usage: false, ..Llm::new(0, 20, 5) }.start().await, "m")]));
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;
    let plain = result(&report, "plain");
    assert_eq!(plain["status"], "ok", "{plain}");
    assert_eq!(metric(plain, "output_tokens"), 5.0, "five pieces");
    assert!((20.0..100.0).contains(&metric(plain, "tokens_per_second")), "four tokens after the first, 20 ms apart: about 50 a second: {plain}");
    assert!(plain["summary"].as_str().unwrap().contains("見積り"), "{plain}");
}

/// A reply too short or too quick to read a speed from is told so, with the first token's time and no grade.
#[tokio::test]
async fn a_reply_with_no_speed_to_read_is_told_so() {
    let env = Env::new(json!([llm_row("one", &Llm::new(30, 0, 1).start().await, "m")]));
    let token = admin(&env).await;
    let one = result(&run(&env, &token, None).await, "one").clone();
    assert_eq!(one["status"], "ok", "{one}");
    assert!(metric(&one, "first_token_ms") >= 30.0);
    assert!(one.get("grade").is_none() && one["metrics"].as_array().unwrap().iter().all(|metric| metric["key"] != "tokens_per_second"), "{one}");
}

/// A row that fails stays as a failed result with its code, the rows after it are measured, and a row the
/// liveness round found down is not asked at all.
#[tokio::test]
async fn a_failed_row_is_kept_and_the_run_goes_on() {
    let (broken, fine, down) = (Llm::failing(), Llm::new(0, 0, 5), Llm::new(0, 0, 5));
    let env = Env::new(json!([
        llm_row("broken", &broken.clone().start().await, "m1"),
        llm_row("down", &down.clone().start().await, "m3"),
        llm_row("fine", &fine.clone().start().await, "m2")
    ]));
    env.found("openai", &env_url(&env, "down"), Reach::Down);
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;

    let broken_result = result(&report, "broken");
    assert_eq!(broken_result["status"], "failed");
    assert_eq!(broken_result["error"]["code"], "upstream_error");
    assert!(!broken_result["error"]["message"].as_str().unwrap().is_empty());
    assert_eq!(broken_result["metrics"], json!([]));
    assert!(broken_result.get("grade").is_none());
    let down_result = result(&report, "down");
    assert_eq!((down_result["status"].as_str(), down_result["error"]["code"].as_str()), (Some("failed"), Some("model_down")));
    assert_eq!(down.count(), 0, "a row found down is not called");
    assert_eq!(result(&report, "fine")["status"], "ok", "the run went on past the failures");
    assert_eq!(report["results"].as_array().unwrap().len(), 3);
}

fn env_url(env: &Env, id: &str) -> String {
    crate::endpoints::load(&env.db).unwrap().into_iter().find(|row| row.id.as_deref() == Some(id)).unwrap().url
}

/// An LLM row with no model is skipped with a reason, not measured and not failed.
#[tokio::test]
async fn a_row_with_no_model_is_skipped() {
    let env = Env::new(json!([{"service": "ollama", "url": "http://127.0.0.1:9", "id": "empty", "group": "gpu1"}]));
    let token = admin(&env).await;
    let report = run(&env, &token, Some(&["empty"])).await;
    let skipped = result(&report, "empty");
    assert_eq!(skipped["status"], "skipped");
    assert!(skipped["summary"].as_str().unwrap().contains("モデル"));
    assert!(skipped.get("error").is_none() && skipped.get("grade").is_none());
}

/// A key a server writes back in its refusal is not in the failure's words.
#[tokio::test]
async fn a_failure_never_says_the_rows_key() {
    async fn chat() -> Response {
        (StatusCode::UNAUTHORIZED, "invalid key sk-SECRET-123 for this account").into_response()
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, Router::new().route("/v1/chat/completions", post(chat))).await.unwrap() });
    let env = Env::new(json!([{"service": "openai", "url": url, "model": "m", "id": "keyed", "group": "gpu1", "api_key": "sk-SECRET-123"}]));
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;
    let failed = result(&report, "keyed");
    assert_eq!(failed["status"], "failed");
    assert!(!failed.to_string().contains("sk-SECRET-123"), "{failed}");
}

// ----------------------------------------------------------- what is measured

fn row(service: &str, url: &str, id: &str) -> AiEndpoint {
    AiEndpoint { id: Some(id.to_string()), ..AiEndpoint::new(service, url, "g1") }
}

fn ids(rows: &[AiEndpoint]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_deref().unwrap()).collect()
}

/// By default a run takes the rows that are not a hosted API (each call is billed) and not one of the heavy
/// generators; naming a row takes it, whatever it is. An unknown id, and nothing to measure, are refused.
#[test]
fn a_run_takes_by_default_the_rows_that_cost_nothing_and_are_not_heavy() {
    let rows = vec![
        row("ollama", "http://127.0.0.1:11434", "local"),
        AiEndpoint { model: Some("gpt".into()), ..row("openai", "https://api.openai.com/v1", "cloud") },
        AiEndpoint { model: Some("claude".into()), ..row("anthropic", "https://api.anthropic.com", "claude") },
        row("kokoro", "http://127.0.0.1:8001", "voice"),
        row("image-gen", "http://127.0.0.1:8002", "image"),
        row("music-gen", "http://127.0.0.1:8003", "music"),
        row("yue2-turbo", "http://127.0.0.1:8004", "turbo"),
        row("hyperflow", "http://127.0.0.1:8005", "video"),
        row("triposr", "http://127.0.0.1:8006", "mesh"),
        row("embedding", "http://127.0.0.1:6900", "embed"),
        row("whisper", "http://10.0.0.5:8007", "ears"),
    ];
    assert_eq!(ids(&select(&rows, None).unwrap()), ["local", "voice", "embed", "ears"]);
    let named = |ids_asked: &[&str]| select(&rows, Some(&ids_asked.iter().map(|id| id.to_string()).collect::<Vec<_>>())).map(|rows| ids(&rows).into_iter().map(str::to_string).collect::<Vec<_>>());
    assert_eq!(named(&["cloud", "image", "local", "cloud"]).unwrap(), ["cloud", "image", "local"], "what is named is taken, in that order, once");
    assert_eq!(named(&["local", "nope", "gone"]), Err(StartError::UnknownRows(vec!["nope".to_string(), "gone".to_string()])));
    assert_eq!(named(&[]), Err(StartError::NothingToMeasure));
    let only_billed = [rows[1].clone(), rows[4].clone()];
    assert_eq!(select(&only_billed, None), Err(StartError::NothingToMeasure));
}

/// Over HTTP: the default run leaves the heavy engine alone (it is never asked), a run that names it makes its
/// 512x512 picture; an id the table has not is `400 unknown_row` and starts nothing.
#[tokio::test]
async fn a_heavy_row_is_measured_only_when_it_is_named() {
    let engine = MockEngine::start().await;
    let llm = Llm::new(0, 0, 5);
    let env = Env::new(json!([
        llm_row("llm", &llm.clone().start().await, "m"),
        {"service": "image-gen", "url": engine.url, "id": "image", "group": "g2"},
        {"service": "kokoro", "url": engine.url, "id": "voice", "group": "g3"}
    ]));
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;
    assert_eq!(report["results"].as_array().unwrap().len(), 2, "{report}");
    assert_eq!(engine.requests("generate"), 0, "the generator was not asked");
    assert_eq!(result(&report, "voice")["status"], "ok", "{}", result(&report, "voice"));

    let refused = post_run(&env, &token, json!({"row_ids": ["image", "nope"]})).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "unknown_row"));
    assert!(refused.json()["error"]["detail"].as_str().unwrap().contains("nope"));
    assert_eq!(engine.requests("generate"), 0);
    assert_eq!(post_run(&env, &token, json!({"row_ids": []})).await.code(), "no_rows");

    let report = run(&env, &token, Some(&["image"])).await;
    let image = result(&report, "image");
    assert_eq!((image["status"].as_str(), image["kind"].as_str()), (Some("ok"), Some("image-gen")), "{image}");
    assert!(metric(image, "duration_ms") > 0.0 && image.get("grade").is_none(), "a generator's time is not graded");
    let body = engine.last_body("generate").unwrap();
    assert_eq!((body["width"].as_u64(), body["height"].as_u64(), body["count"].as_u64(), body["seed"].as_u64()), (Some(512), Some(512), Some(1), Some(1)));
    assert_eq!(engine.requests("load"), 2, "the voice's model, then the picture's, each loaded outside the clock");
    assert_eq!(report["results"].as_array().unwrap().len(), 3, "the earlier results are kept beside the new one");
}

/// An engine that leaves `load` out (the protocol lets it) is measured all the same: its `404` is not a failed load.
#[tokio::test]
async fn an_engine_with_no_load_is_measured_all_the_same() {
    let engine = MockEngine::start().await;
    engine.set(Behavior { no_load: true, polls_to_finish: 1, ..Behavior::default() });
    let env = Env::new(json!([{"service": "image-gen", "url": engine.url, "id": "image", "group": "g2"}]));
    let token = admin(&env).await;
    let report = run(&env, &token, Some(&["image"])).await;
    let image = result(&report, "image");
    assert_eq!(image["status"], "ok", "{image}");
    assert_eq!((engine.requests("load"), engine.requests("generate")), (0, 1), "its load is answered `404` (the mock counts only the loads it takes)");
}

/// A body with a field the request does not have, and a body that is not JSON, are refused; no body is the default run.
#[tokio::test]
async fn the_request_is_read_strictly() {
    let env = Env::new(json!([llm_row("llm", &Llm::new(0, 0, 3).start().await, "m")]));
    let token = admin(&env).await;
    let strange = post_run(&env, &token, json!({"row_ids": ["llm"], "everything": true})).await;
    assert_eq!((strange.status, strange.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_json"));
    let broken = env.send(&token, "POST", "/admin/benchmarks", &[], Some("application/json"), b"{".to_vec()).await;
    assert_eq!(broken.code(), "invalid_json");
    let empty = env.send(&token, "POST", "/admin/benchmarks", &[], None, Vec::new()).await;
    assert_eq!(empty.status, StatusCode::ACCEPTED, "{}", empty.text());
    assert_eq!(settled(&env, &token).await["results"][0]["status"], "ok");
    let app_token = env.token("app", r#"{"services": ["llm"], "models": ["*"]}"#);
    assert_eq!(post_run(&env, &app_token, json!({})).await.code(), "admin_required");
    assert_eq!(env.get(&app_token, "/admin/benchmarks").await.code(), "admin_required");
    assert_eq!(env.delete(&app_token, "/admin/benchmarks").await.code(), "admin_required");
}

// --------------------------------------------------- one run, and the cancel

/// A run that runs is the only one (`409 benchmark_running`), says how far it is, and is stopped by `DELETE`:
/// the row it was measuring leaves no result, and a new run can be started after.
#[tokio::test]
async fn one_run_at_a_time_and_a_cancel_stops_it() {
    let slow = Llm::new(0, 400, 100);
    let env = Env::new(json!([llm_row("slow", &slow.clone().start().await, "m"), llm_row("next", &Llm::new(0, 0, 5).start().await, "m2")]));
    let token = admin(&env).await;
    assert_eq!(env.delete(&token, "/admin/benchmarks").await.json(), json!({"cancelled": false}), "nothing runs");
    assert_eq!(post_run(&env, &token, json!({})).await.status, StatusCode::ACCEPTED);
    wait_until("the timed call reached the server", || slow.count() >= 2).await;

    let again = post_run(&env, &token, json!({})).await;
    assert_eq!((again.status, again.code().as_str()), (StatusCode::CONFLICT, "benchmark_running"));
    let during = report(&env, &token).await;
    assert_eq!(during["running"], true);
    assert_eq!((during["progress"]["total"].as_u64(), during["progress"]["done"].as_u64(), during["progress"]["current_row_id"].as_str()), (Some(2), Some(0), Some("slow")));
    assert!(during["progress"]["run_id"].as_str().unwrap().starts_with("bench_"));
    assert_eq!(during["results"], json!([]));

    assert_eq!(env.delete(&token, "/admin/benchmarks").await.json(), json!({"cancelled": true}));
    let after = settled(&env, &token).await;
    assert_eq!(after["results"], json!([]), "the row that was cut leaves nothing, and the row after it was not reached");
    assert!(after.get("progress").is_none());
    assert_eq!(env.delete(&token, "/admin/benchmarks").await.json(), json!({"cancelled": false}));
    // And the next run is not refused.
    let report = run(&env, &token, Some(&["next"])).await;
    assert_eq!(result(&report, "next")["status"], "ok");
}

/// A row that has been measured keeps its result when a later run is cancelled before it.
#[tokio::test]
async fn a_cancelled_run_leaves_the_earlier_results() {
    let slow = Llm::new(0, 400, 100);
    let env = Env::new(json!([llm_row("quick", &Llm::new(0, 0, 5).start().await, "m"), llm_row("slow", &slow.clone().start().await, "m2")]));
    let token = admin(&env).await;
    run(&env, &token, Some(&["quick"])).await;
    assert_eq!(post_run(&env, &token, json!({})).await.status, StatusCode::ACCEPTED);
    wait_until("the second row's timed call", || slow.count() >= 2).await;
    env.delete(&token, "/admin/benchmarks").await;
    let after = settled(&env, &token).await;
    assert_eq!(after["results"].as_array().unwrap().len(), 1);
    assert_eq!(result(&after, "quick")["status"], "ok", "measured in the run that was cut, before the cut");
}

/// A run that takes longer than its limit ends with `timeout` for the row, and goes on.
#[tokio::test]
async fn a_row_past_its_limit_is_a_timeout() {
    let stuck = Llm::new(0, 3_000, 100);
    let env = Env::new(json!([llm_row("stuck", &stuck.clone().start().await, "m"), llm_row("fine", &Llm::new(0, 0, 5).start().await, "m2")]));
    let mut state = env.state.clone();
    state.benchmarks = Arc::new(Benchmarks::with_limits(Limits { llm: Duration::from_millis(600), total: Duration::from_secs(5) }));
    let app = api::router(state);
    let env = Env { app, state: env.state.clone(), db: env.db.clone() };
    // `Env` owns the directory; the state with the short limits is what the router serves.
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;
    let stuck_result = result(&report, "stuck");
    assert_eq!((stuck_result["status"].as_str(), stuck_result["error"]["code"].as_str()), (Some("failed"), Some("timeout")), "{stuck_result}");
    assert_eq!(result(&report, "fine")["status"], "ok");
}

// ------------------------------------------------------------- what is kept

/// The latest result of a row is kept in `router.db`: another process state over the same file reads it, a row
/// measured again has one result, a row edited (another model) or deleted loses its result, and a result does
/// not come back with the row.
#[tokio::test]
async fn results_are_kept_in_the_database_and_follow_their_row() {
    let url = Llm::new(0, 0, 5).start().await;
    let env = Env::new(json!([llm_row("a", &url, "m1"), llm_row("b", &url, "m2")]));
    let token = admin(&env).await;
    let first = run(&env, &token, None).await;
    assert_eq!(first["results"].as_array().unwrap().len(), 2);
    let measured_at = result(&first, "a")["measured_at"].as_i64().unwrap();

    // The process starts again over the same file: the results are read from it.
    let serving = Serving::new(ai_router_core::http::Clients::new().unwrap().llm(), crate::windows::test_groups(), Default::default());
    let restarted = AppState::testing(env.db.clone(), Arc::new(Liveness::default()), Arc::new(serving));
    assert!(restarted.benchmarks.progress().is_none());
    let again = Env { app: api::router(restarted.clone()), state: restarted, db: env.db.clone() };
    let reread = report(&again, &token).await;
    assert_eq!(reread["running"], false);
    assert_eq!(result(&reread, "a"), result(&first, "a"), "the same result, read back");
    std::mem::forget(again);

    // Measured again: one result per row, the newer.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let second = run(&env, &token, Some(&["a"])).await;
    assert_eq!(second["results"].as_array().unwrap().len(), 2);
    assert!(result(&second, "a")["measured_at"].as_i64().unwrap() > measured_at);

    // A row edited to another model is another row; one deleted is gone; neither's result is kept.
    let rows = crate::endpoints::load(&env.db).unwrap();
    let edited: Vec<AiEndpoint> = rows.iter().filter(|row| row.id.as_deref() != Some("b")).map(|row| AiEndpoint { model: Some("m1-other".into()), ..row.clone() }).collect();
    crate::endpoints::replace(&env.db, &edited).unwrap();
    let after_edit = report(&env, &token).await;
    assert_eq!(after_edit["results"], json!([]), "a row of another model has no result, and a deleted row's is dropped");
    assert!(store::load(&env.db).unwrap().is_empty(), "dropped from the database, not hidden");
    crate::endpoints::replace(&env.db, &rows).unwrap();
    assert_eq!(report(&env, &token).await["results"], json!([]), "a result does not come back with its row");
}

/// What is kept of a failure replaces a result that was good: the screen shows that the row now fails.
#[tokio::test]
async fn a_failure_replaces_the_result_before_it() {
    let worker = Worker::start().await;
    let env = Env::new(json!([{"service": "clip", "url": worker.url, "id": "clip", "group": "g1"}]));
    let token = admin(&env).await;
    assert_eq!(result(&run(&env, &token, None).await, "clip")["status"], "ok");
    *worker.seen.refuse.lock() = Some(500);
    let report = run(&env, &token, None).await;
    assert_eq!((result(&report, "clip")["status"].as_str(), result(&report, "clip")["error"]["code"].as_str()), (Some("failed"), Some("upstream_error")));
    assert_eq!(report["results"].as_array().unwrap().len(), 1);
}

// ---------------------------------------------------------------- the arbiter

/// The benchmark takes its model's turn at the arbiter like any call: while another call uses a model on the same
/// group, the row is not called at all; when the other lets go, it is measured.
#[tokio::test]
async fn the_benchmark_waits_for_a_model_another_call_is_using() {
    let (a, b) = (Llm::new(0, 0, 5), Llm::new(0, 0, 5));
    let env = Env::new(json!([llm_row("a", &a.clone().start().await, "ma"), llm_row("b", &b.clone().start().await, "mb")]));
    let token = admin(&env).await;
    let gpu = env.state.serving.gpu;
    let held = gpu.use_model(&ModelKey::new("gpu1", "openai", "mb"), ai_router_core::arbiter::gpu::LeaseClass::Interactive, Duration::from_secs(5)).await.expect("the group is free");

    assert_eq!(post_run(&env, &token, json!({"row_ids": ["a"]})).await.status, StatusCode::ACCEPTED);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let waiting = report(&env, &token).await;
    assert_eq!((waiting["running"].as_bool(), waiting["progress"]["current_row_id"].as_str(), waiting["progress"]["done"].as_u64()), (Some(true), Some("a"), Some(0)));
    assert_eq!(a.count(), 0, "the row's model waits behind the one in use: nothing was sent to it");

    drop(held);
    let done = settled(&env, &token).await;
    assert_eq!(result(&done, "a")["status"], "ok", "{}", result(&done, "a"));
    assert_eq!(a.count(), 2);
    assert_eq!(b.count(), 0, "the model another call used was not touched");
}

/// A more urgent call that waits for the same group is given it before the benchmark, which is of the lowest class.
#[tokio::test]
async fn the_benchmark_yields_to_a_more_urgent_waiter() {
    use ai_router_core::arbiter::gpu::LeaseClass;
    let (a, b) = (Llm::new(0, 0, 5), Llm::new(0, 0, 5));
    let env = Env::new(json!([llm_row("a", &a.clone().start().await, "ma"), llm_row("b", &b.clone().start().await, "mb")]));
    let token = admin(&env).await;
    let gpu = env.state.serving.gpu;
    let held = gpu.use_model(&ModelKey::new("gpu1", "openai", "mb"), LeaseClass::Interactive, Duration::from_secs(5)).await.unwrap();
    assert_eq!(post_run(&env, &token, json!({"row_ids": ["a"]})).await.status, StatusCode::ACCEPTED);
    tokio::time::sleep(Duration::from_millis(200)).await;
    // The urgent call comes after the benchmark began to wait.
    let urgent = tokio::spawn(async move { gpu.use_model(&ModelKey::new("gpu1", "ollama", "urgent"), LeaseClass::Interactive, Duration::from_secs(30)).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(held);
    wait_until("the urgent call is given the group", || urgent.is_finished()).await;
    assert_eq!(a.count(), 0, "the benchmark has not been given it");
    let urgent_use = urgent.await.unwrap().expect("granted");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(a.count(), 0, "and waits while the urgent call holds it");
    drop(urgent_use);
    assert_eq!(result(&settled(&env, &token).await, "a")["status"], "ok");
}

/// The model the benchmark loaded is let go of after it, and one that was loaded already is left as it was found.
#[tokio::test]
async fn a_model_the_benchmark_loaded_is_let_go_of_and_another_is_left() {
    let worker = Worker::start().await;
    let env = Env::new(json!([{"service": "clip", "url": worker.url, "id": "clip", "group": "g1"}, {"service": "face", "url": worker.url, "id": "face", "group": "g1"}]));
    let token = admin(&env).await;
    run(&env, &token, Some(&["clip"])).await;
    assert_eq!(worker.count("unload"), 1, "the benchmark loaded it, and nothing else used it");
    // Another call has the face model loaded before the run and uses it no more.
    let key = ModelKey::new("g1", "face", "");
    drop(env.state.serving.gpu.use_model(&key, ai_router_core::arbiter::gpu::LeaseClass::Interactive, Duration::from_secs(5)).await.unwrap());
    run(&env, &token, Some(&["face"])).await;
    assert_eq!(worker.count("unload"), 1, "the face model was loaded before the run: the benchmark leaves it as it found it");
}

// ------------------------------------------------------------------ the kinds

/// The AI worker's kinds: the model is loaded, each picture is sent twice and the second is timed; whisper is sent 30
/// seconds of sound as a WAV; the numbers and the grades of the old screen.
#[tokio::test]
async fn the_worker_kinds_are_timed_and_graded() {
    let worker = Worker::start().await;
    let env = Env::new(json!([
        {"service": "yomitoku", "url": worker.url, "id": "ocr", "group": "g1"},
        {"service": "face", "url": worker.url, "id": "faces", "group": "g1"},
        {"service": "clip", "url": worker.url, "id": "clip", "group": "g1"},
        {"service": "whisper", "url": worker.url, "id": "ears", "group": "g1"}
    ]));
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;
    for (id, kind, key) in [("ocr", "ocr", "latency_ms"), ("faces", "faces", "latency_ms"), ("clip", "clip", "latency_ms"), ("ears", "whisper", "real_time_ratio")] {
        let one = result(&report, id);
        assert_eq!((one["status"].as_str(), one["kind"].as_str(), one["grade"].as_str()), (Some("ok"), Some(kind), Some("A")), "{one}");
        assert!(one["metrics"].as_array().unwrap().iter().any(|metric| metric["key"] == key));
    }
    assert!(metric(result(&report, "ocr"), "images_per_second") > 0.0 && metric(result(&report, "clip"), "queries_per_second") > 0.0);
    assert_eq!(result(&report, "ears")["metrics"][0]["unit"], "x real time");
    assert_eq!((worker.count("ocr"), worker.count("faces"), worker.count("encode"), worker.count("transcribe")), (2, 2, 2, 1), "twice for what is timed on its second call, once for the sound");
    assert_eq!(worker.count("load"), 4);
    assert_eq!(worker.seen.files.lock().clone(), [("benchmark.wav".to_string(), 30 * 16_000 * 2 + 44)]);
    assert_eq!(worker.seen.texts.lock()[0].len(), 8, "eight queries in one request");
    assert!(std::fs::read_dir(env.state.files.root().join("tmp")).map(|dir| dir.count()).unwrap_or(0) == 0, "no sample is left behind");
}

/// The background remover: the model is loaded, the sphere is sent twice and the second is timed, with no grade
/// (no old screen's step).
#[tokio::test]
async fn the_background_remover_is_timed_and_not_graded() {
    let worker = Worker::start().await;
    let env = Env::new(json!([{"service": "birefnet", "url": worker.url, "id": "cutter", "group": "g1"}]));
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;
    let one = result(&report, "cutter");
    assert_eq!((one["status"].as_str(), one["kind"].as_str()), (Some("ok"), Some("background-removal")), "{one}");
    assert!(one["grade"].is_null(), "{one}");
    assert!(metric(one, "latency_ms") >= 0.0 && metric(one, "images_per_second") > 0.0);
    assert_eq!((worker.count("remove-background"), worker.count("load")), (2, 1));
    assert_eq!(worker.seen.options.lock().clone(), [json!({"output": "rgba"}), json!({"output": "rgba"})]);
}

/// An engine that answers a faces request with an error for the picture is a failure.
#[tokio::test]
async fn an_error_for_the_picture_is_a_failure() {
    async fn faces() -> Json<Value> {
        Json(json!({"results": [{"error": "no model file"}]}))
    }
    let worker = Worker::start().await;
    let app = Router::new().route("/api/ai/faces", post(faces)).route("/api/ai/load", post(|| async { Json(json!({})) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let env = Env::new(json!([{"service": "face", "url": url, "id": "faces", "group": "g1"}]));
    let token = admin(&env).await;
    let failed = run(&env, &token, None).await;
    assert_eq!((result(&failed, "faces")["status"].as_str(), result(&failed, "faces")["error"]["code"].as_str()), (Some("failed"), Some("upstream_error")));
    assert!(result(&failed, "faces")["error"]["message"].as_str().unwrap().contains("no model file"));
    drop(worker);
}

/// An embedding row: one sentence, twice, the first dropped; graded.
#[tokio::test]
async fn an_embedding_row_is_timed_on_its_second_sentence() {
    let sentences: Arc<Mutex<Vec<String>>> = Arc::default();
    async fn embeddings(AxumState(sentences): AxumState<Arc<Mutex<Vec<String>>>>, Json(body): Json<Value>) -> Json<Value> {
        let input: Vec<String> = body["input"].as_array().unwrap().iter().map(|text| text.as_str().unwrap().to_string()).collect();
        sentences.lock().extend(input.clone());
        Json(json!({"object": "list", "data": input.iter().enumerate().map(|(index, _)| json!({"object": "embedding", "index": index, "embedding": [0.1, 0.2]})).collect::<Vec<_>>(), "usage": {"prompt_tokens": 3, "total_tokens": 3}}))
    }
    let app = Router::new().route("/v1/embeddings", post(embeddings)).with_state(sentences.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let env = Env::new(json!([{"service": "embedding", "url": url, "id": "embed", "group": "g1", "model": "bge"}]));
    let token = admin(&env).await;
    let report = run(&env, &token, None).await;
    let one = result(&report, "embed");
    assert_eq!((one["status"].as_str(), one["kind"].as_str(), one["grade"].as_str()), (Some("ok"), Some("embedding"), Some("A")), "{one}");
    assert!(metric(one, "latency_ms") < 30.0);
    let said = sentences.lock().clone();
    assert_eq!(said.len(), 2);
    assert!(said.iter().all(|text| text.starts_with("AI-Router benchmark sentence ")) && said[0] != said[1]);
}

/// The speech engine's, the separation's, the image's and the music's rows against the mock engine: what each is asked and
/// what is read (a speed for a reading and a separation, a time for a picture and a piece); none is graded.
#[tokio::test]
async fn the_engines_of_the_protocol_are_asked_what_the_old_benchmark_asked() {
    let engine = MockEngine::start().await;
    engine.set(Behavior { music: Some(timed_music()), ..Behavior::default() });
    let env = Env::new(json!([
        {"service": "kokoro", "url": engine.url, "id": "voice", "group": "g1"},
        {"service": "separator", "url": engine.url, "id": "stems", "group": "g1"},
        {"service": "image-gen", "url": engine.url, "id": "image", "group": "g1", "max_image_side": 256},
        {"service": "music-gen", "url": engine.url, "id": "music", "group": "g1"}
    ]));
    let token = admin(&env).await;
    let report = run(&env, &token, Some(&["voice", "stems", "image", "music"])).await;
    for id in ["voice", "stems", "image", "music"] {
        let one = result(&report, id);
        assert_eq!(one["status"], "ok", "{one}");
        assert!(one.get("grade").is_none(), "{id} is not graded");
    }
    let speech = engine.last_body("speech").unwrap();
    assert_eq!((speech["voice"].as_str(), speech["text"].as_str(), speech["speed"].as_f64()), (Some("jf_alpha"), Some("こんにちは。今日は良い天気ですね。"), Some(1.0)), "a Japanese voice, the old sentence");
    assert!(metric(result(&report, "voice"), "real_time_ratio") > 0.0);
    assert_eq!(engine.last_body("separate").unwrap()["model"], "two-stems", "the engine's first model");
    assert_eq!(engine.last_audio("separate").unwrap().len(), 44 + 30 * 44_100 * 4, "thirty seconds of stereo at 44.1 kHz");
    assert!(metric(result(&report, "stems"), "real_time_ratio") > 0.0);
    let generated = engine.last_body("generate").unwrap();
    assert_eq!(generated["tags"], "piano, calm", "the last job is the music's");
    assert_eq!((generated["duration"].as_u64(), generated["lyrics"].is_null(), generated["seed"].as_u64()), (Some(10), true, Some(1)), "ten seconds, no lyrics for an engine that makes an instrumental");
    assert_eq!(engine.jobs(), 0, "every job was let go of");
    assert_eq!(engine.requests("load"), 4);
}

/// A picture is no larger than the row's own side limit.
#[tokio::test]
async fn the_picture_is_no_larger_than_the_rows_limit() {
    let engine = MockEngine::start().await;
    let env = Env::new(json!([{"service": "image-gen", "url": engine.url, "id": "image", "group": "g1", "max_image_side": 256}]));
    let token = admin(&env).await;
    let report = run(&env, &token, Some(&["image"])).await;
    assert_eq!(result(&report, "image")["status"], "ok");
    let body = engine.last_body("generate").unwrap();
    assert_eq!((body["width"].as_u64(), body["height"].as_u64()), (Some(256), Some(256)));
    assert!(result(&report, "image")["summary"].as_str().unwrap().contains("256x256"));
}

/// A job the engine fails is a failure of the row, and the engine's job is let go of.
#[tokio::test]
async fn an_engine_that_fails_the_job_is_a_failed_row_and_its_job_is_let_go_of() {
    let engine = MockEngine::start().await;
    engine.set(Behavior { fail_jobs: true, ..Behavior::default() });
    let env = Env::new(json!([{"service": "image-gen", "url": engine.url, "id": "image", "group": "g1"}]));
    let token = admin(&env).await;
    let report = run(&env, &token, Some(&["image"])).await;
    assert_eq!((result(&report, "image")["status"].as_str(), result(&report, "image")["error"]["code"].as_str()), (Some("failed"), Some("upstream_error")));
    assert_eq!(engine.jobs(), 0);
}

/// The engines of their own API: the wrapper's reading (the first dropped), the clip of the fewest frames at the smallest
/// size, the mesh of one picture, and YuE2-Turbo's song.
#[tokio::test]
async fn the_engines_of_their_own_api_are_measured() {
    let (wrapper, video, mesh, turbo) = (MockTtsWrapper::start().await, MockHyperflow::start().await, MockTriposr::start().await, MockTurbo::start("k").await);
    let env = Env::new(json!([
        {"service": "tts-wrapper", "url": wrapper.url, "id": "wrapper", "group": "g1"},
        {"service": "hyperflow", "url": video.url, "id": "video", "group": "g2", "max_duration": 5},
        {"service": "triposr", "url": mesh.url, "id": "mesh", "group": "g3"},
        {"service": "yue2-turbo", "url": turbo.url, "id": "turbo", "group": "g4", "api_key": turbo.key()}
    ]));
    let token = admin(&env).await;
    let report = run(&env, &token, Some(&["wrapper", "video", "mesh", "turbo"])).await;
    for id in ["wrapper", "video", "mesh", "turbo"] {
        let one = result(&report, id);
        assert_eq!(one["status"], "ok", "{one}");
        assert!(one.get("grade").is_none());
    }
    assert_eq!(wrapper.requests("/tts"), 2, "the first reading starts the engines and is dropped");
    assert!(metric(result(&report, "wrapper"), "real_time_ratio") > 0.0);
    let sent = video.last_body("create").unwrap();
    assert_eq!((sent["frames"].as_u64(), sent["res"].as_str(), sent["steps"].as_u64(), sent["mode"].as_str()), (Some(56), Some("640x352"), Some(4), Some("t2v")));
    assert_eq!(mesh.requests("/generate"), 1);
    let picture = mesh.last_form().expect("the picture was sent");
    assert!(picture.image.len() > 100_000, "the 512x512 sample");
    assert_eq!(turbo.requests("submit"), 1);
    assert!(metric(result(&report, "turbo"), "duration_ms") > 0.0);
}

/// A TRELLIS.2 row is measured by one job of the defaults (`512`, a glb), its mesh taken and checked, and the
/// job let go on the engine.
#[tokio::test]
async fn a_trellis2_row_is_measured_by_one_job_of_its_defaults() {
    use ai_router_core::ai_service_client::mock_trellis2::MockTrellis2;
    let engine = MockTrellis2::start().await;
    let env = Env::new(json!([{"service": "trellis2", "url": engine.url, "id": "trellis", "group": "g1"}]));
    let token = admin(&env).await;
    let report = run(&env, &token, Some(&["trellis"])).await;
    let one = result(&report, "trellis");
    assert_eq!(one["status"], "ok", "{one}");
    assert!(metric(one, "duration_ms") > 0.0);
    assert!(one.to_string().contains("モデルの読み込みを含む"), "an idle engine reads its models first: {one}");
    let sent = engine.last_start().unwrap();
    assert_eq!((sent["pipeline"].as_str(), sent["format"].as_str()), (Some("512"), Some("glb")));
    assert!(engine.last_image().is_some_and(|image| image.len() > 100_000), "the 512x512 sample");
    assert_eq!((engine.requests("create"), engine.requests("out"), engine.deleted().len()), (1, 1, 1));
}
