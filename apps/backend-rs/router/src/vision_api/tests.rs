//! OCR, faces and CLIP over HTTP, against a worker made in the tests.

use crate::testing::{Env, Part, Worker, WIDE_FILES};
use axum::http::StatusCode;
use ai_router_core::ai_service_client::mock::png_bytes;
use serde_json::json;

async fn rig() -> (Env, Worker) {
    let worker = Worker::start().await;
    let env = Env::new(json!([
        {"service": "yomitoku", "url": worker.url, "id": "ocr", "group": "g1"},
        {"service": "face", "url": worker.url, "id": "faces", "group": "g1"},
        {"service": "clip", "url": worker.url, "id": "clip", "group": "g1"}
    ]));
    (env, worker)
}

#[tokio::test]
async fn a_picture_is_read_and_remembered_for_its_token() {
    let (env, worker) = rig().await;
    let (mine, theirs) = (env.token("mine", WIDE_FILES), env.token("theirs", WIDE_FILES));
    let png = png_bytes(8, 8);
    let read = |token: String, device: &'static str| {
        let (env, png) = (&env, png.clone());
        async move { env.post_form(&token, "/v1/ocr", &[], &[Part::Text("device", device), Part::File("image", "page.png", &png)]).await }
    };
    let answer = read(mine.clone(), "cuda:1").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.json()["text"], format!("{} bytes of text", png.len()));
    assert_eq!(answer.header("x-ai-row").as_deref(), Some("ocr"));
    assert_eq!(worker.seen.devices.lock().clone(), ["cuda:1"]);
    read(mine.clone(), "cuda:1").await;
    assert_eq!(worker.count("ocr"), 1, "the same picture, row and device: what was read");
    read(mine.clone(), "cpu").await;
    assert_eq!(worker.count("ocr"), 2, "another device is another reading");
    read(theirs.clone(), "cuda:1").await;
    assert_eq!(worker.count("ocr"), 3, "another token's picture is its own");
    // A `file_id` names nothing: the router keeps no file, so the picture has to come with the call.
    assert_eq!(env.post_form(&mine, "/v1/ocr", &[], &[Part::Text("file_id", "file_0")]).await.code(), "file_missing");
}

