//! `GET /v1/engines` and the choice of a row by what a request needs, against
//! engines made in the tests.

use super::*;
use crate::testing::{Env, WIDE_FILES};
use axum::http::StatusCode;
use ai_router_core::ai_service_client::mock::{ace_step_music, timed_music, wav_bytes, Behavior, MockEngine};
use ai_router_core::ai_service_client::mock_turbo::{MockTurbo, TurboBehavior};
use serde_json::{json, Value};

const KEY: &str = "a-key-of-sixteen-chars";

struct Rig {
    env: Env,
    separator: MockEngine,
    second_separator: MockEngine,
    turbo: MockTurbo,
}

/// A table of two separation rows (each allowing a model of its own), a speech row,
/// a YuE2 row and a YuE2-Turbo row, a picture row, and a row whose server is not there.
async fn rig() -> Rig {
    let separator = MockEngine::start().await;
    let second_separator = MockEngine::start().await;
    let turbo = MockTurbo::start(KEY).await;
    separator.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
    second_separator.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
    turbo.set(TurboBehavior { polls_to_finish: 1, ..TurboBehavior::default() });
    let env = Env::new(json!([
        {"service": "separator", "url": separator.url, "id": "sep-two", "group": "g1", "allowed_models": ["two-stems"]},
        {"service": "separator", "url": second_separator.url, "id": "sep-four", "group": "g1b", "allowed_models": ["four-stems"]},
        {"service": "kokoro", "url": separator.url, "id": "voice", "group": "g2"},
        {"service": "music-gen", "url": separator.url, "id": "music", "group": "g3", "max_duration": 120},
        {"service": "yue2-turbo", "url": turbo.url, "id": "turbo", "group": "g4", "api_key": KEY},
        {"service": "image-gen", "url": separator.url, "id": "paint", "group": "g5", "max_image_side": 768, "max_images": 2},
        {"service": "image-gen", "url": separator.url, "id": "paint-big", "group": "g6", "max_image_side": 2048, "max_images": 1},
        {"service": "separator", "url": "http://127.0.0.1:9", "id": "sep-gone", "group": "g7"}
    ]));
    Rig { env, separator, second_separator, turbo }
}

async fn engines(r: &Rig, token: &str) -> Value {
    let answer = r.env.get(token, "/v1/engines").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    answer.json()
}

fn ids(models: &Value) -> Vec<&str> {
    models.as_array().unwrap().iter().map(|model| model["id"].as_str().unwrap()).collect()
}

/// What each kind of the token says, once the round has asked the engines: the
/// models and voices are those of the rows that answered (a row whose server is
/// not there is not in it), cut to what the admin allowed, and a family of music
/// engines is one entry with the longest the rows make.
#[tokio::test]
async fn the_engines_say_what_they_can_do() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    r.env.learn().await;
    let answer = engines(&r, &token).await;
    assert!(answer["checked_at"].as_i64().unwrap() > 0);
    assert_eq!(ids(&answer["separation"]["models"]), ["two-stems", "four-stems"], "each row's allowed model, each once, in the table's order");
    assert_eq!(answer["separation"]["models"][1]["stems"], json!(["vocals", "drums", "bass", "other"]));
    assert_eq!(answer["tts"]["about"]["engine"], "mock");
    assert_eq!(answer["tts"]["voices"], json!([{"id": "jf_alpha", "name": "Alpha", "lang": "ja"}, {"id": "af_heart", "name": "Heart", "lang": "en"}]), "a voice outside the protocol is not offered, nor a character's fields of it");
    assert_eq!(answer["tts"]["params"], json!({"speed": {"min": 0.5, "max": 2.0, "default": 1.0}}), "a protocol engine takes the speed, none of the wrapper's settings");
    let music = answer["music"]["engines"].as_array().unwrap();
    assert_eq!(music.iter().map(|engine| engine["family"].as_str().unwrap()).collect::<Vec<_>>(), ["music-gen", "yue2-turbo"]);
    assert_eq!((music[0]["limit_seconds"].as_u64(), music[0]["capabilities"]["length"].as_str()), (Some(120), Some("lyrics")), "the row's bound cuts the engine's 360");
    assert_eq!((music[1]["limit_seconds"].as_u64(), music[1]["capabilities"]["instrumental"].as_bool()), (Some(120), Some(false)), "the engine's own 360 cut to the default of a row");
    assert_eq!(answer["image-gen"], json!({"max_side": 2048, "max_count": 2}), "the largest of each bound");
    assert!(answer["upscale"]["models"].as_array().is_some_and(|models| !models.is_empty() || !r.env.state.serving.upscale.offered()));
    let text = answer.to_string();
    for secret in ["127.0.0.1", KEY, "\"group\"", "api_key", "g1"] {
        assert!(!text.contains(secret), "{secret} is in the answer: {text}");
    }
}

