//! The jobs over HTTP, against engines made in the tests: a separation, a
//! music and a YuE2-Turbo engine. The sound goes through the real ffmpeg of the
//! host, as the router runs it. A job is one request: the files go in it, and
//! the answer is a stream of events and the files the job made.

use crate::testing::{Env, JobAnswer, WIDE_FILES};
use axum::http::StatusCode;
use ai_router_core::ai_service_client::mock::{ace_step_music, png_bytes, timed_music, wav_bytes, Behavior, MockEngine};
use ai_router_core::ai_service_client::mock_turbo::{MockTurbo, TurboBehavior};
use serde_json::{json, Value};
use std::time::Duration;

const KEY: &str = "a-key-of-sixteen-chars";

struct Rig {
    env: Env,
    engine: MockEngine,
    turbo: MockTurbo,
}

async fn rig_with(separator: Value) -> Rig {
    let engine = MockEngine::start().await;
    let turbo = MockTurbo::start(KEY).await;
    let mut sep = json!({"service": "separator", "url": engine.url, "id": "sep", "group": "g1"});
    sep.as_object_mut().unwrap().extend(separator.as_object().cloned().unwrap_or_default());
    let env = Env::new(json!([
        sep,
        {"service": "music-gen", "url": engine.url, "id": "music", "group": "g2"},
        {"service": "yue2-turbo", "url": turbo.url, "id": "turbo", "group": "g3", "api_key": KEY}
    ]));
    engine.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
    turbo.set(TurboBehavior { polls_to_finish: 1, ..TurboBehavior::default() });
    Rig { env, engine, turbo }
}

async fn rig() -> Rig {
    rig_with(json!({})).await
}

fn song() -> Vec<u8> {
    wav_bytes(24_000)
}

/// The job asked for with `spec` and its one input, run to its end: the answer is a 200 whose parts say how it went.
async fn run(r: &Rig, token: &str, spec: Value, input: Option<(&str, &[u8])>) -> JobAnswer {
    let answer = r.env.job(token, spec.clone(), input).await;
    assert_eq!(answer.status, StatusCode::OK, "{spec}: {}", answer.text());
    answer.job()
}

fn separation() -> Value {
    json!({"kind": "separation", "model": "sep"})
}

/// What a job leaves in the work directory and in the store: nothing.
fn temp_files(r: &Rig) -> usize {
    std::fs::read_dir(r.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0)
}

