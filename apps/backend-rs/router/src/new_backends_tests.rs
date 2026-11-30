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
use ai_router_core::ai_service_client::mock_tts_wrapper::{MockTtsWrapper, WrapperBehavior};
use ai_router_core::config::AiEndpoint;
use axum::http::StatusCode;
use serde_json::{json, Value};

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

/// A `mesh` job needs a picture and a `video` job may have one; a sound is
/// neither's input, and neither job kind may name an engine. (What the jobs make is
/// `mesh_tests` and `video_job/tests.rs`.)
#[tokio::test]
async fn the_new_jobs_are_admitted_by_their_input() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let (picture, sound) = (png_bytes(64, 64), wav_bytes(2_000));
    let start = |spec: Value, input: &'static str, bytes: &[u8]| {
        let bytes = bytes.to_vec();
        let (env, token) = (&r.env, token.clone());
        async move { env.job(&token, spec, if input.is_empty() { None } else { Some((input, bytes.as_slice())) }).await }
    };

    let missing = start(json!({"kind": "mesh"}), "", &[]).await;
    assert_eq!((missing.status, missing.code().as_str()), (StatusCode::BAD_REQUEST, "input_missing"));
    for spec in [json!({"kind": "mesh"}), json!({"kind": "video", "params": {"prompt": "a fox"}})] {
        let wrong = start(spec, "song.wav", &sound).await;
        assert_eq!((wrong.status, wrong.code().as_str()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media"), "a sound is neither's input");
    }
    for kind in ["video", "mesh"] {
        let named = start(json!({"kind": kind, "engine": "music-gen"}), "face.png", &picture).await;
        assert_eq!((named.status, named.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_engine"), "no family to name for {kind}");
    }
    assert_eq!(r.mesh.requests("/generate") + r.video.requests("create"), 0);
    // Every job kind of the new engines is made by its own client now (`mesh_tests`, `video_job/tests.rs`).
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
    let picture = png_bytes(64, 64);
    for spec in [json!({"kind": "mesh"}), json!({"kind": "video", "params": {"prompt": "a fox"}})] {
        let refused = r.env.job(&narrow, spec, Some(("face.png", &picture))).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    let bare = Env::new(json!([{"service": "kokoro", "url": "http://127.0.0.1:9", "id": "v", "group": "g"}]));
    let token = bare.token("app", &wide());
    let none = bare.job(&token, json!({"kind": "mesh"}), Some(("face.png", &png_bytes(64, 64)))).await;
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
/// not with the protocols' `GET /api/ai/status`: the wrapper's row is up by `GET /health` (which
/// starts no engine), TripoSR's by `GET /status`; none is sent the protocols' status.
#[tokio::test]
async fn a_row_of_its_own_api_is_probed_by_its_family() {
    let r = rig().await;
    let clients = ai_router_core::http::Clients::new().unwrap();
    let probes = Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: None };
    let row_of = |service: &str| crate::endpoints::load(&r.env.db).unwrap().into_iter().find(|row| row.service == service).unwrap();
    let health = probe(&probes, &row_of("tts-wrapper")).await;
    assert_eq!((health.state, health.error.clone(), health.busy, health.loaded), (Reach::Up, None, Some(false), Some(false)));
    assert_eq!((r.tts.requests("/health"), r.tts.voicevox_starts()), (1, 0), "a probe starts no engine");
    // HyperFlow's client is written (video_job/tests.rs probes it). TripoSR's: its `/status` says it is up, and what is on the device.
    let health = probe(&probes, &row_of("triposr")).await;
    assert_eq!((health.state, health.loaded, health.error), (Reach::Up, Some(false), None));
    assert_eq!(r.mesh.requests("/status"), 1);
    for (mock_requests, path) in [(r.tts.requests("/api/ai/status"), "tts"), (r.mesh.requests("/api/ai/status"), "mesh"), (r.video.requests("/api/ai/status"), "video")] {
        assert_eq!(mock_requests, 0, "the protocols' status was asked of {path}");
    }
    // A row of another family is probed as before.
    let row = AiEndpoint::new("face", "http://127.0.0.1:9", "g");
    assert_eq!(probe(&probes, &row).await.state, Reach::Down);
}

/// The wrapper's voices of `GET /v1/engines`: found by the round without starting VOICEVOX, COEIROINK's first; once
/// VOICEVOX runs, its voices are there, and they stay when it stops. More than a hundred are all there, and
/// the credits are the router's own, with no word of the terms of the characters beyond that they apply.
#[tokio::test]
async fn the_engines_list_the_wrappers_voices_without_starting_voicevox() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    r.tts.set(WrapperBehavior { voicevox_speakers: 60, coeiroink_speakers: 30, ..Default::default() });
    for _ in 0..3 {
        r.env.learn().await;
    }
    let answer = r.env.get(&token, "/v1/engines").await.json();
    let voices = answer["tts"]["voices"].as_array().unwrap();
    assert_eq!(voices.len(), 30, "COEIROINK's only");
    // The character, its style and its id at the engine, besides the name of both (sskrc/ai-router#23 D).
    assert_eq!(voices[0], json!({"id": "coeiroink.140", "name": "Character 0 (のーまる)", "lang": "ja", "speaker": "Character 0", "style": "のーまる", "speaker_uuid": "cc31327e-0"}));
    assert_eq!(r.tts.voicevox_starts(), 0, "three rounds did not start VOICEVOX");
    assert_eq!(
        answer["tts"]["params"],
        json!({"speed": {"min": 0.5, "max": 2.0, "default": 1.0}, "pitch": {"min": -1.0, "max": 1.0, "default": 0.0},
               "intonation": {"min": 0.0, "max": 4.0, "default": 1.0}, "volume": {"min": 0.0, "max": 4.0, "default": 1.0},
               "pre_phoneme_length": {"min": 0.0, "max": 5.0, "default": 0.1}, "post_phoneme_length": {"min": 0.0, "max": 5.0, "default": 0.1}, "kana": {"default": false}}),
        "the wrapper's settings, with its ranges"
    );
    let credits: Vec<&str> = answer["tts"]["about"]["credits"].as_array().unwrap().iter().map(|credit| credit["text"].as_str().unwrap()).collect();
    assert_eq!(&credits[..2], ["VOICEVOX", "COEIROINK"]);
    assert!(answer["tts"]["about"]["credits"][2]["text"].as_str().unwrap().contains("terms of use"));

    r.tts.start_voicevox();
    r.env.learn().await;
    let all = r.env.get(&token, "/v1/engines").await.json();
    assert_eq!(all["tts"]["voices"].as_array().unwrap().len(), 30 + 120, "the sung styles are left out");
    let text = all.to_string();
    assert!(!text.contains("127.0.0.1"), "the wrapper's address is in the answer");

    // It stops (a call asked it to go): the voices stay, and the round asks nothing that would start it.
    ai_router_core::gpu_group::unload_service(&ai_router_core::http::Clients::new().unwrap().ai, &crate::endpoints::load(&r.env.db).unwrap().into_iter().find(|row| row.service == "tts-wrapper").unwrap()).await;
    assert!(!r.tts.voicevox_running());
    r.env.learn().await;
    assert_eq!(r.env.get(&token, "/v1/engines").await.json()["tts"]["voices"].as_array().unwrap().len(), 150);
    assert_eq!(r.tts.voicevox_starts(), 1);
}

/// A reading by the wrapper is its `POST /tts` in the wrapper's words (never the protocols'): a voice of the
/// form `voicevox.<number>` is read without a list (nothing but the reading starts VOICEVOX), a COEIROINK voice is
/// checked against the list, with none named the first voice reads, and a voice that is neither is 400.
#[tokio::test]
async fn a_reading_by_the_wrapper_is_spoken_in_the_wrappers_words() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let say = |body: Value| r.env.post_json(&token, "/v1/audio/speech", &[], body);
    // Before any round: the list is not known.
    let first = say(json!({"input": "こんにちは", "model": "voices", "voice": "voicevox.3"})).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    assert_eq!(&first.body[..4], b"RIFF");
    assert_eq!(r.tts.last_tts().unwrap()["voice"], "voicevox:3");
    assert_eq!((r.tts.requests("/speakers"), r.tts.voicevox_starts()), (0, 1), "no list was asked: the reading started VOICEVOX itself");
    let coeiroink = say(json!({"input": "こんにちは", "voice": "coeiroink.141"})).await;
    assert_eq!(coeiroink.status, StatusCode::OK, "{}", coeiroink.text());
    assert_eq!(r.tts.last_tts().unwrap()["voice"], "coeiroink:141");
    let first_voice = say(json!({"input": "こんにちは"})).await;
    assert_eq!(first_voice.status, StatusCode::OK);
    assert_eq!(r.tts.last_tts().unwrap()["voice"], "coeiroink:140", "the first of the list");
    for (voice, why) in [("coeiroink.999", "not in the list"), ("voicevox.x", "not a number"), ("voicevox:3", "the wrapper's own form"), ("voicevox.99999999999", "a number that is too long"), ("other.1", "not an engine of it")] {
        let refused = say(json!({"input": "こんにちは", "voice": voice})).await;
        assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "unknown_voice"), "{voice} ({why}): {}", refused.text());
    }
    assert_eq!(r.tts.requests("/tts"), 3, "the refusals sent the wrapper nothing");
    // The wrapper says the style it is named is not there: the caller's mistake, not the engine's failure.
    r.tts.set(WrapperBehavior { unknown_style: Some(77), ..Default::default() });
    let unknown = say(json!({"input": "こんにちは", "voice": "voicevox.77"})).await;
    assert_eq!((unknown.status, unknown.code().as_str()), (StatusCode::BAD_REQUEST, "unknown_voice"));
    // A text the engine will not take, or any other refusal, is not the voice's fault: the caller is told the engine failed.
    r.tts.set(WrapperBehavior { tts_status: Some(422), ..Default::default() });
    let refused = say(json!({"input": "こんにちは", "voice": "voicevox.1"})).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_GATEWAY, "upstream_error"));
    // A sound that is not one is the engine's failure.
    r.tts.set(WrapperBehavior { not_a_wav: true, ..Default::default() });
    let broken = say(json!({"input": "こんにちは", "voice": "voicevox.1"})).await;
    assert_eq!((broken.status, broken.code().as_str()), (StatusCode::BAD_GATEWAY, "upstream_error"));
    assert_eq!(r.tts.requests("/api/ai/voices") + r.tts.requests("/api/ai/speech") + r.tts.requests("/api/ai/status"), 0, "the protocols' words were not used");
}

