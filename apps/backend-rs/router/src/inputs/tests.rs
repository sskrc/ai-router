//! What a call brings in its request (a recording, a picture), read as an
//! upload to keep is (`upload_guard`): a part's head that never ends and a text
//! too long are not held, a large recording reaches the service whole, and a
//! request that stops is ended (chat-product-split-v1b-2026-11-08.md).

use crate::config::FilesConfig;
use crate::testing::{form, post_multipart, trickle, Env, Part, Worker, WIDE_FILES};
use ai_router_core::ai_service_client::mock::{png_bytes, wav_bytes};
use axum::http::StatusCode;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// The routes that take a file in the request, and the field of the file.
const ROUTES: [(&str, &str); 4] = [("/v1/audio/transcriptions", "file"), ("/v1/ocr", "image"), ("/v1/faces", "images"), ("/v1/clip/image", "images")];

/// A router over a worker of the AI services (each on a group of its own, so
/// that one held at the worker holds no other), its file store held to `files`.
async fn rig(files: FilesConfig) -> (Env, Worker) {
    let worker = Worker::start().await;
    let env = Env::with_files(
        json!([
            {"service": "whisper", "url": worker.url, "id": "whisper", "group": "g1"},
            {"service": "yomitoku", "url": worker.url, "id": "ocr", "group": "g2"},
            {"service": "face", "url": worker.url, "id": "faces", "group": "g3"},
            {"service": "clip", "url": worker.url, "id": "clip", "group": "g4"}
        ]),
        files,
    );
    (env, worker)
}

/// A token that may call every route, and keeps no files (an indexer's).
const NO_FILES: &str = r#"{"models": ["*"], "services": ["whisper", "ocr", "faces", "clip"], "rate_per_minute": 100000}"#;

/// A part's head that never ends is not held up to the route's limit, on any of
/// the routes: the call is ended once what the multipart reader holds runs past
/// a little, and the rest of the body is never taken. Nor is a text part longer
/// than a text may be.
#[tokio::test]
async fn a_head_that_never_ends_is_not_held() {
    let (env, worker) = rig(FilesConfig { max_file_mb: 64, ..Default::default() }).await;
    let token = env.token("index", NO_FILES);
    for (path, field) in ROUTES {
        let taken = Arc::new(AtomicUsize::new(0));
        let mut pieces = vec![format!("--b\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"a\"\r\nX-Long: ").into_bytes()];
        pieces.extend((0..512).map(|_| vec![b'a'; 64 << 10]));
        let answer = post_multipart(env.app.clone(), &token, path, trickle(pieces, taken.clone(), false)).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_multipart"), "{path}");
        let taken = taken.load(Ordering::SeqCst);
        assert!(taken < 3 << 20, "{path}: the server took {taken} bytes of a 32 MiB head");

        let taken = Arc::new(AtomicUsize::new(0));
        let mut pieces = vec![b"--b\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n".to_vec()];
        pieces.extend((0..512).map(|_| vec![b'm'; 64 << 10]));
        let answer = post_multipart(env.app.clone(), &token, path, trickle(pieces, taken.clone(), false)).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "field_too_large"), "{path}");
        let taken = taken.load(Ordering::SeqCst);
        assert!(taken < 3 << 20, "{path}: the server took {taken} bytes of a 32 MiB text");
    }
    assert_eq!(worker.count("transcribe") + worker.count("ocr") + worker.count("faces") + worker.count("embed"), 0);
    // The parts are still read through: a picture after a text part is read.
    let png = png_bytes(8, 8);
    let body = form(&[("device", b"cpu")], "image", "a.png", &png);
    let answer = post_multipart(env.app.clone(), &token, "/v1/ocr", body.into()).await;
    assert_eq!((answer.status, answer.json()["text"].as_str()), (StatusCode::OK, Some(format!("{} bytes of text", png.len()).as_str())), "{}", answer.text());
}

/// A large recording that is read as it comes is not cut short by the bound on
/// what the reader holds: the service is sent all of it, whether it came in one
/// frame or in frames larger than the pieces the reader is handed.
#[tokio::test]
async fn a_large_recording_is_sent_whole() {
    let (env, worker) = rig(FilesConfig { max_file_mb: 64, ..Default::default() }).await;
    let token = env.token("app", WIDE_FILES);
    for (samples, frame) in [(12_000_000u32, None), (12_000_001, Some(3 << 20))] {
        let sound = wav_bytes(samples);
        let body = form(&[("response_format", b"text")], "file", "long.wav", &sound);
        let body = match frame {
            None => axum::body::Body::from(body),
            Some(frame) => trickle(body.chunks(frame).map(<[u8]>::to_vec).collect(), Arc::default(), false),
        };
        let answer = post_multipart(env.app.clone(), &token, "/v1/audio/transcriptions", body).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        assert_eq!(worker.seen.files.lock().last().cloned(), Some(("audio.wav".to_string(), sound.len())));
    }
    assert_eq!(worker.count("transcribe"), 2);
    // What was received is gone once the call is over.
    assert_eq!(std::fs::read_dir(env.state.files.root().join("tmp")).map(|dir| dir.count()).unwrap_or(0), 0);
}

