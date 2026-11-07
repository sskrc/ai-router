//! `/v1/files` over HTTP: upload, read, list, delete, the holder a request names,
//! the ranges, how the bytes are given back, and what is refused.

use crate::testing::{Answer, Env};
use axum::http::StatusCode;
use serde_json::{json, Value};

const WIDE: &str = r#"{"files_bytes": 1048576, "files_ttl_seconds": 3600}"#;

/// A multipart body of `parts` (`(name, filename, bytes)`; no filename: a text field).
fn form(parts: &[(&str, Option<&str>, &[u8])]) -> (String, Vec<u8>) {
    let boundary = "chat-test-boundary";
    let mut body = Vec::new();
    for (name, filename, bytes) in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match filename {
            Some(filename) => body.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n").as_bytes()),
            None => body.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes()),
        }
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

async fn upload(env: &Env, token: &str, headers: &[(&str, &str)], name: &str, bytes: &[u8]) -> Answer {
    let (kind, body) = form(&[("purpose", None, b"user_data"), ("file", Some(name), bytes)]);
    env.send(token, "POST", "/v1/files", headers, Some(&kind), body).await
}

async fn get(env: &Env, token: &str, path: &str, headers: &[(&str, &str)]) -> Answer {
    env.send(token, "GET", path, headers, None, Vec::new()).await
}