/// A reading by the wrapper takes its settings (`pitch`・`intonation`・`volume`・`kana`) and sends
/// them on; a setting outside its range is refused first, and a notation the wrapper refuses
/// (`422 invalid_kana`) is the caller's mistake, not the engine's failure.
#[tokio::test]
async fn a_reading_by_the_wrapper_takes_its_settings() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let say = |body: Value| r.env.post_json(&token, "/v1/audio/speech", &[], body);
    let answer = say(json!({"input": "タナカ'タロー", "voice": "voicevox.3", "kana": true, "pitch": 0.1, "intonation": 1.5, "volume": 2.0})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let sent = r.tts.last_tts().unwrap();
    assert_eq!((sent["kana"].clone(), sent["pitch"].clone(), sent["intonation"].clone(), sent["volume"].clone()), (json!(true), json!(0.1), json!(1.5), json!(2.0)));
    let before = r.tts.requests("/tts");
    let bad = say(json!({"input": "あ", "voice": "voicevox.3", "pitch": 2.0})).await;
    assert_eq!((bad.status, bad.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_pitch"));
    assert_eq!(r.tts.requests("/tts"), before, "the wrapper is not asked");
    r.tts.set(WrapperBehavior { refuse_kana: true, ..Default::default() });
    let refused = say(json!({"input": "タナカタロー", "voice": "voicevox.3", "kana": true})).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::UNPROCESSABLE_ENTITY, "invalid_kana"));
    // Where it does not read, for a screen to mark, and as a line for people (sskrc/ai-router#23 C).
    assert_eq!(refused.json()["error"]["problems"], json!([{"position": 0, "character": "タ", "reason": "accent_notfound"}]));
    assert_eq!(refused.json()["error"]["detail"], json!("accent_notfound at 0 (タ)"));
    let plain = say(json!({"input": "タナカタロー", "voice": "voicevox.3"})).await;
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.text());
}

