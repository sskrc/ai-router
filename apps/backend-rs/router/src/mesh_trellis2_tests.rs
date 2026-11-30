//! The job `mesh` over HTTP against the mock TRELLIS.2 (trellis2-mesh-2026-11-30.md): the
//! engine is sent the child's PNG with its transparency kept and the router's job id, the job
//! is followed with the engine's stages, its mesh taken and let go on the engine; the params
//! are the engine's own, the pipeline one it lists; a caller that names no engine is served by
//! the family of its params; and a job whose caller leaves is stopped on the engine and waited
//! for before it ends.

use crate::mesh_tests::{wide, Child, CHILD_MADE};
use crate::testing::{Answer, Env, JobAnswer};
use ai_router_core::ai_service_client::mock::png_bytes;
use ai_router_core::ai_service_client::mock_trellis2::{MockTrellis2, Trellis2Behavior};
use ai_router_core::ai_service_client::mock_triposr::{glb_bytes, obj_text, MockTriposr};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::time::Duration;

struct Rig {
    env: Env,
    mock: MockTrellis2,
    child: Child,
    token: String,
}

async fn rig() -> Rig {
    let mock = MockTrellis2::start_keyed("secret").await;
    let child = Child::making();
    let upscaler = child.upscaler.clone();
    let env = Env::configured(json!([{"service": "trellis2", "url": mock.url, "id": "trellis", "group": "g1", "api_key": "secret"}]), move |serving| serving.upscale = upscaler);
    let token = env.token("app", &wide());
    Rig { env, mock, child, token }
}

impl Rig {
    async fn start(&self, spec: Value) -> Answer {
        self.env.job(&self.token, spec, Some(("face.png", &png_bytes(64, 64)))).await
    }

    async fn started(&self, spec: Value) -> axum::response::Response {
        let response = self.env.job_stream(&self.token, spec, Some(("face.png", &png_bytes(64, 64)))).await;
        assert_eq!(response.status(), StatusCode::OK);
        response
    }

    async fn over(&self, response: axum::response::Response) -> (Value, JobAnswer) {
        let answer = Env::finish(response).await;
        let job = answer.job();
        (job.record(), job)
    }

