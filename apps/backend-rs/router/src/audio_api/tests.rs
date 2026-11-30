//! Transcriptions and speech over HTTP, against a whisper service and a speech
//! engine made in the tests.

use crate::testing::{Env, Part, Worker, WIDE_FILES};
use axum::http::StatusCode;
use ai_router_core::ai_service_client::mock::{wav_bytes, Behavior, MockEngine};
use serde_json::json;
use std::time::Duration;

struct Rig {
    env: Env,
    worker: Worker,
    engine: MockEngine,
}

async fn rig() -> Rig {
    let worker = Worker::start().await;
    let engine = MockEngine::start().await;
    let env = Env::new(json!([
        {"service": "whisper", "url": worker.url, "id": "whisper", "group": "g1"},
        {"service": "kokoro", "url": engine.url, "id": "voice", "group": "g2"}
    ]));
    Rig { env, worker, engine }
}

fn recording() -> Vec<u8> {
    wav_bytes(16_000)
}

#[tokio::test]
async fn a_recording_is_transcribed_in_each_format() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let sound = recording();
    let send = |format: &'static str| {
        let (env, token, sound) = (&r.env, token.clone(), sound.clone());
        async move { env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("model", "whisper"), Part::Text("response_format", format), Part::File("file", "talk.wav", &sound)]).await }
    };
    let json = send("json").await;
    assert_eq!(json.status, StatusCode::OK, "{}", json.text());
    assert_eq!(json.json(), json!({"text": "こんにちは 世界"}));
    assert_eq!(json.header("x-ai-row").as_deref(), Some("whisper"));
    assert_eq!(json.header("x-ai-class").as_deref(), Some("interactive"));
    assert_eq!(r.worker.seen.files.lock().clone(), vec![("audio.wav".to_string(), sound.len())], "the service is sent the sound as it is, by a name its decoder takes");

    let verbose = send("verbose_json").await.json();
    assert_eq!((verbose["task"].as_str(), verbose["language"].as_str(), verbose["duration"].as_f64()), (Some("transcribe"), Some("ja"), Some(3725.25)));
    assert_eq!(verbose["segments"][1], json!({"id": 1, "start": 1.5, "end": 3725.25, "text": "世界"}));
    assert_eq!(send("text").await.text(), "こんにちは 世界");
    assert_eq!(send("srt").await.text(), "1\n00:00:00,000 --> 00:00:01,500\nこんにちは\n\n2\n00:00:01,500 --> 01:02:05,250\n世界\n\n");
    assert_eq!(send("vtt").await.text(), "WEBVTT\n\n00:00:00.000 --> 00:00:01.500\nこんにちは\n\n00:00:01.500 --> 01:02:05.250\n世界\n\n");
    assert_eq!(r.worker.count("transcribe"), 1, "the same recording was transcribed once; the rest came from what was remembered");
    assert!(send("pdf").await.code() == "unsupported_response_format");
}

/// What the same token has had transcribed is not done again; another token
/// has it done for itself.
#[tokio::test]
async fn a_recording_is_transcribed_once_for_its_token() {
    let r = rig().await;
    let (first, second) = (r.env.token("one", WIDE_FILES), r.env.token("two", WIDE_FILES));
    let sound = recording();
    let ask = |token: String| {
        let (env, sound) = (&r.env, sound.clone());
        async move { env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("model", "whisper"), Part::File("file", "talk.wav", &sound)]).await }
    };
    assert_eq!(ask(first.clone()).await.status, StatusCode::OK);
    assert_eq!(ask(first.clone()).await.status, StatusCode::OK);
    assert_eq!(r.worker.count("transcribe"), 1);
    assert_eq!(ask(second).await.status, StatusCode::OK);
    assert_eq!(r.worker.count("transcribe"), 2, "another token's call is its own");
    // A token whose policy has no memo remembers nothing.
    let bare = r.env.token("bare", r#"{"models": ["*"], "services": ["whisper"]}"#);
    assert_eq!(ask(bare.clone()).await.status, StatusCode::OK);
    assert_eq!(ask(bare).await.status, StatusCode::OK);
    assert_eq!(r.worker.count("transcribe"), 4);
}