/// A text in kana notation is sent whole, never cut (a cut breaks its accents): one longer than
/// the wrapper takes at once is refused before it is asked, where the same plain text is cut,
/// and every piece of it is sent the same settings.
#[tokio::test]
async fn a_kana_reading_is_one_piece_and_every_piece_has_the_settings() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let say = |body: Value| r.env.post_json(&token, "/v1/audio/speech", &[], body);
    let kana = "タロー'、コンニチワ'。".repeat(60);
    assert!(kana.chars().count() <= 1_000);
    let answer = say(json!({"input": kana, "voice": "voicevox.3", "kana": true})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(r.tts.requests("/tts"), 1, "one request");
    assert_eq!(r.tts.last_tts().unwrap()["text"].as_str(), Some(kana.as_str()));
    let streamed = say(json!({"input": kana, "voice": "voicevox.3", "kana": true, "stream": true})).await;
    assert_eq!(streamed.status, StatusCode::OK, "{}", streamed.text());
    assert_eq!(r.tts.requests("/tts/stream"), 1, "a stream is one request too");
    let too_long = say(json!({"input": "タロー'。".repeat(201), "voice": "voicevox.3", "kana": true})).await;
    assert_eq!((too_long.status, too_long.code().as_str()), (StatusCode::BAD_REQUEST, "input_too_long"));
    assert_eq!(r.tts.requests("/tts"), 1, "the wrapper is not asked: a kana text is not cut");
    // The same long text as plain text is cut, and the last piece too has the settings.
    let plain = say(json!({"input": "これは長い文です。".repeat(300), "voice": "voicevox.3", "intonation": 2.0})).await;
    assert_eq!((plain.status, plain.header("x-ai-ignored")), (StatusCode::OK, None));
    assert!(r.tts.requests("/tts") >= 3, "{}", r.tts.requests("/tts"));
    assert_eq!(r.tts.last_tts().unwrap()["intonation"], json!(2.0));
}