/// The end of a job that was cut off is seen in what it leaves: the engine's job, the running count, the work files.
async fn settled(r: &Rig) {
    for _ in 0..1000 {
        if r.engine.jobs() == 0 && r.env.state.jobs.running() == 0 && temp_files(r) == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the job did not end: engine jobs {}, running {}, work files {}", r.engine.jobs(), r.env.state.jobs.running(), temp_files(r));
}

#[tokio::test]
async fn a_sound_is_separated_into_stems_that_come_in_the_answer() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let answer = r.env.job(&token, separation(), Some(("song.wav", &song()))).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert!(answer.header("content-type").unwrap().starts_with("multipart/mixed; boundary="));
    let job = answer.job();
    let events = job.events();
    assert_eq!(events[0], json!({"type": "progress", "state": "queued", "stage": "queued"}));
    assert!(events.iter().any(|event| event["type"] == "progress" && event["state"] == "running" && event["stage"] == "separating"), "{events:?}");
    assert!(job.is_done(), "{events:?}");
    assert_eq!(job.names(), ["vocals.wav", "instrumental.wav"]);
    for file in job.files() {
        assert_eq!(file.header("content-type"), Some("audio/wav"));
        let meta: Value = serde_json::from_str(file.header("x-ai-output-meta").unwrap()).unwrap();
        assert_eq!((meta["mime_type"].as_str(), meta["bytes"].as_u64()), (Some("audio/wav"), Some(file.body.len() as u64)));
        assert!(file.header("content-disposition").unwrap().starts_with("attachment; name=\""), "{:?}", file.header("content-disposition"));
        assert_eq!(&file.body[..4], b"RIFF");
    }
    // The engine was given the WAV the protocol says, made by ffmpeg: 16-bit stereo at 44.1 kHz.
    let sent = r.engine.last_audio("separate").unwrap();
    assert_eq!((&sent[..4], &sent[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
    assert_eq!((u16::from_le_bytes([sent[22], sent[23]]), u32::from_le_bytes([sent[24], sent[25], sent[26], sent[27]]), u16::from_le_bytes([sent[34], sent[35]])), (2, 44_100, 16));
    assert_eq!(r.engine.last_body("separate").unwrap()["model"], "two-stems", "the engine's first model");
    settled(&r).await;
    // Nothing of the caller's stays: no file in the work directory or under the data directory, no row of a job.
    let held: usize = std::fs::read_dir(r.env.state.files.root()).map(|entries| entries.flatten().map(|entry| std::fs::read_dir(entry.path()).map(|inner| inner.count()).unwrap_or(1)).sum()).unwrap_or(0);
    assert_eq!(held, 0, "the store holds no files");
}

/// A job is the request's alone: there is no job to ask about, list or delete afterwards.
#[tokio::test]
async fn a_job_is_not_kept_after_its_request() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let job = run(&r, &token, separation(), Some(("song.wav", &song()))).await;
    assert!(job.is_done());
    for (method, path) in [("GET", "/v1/jobs"), ("GET", "/v1/jobs/job_000000000000000000000000"), ("DELETE", "/v1/jobs/job_000000000000000000000000")] {
        let answer = r.env.send(&token, method, path, &[], None, Vec::new()).await;
        assert!(answer.status == StatusCode::NOT_FOUND || answer.status == StatusCode::METHOD_NOT_ALLOWED, "{method} {path}: {}", answer.status);
    }
    // And the request is refused as JSON, not as a job, when it is not multipart.
    let answer = r.env.post_json(&token, "/v1/jobs", &[], separation()).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_multipart"));
}

/// J1 of router-holds-no-files-2026-11-20.md: when the requests are over nothing of the caller's is under the data
/// directory's `files/` or in a table of `router.db` (the tokens, the rows, the bundles, the benchmarks and the
/// router's own secret are the router's, not the caller's).
#[tokio::test]
async fn nothing_of_the_caller_is_left_when_the_requests_are_over() {
    fn files_under(dir: &std::path::Path) -> usize {
        std::fs::read_dir(dir).map(|entries| entries.flatten().map(|entry| if entry.path().is_dir() { files_under(&entry.path()) } else { 1 }).sum()).unwrap_or(0)
    }
    let r = rig().await;
    let token = r.env.token("app", &WIDE_FILES.replace("\"memo\": true", "\"memo\": false"));
    let sound = song();
    assert!(run(&r, &token, separation(), Some(("song.wav", &sound))).await.is_done());
    assert!(run(&r, &token, json!({"kind": "cover", "params": {"tags": "rock", "lyrics": "la"}}), Some(("song.wav", &sound))).await.is_done());
    assert!(run(&r, &token, music(json!({"tags": "pop", "lyrics": "la"})), None).await.is_done());
    // A job whose caller left, and one that failed, leave nothing either.
    r.engine.set(Behavior { fail_jobs: true, polls_to_finish: 1, ..Behavior::default() });
    assert!(run(&r, &token, separation(), Some(("song.wav", &sound))).await.failure().is_some());
    settled(&r).await;
    assert_eq!(files_under(r.env.state.files.root()), 0, "no file under files/");
    let tables: Vec<String> = r.env.db.with(|conn| Ok(conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")?.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?)).unwrap();
    for table in tables.iter().filter(|name| !["tokens", "endpoints", "bundles", "benchmarks", "secrets"].contains(&name.as_str())) {
        let rows: i64 = r.env.db.with(|conn| Ok(conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))?)).unwrap();
        assert_eq!(rows, 0, "the table {table} holds a row of a request");
    }
    assert!(!tables.iter().any(|name| name == "files" || name == "blobs" || name == "jobs"), "{tables:?}");
}

/// A job that waits for the GPU group is `queued` with how many are ahead, one whose model is being loaded is
/// `loading`, and one at work is `running` (router-holds-no-files-2026-11-20.md W1).
#[tokio::test]
async fn a_job_tells_that_it_queues_and_that_it_loads() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let sound = song();
    // Another model of the machine's group (the separator's row is in `g1`) is in use.
    let held = ai_router_core::gpu_group::use_key_in(r.env.state.serving.gpu, &ai_router_core::arbiter::models::ModelKey::new("g1", "other", "x"), ai_router_core::arbiter::gpu::LeaseClass::UserJob, Duration::from_secs(5)).await.unwrap();
    let stream = r.env.job_stream(&token, separation(), Some(("song.wav", &sound))).await;
    for _ in 0..1000 {
        if r.env.state.serving.gpu.snapshot().iter().any(|group| group.model_waiting == 1) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(r.engine.requests("separate"), 0, "it waits for the device");
    drop(held);
    let answer = Env::finish(stream).await;
    let job = answer.job();
    assert!(job.is_done(), "{:?}", job.events());
    let states: Vec<(String, Option<u64>)> = job.events().iter().filter(|event| event["type"] == "progress").map(|event| (event["state"].as_str().unwrap().to_string(), event["ahead"].as_u64())).collect();
    assert!(states.contains(&("queued".to_string(), Some(0))), "told it queues, with nobody ahead: {states:?}");
    let loading = states.iter().position(|(state, _)| state == "loading").unwrap_or_else(|| panic!("told it loads: {states:?}"));
    let running = states.iter().position(|(state, _)| state == "running").expect("and then it runs");
    assert!(loading < running, "{states:?}");
    settled(&r).await;
}

/// The engine serves one job at a time: a second separation waits for the
/// first and goes through, and the engine is never refused with a 409.
#[tokio::test]
async fn a_second_separation_waits_for_the_first_and_goes_through() {
    let r = rig().await;
    // The first runs for about a second at the engine.
    r.engine.set(Behavior { polls_to_finish: 3, ..Behavior::default() });
    let token = r.env.token("app", WIDE_FILES);
    let sound = song();
    let (first, second) = tokio::join!(r.env.job(&token, separation(), Some(("song.wav", &sound))), async {
        // The first has the engine when the second is asked.
        for _ in 0..400 {
            if r.engine.requests("separate") >= 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        r.env.job(&token, separation(), Some(("song.wav", &sound))).await
    });
    for answer in [&first, &second] {
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        assert!(answer.job().is_done(), "{}", answer.text());
    }
    // The second said it waited (`queued`) until the engine was free.
    assert!(second.job().events().iter().filter(|event| event["state"] == "queued").count() >= 1);
    assert_eq!(r.engine.requests("separate"), 2, "then the engine was given the second");
    settled(&r).await;
}

/// The caller going away is the job's end: the engine's job is deleted, so it
/// does not go on with the GPU, and the token's place and the work files go.
#[tokio::test]
async fn a_caller_that_goes_away_stops_the_engine_and_frees_its_place() {
    let r = rig().await;
    r.engine.set(Behavior { polls_to_finish: 100_000, ..Behavior::default() });
    let token = r.env.token("app", r#"{"models": ["*"], "services": ["separation"], "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}, "rate_per_minute": 1000, "jobs": true, "memo": true}"#);
    let sound = song();
    let stream = r.env.job_stream(&token, separation(), Some(("song.wav", &sound))).await;
    assert_eq!(stream.status(), StatusCode::OK);
    // Waits are for a moment that comes, not for a time: a loaded machine (this test runs with the whole suite) is slow, so each
    // waits up to ten seconds and goes on the moment its condition holds.
    for _ in 0..1000 {
        if r.engine.jobs() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(r.engine.jobs(), 1, "the engine runs it");
    // The token's one place is taken: another job is refused while it runs.
    let refused = r.env.job(&token, separation(), Some(("song.wav", &sound))).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "too_many_running"));

    drop(stream);
    settled(&r).await;
    assert_eq!(r.engine.jobs(), 0, "the engine's job was deleted, so it does not go on with the GPU");
    // The place is free again.
    r.engine.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
    let mut again = r.env.job(&token, separation(), Some(("song.wav", &sound))).await;
    for _ in 0..1000 {
        if again.status != StatusCode::TOO_MANY_REQUESTS {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        again = r.env.job(&token, separation(), Some(("song.wav", &sound))).await;
    }
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    assert!(again.job().is_done());
}

/// A job that has not reached its engine yet ends with its caller too, and never does reach it.
#[tokio::test]
async fn a_job_waiting_for_its_turn_ends_with_its_caller() {
    let r = rig().await;
    r.engine.set(Behavior { polls_to_finish: 100_000, ..Behavior::default() });
    let token = r.env.token("app", WIDE_FILES);
    let sound = song();
    let first = r.env.job_stream(&token, separation(), Some(("song.wav", &sound))).await;
    // The first reaches the engine after ffmpeg has made its WAV, which takes longer on a loaded machine.
    for _ in 0..400 {
        if r.engine.requests("separate") >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let second = r.env.job_stream(&token, separation(), Some(("song.wav", &sound))).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(second);
    drop(first);
    settled(&r).await;
    assert_eq!(r.engine.requests("separate"), 1, "the one that ended before its turn never reached the engine");
}

/// A job that says nothing for a while says it is alive.
#[tokio::test]
async fn a_job_says_it_is_alive_while_it_waits_for_its_engine() {
    let mut r = rig().await;
    r.env.state.jobs = std::sync::Arc::new(crate::jobs::Jobs::with_heartbeat(Duration::from_millis(60)));
    r.env.app = crate::api::router(r.env.state.clone());
    r.engine.set(Behavior { polls_to_finish: 8, ..Behavior::default() });
    let token = r.env.token("app", WIDE_FILES);
    let job = run(&r, &token, separation(), Some(("song.wav", &song()))).await;
    assert!(job.is_done());
    assert!(job.events().iter().any(|event| event["type"] == "heartbeat"), "{:?}", job.events());
}

#[tokio::test]
async fn a_job_that_cannot_be_made_is_refused_with_a_code() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let sound = song();
    let picture = png_bytes(8, 8);
    let ask = |spec: Value, input: Option<(&'static str, Vec<u8>)>| {
        let (env, token) = (&r.env, token.clone());
        async move { env.job(&token, spec, input.as_ref().map(|(name, bytes)| (*name, bytes.as_slice()))).await }
    };
    let (song_in, picture_in) = (Some(("song.wav", sound.clone())), Some(("a.png", picture.clone())));
    for (spec, input, status, code) in [
        (json!({"kind": "dance"}), None, 400, "invalid_kind"),
        (json!({"kind": "separation", "model": "sep"}), None, 400, "input_missing"),
        (json!({"kind": "separation", "model": "sep"}), picture_in.clone(), 415, "unsupported_media"),
        (json!({"kind": "music", "params": {"tags": "pop"}}), song_in.clone(), 400, "input_not_expected"),
        (json!({"kind": "separation", "model": "sep", "params": {"separation_model": "four-stems"}}), song_in.clone(), 400, "unknown_separation_model"),
        (json!({"kind": "separation", "model": "sep", "params": {"stems": ["drums"]}}), song_in.clone(), 400, "invalid_stems"),
        (json!({"kind": "separation", "model": "sep", "params": {"surprise": 1}}), song_in.clone(), 400, "invalid_params"),
        (json!({"kind": "separation", "model": "sep", "priority": "now"}), song_in.clone(), 400, "invalid_priority"),
        (json!({"kind": "separation", "model": "nowhere"}), song_in.clone(), 404, "model_not_found"),
        (json!({"kind": "upscale"}), picture_in.clone(), 503, "model_down"),
        (json!({"kind": "separation", "model": "sep", "extra": true}), song_in.clone(), 400, "invalid_spec"),
        (json!({"kind": "separation", "model": "sep", "input": {"file_id": "file_0"}}), song_in.clone(), 400, "invalid_spec"),
    ] {
        let answer = ask(spec.clone(), input).await;
        assert_eq!((answer.status.as_u16(), answer.code().as_str()), (status, code), "{spec}");
    }
    // A request with no `spec` part, and one whose input comes twice.
    let answer = r.env.post_form(&token, "/v1/jobs", &[], &[crate::testing::Part::File("input", "song.wav", &sound)]).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "spec_missing"));
    let spec = separation().to_string();
    let answer = r.env.post_form(&token, "/v1/jobs", &[], &[crate::testing::Part::Text("spec", &spec), crate::testing::Part::File("input", "a.wav", &sound), crate::testing::Part::File("input", "b.wav", &sound)]).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "too_many_files"));
    assert_eq!(r.engine.requests("separate"), 0, "nothing reached the engine");
    assert_eq!(temp_files(&r), 0, "what was refused left nothing");
    // The row's admin allows the models a user may ask for.
    let allowing = rig_with(json!({"allowed_models": ["two-stems", "four-stems"]})).await;
    let token = allowing.env.token("app", WIDE_FILES);
    let four = run(&allowing, &token, json!({"kind": "separation", "model": "sep", "params": {"separation_model": "four-stems", "stems": ["drums", "bass"]}}), Some(("song.wav", &sound))).await;
    assert!(four.is_done());
    assert_eq!(four.names(), ["drums.wav", "bass.wav"]);
}