/// What the picture engines say they take (`GET /api/ai/image`) is said when every answering row's engine says it: the steps
/// some row takes, whether some row gives a negative prompt an effect, the smallest side some row makes; an engine that
/// says nothing leaves the fields out, and the two bounds are as they were.
#[tokio::test]
async fn what_the_picture_engines_say_they_take_is_said_only_when_every_one_says_it() {
    let (qwen, other, silent) = (MockEngine::start().await, MockEngine::start().await, MockEngine::start().await);
    qwen.set(Behavior { image: Some(json!({"steps": [2, 3, 4], "negative": false, "min_side": 64})), ..Behavior::default() });
    other.set(Behavior { image: Some(json!({"steps": [4, 25], "negative": false, "min_side": 128})), ..Behavior::default() });
    let env = Env::new(json!([
        {"service": "image-gen", "url": qwen.url, "id": "qwen", "group": "g1", "max_image_side": 1024},
        {"service": "image-gen", "url": other.url, "id": "other", "group": "g2", "max_image_side": 512},
    ]));
    env.learn().await;
    let token = env.token("app", WIDE_FILES);
    let answer = env.get(&token, "/v1/engines").await.json();
    assert_eq!(answer["image-gen"], json!({"max_side": 1024, "max_count": 4, "steps": [2, 3, 4, 25], "negative": false, "min_side": 64}));
    // One of the engines takes a negative prompt; one says nothing of the steps.
    qwen.set(Behavior { image: Some(json!({"negative": true})), ..Behavior::default() });
    env.learn().await;
    let answer = env.get(&token, "/v1/engines").await.json();
    assert_eq!(answer["image-gen"], json!({"max_side": 1024, "max_count": 4, "negative": true}), "the steps and the smallest side are not said: one engine says none");
    // A row whose engine says nothing leaves all three out.
    let env = Env::new(json!([
        {"service": "image-gen", "url": other.url, "id": "other", "group": "g2", "max_image_side": 512},
        {"service": "image-gen", "url": silent.url, "id": "silent", "group": "g3"},
    ]));
    env.learn().await;
    let answer = env.get(&env.token("app", WIDE_FILES), "/v1/engines").await.json();
    assert_eq!(answer["image-gen"], json!({"max_side": 1024, "max_count": 4}));
}