/// A long text is read piece by piece and joined into one WAV.
#[tokio::test]
async fn a_long_reading_by_the_wrapper_is_joined() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let text = "これは長い文です。".repeat(300);
    let answer = r.env.post_json(&token, "/v1/audio/speech", &[], json!({"input": text, "voice": "voicevox.1"})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert!(r.tts.requests("/tts") >= 2, "{}", r.tts.requests("/tts"));
    assert!(answer.body.len() > 44 + 2 * 4_800);
}

/// `POST /v1/audio/accent-phrases` (sskrc/ai-router#23 A): a VOICEVOX voice's phrases carry that voice's
/// pitch and lengths; a COEIROINK voice's are the accents only; what cannot be read is said; a voice the
/// wrapper does not have is the caller's mistake; the input is checked before anything is asked.
#[tokio::test]
async fn the_accent_phrases_of_a_text_are_read_in_a_voice() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let ask = |body: Value| r.env.post_json(&token, "/v1/audio/accent-phrases", &[], body);
    let read = ask(json!({"input": "田中太郎", "voice": "voicevox.11"})).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text());
    assert_eq!(read.header("x-ai-row").as_deref(), Some("voices"));
    let body = read.json();
    assert_eq!((body["kana"].as_str(), body["voice"].as_str(), body["warnings"].clone()), (Some("タナカ'タロー"), Some("voicevox.11"), json!([])));
    assert_eq!(body["accent_phrases"][0]["accent"], 3);
    assert_eq!(body["accent_phrases"][0]["moras"][0], json!({"text": "タ", "consonant": "t", "consonant_length": 0.05, "vowel": "a", "vowel_length": 0.1, "pitch": 5.11}));

    let read = ask(json!({"input": "田中太郎", "voice": "coeiroink.140"})).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text());
    assert_eq!(read.json()["accent_phrases"][0]["moras"][0], json!({"text": "タ", "consonant": "t", "vowel": "a"}), "COEIROINK takes no pitch and no length");

    let unread = ask(json!({"input": "田中😀", "voice": "voicevox.1"})).await;
    assert_eq!(unread.json()["warnings"], json!([{"code": "unreadable_characters", "characters": ["😀"], "positions": [2]}]));
    assert_eq!(unread.json()["accent_phrases"], json!([]));

    r.tts.set(WrapperBehavior { unknown_style: Some(99), ..Default::default() });
    let unknown = ask(json!({"input": "田中太郎", "voice": "voicevox.99"})).await;
    assert_eq!((unknown.status, unknown.code().as_str()), (StatusCode::BAD_REQUEST, "unknown_voice"));
    let before = r.tts.requests("/kana");
    for (body, code) in [
        (json!({"voice": "voicevox.1"}), "invalid_input"),
        (json!({"input": "  ", "voice": "voicevox.1"}), "invalid_input"),
        (json!({"input": "あ".repeat(1_001), "voice": "voicevox.1"}), "input_too_long"),
        (json!({"input": "あ", "voice": 3}), "invalid_request"),
    ] {
        assert_eq!(ask(body.clone()).await.code(), code, "{body}");
    }
    assert_eq!(r.tts.requests("/kana"), before, "none was asked of the wrapper");

    // A wrapper older than the route is the wrapper's failure.
    r.tts.set(WrapperBehavior { no_accent_routes: true, ..Default::default() });
    let old = ask(json!({"input": "田中太郎", "voice": "voicevox.1"})).await;
    assert_eq!((old.status, old.code().as_str()), (StatusCode::BAD_GATEWAY, "upstream_error"));
}