#[tokio::test]
async fn the_policy_and_the_class_are_kept() {
    let r = rig().await;
    let sound = song();
    let without = r.env.token("without", r#"{"models": ["*"], "services": ["llm"], "jobs": true}"#);
    assert_eq!(r.env.job(&without, separation(), Some(("song.wav", &sound))).await.code(), "service_not_allowed");
    let bare = r.env.token("bare", r#"{"models": ["*"], "services": ["separation"]}"#);
    let refused = r.env.job(&bare, separation(), Some(("song.wav", &sound))).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "jobs_not_allowed"), "a token whose policy gives no jobs has none");
    let token = r.env.token("app", WIDE_FILES);
    let batch = r.env.job_with(&token, &[("x-ai-priority", "batch")], separation(), Some(("song.wav", &sound))).await;
    assert_eq!((batch.status, batch.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "window_required"));
    // A job is a user's job unless it says otherwise, and is brought down to
    // the token's most urgent class.
    let capped = r.env.token("capped", r#"{"models": ["*"], "services": ["separation"], "max_class": "batch", "jobs": true, "memo": true}"#);
    let held = r.env.job(&capped, separation(), Some(("song.wav", &sound))).await;
    assert_eq!((held.status, held.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "window_required"), "a token that may not ask for more than batch has jobs under a window");
}

#[tokio::test]
async fn an_engine_that_fails_makes_a_failed_job_without_its_words() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    for behavior in [Behavior { fail_jobs: true, polls_to_finish: 1, ..Behavior::default() }, Behavior { wrong_magic: true, polls_to_finish: 1, ..Behavior::default() }, Behavior { longer_than_said: true, polls_to_finish: 1, ..Behavior::default() }] {
        r.engine.set(behavior);
        let job = run(&r, &token, separation(), Some(("song.wav", &song()))).await;
        assert_eq!(job.failure().as_deref(), Some("engine_failed"), "{:?}", job.events());
        assert!(!format!("{:?}", job.events()).contains("out of memory"));
        assert!(job.files().is_empty());
    }
    settled(&r).await;
}

