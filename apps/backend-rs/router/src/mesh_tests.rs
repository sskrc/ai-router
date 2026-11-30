//! The job `mesh` over HTTP against the mock TripoSR (new-backends-m1-2026-11-15.md): the
//! picture is the child's and never the caller's bytes, what the engine sends is
//! checked before it is kept, a 507 is `out_of_memory`, and a job that is
//! deleted does not let go of the engine until the engine's request returns.
//!
//! The child that reads pictures (`ai_router_image`) is a shell script made in the
//! test, started the way the router starts the real one; the real one is tried
//! by `real_child_*` when it is built beside the test programs.

use crate::config::UpscaleConfig;
use crate::testing::{Answer, Env, JobAnswer, WIDE_FILES};
use crate::upscale::Upscaler;
use ai_router_core::ai_service_client::mock::png_bytes;
use ai_router_core::ai_service_client::mock_triposr::{glb_bytes, obj_text, MockMesh, MockTriposr, TriposrBehavior};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

/// What the fake child writes as the picture it made: a PNG's magic and not the caller's bytes.
pub(crate) const CHILD_MADE: &[u8] = b"\x89PNG\r\n\x1a\nCHILDMADE";

const SIZE_OK: &str = "echo '{\"width\":8,\"height\":8}'";

/// A directory with the fake child in it, removed when it ends.
pub(crate) struct Child {
    dir: PathBuf,
    pub(crate) upscaler: Upscaler,
}

impl Child {
    /// `size` and `copy` are the script's two branches (`size` is what `check_picture` asks, `copy` what a job's run asks).
    pub(crate) fn new(size: &str, copy: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ai-router-mesh-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let helper = dir.join("ai_router_image");
        let script = format!(
            "#!/bin/sh\necho \"$1\" >> {log}\ncmd=$1; shift\necho \"$@\" >> {args}\nout=copy.png; while [ $# -gt 0 ]; do case \"$1\" in --out) out=$2;; esac; shift; done\ncase \"$cmd\" in\nsize) {size};;\ncopy) {copy};;\n*) echo failed >&2; exit 1;;\nesac\n",
            log = dir.join("helper.log").display(),
            args = dir.join("args.log").display()
        );
        std::fs::write(&helper, script).unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let upscaler = Upscaler::from_config(&UpscaleConfig { helper: Some(helper), ..Default::default() });
        Self { dir, upscaler }
    }

    pub(crate) fn making() -> Self {
        Self::new(SIZE_OK, "printf '\\211PNG\\r\\n\\032\\nCHILDMADE' > \"$out\"; echo '{\"width\":8,\"height\":8}'")
    }

    /// Every command ends with this code.
    fn says(code: &str) -> Self {
        Self::new(&format!("echo {code} >&2; exit 1"), &format!("echo {code} >&2; exit 1"))
    }

    /// It can say the picture's size, and cannot make the copy.
    fn copy_says(code: &str) -> Self {
        Self::new(SIZE_OK, &format!("echo {code} >&2; exit 1"))
    }

    /// The arguments of the runs of `command`, in order.
    pub(crate) fn args_of(&self, command: &str) -> Vec<String> {
        let commands = std::fs::read_to_string(self.dir.join("helper.log")).unwrap_or_default();
        let args = std::fs::read_to_string(self.dir.join("args.log")).unwrap_or_default();
        commands.lines().zip(args.lines()).filter(|(name, _)| *name == command).map(|(_, args)| args.to_string()).collect()
    }

