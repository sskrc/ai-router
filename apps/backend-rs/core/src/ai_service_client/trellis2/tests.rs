use super::*;
use crate::ai_service_client::mock_trellis2::{MockTrellis2, Output, Trellis2Behavior, UrlShape, PEAK_1024_MB, PEAK_512_MB};

fn request(id: &str) -> MeshJobRequest {
    MeshJobRequest {
        id: id.to_string(),
        format: MeshFormat::Glb,
        pipeline: "512".to_string(),
        seed: 7,
        ss_steps: STEPS_DEFAULT,
        shape_steps: STEPS_DEFAULT,
        tex_steps: STEPS_DEFAULT,
        ss_guidance: SS_GUIDANCE_DEFAULT,
        shape_guidance: SHAPE_GUIDANCE_DEFAULT,
        tex_guidance: TEX_GUIDANCE_DEFAULT,
        decimation_target: DECIMATION_DEFAULT,
        texture_size: TEXTURE_SIZE_DEFAULT,
        texture_format: TEXTURE_FORMAT_DEFAULT.to_string(),
        remesh: true,
        remove_background: true,
        foreground_ratio: FOREGROUND_RATIO_DEFAULT,
    }
}

fn soon() -> tokio::time::Instant {
    tokio::time::Instant::now() + Duration::from_secs(60)
}

/// A directory of the test's own, removed when dropped.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("ai-router-trellis2-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

/// The status says whether it works and whether its models hold the device, and no size; the info says
/// each pipeline and its peak, as an object or as a list; a body that names none is not believed.
#[tokio::test]
async fn the_status_and_the_info_are_read_as_documented() {
    let mock = MockTrellis2::start().await;
    let engine = Trellis2::new(reqwest::Client::new(), &mock.url, None);
    assert_eq!(engine.state(ASK_TIMEOUT).await.unwrap(), EngineState { busy: Some(false), loaded: Some(false), vram_bytes: None });
    mock.add_running("someone");
    assert_eq!(engine.state(ASK_TIMEOUT).await.unwrap(), EngineState { busy: Some(true), loaded: Some(true), vram_bytes: None });
    let info = engine.info(ASK_TIMEOUT).await.unwrap();
    assert_eq!(info.pipeline("512").unwrap().peak_vram_bytes, Some(PEAK_512_MB * 1024 * 1024));
    assert_eq!(info.pipeline("1024_cascade").unwrap().peak_vram_bytes, Some(PEAK_1024_MB * 1024 * 1024));
    let listed = Trellis2Info::read(&json!({"pipelines": [{"name": "512", "peak_vram_mb": 4000}, {"id": "1024"}, {"name": "../x"}, 3]})).unwrap();
    assert_eq!(listed.pipelines, vec![Pipeline { name: "512".into(), peak_vram_bytes: Some(4000 * 1024 * 1024) }, Pipeline { name: "1024".into(), peak_vram_bytes: None }]);
    let insane = Trellis2Info::read(&json!({"pipelines": {"512": {"measured_peak_vram_mb": -1}, "x y": {}}})).unwrap();
    assert_eq!(insane.pipelines, vec![Pipeline { name: "512".into(), peak_vram_bytes: None }]);
    for body in [json!({}), json!({"pipelines": {}}), json!({"pipelines": "512"})] {
        assert!(Trellis2Info::read(&body).is_err(), "{body}");
    }
    assert_eq!(Trellis2Info::documented().pipelines.iter().map(|pipeline| pipeline.name.as_str()).collect::<Vec<_>>(), PIPELINES_DOCUMENTED);
}