// ------------------------------------------------------------- music

fn music(params: Value) -> Value {
    json!({"kind": "music", "model": "music", "params": params})
}

#[tokio::test]
async fn a_song_and_its_score_are_made() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let done = run(&r, &token, music(json!({"tags": "j-pop, piano", "lyrics": "[verse]\nla la", "seed": 5, "plan": "full"})), None).await;
    assert!(done.is_done(), "{:?}", done.events());
    assert_eq!(done.names(), ["music-1.wav", "score-1.abc"]);
    let types: Vec<_> = done.files().iter().map(|file| file.header("content-type").unwrap().to_string()).collect();
    assert_eq!(types, ["audio/wav", "text/vnd.abc"]);
    let score = String::from_utf8(done.files()[1].body.clone()).unwrap();
    assert!(score.starts_with("X:1"), "{score}");
    let sent = r.engine.last_body("generate").unwrap();
    assert_eq!((sent["tags"].as_str(), sent["seed"].as_u64(), sent["plan"].as_str(), sent["duration"].is_null()), (Some("j-pop, piano"), Some(5), Some("full"), true));
    assert!(done.warnings().is_empty());
    settled(&r).await;
    // An engine that cut the song at its limit says so.
    r.engine.set(Behavior { polls_to_finish: 1, truncated: true, ..Behavior::default() });
    let cut = run(&r, &token, music(json!({"tags": "pop", "lyrics": "la"})), None).await;
    assert_eq!(cut.warnings(), ["truncated"]);
}

