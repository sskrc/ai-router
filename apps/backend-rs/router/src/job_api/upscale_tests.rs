//! The jobs of kind `upscale` over HTTP: the picture child and the model are the
//! scripts of `upscale::tests`, started the way the router starts the real ones;
//! the row in the table is a separator whose engine is made in the test, so that
//! the machine's GPU group has another model to share with the upscaler.

use crate::testing::{Answer, Env, WIDE_FILES};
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

async fn start(r: &Rig, token: &str, body: Value) -> Answer {
    r.env.post_json(token, "/v1/jobs", &[], body).await
}

fn upscale(file: &str, model: &str) -> Value {
    json!({"kind": "upscale", "input": {"file_id": file}, "params": {"upscale_model": model}})
}

async fn until(r: &Rig, token: &str, id: &str, states: &[&str]) -> Value {
    for _ in 0..600 {
        let job = r.env.get(token, &format!("/v1/jobs/{id}")).await.json();
        if states.contains(&job["state"].as_str().unwrap_or_default()) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the job {id} never reached {states:?}");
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

/// The jobs that were deleted are over: `running` forgets a job as it is deleted, so the end of its task is seen
/// in what it leaves (its work file).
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
async fn a_picture_is_enlarged_into_a_file_of_the_token() {
    let r = plain().await;
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "photo.png", &picture(8, 6)).await;
    let started = start(&r, &token, upscale(&file, X2)).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
    let job = started.json();
    assert_eq!((job["kind"].as_str(), job["state"].as_str()), (Some("upscale"), Some("queued")));
    let id = job["id"].as_str().unwrap();
    let done = until(&r, &token, id, &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!((done["progress"].as_f64(), done["warnings"].clone()), (Some(1.0), json!([])));
    let outputs = done["outputs"].as_array().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!((outputs[0]["name"].as_str(), outputs[0]["mime_type"].as_str()), (Some("photo-x2.png"), Some("image/png")));
    let content = r.env.get(&token, &format!("/v1/files/{}/content", outputs[0]["file_id"].as_str().unwrap())).await;
    assert_eq!((content.status, content.header("content-type").as_deref()), (StatusCode::OK, Some("image/png")));
    assert_eq!((sides_of(&content.body), content.body.len() as u64), ((16, 12), outputs[0]["bytes"].as_u64().unwrap()));
    // The model was asked for the factor and the model name of the spec; and the picture was given to the child as a file.
    assert!(r.fakes.log("model.log")[0].contains(" -s 2 "), "{:?}", r.fakes.log("model.log"));
    assert_eq!(temp_files(&r), 0, "nothing of the work stays on the disk");
    // The job goes with what it made.
    assert_eq!(r.env.delete(&token, &format!("/v1/jobs/{id}")).await.status, StatusCode::OK);
    assert_eq!(r.env.get(&token, "/v1/files").await.json()["data"].as_array().unwrap().len(), 1, "the upload only");
}

#[tokio::test]
async fn the_factor_is_the_models_and_the_default_model_is_the_first() {
    let r = plain().await;
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "photo.png", &picture(8, 6)).await;
    let by_default = start(&r, &token, json!({"kind": "upscale", "input": {"file_id": file}, "model": "upscale"})).await;
    assert_eq!(by_default.status, StatusCode::ACCEPTED, "{}", by_default.text());
    let done = until(&r, &token, by_default.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(done["outputs"][0]["name"], "photo-x2.png", "the first model is the 2x one");
    let four = start(&r, &token, upscale(&file, X4)).await;
    let done = until(&r, &token, four.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(done["outputs"][0]["name"], "photo-x4.png");
    let content = r.env.get(&token, &format!("/v1/files/{}/content", done["outputs"][0]["file_id"].as_str().unwrap())).await;
    assert_eq!(sides_of(&content.body), (32, 24));
}

#[tokio::test]
async fn an_alpha_goes_back_on_the_result_and_the_job_is_done() {
    let r = rig(Child::Picture { width: 8, height: 6, alpha: true }, Model::Enlarges).await;
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "sprite.png", &picture(8, 6)).await;
    let id = start(&r, &token, upscale(&file, X2)).await.json()["id"].as_str().unwrap().to_string();
    assert_eq!(until(&r, &token, &id, &["done", "failed"]).await["state"], "done");
    assert_eq!(r.fakes.log("helper.log"), ["size", "prepare", "merge"], "the picture is looked at, prepared, and its alpha merged back");
}

/// The picture is the token's alone, and so is the job and what it made.
#[tokio::test]
async fn another_token_cannot_see_stop_read_or_use_a_job_of_a_picture() {
    let r = plain().await;
    let (mine, theirs) = (r.env.token("mine", WIDE_FILES), r.env.token("theirs", WIDE_FILES));
    let file = r.env.upload(&mine, "photo.png", &picture(8, 6)).await;
    let id = start(&r, &mine, upscale(&file, X2)).await.json()["id"].as_str().unwrap().to_string();
    let done = until(&r, &mine, &id, &["done"]).await;
    assert_eq!(r.env.get(&theirs, &format!("/v1/jobs/{id}")).await.code(), "job_not_found");
    assert_eq!(r.env.delete(&theirs, &format!("/v1/jobs/{id}")).await.code(), "job_not_found");
    assert_eq!(r.env.get(&theirs, "/v1/jobs").await.json()["data"], json!([]));
    let made = done["outputs"][0]["file_id"].as_str().unwrap();
    assert_eq!(r.env.get(&theirs, &format!("/v1/files/{made}/content")).await.code(), "file_not_found");
    let stolen = start(&r, &theirs, upscale(&file, X2)).await;
    assert_eq!((stolen.status, stolen.code().as_str()), (StatusCode::NOT_FOUND, "file_not_found"));
    let from_the_result = start(&r, &theirs, upscale(made, X2)).await;
    assert_eq!(from_the_result.code(), "file_not_found");
    assert_eq!(r.fakes.log("helper.log").len(), 2, "the other token's requests reached no child");
}

#[tokio::test]
async fn an_upscale_that_cannot_be_made_is_refused_with_a_code_before_it_waits() {
    let r = plain().await;
    let token = r.env.token("app", WIDE_FILES);
    let picture_id = r.env.upload(&token, "photo.png", &picture(8, 6)).await;
    let sound = r.env.upload(&token, "song.wav", &wav_bytes(24_000)).await;
    let ask = |headers: &'static [(&'static str, &'static str)], body: Value| {
        let (env, token) = (&r.env, token.clone());
        async move { env.post_json(&token, "/v1/jobs", headers, body).await }
    };
    for (headers, body, status, code) in [
        (&[][..], json!({"kind": "upscale"}), 400, "input_missing"),
        (&[], json!({"kind": "upscale", "input": {"file_id": sound}}), 415, "unsupported_media"),
        (&[], json!({"kind": "upscale", "input": {"file_id": picture_id}, "model": "elsewhere"}), 404, "model_not_found"),
        (&[], upscale(&picture_id, "xinntao/Nothing"), 400, "unknown_upscale_model"),
        (&[], json!({"kind": "upscale", "input": {"file_id": picture_id}, "params": {"scale": 2}}), 400, "invalid_params"),
        (&[], json!({"kind": "upscale", "input": {"file_id": picture_id}, "priority": "batch"}), 400, "batch_not_supported"),
        (&[("x-ai-priority", "batch")], json!({"kind": "upscale", "input": {"file_id": picture_id}}), 400, "batch_not_supported"),
        (&[("x-ai-window", "win_1")], json!({"kind": "upscale", "input": {"file_id": picture_id}}), 400, "window_not_supported"),
        (&[], json!({"kind": "upscale", "input": {"file_id": picture_id}, "priority": "now"}), 400, "invalid_priority"),
    ] {
        let answer = ask(headers, body.clone()).await;
        assert_eq!((answer.status.as_u16(), answer.code().as_str()), (status, code), "{body}");
    }
    assert!(r.fakes.log("model.log").is_empty() && r.fakes.log("helper.log").is_empty(), "nothing was run for any of them");
    // The token's policy has to name the service.
    let without = r.env.token("without", r#"{"models": ["*"], "services": ["separation"], "files_bytes": 1000000}"#);
    let own = r.env.upload(&without, "photo.png", &picture(8, 6)).await;
    assert_eq!(start(&r, &without, upscale(&own, X2)).await.code(), "service_not_allowed");
    let bare = r.env.token("bare", r#"{"models": ["*"], "services": ["upscale"]}"#);
    assert_eq!(start(&r, &bare, upscale(&own, X2)).await.code(), "files_not_allowed");
}

#[tokio::test]
async fn a_picture_that_is_too_large_or_not_one_is_a_400_and_a_machine_without_the_upscaler_a_503() {
    let large = rig(Child::Picture { width: 6000, height: 5000, alpha: false }, Model::Enlarges).await;
    let token = large.env.token("app", WIDE_FILES);
    let file = large.env.upload(&token, "huge.png", &picture(8, 6)).await;
    let refused = start(&large, &token, upscale(&file, X2)).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "image_too_large"), "30 million pixels is past the 24 million");
    assert!(large.fakes.log("model.log").is_empty());

    let broken = rig(Child::Says("unreadable"), Model::Enlarges).await;
    let token = broken.env.token("app", WIDE_FILES);
    let file = broken.env.upload(&token, "broken.png", &picture(8, 6)).await;
    assert_eq!(start(&broken, &token, upscale(&file, X2)).await.code(), "unreadable_image");
    let failing = rig(Child::Says("failed"), Model::Enlarges).await;
    let token = failing.env.token("app", WIDE_FILES);
    let file = failing.env.upload(&token, "a.png", &picture(8, 6)).await;
    let answer = start(&failing, &token, upscale(&file, X2)).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_down"), "a child that cannot run is the machine's, not the picture's");

    // No program on this machine: the answer is the one a row that is down gives, and nothing is queued.
    let bare = Env::new(json!([]));
    let token = bare.token("app", WIDE_FILES);
    let file = bare.upload(&token, "photo.png", &picture(8, 6)).await;
    let answer = bare.post_json(&token, "/v1/jobs", &[], upscale(&file, X2)).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_down"));
    assert_eq!(bare.get(&token, "/v1/jobs").await.json()["data"], json!([]));
}

#[tokio::test]
async fn the_model_failing_or_lying_fails_the_job_without_its_words_and_keeps_nothing() {
    for (model, code) in [(Model::Breaks, "engine_failed"), (Model::MakesJunk, "engine_failed"), (Model::MakesTooMuch, "engine_failed")] {
        let r = rig(Child::Picture { width: 8, height: 6, alpha: false }, model).await;
        let token = r.env.token("app", WIDE_FILES);
        let file = r.env.upload(&token, "photo.png", &picture(8, 6)).await;
        let id = start(&r, &token, upscale(&file, X2)).await.json()["id"].as_str().unwrap().to_string();
        let job = until(&r, &token, &id, &["done", "failed"]).await;
        assert_eq!((job["state"].as_str(), job["error"]["code"].as_str()), (Some("failed"), Some(code)), "{job}");
        assert!(!job.to_string().contains("invalid gpu device"));
        assert_eq!(job["outputs"], json!([]));
        assert_eq!(r.env.get(&token, "/v1/files").await.json()["data"].as_array().unwrap().len(), 1, "the upload only");
        assert_eq!(temp_files(&r), 0);
    }
}

#[tokio::test]
async fn a_result_that_does_not_fit_the_room_fails_the_job_with_files_full() {
    let r = plain().await;
    let upload = picture(8, 6);
    let token = r.env.token("small", &format!(r#"{{"models": ["*"], "services": ["upscale"], "files_bytes": {}, "files_ttl_seconds": 60}}"#, upload.len() + 10));
    let file = r.env.upload(&token, "photo.png", &upload).await;
    let id = start(&r, &token, upscale(&file, X4)).await.json()["id"].as_str().unwrap().to_string();
    let job = until(&r, &token, &id, &["done", "failed"]).await;
    assert_eq!((job["state"].as_str(), job["error"]["code"].as_str()), (Some("failed"), Some("files_full")), "{job}");
    assert_eq!(temp_files(&r), 0);
}

/// The upscaler's slot is one: a second job waits for the first and is not refused.
#[tokio::test]
async fn a_second_upscale_waits_for_the_first_and_both_can_be_deleted() {
    let r = rig(Child::Picture { width: 8, height: 6, alpha: false }, Model::Hangs).await;
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "photo.png", &picture(8, 6)).await;
    let first = start(&r, &token, upscale(&file, X2)).await.json()["id"].as_str().unwrap().to_string();
    model_started(&r, 1).await;
    let second = start(&r, &token, upscale(&file, X2)).await.json()["id"].as_str().unwrap().to_string();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.fakes.log("model.log").len(), 1, "the model has the first only");
    let waiting = r.env.get(&token, &format!("/v1/jobs/{second}")).await.json();
    assert_eq!((waiting["state"].as_str(), waiting["stage"].as_str()), (Some("queued"), Some("queued")), "the second waits at the router");
    // The first, deleted, gives its place, and the second takes it.
    assert_eq!(r.env.delete(&token, &format!("/v1/jobs/{first}")).await.status, StatusCode::OK);
    for _ in 0..400 {
        if r.fakes.log("model.log").len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(r.fakes.log("model.log").len(), 2, "the second reached the model");
    assert_eq!(r.env.delete(&token, &format!("/v1/jobs/{second}")).await.status, StatusCode::OK);
    settled(&r).await;
    for _ in 0..100 {
        if !r.fakes.model_alive() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!r.fakes.model_alive(), "the model does not go on with the GPU for nobody");
    assert_eq!(r.env.get(&token, "/v1/files").await.json()["data"].as_array().unwrap().len(), 1, "the upload only");
    assert_eq!(temp_files(&r), 0);
}

/// A token's own places are counted for this job like for any: one running, a second is a 429.
#[tokio::test]
async fn an_upscale_counts_against_the_tokens_running_jobs() {
    let r = rig(Child::Picture { width: 8, height: 6, alpha: false }, Model::Hangs).await;
    let token = r.env.token("app", r#"{"models": ["*"], "services": ["upscale"], "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}, "rate_per_minute": 1000, "files_bytes": 104857600, "files_ttl_seconds": 3600}"#);
    let file = r.env.upload(&token, "photo.png", &picture(8, 6)).await;
    let id = start(&r, &token, upscale(&file, X2)).await.json()["id"].as_str().unwrap().to_string();
    let refused = start(&r, &token, upscale(&file, X2)).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "too_many_running"));
    r.env.delete(&token, &format!("/v1/jobs/{id}")).await;
    // The job's task gives its place back when it has seen the cancel (the delete took it out of the running ones at once).
    let mut again = start(&r, &token, upscale(&file, X2)).await;
    for _ in 0..200 {
        if again.status != StatusCode::TOO_MANY_REQUESTS {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        again = start(&r, &token, upscale(&file, X2)).await;
    }
    assert_eq!(again.status, StatusCode::ACCEPTED, "the place is free again: {}", again.text());
    r.env.delete(&token, &format!("/v1/jobs/{}", again.json()["id"].as_str().unwrap())).await;
    settled(&r).await;
}

/// The model is a use of the machine's GPU group like any: another model of the
/// group waits while it runs, and goes on when it is over.
#[tokio::test]
async fn the_upscaler_is_a_use_of_the_group_and_another_model_waits_for_it() {
    let r = rig(Child::Picture { width: 8, height: 6, alpha: false }, Model::Hangs).await;
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "photo.png", &picture(8, 6)).await;
    let song = r.env.upload(&token, "song.wav", &wav_bytes(24_000)).await;
    let upscaling = start(&r, &token, upscale(&file, X2)).await.json()["id"].as_str().unwrap().to_string();
    model_started(&r, 1).await;
    let held = r.env.state.serving.gpu.snapshot();
    let group = held.iter().find(|group| group.group == "g1").expect("the group of the machine's service");
    assert_eq!(group.models.iter().map(|model| (model.service.as_str(), model.model.as_str(), model.users)).collect::<Vec<_>>(), [("upscaler", "", 1)], "a use of the model `upscaler` of the group the separator's row is in");
    // A separation on the same group waits behind it, and the engine is not asked.
    let separating = start(&r, &token, json!({"kind": "separation", "input": {"file_id": song}, "model": "sep"})).await.json()["id"].as_str().unwrap().to_string();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(r.engine.requests("separate"), 0, "the separator's model does not go on the group while the upscaler is in use");
    assert_eq!(r.env.get(&token, &format!("/v1/jobs/{separating}")).await.json()["state"], "queued");
    r.env.delete(&token, &format!("/v1/jobs/{upscaling}")).await;
    assert_eq!(until(&r, &token, &separating, &["done", "failed"]).await["state"], "done", "it goes on when the upscaler lets go");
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
    let file = r.env.upload(&token, "photo.png", &picture(12, 9)).await;
    let id = start(&r, &token, upscale(&file, X4)).await.json()["id"].as_str().unwrap().to_string();
    let done = until(&r, &token, &id, &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    let content = r.env.get(&token, &format!("/v1/files/{}/content", done["outputs"][0]["file_id"].as_str().unwrap())).await;
    assert_eq!((sides_of(&content.body), color_type_of(&content.body)), ((48, 36), 2));
    // And what is not a picture is a 400 from the real child at the door.
    let junk = r.env.upload(&token, "junk.png", &[&picture(8, 6)[..24], &[0u8; 40]].concat()).await;
    let refused = start(&r, &token, upscale(&junk, X2)).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text());
    assert_eq!(temp_files(&r), 0);
}
