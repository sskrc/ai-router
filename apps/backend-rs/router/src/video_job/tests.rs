//! The job `video` over HTTP against the mock of HyperFlow: what it asks of the engine, what it keeps, and
//! what it does not believe. The video goes through the real ffprobe of the host, as the router runs it.

use crate::liveness::{probe, Probes, Reach};
use crate::testing::{Env, WIDE_FILES};
use ai_router_core::ai_service_client::mock::png_bytes;
use ai_router_core::ai_service_client::mock_hyperflow::{webm_bytes, HyperflowBehavior, MockHyperflow, Output, UrlShape};
use axum::http::StatusCode;
use base64::Engine;
use serde_json::{json, Value};
use std::time::Duration;

const KEY: &str = "a-key-of-sixteen-chars";

struct Rig {
    env: Env,
    video: MockHyperflow,
    elsewhere: MockHyperflow,
}

async fn rig() -> Rig {
    rig_with(|_| {}).await
}

/// A rig on a machine where the picture child is not installed.
async fn rig_without_the_picture_child() -> Rig {
    rig_with(|serving| {
        let config = crate::config::UpscaleConfig { helper: Some("/nonexistent/ai_router_image".into()), ..Default::default() };
        serving.upscale = crate::upscale::Upscaler::from_config(&config);
    })
    .await
}

async fn rig_with(configure: impl FnOnce(&mut crate::completion::Serving)) -> Rig {
    let (video, elsewhere) = (MockHyperflow::start_keyed(KEY).await, MockHyperflow::start_keyed("not-the-rows-key").await);
    let env = Env::configured(json!([{"service": "hyperflow", "url": video.url, "id": "video", "group": "g1", "api_key": KEY, "max_duration": 5, "license_note": "MiniMax H3 Community License"}]), configure);
    video.set(HyperflowBehavior { polls_to_finish: 1, ..Default::default() });
    Rig { env, video, elsewhere }
}

fn wide() -> String {
    WIDE_FILES.replace("\"services\": [", "\"services\": [\"video-gen\", ")
}

fn fox() -> Value {
    json!({"kind": "video", "params": {"prompt": "a red fox in the snow"}})
}

async fn until(r: &Rig, token: &str, id: &str, states: &[&str]) -> Value {
    for _ in 0..800 {
        let job = r.env.get(token, &format!("/v1/jobs/{id}")).await.json();
        if states.contains(&job["state"].as_str().unwrap_or_default()) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the job {id} never reached {states:?}");
}

async fn start(r: &Rig, token: &str, body: Value) -> String {
    let started = r.env.post_json(token, "/v1/jobs", &[], body).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
    started.json()["id"].as_str().unwrap().to_string()
}

fn temp_files(r: &Rig) -> usize {
    std::fs::read_dir(r.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0)
}

/// A clip is made, and kept as a video file of the token's; the engine is asked as the row's key says.
#[tokio::test]
async fn a_clip_is_made_and_kept_as_a_video_file_of_the_token() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let id = start(&r, &token, json!({"kind": "video", "params": {"prompt": " a red fox in the snow ", "steps": 6, "frames": 73, "res": "704x384", "seed": 12}})).await;
    let done = until(&r, &token, &id, &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["warnings"], json!([]));
    let outputs = done["outputs"].as_array().unwrap();
    assert_eq!(outputs.len(), 1);
    let output = &outputs[0];
    assert_eq!((output["name"].as_str(), output["mime_type"].as_str(), output["bytes"].as_u64()), (Some("video.webm"), Some("video/webm"), Some(webm_bytes().len() as u64)));
    let file = r.env.get(&token, &format!("/v1/files/{}", output["file_id"].as_str().unwrap())).await.json();
    assert_eq!(file["kind"], "video");
    let content = r.env.get(&token, &format!("/v1/files/{}/content", output["file_id"].as_str().unwrap())).await;
    assert_eq!(content.body, webm_bytes());
    assert_eq!(r.video.last_body("create").unwrap(), json!({"prompt": "a red fox in the snow", "mode": "t2v", "steps": 6, "frames": 73, "res": "704x384", "seed": 12}));
    let keys = r.video.keys_seen();
    assert!(!keys.is_empty() && keys.iter().all(|key| key.as_deref() == Some(KEY)) && !r.video.bearer_seen());
    assert_eq!((r.elsewhere.requests("create"), r.elsewhere.requests("out"), r.elsewhere.requests("unauthorized")), (0, 0, 0));
    assert_eq!(temp_files(&r), 0, "nothing of the job is left in the store's temporary directory");
}