/// The answer is the token's: a kind its policy lacks has no entry, and a row
/// its policy does not list does not count.
#[tokio::test]
async fn the_answer_is_cut_to_the_tokens_policy() {
    let r = rig().await;
    r.env.learn().await;
    let only_separation = r.env.token("one", r#"{"models": ["*"], "services": ["separation", "llm"]}"#);
    let answer = engines(&r, &only_separation).await;
    let keys: Vec<&String> = answer.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["checked_at", "separation"], "no kind of the token's lacks no entry, and no other has one");
    let one_row = r.env.token("two", r#"{"models": ["sep-four", "voice"], "services": ["separation", "tts"]}"#);
    let answer = engines(&r, &one_row).await;
    assert_eq!(ids(&answer["separation"]["models"]), ["four-stems"], "the other separation row is not the token's");
    assert_eq!(answer["tts"]["voices"].as_array().unwrap().len(), 2);
    let nothing = r.env.token("three", r#"{"models": ["*"], "services": ["llm"]}"#);
    assert_eq!(engines(&r, &nothing).await.as_object().unwrap().keys().collect::<Vec<_>>(), ["checked_at"]);
    assert_eq!(r.env.send("air_nope", "GET", "/v1/engines", &[], None, Vec::new()).await.status, StatusCode::UNAUTHORIZED);
}

/// Before the first round has asked, and when the engines do not answer, a kind
/// the token has is there with nothing in it: a caller offers nothing.
#[tokio::test]
async fn an_engine_that_is_not_asked_or_does_not_answer_offers_nothing() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let before = engines(&r, &token).await;
    assert!(before.get("checked_at").is_none(), "nothing was asked yet");
    assert_eq!((before["separation"]["models"].as_array().unwrap().len(), before["tts"]["voices"].as_array().unwrap().len()), (0, 0));
    assert_eq!(before["tts"]["params"], json!({}), "no engine answers, no field is offered");
    assert_eq!(before["music"]["engines"], json!([]));
    assert_eq!(before["image-gen"], json!({"max_side": 0, "max_count": 0}));

    // Engines that are up in the round but refuse the router's key say nothing.
    let keyed = MockEngine::start_with_key("not-the-routers").await;
    let env = Env::new(json!([
        {"service": "separator", "url": keyed.url, "id": "sep", "group": "g1"},
        {"service": "kokoro", "url": keyed.url, "id": "voice", "group": "g2"},
        {"service": "music-gen", "url": keyed.url, "id": "music", "group": "g3"}
    ]));
    let token = env.token("app", WIDE_FILES);
    env.learn().await;
    let after = env.get(&token, "/v1/engines").await.json();
    assert_eq!(after["separation"]["models"], json!([]));
    assert_eq!(after["tts"], json!({"voices": [], "params": {}}), "no voice and no field of a reading");
    assert_eq!(after["music"]["engines"], json!([]), "an engine that does not answer is not there");
    assert!(after["checked_at"].as_i64().unwrap() > 0, "the round did ask");
}

/// A row that is down in the round is not asked, and not offered.
#[tokio::test]
async fn a_row_found_down_is_not_in_the_answer() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let rows = crate::endpoints::load(&r.env.db).unwrap();
    let clients = ai_router_core::http::Clients::new().unwrap();
    let probes = crate::liveness::Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: None };
    let register = warm(&probes, &rows, |row| if row.id.as_deref() == Some("sep-four") { Reach::Down } else { Reach::Up }, 5).await;
    r.env.state.liveness.learned(register);
    let answer = engines(&r, &token).await;
    assert_eq!(ids(&answer["separation"]["models"]), ["two-stems"]);
}

/// A separation of a model goes to a row that has it, though the first row of the
/// kind does not, when the call names no row.
#[tokio::test]
async fn a_separation_goes_to_a_row_that_has_the_model() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    r.env.learn().await;
    r.env.found("separator", "http://127.0.0.1:9", Reach::Down);
    for (model, engine, other) in [("four-stems", &r.second_separator, &r.separator), ("two-stems", &r.separator, &r.second_separator)] {
        let started = r.env.job(&token, json!({"kind": "separation", "params": {"separation_model": model}}), Some(("song.wav", &wav_bytes(24_000)))).await;
        assert_eq!(started.status, StatusCode::OK, "{}", started.text());
        assert!(started.job().is_done(), "{}", started.text());
        assert_eq!(engine.last_body("separate").unwrap()["model"], model, "the row that has {model} did it");
        assert!(other.last_body("separate").is_none_or(|body| body["model"] != model));
    }
    // A model no row has is the engine's refusal, as before.
    let refused = r.env.job(&token, json!({"kind": "separation", "params": {"separation_model": "no-such"}}), Some(("song.wav", &wav_bytes(24_000)))).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::BAD_REQUEST, "unknown_separation_model"));
}