/// A job made, followed with its stages, its glb taken by its own path and checked, then let go on the engine.
#[tokio::test]
async fn a_job_is_made_followed_and_its_mesh_taken() {
    let mock = MockTrellis2::start_keyed("k1").await;
    let engine = Trellis2::new(reqwest::Client::new(), &mock.url, Some("k1"));
    let cancel = CancellationToken::new();
    engine.submit(&request("job_a"), PNG, &cancel, soon()).await.unwrap();
    let sent = mock.last_start().unwrap();
    assert_eq!((sent["id"].as_str(), sent["pipeline"].as_str(), sent["format"].as_str(), sent["foreground_ratio"].as_f64()), (Some("job_a"), Some("512"), Some("glb"), Some(1.0)));
    assert_eq!((sent["texture_format"].as_str(), sent["remesh"].as_bool(), sent["remove_background"].as_bool()), (Some("webp"), Some(true), Some(true)));
    let mut stages = Vec::new();
    let job = engine.await_job("job_a", &cancel, soon(), |job| stages.push(job.stage.clone().unwrap_or_default())).await.unwrap();
    assert_eq!(job.url.as_deref(), Some("/out/job_a.glb"));
    assert!(stages.contains(&"sparse_structure".to_string()) && stages.last().map(String::as_str) == Some("done"), "{stages:?}");
    let dir = Dir::new();
    let dest = dir.path().join("mesh.glb");
    let bytes = engine.fetch_output(&job, MeshFormat::Glb, &dest, MESH_MAX_BYTES, &cancel).await.unwrap();
    assert_eq!(bytes, std::fs::metadata(&dest).unwrap().len());
    assert!(engine.delete_job("job_a", ASK_TIMEOUT).await);
    assert_eq!((mock.deleted(), mock.requests("unauthorized")), (vec!["job_a".to_string()], 0));
}

/// A start whose answer is lost is sent again with the same id: the engine answers with the job it has, and
/// no second job is made. A full queue is waited out.
#[tokio::test]
async fn a_lost_answer_is_asked_again_by_the_same_id_and_a_full_queue_waited() {
    let mock = MockTrellis2::start().await;
    let engine = Trellis2::new(reqwest::Client::new(), &mock.url, None);
    mock.set(Trellis2Behavior { lose_answers: 2, ..Trellis2Behavior::default() });
    engine.submit(&request("job_b"), PNG, &CancellationToken::new(), soon()).await.unwrap();
    assert_eq!((mock.requests("create"), mock.jobs()), (3, 1));
    mock.set(Trellis2Behavior { refuse: 1, ..Trellis2Behavior::default() });
    engine.submit(&request("job_c"), PNG, &CancellationToken::new(), soon()).await.unwrap();
    assert_eq!((mock.requests("create"), mock.jobs()), (5, 2));
    // A refusal of the engine's (not a full queue) is an error, the line a refusal is read from.
    let mut bad = request("job_d");
    bad.ss_steps = 0;
    assert!(engine.submit(&bad, PNG, &CancellationToken::new(), soon()).await.is_err());
    assert_eq!(mock.requests("create"), 5, "a value it does not take is not sent");
}

/// A cancel stops the job on the engine and is not over until the engine says the job is: the
/// engine's `running` after the cancel is waited out.
#[tokio::test]
async fn a_cancel_waits_until_the_engine_has_stopped_the_job() {
    let mock = MockTrellis2::start().await;
    let engine = Trellis2::new(reqwest::Client::new(), &mock.url, None);
    mock.set(Trellis2Behavior { polls_to_finish: 1_000, stop_takes: 3, ..Trellis2Behavior::default() });
    let cancel = CancellationToken::new();
    engine.submit(&request("job_e"), PNG, &cancel, soon()).await.unwrap();
    let canceller = cancel.clone();
    let ended = engine.await_job("job_e", &cancel, soon(), move |job| {
        if job.state == JobState::Running {
            canceller.cancel();
        }
    });
    assert_eq!(ended.await, Err(JobEnd::Cancelled));
    assert_eq!(mock.state_of("job_e"), Some("cancelled"), "over on the engine before the job let go");
    assert_eq!(mock.running_jobs(), 0);
}

