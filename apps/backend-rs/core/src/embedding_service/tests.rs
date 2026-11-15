//! The embedding service against a stand-in `llama-server`: a small Python
//! server (the standard library only) that is started as the real one is, by
//! path and arguments, and that the test steers through a file. It counts its
//! starts, so that "started once" is a number. Skipped where there is no
//! `python3`.

use super::*;
use axum::body::Body;
use axum::http::{Method, Request};
use tower::ServiceExt;

const FAKE: &str = r#"#!/usr/bin/env python3
import json, os, sys, time, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

CONTROL = __CONTROL__
args = sys.argv[1:]
port = int(args[args.index("--port") + 1])
key = os.environ.get("LLAMA_API_KEY")

def control():
    with open(CONTROL + "/control.json") as f:
        return json.load(f)

with open(CONTROL + "/starts.log", "a") as f:
    f.write(json.dumps({"pid": os.getpid(), "args": args, "key_set": bool(key)}) + "\n")
c = control()
if c.get("mode") == "die_at_start":
    sys.stderr.write("fake: cannot load the model\n")
    sys.exit(3)
if c.get("stderr_bytes"):
    sys.stderr.write("x" * c["stderr_bytes"])
    sys.stderr.flush()
born = time.time()

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def send(self, code, body, ctype="application/json"):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
    def do_GET(self):
        if self.path == "/health":
            if time.time() - born < control().get("load_seconds", 0):
                return self.send(503, {"error": "loading model"})
            return self.send(200, {"status": "ok"})
        self.send(404, {})
    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(n) or b"{}")
        if key and self.headers.get("Authorization") != "Bearer " + key:
            return self.send(401, {"error": "bad key"})
        c = control()
        with open(CONTROL + "/requests.log", "a") as f:
            f.write(json.dumps(body) + "\n")
        if c.get("stderr_per_request"):
            sys.stderr.write("y" * c["stderr_per_request"])
            sys.stderr.flush()
        time.sleep(c.get("delay", 0))
        mode = c.get("mode", "ok")
        texts = body["input"] if isinstance(body["input"], list) else [body["input"]]
        dim = c.get("dim", 8)
        def vec(i):
            return [0.5 + i] * dim
        if mode == "exit_on_embed":
            os._exit(9)
        if mode == "refuse":
            return self.send(c.get("refuse_status", 400), {"error": "input is too long"})
        data = [{"object": "embedding", "index": i, "embedding": vec(i)} for i, _ in enumerate(texts)]
        out = {"object": "list", "model": "bge-m3", "data": data, "usage": {"prompt_tokens": 3, "total_tokens": 3}}
        if mode == "bad_shape":
            out = {"data": "nope"}
        elif mode == "wrong_count":
            out["data"] = data[:-1] if len(data) > 1 else data + data
        elif mode == "nan":
            data[0]["embedding"][0] = float("nan")
            return self.send(200, json.dumps(out).encode())
        elif mode == "null_number":
            data[0]["embedding"][0] = None
        elif mode == "huge_number":
            data[0]["embedding"][0] = 1e300
        elif mode == "ragged":
            if len(data) > 1:
                data[1]["embedding"] = data[1]["embedding"][:-1]
            else:
                data[0]["embedding"] = []
        elif mode == "huge":
            return self.send(200, b" " * (17 * 1024 * 1024))
        elif mode == "not_json":
            return self.send(200, b"<html>")
        self.send(200, out)

ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
"#;

struct Fake {
    dir: std::path::PathBuf,
}