/// A picture makes the job `i2v`, and goes to the engine as a picture the router made.
#[tokio::test]
async fn a_first_picture_is_sent_as_a_picture() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let picture = r.env.upload(&token, "fox.png", &png_bytes(64, 48)).await;
    let id = start(&r, &token, json!({"kind": "video", "input": {"file_id": picture}, "params": {"prompt": "it turns its head"}})).await;
    let done = until(&r, &token, &id, &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    let body = r.video.last_body("create").unwrap();
    assert_eq!(body["mode"], "i2v");
    let sent = base64::engine::general_purpose::STANDARD.decode(body["first"].as_str().unwrap()).unwrap();
    assert!(sent.starts_with(&[0xFF, 0xD8, 0xFF]) || sent.starts_with(b"\x89PNG"), "a picture, whatever the child made of it");
}

/// Without the picture child a PNG within the limits goes to the engine as it is.
#[tokio::test]
async fn without_the_picture_child_a_png_goes_as_it_is() {
    let r = rig_without_the_picture_child().await;
    let token = r.env.token("app", &wide());
    let png = png_bytes(64, 48);
    let picture = r.env.upload(&token, "fox.png", &png).await;
    let id = start(&r, &token, json!({"kind": "video", "input": {"file_id": picture}, "params": {"prompt": "it turns its head"}})).await;
    assert_eq!(until(&r, &token, &id, &["done", "failed"]).await["state"], "done");
    let body = r.video.last_body("create").unwrap();
    assert_eq!(base64::engine::general_purpose::STANDARD.decode(body["first"].as_str().unwrap()).unwrap(), png);
}

/// What the engine cannot take is a 400 with a code before anything is sent, and the engine is never named.
#[tokio::test]
async fn what_the_engine_cannot_take_is_refused_before_it_is_asked() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let long = "x".repeat(2001);
    for (params, code) in [
        (json!({}), "invalid_params"),
        (json!({"prompt": "a", "mode": "flf2v"}), "invalid_params"),
        (json!({"prompt": 3}), "invalid_params"),
        (json!({"prompt": "a", "steps": "4"}), "invalid_params"),
        (json!({"prompt": "   "}), "invalid_prompt"),
        (json!({"prompt": long}), "invalid_prompt"),
        (json!({"prompt": "a", "steps": 5}), "invalid_steps"),
        (json!({"prompt": "a", "frames": 57}), "invalid_frames"),
        (json!({"prompt": "a", "frames": 124}), "invalid_frames"),
        (json!({"prompt": "a", "res": "100x100"}), "invalid_res"),
        (json!({"prompt": "a", "seed": 2147483648u64}), "invalid_seed"),
        (json!({"prompt": "a", "seed": -1}), "invalid_params"),
    ] {
        let refused = r.env.post_json(&token, "/v1/jobs", &[], json!({"kind": "video", "params": params})).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, code), "{params}");
    }
    let named = r.env.post_json(&token, "/v1/jobs", &[], json!({"kind": "video", "engine": "hyperflow", "params": {"prompt": "a"}})).await;
    assert_eq!((named.status, named.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_engine"));
    assert_eq!((r.video.requests("create"), r.env.get(&token, "/v1/jobs").await.json()["data"].as_array().unwrap().len()), (0, 0));
}

/// A picture's sides are read from its header, without decoding it.
#[test]
fn a_pictures_sides_are_read_from_its_header() {
    use super::picture_size;
    assert_eq!(picture_size(&png_bytes(64, 48)), Some((64, 48)));
    let jpeg = |segments: &[&[u8]], height: u16, width: u16| {
        let mut bytes = vec![0xFF, 0xD8];
        for segment in segments {
            bytes.extend_from_slice(&[0xFF, 0xE1]);
            bytes.extend_from_slice(&((segment.len() + 2) as u16).to_be_bytes());
            bytes.extend_from_slice(segment);
        }
        bytes.extend_from_slice(&[0xFF, 0xC0, 0, 17, 8]);
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        bytes
    };
    assert_eq!(picture_size(&jpeg(&[], 480, 640)), Some((640, 480)));
    assert_eq!(picture_size(&jpeg(&[&[7; 500], &[1; 30]], 4000, 6000)), Some((6000, 4000)), "after the segments in front of it");
    assert_eq!(picture_size(&jpeg(&[], 0, 640)), None);
    assert_eq!(picture_size(&jpeg(&[], 480, 640)[..8]), None, "cut");
    assert_eq!(picture_size(&png_bytes(64, 48)[..20]), None, "cut");
    assert_eq!(picture_size(b"GIF89a\x01\x00\x01\x00"), None);
    assert_eq!(picture_size(&[]), None);
    assert_eq!(picture_size(&[0xFF, 0xD8, 0xFF, 0xFF, 0xFF, 0xFF]), None, "markers that never end do not loop");
}

/// Where the picture child is not installed, a first picture that cannot be sent is a 400 when the job is
/// asked for, not a failure after the queue: another form, too many pixels, too many bytes.
#[tokio::test]
async fn a_first_picture_that_cannot_be_sent_is_refused_when_asked() {
    let r = rig_without_the_picture_child().await;
    assert!(!r.env.state.serving.upscale.pictures_offered());
    let token = r.env.token("app", &wide());
    let mut huge = png_bytes(64, 48);
    huge[16..20].copy_from_slice(&10_000u32.to_be_bytes());
    huge[20..24].copy_from_slice(&10_000u32.to_be_bytes());
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&[1, 0, 1, 0, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, 0x3B]);
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8];
    jpeg.extend_from_slice(&6000u16.to_be_bytes());
    jpeg.extend_from_slice(&6000u16.to_be_bytes());
    jpeg.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    let mut cut = png_bytes(64, 48);
    cut.truncate(20);
    for (name, bytes, code) in [("big.png", huge, "image_too_large"), ("a.gif", gif, "unsupported_image"), ("big.jpg", jpeg, "image_too_large"), ("cut.png", cut, "unreadable_image")] {
        let picture = r.env.upload(&token, name, &bytes).await;
        let refused = r.env.post_json(&token, "/v1/jobs", &[], json!({"kind": "video", "input": {"file_id": picture}, "params": {"prompt": "it moves"}})).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, code), "{name}");
    }
    assert_eq!((r.video.requests("create"), r.env.get(&token, "/v1/jobs").await.json()["data"].as_array().unwrap().len()), (0, 0));
}