#[tokio::test]
async fn a_recording_comes_with_the_call_and_nothing_else_names_one() {
    let r = rig().await;
    let mine = r.env.token("mine", WIDE_FILES);
    let ok = r.env.post_form(&mine, "/v1/audio/transcriptions", &[], &[Part::File("file", "talk.wav", &recording()), Part::Text("response_format", "text")]).await;
    assert_eq!((ok.status, ok.text().as_str()), (StatusCode::OK, "こんにちは 世界"));
    let picture = ai_router_core::ai_service_client::mock::png_bytes(8, 8);
    let wrong = r.env.post_form(&mine, "/v1/audio/transcriptions", &[], &[Part::File("file", "a.png", &picture)]).await;
    assert_eq!((wrong.status, wrong.code().as_str()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media"), "a picture is not a recording");
    // The router keeps no file to name: an id is not an input.
    let by_id = r.env.post_form(&mine, "/v1/audio/transcriptions", &[], &[Part::Text("file_id", "file_0")]).await;
    assert_eq!(by_id.code(), "file_missing");
    let none = r.env.post_form(&mine, "/v1/audio/transcriptions", &[], &[Part::Text("model", "whisper")]).await;
    assert_eq!(none.code(), "file_missing");
    let script = r.env.post_form(&mine, "/v1/audio/transcriptions", &[], &[Part::File("file", "talk.wav", b"#!/bin/sh\n")]).await;
    assert_eq!((script.status, script.code().as_str()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media"));
    assert_eq!(r.worker.count("transcribe"), 1, "what was refused never reached the service");
}

/// What whisper cannot be asked is said and not done.
#[tokio::test]
async fn what_whisper_is_not_asked_is_said() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let answer = r
        .env
        .post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("temperature", "0.2"), Part::Text("timestamp_granularities[]", "word"), Part::File("file", "a.wav", &recording())])
        .await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.header("x-ai-ignored").as_deref(), Some("temperature,timestamp_granularities"));
}

#[tokio::test]
async fn language_and_prompt_are_forwarded_and_memoized_separately() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let sound = recording();
    let first = r
        .env
        .post_form(
            &token,
            "/v1/audio/transcriptions",
            &[],
            &[Part::Text("language", "ja"), Part::Text("prompt", "クラックス"), Part::File("file", "a.wav", &sound)],
        )
        .await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.header("x-ai-ignored"), None);
    let fields = r.worker.seen.transcribe_fields.lock().clone();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].get("language").map(String::as_str), Some("ja"));
    assert_eq!(fields[0].get("prompt").map(String::as_str), Some("クラックス"));

    // Same options: served from memo.
    let cached = r
        .env
        .post_form(
            &token,
            "/v1/audio/transcriptions",
            &[],
            &[Part::Text("language", "ja"), Part::Text("prompt", "クラックス"), Part::File("file", "a.wav", &sound)],
        )
        .await;
    assert_eq!(cached.status, StatusCode::OK);
    assert_eq!(r.worker.count("transcribe"), 1);

    // Different language: bypasses memo and reaches the service.
    let second = r
        .env
        .post_form(
            &token,
            "/v1/audio/transcriptions",
            &[],
            &[Part::Text("language", "en"), Part::File("file", "a.wav", &sound)],
        )
        .await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(r.worker.count("transcribe"), 2);
}

#[tokio::test]
async fn verbose_json_includes_avg_logprob_and_no_speech_prob() {
    let r = rig().await;
    *r.worker.seen.transcribe_probs.lock() = Some((-0.25, 0.03));
    let token = r.env.token("app", WIDE_FILES);
    let answer = r
        .env
        .post_form(
            &token,
            "/v1/audio/transcriptions",
            &[],
            &[Part::Text("response_format", "verbose_json"), Part::File("file", "a.wav", &recording())],
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK);
    let json = answer.json();
    assert_eq!(json["segments"][0]["avg_logprob"].as_f64(), Some(-0.25));
    assert_eq!(json["segments"][0]["no_speech_prob"].as_f64(), Some(0.03));
}