/// A file is kept, said, listed, read and removed; what it is was found in its
/// bytes (the type the request said is not read), and it is given back as a
/// download that runs nothing.
#[tokio::test]
async fn a_file_is_kept_listed_read_and_deleted() {
    let env = Env::alone();
    let token = env.token("app", WIDE);
    let answer = upload(&env, &token, &[], "表.csv", b"a,b\n1,2\n").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
    let file = answer.json();
    assert_eq!((file["object"].as_str(), file["filename"].as_str(), file["mime_type"].as_str(), file["kind"].as_str(), file["purpose"].as_str()), (Some("file"), Some("表.csv"), Some("text/csv"), Some("text"), Some("input")));
    assert_eq!((file["bytes"].as_u64(), file["expires_at"].as_i64().unwrap() - file["created_at"].as_i64().unwrap()), (Some(8), 3600));
    let id = file["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("file_") && id.len() == 37, "{id}");

    assert_eq!(get(&env, &token, &format!("/v1/files/{id}"), &[]).await.json(), file);
    let listed = get(&env, &token, "/v1/files", &[]).await.json();
    assert_eq!((listed["object"].as_str(), listed["data"].as_array().map(Vec::len)), (Some("list"), Some(1)));

    let content = get(&env, &token, &format!("/v1/files/{id}/content"), &[]).await;
    assert_eq!((content.status, content.body.as_slice()), (StatusCode::OK, &b"a,b\n1,2\n"[..]));
    assert_eq!(content.header("content-type").as_deref(), Some("text/csv"));
    assert_eq!(content.header("content-length").as_deref(), Some("8"));
    assert_eq!(content.header("x-content-type-options").as_deref(), Some("nosniff"));
    assert_eq!(content.header("content-security-policy").as_deref(), Some("sandbox"), "a file opened as a page is a sandbox");
    assert_eq!(content.header("content-disposition").as_deref(), Some("attachment; filename=\"_.csv\"; filename*=UTF-8''%E8%A1%A8.csv"));
    assert_eq!(content.header("cache-control").as_deref(), Some("no-store"));

    let deleted = env.send(&token, "DELETE", &format!("/v1/files/{id}"), &[], None, Vec::new()).await;
    assert_eq!(deleted.json(), json!({"id": id, "object": "file", "deleted": true}));
    for path in [format!("/v1/files/{id}"), format!("/v1/files/{id}/content")] {
        let gone = get(&env, &token, &path, &[]).await;
        assert_eq!((gone.status, gone.code().as_str()), (StatusCode::NOT_FOUND, "file_not_found"));
    }
    assert_eq!(env.send(&token, "DELETE", &format!("/v1/files/{id}"), &[], None, Vec::new()).await.status, StatusCode::NOT_FOUND);
}

/// A page or a picture's name does not make a script a page or a picture: it is
/// what its bytes are, and goes back as a download.
#[tokio::test]
async fn a_page_is_kept_as_text_and_given_back_as_a_download() {
    let env = Env::alone();
    let token = env.token("app", WIDE);
    let page = upload(&env, &token, &[], "photo.png", b"<html><script>alert(document.cookie)</script>").await.json();
    assert_eq!((page["mime_type"].as_str(), page["kind"].as_str()), (Some("text/plain"), Some("text")));
    let png = upload(&env, &token, &[], "notes.txt", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").await.json();
    assert_eq!((png["mime_type"].as_str(), png["kind"].as_str()), (Some("image/png"), Some("image")));
    let content = get(&env, &token, &format!("/v1/files/{}/content", page["id"].as_str().unwrap()), &[]).await;
    assert_eq!(content.header("content-type").as_deref(), Some("text/plain"));
    assert!(content.header("content-disposition").unwrap().starts_with("attachment;"));
}

/// The end user a request names is the holder: an app keeps a user's files under
/// the user. Another end user, the app's own and another token are told a file
/// is not there by the same answer as for an id that never was.
#[tokio::test]
async fn a_file_is_its_holders_alone() {
    let env = Env::alone();
    let token = env.token("app", WIDE);
    let theirs = env.token("other", WIDE);
    let sakura = [("x-ai-end-user", "%E3%81%95%E3%81%8F%E3%82%89")];
    let id = upload(&env, &token, &sakura, "a.txt", b"hers").await.json()["id"].as_str().unwrap().to_string();
    assert_eq!(get(&env, &token, &format!("/v1/files/{id}/content"), &sakura).await.body, b"hers");
    let decoded = [("x-ai-end-user", "  %E3%81%95%E3%81%8F%E3%82%89 ")];
    assert_eq!(get(&env, &token, &format!("/v1/files/{id}"), &decoded).await.status, StatusCode::OK, "the name in its one form");
    let never = "file_00000000000000000000000000000000";
    for (who, headers) in [(&token, &[("x-ai-end-user", "bob")][..]), (&token, &[][..]), (&theirs, &sakura[..]), (&token, &[("x-ai-end-user", "%E3%81%95")][..])] {
        for answer in [
            get(&env, who, &format!("/v1/files/{id}"), headers).await,
            get(&env, who, &format!("/v1/files/{id}/content"), headers).await,
            env.send(who, "DELETE", &format!("/v1/files/{id}"), headers, None, Vec::new()).await,
            get(&env, who, &format!("/v1/files/{never}"), headers).await,
        ] {
            assert_eq!((answer.status, answer.code().as_str()), (StatusCode::NOT_FOUND, "file_not_found"), "{headers:?}");
            assert_eq!(answer.body, get(&env, who, &format!("/v1/files/{never}"), headers).await.body, "the same answer");
        }
        assert_eq!(get(&env, who, "/v1/files", headers).await.json()["data"], json!([]));
    }
    assert_eq!(get(&env, &token, &format!("/v1/files/{id}"), &sakura).await.status, StatusCode::OK, "still there");
    for bad in ["%E3%81", "%zz", "%", "a%2", "%0A", "   "] {
        let answer = get(&env, &token, "/v1/files", &[("x-ai-end-user", bad)]).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_end_user"), "{bad:?}");
    }
}

/// One range of the bytes is given when asked (`206` with where it is), one past
/// the end is refused with the length, and what is not one range is the whole.
#[tokio::test]
async fn a_range_of_the_bytes_is_given() {
    let env = Env::alone();
    let token = env.token("app", WIDE);
    let id = upload(&env, &token, &[], "digits.txt", b"0123456789").await.json()["id"].as_str().unwrap().to_string();
    let path = format!("/v1/files/{id}/content");
    for (range, body, content_range) in [("bytes=2-4", &b"234"[..], "bytes 2-4/10"), ("bytes=7-", b"789", "bytes 7-9/10"), ("bytes=-3", b"789", "bytes 7-9/10"), ("bytes=8-100", b"89", "bytes 8-9/10")] {
        let part = get(&env, &token, &path, &[("range", range)]).await;
        assert_eq!((part.status, part.body.as_slice()), (StatusCode::PARTIAL_CONTENT, body), "{range}");
        assert_eq!((part.header("content-range").as_deref(), part.header("content-length")), (Some(content_range), Some(body.len().to_string())), "{range}");
        assert_eq!(part.header("content-security-policy").as_deref(), Some("sandbox"));
    }
    for past in ["bytes=10-", "bytes=-0", "bytes=12-15"] {
        let refused = get(&env, &token, &path, &[("range", past)]).await;
        assert_eq!((refused.status, refused.header("content-range").as_deref()), (StatusCode::RANGE_NOT_SATISFIABLE, Some("bytes */10")), "{past}");
    }
    for whole in ["bytes=0-1,4-5", "lines=1-2", "bytes=5-2", "bytes=x-"] {
        let answer = get(&env, &token, &path, &[("range", whole)]).await;
        assert_eq!((answer.status, answer.body.as_slice()), (StatusCode::OK, &b"0123456789"[..]), "{whole}");
    }
    assert_eq!(get(&env, &token, &path, &[]).await.header("accept-ranges").as_deref(), Some("bytes"));
}

/// A second file, none, and a body that is not multipart are refused, and so is
/// a token with no room; past the room or one file's limit an upload is refused
/// and nothing of it is kept.
#[tokio::test]
async fn what_is_not_one_file_within_the_room_is_refused() {
    let env = Env::configured("[files]\nmax_file_mb = 1\n");
    let token = env.token("app", r#"{"files_bytes": 16, "files_ttl_seconds": 60}"#);
    let (kind, twice) = form(&[("file", Some("a"), b"1"), ("file", Some("b"), b"2")]);
    let answer = env.send(&token, "POST", "/v1/files", &[], Some(&kind), twice).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "file_twice"));
    let (kind, none) = form(&[("purpose", None, b"x")]);
    assert_eq!(env.send(&token, "POST", "/v1/files", &[], Some(&kind), none).await.code(), "file_missing");
    assert_eq!(env.send(&token, "POST", "/v1/files", &[], Some("application/json"), b"{}".to_vec()).await.code(), "invalid_multipart");
    let full = upload(&env, &token, &[], "big.bin", &[7u8; 17]).await;
    assert_eq!((full.status, full.code().as_str()), (StatusCode::INSUFFICIENT_STORAGE, "files_full"));
    let wide = env.token("wide", WIDE);
    let large = upload(&env, &wide, &[], "large.bin", &vec![7u8; (1 << 20) + 1]).await;
    assert_eq!((large.status, large.code().as_str()), (StatusCode::PAYLOAD_TOO_LARGE, "file_too_large"));
    let none = env.token("none", "{}");
    let refused = upload(&env, &none, &[], "a.txt", b"x").await;
    assert_eq!((refused.status, refused.code().as_str()), (StatusCode::FORBIDDEN, "files_not_allowed"));
    for token in [&token, &wide, &none] {
        assert_eq!(get(&env, token, "/v1/files", &[]).await.json()["data"], json!([]), "nothing of the refused was kept");
    }
    assert_eq!(std::fs::read_dir(env.state.files.config().place().join("tmp")).unwrap().count(), 0, "nor left in the temporary directory");
}

/// The files want a chat token.
#[tokio::test]
async fn the_files_need_a_token() {
    let env = Env::alone();
    for (method, path) in [("POST", "/v1/files"), ("GET", "/v1/files"), ("GET", "/v1/files/file_x"), ("DELETE", "/v1/files/file_x"), ("GET", "/v1/files/file_x/content")] {
        let answer = env.send_raw(method, path, &[]).await;
        assert_eq!((answer.status, answer.code().as_str()), (StatusCode::UNAUTHORIZED, "invalid_token"), "{method} {path}");
    }
    let wrong: Value = env.send("aic_wrong", "GET", "/v1/files", &[], None, Vec::new()).await.json();
    assert_eq!(wrong["error"]["code"], "invalid_token");
}

/// A body handed to the server as it comes: `pieces` of it, then nothing more
/// (`hang`: the request stays open), counting what the server has taken.
fn trickle(pieces: Vec<Vec<u8>>, taken: std::sync::Arc<std::sync::atomic::AtomicUsize>, hang: bool) -> axum::body::Body {
    let stream = futures::stream::iter(pieces.into_iter().map(move |piece| {
        taken.fetch_add(piece.len(), std::sync::atomic::Ordering::SeqCst);
        Ok::<_, std::io::Error>(axum::body::Bytes::from(piece))
    }));
    let rest = futures::stream::iter(std::iter::empty::<Result<axum::body::Bytes, std::io::Error>>());
    if hang {
        axum::body::Body::from_stream(futures::StreamExt::chain(stream, futures::stream::pending()))
    } else {
        axum::body::Body::from_stream(futures::StreamExt::chain(stream, rest))
    }
}

async fn send_body(env: &Env, token: &str, body: axum::body::Body) -> Answer {
    use tower::ServiceExt;
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/v1/files")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "multipart/form-data; boundary=b")
        .body(body)
        .unwrap();
    let response = env.app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    Answer { status: parts.status, headers: parts.headers, body: axum::body::to_bytes(body, 1 << 20).await.unwrap().to_vec() }
}

/// A part's head that never ends is not held up to the body's limit: the upload
/// is ended once what the reader holds runs past a little, and the rest of the
/// body is never taken. A part that is not the file is read, not kept.
#[tokio::test]
async fn a_head_that_never_ends_is_not_held() {
    let env = Env::configured("[files]\nmax_file_mb = 64\n");
    let token = env.token("app", r#"{"files_bytes": 67108864, "files_ttl_seconds": 60}"#);
    let taken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut pieces = vec![b"--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a\"\r\nX-Long: ".to_vec()];
    pieces.extend((0..512).map(|_| vec![b'a'; 64 << 10]));
    let answer = send_body(&env, &token, trickle(pieces, taken.clone(), false)).await;
    assert_eq!((answer.status, answer.code().as_str()), (StatusCode::BAD_REQUEST, "invalid_multipart"));
    let taken = taken.load(std::sync::atomic::Ordering::SeqCst);
    assert!(taken < 3 << 20, "the server took {taken} bytes of a 32 MiB head");

    // A large part that is not the file is read through and dropped, and does not end the upload.
    let mut body = b"--b\r\nContent-Disposition: form-data; name=\"purpose\"\r\n\r\n".to_vec();
    body.extend(vec![b'p'; 3 << 20]);
    body.extend_from_slice(b"\r\n--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\r\nhello\r\n--b--\r\n");
    let answer = env.send(&token, "POST", "/v1/files", &[], Some("multipart/form-data; boundary=b"), body).await;
    assert_eq!((answer.status, answer.json()["bytes"].as_u64()), (StatusCode::OK, Some(5)), "{}", answer.text());
}

/// An upload takes its place among the token's before anything of it is read:
/// one that has sent nothing yet holds it. One that sends nothing for
/// `upload_idle_seconds` is ended and gives it back.
#[tokio::test]
async fn an_upload_holds_its_place_from_the_start_and_not_for_ever() {
    let env = Env::configured("[files]\nuploads_per_token = 1\nupload_idle_seconds = 1\n");
    let token = env.token("app", WIDE);
    let taken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let first = {
        let (env_app, token) = (env.app.clone(), token.clone());
        let body = trickle(vec![b"--b\r\n".to_vec()], taken.clone(), true);
        tokio::spawn(async move {
            use tower::ServiceExt;
            let request = axum::http::Request::builder().method("POST").uri("/v1/files").header("authorization", format!("Bearer {token}")).header("content-type", "multipart/form-data; boundary=b").body(body).unwrap();
            let response = env_app.oneshot(request).await.unwrap();
            let (parts, body) = response.into_parts();
            (parts.status, axum::body::to_bytes(body, 1 << 20).await.unwrap())
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let busy = upload(&env, &token, &[], "b.txt", b"x").await;
    assert_eq!((busy.status, busy.code().as_str()), (StatusCode::TOO_MANY_REQUESTS, "uploads_busy"), "the first holds the place though it sent no file yet");
    let (status, body) = first.await.unwrap();
    assert_eq!(status, StatusCode::REQUEST_TIMEOUT, "{}", String::from_utf8_lossy(&body));
    assert!(String::from_utf8_lossy(&body).contains("upload_idle"));
    assert_eq!(upload(&env, &token, &[], "c.txt", b"x").await.status, StatusCode::OK, "it gave its place back");
}

/// An end user keeps no more than the policy's room for one user, though the
/// token has more; the list says when there are more files than it shows.
#[tokio::test]
async fn an_end_user_keeps_no_more_than_the_room_for_one() {
    let env = Env::alone();
    let token = env.token("app", r#"{"files_bytes": 1000, "files_bytes_per_user": 10, "files_ttl_seconds": 60}"#);
    let alice = [("x-ai-end-user", "alice")];
    assert_eq!(upload(&env, &token, &alice, "a.txt", b"123456789").await.status, StatusCode::OK);
    assert_eq!(upload(&env, &token, &alice, "b.txt", b"12").await.code(), "files_full");
    assert_eq!(upload(&env, &token, &[], "c.txt", &[7u8; 500]).await.status, StatusCode::OK, "the token's own room is the token's");
    assert_eq!(get(&env, &token, "/v1/files", &alice).await.json()["has_more"], false);
}

