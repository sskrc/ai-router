//! The jobs over HTTP, against engines made in the tests: a separation, a
//! music and a YuE2-Turbo engine. The sound goes through the real ffmpeg of the
//! host, as the router runs it.

use crate::testing::{Answer, Env, WIDE_FILES};
use axum::http::StatusCode;
use ai_router_core::ai_service_client::mock::{png_bytes, timed_music, wav_bytes, Behavior, MockEngine};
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

async fn start(r: &Rig, token: &str, body: Value) -> Answer {
    r.env.post_json(token, "/v1/jobs", &[], body).await
}

fn separation(file: &str) -> Value {
    json!({"kind": "separation", "input": {"file_id": file}, "model": "sep"})
}

/// The job, asked about until it is over (or until it is `state`).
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

fn temp_files(r: &Rig) -> usize {
    std::fs::read_dir(r.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0)
}

#[tokio::test]
async fn a_sound_is_separated_into_stems_that_are_files_of_the_token() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "song.wav", &song()).await;
    let started = start(&r, &token, separation(&file)).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
    let job = started.json();
    let id = job["id"].as_str().unwrap();
    assert!(id.starts_with("job_") && id.len() == 28, "{id}");
    assert_eq!((job["object"].as_str(), job["kind"].as_str(), job["state"].as_str()), (Some("job"), Some("separation"), Some("queued")));

    let done = until(&r, &token, id, &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["progress"], 1.0);
    let outputs = done["outputs"].as_array().unwrap();
    assert_eq!(outputs.iter().map(|output| output["name"].as_str().unwrap()).collect::<Vec<_>>(), ["vocals.wav", "instrumental.wav"]);
    for output in outputs {
        let content = r.env.get(&token, &format!("/v1/files/{}/content", output["file_id"].as_str().unwrap())).await;
        assert_eq!((content.status, content.header("content-type").as_deref()), (StatusCode::OK, Some("audio/wav")));
        assert_eq!(content.body.len() as u64, output["bytes"].as_u64().unwrap());
    }
    // The engine was given the WAV the protocol says, made by ffmpeg: 16-bit stereo at 44.1 kHz.
    let sent = r.engine.last_audio("separate").unwrap();
    assert_eq!((&sent[..4], &sent[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
    assert_eq!((u16::from_le_bytes([sent[22], sent[23]]), u32::from_le_bytes([sent[24], sent[25], sent[26], sent[27]]), u16::from_le_bytes([sent[34], sent[35]])), (2, 44_100, 16));
    assert_eq!(r.engine.last_body("separate").unwrap()["model"], "two-stems", "the engine's first model");
    assert_eq!(r.engine.jobs(), 0, "the engine let the job go");
    assert_eq!(temp_files(&r), 0, "nothing of the work stays on the disk");
    // The job is listed, and goes with what it made.
    assert_eq!(r.env.get(&token, "/v1/jobs").await.json()["data"].as_array().unwrap().len(), 1);
    let deleted = r.env.delete(&token, &format!("/v1/jobs/{id}")).await;
    assert_eq!(deleted.json(), json!({"id": id, "object": "job", "deleted": true}));
    assert_eq!(r.env.get(&token, &format!("/v1/jobs/{id}")).await.status, StatusCode::NOT_FOUND);
    let stem = outputs[0]["file_id"].as_str().unwrap();
    assert_eq!(r.env.get(&token, &format!("/v1/files/{stem}")).await.status, StatusCode::NOT_FOUND, "what it made goes with it");
}

/// A job and what it made are the token's alone.
#[tokio::test]
async fn another_token_cannot_see_stop_or_read_a_job() {
    let r = rig().await;
    let (mine, theirs) = (r.env.token("mine", WIDE_FILES), r.env.token("theirs", WIDE_FILES));
    let file = r.env.upload(&mine, "song.wav", &song()).await;
    let id = start(&r, &mine, separation(&file)).await.json()["id"].as_str().unwrap().to_string();
    let done = until(&r, &mine, &id, &["done"]).await;
    assert_eq!(r.env.get(&theirs, &format!("/v1/jobs/{id}")).await.code(), "job_not_found");
    assert_eq!(r.env.delete(&theirs, &format!("/v1/jobs/{id}")).await.code(), "job_not_found");
    assert_eq!(r.env.get(&theirs, "/v1/jobs").await.json()["data"], json!([]));
    let stem = done["outputs"][0]["file_id"].as_str().unwrap();
    assert_eq!(r.env.get(&theirs, &format!("/v1/files/{stem}/content")).await.code(), "file_not_found");
    // The other token cannot use the first one's file as the input of a job either.
    let stolen = start(&r, &theirs, separation(&file)).await;
    assert_eq!((stolen.status, stolen.code().as_str()), (StatusCode::NOT_FOUND, "file_not_found"));
    assert_eq!(r.env.get(&mine, &format!("/v1/jobs/{id}")).await.json()["state"], "done", "still there");
}

/// The engine serves one job at a time: a second separation waits for the
/// first and goes through, and the engine is never refused with a 409.
#[tokio::test]
async fn a_second_separation_waits_for_the_first_and_goes_through() {
    let r = rig().await;
    // The first runs for about a second at the engine.
    r.engine.set(Behavior { polls_to_finish: 3, ..Behavior::default() });
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "song.wav", &song()).await;
    let first = start(&r, &token, separation(&file)).await.json()["id"].as_str().unwrap().to_string();
    until(&r, &token, &first, &["running"]).await;
    let second = start(&r, &token, separation(&file)).await.json()["id"].as_str().unwrap().to_string();
    // The first reaches the engine after ffmpeg has made its WAV, which takes longer on a loaded machine.
    for _ in 0..400 {
        if r.engine.requests("separate") >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.engine.requests("separate"), 1, "the engine has the first only");
    let waiting = r.env.get(&token, &format!("/v1/jobs/{second}")).await.json();
    assert_eq!((waiting["state"].as_str(), waiting["stage"].as_str()), (Some("queued"), Some("queued")), "the second waits at the router");
    assert_eq!(until(&r, &token, &first, &["done", "failed"]).await["state"], "done");
    assert_eq!(until(&r, &token, &second, &["done", "failed"]).await["state"], "done");
    assert_eq!(r.engine.requests("separate"), 2, "then the engine was given the second");
}

#[tokio::test]
async fn a_job_that_is_deleted_stops_the_engine_and_frees_its_place() {
    let r = rig().await;
    r.engine.set(Behavior { polls_to_finish: 100_000, ..Behavior::default() });
    let token = r.env.token("app", r#"{"models": ["*"], "services": ["separation"], "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}, "rate_per_minute": 1000, "files_bytes": 104857600, "files_ttl_seconds": 3600}"#);
    let file = r.env.upload(&token, "song.wav", &song()).await;
    let id = start(&r, &token, separation(&file)).await.json()["id"].as_str().unwrap().to_string();
    until(&r, &token, &id, &["running"]).await;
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
    let refused = start(&r, &token, separation(&file)).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "too_many_running"));

    assert_eq!(r.env.delete(&token, &format!("/v1/jobs/{id}")).await.status, StatusCode::OK);
    assert_eq!(r.env.get(&token, &format!("/v1/jobs/{id}")).await.status, StatusCode::NOT_FOUND);
    // `running` forgets a job as it is deleted, so the end of its task is seen in what it leaves: the engine's job and its WAV.
    for _ in 0..400 {
        if r.engine.jobs() == 0 && r.env.state.jobs.running() == 0 && temp_files(&r) == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(r.engine.jobs(), 0, "the engine's job was deleted, so it does not go on with the GPU");
    assert_eq!(r.env.state.jobs.running(), 0);
    assert_eq!(r.env.get(&token, "/v1/files").await.json()["data"].as_array().unwrap().len(), 1, "only the upload is left");
    assert_eq!(temp_files(&r), 0);
    // The place is free again.
    r.engine.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
    // The job's task gives the token's place back when it has seen the cancel, a moment after the engine's job is gone.
    let mut again = start(&r, &token, separation(&file)).await;
    for _ in 0..1000 {
        if again.status != StatusCode::TOO_MANY_REQUESTS {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        again = start(&r, &token, separation(&file)).await;
    }
    assert_eq!(again.status, StatusCode::ACCEPTED);
}

/// A job that has not reached its engine yet can be deleted too, and never does.
#[tokio::test]
async fn a_job_waiting_for_its_turn_can_be_deleted() {
    let r = rig().await;
    r.engine.set(Behavior { polls_to_finish: 100_000, ..Behavior::default() });
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "song.wav", &song()).await;
    let first = start(&r, &token, separation(&file)).await.json()["id"].as_str().unwrap().to_string();
    until(&r, &token, &first, &["running"]).await;
    let second = start(&r, &token, separation(&file)).await.json()["id"].as_str().unwrap().to_string();
    // The first is `running` while ffmpeg makes its WAV; it is deleted only once the engine has it, which takes longer on a loaded machine.
    for _ in 0..400 {
        if r.engine.requests("separate") >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(r.env.delete(&token, &format!("/v1/jobs/{second}")).await.status, StatusCode::OK);
    r.env.delete(&token, &format!("/v1/jobs/{first}")).await;
    for _ in 0..400 {
        if r.env.state.jobs.running() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(r.env.state.jobs.running(), 0);
    assert_eq!(r.engine.requests("separate"), 1, "the one that was deleted before its turn never reached the engine");
}

#[tokio::test]
async fn a_job_that_cannot_be_made_is_refused_with_a_code() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let sound = r.env.upload(&token, "song.wav", &song()).await;
    let picture = r.env.upload(&token, "a.png", &png_bytes(8, 8)).await;
    let ask = |body: Value| {
        let (env, token) = (&r.env, token.clone());
        async move { env.post_json(&token, "/v1/jobs", &[], body).await }
    };
    for (body, status, code) in [
        (json!({"kind": "dance"}), 400, "invalid_kind"),
        (json!({"kind": "separation", "model": "sep"}), 400, "input_missing"),
        (json!({"kind": "separation", "input": {"file_id": "file_000000000000000000000000"}, "model": "sep"}), 404, "file_not_found"),
        (json!({"kind": "separation", "input": {"file_id": picture}, "model": "sep"}), 415, "unsupported_media"),
        (json!({"kind": "music", "input": {"file_id": sound}, "params": {"tags": "pop"}}), 400, "input_not_expected"),
        (json!({"kind": "separation", "input": {"file_id": sound}, "model": "sep", "params": {"separation_model": "four-stems"}}), 400, "unknown_separation_model"),
        (json!({"kind": "separation", "input": {"file_id": sound}, "model": "sep", "params": {"stems": ["drums"]}}), 400, "invalid_stems"),
        (json!({"kind": "separation", "input": {"file_id": sound}, "model": "sep", "params": {"surprise": 1}}), 400, "invalid_params"),
        (json!({"kind": "separation", "input": {"file_id": sound}, "model": "sep", "priority": "now"}), 400, "invalid_priority"),
        (json!({"kind": "separation", "input": {"file_id": sound}, "model": "nowhere"}), 404, "model_not_found"),
        (json!({"kind": "upscale", "input": {"file_id": picture}}), 503, "model_down"),
        (json!({"kind": "separation", "input": {"file_id": sound}, "extra": true}), 400, "invalid_json"),
    ] {
        let answer = ask(body.clone()).await;
        assert_eq!((answer.status.as_u16(), answer.code().as_str()), (status, code), "{body}");
    }
    assert_eq!(r.engine.requests("separate"), 0, "nothing reached the engine");
    // The row's admin allows the models a user may ask for.
    let allowing = rig_with(json!({"allowed_models": ["two-stems", "four-stems"]})).await;
    let token = allowing.env.token("app", WIDE_FILES);
    let file = allowing.env.upload(&token, "song.wav", &song()).await;
    let four = start(&allowing, &token, json!({"kind": "separation", "input": {"file_id": file}, "model": "sep", "params": {"separation_model": "four-stems", "stems": ["drums", "bass"]}})).await;
    assert_eq!(four.status, StatusCode::ACCEPTED, "{}", four.text());
    let done = until(&allowing, &token, four.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(done["outputs"].as_array().unwrap().iter().map(|output| output["name"].as_str().unwrap()).collect::<Vec<_>>(), ["drums.wav", "bass.wav"]);
}

#[tokio::test]
async fn the_policy_the_room_and_the_class_are_kept() {
    let r = rig().await;
    let file = {
        let token = r.env.token("owner", WIDE_FILES);
        r.env.upload(&token, "song.wav", &song()).await
    };
    let without = r.env.token("without", r#"{"models": ["*"], "services": ["llm"], "files_bytes": 1000000}"#);
    assert_eq!(start(&r, &without, separation(&file)).await.code(), "service_not_allowed");
    let bare = r.env.token("bare", r#"{"models": ["*"], "services": ["separation"]}"#);
    let refused = start(&r, &bare, separation(&file)).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "files_not_allowed"), "what a job makes is kept as files");
    let token = r.env.token("app", WIDE_FILES);
    let own = r.env.upload(&token, "song.wav", &song()).await;
    let batch = r.env.post_json(&token, "/v1/jobs", &[("x-ai-priority", "batch")], separation(&own)).await;
    assert_eq!((batch.status, batch.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "window_required"));
    // A job is a user's job unless it says otherwise, and is brought down to
    // the token's most urgent class.
    let capped = r.env.token("capped", r#"{"models": ["*"], "services": ["separation"], "max_class": "batch", "files_bytes": 10000000, "files_ttl_seconds": 60}"#);
    let capped_file = r.env.upload(&capped, "song.wav", &song()).await;
    let held = start(&r, &capped, separation(&capped_file)).await;
    assert_eq!((held.status, held.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "window_required"), "a token that may not ask for more than batch has jobs under a window");
}

/// What a job makes must fit the token's room: past it the job fails with a
/// code and keeps nothing.
#[tokio::test]
async fn a_job_whose_outputs_do_not_fit_the_room_fails() {
    let r = rig().await;
    let sound = song();
    // Room for the song and a part of one stem.
    let token = r.env.token("small", &format!(r#"{{"models": ["*"], "services": ["separation"], "files_bytes": {}, "files_ttl_seconds": 60}}"#, sound.len() + 100_000));
    let file = r.env.upload(&token, "song.wav", &sound).await;
    let id = start(&r, &token, separation(&file)).await.json()["id"].as_str().unwrap().to_string();
    let job = until(&r, &token, &id, &["done", "failed"]).await;
    assert_eq!((job["state"].as_str(), job["error"]["code"].as_str()), (Some("failed"), Some("files_full")), "{job}");
    assert_eq!(job["outputs"], json!([]));
    assert_eq!(r.env.get(&token, "/v1/files").await.json()["data"].as_array().unwrap().len(), 1, "the upload only");
    assert_eq!(temp_files(&r), 0);
}

#[tokio::test]
async fn an_engine_that_fails_makes_a_failed_job_without_its_words() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "song.wav", &song()).await;
    for behavior in [Behavior { fail_jobs: true, polls_to_finish: 1, ..Behavior::default() }, Behavior { wrong_magic: true, polls_to_finish: 1, ..Behavior::default() }, Behavior { longer_than_said: true, polls_to_finish: 1, ..Behavior::default() }] {
        r.engine.set(behavior);
        let id = start(&r, &token, separation(&file)).await.json()["id"].as_str().unwrap().to_string();
        let job = until(&r, &token, &id, &["done", "failed"]).await;
        assert_eq!((job["state"].as_str(), job["error"]["code"].as_str()), (Some("failed"), Some("engine_failed")), "{job}");
        assert!(!job.to_string().contains("out of memory"));
        assert_eq!(job["outputs"], json!([]));
    }
    assert_eq!(r.env.get(&token, "/v1/files").await.json()["data"].as_array().unwrap().len(), 1, "no stem of a lying engine was kept");
    assert_eq!(temp_files(&r), 0);
    assert_eq!(r.engine.jobs(), 0);
}

// ------------------------------------------------------------- music

fn music(params: Value) -> Value {
    json!({"kind": "music", "model": "music", "params": params})
}

#[tokio::test]
async fn a_song_and_its_score_are_made() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let started = start(&r, &token, music(json!({"tags": "j-pop, piano", "lyrics": "[verse]\nla la", "seed": 5, "plan": "full"}))).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
    let done = until(&r, &token, started.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    let names: Vec<(&str, &str)> = done["outputs"].as_array().unwrap().iter().map(|output| (output["name"].as_str().unwrap(), output["mime_type"].as_str().unwrap())).collect();
    assert_eq!(names, [("music-1.wav", "audio/wav"), ("score-1.abc", "text/vnd.abc")]);
    let score = done["outputs"][1]["file_id"].as_str().unwrap();
    let content = r.env.get(&token, &format!("/v1/files/{score}/content")).await;
    assert!(content.text().starts_with("X:1"), "{}", content.text());
    let sent = r.engine.last_body("generate").unwrap();
    assert_eq!((sent["tags"].as_str(), sent["seed"].as_u64(), sent["plan"].as_str(), sent["duration"].is_null()), (Some("j-pop, piano"), Some(5), Some("full"), true));
    assert_eq!(done["warnings"], json!([]));
    assert_eq!(temp_files(&r), 0);
    // An engine that cut the song at its limit says so.
    r.engine.set(Behavior { polls_to_finish: 1, truncated: true, ..Behavior::default() });
    let cut = start(&r, &token, music(json!({"tags": "pop", "lyrics": "la"}))).await;
    let cut = until(&r, &token, cut.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(cut["warnings"], json!(["truncated"]));
}

#[tokio::test]
async fn a_song_the_engine_cannot_make_is_refused_before_it_waits() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let ask = |params: Value| {
        let (env, token) = (&r.env, token.clone());
        async move { env.post_json(&token, "/v1/jobs", &[], music(params)).await }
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
    assert_eq!(ok.status, StatusCode::ACCEPTED, "{}", ok.text());
    let done = until(&r, &token, ok.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["outputs"].as_array().unwrap().len(), 1, "a sound, and no score from an engine that makes none");
    assert_eq!(r.engine.requests("generate"), 1, "the one that was accepted");
}

// ------------------------------------------------------------- cover

#[tokio::test]
async fn a_cover_is_made_by_turbo_from_a_flac_of_the_recording() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let file = r.env.upload(&token, "song.wav", &song()).await;
    let started = start(&r, &token, json!({"kind": "cover", "input": {"file_id": file}, "params": {"tags": "rock", "lyrics": "[verse]\nla", "seed": 3}})).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
    let done = until(&r, &token, started.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["outputs"][0]["name"], "music-1.flac");
    assert_eq!(done["outputs"][0]["mime_type"], "audio/flac");
    let sent = r.turbo.cover_audio().unwrap();
    assert_eq!(&sent[..4], b"fLaC", "the engine is given FLAC, not the caller's file");
    assert_eq!(r.turbo.last_body("cover").unwrap()["style"], "rock");
    assert_eq!(temp_files(&r), 0);
    // Only the row of YuE2-Turbo makes a cover, and it needs words.
    let wrong = start(&r, &token, json!({"kind": "cover", "input": {"file_id": file}, "model": "music", "params": {"tags": "rock", "lyrics": "la"}})).await;
    assert_eq!((wrong.status, wrong.code().as_str()), (StatusCode::NOT_FOUND, "model_not_found"));
    assert_eq!(start(&r, &token, json!({"kind": "cover", "input": {"file_id": file}, "params": {"tags": "rock", "lyrics": " "}})).await.code(), "lyrics_required");
    assert_eq!(start(&r, &token, json!({"kind": "cover", "input": {"file_id": file}, "params": {"tags": "rock"}})).await.code(), "lyrics_required");
    // Turbo's failure is a failed job.
    r.turbo.set(TurboBehavior { polls_to_finish: 1, fail_with: Some("oom".to_string()), ..TurboBehavior::default() });
    let bad = start(&r, &token, json!({"kind": "cover", "input": {"file_id": file}, "params": {"tags": "rock", "lyrics": "la"}})).await;
    let bad = until(&r, &token, bad.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!((bad["state"].as_str(), bad["error"]["code"].as_str()), (Some("failed"), Some("engine_failed")));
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
    let file = r.env.upload(&token, "song.wav", &song()).await;
    let started = start(&r, &token, json!({"kind": "cover", "engine": "music-gen", "model": "music", "input": {"file_id": file}, "params": {"plan": "melody", "only_score": true}})).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
    let done = until(&r, &token, started.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["outputs"].as_array().unwrap().len(), 1);
    assert_eq!(done["outputs"][0]["name"], "score-1.abc");
    assert_eq!(done["outputs"][0]["mime_type"], "text/vnd.abc");
    let body = r.engine.last_body("generate").unwrap();
    assert_eq!(body["only_score"], true);
    assert_eq!(body["plan"], "melody");
    assert!(body["lyrics"].is_null());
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
    let file = r.env.upload(&token, "song.wav", &song()).await;
    for params in [
        json!({"tags": "jazz", "lyrics": ""}),
        json!({"tags": "jazz", "lyrics": "   "}),
        json!({"tags": "jazz"}),
    ] {
        let started = start(&r, &token, json!({"kind": "cover", "engine": "music-gen", "model": "music", "input": {"file_id": file}, "params": params})).await;
        assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
        let done = until(&r, &token, started.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
        assert_eq!(done["state"], "done", "{done}");
        assert!(r.engine.last_body("generate").unwrap()["lyrics"].is_null());
    }
    let transcribe = start(&r, &token, json!({"kind": "cover", "engine": "music-gen", "model": "music", "input": {"file_id": file}, "params": {"plan": "melody", "only_score": true, "lyrics": "  "}})).await;
    assert_eq!(transcribe.status, StatusCode::ACCEPTED, "{}", transcribe.text());
    let done = until(&r, &token, transcribe.json()["id"].as_str().unwrap(), &["done", "failed"]).await;
    assert_eq!(done["state"], "done", "{done}");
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
async fn an_image_job_reports_progress_and_keeps_png_outputs() {
    let (env, engine) = image_rig(json!({})).await;
    engine.set(Behavior { polls_to_finish: 3, ..Behavior::default() });
    let token = env.token("app", WIDE_FILES);
    let started = env
        .post_json(&token, "/v1/jobs", &[], json!({"kind": "image", "params": {"prompt": "a lighthouse", "negative_prompt": "blur", "size": "256x128", "n": 2, "seed": 7, "steps": 20}}))
        .await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.text());
    let job = started.json();
    let id = job["id"].as_str().unwrap().to_string();
    assert_eq!((job["kind"].as_str(), job["state"].as_str()), (Some("image"), Some("queued")));

    let mut saw_progress = false;
    let mut done = Value::Null;
    for _ in 0..600 {
        let current = env.get(&token, &format!("/v1/jobs/{id}")).await.json();
        if current["state"] == "running" {
            if let Some(progress) = current["progress"].as_f64() {
                if (0.0..1.0).contains(&progress) && progress > 0.0 {
                    assert_eq!(current["stage"].as_str(), Some("working"));
                    saw_progress = true;
                }
            }
        }
        if matches!(current["state"].as_str(), Some("done" | "failed")) {
            done = current;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(saw_progress, "running job reported fractional progress");
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["progress"], 1.0);
    assert!(done["stage"].is_null());
    let outputs = done["outputs"].as_array().unwrap();
    assert_eq!(outputs.iter().map(|o| o["name"].as_str().unwrap()).collect::<Vec<_>>(), ["image-1.png", "image-2.png"]);
    for output in outputs {
        let content = env.get(&token, &format!("/v1/files/{}/content", output["file_id"].as_str().unwrap())).await;
        assert_eq!((content.status, content.header("content-type").as_deref()), (StatusCode::OK, Some("image/png")));
        assert_eq!(content.body, png_bytes(256, 128));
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
    let file = env.upload(&token, "in.png", &png_bytes(64, 64)).await;
    for (body, code) in [
        (json!({"kind": "image", "input": {"file_id": file}, "params": {"prompt": "x"}}), "input_not_expected"),
        (json!({"kind": "image", "params": {"prompt": "  "}}), "invalid_prompt"),
        (json!({"kind": "image", "params": {"prompt": "x", "n": 0}}), "invalid_n"),
        (json!({"kind": "image", "params": {"prompt": "x", "n": 9}}), "invalid_n"),
        (json!({"kind": "image", "params": {"prompt": "x", "n": 3}}), "n_over_limit"),
        (json!({"kind": "image", "params": {"prompt": "x", "size": "513x512"}}), "invalid_size"),
        (json!({"kind": "image", "params": {"prompt": "x", "size": "1024x512"}}), "size_over_limit"),
        (json!({"kind": "image", "params": {"prompt": "x", "steps": 0}}), "invalid_steps"),
    ] {
        assert_eq!(env.post_json(&token, "/v1/jobs", &[], body.clone()).await.code(), code, "{body}");
    }
    assert_eq!(engine.requests("generate"), 0);
}

#[tokio::test]
async fn a_cancelled_image_job_stops_the_engine_and_keeps_nothing() {
    let (env, engine) = image_rig(json!({})).await;
    engine.set(Behavior { polls_to_finish: 20, ..Behavior::default() });
    let token = env.token("app", WIDE_FILES);
    let started = env.post_json(&token, "/v1/jobs", &[], json!({"kind": "image", "params": {"prompt": "a lighthouse"}})).await;
    assert_eq!(started.status, StatusCode::ACCEPTED);
    let id = started.json()["id"].as_str().unwrap().to_string();
    for _ in 0..200 {
        if engine.jobs() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(engine.jobs(), 1);
    let deleted = env.delete(&token, &format!("/v1/jobs/{id}")).await;
    assert_eq!(deleted.status, StatusCode::OK);
    assert_eq!(deleted.json()["deleted"], true);
    for _ in 0..200 {
        if engine.jobs() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(engine.jobs(), 0);
    assert_eq!(env.get(&token, "/v1/files").await.json()["data"], json!([]));
}