#[tokio::test]
async fn streaming_transcriptions_emit_sse_deltas_and_done() {
    let r = rig().await;
    *r.worker.seen.transcribe_probs.lock() = Some((-0.18, 0.02));
    let token = r.env.token("app", WIDE_FILES);
    let sound = recording();

    let bad = r
        .env
        .post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("stream", "maybe"), Part::File("file", "a.wav", &sound)])
        .await;
    assert_eq!(bad.code(), "invalid_stream");

    let bad_fmt = r
        .env
        .post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("stream", "true"), Part::Text("response_format", "srt"), Part::File("file", "a.wav", &sound)])
        .await;
    assert_eq!(bad_fmt.code(), "unsupported_response_format");

    let sse = r
        .env
        .post_form(
            &token,
            "/v1/audio/transcriptions",
            &[],
            &[
                Part::Text("stream", "true"),
                Part::Text("response_format", "verbose_json"),
                Part::Text("language", "ja"),
                Part::File("file", "a.wav", &sound),
            ],
        )
        .await;
    assert_eq!(sse.status, StatusCode::OK);
    assert_eq!(sse.header("content-type").as_deref(), Some("text/event-stream"));
    let body = sse.text();
    assert!(body.contains("event: transcript.text.delta"), "{body}");
    assert!(body.contains("\"delta\":\"こんにちは\""), "{body}");
    assert!(body.contains("\"delta\":\"世界\""), "{body}");
    assert!(body.contains("event: transcript.text.done"), "{body}");
    assert!(body.contains("\"text\":\"こんにちは 世界\""), "{body}");
    assert!(body.contains("\"avg_logprob\":-0.18"), "{body}");
    assert_eq!(r.worker.count("transcribe"), 1);

    // Second streaming call with the same file & options hits the memo and still streams SSE.
    let cached_sse = r
        .env
        .post_form(
            &token,
            "/v1/audio/transcriptions",
            &[],
            &[
                Part::Text("stream", "true"),
                Part::Text("language", "ja"),
                Part::File("file", "a.wav", &sound),
            ],
        )
        .await;
    assert_eq!(cached_sse.status, StatusCode::OK);
    assert_eq!(cached_sse.header("content-type").as_deref(), Some("text/event-stream"));
    assert!(cached_sse.text().contains("transcript.text.done"));
    assert_eq!(r.worker.count("transcribe"), 1);
}

async fn transcribe(r: &Rig, token: &str, model: &str, headers: &[(&str, &str)], sound: &[u8]) -> crate::testing::Answer {
    r.env.post_form(token, "/v1/audio/transcriptions", headers, &[Part::Text("model", model), Part::File("file", "a.wav", sound)]).await
}

