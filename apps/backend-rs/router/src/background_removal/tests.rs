//! `POST /v1/images/background-removal` over HTTP, against a worker made in the tests.

use crate::testing::{Env, Part, Worker, WIDE_FILES};
use ai_router_core::ai_service_client::mock::png_bytes;
use axum::http::StatusCode;
use serde_json::json;

async fn rig() -> (Env, Worker, String) {
    let worker = Worker::start().await;
    let env = Env::new(json!([{"service": "birefnet", "url": worker.url, "id": "cutter", "group": "g1"}]));
    let token = env.token("app", WIDE_FILES);
    (env, worker, token)
}

const PATH: &str = "/v1/images/background-removal";

#[tokio::test]
async fn a_picture_comes_back_as_the_engines_png() {
    let (env, worker, token) = rig().await;
    let picture = png_bytes(8, 8);
    let answer = env.post_form(&token, PATH, &[], &[Part::File("image", "cat photo.png", &picture)]).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.header("content-type").as_deref(), Some("image/png"));
    assert_eq!(answer.header("content-disposition").as_deref(), Some("inline; filename=\"catphoto-cutout.png\""));
    assert_eq!(answer.header("x-ai-row").as_deref(), Some("cutter"));
    assert_eq!(answer.body, png_bytes(2, 2));
    assert_eq!(worker.seen.batches.lock().clone(), [vec![picture.len()]], "the picture goes as it is");
    assert_eq!(worker.seen.options.lock().clone(), [json!({"output": "rgba"})], "the engine's first model, the cut-out");

    let answer = env
        .post_form(&token, PATH, &[], &[Part::Text("output", "mask"), Part::Text("background_removal_model", "matting"), Part::File("image", "a.png", &picture)])
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    assert_eq!(answer.header("content-disposition").as_deref(), Some("inline; filename=\"a-mask.png\""));
    assert_eq!(worker.seen.options.lock().last().cloned(), Some(json!({"output": "mask", "model": "matting"})));
}

#[tokio::test]
async fn what_is_not_the_apis_is_refused_before_the_engine() {
    let (env, worker, token) = rig().await;
    let picture = png_bytes(8, 8);
    for (fields, code) in [
        (vec![Part::Text("output", "jpeg")], "invalid_output"),
        (vec![Part::Text("background_removal_model", "../general")], "invalid_background_removal_model"),
        (vec![], "file_missing"),
    ] {
        let mut parts = fields;
        if code != "file_missing" {
            parts.push(Part::File("image", "a.png", &picture));
        }
        assert_eq!(env.post_form(&token, PATH, &[], &parts).await.code(), code);
    }
    let answer = env.post_form(&token, PATH, &[], &[Part::File("image", "notes.txt", b"just some words, not a picture")]).await;
    assert_eq!((answer.status, answer.code()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media".to_string()));
    let narrow = env.token("narrow", r#"{"models": ["*"], "services": ["ocr"], "rate_per_minute": 1000}"#);
    let answer = env.post_form(&narrow, PATH, &[], &[Part::File("image", "a.png", &picture)]).await;
    assert_eq!((answer.status, answer.code()), (StatusCode::FORBIDDEN, "service_not_allowed".to_string()));
    assert_eq!(worker.count("remove-background"), 0);
}

#[tokio::test]
async fn the_engines_refusal_of_the_picture_is_told_by_its_status() {
    let (env, worker, token) = rig().await;
    let picture = png_bytes(8, 8);
    for (status, expected, code) in [
        (413, StatusCode::PAYLOAD_TOO_LARGE, "image_too_large"),
        (415, StatusCode::UNSUPPORTED_MEDIA_TYPE, "unreadable_image"),
        (500, StatusCode::BAD_GATEWAY, "upstream_error"),
    ] {
        *worker.seen.refuse.lock() = Some(status);
        let answer = env.post_form(&token, PATH, &[], &[Part::File("image", "a.png", &picture)]).await;
        assert_eq!((answer.status, answer.code()), (expected, code.to_string()), "engine {status}");
    }
}

#[tokio::test]
async fn the_engines_say_their_models_and_the_most_pixels() {
    let (env, _worker, token) = rig().await;
    assert_eq!(env.get(&token, "/v1/engines").await.json()["background-removal"], json!({"models": [], "outputs": ["rgba", "mask"]}), "nothing asked yet");
    env.learn().await;
    assert_eq!(
        env.get(&token, "/v1/engines").await.json()["background-removal"],
        json!({
            "models": [{"id": "general", "label": "BiRefNet general", "description": "objects"}, {"id": "matting", "label": "BiRefNet matting", "description": null}],
            "outputs": ["rgba", "mask"],
            "max_pixels": 36_000_000
        }),
        "an id outside the protocol is left out"
    );
    let narrow = env.token("narrow", r#"{"models": ["*"], "services": ["ocr"]}"#);
    assert!(env.get(&narrow, "/v1/engines").await.json().get("background-removal").is_none());
}
