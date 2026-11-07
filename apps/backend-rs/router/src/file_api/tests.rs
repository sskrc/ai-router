//! The file store over HTTP: upload, read, list, delete, and what is refused.

use crate::testing::{Env, Part, WIDE_FILES};
use axum::http::StatusCode;
use ai_router_core::ai_service_client::mock::{png_bytes, wav_bytes};
use serde_json::{json, Value};

fn env() -> Env {
    Env::new(json!([]))
}

#[tokio::test]
async fn a_file_is_kept_listed_read_and_deleted() {
    let env = env();
    let token = env.token("app", WIDE_FILES);
    let sound = wav_bytes(2400);
    let answer = env.post_form(&token, "/v1/files", &[], &[Part::Text("purpose", "user_data"), Part::File("file", "talk.wav", &sound)]).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let file = answer.json();
    assert_eq!((file["object"].as_str(), file["filename"].as_str(), file["mime_type"].as_str(), file["kind"].as_str()), (Some("file"), Some("talk.wav"), Some("audio/wav"), Some("audio")));
    assert_eq!(file["bytes"], sound.len());
    assert!(file["expires_at"].as_i64().unwrap() - file["created_at"].as_i64().unwrap() == 3600);
    let id = file["id"].as_str().unwrap();

    assert_eq!(env.get(&token, &format!("/v1/files/{id}")).await.json(), file);
    let listed = env.get(&token, "/v1/files").await.json();
    assert_eq!((listed["object"].as_str(), listed["data"].as_array().map(Vec::len)), (Some("list"), Some(1)));

    let content = env.get(&token, &format!("/v1/files/{id}/content")).await;
    assert_eq!(content.body, sound);
    assert_eq!(content.header("content-type").as_deref(), Some("audio/wav"));
    assert_eq!(content.header("x-content-type-options").as_deref(), Some("nosniff"));
    assert_eq!(content.header("content-security-policy").as_deref(), Some("sandbox"), "a file opened as a page is a sandbox");
    assert_eq!(content.header("content-disposition").as_deref(), Some("attachment; filename=\"talk.wav\""));

    let deleted = env.delete(&token, &format!("/v1/files/{id}")).await;
    assert_eq!(deleted.json(), json!({"id": id, "object": "file", "deleted": true}));
    for path in [format!("/v1/files/{id}"), format!("/v1/files/{id}/content")] {
        let gone = env.get(&token, &path).await;
        assert_eq!((gone.status, gone.code().as_str()), (StatusCode::NOT_FOUND, "file_not_found"));
    }
    assert_eq!(env.delete(&token, &format!("/v1/files/{id}")).await.status, StatusCode::NOT_FOUND);
}

/// A file is the token's alone: another token is told it is not there, by
/// the same answer as for an id that never was.
#[tokio::test]
async fn another_token_cannot_read_list_or_delete_a_file() {
    let env = env();
    let mine = env.token("mine", WIDE_FILES);
    let theirs = env.token("theirs", WIDE_FILES);
    let id = env.upload(&mine, "a.png", &png_bytes(8, 8)).await;
    for answer in [env.get(&theirs, &format!("/v1/files/{id}")).await, env.get(&theirs, &format!("/v1/files/{id}/content")).await, env.delete(&theirs, &format!("/v1/files/{id}")).await, env.get(&theirs, "/v1/files/file_000000000000000000000000").await] {
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::NOT_FOUND, "file_not_found"));
    }
    assert_eq!(env.get(&theirs, "/v1/files").await.json()["data"], json!([]));
    assert_eq!(env.get(&mine, &format!("/v1/files/{id}")).await.status, StatusCode::OK, "still there");
}

#[tokio::test]
async fn what_is_not_media_a_second_file_and_no_file_are_refused() {
    let env = env();
    let token = env.token("app", WIDE_FILES);
    let script = env.post_form(&token, "/v1/files", &[], &[Part::File("file", "photo.png", b"#!/bin/sh\necho hi\n")]).await;
    assert_eq!((script.status, script.code().as_str()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media"), "what it is called does not count");
    let twice = env.post_form(&token, "/v1/files", &[], &[Part::File("file", "a.png", &png_bytes(8, 8)), Part::File("file", "b.png", &png_bytes(9, 9))]).await;
    assert_eq!((twice.status, twice.code().as_str()), (StatusCode::BAD_REQUEST, "file_twice"));
    let none = env.post_form(&token, "/v1/files", &[], &[Part::Text("purpose", "x")]).await;
    assert_eq!((none.status, none.code().as_str()), (StatusCode::BAD_REQUEST, "file_missing"));
    let plain = env.send(&token, "POST", "/v1/files", &[], Some("application/json"), b"{}".to_vec()).await;
    assert_eq!((plain.status, plain.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_multipart"));
    assert_eq!(env.get(&token, "/v1/files").await.json()["data"], json!([]), "nothing of the refused was kept");
}

/// A token without room for files, and one without room left, are refused
/// before the file is taken whole; and a file larger than a file may be.
#[tokio::test]
async fn the_room_and_the_size_of_a_file_are_kept() {
    let env = env();
    let none = env.token("none", r#"{"models": ["*"], "services": ["llm"]}"#);
    let refused = env.post_form(&none, "/v1/files", &[], &[Part::File("file", "a.png", &png_bytes(8, 8))]).await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "files_not_allowed"));

    let png = png_bytes(16, 16);
    let small = env.token("small", &format!(r#"{{"models": ["*"], "files_bytes": {}, "files_ttl_seconds": 60}}"#, png.len() + 10));
    env.upload(&small, "a.png", &png).await;
    let full = env.post_form(&small, "/v1/files", &[], &[Part::File("file", "b.png", &png_bytes(17, 17))]).await;
    assert_eq!((full.status, full.code().as_str()), (StatusCode::INSUFFICIENT_STORAGE, "files_full"));
    assert_eq!(env.get(&small, "/v1/files").await.json()["data"].as_array().unwrap().len(), 1);
    let again = env.post_form(&small, "/v1/files", &[], &[Part::File("file", "c.png", &png)]).await;
    assert_eq!(again.status, StatusCode::OK, "the same content is the same file and takes no more room");
}

#[tokio::test]
async fn the_files_need_a_token() {
    let env = env();
    let answer = env.send("air_wrong", "POST", "/v1/files", &[], Some("multipart/form-data; boundary=x"), b"--x--".to_vec()).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::UNAUTHORIZED, "invalid_token"));
    let list: Value = env.send("air_wrong", "GET", "/v1/files", &[], None, Vec::new()).await.json();
    assert_eq!(list["error"]["code"], "invalid_token");
}
