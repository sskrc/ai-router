//! Image generation over HTTP, against an engine made in the tests.

use crate::testing::{Env, WIDE_FILES};
use axum::http::StatusCode;
use base64::Engine as _;
use ai_router_core::ai_service_client::mock::{png_bytes, Behavior, MockEngine};
use serde_json::{json, Value};

struct Rig {
    env: Env,
    engine: MockEngine,
}

async fn rig(extra: Value) -> Rig {
    let engine = MockEngine::start().await;
    let mut row = json!({"service": "image-gen", "url": engine.url, "id": "pictures", "group": "g1"});
    row.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
    let env = Env::new(json!([row]));
    engine.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
    Rig { env, engine }
}

fn decoded(entry: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(entry["b64_json"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn pictures_are_made_and_answered_as_base64() {
    let r = rig(json!({})).await;
    let token = r.env.token("app", WIDE_FILES);
    let answer = r.env.post_json(&token, "/v1/images/generations", &[], json!({"model": "pictures", "prompt": "a lighthouse", "n": 2, "size": "256x128", "seed": 7, "steps": 20, "negative_prompt": "blur", "quality": "hd", "style": "vivid"})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let body = answer.json();
    assert!(body["created"].as_i64().unwrap() > 1_700_000_000);
    let data = body["data"].as_array().unwrap();
    assert_eq!(data.len(), 2);
    assert_eq!(decoded(&data[0]), png_bytes(256, 128), "the engine's own picture, whole");
    let sent = r.engine.last_body("generate").unwrap();
    assert_eq!((sent["prompt"].as_str(), sent["width"].as_u64(), sent["height"].as_u64(), sent["count"].as_u64()), (Some("a lighthouse"), Some(256), Some(128), Some(2)));
    assert_eq!((sent["seed"].as_u64(), sent["steps"].as_u64(), sent["negative"].as_str()), (Some(7), Some(20), Some("blur")));
    assert_eq!(answer.header("x-ai-ignored").as_deref(), Some("quality,style"), "what OpenAI's models take and this engine does not");
    assert_eq!(answer.header("x-ai-row").as_deref(), Some("pictures"));
    assert_eq!(r.engine.jobs(), 0, "the engine was told to let the job go");
    assert_eq!(std::fs::read_dir(r.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0), 0, "nothing of the pictures stays on the disk");
}

/// A picture asked as a `url` is kept for the token as an output, and read
/// back by it alone.
#[tokio::test]
async fn a_picture_as_a_url_is_kept_for_the_token_alone() {
    let r = rig(json!({})).await;
    let (mine, theirs) = (r.env.token("mine", WIDE_FILES), r.env.token("theirs", WIDE_FILES));
    let answer = r.env.post_json(&mine, "/v1/images/generations", &[], json!({"model": "pictures", "prompt": "a lighthouse", "response_format": "url"})).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let entry = &answer.json()["data"][0];
    let path = entry["url"].as_str().unwrap().to_string();
    assert!(path.starts_with("/v1/files/file_") && path.ends_with("/content"), "{path}");
    assert_eq!(r.env.get(&mine, &path).await.body, png_bytes(1024, 1024));
    assert_eq!(r.env.get(&theirs, &path).await.status, StatusCode::NOT_FOUND);
    let listed = r.env.get(&mine, "/v1/files").await.json();
    assert_eq!((listed["data"][0]["purpose"].as_str(), listed["data"][0]["filename"].as_str()), (Some("output"), Some("image-1.png")));
    // A token that keeps no files is not given one.
    let bare = r.env.token("bare", r#"{"models": ["*"], "services": ["image-gen"]}"#);
    let refused = r.env.post_json(&bare, "/v1/images/generations", &[], json!({"model": "pictures", "prompt": "x", "response_format": "url"})).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "files_not_allowed"));
    assert_eq!(r.env.post_json(&bare, "/v1/images/generations", &[], json!({"model": "pictures", "prompt": "x"})).await.status, StatusCode::OK, "base64 needs no room");
}

#[tokio::test]
async fn a_request_the_row_cannot_take_is_refused_with_a_code() {
    let r = rig(json!({"max_images": 2, "max_image_side": 512})).await;
    let token = r.env.token("app", WIDE_FILES);
    let ask = |body: Value| {
        let (env, token) = (&r.env, token.clone());
        async move { env.post_json(&token, "/v1/images/generations", &[], body).await }
    };
    for (body, code) in [
        (json!({"model": "pictures"}), "invalid_prompt"),
        (json!({"model": "pictures", "prompt": "  "}), "invalid_prompt"),
        (json!({"model": "pictures", "prompt": "x", "n": 0}), "invalid_n"),
        (json!({"model": "pictures", "prompt": "x", "n": 9}), "invalid_n"),
        (json!({"model": "pictures", "prompt": "x", "n": 3}), "n_over_limit"),
        (json!({"model": "pictures", "prompt": "x", "size": "513x512"}), "invalid_size"),
        (json!({"model": "pictures", "prompt": "x", "size": "big"}), "invalid_size"),
        (json!({"model": "pictures", "prompt": "x", "size": "1024x512"}), "size_over_limit"),
        (json!({"model": "pictures", "prompt": "x", "response_format": "png"}), "unsupported_response_format"),
        (json!({"model": "pictures", "prompt": "x", "steps": 0}), "invalid_steps"),
        (json!({"model": "other", "prompt": "x"}), "model_not_found"),
    ] {
        assert_eq!(ask(body.clone()).await.code(), code, "{body}");
    }
    assert_eq!(r.engine.requests("generate"), 0, "nothing reached the engine");
    // The row's own sizes are the default, and the engine is held to what it was told.
    let ok = ask(json!({"model": "pictures", "prompt": "x"})).await;
    assert_eq!(ok.status, StatusCode::OK);
    let sent = r.engine.last_body("generate").unwrap();
    assert_eq!((sent["width"].as_u64(), sent["height"].as_u64(), sent["count"].as_u64()), (Some(512), Some(512), Some(1)));
}

#[tokio::test]
async fn an_engine_that_fails_or_lies_is_a_502_with_nothing_kept() {
    let r = rig(json!({})).await;
    let token = r.env.token("app", WIDE_FILES);
    for behavior in [Behavior { fail_jobs: true, polls_to_finish: 1, ..Behavior::default() }, Behavior { wrong_magic: true, polls_to_finish: 1, ..Behavior::default() }, Behavior { longer_than_said: true, polls_to_finish: 1, ..Behavior::default() }] {
        r.engine.set(behavior);
        let answer = r.env.post_json(&token, "/v1/images/generations", &[], json!({"model": "pictures", "prompt": "x", "response_format": "url"})).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_GATEWAY, "upstream_error"));
        assert!(!answer.text().contains("out of memory"), "the engine's words stay in the log");
    }
    assert_eq!(r.env.get(&token, "/v1/files").await.json()["data"], json!([]));
    assert_eq!(std::fs::read_dir(r.env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0), 0);
    let without = r.env.token("without", r#"{"models": ["*"], "services": ["llm"]}"#);
    assert_eq!(r.env.post_json(&without, "/v1/images/generations", &[], json!({"model": "pictures", "prompt": "x"})).await.code(), "service_not_allowed");
}

/// What the engine refuses with a `400` that says its code (a `steps` it does not take, a negative prompt that has no effect) is the
/// caller's to read: `422 engine_rejected` with the engine's words in `error.detail`, not a `502` that says nothing. A request
/// the engine takes is made as before; the engine's addresses and paths are not repeated; and an engine's failure (`401`, `500`)
/// is still a `502` with none of its words.
#[tokio::test]
async fn an_engines_refusal_of_a_value_is_told_to_the_caller() {
    let r = rig(json!({})).await;
    r.engine.set(Behavior { polls_to_finish: 1, image: Some(json!({"steps": [2, 3, 4], "negative": false, "min_side": 128})), ..Behavior::default() });
    let token = r.env.token("app", WIDE_FILES);
    let ask = |extra: Value| {
        let (env, token) = (&r.env, token.clone());
        async move {
            let mut body = json!({"model": "pictures", "prompt": "a lighthouse", "size": "256x256"});
            body.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap());
            env.post_json(&token, "/v1/images/generations", &[], body).await
        }
    };
    let steps = ask(json!({"steps": 25})).await;
    assert_eq!((steps.status, steps.code().as_str()), (StatusCode::UNPROCESSABLE_ENTITY, "engine_rejected"), "{}", steps.text());
    let detail = steps.json()["error"]["detail"].as_str().unwrap().to_string();
    assert!(detail.starts_with("invalid_request: ") && detail.contains("steps 25"), "{detail}");
    let negative = ask(json!({"negative_prompt": "blur"})).await;
    assert_eq!((negative.status, negative.code().as_str()), (StatusCode::UNPROCESSABLE_ENTITY, "engine_rejected"));
    assert!(negative.json()["error"]["detail"].as_str().unwrap().contains("negative prompt"));
    let small = ask(json!({"size": "64x64"})).await;
    assert_eq!(small.code(), "engine_rejected");
    assert_eq!(ask(json!({"steps": 4})).await.status, StatusCode::OK, "what the engine takes is made");
    assert_eq!(r.engine.jobs(), 0, "a refused start made no job");
}