#[tokio::test]
async fn the_policy_the_row_and_the_limits_are_kept() {
    let r = rig().await;
    let sound = recording();
    let without = r.env.token("without", r#"{"models": ["*"], "services": ["llm"]}"#);
    assert_eq!(transcribe(&r, &without, "whisper", &[], &sound).await.code(), "service_not_allowed");
    let narrow = r.env.token("narrow", r#"{"models": ["voice"], "services": ["whisper", "tts"]}"#);
    assert_eq!(transcribe(&r, &narrow, "whisper", &[], &sound).await.code(), "model_not_found", "a row its policy does not list");
    let app = r.env.token("app", WIDE_FILES);
    assert_eq!(transcribe(&r, &app, "whisper-9", &[], &sound).await.code(), "model_not_found");
    assert_eq!(transcribe(&r, &app, "whisper", &[("x-ai-priority", "urgent")], &sound).await.code(), "invalid_priority");
    let window = transcribe(&r, &app, "whisper", &[("x-ai-priority", "batch")], &sound).await;
    assert_eq!((window.status, window.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "window_required"));
    assert_eq!(window.header("retry-after").as_deref(), Some("5"));
    assert_eq!(r.worker.count("transcribe"), 0);

    // A row the round found down is not called.
    r.env.found("whisper", &r.worker.url, crate::liveness::Reach::Down);
    let down = transcribe(&r, &app, "whisper", &[], &sound).await;
    assert_eq!((down.status, down.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_down"));

    // A service that fails is a 502 with a code, not its words.
    r.env.found("whisper", &r.worker.url, crate::liveness::Reach::Up);
    *r.worker.seen.refuse.lock() = Some(500);
    let failed = transcribe(&r, &app, "whisper", &[], &sound).await;
    assert_eq!((failed.status, failed.code().as_str()), (StatusCode::BAD_GATEWAY, "upstream_error"));
    assert!(!failed.text().contains("refused"));
}

/// A token's running calls of a class are counted: the second while the first
/// runs is a 429, and the engine serves one at a time (the second never
/// reaches it).
#[tokio::test]
async fn running_calls_of_a_token_are_counted() {
    let r = rig().await;
    let token = r.env.token("one", r#"{"models": ["*"], "services": ["whisper"], "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}, "rate_per_minute": 1000}"#);
    let gate = r.worker.gate();
    let sound = recording();
    let env = std::sync::Arc::new(r.env);
    let first = {
        let (env, token, sound) = (env.clone(), token.clone(), sound.clone());
        tokio::spawn(async move { env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("response_format", "text"), Part::File("file", "a.wav", &sound)]).await })
    };
    for _ in 0..200 {
        if r.worker.count("transcribe") == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(r.worker.count("transcribe"), 1, "the first reached the service");
    let second = env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::File("file", "b.wav", &wav_bytes(8000))]).await;
    assert_eq!((second.status, second.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "too_many_running"));
    assert_eq!(second.header("retry-after").as_deref(), Some("1"));
    gate.add_permits(10);
    assert_eq!(first.await.unwrap().status, StatusCode::OK);
    let third = env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::File("file", "b.wav", &wav_bytes(8000))]).await;
    assert_eq!(third.status, StatusCode::OK, "the count came down when the first ended");
}

/// A streamed transcription holds its place among the token's running calls until the stream
/// ends, not only until the answer starts (issue-audit-fixes-2026-11-24.md).
#[tokio::test]
async fn a_streamed_transcription_is_counted_until_it_ends() {
    let r = rig().await;
    let token = r.env.token("one", r#"{"models": ["*"], "services": ["whisper"], "concurrency": {"interactive": 1, "user_job": 1, "batch": 1}, "rate_per_minute": 1000}"#);
    let gate = r.worker.gate();
    let sound = recording();
    let env = std::sync::Arc::new(r.env);
    let first = {
        let (env, token, sound) = (env.clone(), token.clone(), sound.clone());
        tokio::spawn(async move { env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("stream", "true"), Part::File("file", "a.wav", &sound)]).await })
    };
    for _ in 0..200 {
        if r.worker.count("transcribe") == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(r.worker.count("transcribe"), 1, "the first reached the service");
    // The service has answered the head of its stream, and the router its own.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let second = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("stream", "true"), Part::File("file", "b.wav", &wav_bytes(8000))]),
    )
    .await
    .expect("the second was let in and waits for the row");
    assert_eq!((second.status, second.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "too_many_running"));
    gate.add_permits(10);
    let first = first.await.unwrap();
    assert_eq!(first.status, StatusCode::OK);
    assert!(first.text().contains("transcript.text.done"), "{}", first.text());
    let third = env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::Text("stream", "true"), Part::File("file", "b.wav", &wav_bytes(8000))]).await;
    assert_eq!(third.status, StatusCode::OK, "the count came down when the stream ended");
}

// ------------------------------------------------------------- speech