    /// How many times the child was run with `command`.
    pub(crate) fn runs(&self, command: &str) -> usize {
        std::fs::read_to_string(self.dir.join("helper.log")).map(|text| text.lines().filter(|line| *line == command).count()).unwrap_or(0)
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The policy of an app that may use the mesh kind.
pub(crate) fn wide() -> String {
    WIDE_FILES.replace("\"services\": [", "\"services\": [\"mesh-gen\", ")
}

struct Rig {
    env: Env,
    mock: MockTriposr,
    child: Child,
    token: String,
}

/// A router with a `triposr` row at the mock, whose engine wants `engine_key` and the row
/// holds `row_key`.
async fn rig_with(child: Child, engine_key: Option<&str>, row_key: Option<&str>) -> Rig {
    let mock = match engine_key {
        Some(key) => MockTriposr::start_with_key(key).await,
        None => MockTriposr::start().await,
    };
    let upscaler = child.upscaler.clone();
    let env = Env::configured(json!([{"service": "triposr", "url": mock.url, "id": "mesh", "group": "g1", "api_key": row_key}]), move |serving| serving.upscale = upscaler);
    let token = env.token("app", &wide());
    Rig { env, mock, child, token }
}

async fn rig() -> Rig {
    rig_with(Child::making(), None, None).await
}

impl Rig {
    fn picture(&self) -> Vec<u8> {
        png_bytes(64, 64)
    }

    async fn start(&self, picture: &[u8], params: Value) -> Answer {
        self.env.job(&self.token, json!({"kind": "mesh", "params": params}), Some(("face.png", picture))).await
    }

    /// The job asked for, its answer still streaming; dropping it is the caller going away.
    async fn started(&self, picture: &[u8], params: Value) -> axum::response::Response {
        let response = self.env.job_stream(&self.token, json!({"kind": "mesh", "params": params}), Some(("face.png", picture))).await;
        assert_eq!(response.status(), StatusCode::OK);
        response
    }

    /// The job read to its end, as its record (`JobAnswer::record`) and its files.
    async fn over(&self, response: axum::response::Response) -> (Value, JobAnswer) {
        let answer = Env::finish(response).await;
        let job = answer.job();
        (job.record(), job)
    }

    async fn until_started(&self, inferences: usize) {
        for _ in 0..600 {
            if self.mock.started() >= inferences {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the engine never started {inferences} inferences");
    }

    /// The jobs are over and nothing of their work is on the disk.
    async fn settled(&self) {
        let temp = || std::fs::read_dir(self.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0);
        for _ in 0..400 {
            if self.env.state.jobs.running() == 0 && temp() == 0 && self.mock.in_flight() == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("a job is still running or left a file");
    }

    /// What the router holds of the callers' files: nothing.
    fn held(&self) -> usize {
        std::fs::read_dir(self.env.state.files.root()).map(|entries| entries.flatten().map(|entry| std::fs::read_dir(entry.path()).map(|inner| inner.count()).unwrap_or(1)).sum()).unwrap_or(0)
    }
}

/// A glb and an obj are made from the picture the child wrote, with the engine's own fields and
/// the row's key as `X-API-Key`; each is one file of the token, of the type the router decided.
#[tokio::test]
async fn a_mesh_is_made_from_the_childs_picture_and_kept_as_a_model_file() {
    let r = rig_with(Child::making(), Some("secret"), Some("secret")).await;
    let picture = r.picture();
    for (params, name, mime, expected) in [
        (json!({"mc_resolution": 128, "remove_background": false, "foreground_ratio": 0.7}), "mesh.glb", "model/gltf-binary", glb_bytes()),
        (json!({"format": "obj"}), "mesh.obj", "model/obj", obj_text().into_bytes()),
    ] {
        let (done, answer) = r.over(r.started(&picture, params.clone()).await).await;
        assert_eq!(done["state"], "done", "{done}");
        let outputs = done["outputs"].as_array().unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!((outputs[0]["name"].as_str(), outputs[0]["mime_type"].as_str(), outputs[0]["bytes"].as_u64()), (Some(name), Some(mime), Some(expected.len() as u64)), "{done}");
        let content = answer.files()[0];
        assert_eq!(content.header("content-type"), Some(mime));
        assert_eq!(content.body, expected);
        // What the engine was sent: the child's picture and its documented fields.
        let form = r.mock.last_form().unwrap();
        assert_eq!(form.image, CHILD_MADE, "the engine is sent what the child made, not the caller's bytes");
        assert_eq!(form.image_type, "image/png");
        assert_eq!(form.key.as_deref(), Some("secret"));
        let field = |name: &str| form.fields.get(name).cloned().unwrap_or_default();
        let expect = |name: &str, default: &str| params.get(name).map(|value| value.to_string().trim_matches('"').to_string()).unwrap_or_else(|| default.to_string());
        assert_eq!(field("format"), expect("format", "glb"));
        assert_eq!(field("mc_resolution"), expect("mc_resolution", "256"));
        assert_eq!(field("remove_background"), expect("remove_background", "true"));
        assert_eq!(field("foreground_ratio"), expect("foreground_ratio", "0.85"));
    }
    assert_eq!(r.child.runs("copy"), 2, "each picture was read by the child");
    // The alpha stays when the engine removes the background; it is laid on a grey when it does not.
    let copies = r.child.args_of("copy");
    assert!(copies[0].contains("--format png") && copies[0].contains("--matte 128") && copies[0].contains("--max-edge 2048"), "{}", copies[0]);
    assert!(copies[1].contains("--format png") && !copies[1].contains("--matte"), "{}", copies[1]);
    r.settled().await;
}

/// What the engine cannot make is a code and no output: a 507 is `out_of_memory` and is not
/// asked again smaller; a mesh that is not one, a wrong content type, a connection that dies and the engine's own
/// refusal are `engine_failed`.
#[tokio::test]
async fn a_mesh_that_fails_says_why_and_leaves_nothing() {
    let r = rig().await;
    let picture = r.picture();
    r.mock.set(TriposrBehavior { mesh: MockMesh::OutOfMemory, ..TriposrBehavior::default() });
    let (job, _) = r.over(r.started(&picture, json!({"mc_resolution": 320})).await).await;
    assert_eq!((job["state"].as_str(), job["error"]["code"].as_str(), job["outputs"].clone()), (Some("failed"), Some("out_of_memory"), json!([])), "{job}");
    assert_eq!(r.mock.requests("/generate"), 1, "not asked again at a lower resolution");
    for (mesh, params) in [
        (MockMesh::Garbage, json!({})),
        (MockMesh::WrongLength, json!({})),
        (MockMesh::WithNul, json!({"format": "obj"})),
        (MockMesh::WrongContentType, json!({})),
        (MockMesh::CutMidway, json!({})),
        (MockMesh::BadRequest, json!({})),
    ] {
        r.mock.set(TriposrBehavior { mesh: mesh.clone(), ..TriposrBehavior::default() });
        let (job, _) = r.over(r.started(&picture, params).await).await;
        assert_eq!((job["state"].as_str(), job["error"]["code"].as_str(), job["outputs"].clone()), (Some("failed"), Some("engine_failed"), json!([])), "{mesh:?}: {job}");
    }
    assert_eq!(r.held(), 0);
    r.settled().await;
}

/// An engine that wants a key, asked without one, is a failure of the job (no output); the engine
/// is not asked for anything else, and the row's key is not sent to anyone but the row.
#[tokio::test]
async fn an_engine_that_refuses_the_row_is_a_failed_job() {
    let r = rig_with(Child::making(), Some("secret"), None).await;
    let picture = r.picture();
    let (job, _) = r.over(r.started(&picture, json!({})).await).await;
    assert_eq!((job["state"].as_str(), job["error"]["code"].as_str()), (Some("failed"), Some("engine_failed")), "{job}");
    assert_eq!(r.mock.started(), 0);
    r.settled().await;
}

/// The params are checked when the job is asked for: nothing is waited for, nothing is sent, nothing is
/// made; and the family cannot be named.
#[tokio::test]
async fn params_the_engine_cannot_take_are_refused_before_the_job_waits() {
    let r = rig().await;
    let picture = r.picture();
    for params in [json!({"format": "stl"}), json!({"mc_resolution": 33333}), json!({"mc_resolution": 8}), json!({"foreground_ratio": 2}), json!({"remove_background": 1}), json!({"unknown": true})] {
        let refused = r.start(&picture, params.clone()).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_params"), "{params}");
    }
    // The family can be named only as one of the mesh's: another kind's is refused, and one with no row here is not found.
    let named = r.env.job(&r.token, json!({"kind": "mesh", "engine": "hyperflow"}), Some(("face.png", &picture))).await;
    assert_eq!((named.status, named.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_engine"));
    let named = r.env.job(&r.token, json!({"kind": "mesh", "engine": "trellis2"}), Some(("face.png", &picture))).await;
    assert_eq!((named.status, named.code().as_str()), (StatusCode::NOT_FOUND, "model_not_found"));
    assert_eq!((r.child.runs("copy"), r.mock.requests("/generate")), (0, 0));
    assert_eq!(r.held(), 0);
}

/// A machine without the child that reads pictures cannot make a mesh, and says so when it is asked.
#[tokio::test]
async fn a_machine_without_the_child_cannot_make_a_mesh() {
    let mock = MockTriposr::start().await;
    let upscaler = Upscaler::from_config(&UpscaleConfig { helper: Some(PathBuf::from("/nonexistent/ai_router_image")), ..Default::default() });
    let env = Env::configured(json!([{"service": "triposr", "url": mock.url, "id": "mesh", "group": "g1"}]), move |serving| serving.upscale = upscaler);
    let token = env.token("app", &wide());
    let refused = env.job(&token, json!({"kind": "mesh"}), Some(("face.png", &png_bytes(64, 64)))).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_down"));
    assert_eq!(mock.requests("/generate"), 0);
}

/// A picture the child cannot read, or finds too large, is refused when the job is asked for: nothing waits,
/// nothing is made, the engine is not asked. A child that cannot run is a machine that cannot make a mesh.
#[tokio::test]
async fn a_picture_the_child_cannot_read_is_refused_before_the_job_waits() {
    for (child, status, code) in [
        (Child::says("unreadable"), StatusCode::BAD_REQUEST, "unreadable_image"),
        (Child::says("too_large"), StatusCode::BAD_REQUEST, "image_too_large"),
        (Child::says("failed"), StatusCode::SERVICE_UNAVAILABLE, "model_down"),
    ] {
        let r = rig_with(child, None, None).await;
        let picture = r.picture();
        let refused = r.start(&picture, json!({})).await;
        assert_eq!((refused.status, refused.code().as_str()), (status, code));
        assert_eq!((r.child.runs("copy"), r.mock.requests("/generate")), (0, 0), "{code}");
        assert_eq!(r.env.state.jobs.running(), 0, "{code}: no job was made");
    }
}

/// A picture the child could say the size of and then cannot copy is the job's failure, and the engine is never asked.
#[tokio::test]
async fn a_copy_that_fails_is_the_jobs_failure_and_nothing_is_sent() {
    for (code, said) in [("unreadable", "unreadable_image"), ("too_large", "image_too_large"), ("failed", "conversion_failed")] {
        let r = rig_with(Child::copy_says(code), None, None).await;
        let picture = r.picture();
        let (job, _) = r.over(r.started(&picture, json!({})).await).await;
        assert_eq!((job["state"].as_str(), job["error"]["code"].as_str()), (Some("failed"), Some(said)), "{job}");
        assert_eq!(r.mock.requests("/generate"), 0, "{code}");
        r.settled().await;
    }
}

/// An engine whose `/status` waits for its lock is not found down while this router's own request to it is
/// open: the next job is taken (and waits at the row's slot), not refused `model_down`; the row is up and
/// busy; and once the request is over the finding stands as it was.
#[tokio::test]
async fn a_row_is_not_down_while_the_router_waits_for_its_engine() {
    let r = rig().await;
    r.mock.set(TriposrBehavior { hold: true, status_waits: true, ..TriposrBehavior::default() });
    let picture = r.picture();
    let first = r.started(&picture, json!({})).await;
    r.until_started(1).await;
    // The round could not get an answer from it (its status waits): found down.
    r.env.found("triposr", &r.mock.url, crate::liveness::Reach::Down);
    let liveness = &r.env.state.liveness;
    assert_eq!(liveness.reach_of("triposr", &r.mock.url), crate::liveness::Reach::Up);
    assert_eq!(liveness.health_of("triposr", &r.mock.url).unwrap().busy, Some(true));
    // What the capabilities say is what a new job finds: the mesh service is up while the router waits for it.
    let capabilities = r.env.get(&r.token, "/v1/capabilities").await.json();
    let mesh = capabilities["services"].as_array().unwrap().iter().find(|service| service["kind"] == "mesh-gen").cloned().expect("the mesh kind is listed");
    assert_eq!((mesh["state"].as_str(), mesh["up"].as_u64()), (Some("up"), Some(1)), "{mesh}");
    let second = r.started(&picture, json!({})).await;
    r.mock.release();
    r.until_started(2).await;
    r.mock.release();
    for stream in [first, second] {
        assert_eq!(r.over(stream).await.0["state"], "done");
    }
    r.settled().await;
    assert_eq!(liveness.reach_of("triposr", &r.mock.url), crate::liveness::Reach::Down, "nothing is held any more");
    let refused = r.start(&picture, json!({})).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_down"));
}

/// A job whose caller goes away while the engine makes its mesh keeps its row until the engine's request is over:
/// the next job on the row is not sent to the engine on top of an inference that goes on.
#[tokio::test]
async fn a_job_whose_caller_left_keeps_the_engine_until_its_request_returns() {
    let r = rig().await;
    r.mock.set(TriposrBehavior { hold: true, ..TriposrBehavior::default() });
    let picture = r.picture();
    let first = r.started(&picture, json!({})).await;
    r.until_started(1).await;
    // The caller goes; the engine's inference does not stop.
    drop(first);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(r.mock.in_flight(), 1, "the engine goes on");
    let second = r.started(&picture, json!({})).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!((r.mock.requests("/generate"), r.mock.started(), r.mock.peak_in_flight()), (1, 1, 1), "the second job waits for the row, as the engine's lock would make it");
    // The engine is free: its request returns, the first job ends with nothing sent, and the second is sent.
    r.mock.release();
    r.until_started(2).await;
    assert_eq!(r.mock.peak_in_flight(), 1, "never two inferences at once");
    r.mock.release();
    let (done, answer) = r.over(second).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(answer.files().len(), 1);
    r.settled().await;
}

/// A job whose caller goes while it waits for its row has not asked the engine for anything.
#[tokio::test]
async fn a_job_that_ended_before_the_engine_was_asked_sends_nothing() {
    let r = rig().await;
    r.mock.set(TriposrBehavior { hold: true, ..TriposrBehavior::default() });
    let picture = r.picture();
    let first = r.started(&picture, json!({})).await;
    r.until_started(1).await;
    let second = r.started(&picture, json!({})).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(second);
    r.mock.release();
    let (done, _) = r.over(first).await;
    assert_eq!(done["state"], "done", "{done}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!((r.mock.requests("/generate"), r.child.runs("copy")), (1, 1), "the second job reached neither the child nor the engine");
    r.settled().await;
}

/// The real child, when it is built beside the test: a picture far larger than 2,048 on a side
/// reaches the engine as a PNG that is no larger than that.
#[tokio::test]
async fn real_child_the_engine_is_sent_a_png_of_at_most_2048() {
    let helper = Upscaler::default();
    if !helper.pictures_offered() {
        eprintln!("skipped: ai_router_image is not built (`cargo test -p ai-router` builds it)");
        return;
    }
    let mock = MockTriposr::start().await;
    let upscaler = Upscaler::default();
    let env = Env::configured(json!([{"service": "triposr", "url": mock.url, "id": "mesh", "group": "g1"}]), move |serving| serving.upscale = upscaler);
    let token = env.token("app", &wide());
    let answer = env.job(&token, json!({"kind": "mesh"}), Some(("big.png", &png_bytes(4096, 1024)))).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let job = answer.job().record();
    assert_eq!(job["state"], "done", "{job}");
    let form = mock.last_form().expect("the engine was asked");
    assert_eq!(form.image_type, "image/png");
    assert_eq!(&form.image[..8], b"\x89PNG\r\n\x1a\n");
    // The PNG's header: width, height, bit depth, colour type (2: RGB).
    let (width, height) = (u32::from_be_bytes(form.image[16..20].try_into().unwrap()), u32::from_be_bytes(form.image[20..24].try_into().unwrap()));
    assert_eq!((width, height, form.image[24], form.image[25]), (2048, 512, 8, 2));
}