/// The deadline stops the job too, and waits for it.
#[tokio::test]
async fn the_deadline_stops_the_job_on_the_engine() {
    let mock = MockTrellis2::start().await;
    let engine = Trellis2::new(reqwest::Client::new(), &mock.url, None);
    mock.set(Trellis2Behavior { polls_to_finish: 1_000, stop_takes: 2, ..Trellis2Behavior::default() });
    let cancel = CancellationToken::new();
    engine.submit(&request("job_f"), PNG, &cancel, soon()).await.unwrap();
    let ended = engine.await_job("job_f", &cancel, tokio::time::Instant::now() + Duration::from_millis(1_500), |_| {}).await;
    assert!(matches!(ended, Err(JobEnd::Other(ref said)) if said.contains("did not finish")), "{ended:?}");
    assert_eq!(mock.state_of("job_f"), Some("cancelled"));
}

/// The engine's failures by their code: out of memory and a picture it cannot use are their own.
#[tokio::test]
async fn a_failed_job_is_told_by_its_code() {
    let mock = MockTrellis2::start().await;
    let engine = Trellis2::new(reqwest::Client::new(), &mock.url, None);
    for (code, id) in [("out_of_memory", "job_g"), ("invalid_input", "job_h"), ("failed", "job_i")] {
        mock.set(Trellis2Behavior { polls_to_finish: 0, fail_code: Some(code.to_string()), ..Trellis2Behavior::default() });
        engine.submit(&request(id), PNG, &CancellationToken::new(), soon()).await.unwrap();
        let ended = engine.await_job(id, &CancellationToken::new(), soon(), |_| {}).await.unwrap_err();
        match code {
            "out_of_memory" => assert!(matches!(ended, JobEnd::OutOfMemory(_)), "{ended:?}"),
            "invalid_input" => assert!(matches!(ended, JobEnd::InvalidInput(_)), "{ended:?}"),
            _ => assert!(matches!(ended, JobEnd::Other(_)), "{ended:?}"),
        }
    }
}

/// The mesh is taken only by its own path, of the content type documented, and only when it is a mesh;
/// nothing is left of one that is not.
#[tokio::test]
async fn an_output_that_is_not_the_jobs_mesh_is_refused() {
    let mock = MockTrellis2::start().await;
    let engine = Trellis2::new(reqwest::Client::new(), &mock.url, None);
    let dir = Dir::new();
    let cases = [
        (Trellis2Behavior { url: UrlShape::Said("http://10.0.0.9/out/x.glb".into()), ..Trellis2Behavior::default() }, "job_j"),
        (Trellis2Behavior { url: UrlShape::Said("/out/../etc.glb".into()), ..Trellis2Behavior::default() }, "job_k"),
        (Trellis2Behavior { output: Output::NotMesh, ..Trellis2Behavior::default() }, "job_l"),
        (Trellis2Behavior { output: Output::WrongType, ..Trellis2Behavior::default() }, "job_m"),
    ];
    for (behavior, id) in cases {
        mock.set(Trellis2Behavior { polls_to_finish: 0, ..behavior });
        let cancel = CancellationToken::new();
        engine.submit(&request(id), PNG, &cancel, soon()).await.unwrap();
        let job = engine.await_job(id, &cancel, soon(), |_| {}).await.unwrap();
        let dest = dir.path().join(id);
        assert!(engine.fetch_output(&job, MeshFormat::Glb, &dest, MESH_MAX_BYTES, &cancel).await.is_err(), "{id}");
        assert!(!dest.exists(), "{id}");
    }
    // An obj of the job is its own path with its own extension: the glb's path is not the obj's.
    assert!(output_path("job_n", MeshFormat::Obj, "/out/job_n.glb").is_err());
    assert_eq!(output_path("job_n", MeshFormat::Obj, "/out/job_n.obj").unwrap(), "/out/job_n.obj");
}

/// Letting the device go while a job runs is the engine's 409, which is no failure.
#[tokio::test]
async fn an_offload_refused_for_a_running_job_is_no_failure() {
    let mock = MockTrellis2::start().await;
    let engine = Trellis2::new(reqwest::Client::new(), &mock.url, None);
    engine.unload(ASK_TIMEOUT).await.unwrap();
    mock.add_running("someone");
    engine.unload(ASK_TIMEOUT).await.unwrap();
    assert_eq!(mock.requests("offload"), 2);
}