    async fn settled(&self) {
        let temp = || std::fs::read_dir(self.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0);
        for _ in 0..400 {
            if self.env.state.jobs.running() == 0 && temp() == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("a job is still running or left a file");
    }
}

/// A glb and an obj: the engine is sent the child's picture (never the caller's bytes), its transparency
/// kept even when the engine is not to remove the background, the job's own id and the engine's fields;
/// the job tells the engine's stages, keeps the mesh and lets the engine's job go.
#[tokio::test]
async fn a_trellis2_mesh_is_made_from_the_childs_picture_with_its_transparency() {
    let r = rig().await;
    for (params, name, mime, expected) in [
        (json!({"pipeline": "1024_cascade", "seed": 9, "remove_background": false, "texture_format": "png"}), "mesh.glb", "model/gltf-binary", glb_bytes()),
        (json!({"format": "obj"}), "mesh.obj", "model/obj", obj_text().into_bytes()),
    ] {
        let (done, answer) = r.over(r.started(json!({"kind": "mesh", "params": params.clone()})).await).await;
        assert_eq!(done["state"], "done", "{done}");
        let outputs = done["outputs"].as_array().unwrap();
        assert_eq!((outputs[0]["name"].as_str(), outputs[0]["mime_type"].as_str()), (Some(name), Some(mime)), "{done}");
        assert_eq!(answer.files()[0].body, expected);
        let stages: Vec<String> = answer.events().iter().filter_map(|event| event["stage"].as_str().map(str::to_string)).collect();
        assert!(stages.iter().any(|stage| stage == "sparse_structure") && stages.iter().any(|stage| stage == "texture"), "{stages:?}");
        assert_eq!(r.mock.last_image().unwrap(), CHILD_MADE, "the engine is sent what the child made");
        let sent = r.mock.last_start().unwrap();
        assert!(sent["id"].as_str().is_some_and(|id| id.starts_with("job_")), "{sent}");
        for (field, default) in [("pipeline", json!("512")), ("remove_background", json!(true)), ("texture_format", json!("webp")), ("foreground_ratio", json!(1.0))] {
            assert_eq!(sent[field], params.get(field).cloned().unwrap_or(default), "{field}: {sent}");
        }
    }
    // No grey under the picture, whatever `remove_background` says.
    let copies = r.child.args_of("copy");
    assert!(copies.iter().all(|args| args.contains("--format png") && !args.contains("--matte")), "{copies:?}");
    // Both jobs were let go on the engine.
    assert_eq!(r.mock.deleted().len(), 2);
    r.settled().await;
}

/// TRELLIS.2's own params, inside what it documents and a pipeline it lists; TripoSR's `mc_resolution`
/// is not one of them. Nothing is waited for or sent.
#[tokio::test]
async fn params_the_engine_does_not_take_are_refused_before_the_job_waits() {
    let r = rig().await;
    for params in [json!({"mc_resolution": 256}), json!({"pipeline": "1536_cascade"}), json!({"tex_steps": 0}), json!({"texture_size": 300}), json!({"foreground_ratio": 1.5})] {
        let refused = r.start(json!({"kind": "mesh", "engine": "trellis2", "params": params.clone()})).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_params"), "{params}");
    }
    // An engine that does not say its pipelines has the documented two.
    r.mock.set(Trellis2Behavior { no_info: true, ..Trellis2Behavior::default() });
    let refused = r.start(json!({"kind": "mesh", "params": {"pipeline": "1024"}})).await;
    assert_eq!(refused.code(), "invalid_params");
    let taken = r.start(json!({"kind": "mesh", "params": {"pipeline": "1024_cascade"}})).await;
    assert_eq!(taken.job().record()["state"], "done");
    assert_eq!(r.mock.requests("create"), 1);
    r.settled().await;
}

/// The engine's failures: out of memory is `out_of_memory`, a picture it cannot use is `unreadable_image`.
#[tokio::test]
async fn a_failed_trellis2_job_says_why() {
    let r = rig().await;
    for (code, said) in [("out_of_memory", "out_of_memory"), ("invalid_input", "unreadable_image"), ("failed", "engine_failed")] {
        r.mock.set(Trellis2Behavior { polls_to_finish: 0, fail_code: Some(code.to_string()), ..Trellis2Behavior::default() });
        let (job, _) = r.over(r.started(json!({"kind": "mesh"})).await).await;
        assert_eq!((job["state"].as_str(), job["error"]["code"].as_str(), job["outputs"].clone()), (Some("failed"), Some(said), json!([])), "{code}: {job}");
    }
    r.settled().await;
}

/// A caller that goes away while the engine works has its job stopped on the engine, and the job is not over
/// (its turn is not let go) until the engine says it has stopped.
#[tokio::test]
async fn a_job_whose_caller_left_is_stopped_on_the_engine_before_it_ends() {
    let r = rig().await;
    r.mock.set(Trellis2Behavior { polls_to_finish: 10_000, stop_takes: 3, ..Trellis2Behavior::default() });
    let stream = r.started(json!({"kind": "mesh"})).await;
    for _ in 0..400 {
        if r.mock.running_jobs() == 1 && r.mock.requests("job") >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    drop(stream);
    r.settled().await;
    let ids = r.mock.job_ids();
    assert_eq!(ids.len(), 1);
    assert_eq!(r.mock.state_of(&ids[0]), Some("cancelled"), "stopped on the engine before the job ended");
    assert!(r.mock.requests("cancel") >= 1);
}

/// With both families in the table, a caller that names no engine is served by the family of its params: a
/// caller of before, who sends `mc_resolution`, keeps its TripoSR; TRELLIS.2's fields go to TRELLIS.2.
#[tokio::test]
async fn the_params_choose_the_family_when_no_engine_is_named() {
    let trellis = MockTrellis2::start().await;
    let triposr = MockTriposr::start().await;
    let child = Child::making();
    let upscaler = child.upscaler.clone();
    let env = Env::configured(
        json!([
            {"service": "trellis2", "url": trellis.url, "id": "trellis", "group": "g1"},
            {"service": "triposr", "url": triposr.url, "id": "tripo", "group": "g2"}
        ]),
        move |serving| serving.upscale = upscaler,
    );
    let token = env.token("app", &wide());
    let job = |spec: Value| {
        let (env, token) = (&env, &token);
        async move { env.job(token, spec, Some(("face.png", &png_bytes(64, 64)))).await.job().record() }
    };
    assert_eq!(job(json!({"kind": "mesh", "params": {"mc_resolution": 128}})).await["state"], "done");
    assert_eq!((triposr.requests("/generate"), trellis.requests("create")), (1, 0));
    assert_eq!(job(json!({"kind": "mesh", "params": {"pipeline": "512"}})).await["state"], "done");
    assert_eq!((triposr.requests("/generate"), trellis.requests("create")), (1, 1));
    assert_eq!(job(json!({"kind": "mesh", "engine": "trellis2"})).await["state"], "done");
    assert_eq!(job(json!({"kind": "mesh", "engine": "triposr"})).await["state"], "done");
    assert_eq!((triposr.requests("/generate"), trellis.requests("create")), (2, 2));
}

/// A job takes the model of its pipeline on the row's group, as large as the engine says a job of it is,
/// and once the engine says its models are off the GPU after the job, the model leaves the table: a `512`
/// job does not hold the room of a `1024_cascade` one, nor the group after it.
#[tokio::test]
async fn a_job_holds_the_room_of_its_pipeline_and_gives_it_back() {
    use ai_router_core::ai_service_client::mock_trellis2::{PEAK_1024_MB, PEAK_512_MB};
    let r = rig().await;
    let held = |r: &Rig| -> Vec<(String, Option<u64>)> {
        r.env.state.serving.gpu.loaded_models().into_iter().filter(|held| held.service == "trellis2").map(|held| (held.model, held.size)).collect()
    };
    for (pipeline, peak) in [("512", PEAK_512_MB), ("1024_cascade", PEAK_1024_MB)] {
        r.mock.set(Trellis2Behavior { polls_to_finish: 6, ..Trellis2Behavior::default() });
        let stream = r.started(json!({"kind": "mesh", "params": {"pipeline": pipeline}})).await;
        let mut seen = Vec::new();
        for _ in 0..400 {
            seen = held(&r);
            if !seen.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(seen, vec![(pipeline.to_string(), Some(peak * 1024 * 1024))], "{pipeline}");
        let (done, _) = r.over(stream).await;
        assert_eq!(done["state"], "done");
        r.settled().await;
        assert!(held(&r).is_empty(), "{pipeline}: the engine said its models are off the GPU, so the room is given back");
    }
}

/// `GET /v1/engines` says what a job on a TRELLIS.2 engine takes: its documented bounds and the pipelines
/// its `/api/info` lists; the TripoSR fields stay empty when no TripoSR answers.
#[tokio::test]
async fn the_engines_say_what_trellis2_takes() {
    let r = rig().await;
    r.env.learn().await;
    let answer = r.env.get(&r.token, "/v1/engines").await.json();
    assert_eq!(
        answer["mesh-gen"],
        json!({"formats": [], "min_mc_resolution": 0, "max_mc_resolution": 0, "trellis2": {
            "formats": ["glb", "obj"], "pipelines": ["512", "1024_cascade"], "min_steps": 1, "max_steps": 50, "min_guidance": 0.0, "max_guidance": 20.0,
            "min_decimation_target": 10000, "max_decimation_target": 2000000, "texture_sizes": [512, 1024, 2048, 4096], "texture_formats": ["webp", "png"],
            "min_foreground_ratio": 0.5, "max_foreground_ratio": 1.0}})
    );
}

/// With the group's memory known (`[groups.<group>] vram_mb`), another sized model of the group fits beside a `512`
/// job and not beside a `1024_cascade` one: the room a job takes is its pipeline's.
#[tokio::test]
async fn another_model_fits_beside_a_512_job_and_not_beside_a_1024_one() {
    use ai_router_core::arbiter::models::ModelKey;
    let r = rig().await;
    let gpu = r.env.state.serving.gpu;
    gpu.set_budget("g1", Some(16 * 1024 * 1024 * 1024), 0);
    let other = ModelKey::new("g1", "whisper", "");
    gpu.observe_size(&other, 8 * 1024 * 1024 * 1024);
    for (pipeline, fits) in [("512", true), ("1024_cascade", false)] {
        r.mock.set(Trellis2Behavior { polls_to_finish: 10, ..Trellis2Behavior::default() });
        let stream = r.started(json!({"kind": "mesh", "params": {"pipeline": pipeline}})).await;
        for _ in 0..400 {
            if gpu.loaded_models().iter().any(|held| held.service == "trellis2" && held.users > 0) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(gpu.fits_now(&other), fits, "{pipeline}");
        assert_eq!(r.over(stream).await.0["state"], "done");
        r.settled().await;
    }
}