/// A song is made by the family the caller names, with no row named; a cover by
/// YuE2-Turbo alone; and what is not a family of a song is refused.
#[tokio::test]
async fn a_song_goes_to_the_family_named() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    r.env.learn().await;
    let turbo = r.env.job(&token, json!({"kind": "music", "engine": "yue2-turbo", "params": {"tags": "pop", "lyrics": "[verse]\nla la"}}), None).await;
    assert_eq!(turbo.status, StatusCode::OK, "{}", turbo.text());
    let gen = r.env.job(&token, json!({"kind": "music", "engine": "music-gen", "params": {"tags": "pop", "lyrics": "[verse]\nla la"}}), None).await;
    assert_eq!(gen.status, StatusCode::OK, "{}", gen.text());
    for (engine, answer) in [("yue2-turbo", &turbo), ("music-gen", &gen)] {
        assert!(answer.job().is_done(), "{}", answer.text());
        let ran = if engine == "yue2-turbo" { r.turbo.requests("submit") > 0 } else { r.separator.last_body("generate").is_some() };
        assert!(ran, "{engine} made the song");
    }
    let wrong = r.env.job(&token, json!({"kind": "music", "engine": "kokoro", "params": {"tags": "pop"}}), None).await;
    assert_eq!((wrong.status, wrong.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_engine"));
    let separation = r.env.job(&token, json!({"kind": "separation", "engine": "music-gen"}), Some(("song.wav", &wav_bytes(24_000)))).await;
    assert_eq!(separation.code(), "invalid_engine", "an engine is a song's family");
}

/// A reading in a voice goes to the row whose engine has it; a picture to a row
/// that takes its size whole.
#[test]
fn what_a_request_needs_is_what_the_register_checks() {
    let voices = |ids: &[&str]| Known::Speech { about: EngineAbout { engine: "e".to_string(), version: None, model: None, license: None, credits: Vec::new() }, voices: ids.iter().map(|id| Voice::plain(*id, *id, "ja")).collect() };
    let row = |id: &str, service: &str| {
        let mut row = AiEndpoint::new(service, "http://127.0.0.1:1", "g");
        row.id = Some(id.to_string());
        row
    };
    let register = Register::with(1, [("a".to_string(), voices(&["jf_alpha"])), ("b".to_string(), voices(&["af_heart"]))]);
    assert!(register.takes(&row("a", "kokoro"), Need::Voice("jf_alpha")) && !register.takes(&row("a", "kokoro"), Need::Voice("af_heart")));
    assert!(register.takes(&row("b", "kokoro"), Need::Voice("af_heart")));
    assert!(register.takes(&row("c", "kokoro"), Need::Voice("anything")), "a row not asked is not ruled out");
    let mut small = row("p", "image-gen");
    small.max_image_side = Some(512);
    small.max_images = Some(1);
    assert!(register.takes(&small, Need::Picture { side: 512, count: 1 }));
    assert!(!register.takes(&small, Need::Picture { side: 528, count: 1 }) && !register.takes(&small, Need::Picture { side: 64, count: 2 }));
    let timed: MusicCapabilities = serde_json::from_value(timed_music()).unwrap();
    let music = Register::with(1, [("m".to_string(), Known::Music { family: Family::MusicGen, capabilities: timed })]);
    let mut short = row("m", "music-gen");
    short.max_duration = Some(90);
    let seconds = |seconds| Need::Song(SongNeed { seconds: Some(seconds), ..SongNeed::default() });
    assert!(music.takes(&short, seconds(90)) && !music.takes(&short, seconds(91)));
    let quality = |quality| Need::Song(SongNeed { seconds: Some(30), quality: Some(quality), ..SongNeed::default() });
    assert!(!music.takes(&short, quality(MusicQuality::Standard)), "an engine that says no qualities takes none");
    let midi = Need::Song(SongNeed { cover: true, score: true, score_format: Some(ScoreFormat::Midi), ..SongNeed::default() });
    assert!(!music.takes(&short, midi), "an engine that has no way of transcribing writes no MIDI");
}

/// A YuE2 row (`music-gen`: scores and covers, stopped at the seconds asked, words required) and an
/// ACE-Step row (`ace-step`: seconds, no scores, instrumentals), one protocol: each kind is told
/// apart, a song the caller names no row or kind for goes to the row that makes it
/// (ace-step-music-gen-2026-12-12.md), and one that names the kind goes to that kind's rows alone
/// (ace-step-service-2026-12-12.md).
#[tokio::test]
async fn songs_go_to_the_music_row_that_makes_them() {
    let yue2 = MockEngine::start().await;
    let ace = MockEngine::start().await;
    yue2.set(Behavior {
        music: Some(json!({"length": "capped", "max_seconds": 300, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": false, "audio_input": true, "qualities": ["standard", "high"]})),
        transcribe: Some(ai_router_core::ai_service_client::mock::yue2_transcribe()),
        polls_to_finish: 1,
        ..Behavior::default()
    });
    let mut ace_caps = ace_step_music();
    ace_caps["qualities"] = json!(["draft", "standard"]);
    ace.set(Behavior { music: Some(ace_caps), polls_to_finish: 1, ..Behavior::default() });
    let env = Env::new(json!([
        {"service": "music-gen", "url": yue2.url, "id": "yue2", "group": "v100", "max_duration": 300},
        {"service": "ace-step", "url": ace.url, "id": "ace", "group": "v100b", "max_duration": 240, "license_note": "ACE-Step 1.5 (MIT)"}
    ]));
    let token = env.token("app", WIDE_FILES);
    env.learn().await;
    let music = env.get(&token, "/v1/engines").await.json()["music"]["engines"].clone();
    let kinds: Vec<(&str, &str, u64)> = music.as_array().unwrap().iter().map(|engine| (engine["service"].as_str().unwrap(), engine["family"].as_str().unwrap(), engine["limit_seconds"].as_u64().unwrap())).collect();
    assert_eq!(kinds, [("music-gen", "music-gen", 300), ("ace-step", "music-gen", 240)], "one entry a kind, in the table's order");
    assert_eq!((&music[0]["capabilities"]["score"], &music[0]["capabilities"]["qualities"]), (&json!("abc-yue2"), &json!(["standard", "high"])));
    assert_eq!(music[1]["capabilities"], json!({"length": "duration", "max_seconds": 240, "min_seconds": 10, "score": null, "plans": [], "instrumental": true, "audio_input": false, "qualities": ["draft", "standard"], "score_formats": []}));
    assert_eq!(music[0]["capabilities"]["score_formats"], json!(["all", "abc", "json", "midi"]), "what YuE2's way of transcribing said");
    let read: ai_router_client::engines::MusicEngines = serde_json::from_value(json!({"engines": music})).unwrap();
    assert_eq!(read.of(Family::MusicGen).map(|engine| engine.service.as_str()), Some("music-gen"), "a client that asks by the family reads the kind music-gen");
    assert_eq!(read.of_service("ace-step").map(|engine| engine.capabilities.min_seconds), Some(10));
    let sound = wav_bytes(24_000);
    for (spec, input, made_by) in [
        (json!({"kind": "music", "engine": "music-gen", "params": {"tags": "pop", "lyrics": "la", "plan": "full"}}), None, "yue2"),
        (json!({"kind": "music", "params": {"tags": "pop", "lyrics": "la"}}), None, "yue2"),
        (json!({"kind": "music", "params": {"tags": "pop", "duration": 30}}), None, "ace"),
        (json!({"kind": "music", "params": {"tags": "pop", "lyrics": "la", "duration": 260}}), None, "yue2"),
        (json!({"kind": "music", "params": {"tags": "pop", "lyrics": "la", "duration": 8}}), None, "yue2"),
        (json!({"kind": "music", "params": {"tags": "pop", "duration": 30, "only_score": true, "lyrics": "la"}}), None, "yue2"),
        // A quality only one of them takes (sskrc/ai-router#27), where both would make the song.
        (json!({"kind": "music", "params": {"tags": "pop", "lyrics": "la", "duration": 30, "quality": "high"}}), None, "yue2"),
        (json!({"kind": "music", "params": {"tags": "pop", "lyrics": "la", "duration": 30, "quality": "draft"}}), None, "ace"),
        (json!({"kind": "cover", "engine": "music-gen", "params": {"tags": "rock", "lyrics": "la"}}), Some(("song.wav", sound.as_slice())), "yue2"),
        // Named by its kind: that kind's rows, whatever the other would take.
        (json!({"kind": "music", "engine": "ace-step", "params": {"tags": "pop", "lyrics": "la", "duration": 30}}), None, "ace"),
        (json!({"kind": "music", "engine": "music-gen", "params": {"tags": "pop", "lyrics": "la", "duration": 30}}), None, "yue2"),
    ] {
        let (before_yue2, before_ace) = (yue2.requests("generate"), ace.requests("generate"));
        let answer = env.job(&token, spec.clone(), input).await;
        assert_eq!(answer.status, StatusCode::OK, "{spec}: {}", answer.text());
        assert!(answer.job().is_done(), "{spec}: {:?}", answer.job().events());
        let went = if yue2.requests("generate") > before_yue2 { "yue2" } else if ace.requests("generate") > before_ace { "ace" } else { "nowhere" };
        assert_eq!(went, made_by, "{spec}");
    }
    // A kind named is not left for the other: what ACE-Step does not make is refused, not given to YuE2, and the other way.
    for (spec, code) in [
        (json!({"kind": "music", "engine": "ace-step", "params": {"tags": "pop", "lyrics": "la"}}), "duration_required"),
        (json!({"kind": "music", "engine": "ace-step", "params": {"tags": "pop", "lyrics": "la", "duration": 30, "plan": "full"}}), "plan_not_supported"),
        (json!({"kind": "music", "engine": "music-gen", "params": {"tags": "pop", "duration": 30}}), "lyrics_required"),
        (json!({"kind": "music", "engine": "music-gen", "params": {"tags": "pop", "lyrics": "la", "quality": "draft"}}), "quality_not_supported"),
        (json!({"kind": "music", "engine": "no-such-engine", "params": {"tags": "pop", "duration": 30}}), "invalid_engine"),
    ] {
        assert_eq!(env.job(&token, spec.clone(), None).await.code(), code, "{spec}");
    }
    let cover = env.job(&token, json!({"kind": "cover", "engine": "ace-step", "params": {"tags": "rock", "lyrics": "la"}}), Some(("song.wav", sound.as_slice()))).await;
    assert_eq!(cover.code(), "audio_input_not_supported");
    // What no row makes (an instrumental with a plan: YuE2 needs words, ACE-Step has no plans) is
    // given to one of them all the same, which refuses it with its own code before its engine is asked.
    let (before_yue2, before_ace) = (yue2.requests("generate"), ace.requests("generate"));
    let neither = env.job(&token, json!({"kind": "music", "params": {"tags": "pop", "duration": 30, "plan": "full"}}), None).await;
    assert_eq!(neither.status, StatusCode::BAD_REQUEST, "{}", neither.text());
    assert!(["lyrics_required", "plan_not_supported"].contains(&neither.code().as_str()), "{}", neither.code());
    assert_eq!((yue2.requests("generate"), ace.requests("generate")), (before_yue2, before_ace));
}

/// A picture goes to a row that takes its size and count whole, with no row named.
#[tokio::test]
async fn a_picture_goes_to_a_row_that_takes_it_whole() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    r.env.learn().await;
    r.env.found("separator", "http://127.0.0.1:9", Reach::Down);
    for (size, count, row) in [("1536x1536", 1, "paint-big"), ("512x512", 2, "paint"), ("1024x768", 1, "paint-big")] {
        let answer = r.env.post_json(&token, "/v1/images/generations", &[], json!({"prompt": "a lighthouse", "size": size, "n": count})).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        assert_eq!(answer.header("x-ai-row").as_deref(), Some(row), "{size} x{count}");
    }
}

/// The model of the picture-embedding engine is what its status says; nothing
/// until the round asked it, and nothing when it does not answer (an app that
/// keeps its vectors waits for it, the way it waits for the text embedding).
#[tokio::test]
async fn the_picture_embedding_says_its_model() {
    let engine = MockEngine::start().await;
    let env = Env::new(json!([{"service": "clip", "url": engine.url, "id": "clip", "group": "g1"}]));
    let token = env.token("app", WIDE_FILES);
    assert!(env.get(&token, "/v1/engines").await.json().get("clip").is_none(), "nothing was asked yet");
    env.learn().await;
    assert_eq!(env.get(&token, "/v1/engines").await.json()["clip"], json!({"model": "mock/clip-model"}));
    // A token without the kind is not told.
    let narrow = env.token("narrow", r#"{"models": ["*"], "services": ["llm"]}"#);
    assert!(env.get(&narrow, "/v1/engines").await.json().get("clip").is_none());
    // An engine that refuses the router's key says nothing.
    let keyed = MockEngine::start_with_key("not-the-routers").await;
    let env = Env::new(json!([{"service": "clip", "url": keyed.url, "id": "clip", "group": "g1"}]));
    let token = env.token("app", WIDE_FILES);
    env.learn().await;
    assert!(env.get(&token, "/v1/engines").await.json().get("clip").is_none());
}
