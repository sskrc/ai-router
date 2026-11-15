//! The skeleton of the three backends of new-backends-2026-11-15.md (step P0a):
//! what is settled before the steps that fill them (T1, M1, V1) are written. The
//! job kinds `video` and `mesh` are admitted by their input and policy, and fail
//! `engine_failed` until their steps; `GET /v1/engines` says what the engines take;
//! the import refuses an engine of its own API at a public address; a row
//! of the wrapper is never given the protocols' `/api/ai/*` requests.

use crate::liveness::{probe, Probes, Reach};
use crate::testing::{Env, WIDE_FILES};
use ai_router_core::ai_service_client::mock::{png_bytes, wav_bytes};
use ai_router_core::ai_service_client::mock_hyperflow::MockHyperflow;
use ai_router_core::ai_service_client::mock_triposr::MockTriposr;
use ai_router_core::ai_service_client::mock_tts_wrapper::MockTtsWrapper;
use ai_router_core::config::AiEndpoint;
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::time::Duration;

/// The policy of an app that may use every kind, the new ones too (`WIDE_FILES` lists them).
fn wide() -> String {
    WIDE_FILES.to_string()
}

struct Rig {
    env: Env,
    tts: MockTtsWrapper,
    mesh: MockTriposr,
    video: MockHyperflow,
}

async fn rig() -> Rig {
    let (tts, mesh, video) = (MockTtsWrapper::start().await, MockTriposr::start().await, MockHyperflow::start().await);
    let env = Env::new(json!([
        {"service": "tts-wrapper", "url": tts.url, "id": "voices", "group": "g1"},
        {"service": "triposr", "url": mesh.url, "id": "mesh", "group": "g2"},
        {"service": "hyperflow", "url": video.url, "id": "video", "group": "g3", "max_duration": 5, "license_note": "MiniMax H3 Community License"}
    ]));
    Rig { env, tts, mesh, video }
}

