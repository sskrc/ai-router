//! The jobs of kind `upscale` over HTTP: the picture child and the model are the
//! scripts of `upscale::tests`, started the way the router starts the real ones;
//! the row in the table is a separator whose engine is made in the test, so that
//! the machine's GPU group has another model to share with the upscaler.

use crate::testing::{Env, JobAnswer, WIDE_FILES};
use crate::upscale::tests::{color_type_of, picture, sides_of, Child, Fakes, Model};
use axum::http::StatusCode;
use ai_router_core::ai_service_client::mock::{wav_bytes, Behavior, MockEngine};
use serde_json::{json, Value};
use std::time::Duration;

const X2: &str = "caidas/swin2SR-classical-sr-x2-64";
const X4: &str = "caidas/swin2SR-classical-sr-x4-64";

struct Rig {
    env: Env,
    engine: MockEngine,
    fakes: Fakes,
}

async fn rig(child: Child, model: Model) -> Rig {
    let engine = MockEngine::start().await;
    engine.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
    let fakes = Fakes::new(child, model);
    let upscaler = fakes.upscaler.clone();
    let env = Env::configured(json!([{"service": "separator", "url": engine.url, "id": "sep", "group": "g1"}]), move |serving| serving.upscale = upscaler);
    Rig { env, engine, fakes }
}

async fn plain() -> Rig {
    rig(Child::Picture { width: 8, height: 6, alpha: false }, Model::Enlarges).await
}

fn upscale(model: &str) -> Value {
    json!({"kind": "upscale", "params": {"upscale_model": model}})
}

/// The job run to its end (a 200 whose parts say how it went).
async fn run(r: &Rig, token: &str, spec: Value, name: &str, input: &[u8]) -> JobAnswer {
    let answer = r.env.job(token, spec.clone(), Some((name, input))).await;
    assert_eq!(answer.status, StatusCode::OK, "{spec}: {}", answer.text());
    answer.job()
}