/// `POST /v1/audio/speech` with `accent_phrases` (sskrc/ai-router#23 B): a VOICEVOX voice makes the sound of
/// the edited phrases with the settings; a COEIROINK voice reads their notation and says the pitch and lengths
/// it did not use; what is not phrases, or both an input and phrases, is refused before anything is asked.
#[tokio::test]
async fn edited_accent_phrases_are_read() {
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let say = |body: Value| r.env.post_json(&token, "/v1/audio/speech", &[], body);
    let phrases = json!([{"moras": [{"text": "タ", "consonant": "t", "vowel": "a", "pitch": 6.0}, {"text": "ナ", "consonant": "n", "vowel": "a"}], "accent": 2}]);
    let answer = say(json!({"accent_phrases": phrases, "voice": "voicevox.11", "speed": 1.5, "post_phoneme_length": 0.4, "stream": true})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!((answer.header("content-type").as_deref(), answer.header("x-ai-ignored")), (Some("audio/wav"), None));
    let query = r.tts.last_body("/raw/voicevox/synthesis").unwrap();
    assert_eq!((query["speedScale"].as_f64(), query["postPhonemeLength"].as_f64(), query["accent_phrases"][0]["moras"][0]["pitch"].as_f64()), (Some(1.5), Some(0.4), Some(6.0)));
    assert_eq!(query["accent_phrases"][0]["moras"][1]["pitch"].as_f64(), Some(5.11), "filled by VOICEVOX for voice 11");

    let answer = say(json!({"accent_phrases": phrases, "voice": "coeiroink.140"})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.header("x-ai-ignored").as_deref(), Some("accent_phrases.moras.pitch"), "COEIROINK takes the accents only");
    assert_eq!((r.tts.last_tts().unwrap()["text"].as_str(), r.tts.last_tts().unwrap()["kana"].as_bool()), (Some("タナ'"), Some(true)));

    let unknown = say(json!({"accent_phrases": phrases, "voice": "voicevox.99"})).await;
    assert_eq!((unknown.status, unknown.code().as_str()), (StatusCode::BAD_REQUEST, "unknown_voice"));
    let before = r.tts.requests("/raw/voicevox/synthesis") + r.tts.requests("/tts");
    for (body, code) in [
        (json!({"accent_phrases": phrases, "input": "田中", "voice": "voicevox.1"}), "invalid_input"),
        (json!({"accent_phrases": [], "voice": "voicevox.1"}), "invalid_accent_phrases"),
        (json!({"accent_phrases": [{"moras": [{"text": "a", "vowel": "a"}], "accent": 1}], "voice": "voicevox.1"}), "invalid_accent_phrases"),
        (json!({"accent_phrases": phrases, "kana": true, "voice": "voicevox.1"}), "invalid_request"),
        (json!({"accent_phrases": phrases, "voice": "voicevox.1", "pitch": 3.0}), "invalid_pitch"),
    ] {
        assert_eq!(say(body.clone()).await.code(), code, "{body}");
    }
    let refused = say(json!({"accent_phrases": [{"moras": [{"text": "タ", "vowel": "a"}], "accent": 2}], "voice": "voicevox.1"})).await;
    assert!(refused.json()["error"]["detail"].as_str().unwrap().contains("accent"), "{}", refused.text());
    assert_eq!(r.tts.requests("/raw/voicevox/synthesis") + r.tts.requests("/tts"), before, "none was read");
}

/// A voice's icon, its character's portrait and its terms (sskrc/ai-router#23 D), as PNG and JSON: the
/// character's are asked once (its engine starts for it) and then answered from what was remembered; a voice
/// the wrapper does not have is said so.
#[tokio::test]
async fn a_voices_pictures_and_terms_are_given() {
    use ai_router_core::ai_service_client::mock_tts_wrapper::png_of;
    let r = rig().await;
    let token = r.env.token("app", &wide());
    let icon = r.env.get(&token, "/v1/audio/voices/voicevox.12/icon").await;
    assert_eq!(icon.status, StatusCode::OK, "{}", icon.text());
    assert_eq!((icon.header("content-type").as_deref(), icon.header("x-ai-row").as_deref()), (Some("image/png"), Some("voices")));
    assert_eq!(icon.body, png_of("icon 12"));
    let portrait = r.env.get(&token, "/v1/audio/voices/voicevox.11/portrait").await;
    assert_eq!(portrait.body, png_of("portrait uuid-1"), "the same character");
    assert_eq!(r.tts.requests("/raw/voicevox/speaker_info"), 1, "asked once for both");
    let policy = r.env.get(&token, "/v1/audio/voices/voicevox.11/policy").await;
    assert_eq!(policy.json(), json!({"voice": "voicevox.11", "policy": "# Speaker 1 の利用規約", "license": null}));

    // COEIROINK's: every character comes with the first, known from the round.
    r.env.learn().await;
    let icon = r.env.get(&token, "/v1/audio/voices/coeiroink.141/icon").await;
    assert_eq!(icon.body, png_of("icon 141"));
    let terms = r.env.get(&token, "/v1/audio/voices/coeiroink.140/policy").await;
    assert_eq!(terms.json(), json!({"voice": "coeiroink.140", "policy": "cc31327e-0 の規約", "license": "CC BY 4.0"}));
    r.env.get(&token, "/v1/audio/voices/coeiroink.140/portrait").await;
    assert_eq!((r.tts.coeiroink_lists(), r.tts.requests("/raw/coeiroink/v1/speaker_policy")), (1, 1));

    for (path, status, code) in [
        ("/v1/audio/voices/voicevox.3000/icon", StatusCode::BAD_REQUEST, "unknown_voice"),
        ("/v1/audio/voices/coeiroink.999/icon", StatusCode::BAD_REQUEST, "unknown_voice"),
        ("/v1/audio/voices/voice..x~/icon", StatusCode::BAD_REQUEST, "unknown_voice"),
    ] {
        let answer = r.env.get(&token, path).await;
        assert_eq!((answer.status, answer.code().as_str()), (status, code), "{path}");
    }
}

/// A screen asks for many voices' pictures at once: those the router remembers take no place among the token's
/// calls, so a token of few calls at a time still gets them all (sskrc/ai-router#23 D).
#[tokio::test]
async fn remembered_pictures_take_no_place_among_the_tokens_calls() {
    let r = rig().await;
    let token = r.env.token("app", r#"{"models": ["*"], "services": ["tts"], "max_class": "interactive", "concurrency": {"interactive": 1, "user_job": 1, "batch": 0}, "rate_per_minute": 100000}"#);
    r.env.learn().await;
    let first = r.env.get(&token, "/v1/audio/voices/coeiroink.140/icon").await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    let asks = (0..12).map(|index| {
        let path = format!("/v1/audio/voices/coeiroink.{}/icon", 140 + index % 2);
        let (env, token) = (&r.env, token.clone());
        async move { env.get(&token, &path).await }
    });
    let answers = futures::future::join_all(asks).await;
    assert!(answers.iter().all(|answer| answer.status == StatusCode::OK), "{:?}", answers.iter().map(|answer| answer.status).collect::<Vec<_>>());
    assert_eq!(answers[0].header("x-ai-row").as_deref(), Some("voices"));
    assert_eq!(r.tts.coeiroink_lists(), 1);
}