#[tokio::test]
async fn a_song_the_engine_cannot_make_is_refused_before_it_waits() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let ask = |params: Value| {
        let (env, token) = (&r.env, token.clone());
        async move { env.job(&token, music(params), None).await }
    };
    for (params, code) in [
        (json!({"tags": "pop"}), "lyrics_required"),
        (json!({"tags": " ", "lyrics": "la"}), "invalid_tags"),
        (json!({"tags": "pop", "lyrics": "la", "duration": 30}), "duration_not_accepted"),
        (json!({"tags": "pop", "lyrics": "la", "plan": "everything"}), "invalid_plan"),
        (json!({"tags": "pop", "lyrics": "la", "candidates": 2}), "candidates_not_supported"),
        (json!({"tags": "pop", "lyrics": "la", "candidates": 0}), "invalid_candidates"),
        (json!({"tags": "pop", "lyrics": "la".repeat(9000)}), "invalid_lyrics"),
        (json!({"lyrics": "la"}), "invalid_params"),
    ] {
        assert_eq!(ask(params.clone()).await.code(), code, "{params}");
    }
    // An engine that makes the asked length, with no score.
    r.engine.set(Behavior { music: Some(timed_music()), polls_to_finish: 1, ..Behavior::default() });
    for (params, code) in [
        (json!({"tags": "pop"}), "duration_required"),
        (json!({"tags": "pop", "duration": 4}), "invalid_duration"),
        (json!({"tags": "pop", "duration": 500}), "invalid_duration"),
        (json!({"tags": "pop", "duration": 30, "plan": "full"}), "plan_not_supported"),
        (json!({"tags": "pop", "duration": 30, "score": "X:1"}), "score_not_supported"),
        (json!({"tags": "pop", "duration": 30, "only_score": true}), "only_score_not_supported"),
    ] {
        assert_eq!(ask(params.clone()).await.code(), code, "{params}");
    }
    assert_eq!(r.engine.requests("generate"), 0, "none of them reached the engine");
    let ok = ask(json!({"tags": "pop", "duration": 30})).await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.text());
    let done = ok.job();
    assert!(done.is_done(), "{:?}", done.events());
    assert_eq!(done.files().len(), 1, "a sound, and no score from an engine that makes none");
    assert_eq!(r.engine.requests("generate"), 1, "the one that was accepted");
}

/// ACE-Step 1.5 behind its layer (sskrc/ai-router#26; ace-step-music-gen-2026-12-12.md): a
/// `music-gen` row whose engine makes the seconds it is asked, 10 to 240, with no score, an
/// instrumental for no lyrics, no covers, and no progress until it is done. The score's ways are
/// refused before the engine is asked; a song of no lyrics is its one sound.
#[tokio::test]
async fn an_engine_of_seconds_and_no_scores_makes_a_sound_alone() {
    let r = rig().await;
    r.engine.set(Behavior { music: Some(ace_step_music()), no_progress: true, polls_to_finish: 3, ..Behavior::default() });
    let token = r.env.token("app", WIDE_FILES);
    for (params, code) in [
        (json!({"tags": "lofi"}), "duration_required"),
        (json!({"tags": "lofi", "duration": 5}), "invalid_duration"),
        (json!({"tags": "lofi", "duration": 9}), "invalid_duration"),
        (json!({"tags": "lofi", "duration": 121}), "invalid_duration"),
        (json!({"tags": "lofi", "duration": 30, "plan": "melody"}), "plan_not_supported"),
        (json!({"tags": "lofi", "duration": 30, "score": "X:1\nK:C\n"}), "score_not_supported"),
        (json!({"tags": "lofi", "duration": 30, "only_score": true}), "only_score_not_supported"),
    ] {
        assert_eq!(r.env.job(&token, music(params.clone()), None).await.code(), code, "{params} (the engine's shortest is 10, the row's longest 120)");
    }
    let cover = r.env.job(&token, json!({"kind": "cover", "engine": "music-gen", "model": "music", "params": {"tags": "lofi"}}), Some(("song.wav", &song()))).await;
    assert_eq!(cover.code(), "audio_input_not_supported");
    assert_eq!(r.engine.requests("generate"), 0, "none of them reached the engine");
    let done = run(&r, &token, music(json!({"tags": "lofi, piano", "duration": 10, "seed": 9})), None).await;
    assert!(done.is_done(), "{:?}", done.events());
    assert_eq!(done.names(), ["music-1.wav"], "a sound, and no score");
    assert!(done.events().iter().all(|event| event.get("progress").is_none_or(|progress| progress.is_null() || progress == 1.0)), "no progress is said, and none is made up: {:?}", done.events());
    let sent = r.engine.last_body("generate").unwrap();
    assert_eq!(sent, json!({"tags": "lofi, piano", "lyrics": null, "duration": 10, "seed": 9, "plan": null, "score": null, "only_score": false}));
    settled(&r).await;
    let sung = run(&r, &token, music(json!({"tags": "j-pop", "lyrics": "[verse]\nla la", "duration": 120})), None).await;
    assert_eq!(sung.names(), ["music-1.wav"]);
}