async fn failed_with(r: &Rig, token: &str, code: &str) -> Value {
    let id = start(r, token, fox()).await;
    let over = until(r, token, &id, &["done", "failed"]).await;
    assert_eq!((over["state"].as_str(), over["error"]["code"].as_str(), over["outputs"].clone()), (Some("failed"), Some(code), json!([])), "{over}");
    assert_eq!(temp_files(r), 0);
    over
}

/// The engine says it failed: the job fails `engine_failed`, and the engine's words are not the caller's.
#[tokio::test]
async fn a_job_the_engine_fails_is_engine_failed() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    r.video.set(HyperflowBehavior { polls_to_finish: 1, fail_with: Some("CUDA out of memory at 127.0.0.1".to_string()), ..Default::default() });
    let over = failed_with(&r, &token, "engine_failed").await;
    assert!(!over.to_string().contains("CUDA"), "{over}");
}

/// The engine's `code: out_of_memory` is the job's `out_of_memory` (as a mesh's 507); another code, or none, is `engine_failed`.
#[tokio::test]
async fn a_job_the_engine_ran_out_of_memory_for_says_so() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    for (code, expected) in [(Some("out_of_memory"), "out_of_memory"), (Some("timeout"), "engine_failed"), (Some("invalid_input"), "engine_failed"), (None, "engine_failed")] {
        r.video.set(HyperflowBehavior { polls_to_finish: 1, fail_with: Some("sd-cli: failed to allocate at 127.0.0.1".to_string()), fail_code: code.map(str::to_string), ..Default::default() });
        let over = failed_with(&r, &token, expected).await;
        assert!(!over.to_string().contains("sd-cli") && !over.to_string().contains("127.0.0.1"), "the engine's words are not the caller's: {over}");
    }
}

/// A clip that is taken is let go by the engine (`DELETE`); an engine that cannot, or fails it, makes the clip all the same.
#[tokio::test]
async fn a_taken_clip_is_let_go_and_an_engine_that_cannot_is_no_failure() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    for (behavior, deleted) in [
        (HyperflowBehavior { polls_to_finish: 1, ..Default::default() }, 1),
        (HyperflowBehavior { polls_to_finish: 1, no_delete: true, ..Default::default() }, 0),
        (HyperflowBehavior { polls_to_finish: 1, delete_fails: true, ..Default::default() }, 0),
    ] {
        let before = r.video.deleted_jobs();
        r.video.set(behavior);
        let id = start(&r, &token, fox()).await;
        let done = until(&r, &token, &id, &["done", "failed"]).await;
        assert_eq!(done["state"], "done", "{done}");
        assert_eq!(r.video.deleted_jobs() - before, deleted);
    }
}