#[tokio::test]
async fn a_text_is_read_aloud_in_pieces_and_comes_back_as_one_sound() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let sentence = "これは一つの文です。";
    let text = sentence.repeat(250); // 2,500 characters: three pieces at least
    let answer = r.env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voice", "input": text, "voice": "af_heart", "speed": 1.25})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.header("content-type").as_deref(), Some("audio/wav"));
    assert!(r.engine.requests("speech") >= 3);
    // The mock's sound is 2,400 samples a character at 24 kHz: all the text is in it.
    let seconds = crate::speech_text::seconds(&answer.body).unwrap();
    assert!((seconds - 2500.0 * 2400.0 / 24_000.0).abs() < 1.0, "{seconds}");
    let last = r.engine.last_body("speech").unwrap();
    assert_eq!((last["voice"].as_str(), last["lang"].as_str(), last["speed"].as_f64()), (Some("af_heart"), Some("en"), Some(1.25)), "the voice's language, and the speed");
    // No voice is the engine's first.
    let first = r.env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voice", "input": "hi", "response_format": "wav"})).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(r.engine.last_body("speech").unwrap()["voice"], "jf_alpha");
}

#[tokio::test]
async fn a_reading_that_cannot_be_made_is_refused_with_a_code() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let ask = |body: serde_json::Value| {
        let (env, token) = (&r.env, token.clone());
        async move { env.post_json(&token, "/v1/audio/speech", &[], body).await }
    };
    for (body, code) in [
        (json!({"model": "voice"}), "invalid_input"),
        (json!({"model": "voice", "input": "  "}), "invalid_input"),
        (json!({"model": "voice", "input": "あ".repeat(4097)}), "input_too_long"),
        (json!({"model": "voice", "input": "a", "voice": "nobody"}), "unknown_voice"),
        (json!({"model": "voice", "input": "a", "voice": "../escape"}), "unknown_voice"),
        (json!({"model": "voice", "input": "a", "speed": 4.0}), "invalid_speed"),
        (json!({"model": "voice", "input": "a", "pitch": 1.5}), "invalid_pitch"),
        (json!({"model": "voice", "input": "a", "pitch": "high"}), "invalid_pitch"),
        (json!({"model": "voice", "input": "a", "intonation": 4.5}), "invalid_intonation"),
        (json!({"model": "voice", "input": "a", "volume": -1}), "invalid_volume"),
        (json!({"model": "voice", "input": "a", "kana": "yes"}), "invalid_request"),
        (json!({"model": "voice", "input": "a", "response_format": "mp3"}), "unsupported_response_format"),
        (json!({"model": "other", "input": "a"}), "model_not_found"),
    ] {
        assert_eq!(ask(body.clone()).await.code(), code, "{body}");
    }
    assert_eq!(r.engine.requests("speech"), 0);
    // An engine whose sound is not a WAV is a failure of the engine.
    r.engine.set(Behavior { wrong_magic: true, ..Behavior::default() });
    let bad = ask(json!({"model": "voice", "input": "a"})).await;
    assert_eq!((bad.status, bad.code().as_str()), (StatusCode::BAD_GATEWAY, "upstream_error"));
    let without = r.env.token("without", r#"{"models": ["*"], "services": ["whisper"]}"#);
    assert_eq!(r.env.post_json(&without, "/v1/audio/speech", &[], json!({"model": "voice", "input": "a"})).await.code(), "service_not_allowed");
}