/// A quality (sskrc/ai-router#27; music-gen-yue2-recommendations-2026-12-14.md): one of the
/// protocol's steps, to an engine that says it takes it, sent as asked; none asked, no field sent.
/// Refused before the engine is asked when the step is not the protocol's or the engine says none,
/// for a song and a cover alike.
#[tokio::test]
async fn a_quality_is_asked_only_of_an_engine_that_takes_it() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let cover = |quality: &str| json!({"kind": "cover", "engine": "music-gen", "model": "music", "params": {"tags": "pop", "lyrics": "la", "quality": quality}});
    for (job, code) in [
        (music(json!({"tags": "pop", "lyrics": "la", "quality": "best"})), "invalid_quality"),
        (music(json!({"tags": "pop", "lyrics": "la", "quality": "high"})), "quality_not_supported"),
    ] {
        assert_eq!(r.env.job(&token, job.clone(), None).await.code(), code, "{job}");
    }
    let mut caps = ai_router_core::ai_service_client::mock::yue2_music();
    caps["qualities"] = json!(["draft", "high"]);
    caps["audio_input"] = json!(true);
    r.engine.set(Behavior { music: Some(caps), polls_to_finish: 1, ..Behavior::default() });
    assert_eq!(r.env.job(&token, music(json!({"tags": "pop", "lyrics": "la", "quality": "standard"})), None).await.code(), "quality_not_supported", "a step it does not name");
    assert_eq!(r.env.job(&token, cover("best"), Some(("song.wav", &song()))).await.code(), "invalid_quality");
    assert_eq!(r.engine.requests("generate"), 0, "none of them reached the engine");

    let done = run(&r, &token, music(json!({"tags": "pop", "lyrics": "la", "quality": "High"})), None).await;
    assert!(done.is_done(), "{:?}", done.events());
    assert_eq!(r.engine.last_body("generate").unwrap()["quality"], "high");
    settled(&r).await;
    let plain = run(&r, &token, music(json!({"tags": "pop", "lyrics": "la"})), None).await;
    assert!(plain.is_done(), "{:?}", plain.events());
    assert!(r.engine.last_body("generate").unwrap().get("quality").is_none(), "none asked, none sent");
    settled(&r).await;
    let covered = run(&r, &token, cover("draft"), Some(("song.wav", &song()))).await;
    assert!(covered.is_done(), "{:?}", covered.events());
    assert_eq!(r.engine.last_body("generate").unwrap()["quality"], "draft");
}

// ------------------------------------------------------------- cover

#[tokio::test]
async fn a_cover_is_made_by_turbo_from_a_flac_of_the_recording() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let sound = song();
    let input = Some(("song.wav", sound.as_slice()));
    let done = run(&r, &token, json!({"kind": "cover", "params": {"tags": "rock", "lyrics": "[verse]\nla", "seed": 3}}), input).await;
    assert!(done.is_done(), "{:?}", done.events());
    assert_eq!(done.names()[0], "music-1.flac");
    assert_eq!(done.files()[0].header("content-type"), Some("audio/flac"));
    let sent = r.turbo.cover_audio().unwrap();
    assert_eq!(&sent[..4], b"fLaC", "the engine is given FLAC, not the caller's file");
    assert_eq!(r.turbo.last_body("cover").unwrap()["style"], "rock");
    settled(&r).await;
    // Only the row of YuE2-Turbo makes a cover, and it needs words.
    let wrong = r.env.job(&token, json!({"kind": "cover", "model": "music", "params": {"tags": "rock", "lyrics": "la"}}), input).await;
    assert_eq!((wrong.status, wrong.code().as_str()), (StatusCode::NOT_FOUND, "model_not_found"));
    assert_eq!(r.env.job(&token, json!({"kind": "cover", "params": {"tags": "rock", "lyrics": " "}}), input).await.code(), "lyrics_required");
    assert_eq!(r.env.job(&token, json!({"kind": "cover", "params": {"tags": "rock"}}), input).await.code(), "lyrics_required");
    // Turbo's failure is a failed job.
    r.turbo.set(TurboBehavior { polls_to_finish: 1, fail_with: Some("oom".to_string()), ..TurboBehavior::default() });
    let bad = run(&r, &token, json!({"kind": "cover", "params": {"tags": "rock", "lyrics": "la"}}), input).await;
    assert_eq!(bad.failure().as_deref(), Some("engine_failed"));
}