/// An output the engine puts elsewhere is not fetched (SSRF); nor one that is not a WebM, is cut, or is a WebM
/// in its header only.
#[tokio::test]
async fn an_output_that_is_elsewhere_or_not_a_video_is_not_kept() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    for said in [format!("{}/out/abc.webm", r.elsewhere.url), "/out/../api/status".to_string(), "/out/another-job.webm".to_string()] {
        r.video.set(HyperflowBehavior { polls_to_finish: 1, url: UrlShape::Said(said.clone()), ..Default::default() });
        failed_with(&r, &token, "engine_failed").await;
        assert_eq!(r.video.requests("out"), 0, "{said}");
    }
    r.video.set(HyperflowBehavior { polls_to_finish: 1, output: Output::Redirect(format!("{}/out/abc.webm", r.elsewhere.url)), ..Default::default() });
    failed_with(&r, &token, "engine_failed").await;
    assert_eq!((r.elsewhere.requests("out"), r.elsewhere.requests("other"), r.elsewhere.keys_seen().len()), (0, 0, 0), "nothing was sent where the engine pointed");
    for output in [Output::NotWebm, Output::BrokenWebm, Output::Cut, Output::ClaimsHuge, Output::NoLength] {
        r.video.set(HyperflowBehavior { polls_to_finish: 1, output: output.clone(), ..Default::default() });
        failed_with(&r, &token, "engine_failed").await;
        assert!(r.video.requests("out") > 0, "{output:?}");
    }
    assert_eq!(r.env.get(&token, "/v1/files").await.json()["data"].as_array().map(Vec::len).unwrap_or(0), 0, "no file of a refused video is kept");
}

/// A start whose answer is lost is not sent twice; the job the engine made is stopped, and ours fails.
#[tokio::test]
async fn a_start_whose_answer_is_lost_leaves_no_job_on_the_engine() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    r.video.set(HyperflowBehavior { polls_to_finish: 1, lose_answers: 1, ..Default::default() });
    failed_with(&r, &token, "engine_failed").await;
    assert_eq!((r.video.requests("create"), r.video.jobs(), r.video.cancelled_jobs(), r.video.running_jobs()), (1, 1, 1, 0));
}

/// A refusal that says nothing was made is tried again.
#[tokio::test]
async fn a_busy_engine_is_tried_again() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    r.video.set(HyperflowBehavior { polls_to_finish: 1, refuse: 1, refuse_status: 503, retry_after: Some("0".to_string()), ..Default::default() });
    let id = start(&r, &token, fox()).await;
    assert_eq!(until(&r, &token, &id, &["done", "failed"]).await["state"], "done");
    // One job was made, and it was let go of when its clip was taken.
    assert_eq!((r.video.requests("create"), r.video.jobs() + r.video.deleted_jobs()), (2, 1));
}

/// A deleted job stops the engine's, and the engine's turn is not given to the next job before it has stopped.
#[tokio::test]
async fn a_deleted_job_stops_the_engines_before_the_next_takes_the_device() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    r.video.set(HyperflowBehavior { polls_to_finish: 100_000, ..Default::default() });
    let (first, second) = (start(&r, &token, fox()).await, start(&r, &token, fox()).await);
    for _ in 0..400 {
        if r.video.requests("job") > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!((r.video.jobs(), r.video.running_jobs()), (1, 1), "the second job waits for the row; the engine has one");
    assert_eq!(until(&r, &token, &second, &["queued", "running", "failed"]).await["state"], "queued");
    assert_eq!(r.env.delete(&token, &format!("/v1/jobs/{first}")).await.status, StatusCode::OK);
    for _ in 0..800 {
        if r.video.jobs() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(r.video.jobs(), 2, "the second job took the device");
    assert_eq!(r.video.cancelled_jobs(), 1, "and the first was stopped on the engine before");
    assert_eq!(r.env.get(&token, &format!("/v1/jobs/{first}")).await.status, StatusCode::NOT_FOUND);
    assert_eq!(r.env.delete(&token, &format!("/v1/jobs/{second}")).await.status, StatusCode::OK);
    for _ in 0..800 {
        if r.video.running_jobs() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(r.video.running_jobs(), 0);
    assert_eq!(temp_files(&r), 0);
}

/// The row is probed in HyperFlow's words with its key: up while it answers, down (and why) when its
/// key is refused; the engine is never sent the protocols' `/api/ai/status`.
#[tokio::test]
async fn the_row_is_probed_with_its_key_and_asked_what_it_does() {
    let r = rig().await;
    let clients = ai_router_core::http::Clients::new().unwrap();
    let probes = Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: None };
    let row = crate::endpoints::load(&r.env.db).unwrap().into_iter().next().unwrap();
    let health = probe(&probes, &row).await;
    assert_eq!((health.state, health.busy, health.loaded), (Reach::Up, Some(false), Some(false)), "{:?}", health.error);
    let wrong = ai_router_core::config::AiEndpoint { api_key: Some("another-key-of-sixteen".to_string()), ..row.clone() };
    let health = probe(&probes, &wrong).await;
    assert_eq!(health.state, Reach::Down);
    assert!(health.error.as_deref().is_some_and(|error| error.contains("401")), "{:?}", health.error);
    assert_eq!(r.video.requests("other"), 0);
}
