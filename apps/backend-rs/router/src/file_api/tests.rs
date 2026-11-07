//! The file store over HTTP: upload, read, list, delete, and what is refused.

use crate::testing::{Answer, Env, Part, WIDE_FILES};
use ai_router_core::ai_service_client::mock::{png_bytes, wav_bytes};
use axum::http::StatusCode;
use serde_json::{json, Value};
use sha2::Digest;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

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

/// A router whose file store is held to `files` (the operator's `[files]`).
fn env_with(files: crate::config::FilesConfig) -> Env {
    let mut env = env();
    let root = std::env::temp_dir().join(format!("ai-router-files-{}", uuid::Uuid::new_v4()));
    env.state.files = crate::files::FileStore::new(env.db.clone(), root, files);
    env.app = crate::api::router(env.state.clone());
    env
}

/// A body handed to the server as it comes: `pieces` of it, then nothing more
/// (`hang`: the request stays open), counting what the server has taken.
fn trickle(pieces: Vec<Vec<u8>>, taken: Arc<AtomicUsize>, hang: bool) -> axum::body::Body {
    let stream = futures::stream::iter(pieces.into_iter().map(move |piece| {
        taken.fetch_add(piece.len(), Ordering::SeqCst);
        Ok::<_, std::io::Error>(axum::body::Bytes::from(piece))
    }));
    if hang {
        axum::body::Body::from_stream(futures::StreamExt::chain(stream, futures::stream::pending()))
    } else {
        axum::body::Body::from_stream(stream)
    }
}

/// `POST /v1/files` of `body` (a multipart body with the boundary `b`).
async fn send_body(app: axum::Router, token: &str, body: axum::body::Body) -> Answer {
    use tower::ServiceExt;
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/v1/files")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "multipart/form-data; boundary=b")
        .body(body)
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    Answer { status: parts.status, headers: parts.headers, body: axum::body::to_bytes(body, 1 << 20).await.unwrap().to_vec() }
}

/// The parts of a multipart body with the boundary `b`: a file part `file` of
/// `bytes`, after the text parts `texts`.
fn form(texts: &[(&str, &[u8])], name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    for (field, value) in texts {
        body.extend_from_slice(format!("--b\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n").as_bytes());
        body.extend_from_slice(value);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--b--\r\n");
    body
}

/// A part's head that never ends is not held up to the route's limit: the
/// upload is ended once what the multipart reader holds runs past a little, and
/// the rest of the body is never taken. A large part that is not the file is
/// read through and dropped, and does not end the upload.
#[tokio::test]
async fn a_head_that_never_ends_is_not_held() {
    let env = env_with(crate::config::FilesConfig { max_file_mb: 64, ..Default::default() });
    let token = env.token("app", WIDE_FILES);
    let taken = Arc::new(AtomicUsize::new(0));
    let mut pieces = vec![b"--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a\"\r\nX-Long: ".to_vec()];
    pieces.extend((0..512).map(|_| vec![b'a'; 64 << 10]));
    let answer = send_body(env.app.clone(), &token, trickle(pieces, taken.clone(), false)).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_multipart"));
    let taken = taken.load(Ordering::SeqCst);
    assert!(taken < 3 << 20, "the server took {taken} bytes of a 32 MiB head");

    let png = png_bytes(8, 8);
    let body = form(&[("purpose", &vec![b'p'; 3 << 20][..])], "a.png", &png);
    let answer = send_body(env.app.clone(), &token, body.into()).await;
    assert_eq!((answer.status, answer.json()["bytes"].as_u64()), (StatusCode::OK, Some(png.len() as u64)), "{}", answer.text());
}

/// A large upload that is read as it comes is not cut short by the bound on
/// what the reader holds: whole, in one frame or in frames larger than the
/// pieces the reader is handed.
#[tokio::test]
async fn a_large_upload_is_kept_whole() {
    let env = env_with(crate::config::FilesConfig { max_file_mb: 64, ..Default::default() });
    let token = env.token("app", WIDE_FILES);
    for (samples, frame) in [(12_000_000u32, None), (12_000_001, Some(3 << 20))] {
        let sound = wav_bytes(samples);
        let body = form(&[], "long.wav", &sound);
        let body = match frame {
            None => axum::body::Body::from(body),
            Some(frame) => trickle(body.chunks(frame).map(<[u8]>::to_vec).collect(), Arc::default(), false),
        };
        let answer = send_body(env.app.clone(), &token, body).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        let file = answer.json();
        assert_eq!((file["bytes"].as_u64(), file["sha256"].as_str()), (Some(sound.len() as u64), Some(hex::encode(sha2::Sha256::digest(&sound)).as_str())));
    }
}

/// An upload takes its place among the token's before anything of it is read:
/// one that has sent nothing yet holds it. One that sends nothing for
/// `upload_idle_seconds` is ended (`408 upload_idle`) and gives it back.
#[tokio::test]
async fn an_upload_holds_its_place_from_the_start_and_not_for_ever() {
    let env = env_with(crate::config::FilesConfig { uploads_per_token: 1, upload_idle_seconds: 1, ..Default::default() });
    let token = env.token("app", WIDE_FILES);
    let first = {
        let (app, token) = (env.app.clone(), token.clone());
        tokio::spawn(async move { send_body(app, &token, trickle(vec![b"--b\r\n".to_vec()], Arc::default(), true)).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let busy = env.post_form(&token, "/v1/files", &[], &[Part::File("file", "b.png", &png_bytes(8, 8))]).await;
    assert_eq!((busy.status, busy.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "uploads_busy"), "the first holds the place though it sent no file yet");
    let first = first.await.unwrap();
    assert_eq!((first.status, first.code().as_str()), (StatusCode::REQUEST_TIMEOUT, "upload_idle"));
    // One that stops in the middle of its file is ended too, and leaves nothing behind.
    let mut started = form(&[], "c.png", &png_bytes(9, 9));
    started.truncate(started.len() / 2);
    let stopped = send_body(env.app.clone(), &token, trickle(vec![started], Arc::default(), true)).await;
    assert_eq!((stopped.status, stopped.code().as_str()), (StatusCode::REQUEST_TIMEOUT, "upload_idle"));
    assert_eq!(std::fs::read_dir(env.state.files.root().join("tmp")).map(|dir| dir.count()).unwrap_or(0), 0, "nothing of it is left");
    assert_eq!(env.post_form(&token, "/v1/files", &[], &[Part::File("file", "d.png", &png_bytes(8, 8))]).await.status, StatusCode::OK, "it gave its place back");
}