async fn model_started(r: &Rig, runs: usize) {
    for _ in 0..400 {
        if r.fakes.log("model.log").len() >= runs && r.fakes.started() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the model never ran {runs} times");
}

/// The jobs whose callers went away are over: the end of their tasks is seen in what they leave (the running count, the work files).
async fn settled(r: &Rig) {
    for _ in 0..400 {
        if r.env.state.jobs.running() == 0 && temp_files(r) == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("a job is still running");
}

fn temp_files(r: &Rig) -> usize {
    std::fs::read_dir(r.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0)
}

#[tokio::test]
async fn a_picture_is_enlarged_and_comes_in_the_answer() {
    let r = plain().await;
    let token = r.env.token("app", WIDE_FILES);
    let answer = r.env.job(&token, upscale(X2), Some(("photo.png", &picture(8, 6)))).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let job = answer.job();
    assert!(job.is_done(), "{:?}", job.events());
    assert_eq!(job.events()[0]["state"], "queued");
    assert!(job.warnings().is_empty());
    assert_eq!(job.names(), ["photo-x2.png"]);
    let file = job.files()[0];
    assert_eq!(file.header("content-type"), Some("image/png"));
    let meta: Value = serde_json::from_str(file.header("x-ai-output-meta").unwrap()).unwrap();
    assert_eq!((sides_of(&file.body), file.body.len() as u64), ((16, 12), meta["bytes"].as_u64().unwrap()));
    // The model was asked for the factor and the model name of the spec; and the picture was given to the child as a file.
    assert!(r.fakes.log("model.log")[0].contains(" -s 2 "), "{:?}", r.fakes.log("model.log"));
    settled(&r).await;
}

/// A name a caller gives that is not ASCII is a name in the answer's headers all the same: the quoted one
/// has a stand-in, and the real one is in `filename*` and in the meta.
#[tokio::test]
async fn a_japanese_name_comes_back_in_headers_that_hold_it() {
    let r = plain().await;
    let token = r.env.token("app", WIDE_FILES);
    let job = run(&r, &token, upscale(X2), "写真.png", &picture(8, 6)).await;
    assert!(job.is_done(), "{:?}", job.events());
    let file = job.files()[0];
    let disposition = file.header("content-disposition").unwrap();
    assert!(disposition.is_ascii() && disposition.contains("filename*=UTF-8''%E5%86%99%E7%9C%9F-x2.png"), "{disposition}");
    assert!(file.header("x-ai-output-meta").unwrap().is_ascii());
    assert_eq!(job.names(), ["写真-x2.png"]);
    assert!(disposition.contains("filename=\"__-x2.png\""), "{disposition}");
}

#[tokio::test]
async fn the_factor_is_the_models_and_the_default_model_is_the_first() {
    let r = plain().await;
    let token = r.env.token("app", WIDE_FILES);
    let by_default = run(&r, &token, json!({"kind": "upscale", "model": "upscale"}), "photo.png", &picture(8, 6)).await;
    assert_eq!(by_default.names(), ["photo-x2.png"], "the first model is the 2x one");
    let four = run(&r, &token, upscale(X4), "photo.png", &picture(8, 6)).await;
    assert_eq!(four.names(), ["photo-x4.png"]);
    assert_eq!(sides_of(&four.files()[0].body), (32, 24));
}

#[tokio::test]
async fn an_alpha_goes_back_on_the_result_and_the_job_is_done() {
    let r = rig(Child::Picture { width: 8, height: 6, alpha: true }, Model::Enlarges).await;
    let token = r.env.token("app", WIDE_FILES);
    assert!(run(&r, &token, upscale(X2), "sprite.png", &picture(8, 6)).await.is_done());
    assert_eq!(r.fakes.log("helper.log"), ["size", "prepare", "merge"], "the picture is looked at, prepared, and its alpha merged back");
}

#[tokio::test]
async fn an_upscale_that_cannot_be_made_is_refused_with_a_code_before_it_waits() {
    let r = plain().await;
    let token = r.env.token("app", WIDE_FILES);
    let (picture_in, sound) = (picture(8, 6), wav_bytes(24_000));
    let ask = |headers: &'static [(&'static str, &'static str)], spec: Value, input: Option<(&'static str, Vec<u8>)>| {
        let (env, token) = (&r.env, token.clone());
        async move { env.job_with(&token, headers, spec, input.as_ref().map(|(name, bytes)| (*name, bytes.as_slice()))).await }
    };
    let photo = Some(("photo.png", picture_in.clone()));
    for (headers, spec, input, status, code) in [
        (&[][..], json!({"kind": "upscale"}), None, 400, "input_missing"),
        (&[], json!({"kind": "upscale"}), Some(("song.wav", sound.clone())), 415, "unsupported_media"),
        (&[], json!({"kind": "upscale", "model": "elsewhere"}), photo.clone(), 404, "model_not_found"),
        (&[], upscale("xinntao/Nothing"), photo.clone(), 400, "unknown_upscale_model"),
        (&[], json!({"kind": "upscale", "params": {"scale": 2}}), photo.clone(), 400, "invalid_params"),
        (&[], json!({"kind": "upscale", "priority": "batch"}), photo.clone(), 400, "batch_not_supported"),
        (&[("x-ai-priority", "batch")], json!({"kind": "upscale"}), photo.clone(), 400, "batch_not_supported"),
        (&[("x-ai-window", "win_1")], json!({"kind": "upscale"}), photo.clone(), 400, "window_not_supported"),
        (&[], json!({"kind": "upscale", "priority": "now"}), photo.clone(), 400, "invalid_priority"),
    ] {
        let answer = ask(headers, spec.clone(), input).await;
        assert_eq!((answer.status.as_u16(), answer.code().as_str()), (status, code), "{spec}");
    }
    assert!(r.fakes.log("model.log").is_empty() && r.fakes.log("helper.log").is_empty(), "nothing was run for any of them");
    // The token's policy has to name the service.
    let without = r.env.token("without", r#"{"models": ["*"], "services": ["separation"], "files_bytes": 1000000}"#);
    assert_eq!(r.env.job(&without, upscale(X2), Some(("photo.png", &picture_in))).await.code(), "service_not_allowed");
    let bare = r.env.token("bare", r#"{"models": ["*"], "services": ["upscale"]}"#);
    assert_eq!(r.env.job(&bare, upscale(X2), Some(("photo.png", &picture_in))).await.code(), "files_not_allowed");
}

#[tokio::test]
async fn a_picture_that_is_too_large_or_not_one_is_a_400_and_a_machine_without_the_upscaler_a_503() {
    let large = rig(Child::Picture { width: 6000, height: 5000, alpha: false }, Model::Enlarges).await;
    let token = large.env.token("app", WIDE_FILES);
    let refused = large.env.job(&token, upscale(X2), Some(("huge.png", &picture(8, 6)))).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "image_too_large"), "30 million pixels is past the 24 million");
    assert!(large.fakes.log("model.log").is_empty());

    let broken = rig(Child::Says("unreadable"), Model::Enlarges).await;
    let token = broken.env.token("app", WIDE_FILES);
    assert_eq!(broken.env.job(&token, upscale(X2), Some(("broken.png", &picture(8, 6)))).await.code(), "unreadable_image");
    let failing = rig(Child::Says("failed"), Model::Enlarges).await;
    let token = failing.env.token("app", WIDE_FILES);
    let answer = failing.env.job(&token, upscale(X2), Some(("a.png", &picture(8, 6)))).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_down"), "a child that cannot run is the machine's, not the picture's");

    // No program on this machine: the answer is the one a row that is down gives, and nothing is queued.
    let bare = Env::new(json!([]));
    let token = bare.token("app", WIDE_FILES);
    let answer = bare.job(&token, upscale(X2), Some(("photo.png", &picture(8, 6)))).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_down"));
}

#[tokio::test]
async fn the_model_failing_or_lying_fails_the_job_without_its_words_and_keeps_nothing() {
    for (model, code) in [(Model::Breaks, "engine_failed"), (Model::MakesJunk, "engine_failed"), (Model::MakesTooMuch, "engine_failed")] {
        let r = rig(Child::Picture { width: 8, height: 6, alpha: false }, model).await;
        let token = r.env.token("app", WIDE_FILES);
        let job = run(&r, &token, upscale(X2), "photo.png", &picture(8, 6)).await;
        assert_eq!(job.failure().as_deref(), Some(code), "{:?}", job.events());
        assert!(!format!("{:?}", job.events()).contains("invalid gpu device"));
        assert!(job.files().is_empty());
        settled(&r).await;
    }
}

/// The upscaler's slot is one: a second job waits for the first and is not refused; both end with their callers.
#[tokio::test]
async fn a_second_upscale_waits_for_the_first_and_both_end_with_their_callers() {
    let r = rig(Child::Picture { width: 8, height: 6, alpha: false }, Model::Hangs).await;
    let token = r.env.token("app", WIDE_FILES);
    let first = r.env.job_stream(&token, upscale(X2), Some(("photo.png", &picture(8, 6)))).await;
    model_started(&r, 1).await;
    let second = r.env.job_stream(&token, upscale(X2), Some(("photo.png", &picture(8, 6)))).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.fakes.log("model.log").len(), 1, "the model has the first only");
    // The first, gone, gives its place, and the second takes it.
    drop(first);
    for _ in 0..400 {
        if r.fakes.log("model.log").len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(r.fakes.log("model.log").len(), 2, "the second reached the model");
    drop(second);
    settled(&r).await;
    for _ in 0..100 {
        if !r.fakes.model_alive() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!r.fakes.model_alive(), "the model does not go on with the GPU for nobody");
}

/// A token's own places are counted for this job like for any: one running, a second is a 429.
#[tokio::test]
async fn an_upscale_counts_against_the_tokens_running_jobs() {
    let r = rig(Child::Picture { width: 8, height: 6, alpha: false }, Model::Hangs).await;
    let token = r.env.token("app", r#"{"models": ["*"], "services": ["upscale"], "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}, "rate_per_minute": 1000, "files_bytes": 104857600, "files_ttl_seconds": 3600}"#);
    let input = picture(8, 6);
    let first = r.env.job_stream(&token, upscale(X2), Some(("photo.png", &input))).await;
    let refused = r.env.job(&token, upscale(X2), Some(("photo.png", &input))).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "too_many_running"));
    drop(first);
    // The job's task gives its place back when it has seen the caller go.
    let mut again = r.env.job_stream(&token, upscale(X2), Some(("photo.png", &input))).await;
    for _ in 0..200 {
        if again.status() != StatusCode::TOO_MANY_REQUESTS {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        again = r.env.job_stream(&token, upscale(X2), Some(("photo.png", &input))).await;
    }
    assert_eq!(again.status(), StatusCode::OK, "the place is free again");
    drop(again);
    settled(&r).await;
}

/// The model is a use of the machine's GPU group like any: another model of the
/// group waits while it runs, and goes on when it is over.
#[tokio::test]
async fn the_upscaler_is_a_use_of_the_group_and_another_model_waits_for_it() {
    let r = rig(Child::Picture { width: 8, height: 6, alpha: false }, Model::Hangs).await;
    let token = r.env.token("app", WIDE_FILES);
    let (photo, sound) = (picture(8, 6), wav_bytes(24_000));
    let upscaling = r.env.job_stream(&token, upscale(X2), Some(("photo.png", &photo))).await;
    model_started(&r, 1).await;
    let held = r.env.state.serving.gpu.snapshot();
    let group = held.iter().find(|group| group.group == "g1").expect("the group of the machine's service");
    assert_eq!(group.models.iter().map(|model| (model.service.as_str(), model.model.as_str(), model.users)).collect::<Vec<_>>(), [("upscaler", "", 1)], "a use of the model `upscaler` of the group the separator's row is in");
    // A separation on the same group waits behind it, and the engine is not asked.
    let separating = r.env.job(&token, json!({"kind": "separation", "model": "sep"}), Some(("song.wav", &sound)));
    tokio::pin!(separating);
    tokio::select! {
        _ = &mut separating => panic!("the separation ended while the upscaler was in use"),
        _ = tokio::time::sleep(Duration::from_millis(400)) => {}
    }
    assert_eq!(r.engine.requests("separate"), 0, "the separator's model does not go on the group while the upscaler is in use");
    drop(upscaling);
    let answer = separating.await;
    assert!(answer.job().is_done(), "it goes on when the upscaler lets go");
    assert_eq!(r.engine.requests("separate"), 1);
}

#[tokio::test]
async fn the_upscaler_is_a_service_of_the_capabilities_where_it_is_installed() {
    let r = plain().await;
    let token = r.env.token("app", WIDE_FILES);
    let answer = r.env.get(&token, "/v1/capabilities").await.json();
    let upscale = answer["services"].as_array().unwrap().iter().find(|service| service["kind"] == "upscale").unwrap().clone();
    assert_eq!((upscale["state"].as_str(), upscale["rows"].as_u64(), upscale["up"].as_u64()), (Some("up"), Some(1), Some(1)));
    assert!(answer["rows"].as_array().unwrap().iter().all(|row| row["kind"] != "upscale"), "it is a program, not a row of the table");
    let bare = Env::new(json!([]));
    let token = bare.token("app", WIDE_FILES);
    let answer = bare.get(&token, "/v1/capabilities").await.json();
    let upscale = answer["services"].as_array().unwrap().iter().find(|service| service["kind"] == "upscale").unwrap().clone();
    assert_eq!(upscale["state"], "unavailable");
}

#[tokio::test]
async fn the_real_picture_child_through_the_router() {
    let Some(fakes) = Fakes::with_real_child(Model::Enlarges) else { return };
    let engine = MockEngine::start().await;
    let upscaler = fakes.upscaler.clone();
    let env = Env::configured(json!([{"service": "separator", "url": engine.url, "id": "sep", "group": "g1"}]), move |serving| serving.upscale = upscaler);
    let r = Rig { env, engine, fakes };
    let token = r.env.token("app", WIDE_FILES);
    let done = run(&r, &token, upscale(X4), "photo.png", &picture(12, 9)).await;
    assert!(done.is_done(), "{:?}", done.events());
    let content = &done.files()[0].body;
    assert_eq!((sides_of(content), color_type_of(content)), ((48, 36), 2));
    // And what is not a picture is a 400 from the real child at the door.
    let junk = [&picture(8, 6)[..24], &[0u8; 40]].concat();
    let refused = r.env.job(&token, upscale(X2), Some(("junk.png", &junk))).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text());
    settled(&r).await;
}