/// The wrapper's settings asked of a row of another engine are left out of the reading, not
/// refused, and the caller is told which (`X-AI-Ignored`); a text in kana notation is read plainly.
#[tokio::test]
async fn the_wrappers_settings_are_left_out_by_another_engine_and_said() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let answer = r.env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voice", "input": "タロー'、コンニチワ'", "intonation": 2.0, "pitch": 0.1, "kana": true, "volume": null, "post_phoneme_length": 0.3})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.header("x-ai-ignored").as_deref(), Some("pitch,intonation,post_phoneme_length,kana"), "the fields asked (a null is not), and kana is read as plain text");
    let sent = r.engine.last_body("speech").unwrap();
    for field in ["pitch", "intonation", "volume", "post_phoneme_length", "kana"] {
        assert!(sent.get(field).is_none(), "{field} was sent: {sent}");
    }
    assert_eq!(sent["text"], "タロー'、コンニチワ'");
    // `kana: false` asks nothing, and a reading with none of them names none.
    let plain = r.env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voice", "input": "a", "kana": false})).await;
    assert_eq!((plain.status, plain.header("x-ai-ignored")), (StatusCode::OK, None));
    // Out of range is still refused, whatever the row.
    assert_eq!(r.env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voice", "input": "a", "intonation": 4.5})).await.code(), "invalid_intonation");
    assert_eq!(r.env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voice", "input": "a", "pre_phoneme_length": 5.5})).await.code(), "invalid_phoneme_length");
}

/// The first piece of the wrapper's reading is given the time of an engine's start besides; no other piece, no other engine.
#[test]
fn only_the_first_piece_of_the_wrappers_reading_is_given_the_time_of_a_start() {
    assert_eq!(super::piece_timeout(true, 0), Duration::from_secs(240));
    assert_eq!(super::piece_timeout(true, 1), super::PIECE_TIMEOUT);
    assert_eq!((super::piece_timeout(false, 0), super::piece_timeout(false, 3)), (super::PIECE_TIMEOUT, super::PIECE_TIMEOUT));
}

/// `POST /v1/audio/speech` with `stream: true` relays `POST /tts/stream` from `tts-wrapper`,
/// and strips intermediate WAV headers when a long input is split into multiple pieces.
#[tokio::test]
async fn speech_streams_from_tts_wrapper_for_single_and_multi_piece() {
    use ai_router_core::ai_service_client::mock_tts_wrapper::MockTtsWrapper;

    let tts = MockTtsWrapper::start().await;
    let env = Env::new(json!([{"service": "tts-wrapper", "url": tts.url, "id": "voices", "group": "g1"}]));
    let token = env.token("app", r#"{"models": ["*"], "services": ["tts"]}"#);

    let bad = env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voices", "input": "こんにちは", "voice": "voicevox.3", "stream": "yes"})).await;
    assert_eq!((bad.status, bad.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_stream"));

    let single = env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voices", "input": "こんにちは", "voice": "voicevox.3", "stream": true})).await;
    assert_eq!(single.status, StatusCode::OK);
    assert_eq!(single.headers.get("content-type").and_then(|v| v.to_str().ok()), Some("audio/wav"));
    assert!(single.body.starts_with(b"RIFF"));
    assert_eq!(u32::from_le_bytes(single.body[4..8].try_into().unwrap()), u32::MAX);
    assert!(tts.seen().iter().any(|s| s.path == "/tts/stream"));
    let single_samples_len = single.body.len() - 44;

    // Multi-piece (> 1000 chars): 3 pieces -> 1 WAV header (0xFFFFFFFF) + 3x samples, no extra "RIFF" headers in the middle.
    let long = "こんにちは。".repeat(400);
    let multi = env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voices", "input": long, "voice": "voicevox.3", "stream": true})).await;
    assert_eq!(multi.status, StatusCode::OK);
    assert!(multi.body.starts_with(b"RIFF"));
    assert_eq!(u32::from_le_bytes(multi.body[4..8].try_into().unwrap()), u32::MAX);
    assert_eq!(multi.body.windows(4).filter(|w| *w == b"RIFF").count(), 1);
    assert_eq!(multi.body.len(), 44 + single_samples_len * 3);
}

/// Only the VOICEVOX/COEIROINK wrapper reads a text's accents: another engine's row says so, and is not asked
/// (sskrc/ai-router#23).
#[tokio::test]
async fn another_engine_has_no_accent_phrases() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let answer = r.env.post_json(&token, "/v1/audio/accent-phrases", &[], json!({"model": "voice", "input": "こんにちは"})).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "accent_not_supported"));
    let phrases = json!([{"moras": [{"text": "ア", "vowel": "a"}], "accent": 1}]);
    let answer = r.env.post_json(&token, "/v1/audio/speech", &[], json!({"model": "voice", "accent_phrases": phrases})).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "accent_not_supported"));
    assert!(r.engine.last_body("speech").is_none());
}

/// Another engine's voice has no character's pictures or terms.
#[tokio::test]
async fn another_engines_voice_has_no_pictures() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    for what in ["icon", "portrait", "policy"] {
        let answer = r.env.get(&token, &format!("/v1/audio/voices/jf_alpha/{what}")).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::NOT_FOUND, "not_found"), "{what}");
    }
}