/// A call takes its place among the token's before anything of its file is
/// read: one that has sent nothing yet holds it. One that sends nothing for
/// `upload_idle_seconds` is ended (`408 upload_idle`) and gives it back, and
/// leaves nothing behind.
#[tokio::test]
async fn a_call_that_sends_nothing_is_ended() {
    let (env, worker) = rig(FilesConfig { uploads_per_token: 1, upload_idle_seconds: 1, ..Default::default() }).await;
    let token = env.token("index", NO_FILES);
    let first = {
        let (app, token) = (env.app.clone(), token.clone());
        tokio::spawn(async move { post_multipart(app, &token, "/v1/audio/transcriptions", trickle(vec![b"--b\r\n".to_vec()], Arc::default(), true)).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let sound = wav_bytes(16_000);
    let busy = env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::File("file", "b.wav", &sound)]).await;
    assert_eq!((busy.status, busy.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "uploads_busy"), "the first holds the place though it sent no file yet");
    let first = first.await.unwrap();
    assert_eq!((first.status, first.code().as_str()), (StatusCode::REQUEST_TIMEOUT, "upload_idle"));
    // One that stops in the middle of its file is ended too, and leaves nothing behind.
    let mut started = form(&[], "images", "c.png", &png_bytes(9, 9));
    started.truncate(started.len() / 2);
    let stopped = post_multipart(env.app.clone(), &token, "/v1/faces", trickle(vec![started], Arc::default(), true)).await;
    assert_eq!((stopped.status, stopped.code().as_str()), (StatusCode::REQUEST_TIMEOUT, "upload_idle"));
    assert_eq!(std::fs::read_dir(env.state.files.root().join("tmp")).map(|dir| dir.count()).unwrap_or(0), 0, "nothing of it is left");
    assert_eq!(worker.count("transcribe") + worker.count("faces"), 0);
    let answer = env.post_form(&token, "/v1/audio/transcriptions", &[], &[Part::File("file", "b.wav", &sound)]).await;
    assert_eq!(answer.status, StatusCode::OK, "it gave its place back: {}", answer.text());
}

/// One token's calls hold no more than its share of what is being received
/// (`spool_mb_per_token`), though it keeps no files: another token's call comes
/// in while the first holds all its share.
#[tokio::test]
async fn one_tokens_calls_hold_no_more_than_its_share() {
    // A share of 1 MiB of 4: two recordings of 600 kB are more than it.
    let (env, worker) = rig(FilesConfig { max_file_mb: 1, total_mb: 10, uploads_per_token: 4, spool_mb: Some(4), ..Default::default() }).await;
    let (index, app) = (env.token("index", NO_FILES), env.token("app", NO_FILES));
    let gate = worker.gate();
    let held = wav_bytes(300_000);
    let first = {
        let (env_app, token, sound) = (env.app.clone(), index.clone(), held.clone());
        tokio::spawn(async move { post_multipart(env_app, &token, "/v1/audio/transcriptions", form(&[], "file", "a.wav", &sound).into()).await })
    };
    for _ in 0..200 {
        if worker.count("transcribe") == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(worker.count("transcribe"), 1, "the first holds its recording while the service works on it");
    // Taken in, it would wait behind the first for the row: it is answered at once.
    let more = tokio::time::timeout(std::time::Duration::from_secs(10), env.post_form(&index, "/v1/audio/transcriptions", &[], &[Part::File("file", "b.wav", &wav_bytes(300_001))])).await.expect("answered at once");
    assert_eq!((more.status, more.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "uploads_busy"), "the token's share");
    let theirs = env.post_form(&app, "/v1/ocr", &[], &[Part::File("image", "a.png", &png_bytes(8, 8))]).await;
    assert_eq!(theirs.status, StatusCode::OK, "another token's call comes in: {}", theirs.text());
    gate.add_permits(10);
    assert_eq!(first.await.unwrap().status, StatusCode::OK);
    let again = env.post_form(&index, "/v1/audio/transcriptions", &[], &[Part::File("file", "b.wav", &wav_bytes(300_001))]).await;
    assert_eq!(again.status, StatusCode::OK, "what the first held was given back: {}", again.text());
}