impl Fake {
    fn new(control: serde_json::Value) -> Option<Self> {
        if !crate::converter::installed("python3") {
            crate::converter::skipped("no python3");
            return None;
        }
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ai-embedding-fake-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = FAKE.replace("__CONTROL__", &serde_json::to_string(dir.to_str().unwrap()).unwrap());
        let path = dir.join("llama-server");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("model.gguf"), b"not a model").unwrap();
        let fake = Self { dir };
        fake.steer(control);
        Some(fake)
    }

    fn steer(&self, control: serde_json::Value) {
        let tmp = self.dir.join("control.tmp");
        std::fs::write(&tmp, control.to_string()).unwrap();
        std::fs::rename(tmp, self.dir.join("control.json")).unwrap();
    }

    fn state(&self, idle_timeout: Option<Duration>) -> Arc<ServiceState> {
        let settings = ChildSettings {
            model: Some(self.dir.join("model.gguf")),
            threads: 4,
            context: 8192,
            batch: 8192,
            ubatch: 8192,
            gpu_layers: 999,
            backend_state_dir: None,
            ready: child::ReadyLimits { total: Duration::from_secs(10), poll: Duration::from_millis(20) },
        };
        let launch = Launch { program: self.dir.join("llama-server"), label: "fake".into(), library_path: None, selection: None };
        Arc::new(ServiceState::new(settings, vec![launch], idle_timeout))
    }

    /// One line per start of the child.
    fn starts(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(self.dir.join("starts.log")).unwrap_or_default().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    fn requests(&self) -> usize {
        std::fs::read_to_string(self.dir.join("requests.log")).unwrap_or_default().lines().count()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn alive(pid: u64) -> bool {
    // SAFETY: signal 0 only asks whether the process exists; a zombie counts as
    // alive for it, and a killed child here is reaped by the service.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<serde_json::Value>) -> (StatusCode, Vec<u8>) {
    let request = Request::builder().method(method).uri(uri).header("content-type", "application/json").body(body.map_or_else(Body::empty, |body| Body::from(body.to_string()))).unwrap();
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    (status, axum::body::to_bytes(response.into_body(), 64 * 1024 * 1024).await.unwrap().to_vec())
}

fn json_of(bytes: &[u8]) -> serde_json::Value {
    serde_json::from_slice(bytes).unwrap_or_else(|error| panic!("not JSON ({error}): {}", String::from_utf8_lossy(bytes)))
}

async fn embed(app: &Router, texts: &[&str]) -> (StatusCode, serde_json::Value) {
    let (status, body) = call(app, Method::POST, "/v1/embeddings", Some(json!({"input": texts, "encoding_format": "float", "embd_normalize": 2}))).await;
    (status, json_of(&body))
}

async fn status_of(app: &Router) -> serde_json::Value {
    let (status, body) = call(app, Method::GET, "/api/ai/status", None).await;
    assert_eq!(status, StatusCode::OK);
    json_of(&body)
}

/// R1: the model is not loaded before it is used, `status` does not load it,
/// and the first request starts the child with the arguments the unit had; the
/// answer is the child's, passed on as it was.
#[tokio::test]
async fn the_child_is_started_by_the_first_request_with_the_units_arguments() {
    let Some(fake) = Fake::new(json!({})) else { return };
    let state = fake.state(None);
    let app = router(state.clone());
    for _ in 0..2 {
        let status = status_of(&app).await;
        assert_eq!((status["loaded"].clone(), status["busy"].clone()), (json!(false), json!(false)), "{status}");
        assert_eq!(status["model"], json!("model.gguf"));
    }
    assert!(fake.starts().is_empty(), "a status poll started the child");

    let (code, answer) = embed(&app, &["one", "two"]).await;
    assert_eq!(code, StatusCode::OK, "{answer}");
    assert_eq!(answer["data"].as_array().unwrap().len(), 2);
    assert_eq!(answer["data"][1]["embedding"][0], json!(1.5), "the child's own numbers");
    assert_eq!(status_of(&app).await["loaded"], json!(true));

    let starts = fake.starts();
    assert_eq!(starts.len(), 1);
    let args: Vec<&str> = starts[0]["args"].as_array().unwrap().iter().map(|arg| arg.as_str().unwrap()).collect();
    let after = |flag: &str| args[args.iter().position(|arg| *arg == flag).unwrap_or_else(|| panic!("{flag} in {args:?}")) + 1];
    assert_eq!(after("--host"), "127.0.0.1");
    assert_eq!(after("--parallel"), "1", "one slot, as the unit had it");
    assert_eq!(after("--pooling"), "cls");
    assert!(args.contains(&"--embedding"));
    assert_eq!((after("-c"), after("-b"), after("-ub"), after("-t"), after("--threads-batch"), after("-ngl")), ("8192", "8192", "8192", "4", "4", "999"));
    assert!(after("-m").ends_with("model.gguf"));
    assert!(!args.contains(&"--api-key"), "a key of this start goes in the environment, not on the command line");
    assert_eq!(starts[0]["key_set"], json!(true), "the child asks a key of its own that nobody else knows (it answers 401 without it)");
}

/// The requests that arrive together at a cold service start one child.
#[tokio::test]
async fn requests_that_arrive_together_start_the_child_once() {
    let Some(fake) = Fake::new(json!({"load_seconds": 0.3})) else { return };
    let state = fake.state(None);
    let app = router(state.clone());
    // The eight are held at the door until all of them have seen that there is
    // no child: then they go for the start together, and the one that gets in
    // second has to find the first one's child (the re-check under the lock).
    let gate = state.session.write().await;
    let calls: Vec<_> = (0..8)
        .map(|n| {
            let app = app.clone();
            tokio::spawn(async move { embed(&app, &[&format!("text {n}")]).await })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(gate);
    for call in calls {
        let (code, answer) = call.await.unwrap();
        assert_eq!(code, StatusCode::OK, "{answer}");
    }
    assert_eq!(fake.starts().len(), 1, "one start for eight requests");
    assert_eq!(fake.requests(), 8);
}

/// R3: `unload` ends the child (the process is gone when it answers), and the
/// next request starts another.
#[tokio::test]
async fn unload_kills_the_child_and_the_next_request_starts_another() {
    let Some(fake) = Fake::new(json!({})) else { return };
    let app = router(fake.state(None));
    assert_eq!(embed(&app, &["a"]).await.0, StatusCode::OK);
    let pid = fake.starts()[0]["pid"].as_u64().unwrap();
    assert!(alive(pid));

    let (code, body) = call(&app, Method::POST, "/api/ai/unload", None).await;
    assert_eq!((code, json_of(&body)["status"].clone()), (StatusCode::OK, json!("ok")));
    assert!(!alive(pid), "the child is still there after unload");
    assert_eq!(status_of(&app).await["loaded"], json!(false));
    // Unloading what is unloaded is a success.
    assert_eq!(call(&app, Method::POST, "/api/ai/unload", None).await.0, StatusCode::OK);

    assert_eq!(embed(&app, &["b"]).await.0, StatusCode::OK);
    let starts = fake.starts();
    assert_eq!(starts.len(), 2);
    assert_ne!(starts[0]["pid"], starts[1]["pid"]);
}

/// `unload` waits for the request that is running and kills the child after
/// it: the request is not cut.
#[tokio::test]
async fn unload_waits_for_the_request_in_flight() {
    let Some(fake) = Fake::new(json!({"delay": 1.0})) else { return };
    let app = router(fake.state(None));
    assert_eq!(embed(&app, &["warm"]).await.0, StatusCode::OK);
    let slow = {
        let app = app.clone();
        tokio::spawn(async move { embed(&app, &["slow"]).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    // `status` answers while the request runs, and says it is busy.
    let status = tokio::time::timeout(Duration::from_secs(1), status_of(&app)).await.expect("status waited for the request");
    assert_eq!((status["busy"].clone(), status["loaded"].clone()), (json!(true), json!(true)), "{status}");
    let unloading = {
        let app = app.clone();
        tokio::spawn(async move { call(&app, Method::POST, "/api/ai/unload", None).await })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!unloading.is_finished(), "unload did not wait for the request");
    let (code, answer) = slow.await.unwrap();
    assert_eq!(code, StatusCode::OK, "the request was cut by the unload: {answer}");
    assert_eq!(unloading.await.unwrap().0, StatusCode::OK);
    assert_eq!(status_of(&app).await["loaded"], json!(false));
}

/// R2, with the clock stopped: the idle watch's look at a time unloads the
/// model when it was not used for the timeout, not before, and never under a
/// request.
#[tokio::test]
async fn the_idle_clock_unloads_the_model_after_the_timeout() {
    let Some(fake) = Fake::new(json!({})) else { return };
    let state = fake.state(Some(Duration::from_secs(600)));
    let app = router(state.clone());
    assert_eq!(state.reap_idle(Instant::now() + Duration::from_secs(10_000)).await, Reaped::Nothing, "nothing is loaded");

    assert_eq!(embed(&app, &["a"]).await.0, StatusCode::OK);
    let pid = fake.starts()[0]["pid"].as_u64().unwrap();
    let used = Instant::now();
    assert_eq!(state.reap_idle(used + Duration::from_secs(300)).await, Reaped::Nothing, "used 300 s ago");
    assert!(alive(pid));
    assert_eq!(state.reap_idle(used + Duration::from_secs(601)).await, Reaped::Idle);
    assert!(!alive(pid), "the idle model is still loaded");
    assert_eq!(status_of(&app).await["loaded"], json!(false));
    assert_eq!(embed(&app, &["b"]).await.0, StatusCode::OK, "it is loaded again by the next request");
}

#[tokio::test]
async fn a_model_in_use_is_not_unloaded_for_being_idle() {
    let Some(fake) = Fake::new(json!({"delay": 0.8})) else { return };
    let state = fake.state(Some(Duration::from_secs(600)));
    let app = router(state.clone());
    assert_eq!(embed(&app, &["a"]).await.0, StatusCode::OK);
    let pid = fake.starts()[0]["pid"].as_u64().unwrap();
    let running = {
        let app = app.clone();
        tokio::spawn(async move { embed(&app, &["slow"]).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(state.reap_idle(Instant::now() + Duration::from_secs(100_000)).await, Reaped::Nothing, "a request is running");
    assert!(alive(pid));
    assert_eq!(running.await.unwrap().0, StatusCode::OK);
}

/// R2 with the real watch: a short timeout and a short look.
#[tokio::test]
async fn the_idle_watch_unloads_the_model_by_itself() {
    let Some(fake) = Fake::new(json!({})) else { return };
    let state = fake.state(Some(Duration::from_millis(400)));
    let app = router(state.clone());
    tokio::spawn(watch_idle(state.clone(), Duration::from_millis(50)));
    assert_eq!(embed(&app, &["a"]).await.0, StatusCode::OK);
    let pid = fake.starts()[0]["pid"].as_u64().unwrap();
    for _ in 0..100 {
        if !alive(pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!alive(pid), "the watch did not unload an idle model");
    assert_eq!(status_of(&app).await["loaded"], json!(false));
}

#[test]
fn the_idle_timeout_is_seconds_and_zero_or_less_never_unloads() {
    use crate::env::set_for_test;
    let read = |value: Option<&str>| {
        set_for_test("AI_EMBEDDING_MODEL_IDLE_TIMEOUT", value);
        idle_timeout_from_env()
    };
    assert_eq!(read(None), Some(Duration::from_secs(600)), "the default");
    assert_eq!(read(Some("90")), Some(Duration::from_secs(90)));
    assert_eq!(read(Some("0")), None);
    assert_eq!(read(Some("-1")), None);
    assert_eq!(read(Some("soon")), Some(Duration::from_secs(600)), "a value that is not a number is the default, said in the log");
    set_for_test("AI_EMBEDDING_MODEL_IDLE_TIMEOUT", None);
}

/// A child that is killed from outside is not loaded, and the next request
/// starts another.
#[tokio::test]
async fn a_child_that_died_is_replaced_by_the_next_request() {
    let Some(fake) = Fake::new(json!({})) else { return };
    let app = router(fake.state(None));
    assert_eq!(embed(&app, &["a"]).await.0, StatusCode::OK);
    let pid = fake.starts()[0]["pid"].as_u64().unwrap();
    // SAFETY: SIGKILL to the stand-in child, which this test started.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
    for _ in 0..100 {
        if status_of(&app).await["loaded"] == json!(false) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(status_of(&app).await["loaded"], json!(false), "a dead child is reported loaded");
    assert_eq!(embed(&app, &["b"]).await.0, StatusCode::OK);
    assert_eq!(fake.starts().len(), 2);
}

/// A child that dies in the middle of a request: that request fails, the next
/// one is served by a new child.
#[tokio::test]
async fn a_child_that_dies_in_a_request_fails_it_and_the_next_one_recovers() {
    let Some(fake) = Fake::new(json!({"mode": "exit_on_embed"})) else { return };
    let app = router(fake.state(None));
    let (code, answer) = embed(&app, &["a"]).await;
    assert_eq!(code, StatusCode::BAD_GATEWAY, "{answer}");
    assert_eq!(answer["error"]["code"], json!("failed"));
    fake.steer(json!({}));
    let (code, answer) = embed(&app, &["b"]).await;
    assert_eq!(code, StatusCode::OK, "{answer}");
    assert_eq!(fake.starts().len(), 2);
}

/// What the child answers is passed on only if it is the vectors asked for.
#[tokio::test]
async fn an_answer_that_is_not_the_vectors_asked_for_is_not_passed_on() {
    let Some(fake) = Fake::new(json!({})) else { return };
    let app = router(fake.state(None));
    assert_eq!(embed(&app, &["first", "second"]).await.0, StatusCode::OK, "a good answer, which also fixes the size");
    for mode in ["bad_shape", "wrong_count", "nan", "null_number", "huge_number", "ragged", "not_json", "huge"] {
        fake.steer(json!({"mode": mode}));
        let (code, answer) = embed(&app, &["first", "second"]).await;
        assert_eq!(code, StatusCode::BAD_GATEWAY, "{mode}: {answer}");
        assert!(answer["error"]["message"].as_str().is_some_and(|message| !message.is_empty()), "{mode}: {answer}");
        assert!(answer.get("data").is_none(), "{mode}: what is not vectors went through: {answer}");
    }
    // The size the model gave first is the size it keeps: 4 numbers after 8.
    fake.steer(json!({"dim": 4}));
    let (code, answer) = embed(&app, &["first"]).await;
    assert_eq!(code, StatusCode::BAD_GATEWAY, "{answer}");
    assert!(answer["error"]["message"].as_str().unwrap().contains("not the 8"), "{answer}");
    fake.steer(json!({}));
    assert_eq!(embed(&app, &["again"]).await.0, StatusCode::OK, "the service is as it was");
}

/// A refusal of the texts is the caller's: it keeps its status.
#[tokio::test]
async fn a_refusal_of_the_texts_keeps_its_status() {
    let Some(fake) = Fake::new(json!({"mode": "refuse", "refuse_status": 400})) else { return };
    let app = router(fake.state(None));
    let (code, answer) = embed(&app, &["too long"]).await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(answer["error"]["code"], json!("invalid_request"));
    fake.steer(json!({"mode": "refuse", "refuse_status": 500}));
    assert_eq!(embed(&app, &["x"]).await.0, StatusCode::BAD_GATEWAY);
}

/// What the service will not carry is refused before a child is started for it.
#[tokio::test]
async fn a_request_that_is_not_embeddings_is_refused_without_starting_the_child() {
    let Some(fake) = Fake::new(json!({})) else { return };
    let app = router(fake.state(None));
    let too_many: Vec<String> = (0..=INPUTS_MAX).map(|n| n.to_string()).collect();
    for body in [json!({}), json!({"input": []}), json!({"input": 7}), json!({"input": too_many}), json!({"input": [1, 2, 3]}), json!({"input": ["a", 2]}), json!({"input": [[1, 2], [3]]})] {
        let (code, _) = call(&app, Method::POST, "/v1/embeddings", Some(body.clone())).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{body}");
    }
    let request = Request::builder().method(Method::POST).uri("/v1/embeddings").body(Body::from("not json")).unwrap();
    assert_eq!(app.clone().oneshot(request).await.unwrap().status(), StatusCode::BAD_REQUEST);
    let big = vec![b'a'; REQUEST_MAX_BYTES + 1];
    let request = Request::builder().method(Method::POST).uri("/v1/embeddings").body(Body::from(big)).unwrap();
    assert_eq!(app.clone().oneshot(request).await.unwrap().status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert!(fake.starts().is_empty());
    // A single text is a request too.
    let (code, body) = call(&app, Method::POST, "/v1/embeddings", Some(json!({"input": "one text"}))).await;
    assert_eq!(code, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
}

/// A child that does not come up is a failure that does not repeat at every
/// request of a crowd.
#[tokio::test]
async fn a_child_that_cannot_start_is_not_started_again_at_once() {
    let Some(fake) = Fake::new(json!({"mode": "die_at_start"})) else { return };
    let app = router(fake.state(None));
    let (code, answer) = embed(&app, &["a"]).await;
    assert_eq!(code, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");
    assert_eq!(call(&app, Method::POST, "/api/ai/load", None).await.0, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(fake.starts().len(), 1, "the second try did not start it again");
    assert_eq!(status_of(&app).await["loaded"], json!(false));
}

/// A child that talks much to stderr is not blocked by a pipe nobody reads.
#[tokio::test]
async fn a_child_that_logs_much_is_not_blocked_on_its_stderr() {
    let Some(fake) = Fake::new(json!({"stderr_bytes": 300_000, "stderr_per_request": 300_000})) else { return };
    let app = router(fake.state(None));
    for n in 0..3 {
        let (code, answer) = tokio::time::timeout(Duration::from_secs(20), embed(&app, &["a"])).await.unwrap_or_else(|_| panic!("request {n}: the child is blocked writing to stderr"));
        assert_eq!(code, StatusCode::OK, "{answer}");
    }
}

/// The lifecycle every AI service keeps, as `docs/ai-service-lifecycle.json`
/// gives it: the third implementation of the same example.
#[tokio::test]
async fn it_keeps_the_lifecycle_the_shared_example_gives() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/ai-service-lifecycle.json");
    let contract: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("the shared example")).expect("json");
    let scenarios = contract["scenarios"].as_array().expect("scenarios");
    assert!(scenarios.len() >= 3, "the example lost its scenarios");
    let Some(fake) = Fake::new(json!({})) else { return };

    for scenario in scenarios {
        let name = scenario["name"].as_str().expect("name");
        let state = fake.state(None);
        let app = router(state.clone());
        if scenario["initially"]["loaded"].as_bool().expect("initially.loaded") {
            assert_eq!(call(&app, Method::POST, "/api/ai/load", None).await.0, StatusCode::OK, "{name}: the starting state");
        }
        for step in scenario["steps"].as_array().expect("steps") {
            let request = step["request"].as_str().expect("request");
            let (method, uri) = match request {
                "status" => (Method::GET, "/api/ai/status"),
                "load" => (Method::POST, "/api/ai/load"),
                "unload" => (Method::POST, "/api/ai/unload"),
                other => panic!("{name}: unknown request {other}"),
            };
            let (code, body) = call(&app, method, uri, None).await;
            assert_eq!(code, StatusCode::OK, "{name}: {request}");
            let body = json_of(&body);
            for (field, value) in step["expect"].as_object().expect("expect") {
                assert_eq!(&body[field], value, "{name}: {request}: {field} in {body}");
            }
            if request == "status" {
                assert!(body["loaded"].is_boolean(), "{name}: loaded is a bool in {body}");
                assert!(body.get("busy").is_none_or(|busy| busy.is_boolean()), "{name}: busy is a bool in {body}");
            }
        }
        assert_eq!(
            status_of(&app).await["loaded"].as_bool().unwrap(),
            scenario["finally"]["loaded"].as_bool().expect("finally.loaded"),
            "{name}: the model's state at the end"
        );
        state.unload().await;
    }
}

#[tokio::test]
async fn about_names_the_engine_the_model_and_its_license() {
    let app = router(Fake::new(json!({})).map(|fake| fake.state(None)).unwrap_or_else(|| Arc::new(ServiceState::new(ChildSettings::from_env(), Vec::new(), None))));
    let (code, body) = call(&app, Method::GET, "/api/ai/about", None).await;
    assert_eq!(code, StatusCode::OK);
    let about = json_of(&body);
    assert_eq!(about["license"], json!("MIT"));
    assert!(about["model"].as_str().unwrap().contains("bge-m3"));
    assert!(about["credits"].as_array().unwrap().iter().all(|credit| credit["text"].as_str().is_some_and(|text| text.len() <= 500) && credit["url"].as_str().is_some_and(|url| url.starts_with("https://"))));
}

/// With no model or no binary the service answers, says it is not enabled, and
/// a request fails rather than hangs.
#[tokio::test]
async fn a_service_with_nothing_to_run_answers_and_fails_the_request() {
    let mut settings = ChildSettings::from_env();
    settings.model = None;
    let app = router(Arc::new(ServiceState::new(settings, Vec::new(), None)));
    let status = status_of(&app).await;
    assert_eq!((status["enabled"].clone(), status["loaded"].clone()), (json!(false), json!(false)));
    let (code, _) = embed(&app, &["a"]).await;
    assert_eq!(code, StatusCode::INTERNAL_SERVER_ERROR);
}

/// A child that takes the connection and never says it is ready is given up at
/// the time for the whole start, not after its looks, and the launches after the
/// first are not tried once the time is used.
#[tokio::test]
async fn a_child_that_never_says_it_is_ready_is_given_up_at_the_deadline() {
    let Some(fake) = Fake::new(json!({"load_seconds": 1000})) else { return };
    let mut settings = fake.state(None).settings.clone();
    settings.ready = child::ReadyLimits { total: Duration::from_millis(1500), poll: Duration::from_millis(20) };
    let launch = Launch { program: fake.dir.join("llama-server"), label: "fake".into(), library_path: None, selection: None };
    let state = Arc::new(ServiceState::new(settings, vec![launch.clone(), launch.clone(), launch], None));
    let app = router(state);
    let started = Instant::now();
    let (code, _) = tokio::time::timeout(Duration::from_secs(20), embed(&app, &["a"])).await.expect("a child that never answers held the start for ever");
    assert_eq!(code, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(started.elapsed() < Duration::from_secs(6), "{:?}: the time was for the whole start", started.elapsed());
    let starts = fake.starts();
    assert_eq!(starts.len(), 1, "the other launches were tried after the time was used");
    assert!(!alive(starts[0]["pid"].as_u64().unwrap()), "the child that was given up is still there");
}

/// An unload that comes while the model is loading ends the start (the child
/// is killed) instead of waiting for it; that is not a child that cannot load,
/// so the next request starts one at once.
#[tokio::test]
async fn an_unload_ends_a_start_that_is_waiting_for_the_model() {
    let Some(fake) = Fake::new(json!({"load_seconds": 1000})) else { return };
    let app = router(fake.state(None));
    let request = {
        let app = app.clone();
        tokio::spawn(async move { embed(&app, &["a"]).await })
    };
    for _ in 0..100 {
        if !fake.starts().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(fake.starts().len(), 1, "the child was not started");
    let pid = fake.starts()[0]["pid"].as_u64().unwrap();
    let began = Instant::now();
    let (code, _) = tokio::time::timeout(Duration::from_secs(10), call(&app, Method::POST, "/api/ai/unload", None)).await.expect("the unload waited for the load of the model");
    assert_eq!(code, StatusCode::OK);
    assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    assert!(!alive(pid), "the child of the ended start is still there");
    let (code, _) = request.await.unwrap();
    assert_eq!(code, StatusCode::INTERNAL_SERVER_ERROR, "the request that was waiting for the start fails");
    assert_eq!(status_of(&app).await["loaded"], json!(false));

    fake.steer(json!({}));
    assert_eq!(embed(&app, &["b"]).await.0, StatusCode::OK, "an ended start is not held against the next one");
}

#[test]
fn the_pause_after_a_failed_start_doubles_to_a_limit_and_a_start_that_comes_up_clears_it() {
    let start = Instant::now();
    let mut backoff = StartBackoff::default();
    assert!(backoff.allows(start), "no start has failed");
    let mut pauses = Vec::new();
    for _ in 0..6 {
        backoff.failed(start);
        let pause = (0..=70u64).find(|seconds| backoff.allows(start + Duration::from_secs(*seconds))).unwrap();
        pauses.push(pause);
    }
    assert_eq!(pauses, [5, 10, 20, 40, 60, 60]);
    backoff.succeeded();
    assert!(backoff.allows(start));
    backoff.failed(start);
    assert!(!backoff.allows(start + Duration::from_secs(4)) && backoff.allows(start + Duration::from_secs(5)), "5 s again after a success");
}

/// The stop that comes during the start — the probes of the binaries take
/// seconds, and the process is PID 1 of its unit, which drops a signal that
/// nothing handles — ends the service at once: not after the probes, and not
/// by the 90 s of the unit's limit (early-sigterm-and-probe-warn-2026-11-15.md).
#[tokio::test]
async fn a_stop_during_the_start_ends_it_without_waiting_for_the_probes() {
    let (release, held) = std::sync::mpsc::channel::<()>();
    let stop = crate::process::StopSignal::unarmed();
    // The stop comes before the probes are over, and before the service asked.
    stop.request();
    let began = Instant::now();
    let abandoned = Arc::new(AtomicBool::new(false));
    let told = abandoned.clone();
    let ended = serve(
        stop,
        0,
        move || {
            let _ = held.recv_timeout(Duration::from_secs(20));
            Vec::new()
        },
        move || told.store(true, Ordering::Relaxed),
    )
    .await;
    assert!(abandoned.load(Ordering::Relaxed), "the probes were not told to end");
    assert!(ended.is_ok());
    assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
    let _ = release.send(());
}

/// A model that is still loading when the start is ended (a stop or an unload)
/// is not "did not come up": that is INFO. A child that gives up by itself
/// stays a WARN (interrupted-start-quiet-2026-11-15.md).
#[tokio::test]
async fn a_start_ended_while_the_model_loads_is_info_and_a_child_that_dies_is_warn() {
    let Some(fake) = Fake::new(json!({"load_seconds": 1000})) else { return };
    let logs = crate::test_logs::Logs::capture();
    let mut settings = fake.state(None).settings.clone();
    settings.ready = child::ReadyLimits { total: Duration::from_secs(60), poll: Duration::from_millis(20) };
    let launch = Launch { program: fake.dir.join("llama-server"), label: "fake".into(), library_path: None, selection: None };
    let http = reqwest::Client::new();
    let abort = Arc::new(AtomicBool::new(false));
    let ending = {
        let abort = abort.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(800)).await;
            abort.store(true, Ordering::Relaxed);
        })
    };
    let started = child::start_child(std::slice::from_ref(&launch), &settings, &http, &abort).await;
    ending.await.unwrap();
    assert!(started.is_none());
    let text = logs.text();
    assert!(text.contains("given up while it loaded"), "{text}");
    assert!(!text.contains("WARN") && !text.contains("did not come up"), "{text}");

    // A child that dies at its start by itself is a failure, as before.
    fake.steer(json!({"mode": "die_at_start"}));
    let calm = AtomicBool::new(false);
    assert!(child::start_child(&[launch], &settings, &http, &calm).await.is_none());
    let text = logs.text();
    assert!(text.contains("WARN") && text.contains("llama-server did not come up"), "{text}");
}

/// A stop that comes while a request waits for the model to load gives the
/// child up (killed and reaped) and ends the service within seconds.
#[tokio::test]
async fn a_stop_while_the_model_loads_kills_the_child_and_ends_the_service() {
    let Some(fake) = Fake::new(json!({"load_seconds": 1000})) else { return };
    let state = fake.state(None);
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = crate::process::StopSignal::unarmed();
    let serving = tokio::spawn(serve_state(stop.clone(), state, listener));
    let request = tokio::spawn(async move {
        reqwest::Client::new().post(format!("http://127.0.0.1:{port}/v1/embeddings")).json(&json!({"input": ["a"]})).send().await.map(|response| response.status())
    });
    for _ in 0..200 {
        if !fake.starts().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(fake.starts().len(), 1, "the child was not started");
    let pid = fake.starts()[0]["pid"].as_u64().unwrap();
    let began = Instant::now();
    stop.request();
    let ended = tokio::time::timeout(Duration::from_secs(8), serving).await.expect("the service did not end").unwrap();
    assert!(ended.is_ok());
    assert!(began.elapsed() < Duration::from_secs(4), "{:?}", began.elapsed());
    assert!(!alive(pid), "the child of the start is still there");
    assert_eq!(request.await.unwrap().unwrap(), reqwest::StatusCode::INTERNAL_SERVER_ERROR);
}