#[tokio::test]
async fn what_is_not_a_picture_or_a_device_is_refused() {
    let (env, worker) = rig().await;
    let token = env.token("app", WIDE_FILES);
    let sound = ai_router_core::ai_service_client::mock::wav_bytes(100);
    for (parts, code) in [
        (vec![Part::File("image", "page.png", &sound)], "unsupported_media"),
        (vec![Part::File("image", "page.png", b"%PDF-1.7\n")], "unsupported_media"),
        (vec![Part::Text("device", "cuda:99x"), Part::File("image", "a.png", &png_bytes(8, 8))], "invalid_device"),
        (vec![Part::Text("device", "../gpu"), Part::File("image", "a.png", &png_bytes(8, 8))], "invalid_device"),
        (vec![Part::Text("model", "faces"), Part::File("image", "a.png", &png_bytes(8, 8))], "model_not_found"),
        (vec![Part::Text("model", "ocr")], "file_missing"),
    ] {
        assert_eq!(env.post_form(&token, "/v1/ocr", &[], &parts).await.code(), code);
    }
    let without = env.token("without", r#"{"models": ["*"], "services": ["faces"]}"#);
    assert_eq!(env.post_form(&without, "/v1/ocr", &[], &[Part::File("image", "a.png", &png_bytes(8, 8))]).await.code(), "service_not_allowed");
    assert_eq!(worker.count("ocr"), 0, "nothing reached the worker");
}

/// Faces and CLIP take the pictures in a batch: the parts, in the order given; and answer one result each.
#[tokio::test]
async fn pictures_are_sent_in_a_batch_in_order() {
    let (env, worker) = rig().await;
    let token = env.token("app", WIDE_FILES);
    let (a, b, c) = (png_bytes(8, 8), png_bytes(9, 9), png_bytes(10, 10));
    let faces = env.post_form(&token, "/v1/faces", &[], &[Part::File("images", "a.png", &a), Part::File("images", "b.png", &b), Part::File("images", "c.png", &c)]).await;
    assert_eq!(faces.status, StatusCode::OK, "{}", faces.text());
    assert_eq!(faces.json()["results"].as_array().unwrap().len(), 3);
    assert_eq!(worker.seen.batches.lock().last().unwrap().clone(), [a.len(), b.len(), c.len()]);

    let clip = env.post_form(&token, "/v1/clip/image", &[], &[Part::File("images", "a.png", &a), Part::Text("include_perceptual_hash", "true")]).await;
    assert_eq!(clip.status, StatusCode::OK, "{}", clip.text());
    assert_eq!(clip.json()["results"][0]["embedding"], json!([0.0, 0.5]));
    assert_eq!(worker.seen.options.lock().last().unwrap()["include_perceptual_hash"], true);

    let text = env.post_json(&token, "/v1/clip/text", &[], json!({"texts": ["a cat", "犬"]})).await;
    assert_eq!(text.status, StatusCode::OK, "{}", text.text());
    assert_eq!(text.json(), json!({"model": "clip-fake", "vectors": [[5.0, 1.0], [1.0, 1.0]]}));
    assert_eq!(worker.seen.texts.lock().last().unwrap().clone(), ["a cat", "犬"]);
}

/// A batch names the moment of a video each picture was cut at; the worker
/// is told, in the order of the pictures; a list that does not fit them, or
/// is not one, is refused.
#[tokio::test]
async fn the_moments_of_a_videos_frames_reach_the_worker() {
    let (env, worker) = rig().await;
    let token = env.token("app", WIDE_FILES);
    let (a, b) = (png_bytes(8, 8), png_bytes(9, 9));
    let faces = env.post_form(&token, "/v1/faces", &[], &[Part::File("images", "a.png", &a), Part::File("images", "b.png", &b), Part::Text("frame_ms", "[0, 40000]")]).await;
    assert_eq!(faces.status, StatusCode::OK, "{}", faces.text());
    assert_eq!(worker.seen.options.lock().last().unwrap()["frame_ms"], json!([0, 40000]));
    let still = env.post_form(&token, "/v1/faces", &[], &[Part::File("images", "a.png", &a)]).await;
    assert_eq!(still.status, StatusCode::OK);
    assert_eq!(worker.seen.options.lock().last().unwrap()["frame_ms"], json!([null]), "no moment is a still");
    for wrong in ["[0]", "[0, -1]", "not json", "{}"] {
        let refused = env.post_form(&token, "/v1/faces", &[], &[Part::File("images", "a.png", &a), Part::File("images", "b.png", &b), Part::Text("frame_ms", wrong)]).await;
        assert_eq!(refused.code(), "invalid_frame_ms", "{wrong}");
    }
}

#[tokio::test]
async fn a_batch_the_router_will_not_take_is_refused() {
    let (env, worker) = rig().await;
    let token = env.token("app", WIDE_FILES);
    let png = png_bytes(8, 8);
    let many: Vec<Part> = (0..33).map(|_| Part::File("images", "a.png", &png)).collect();
    assert_eq!(env.post_form(&token, "/v1/faces", &[], &many).await.code(), "too_many_files");
    assert_eq!(env.post_form(&token, "/v1/faces", &[], &[Part::Text("model", "faces")]).await.code(), "file_missing");
    assert_eq!(env.post_form(&token, "/v1/faces", &[], &[Part::File("images", "a.png", &png), Part::File("images", "b.png", b"MZ\x90\0\x03\0\0\0")]).await.code(), "unsupported_media", "one of them is not a picture");
    assert_eq!(env.post_form(&token, "/v1/clip/image", &[], &[Part::File("images", "a.png", &png), Part::Text("include_perceptual_hash", "maybe")]).await.code(), "invalid_request");
    let long = "x".repeat(1001);
    for (body, code) in [
        (json!({}), "invalid_input"),
        (json!({"texts": []}), "invalid_input"),
        (json!({"texts": [1]}), "unsupported_input"),
        (json!({"texts": [" "]}), "invalid_input"),
        (json!({"texts": [long]}), "invalid_input"),
        (json!({"texts": vec!["a"; 257]}), "too_many_inputs"),
    ] {
        assert_eq!(env.post_json(&token, "/v1/clip/text", &[], body.clone()).await.code(), code, "{body}");
    }
    let faces_only = env.token("faces-only", r#"{"models": ["*"], "services": ["faces"]}"#);
    assert_eq!(env.post_form(&faces_only, "/v1/clip/image", &[], &[Part::File("images", "a.png", &png)]).await.code(), "service_not_allowed");
    assert_eq!(env.post_json(&faces_only, "/v1/clip/text", &[], json!({"texts": ["a"]})).await.code(), "service_not_allowed");
    assert_eq!(worker.count("faces") + worker.count("embed") + worker.count("encode"), 0, "nothing reached the worker");
    *worker.seen.refuse.lock() = Some(500);
    let failed = env.post_form(&token, "/v1/faces", &[], &[Part::File("images", "a.png", &png)]).await;
    assert_eq!((failed.status, failed.code().as_str()), (StatusCode::BAD_GATEWAY, "upstream_error"));
}

/// A row the admin turned off is not chosen: the call goes to another row of the
/// kind; one named by its id, and the kind with only rows that are off, are
/// `503 model_disabled` (disable-switches-2026-11-25.md).
#[tokio::test]
async fn a_row_turned_off_gives_its_calls_to_another_and_none_left_is_refused() {
    use crate::disabled::{set, Kind};
    let worker = Worker::start().await;
    let env = Env::new(json!([
        {"service": "yomitoku", "url": worker.url, "id": "ocr", "group": "g1"},
        {"service": "yomitoku", "url": format!("{}/", worker.url), "id": "ocr-2", "group": "g2"}
    ]));
    let token = env.token("mine", WIDE_FILES);
    let png = png_bytes(8, 8);
    let read = |model: Option<&'static str>| {
        let (env, png, token) = (&env, png.clone(), token.clone());
        async move {
            let mut parts = vec![Part::File("image", "page.png", &png)];
            if let Some(model) = model {
                parts.push(Part::Text("model", model));
            }
            env.post_form(&token, "/v1/ocr", &[], &parts).await
        }
    };
    set(&env.db, Kind::Row, "ocr", true).unwrap();
    let answer = read(None).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.header("x-ai-row").as_deref(), Some("ocr-2"), "the other row takes it");
    let named = read(Some("ocr")).await;
    assert_eq!((named.status, named.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_disabled"), "a row named by its id has no other");
    set(&env.db, Kind::Group, "g2", true).unwrap();
    let none = read(None).await;
    assert_eq!((none.status, none.code().as_str()), (StatusCode::SERVICE_UNAVAILABLE, "model_disabled"), "{}", none.text());
    assert!(none.header("retry-after").is_none());
    set(&env.db, Kind::Row, "ocr", false).unwrap();
    assert_eq!(read(None).await.header("x-ai-row").as_deref(), Some("ocr"));
}