async fn until_over(r: &Rig, token: &str, id: &str) -> Value {
    for _ in 0..400 {
        let job = r.env.get(token, &format!("/v1/jobs/{id}")).await.json();
        if matches!(job["state"].as_str(), Some("done" | "failed")) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the job {id} never ended");
}

/// A `mesh` job needs a picture and a `video` job may have one; a sound is
/// neither's input; the job is admitted and, until its step is written, fails
/// `engine_failed` without a request to the engine.
#[tokio::test]
async fn the_new_jobs_are_admitted_by_their_input_and_fail_until_their_steps() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let picture = r.env.upload(&token, "face.png", &png_bytes(64, 64)).await;
    let sound = r.env.upload(&token, "song.wav", &wav_bytes(2_000)).await;
    let start = |body: Value| r.env.post_json(&token, "/v1/jobs", &[], body);

    let missing = start(json!({"kind": "mesh"})).await;
    assert_eq!((missing.status, missing.code().as_str()), (StatusCode::BAD_REQUEST, "input_missing"));
    for body in [json!({"kind": "mesh", "input": {"file_id": sound}}), json!({"kind": "video", "input": {"file_id": sound}, "params": {"prompt": "a fox"}})] {
        let wrong = start(body).await;
        assert_eq!((wrong.status, wrong.code().as_str()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media"), "a sound is neither's input");
    }
    for kind in ["video", "mesh"] {
        let named = start(json!({"kind": kind, "input": {"file_id": picture}, "engine": "music-gen"})).await;
        assert_eq!((named.status, named.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_engine"), "no family to name for {kind}");
    }
    assert_eq!(r.mesh.requests("/generate") + r.video.requests("/api/jobs"), 0);

    for body in [
        json!({"kind": "mesh", "input": {"file_id": picture}}),
        json!({"kind": "video", "params": {"prompt": "a fox in the snow"}}),
        json!({"kind": "video", "input": {"file_id": picture}, "params": {"prompt": "a fox"}}),
    ] {
        let kind = body["kind"].as_str().unwrap().to_string();
        let started = start(body).await;
        assert_eq!(started.status, StatusCode::ACCEPTED, "{kind}: {}", started.text());
        let job = started.json();
        assert_eq!((job["kind"].as_str(), job["state"].as_str()), (Some(kind.as_str()), Some("queued")));
        let over = until_over(&r, &token, job["id"].as_str().unwrap()).await;
        assert_eq!((over["state"].as_str(), over["error"]["code"].as_str(), over["outputs"].clone()), (Some("failed"), Some("engine_failed"), json!([])), "{kind}");
    }
    assert_eq!(r.mesh.requests("/generate") + r.video.requests("/api/jobs"), 0, "the skeleton sends the engines nothing");
    assert_eq!(r.env.get(&token, "/v1/jobs").await.json()["data"].as_array().unwrap().len(), 3);
}

/// A policy of an app that was given its kinds before the two new ones: `WIDE_FILES` without them.
fn without_the_new_kinds() -> String {
    let old = WIDE_FILES.replace("\"video-gen\", \"mesh-gen\", ", "");
    assert_ne!(old, WIDE_FILES, "WIDE_FILES lists the new kinds");
    old
}

/// The kinds are the token's to use or not, and a token that does not list them
/// has no job of them; where no row of the kind is, the job is not found.
#[tokio::test]
async fn a_job_of_a_new_kind_needs_the_kind_in_the_policy_and_a_row() {
    let r = rig().await;
    let narrow = r.env.token("old-app", &without_the_new_kinds());
    let picture = r.env.upload(&narrow, "face.png", &png_bytes(64, 64)).await;
    for body in [json!({"kind": "mesh", "input": {"file_id": picture}}), json!({"kind": "video", "params": {"prompt": "a fox"}})] {
        let refused = r.env.post_json(&narrow, "/v1/jobs", &[], body).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    let bare = Env::new(json!([{"service": "kokoro", "url": "http://127.0.0.1:9", "id": "v", "group": "g"}]));
    let token = bare.token("app", &wide());
    let picture = bare.upload(&token, "face.png", &png_bytes(64, 64)).await;
    let none = bare.post_json(&token, "/v1/jobs", &[], json!({"kind": "mesh", "input": {"file_id": picture}})).await;
    assert_eq!((none.status, none.code().as_str()), (StatusCode::NOT_FOUND, "model_not_found"));
}

/// What `GET /v1/engines` says of the two kinds: the documented lists, cut by
/// the longest clip the rows allow, and every list empty where no engine answers.
#[tokio::test]
async fn the_engines_answer_for_video_and_mesh_from_their_documented_values() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    r.env.learn().await;
    let answer = r.env.get(&token, "/v1/engines").await.json();
    assert_eq!(answer["mesh-gen"], json!({"formats": ["glb", "obj"], "min_mc_resolution": 32, "max_mc_resolution": 320}));
    assert_eq!(
        answer["video-gen"],
        json!({"modes": ["t2v", "i2v"], "steps": [4, 6], "frames": [56, 73, 90, 107],
               "resolutions": ["640x352", "704x384", "864x480", "1056x576", "1344x768"], "fps": 24, "max_seconds": 5, "max_prompt_chars": 2000}),
        "the row's 5 seconds leave out the 124 frames"
    );
    let text = answer.to_string();
    for secret in ["127.0.0.1", "\"group\"", "api_key", "MiniMax", "g3"] {
        assert!(!text.contains(secret), "{secret} is in the answer: {text}");
    }
    // The old token has neither entry; a token with them, and no engine that answered, has them empty.
    let narrow = r.env.token("old-app", &without_the_new_kinds());
    let old = r.env.get(&narrow, "/v1/engines").await.json();
    assert!(old.get("video-gen").is_none() && old.get("mesh-gen").is_none());
    let unlearned = Env::new(json!([{"service": "triposr", "url": "http://127.0.0.1:9", "id": "mesh", "group": "g"}, {"service": "hyperflow", "url": "http://127.0.0.1:9", "id": "video", "group": "g2"}]));
    let token = unlearned.token("app", &wide());
    let empty = unlearned.get(&token, "/v1/engines").await.json();
    assert_eq!(empty["mesh-gen"], json!({"formats": [], "min_mc_resolution": 0, "max_mc_resolution": 0}));
    assert_eq!(empty["video-gen"]["frames"], json!([]));
    assert_eq!(empty["video-gen"]["max_seconds"], 0);
}

/// An import with an engine of its own API at a public address (with a key or not) is
/// refused whole, by the row's URL, whatever the table else holds; private addresses
/// are taken, and a row of another service is not asked.
#[test]
fn an_import_refuses_an_engine_of_its_own_api_at_a_public_address() {
    for service in ["tts-wrapper", "triposr", "hyperflow"] {
        for url in ["http://8.8.8.8:8000", "https://engine.example.com", "http://[2606:4700::1111]:8000"] {
            for key in [None, Some("a-key")] {
                let table = json!([
                    {"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "group": "gpu1"},
                    {"service": service, "url": url, "group": "remote1", "api_key": key}
                ]);
                let refused = crate::endpoints::parse(&table.to_string()).expect_err(&format!("{service} at {url} was taken"));
                let said = refused.to_string();
                assert!(said.contains("needs_private_address") && said.contains("ai_endpoints.1.url"), "{said}");
            }
        }
        for url in ["http://127.0.0.1:8000", "http://192.168.5.4:8000", "http://gpu-box.local:8000", "http://voice-box:50031/"] {
            let table = json!([{"service": service, "url": url, "group": "remote1", "api_key": "a-key"}]);
            let rows = crate::endpoints::parse(&table.to_string()).unwrap_or_else(|error| panic!("{service} at {url}: {error}"));
            assert_eq!(rows[0].api_key.as_deref(), Some("a-key"), "the engine's key is the row's");
        }
    }
    let hosted = json!([
        {"service": "openai", "url": "https://api.openai.com/v1", "model": "gpt", "group": "cloud"},
        {"service": "image-gen", "url": "https://engine.example.com", "group": "remote1"}
    ]);
    assert!(crate::endpoints::parse(&hosted.to_string()).is_ok(), "the rows of other services are not asked");
}

/// A row of an engine of its own API is probed in its own words, by its family,
/// not with the protocols' `GET /api/ai/status`; the skeletons say they are not
/// written, so the row is found down, and the engine is sent nothing.
#[tokio::test]
async fn a_row_of_its_own_api_is_probed_by_its_family() {
    let r = rig().await;
    let clients = ai_router_core::http::Clients::new(None).unwrap();
    let probes = Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: None };
    for service in ["tts-wrapper", "triposr", "hyperflow"] {
        let row = crate::endpoints::load(&r.env.db).unwrap().into_iter().find(|row| row.service == service).unwrap();
        let health = probe(&probes, &row).await;
        assert_eq!(health.state, Reach::Down, "{service}");
        assert!(health.error.as_deref().is_some_and(|error| error.contains("not written")), "{service}: {:?}", health.error);
    }
    for (mock_requests, path) in [(r.tts.requests("/api/ai/status"), "tts"), (r.mesh.requests("/api/ai/status"), "mesh"), (r.video.requests("/api/ai/status"), "video")] {
        assert_eq!(mock_requests, 0, "the protocols' status was asked of {path}");
    }
    // A row of another family is probed as before.
    let row = AiEndpoint::new("face", "http://127.0.0.1:9", "g");
    assert_eq!(probe(&probes, &row).await.state, Reach::Down);
}

/// A speech request that lands on a wrapper row is not spoken to it in the protocols'
/// words (`/api/ai/voices`, `/api/ai/speech`): the family picks the client, and
/// the skeleton's is not written, so the call fails as an upstream failure.
#[tokio::test]
async fn a_reading_by_the_wrapper_is_not_asked_in_the_protocols_words() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let answer = r.env.post_json(&token, "/v1/audio/speech", &[], json!({"input": "こんにちは", "model": "voices"})).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_GATEWAY, "upstream_error"), "{}", answer.text());
    assert_eq!(r.tts.requests("/api/ai/voices") + r.tts.requests("/api/ai/speech") + r.tts.requests("/api/ai/status"), 0);
}