/// An engine whose lyrics make the length but which stops at the seconds it is
/// asked for (`length: capped`): `duration` may be given, within 5 and the
/// longest of the row, and goes to the engine; or left out.
#[tokio::test]
async fn a_capped_engine_takes_the_longest_seconds_or_none() {
    let r = rig().await;
    r.engine.set(Behavior {
        music: Some(json!({"length": "capped", "max_seconds": 300, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": true, "audio_input": false})),
        polls_to_finish: 1,
        ..Behavior::default()
    });
    let token = r.env.token("app", WIDE_FILES);
    for (params, code) in [(json!({"tags": "pop", "duration": 4}), "invalid_duration"), (json!({"tags": "pop", "duration": 121}), "invalid_duration")] {
        assert_eq!(r.env.job(&token, music(params.clone()), None).await.code(), code, "{params} (the row's longest is 120 seconds)");
    }
    assert_eq!(r.engine.requests("generate"), 0, "none of them reached the engine");
    let capped = run(&r, &token, music(json!({"tags": "pop", "duration": 30})), None).await;
    assert!(capped.is_done(), "{:?}", capped.events());
    assert_eq!(r.engine.last_body("generate").unwrap()["duration"].as_u64(), Some(30));
    settled(&r).await;
    let longest = run(&r, &token, music(json!({"tags": "pop", "lyrics": "la"})), None).await;
    assert!(longest.is_done(), "{:?}", longest.events());
    assert!(r.engine.last_body("generate").unwrap()["duration"].is_null(), "no seconds: the engine's longest");
}

#[tokio::test]
async fn a_cover_with_only_score_transcribes_without_tags_or_lyrics() {
    let r = rig().await;
    r.engine.set(Behavior {
        music: Some(json!({"length": "lyrics", "max_seconds": 360, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": false, "audio_input": true})),
        polls_to_finish: 1,
        ..Behavior::default()
    });
    let token = r.env.token("app", WIDE_FILES);
    let done = run(&r, &token, json!({"kind": "cover", "engine": "music-gen", "model": "music", "params": {"plan": "melody", "only_score": true}}), Some(("song.wav", &song()))).await;
    assert!(done.is_done(), "{:?}", done.events());
    assert_eq!(done.names(), ["score-1.abc"]);
    assert_eq!(done.files()[0].header("content-type"), Some("text/vnd.abc"));
    let body = r.engine.last_body("generate").unwrap();
    assert_eq!(body["only_score"], true);
    assert_eq!(body["plan"], "melody");
    assert!(body["lyrics"].is_null());
}

/// A score of a recording written as events (JSON) and MIDI (music-gen-transcribe-formats-2026-12-14.md):
/// asked of an engine whose way of transcribing says it, with the mode and the format; the files are
/// named by what they are. ABC stays the protocol's way, and what no engine said is refused before
/// the engine is asked; outputs that lie about their kind fail the job.
#[tokio::test]
async fn a_recording_is_written_as_json_and_midi_by_an_engine_that_says_it() {
    let r = rig().await;
    let caps = json!({"length": "capped", "max_seconds": 300, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": true, "audio_input": true});
    r.engine.set(Behavior { music: Some(caps.clone()), polls_to_finish: 1, ..Behavior::default() });
    let token = r.env.token("app", WIDE_FILES);
    let sound = song();
    let cover = |params: Value| json!({"kind": "cover", "engine": "music-gen", "model": "music", "params": params});
    for (params, code) in [
        (json!({"only_score": true, "score_format": "json"}), "score_format_not_supported"),
        (json!({"only_score": true, "score_format": "musicxml"}), "invalid_score_format"),
        (json!({"tags": "rock", "lyrics": "la", "score_format": "abc"}), "invalid_score_format"),
    ] {
        assert_eq!(r.env.job(&token, cover(params.clone()), Some(("song.wav", &sound))).await.code(), code, "{params}");
    }
    assert_eq!(r.engine.requests("generate") + r.engine.requests("transcribe"), 0, "none reached the engine");
    // ABC asked by name is the protocol's way, as before.
    let abc = run(&r, &token, cover(json!({"only_score": true, "score_format": "abc", "plan": "full"})), Some(("song.wav", &sound))).await;
    assert_eq!(abc.names(), ["score-1.abc"]);
    assert_eq!(r.engine.requests("transcribe"), 0);
    settled(&r).await;

    let transcribing = |wrong_magic| Behavior { music: Some(caps.clone()), transcribe: Some(ai_router_core::ai_service_client::mock::yue2_transcribe()), polls_to_finish: 1, wrong_magic, ..Behavior::default() };
    r.engine.set(transcribing(false));
    let all = run(&r, &token, cover(json!({"only_score": true, "score_format": "all"})), Some(("song.wav", &sound))).await;
    assert!(all.is_done(), "{:?}", all.events());
    assert_eq!(all.names(), ["score-1.abc", "score-1.json", "score-1.mid"]);
    let types: Vec<_> = all.files().iter().map(|file| file.header("content-type").unwrap().to_string()).collect();
    assert_eq!(types, ["text/vnd.abc", "application/json", "audio/midi"]);
    assert!(serde_json::from_slice::<Value>(&all.files()[1].body).unwrap()["notes"].is_array());
    assert!(all.files()[2].body.starts_with(b"MThd"));
    assert_eq!(r.engine.last_body("transcribe").unwrap(), json!({"mode": "full", "format": "all", "recordings": 1}), "mode and format always sent");
    settled(&r).await;
    let midi = run(&r, &token, cover(json!({"only_score": true, "score_format": "midi", "plan": "melody"})), Some(("song.wav", &sound))).await;
    assert_eq!(midi.names(), ["score-1.mid"], "named score by the engine, a MIDI file by its kind");
    assert_eq!(r.engine.last_body("transcribe").unwrap()["mode"], "melody");
    settled(&r).await;
    r.engine.set(transcribing(true));
    let lie = run(&r, &token, cover(json!({"only_score": true, "score_format": "midi"})), Some(("song.wav", &sound))).await;
    assert_eq!(lie.failure().as_deref(), Some("engine_failed"), "{:?}", lie.events());
}

#[tokio::test]
async fn a_cover_allows_empty_lyrics_when_lyrics_are_not_required() {
    let r = rig().await;
    r.engine.set(Behavior {
        music: Some(json!({"length": "lyrics", "max_seconds": 360, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": true, "audio_input": true})),
        polls_to_finish: 1,
        ..Behavior::default()
    });
    let token = r.env.token("app", WIDE_FILES);
    let sound = song();
    for params in [json!({"tags": "jazz", "lyrics": ""}), json!({"tags": "jazz", "lyrics": "   "}), json!({"tags": "jazz"})] {
        let done = run(&r, &token, json!({"kind": "cover", "engine": "music-gen", "model": "music", "params": params}), Some(("song.wav", &sound))).await;
        assert!(done.is_done(), "{:?}", done.events());
        assert!(r.engine.last_body("generate").unwrap()["lyrics"].is_null());
    }
    let transcribe = run(&r, &token, json!({"kind": "cover", "engine": "music-gen", "model": "music", "params": {"plan": "melody", "only_score": true, "lyrics": "  "}}), Some(("song.wav", &sound))).await;
    assert!(transcribe.is_done(), "{:?}", transcribe.events());
    assert!(r.engine.last_body("generate").unwrap()["lyrics"].is_null());
}

// ------------------------------------------------------------- image

async fn image_rig(extra: Value) -> (Env, MockEngine) {
    let engine = MockEngine::start().await;
    let mut row = json!({"service": "image-gen", "url": engine.url, "id": "pictures", "group": "g1"});
    row.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
    let env = Env::new(json!([row]));
    (env, engine)
}

#[tokio::test]
async fn an_image_job_reports_progress_and_sends_png_outputs() {
    let (env, engine) = image_rig(json!({})).await;
    engine.set(Behavior { polls_to_finish: 3, ..Behavior::default() });
    let token = env.token("app", WIDE_FILES);
    let answer = env.job(&token, json!({"kind": "image", "params": {"prompt": "a lighthouse", "negative_prompt": "blur", "size": "256x128", "n": 2, "seed": 7, "steps": 20}}), None).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let job = answer.job();
    assert!(job.is_done(), "{:?}", job.events());
    let events = job.events();
    let fractions: Vec<f64> = events.iter().filter(|event| event["state"] == "running").filter_map(|event| event["progress"].as_f64()).filter(|fraction| *fraction > 0.0 && *fraction < 1.0).collect();
    assert!(!fractions.is_empty(), "running job reported fractional progress: {events:?}");
    assert!(events.iter().any(|event| event["stage"] == "working"));
    assert_eq!(job.names(), ["image-1.png", "image-2.png"]);
    for file in job.files() {
        assert_eq!(file.header("content-type"), Some("image/png"));
        assert_eq!(file.body, png_bytes(256, 128));
    }
    let sent = engine.last_body("generate").unwrap();
    assert_eq!((sent["prompt"].as_str(), sent["width"].as_u64(), sent["height"].as_u64(), sent["count"].as_u64()), (Some("a lighthouse"), Some(256), Some(128), Some(2)));
    assert_eq!((sent["seed"].as_u64(), sent["steps"].as_u64(), sent["negative"].as_str()), (Some(7), Some(20), Some("blur")));
    assert_eq!(engine.jobs(), 0);
}

#[tokio::test]
async fn an_image_job_rejects_invalid_params_and_row_limits() {
    let (env, engine) = image_rig(json!({"max_images": 2, "max_image_side": 512})).await;
    let token = env.token("app", WIDE_FILES);
    let picture = png_bytes(64, 64);
    let given = Some(("in.png", picture.as_slice()));
    for (spec, input, code) in [
        (json!({"kind": "image", "params": {"prompt": "x"}}), given, "input_not_expected"),
        (json!({"kind": "image", "params": {"prompt": "  "}}), None, "invalid_prompt"),
        (json!({"kind": "image", "params": {"prompt": "x", "n": 0}}), None, "invalid_n"),
        (json!({"kind": "image", "params": {"prompt": "x", "n": 9}}), None, "invalid_n"),
        (json!({"kind": "image", "params": {"prompt": "x", "n": 3}}), None, "n_over_limit"),
        (json!({"kind": "image", "params": {"prompt": "x", "size": "513x512"}}), None, "invalid_size"),
        (json!({"kind": "image", "params": {"prompt": "x", "size": "1024x512"}}), None, "size_over_limit"),
        (json!({"kind": "image", "params": {"prompt": "x", "steps": 0}}), None, "invalid_steps"),
    ] {
        assert_eq!(env.job(&token, spec.clone(), input).await.code(), code, "{spec}");
    }
    assert_eq!(engine.requests("generate"), 0);
}

#[tokio::test]
async fn an_image_job_whose_caller_goes_away_stops_the_engine_and_keeps_nothing() {
    let (env, engine) = image_rig(json!({})).await;
    engine.set(Behavior { polls_to_finish: 20, ..Behavior::default() });
    let token = env.token("app", WIDE_FILES);
    let stream = env.job_stream(&token, json!({"kind": "image", "params": {"prompt": "a lighthouse"}}), None).await;
    assert_eq!(stream.status(), StatusCode::OK);
    for _ in 0..200 {
        if engine.jobs() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(engine.jobs(), 1);
    drop(stream);
    for _ in 0..200 {
        if engine.jobs() == 0 && env.state.jobs.running() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(engine.jobs(), 0);
    assert_eq!(env.state.jobs.running(), 0);
}
