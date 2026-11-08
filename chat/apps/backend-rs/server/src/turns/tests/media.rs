//! The server's own tools (C3: `media`, `ytdlp`) and the web search through
//! AI-Router (`/v1/search`), against the AI-Router of the tests: its store
//! (`/v1/files`), its jobs (`/v1/jobs`), its transcription and pictures, and its
//! search. What is checked: a tool is offered by what AI-Router says the bound
//! token may use and by the four steps; it reads the holder's files alone; what
//! it makes is the holder's file and AI-Router keeps nothing of it; a stopped turn
//! takes its job back; the model reads codes, never an address; yt-dlp takes the
//! model's words as one argument; ffmpeg and yt-dlp keep to their room.

use super::*;
use axum::extract::{Multipart, Path as UrlPath};
use axum::routing::{delete, get, post};

// ----------------------------------------------------------- AI-Router's services

fn error_answer(status: u16, code: &str) -> axum::response::Response {
    // A message with an address in it, which nothing of the chat's may pass on.
    let body = json!({"type": "error", "error": {"type": "api_error", "code": code, "message": format!("{code} at http://127.0.0.1:1/secret")}});
    axum::response::Response::builder().status(status).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()
}

fn stored_file(id: &str, name: &str, bytes: usize) -> Value {
    json!({"id": id, "bytes": bytes, "created_at": 1, "expires_at": 9_999_999_999i64, "filename": name, "purpose": "output", "mime_type": "application/octet-stream", "kind": "audio", "sha256": "00"})
}

/// The fields of a form, the file's as its name and length.
async fn form_of(mut form: Multipart) -> (Value, Option<(String, Vec<u8>)>) {
    let (mut fields, mut file) = (serde_json::Map::new(), None);
    while let Ok(Some(field)) = form.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        let file_name = field.file_name().map(str::to_string);
        let bytes = field.bytes().await.unwrap_or_default().to_vec();
        match file_name {
            Some(file_name) => {
                fields.insert(name, json!({"name": file_name, "bytes": bytes.len()}));
                file = Some((file_name, bytes));
            }
            None => {
                fields.insert(name, json!(String::from_utf8_lossy(&bytes)));
            }
        }
    }
    (Value::Object(fields), file)
}

/// How the tests' AI-Router serves its jobs' outputs: as made; or past any room,
/// its job saying it is `told` bytes: with its length said (`Large`), or a stream
/// with no length that never ends (`Endless`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outputs {
    AsMade,
    Large { told: u64 },
    Endless { told: u64 },
}

/// A body that never ends, a piece at a time.
fn endless() -> Body {
    let piece = axum::body::Bytes::from(vec![0u8; 64 * 1024]);
    Body::from_stream(futures::stream::repeat_with(move || Ok::<_, std::convert::Infallible>(piece.clone())))
}

/// The outputs a job of `kind` makes: a name, a type and its bytes.
fn outputs_of(kind: &str) -> Vec<(&'static str, &'static str, Vec<u8>)> {
    match kind {
        "separation" => vec![("vocals.wav", "audio/wav", wav_bytes(800)), ("accompaniment.wav", "audio/wav", wav_bytes(800))],
        "music" => vec![("song.mp3", "audio/mpeg", b"ID3 a song".to_vec()), ("song.abc", "text/plain", b"X:1\nK:C\nCDEF|".to_vec())],
        "cover" => vec![("cover.mp3", "audio/mpeg", b"ID3 a cover".to_vec())],
        _ => vec![("upscaled.png", "image/png", png_bytes())],
    }
}

/// AI-Router's routes besides the model's, for the tests' AI-Router.
pub(super) fn services(app: axum::Router, fake: &FakeRouter) -> axum::Router {
    let noted = |fake: &FakeRouter, what: String, said: Value| fake.calls.lock().push((what, said));
    let (upload, content, remove, transcribe, pictures, create, show, stop, search) = (fake.clone(), fake.clone(), fake.clone(), fake.clone(), fake.clone(), fake.clone(), fake.clone(), fake.clone(), fake.clone());
    app.route(
        "/v1/files",
        post(move |headers: HeaderMap, form: Multipart| {
            let fake = upload.clone();
            async move {
                if !fake.asked("/v1/files", &headers) {
                    return FakeRouter::refused();
                }
                let (said, file) = form_of(form).await;
                noted(&fake, "POST /v1/files".to_string(), said);
                let Some((name, bytes)) = file else { return error_answer(400, "file_missing") };
                let id = format!("file_lent{}", fake.stored.lock().len());
                let answer = stored_file(&id, &name, bytes.len());
                fake.stored.lock().insert(id, (name, bytes));
                axum::Json(answer).into_response()
            }
        }),
    )
    .route(
        "/v1/files/:id/content",
        get(move |headers: HeaderMap, UrlPath(id): UrlPath<String>| {
            let fake = content.clone();
            async move {
                if !fake.asked("/v1/files/content", &headers) {
                    return FakeRouter::refused();
                }
                noted(&fake, format!("GET /v1/files/{id}/content"), Value::Null);
                let found = fake.stored.lock().get(&id).map(|(_, bytes)| bytes.clone());
                match (found, *fake.outputs.lock()) {
                    (None, _) => error_answer(404, "file_not_found"),
                    (Some(bytes), Outputs::AsMade) => bytes.into_response(),
                    (Some(_), Outputs::Large { .. }) => vec![0u8; 2 << 20].into_response(),
                    (Some(_), Outputs::Endless { .. }) => axum::response::Response::builder().header("content-type", "application/octet-stream").body(endless()).unwrap(),
                }
            }
        }),
    )
    .route(
        "/v1/files/:id",
        delete(move |headers: HeaderMap, UrlPath(id): UrlPath<String>| {
            let fake = remove.clone();
            async move {
                if !fake.asked("/v1/files", &headers) {
                    return FakeRouter::refused();
                }
                noted(&fake, format!("DELETE /v1/files/{id}"), Value::Null);
                match fake.stored.lock().remove(&id) {
                    Some(_) => axum::Json(json!({"id": id, "object": "file", "deleted": true})).into_response(),
                    None => error_answer(404, "file_not_found"),
                }
            }
        }),
    )
    .route(
        "/v1/audio/transcriptions",
        post(move |headers: HeaderMap, form: Multipart| {
            let fake = transcribe.clone();
            async move {
                if !fake.asked("/v1/audio/transcriptions", &headers) {
                    return FakeRouter::refused();
                }
                let (said, _) = form_of(form).await;
                let id = said["file_id"].as_str().unwrap_or_default().to_string();
                noted(&fake, "POST /v1/audio/transcriptions".to_string(), said);
                if !fake.stored.lock().contains_key(&id) {
                    return error_answer(404, "file_not_found");
                }
                if fake.transcriptions_hold.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
                axum::Json(json!({"text": "こんにちは。灯台の話です。", "duration": 3.0, "segments": [{"id": 0, "start": 0.0, "end": 1.5, "text": " こんにちは。"}, {"id": 1, "start": 61.0, "end": 63.0, "text": "灯台の話です。"}]})).into_response()
            }
        }),
    )
    .route(
        "/v1/images/generations",
        post(move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
            let fake = pictures.clone();
            async move {
                if !fake.asked("/v1/images/generations", &headers) {
                    return FakeRouter::refused();
                }
                let count = body["n"].as_u64().unwrap_or(1);
                noted(&fake, "POST /v1/images/generations".to_string(), body);
                // One more than asked for: what a server answers past the count is not kept.
                let data: Vec<Value> = (0..=count).map(|_| json!({"b64_json": base64_of(&png_bytes())})).collect();
                axum::Json(json!({"created": 1, "data": data})).into_response()
            }
        }),
    )
    .route(
        "/v1/jobs",
        post(move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
            let fake = create.clone();
            async move {
                if !fake.asked("/v1/jobs", &headers) {
                    return FakeRouter::refused();
                }
                noted(&fake, "POST /v1/jobs".to_string(), body.clone());
                if let Some(input) = body["input"]["file_id"].as_str() {
                    if !fake.stored.lock().contains_key(input) {
                        return error_answer(404, "file_not_found");
                    }
                }
                let kind = body["kind"].as_str().unwrap_or_default().to_string();
                let id = format!("job_{}", fake.jobs.lock().len());
                let mut outputs = Vec::new();
                for (at, (name, mime, bytes)) in outputs_of(&kind).into_iter().enumerate() {
                    let file_id = format!("file_{id}_{at}");
                    let told = match *fake.outputs.lock() {
                        Outputs::AsMade => bytes.len() as u64,
                        Outputs::Large { told } | Outputs::Endless { told } => told,
                    };
                    outputs.push(json!({"file_id": file_id, "name": name, "mime_type": mime, "bytes": told}));
                    fake.stored.lock().insert(file_id, (name.to_string(), bytes));
                }
                let job = json!({"id": id, "object": "job", "kind": kind, "state": "queued", "progress": null, "stage": null, "error": null, "outputs": [], "warnings": [], "created_at": 1, "expires_at": 9_999_999_999i64, "made": outputs});
                fake.jobs.lock().insert(id, job.clone());
                (StatusCode::ACCEPTED, axum::Json(job)).into_response()
            }
        }),
    )
    .route(
        "/v1/jobs/:id",
        get(move |headers: HeaderMap, UrlPath(id): UrlPath<String>| {
            let fake = show.clone();
            async move {
                if !fake.asked("/v1/jobs", &headers) {
                    return FakeRouter::refused();
                }
                noted(&fake, format!("GET /v1/jobs/{id}"), Value::Null);
                let Some(mut job) = fake.jobs.lock().get(&id).cloned() else { return error_answer(404, "job_not_found") };
                if fake.jobs_hold.load(Ordering::SeqCst) {
                    job["state"] = json!("running");
                } else if let Some(code) = fake.job_fails.lock().clone() {
                    job["state"] = json!("failed");
                    job["error"] = json!({"code": code, "message": "the engine at http://127.0.0.1:1/secret failed"});
                } else {
                    job["state"] = json!("done");
                    job["outputs"] = job["made"].clone();
                    job["warnings"] = json!(["曲は 30 秒で切りました"]);
                }
                axum::Json(job).into_response()
            }
        })
        .delete(move |headers: HeaderMap, UrlPath(id): UrlPath<String>| {
            let fake = stop.clone();
            async move {
                if !fake.asked("/v1/jobs", &headers) {
                    return FakeRouter::refused();
                }
                noted(&fake, format!("DELETE /v1/jobs/{id}"), Value::Null);
                let Some(job) = fake.jobs.lock().remove(&id) else { return error_answer(404, "job_not_found") };
                for output in job["made"].as_array().into_iter().flatten() {
                    fake.stored.lock().remove(output["file_id"].as_str().unwrap_or_default());
                }
                axum::Json(json!({"id": id, "object": "job", "deleted": true})).into_response()
            }
        }),
    )
    .route(
        "/v1/search",
        post(move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
            let fake = search.clone();
            async move {
                if !fake.asked("/v1/search", &headers) {
                    return FakeRouter::refused();
                }
                noted(&fake, "POST /v1/search".to_string(), body);
                if let Some((status, code)) = fake.search_refusal.lock().clone() {
                    return error_answer(status, &code);
                }
                // What SearXNG said besides the results, as AI-Router answers it (W9): there only when set.
                let mut answer = fake.besides.lock().clone();
                answer["results"] = fake.results.lock().clone();
                axum::Json(answer).into_response()
            }
        }),
    )
}

impl FakeRouter {
    /// The calls of AI-Router's services, by `METHOD path`, in order.
    fn called(&self) -> Vec<String> {
        self.calls.lock().iter().map(|(what, _)| what.clone()).collect()
    }

    /// What the call `what` (its first) said.
    fn said(&self, what: &str) -> Value {
        self.calls.lock().iter().find(|(called, _)| called == what).map(|(_, said)| said.clone()).unwrap_or_else(|| panic!("no {what}: {:?}", self.called()))
    }

    /// Until what was put in AI-Router's store and its jobs are gone (they are
    /// removed by tasks of their own as a tool's calls end).
    async fn emptied(&self) {
        for _ in 0..100 {
            if self.stored.lock().is_empty() && self.jobs.lock().is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("AI-Router keeps {:?} and the jobs {:?}", self.stored.lock().keys().collect::<Vec<_>>(), self.jobs.lock().keys().collect::<Vec<_>>());
    }
}

// ------------------------------------------------------------------ the tests' own

/// What the bound token may use, with every service of the server's tools up (an
/// engine of each kind of song) and room for files in AI-Router's store.
pub(super) fn media_capabilities() -> Value {
    let mut caps = capabilities();
    caps["token"]["files_bytes"] = json!(104_857_600);
    caps["services"] = json!([
        {"kind": "llm", "state": "up", "rows": 2, "up": 2},
        {"kind": "whisper", "state": "up", "rows": 1, "up": 1},
        {"kind": "upscale", "state": "up", "rows": 1, "up": 1},
        {"kind": "separation", "state": "up", "rows": 1, "up": 1},
        {"kind": "image-gen", "state": "up", "rows": 1, "up": 1},
        {"kind": "music", "state": "up", "rows": 2, "up": 2},
        {"kind": "search", "state": "up", "rows": 0, "up": 0}
    ]);
    let rows = caps["rows"].as_array_mut().unwrap();
    rows.push(json!({"id": "songs", "service": "music-gen", "kind": "music", "state": "up", "external": false}));
    rows.push(json!({"id": "turbo", "service": "yue2-turbo", "kind": "music", "state": "up", "external": false}));
    caps
}

/// A server whose AI-Router is at `base`, whose reads do not wait for a click
/// (the media tools' reads are a card of their own: `a_read_of_a_media_tool_waits_for_its_click`),
/// and the rest of the file `rest`.
pub(super) fn media_env(base: &str, rest: &str) -> Env {
    Env::configured(&format!("[router]\nurl = \"{base}\"\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\nconfirm_reads = false\n{rest}"))
}

/// A token with every provider of the server's tools and room for files.
pub(super) const MEDIA: &str = r#"{"connections": ["router"], "rate_per_minute": 100000, "files_bytes": 104857600, "files_ttl_seconds": 3600, "tools": {"providers": {"builtin:media": true, "builtin:generate": true, "builtin:web": true, "builtin:agent": true}}}"#;

fn wav_bytes(samples: usize) -> Vec<u8> {
    let data = (samples * 2) as u32;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&32_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav.extend((0..samples).flat_map(|at| (((at as f32 / 8.0).sin() * 8000.0) as i16).to_le_bytes()));
    wav
}

fn png_bytes() -> Vec<u8> {
    b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR a picture".to_vec()
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A short video made by the host's ffmpeg.
fn small_video() -> Vec<u8> {
    let path = std::env::temp_dir().join(format!("chat-turn-video-{}.mp4", crate::util::random_hex(8)));
    let status = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=duration=2:size=64x64:rate=5", "-pix_fmt", "yuv420p", "-y"])
        .arg(&path)
        .status()
        .expect("ffmpeg is on this host");
    assert!(status.success());
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(path);
    bytes
}

/// The system prompt of the `at`-th step, where the deferred tools are named.
pub(super) fn system_of(fake: &FakeRouter, at: usize) -> String {
    fake.seen.lock()[at]["system"].to_string()
}

/// Whether the deferred tool `name` was offered at the `at`-th step.
pub(super) fn named_at(fake: &FakeRouter, at: usize, name: &str) -> bool {
    system_of(fake, at).contains(&format!("- {name}:"))
}

fn ended<'a>(events: &'a [Value], tool: &str) -> &'a Value {
    events.iter().find(|event| event["type"] == "tool_end" && event["tool"] == tool).unwrap_or_else(|| panic!("{tool} ended: {:?}", types(events)))
}

/// The model's step after a tool: what it read.
fn last_said(fake: &FakeRouter) -> String {
    fake.seen.lock().last().unwrap()["messages"].to_string()
}

fn no_address(text: &str) {
    for leak in ["127.0.0.1", "http://", "/secret"] {
        assert!(!text.contains(leak), "{leak} reached the model or the caller: {text}");
    }
}

// ------------------------------------------------------------------ offering

/// Step 1 for the server's own tools: a tool of AI-Router's service is offered
/// when AI-Router says the bound token may use it and it answers, the songs by
/// their engine, a tool that goes through AI-Router's store when the token has
/// room there, one that makes files when the holder has room; never when the chat
/// token is bound to no AI-Router token. Then the token and the request cut.
#[tokio::test]
async fn the_servers_tools_are_offered_by_what_ai_router_says() {
    let (base, fake) = router((0..9).map(|_| said("x")).collect()).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let ask = |builtin: Option<Value>| {
        let mut body = json!({"model": "row", "input": {"text": "x"}});
        if let Some(builtin) = builtin {
            body["builtin"] = builtin;
        }
        body
    };
    follow(&env, &token, "/v1/turns", ask(None), no_reply()).await;
    for name in ["media_transcript", "video_frames", "ffmpeg_convert", "image_upscale", "separate_audio", "generate_image", "generate_music", "generate_music_turbo", "cover_music"] {
        assert!(named_at(&fake, 0, name), "{name} is offered: {}", system_of(&fake, 0));
    }
    assert!(!named_at(&fake, 0, "view_image"), "no child copies the pictures on this machine");
    assert!(!named_at(&fake, 0, "yt_dlp_info"), "yt-dlp is off on this machine");
    assert!(offered_at(&fake, 0).contains(&"web_search".to_string()), "AI-Router's search: {:?}", offered_at(&fake, 0));

    // Down, or not the token's: not offered. An engine down takes its songs alone.
    let mut caps = media_capabilities();
    caps["services"][1]["state"] = json!("down");
    caps["services"][3]["state"] = json!("unavailable");
    caps["rows"].as_array_mut().unwrap().iter_mut().filter(|row| row["service"] == "yue2-turbo").for_each(|row| row["state"] = json!("down"));
    caps["services"].as_array_mut().unwrap().retain(|service| service["kind"] != "search");
    fake.set_capabilities(caps);
    env.hear().await;
    follow(&env, &token, "/v1/turns", ask(None), no_reply()).await;
    for (name, offered) in [("media_transcript", false), ("separate_audio", false), ("generate_music", true), ("generate_music_turbo", false), ("cover_music", false), ("image_upscale", true), ("ffmpeg_convert", true)] {
        assert_eq!(named_at(&fake, 1, name), offered, "{name}: {}", system_of(&fake, 1));
    }
    assert!(!offered_at(&fake, 1).contains(&"web_search".to_string()));

    // No room in AI-Router's store: what goes through it is not offered; the pictures come back in the answer.
    let mut caps = media_capabilities();
    caps["token"]["files_bytes"] = json!(0);
    fake.set_capabilities(caps);
    env.hear().await;
    follow(&env, &token, "/v1/turns", ask(None), no_reply()).await;
    assert!(!named_at(&fake, 2, "media_transcript") && !named_at(&fake, 2, "image_upscale") && !named_at(&fake, 2, "generate_music"));
    assert!(named_at(&fake, 2, "generate_image") && named_at(&fake, 2, "ffmpeg_convert"));

    // No room for the holder: nothing that makes a file.
    fake.set_capabilities(media_capabilities());
    let roomless = env.bound_token("roomless", &MEDIA.replace("104857600", "0"), BOUND).await;
    follow(&env, &roomless, "/v1/turns", ask(None), no_reply()).await;
    assert!(named_at(&fake, 3, "media_transcript"), "a transcript makes no file");
    assert!(!named_at(&fake, 3, "generate_image") && !named_at(&fake, 3, "ffmpeg_convert") && !named_at(&fake, 3, "video_frames"));

    // The token and the request: a provider off, a tool named alone.
    let no_media = env.bound_token("no-media", &MEDIA.replace(r#""builtin:media": true"#, r#""builtin:media": false"#), BOUND).await;
    follow(&env, &no_media, "/v1/turns", ask(None), no_reply()).await;
    assert!(!named_at(&fake, 4, "media_transcript") && !named_at(&fake, 4, "ffmpeg_convert") && named_at(&fake, 4, "generate_image"));
    follow(&env, &token, "/v1/turns", ask(Some(json!(["media_transcript", "builtin:agent"]))), no_reply()).await;
    assert!(named_at(&fake, 5, "media_transcript") && !named_at(&fake, 5, "generate_image") && !named_at(&fake, 5, "ffmpeg_convert"));
    let fresh = env.bound_token("fresh", r#"{"connections": ["router"], "files_bytes": 1000}"#, BOUND).await;
    follow(&env, &fresh, "/v1/turns", ask(Some(json!(["builtin:media", "builtin:generate", "media_transcript"]))), no_reply()).await;
    assert!(!named_at(&fake, 6, "media_transcript") && offered_at(&fake, 6).is_empty(), "a token just made has none: {}", system_of(&fake, 6));

    assert!(fake.called().is_empty(), "nothing was asked of AI-Router's services but the model: {:?}", fake.called());
}

/// A caller's tool may not take the name of one of the server's own, offered or
/// not; an unknown provider is refused as before.
#[tokio::test]
async fn a_callers_tool_does_not_take_a_name_of_the_servers() {
    let (base, fake) = router(vec![said("a")]).await;
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let heard = fake.keys.lock().len();
    let tool = json!({"name": "generate_image", "description": "絵", "input_schema": {"type": "object"}});
    let answer = env.post_json(&token, "/v1/turns", &[], json!({"model": "row", "tools": [tool], "input": {"text": "x"}})).await;
    assert_eq!((answer.status, answer.code()), (StatusCode::BAD_REQUEST, "host_tool_name_taken".to_string()));
    let answer = env.post_json(&token, "/v1/turns", &[], json!({"model": "row", "builtin": ["builtin:media", "builtin:nope"], "input": {"text": "x"}})).await;
    assert_eq!(answer.code(), "invalid_builtin");
    assert_eq!(fake.keys.lock().len(), heard, "AI-Router was not asked");
}

// ------------------------------------------------------------------ AI-Router's

/// A transcription: the holder's file is lent to AI-Router's store just before
/// the call, with the bound token, transcribed there, and removed there after; the
/// model reads the text with its times. Another end user's file is not found,
/// and nothing of it goes to AI-Router.
#[tokio::test]
async fn a_transcript_lends_the_file_to_ai_router_and_takes_it_back() {
    let (base, fake) = router(vec![
        call_of("c0", "tool_search", json!({"query": "media_transcript"})),
        call_of("c1", "media_transcript", json!({"target": "PLACEHOLDER"})),
        said("こんにちはと言っています"),
        call_of("c0", "tool_search", json!({"query": "media_transcript"})),
        call_of("c1", "media_transcript", json!({"target": "PLACEHOLDER"})),
        said("見つかりません"),
    ])
    .await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let sound = env.upload(&token, Some("alice"), "talk.wav", &wav_bytes(1600)).await;
    let bobs = env.upload(&token, Some("bob"), "bob.wav", &wav_bytes(1600)).await;
    fake.queue.lock()[1] = call_of("c1", "media_transcript", json!({"target": format!("chat:{sound}")}));
    fake.queue.lock()[4] = call_of("c1", "media_transcript", json!({"target": format!("chat:{bobs}")}));

    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "end_user": "alice", "input": {"text": "文字起こしして"}}), no_reply()).await;
    assert_eq!(ended(&events, "media_transcript")["ok"], true, "{:?}", ended(&events, "media_transcript"));
    let told = last_said(&fake);
    assert!(told.contains("[00:00] こんにちは。") && told.contains("[01:01] 灯台の話です。"), "{told}");
    assert_eq!(fake.said("POST /v1/files")["file"]["bytes"], wav_bytes(1600).len(), "the holder's bytes, streamed");
    let asked = fake.said("POST /v1/audio/transcriptions");
    assert_eq!((asked["file_id"].as_str(), asked["response_format"].as_str()), (Some("file_lent0"), Some("verbose_json")));
    fake.emptied().await;
    assert!(fake.called().contains(&"DELETE /v1/files/file_lent0".to_string()), "{:?}", fake.called());
    let keys = fake.keys.lock().clone();
    assert!(keys.iter().all(|(_, key)| key == BOUND), "the bound token: {keys:?}");

    let before = fake.called().len();
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "end_user": "alice", "input": {"text": "bob のを"}}), no_reply()).await;
    let refused = ended(&events, "media_transcript");
    assert_eq!(refused["ok"], false);
    assert!(refused["error"].as_str().unwrap().contains("見つかりません"), "{refused}");
    assert_eq!(fake.called().len(), before, "nothing of bob's went to AI-Router: {:?}", fake.called());
}

/// A job (a separation): the file is lent, the job asked for in the turn's class
/// and waited for; what it made is fetched into the holder's files (told in
/// `files`, shown on the call's line, named to the model), and AI-Router's job,
/// outputs and lent file are removed. The model is told how many things AI-Router
/// said of what it made, not its words.
#[tokio::test]
async fn a_job_makes_files_of_the_holder_and_ai_router_keeps_none() {
    let (base, fake) = router(vec![
        call_of("c0", "tool_search", json!({"query": "separate_audio"})),
        call_of("c1", "separate_audio", json!({"target": "PLACEHOLDER", "stems": ["vocals"]})),
        said("分けました"),
    ])
    .await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let sound = env.upload(&token, Some("alice"), "song.wav", &wav_bytes(1600)).await;
    fake.queue.lock()[1] = call_of("c1", "separate_audio", json!({"target": format!("chat:{sound}"), "stems": ["vocals"]}));
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "end_user": "alice", "priority": "user_job", "input": {"text": "声を分けて"}}), no_reply()).await;
    let end = ended(&events, "separate_audio");
    assert_eq!(end["ok"], true, "{end}");
    let asked = fake.said("POST /v1/jobs");
    assert_eq!((asked["kind"].as_str(), asked["input"]["file_id"].as_str(), asked["priority"].as_str()), (Some("separation"), Some("file_lent0"), Some("user_job")));
    assert_eq!(asked["params"], json!({"stems": ["vocals"]}));
    let files = events.iter().find(|event| event["type"] == "files").expect("what was made is told");
    let mut made: Vec<&str> = files["files"].as_array().unwrap().iter().map(|file| file["filename"].as_str().unwrap()).collect();
    made.sort_unstable();
    assert_eq!(made, ["accompaniment.wav", "vocals.wav"]);
    assert_eq!(end["generated"].as_array().map(Vec::len), Some(2), "shown on the call's line: {end}");
    let told = last_said(&fake);
    assert!(told.contains("vocals.wav") && told.contains("chat:file_") && told.contains("1 件の注意"), "{told}");
    assert!(!told.contains("30 秒で切りました"), "AI-Router's own words are not passed on: {told}");
    for file in files["files"].as_array().unwrap() {
        let id = file["id"].as_str().unwrap();
        assert_eq!(env.send(&token, "GET", &format!("/v1/files/{id}/content"), &[("x-ai-end-user", "alice")], None, Vec::new()).await.body, wav_bytes(800), "the holder's, fetched whole");
        assert_eq!(env.send(&token, "GET", &format!("/v1/files/{id}"), &[("x-ai-end-user", "bob")], None, Vec::new()).await.status, StatusCode::NOT_FOUND);
    }
    fake.emptied().await;
    let called = fake.called();
    assert!(called.contains(&"DELETE /v1/jobs/job_0".to_string()) && called.contains(&"DELETE /v1/files/file_lent0".to_string()), "{called:?}");
}

/// The songs are asked of their engine; a picture comes back in the answer and
/// goes through nothing of AI-Router's store.
#[tokio::test]
async fn a_song_is_its_engines_and_a_picture_comes_back_whole() {
    let (base, fake) = router(vec![
        call_of("c0", "tool_search", json!({"query": "generate_music_turbo generate_image"})),
        call_of("c1", "generate_music_turbo", json!({"tags": "pop", "lyrics": "la la", "candidates": 2, "seed": 7, "extra": "x"})),
        call_of("c2", "generate_image", json!({"prompt": "灯台", "n": 2, "size": "64x64"})),
        said("作りました"),
    ])
    .await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "曲と絵"}}), no_reply()).await;
    assert_eq!(ended(&events, "generate_music_turbo")["ok"], true);
    assert_eq!(ended(&events, "generate_image")["ok"], true);
    let asked = fake.said("POST /v1/jobs");
    assert_eq!((asked["kind"].as_str(), asked["engine"].as_str()), (Some("music"), Some("yue2-turbo")));
    assert_eq!(asked["params"], json!({"tags": "pop", "lyrics": "la la", "candidates": 2, "seed": 7}), "the tool's own fields alone");
    let pictures = fake.said("POST /v1/images/generations");
    assert_eq!((pictures["prompt"].as_str(), pictures["n"].as_u64(), pictures["size"].as_str()), (Some("灯台"), Some(2), Some("64x64")));
    assert!(pictures.get("response_format").is_none(), "the bytes come back: nothing is kept in AI-Router's store");
    let files = events.iter().find(|event| event["type"] == "files").unwrap();
    let mut names: Vec<&str> = files["files"].as_array().unwrap().iter().map(|file| file["filename"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(names, ["generated-1.png", "generated-2.png", "song.abc", "song.mp3"]);
    fake.emptied().await;
    assert!(!fake.called().iter().any(|call| call == "POST /v1/files"), "{:?}", fake.called());
}

/// Opens the turn `body`, stops it once `running` says what it waits on runs, and
/// says how long its stream went on after the stop, and its events.
async fn stopped_while(env: &Env, token: &str, body: Value, running: impl Fn() -> bool) -> (Duration, Vec<Value>) {
    let request = Request::builder().method("POST").uri("/v1/turns").header("authorization", format!("Bearer {token}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap();
    let response = env.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let turn_id = response.headers().get("x-turn-id").unwrap().to_str().unwrap().to_string();
    let reading = tokio::spawn(axum::body::to_bytes(response.into_body(), 1 << 24));
    tokio::time::timeout(Duration::from_secs(20), async {
        while !running() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("what the turn waits on runs");
    let stopped_at = std::time::Instant::now();
    let stopped = env.post_json(token, &format!("/v1/turns/{turn_id}/stop"), &[], json!({})).await;
    assert_eq!(stopped.status, StatusCode::OK);
    let text = tokio::time::timeout(Duration::from_secs(30), reading).await.expect("the stream ends").unwrap().unwrap();
    (stopped_at.elapsed(), events_of(&String::from_utf8_lossy(&text)))
}

/// A turn that is stopped while a job runs takes the job back from AI-Router (and
/// the file it lent): no engine stays busy with what nobody waits for.
#[tokio::test]
async fn a_stopped_turn_takes_its_job_back() {
    let (base, fake) = router(vec![call_of("c0", "tool_search", json!({"query": "image_upscale"})), call_of("c1", "image_upscale", json!({"target": "PLACEHOLDER"})), said("x")]).await;
    fake.set_capabilities(media_capabilities());
    fake.jobs_hold.store(true, Ordering::SeqCst);
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let picture = env.upload(&token, None, "a.png", &png_bytes()).await;
    fake.queue.lock()[1] = call_of("c1", "image_upscale", json!({"target": format!("chat:{picture}")}));
    let (_, events) = stopped_while(&env, &token, json!({"model": "row", "input": {"text": "大きくして"}}), || fake.called().iter().any(|call| call.starts_with("GET /v1/jobs/"))).await;
    assert_eq!(end_of(&events)["status"], "stopped", "{:?}", types(&events));
    fake.emptied().await;
    let called = fake.called();
    assert!(called.contains(&"DELETE /v1/jobs/job_0".to_string()) && called.iter().any(|call| call.starts_with("DELETE /v1/files/file_lent")), "{called:?}");
}

/// A card that runs without a click (full access) runs as a call does: a stop of
/// the turn drops it. A download (a card every time) stops with the turn and
/// leaves no scratch; a transcription on a connection that confirms reads (a read
/// card) stops too, and the file lent to AI-Router is taken back.
#[tokio::test]
async fn a_card_run_without_a_click_stops_with_the_turn() {
    let (program, argv) = fake_yt_dlp(Download::Hangs);
    let (base, fake) = router(vec![call_of("c0", "tool_search", json!({"query": "yt_dlp_download"})), call_of("c1", "yt_dlp_download", json!({"url": "https://example.com/v"})), said("x")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, &yt_config(&program));
    let token = env.bound_token("app", &MEDIA.replace(r#""rate_per_minute""#, r#""skip_confirmation": true, "rate_per_minute""#), BOUND).await;
    let started = || std::fs::read_to_string(&argv).is_ok_and(|noted| noted.contains("download.%(ext)s"));
    let (took, events) = stopped_while(&env, &token, json!({"model": "row", "approval_mode": "full", "input": {"text": "保存して"}}), started).await;
    assert_eq!(end_of(&events)["status"], "stopped", "{:?}", types(&events));
    assert!(took < Duration::from_secs(5), "the download went on for {took:?} after the stop");
    assert!(events.iter().all(|event| event["type"] != "files"), "nothing kept");
    assert!(std::fs::read_dir(env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0) == 0, "no scratch is left");
    let _ = std::fs::remove_dir_all(program.parent().unwrap());

    let (base, fake) = router(vec![call_of("c0", "tool_search", json!({"query": "media_transcript"})), call_of("c1", "media_transcript", json!({"target": "PLACEHOLDER"})), said("x")]).await;
    fake.set_capabilities(media_capabilities());
    fake.transcriptions_hold.store(true, Ordering::SeqCst);
    let env = Env::with_router(&base);
    let token = env.bound_token("app", &MEDIA.replace(r#""rate_per_minute""#, r#""skip_confirmation": true, "rate_per_minute""#), BOUND).await;
    let sound = env.upload(&token, None, "talk.wav", &wav_bytes(1600)).await;
    fake.queue.lock()[1] = call_of("c1", "media_transcript", json!({"target": format!("chat:{sound}")}));
    let asked = || fake.called().iter().any(|call| call == "POST /v1/audio/transcriptions");
    let (took, events) = stopped_while(&env, &token, json!({"model": "row", "approval_mode": "full", "input": {"text": "文字起こし"}}), asked).await;
    assert_eq!(end_of(&events)["status"], "stopped", "{:?}", types(&events));
    assert!(took < Duration::from_secs(5), "the transcription went on for {took:?} after the stop");
    fake.emptied().await;
    assert!(fake.called().iter().any(|call| call == "DELETE /v1/files/file_lent0"), "{:?}", fake.called());
}

/// What AI-Router refused, or a job that failed, reaches the model as its code:
/// never AI-Router's message, nor an address; the job and the lent file are
/// removed all the same.
#[tokio::test]
async fn a_failure_of_ai_router_is_its_code_alone() {
    let (base, fake) = router(vec![
        call_of("c0", "tool_search", json!({"query": "cover_music web_search"})),
        call_of("c1", "cover_music", json!({"target": "PLACEHOLDER", "tags": "rock", "lyrics": "あ"})),
        call_of("c2", "web_search", json!({"query": "灯台"})),
        said("できませんでした"),
    ])
    .await;
    fake.set_capabilities(media_capabilities());
    *fake.job_fails.lock() = Some("engine_failed".to_string());
    *fake.search_refusal.lock() = Some((429, "rate_limited".to_string()));
    let env = media_env(&base, "");
    // The search after the cover (a read of the file) is a card: full access runs it.
    let token = env.bound_token("full", &MEDIA.replace(r#""rate_per_minute""#, r#""skip_confirmation": true, "rate_per_minute""#), BOUND).await;
    let sound = env.upload(&token, None, "a.wav", &wav_bytes(800)).await;
    fake.queue.lock()[1] = call_of("c1", "cover_music", json!({"target": format!("chat:{sound}"), "tags": "rock", "lyrics": "あ"}));
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "approval_mode": "full", "input": {"text": "カバー"}}), no_reply()).await;
    let cover = ended(&events, "cover_music");
    assert_eq!(cover["ok"], false);
    assert!(cover["error"].as_str().unwrap().contains("engine_failed"), "{cover}");
    assert_eq!(fake.said("POST /v1/jobs")["engine"], "yue2-turbo", "a cover is YuE2-Turbo's");
    let search = ended(&events, "web_search");
    assert!(search["error"].as_str().unwrap().contains("rate_limited"), "{search}");
    for event in &events {
        no_address(&event.to_string());
    }
    no_address(&last_said(&fake));
    fake.emptied().await;
}

// ------------------------------------------------------------------ the web search

/// The web search goes through AI-Router's (`/v1/search`) with the bound token:
/// the model's words, the count, the categories as one name each, and a second
/// search of the pictures. A result's thumbnail is fetched by the chat through
/// the egress proxy, never by AI-Router, and an address that is not public is not
/// fetched at all. What SearXNG says besides the results (W9's answers,
/// infoboxes and suggestions) is told as a search of the machine's own SearXNG
/// tells it.
#[tokio::test]
async fn the_web_search_goes_through_ai_routers() {
    let (base, fake) = router(vec![call_of("c1", "web_search", json!({"query": "  灯台\tの  歴史 ", "categories": "general, social media", "max_results": 3, "language": "ja", "page": 4})), said("見つけました")]).await;
    fake.set_capabilities(media_capabilities());
    let thumbnail = format!("{base}/thumb.png");
    *fake.results.lock() = json!([
        {"title": "灯台の歴史", "url": "https://example.com/lighthouse", "snippet": "灯台は…", "engine": "google", "published": "2026-01-01"},
        {"title": "灯台の写真", "url": "https://example.com/photo", "snippet": "", "engine": "bing images", "thumbnail_url": thumbnail, "image_url": thumbnail}
    ]);
    *fake.besides.lock() = json!({
        "answers": [{"text": "灯台は光で船を導く", "url": "https://example.com/answer"}, {"text": "出どころの無い答え"}],
        "infoboxes": [{"title": "灯台", "content": "航路標識の一つ", "url": "https://ja.wikipedia.org/wiki/灯台"}],
        "suggestions": ["灯台 歴史 日本"]
    });
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "灯台の歴史を調べて"}}), no_reply()).await;
    let end = ended(&events, "web_search");
    assert_eq!(end["ok"], true, "{end}");
    let searches: Vec<Value> = fake.calls.lock().iter().filter(|(what, _)| what == "POST /v1/search").map(|(_, said)| said.clone()).collect();
    assert_eq!(searches[0], json!({"query": "灯台 の 歴史", "count": 3, "language": "ja", "categories": ["general", "social media"]}));
    assert_eq!(searches[1]["categories"], json!(["images"]), "the pictures: {searches:?}");
    let told = last_said(&fake);
    assert!(told.contains("https://example.com/lighthouse") && told.contains("灯台の歴史"), "{told}");
    let summary = end["content"].as_str().unwrap();
    for line in [
        "Answer:\n- 灯台は光で船を導く\n  URL: https://example.com/answer\n- 出どころの無い答え\n",
        "Suggestions:\n- 灯台 歴史 日本\n",
        "Infoboxes:\n- 灯台: 航路標識の一つ\n  URL: https://ja.wikipedia.org/wiki/灯台\n",
    ] {
        assert!(summary.contains(line), "{line:?} in {summary}");
    }
    assert!(told.contains("灯台は光で船を導く") && told.contains("航路標識の一つ"), "the model is told them: {told}");
    assert!(!fake.keys.lock().iter().any(|(path, _)| path.contains("thumb")), "the thumbnail at a private address was not fetched");
    assert!(end.get("images").is_none_or(|images| images.as_array().is_none_or(|images| images.iter().all(|image| image.get("thumbnail_id").is_none()))), "{end}");

    // The definition through AI-Router has no page and no safe-search.
    let definition = fake.seen.lock()[0]["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "web_search").cloned().unwrap();
    let fields = definition["input_schema"]["properties"].as_object().unwrap();
    assert!(fields.contains_key("query") && !fields.contains_key("page") && !fields.contains_key("safesearch"), "{definition}");
}

/// A machine whose operator names its own SearXNG asks it, not AI-Router's.
#[tokio::test]
async fn a_machines_own_searxng_is_asked_when_it_is_named() {
    let searxng = axum::Router::new().route("/search", get(|| async { axum::Json(json!({"results": [{"title": "直の結果", "url": "https://example.org/direct", "content": "本文"}]})) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let searxng_at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, searxng).await.unwrap() });
    let (base, fake) = router(vec![call_of("c1", "web_search", json!({"query": "灯台"})), said("見つけました")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, &format!("[harness]\nsearxng_url = \"http://{searxng_at}\"\n"));
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "調べて"}}), no_reply()).await;
    assert_eq!(ended(&events, "web_search")["ok"], true);
    assert!(last_said(&fake).contains("https://example.org/direct"));
    assert!(!fake.called().iter().any(|call| call == "POST /v1/search"), "{:?}", fake.called());
}

// ------------------------------------------------------------------ view_image

/// The model is shown a picture the user gave (`view_image`): the child that
/// copies pictures makes the copy, and the copy is what the model is sent, never
/// the bytes as they were sent (SC-25). AI-Router's `router/src/turns/tests.rs`
/// test of the same name, with the tests' child (`CopyMaker`).
#[tokio::test]
async fn the_model_is_shown_a_copy_of_a_picture_the_user_gave() {
    use base64::Engine;
    let (base, fake) = router(Vec::new()).await;
    let mut caps = media_capabilities();
    caps["rows"][0]["images"] = json!(true);
    fake.set_capabilities(caps);
    let env = Env::seeing(&format!("[router]\nurl = \"{base}\"\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\nconfirm_reads = false\n"), Arc::new(CopyMaker));
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR a red picture";
    let file = env.upload(&token, None, "red.png", png).await;
    // The model names the file by what it was told: `chat:<id>`.
    fake.queue.lock().extend([call_of("c1", "tool_search", json!({"query": "view_image"})), call_of("c2", "view_image", json!({"target": format!("chat:{file}")})), said("赤い画像です")]);
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "この画像は?"}}), no_reply()).await;
    assert_eq!(ended(&events, "view_image")["ok"], true, "{}", ended(&events, "view_image"));
    let last = fake.seen.lock().last().unwrap().to_string();
    let copy = base64::engine::general_purpose::STANDARD.encode(b"\xFF\xD8\xFFcopy");
    assert!(last.contains(&copy), "the model got the copy: {}", last.chars().take(400).collect::<String>());
    assert!(!last.contains(&base64::engine::general_purpose::STANDARD.encode(png)), "not the bytes as they were sent");
    assert_eq!(end_of(&events)["answer"], "赤い画像です");
}

// ------------------------------------------------------------------ ffmpeg

/// A conversion and the frames of a video, by the machine's ffmpeg as a converter:
/// files of the holder's, the frames shown to the model too. The conversion of the
/// conversation's file is a read of it: the search after it is a card (SC-51).
#[tokio::test]
async fn ffmpeg_converts_and_cuts_frames_into_the_holders_files() {
    let (base, fake) = router(vec![
        call_of("c0", "tool_search", json!({"query": "ffmpeg_convert video_frames"})),
        call_of("c1", "ffmpeg_convert", json!({"target": "PLACEHOLDER", "format": "flac"})),
        call_of("c2", "video_frames", json!({"target": "PLACEHOLDER", "times": [0.5, 1.5]})),
        said("終わりました"),
    ])
    .await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let sound = env.upload(&token, None, "talk.wav", &wav_bytes(16_000)).await;
    let video = env.upload(&token, None, "clip.mp4", &small_video()).await;
    fake.queue.lock()[1] = call_of("c1", "ffmpeg_convert", json!({"target": format!("chat:{sound}"), "format": "flac"}));
    fake.queue.lock()[2] = call_of("c2", "video_frames", json!({"target": format!("chat:{video}"), "times": [0.5, 1.5]}));
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "変換してフレームも"}}), no_reply()).await;
    for tool in ["ffmpeg_convert", "video_frames"] {
        assert_eq!(ended(&events, tool)["ok"], true, "{}", ended(&events, tool));
    }
    let files = events.iter().find(|event| event["type"] == "files").expect("what was made is told");
    let made = files["files"].as_array().unwrap();
    let mut names: Vec<&str> = made.iter().map(|file| file["filename"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(names, ["frame-0.5s.jpg", "frame-1.5s.jpg", "talk.flac"]);
    assert!(made.iter().any(|file| file["filename"] == "talk.flac" && file["mime_type"] == "audio/flac"));
    assert!(last_said(&fake).contains("/9j/"), "the model was shown the frames");
    assert!(fake.called().is_empty(), "ffmpeg is the machine's: {:?}", fake.called());
    assert!(std::fs::read_dir(env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0) == 0, "no scratch is left");
}

/// A tool given the conversation's file reads it, though what it gives the model
/// is a new file (`ToolSpec::reads_args`): the web search after it is a card, as
/// after any read (SC-51).
#[tokio::test]
async fn a_conversion_of_the_conversations_file_is_a_read() {
    let (base, fake) = router(vec![
        call_of("c0", "tool_search", json!({"query": "ffmpeg_convert"})),
        call_of("c1", "ffmpeg_convert", json!({"target": "PLACEHOLDER", "format": "flac"})),
        call_of("c2", "web_search", json!({"query": "灯台"})),
    ])
    .await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let sound = env.upload(&token, None, "talk.wav", &wav_bytes(16_000)).await;
    fake.queue.lock()[1] = call_of("c1", "ffmpeg_convert", json!({"target": format!("chat:{sound}"), "format": "flac"}));
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "変換して調べて"}}), no_reply()).await;
    assert_eq!(ended(&events, "ffmpeg_convert")["ok"], true);
    let card = events.iter().find(|event| event["type"] == "approval_required").expect("the search after the read is a card");
    assert_eq!(card["kind"], "web_search", "{card}");
    assert!(!fake.called().iter().any(|call| call == "POST /v1/search"), "not searched before the click");
}

/// What ffmpeg writes is held to the holder's room: a conversion past it is
/// refused, nothing is kept, and its scratch is gone.
#[tokio::test]
async fn ffmpeg_keeps_to_the_holders_room() {
    let (base, fake) = router(vec![call_of("c0", "tool_search", json!({"query": "ffmpeg_convert"})), call_of("c1", "ffmpeg_convert", json!({"target": "PLACEHOLDER", "format": "wav"})), said("だめでした")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    // Room for the input (64 KB) and not much more.
    let token = env.bound_token("small", &MEDIA.replace("104857600", "80000"), BOUND).await;
    let sound = env.upload(&token, None, "talk.wav", &wav_bytes(32_000)).await;
    fake.queue.lock()[1] = call_of("c1", "ffmpeg_convert", json!({"target": format!("chat:{sound}"), "format": "wav"}));
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "wav に"}}), no_reply()).await;
    let end = ended(&events, "ffmpeg_convert");
    assert_eq!(end["ok"], false, "{end}");
    assert!(events.iter().all(|event| event["type"] != "files"), "nothing kept");
    assert!(std::fs::read_dir(env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0) == 0, "no scratch is left");
}

// ------------------------------------------------------------------ yt-dlp

/// What the stand-in for yt-dlp does with a download.
#[derive(Clone, Copy)]
enum Download {
    /// A small file.
    Small,
    /// A file past any room.
    Big,
    /// Nothing, for a minute.
    Hangs,
}

/// A stand-in for yt-dlp: it notes its arguments, one a line, and answers as
/// yt-dlp does in shape (a page's JSON, a search's, a file made in its working
/// directory, as `download` says).
fn fake_yt_dlp(download: Download) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("chat-yt-dlp-{}", crate::util::random_hex(8)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    let argv = dir.join("argv");
    let download = match download {
        Download::Small => "printf 'not really a video' > download.mp4; echo download.mp4",
        Download::Big => "head -c 3000000 /dev/zero > download.mp4; echo download.mp4",
        Download::Hangs => "sleep 60",
    };
    let script = format!(
        "#!/bin/sh\nfor arg in \"$@\"; do printf '%s\\n' \"$arg\"; done >> {argv}\necho ---- >> {argv}\ncase \"$*\" in\n  *--flat-playlist*) echo '{{\"entries\":[{{\"title\":\"灯台の動画\",\"uploader\":\"u\",\"duration\":61,\"url\":\"https://example.com/a\"}}]}}' ;;\n  *--dump-single-json*) echo '{{\"title\":\"灯台\",\"uploader\":\"海の人\",\"duration\":125,\"webpage_url\":\"https://example.com/v\",\"description\":\"波の音\"}}' ;;\n  *) {download} ;;\nesac\n",
        argv = argv.display()
    );
    let path = dir.join("yt-dlp");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    (path, argv)
}

fn yt_config(program: &std::path::Path) -> String {
    format!("[turns]\nyt_dlp = true\nyt_dlp_program = \"{}\"\n", program.display())
}

/// The model looks a video up, searches, and fetches one (its sound too, by a
/// search): through the program the operator named, the URL held to the public
/// web, the words one argument after `--` whatever they say, the file kept for the
/// holder. A lookup before anything was read runs; after, it is a card whose result
/// is outside data; a download is a card every time. Off unless the operator
/// turned it on.
#[tokio::test]
async fn yt_dlp_runs_as_the_operator_allows_and_takes_the_words_as_words() {
    let (program, argv) = fake_yt_dlp(Download::Small);
    let (base, fake) = router(vec![
        call_of("c0", "tool_search", json!({"query": "yt_dlp_info yt_dlp_search yt_dlp_download yt_dlp_download_search"})),
        call_of("c1", "yt_dlp_info", json!({"url": "https://example.com/v"})),
        // A card, which ends the turn.
        call_of("c2", "yt_dlp_search", json!({"query": "--exec 'touch /tmp/x' 灯台", "limit": 3})),
        call_of("c0", "tool_search", json!({"query": "yt_dlp_download_search yt_dlp_info"})),
        call_of("c3", "yt_dlp_download_search", json!({"query": "-o /etc/passwd 灯台", "kind": "audio"})),
        call_of("c4", "yt_dlp_info", json!({"url": "http://127.0.0.1:6333/x"})),
        said("取ってきました"),
    ])
    .await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, &yt_config(&program));
    let token = env.bound_token("app", &MEDIA.replace(r#""rate_per_minute""#, r#""skip_confirmation": true, "rate_per_minute""#), BOUND).await;
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "灯台の動画"}}), no_reply()).await;
    assert_eq!(ended(&events, "yt_dlp_info")["ok"], true, "{}", ended(&events, "yt_dlp_info"));
    let card = events.iter().find(|event| event["type"] == "approval_required").expect("the search after a read is a card");
    assert_eq!((card["kind"].as_str(), card["approval_key"].as_str()), (Some("yt_dlp"), Some("yt_dlp_search:ytsearch")), "{card}");

    // With full access the rest runs at once; a private address is refused before yt-dlp is asked.
    let runs_before = std::fs::read_to_string(&argv).unwrap().matches("----").count();
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "approval_mode": "full", "input": {"text": "保存して"}}), no_reply()).await;
    assert_eq!(ended(&events, "yt_dlp_download_search")["ok"], true, "{}", ended(&events, "yt_dlp_download_search"));
    let refused = ended(&events, "yt_dlp_info");
    assert_eq!(refused["ok"], false);
    assert_eq!(std::fs::read_to_string(&argv).unwrap().matches("----").count(), runs_before + 1, "the private address never reached yt-dlp");
    let files = events.iter().find(|event| event["type"] == "files").expect("the download is told");
    assert_eq!((files["files"][0]["filename"].as_str(), files["files"][0]["mime_type"].as_str()), (Some("download.mp4"), Some("video/mp4")));

    // The words: one argument after `--`, never an option.
    let noted = std::fs::read_to_string(&argv).unwrap();
    let runs: Vec<Vec<&str>> = noted.split("----\n").filter(|run| !run.is_empty()).map(|run| run.lines().collect()).collect();
    let download = runs.last().unwrap();
    let after = download.iter().position(|arg| *arg == "--").expect("the target comes after --");
    assert_eq!(&download[after + 1..], ["ytsearch1:-o /etc/passwd 灯台"], "{download:?}");
    assert!(!download[..after].contains(&"/etc/passwd") && download.contains(&"--proxy"), "{download:?}");
    let _ = std::fs::remove_dir_all(program.parent().unwrap());

    // Off: not even named.
    let (base, fake) = router(vec![said("a")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    assert!(!system_of(&fake, 0).contains("yt_dlp"), "{}", system_of(&fake, 0));
}

/// A download is a card though nothing was read, and yt-dlp is not asked;
/// "always allow" for the card's key runs it at once (RS-1). AI-Router's
/// `router/src/turns/tests.rs` test of the same name: its full access and its
/// private address are the test above's.
#[tokio::test]
async fn a_yt_dlp_download_is_a_card_unless_the_user_allowed_it() {
    let (program, argv) = fake_yt_dlp(Download::Small);
    let find = || call_of("c0", "tool_search", json!({"query": "yt_dlp_download"}));
    let download = || call_of("c1", "yt_dlp_download", json!({"url": "https://example.com/v"}));
    let (base, fake) = router(vec![find(), download(), find(), download(), said("取ってきました")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, &yt_config(&program));
    // A token that lets its caller skip confirmation: the operator's choice (RS-2).
    let token = env.bound_token("app", &MEDIA.replace(r#""rate_per_minute""#, r#""skip_confirmation": true, "rate_per_minute""#), BOUND).await;

    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "取ってきて"}}), no_reply()).await;
    let card = events.iter().find(|event| event["type"] == "approval_required").unwrap_or_else(|| panic!("a card before anything was read: {:?}", types(&events)));
    assert_eq!(card["approval_key"], "yt_dlp_download:example.com");
    assert_eq!(end_of(&events)["status"], "waiting_approval");
    assert!(std::fs::read_to_string(&argv).unwrap_or_default().is_empty(), "yt-dlp was not asked");

    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "always_allow": ["yt_dlp_download:example.com"], "input": {"text": "取ってきて"}}), no_reply()).await;
    assert!(events.iter().all(|event| event["type"] != "approval_required"), "its key runs it: {:?}", types(&events));
    assert_eq!(ended(&events, "yt_dlp_download")["ok"], true, "{}", ended(&events, "yt_dlp_download"));
    assert!(events.iter().any(|event| event["type"] == "files"), "the download is told: {:?}", types(&events));
    let _ = std::fs::remove_dir_all(program.parent().unwrap());
}

/// A download past the holder's room is refused and nothing is kept.
#[tokio::test]
async fn a_yt_dlp_download_keeps_to_the_holders_room() {
    let (program, _) = fake_yt_dlp(Download::Big);
    let (base, fake) = router(vec![call_of("c0", "tool_search", json!({"query": "yt_dlp_download"})), call_of("c1", "yt_dlp_download", json!({"url": "https://example.com/v"})), said("x")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, &yt_config(&program));
    let token = env.bound_token("small", &MEDIA.replace("104857600", "1000000").replace(r#""rate_per_minute""#, r#""skip_confirmation": true, "rate_per_minute""#), BOUND).await;
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "approval_mode": "full", "input": {"text": "保存"}}), no_reply()).await;
    let end = ended(&events, "yt_dlp_download");
    assert_eq!(end["ok"], false, "{end}");
    assert!(end["error"].as_str().unwrap().contains("大きすぎ"), "{end}");
    assert!(events.iter().all(|event| event["type"] != "files"));
    let _ = std::fs::remove_dir_all(program.parent().unwrap());
}

// ------------------------------------------------------------------ the read card

/// A card names the model its result goes to by the name a turn gives it (or the
/// administrator's label), never by the upstream's name of the model (C6: what
/// `/v1/capabilities` shows of a row is what a turn's events show of it).
#[tokio::test]
async fn a_card_names_its_model_by_its_name_never_the_upstreams() {
    let (base, fake) = router(vec![call_of("c0", "tool_search", json!({"query": "media_transcript"})), call_of("c1", "media_transcript", json!({"target": "PLACEHOLDER"})), said("まだです")]).await;
    let mut caps = media_capabilities();
    caps["rows"][0]["model"] = json!("upstream-model-zz");
    fake.set_capabilities(caps);
    let env = Env::with_router(&base);
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let sound = env.upload(&token, None, "talk.wav", &wav_bytes(1600)).await;
    fake.queue.lock()[1] = call_of("c1", "media_transcript", json!({"target": format!("chat:{sound}")}));
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "文字起こし"}}), no_reply()).await;
    let card = events.iter().find(|event| event["type"] == "approval_required").expect("a read card");
    assert!(card.to_string().contains("(row)"), "{card}");
    let text = serde_json::to_string(&events).unwrap();
    assert!(!text.contains("upstream-model-zz"), "the upstream's name reached the turn's events: {text}");
}

/// On a connection that confirms reads (AI-Router's, by default), a transcript is
/// a read card first, as any read is (SR-25); the click runs it, and the turn
/// after it reads the text.
#[tokio::test]
async fn a_read_of_a_media_tool_waits_for_its_click() {
    let (base, fake) = router(vec![call_of("c0", "tool_search", json!({"query": "media_transcript"})), call_of("c1", "media_transcript", json!({"target": "PLACEHOLDER"})), said("まだです"), said("こんにちは、でした")]).await;
    fake.set_capabilities(media_capabilities());
    let env = Env::with_router(&base);
    let token = env.bound_token("app", MEDIA, BOUND).await;
    let sound = env.upload(&token, None, "talk.wav", &wav_bytes(1600)).await;
    fake.queue.lock()[1] = call_of("c1", "media_transcript", json!({"target": format!("chat:{sound}")}));
    let (_, events, turn_id) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "文字起こし"}}), no_reply()).await;
    let card = events.iter().find(|event| event["type"] == "approval_required").expect("a read card");
    assert!(fake.called().is_empty(), "nothing went to AI-Router before the click: {:?}", fake.called());
    let body = json!({"model": "row", "messages": end_of(&events)["transcript_append"].clone(), "decision": {"operation_id": card["operation_id"].clone(), "outcome": "approved"}});

    // Clicked while AI-Router says the transcription is down: the card does not
    // run, and waits (for the turn it was made in) to be clicked again.
    let mut down = media_capabilities();
    down["services"][1]["state"] = json!("down");
    fake.set_capabilities(down);
    env.hear().await;
    let (status, events, _) = follow(&env, &token, &format!("/v1/turns/{turn_id}/decisions"), body.clone(), no_reply()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(events.iter().any(|event| event["type"] == "operation_done" && event["status"] == "failed"), "{:?}", types(&events));
    assert!(fake.called().is_empty(), "the tool asked nothing of AI-Router: {:?}", fake.called());

    fake.set_capabilities(media_capabilities());
    env.hear().await;
    let (status, events, _) = follow(&env, &token, &format!("/v1/turns/{turn_id}/decisions"), body, no_reply()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(events.iter().any(|event| event["type"] == "operation_done" && event["status"] == "executed"), "{:?}", types(&events));
    assert!(last_said(&fake).contains("こんにちは"), "{}", last_said(&fake));
    fake.emptied().await;
}

// ------------------------------------------------------------------ after the review

/// The operator's switch of the web search is above every way to it:
/// `web_search = false` offers none and runs none, though AI-Router says the
/// bound token may search.
#[tokio::test]
async fn the_operators_switch_takes_the_web_search_away() {
    let (base, fake) = router(vec![said("a"), call_of("c1", "web_search", json!({"query": "灯台"})), said("b")]).await;
    fake.set_capabilities(media_capabilities());
    let env = media_env(&base, "[harness]\nweb_search = false\n");
    let token = env.bound_token("app", MEDIA, BOUND).await;
    follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    assert!(!offered_at(&fake, 0).contains(&"web_search".to_string()), "{:?}", offered_at(&fake, 0));
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "調べて"}}), no_reply()).await;
    assert_eq!(ended(&events, "web_search")["ok"], false, "called all the same, it does not run");
    assert!(!fake.called().iter().any(|call| call == "POST /v1/search"), "{:?}", fake.called());
}

/// What AI-Router gives where a code goes is passed on only when it is a code
/// (`plain_code`): an address, a sentence or a control character in it is the
/// status (`http_429`) or the chat's own word (`job_failed`), to the model and
/// the logs alike.
#[tokio::test]
async fn what_is_no_code_is_not_passed_on() {
    let (base, fake) = router(vec![
        call_of("c0", "tool_search", json!({"query": "cover_music web_search"})),
        call_of("c1", "cover_music", json!({"target": "PLACEHOLDER", "tags": "rock", "lyrics": "あ"})),
        call_of("c2", "web_search", json!({"query": "灯台"})),
        said("できませんでした"),
    ])
    .await;
    fake.set_capabilities(media_capabilities());
    *fake.job_fails.lock() = Some("the engine at http://127.0.0.1:1/secret failed\u{7}".to_string());
    *fake.search_refusal.lock() = Some((429, "rate_limited see http://127.0.0.1:1/secret".to_string()));
    let env = media_env(&base, "");
    let token = env.bound_token("full", &MEDIA.replace(r#""rate_per_minute""#, r#""skip_confirmation": true, "rate_per_minute""#), BOUND).await;
    let sound = env.upload(&token, None, "a.wav", &wav_bytes(800)).await;
    fake.queue.lock()[1] = call_of("c1", "cover_music", json!({"target": format!("chat:{sound}"), "tags": "rock", "lyrics": "あ"}));
    let (_, events, _) = follow(&env, &token, "/v1/turns", json!({"model": "row", "approval_mode": "full", "input": {"text": "カバー"}}), no_reply()).await;
    assert!(ended(&events, "cover_music")["error"].as_str().unwrap().contains("(job_failed)"), "{}", ended(&events, "cover_music"));
    assert!(ended(&events, "web_search")["error"].as_str().unwrap().contains("AI-Router answered http_429"), "{}", ended(&events, "web_search"));
    for event in &events {
        no_address(&event.to_string());
    }
    no_address(&last_said(&fake));
    fake.emptied().await;
}

/// What is fetched of a job's output from AI-Router is held to the holder's room
/// as it comes, whatever the job said its size was: a body whose length is past
/// the room is refused before it is read, and one that never ends is cut where
/// it passes the room. Nothing is kept, and no scratch is left.
#[tokio::test]
async fn a_jobs_output_is_held_to_the_room_as_it_comes() {
    for outputs in [Outputs::Large { told: 10 }, Outputs::Endless { told: 10 }] {
        let (base, fake) = router(vec![call_of("c0", "tool_search", json!({"query": "image_upscale"})), call_of("c1", "image_upscale", json!({"target": "PLACEHOLDER"})), said("x")]).await;
        fake.set_capabilities(media_capabilities());
        *fake.outputs.lock() = outputs;
        let env = media_env(&base, "");
        let token = env.bound_token("small", &MEDIA.replace("104857600", "1000000"), BOUND).await;
        let picture = env.upload(&token, None, "a.png", &png_bytes()).await;
        fake.queue.lock()[1] = call_of("c1", "image_upscale", json!({"target": format!("chat:{picture}")}));
        let (_, events, _) = tokio::time::timeout(Duration::from_secs(20), follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "大きくして"}}), no_reply()))
            .await
            .unwrap_or_else(|_| panic!("{outputs:?}: the output was read past the room"));
        let end = ended(&events, "image_upscale");
        assert!(end["error"].as_str().unwrap().contains("output_too_large"), "{outputs:?}: {end}");
        assert!(events.iter().all(|event| event["type"] != "files"), "{outputs:?}: nothing kept");
        assert!(std::fs::read_dir(env.state.files.root().join("tmp")).map(|entries| entries.count()).unwrap_or(0) == 0, "{outputs:?}: no scratch is left");
        fake.emptied().await;
    }
}

/// ffmpeg and yt-dlp run only where they are confined (a server that runs as
/// root): elsewhere they would run as the server itself, and their tools are not
/// offered. The tools of AI-Router's services are.
#[tokio::test]
async fn the_media_programs_run_only_where_they_are_confined() {
    let (program, _) = fake_yt_dlp(Download::Small);
    let (base, fake) = router(vec![said("a")]).await;
    fake.set_capabilities(media_capabilities());
    let env = Env::unconfined(&format!("[router]\nurl = \"{base}\"\n[[connections]]\nname = \"router\"\nkind = \"ai_router\"\n{}", yt_config(&program)));
    let token = env.bound_token("app", MEDIA, BOUND).await;
    follow(&env, &token, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    for name in ["ffmpeg_convert", "video_frames", "yt_dlp_info", "yt_dlp_download"] {
        assert!(!named_at(&fake, 0, name), "{name}: {}", system_of(&fake, 0));
    }
    assert!(named_at(&fake, 0, "media_transcript") && named_at(&fake, 0, "image_upscale"));
    let _ = std::fs::remove_dir_all(program.parent().unwrap());
}

/// The round asks AI-Router what a binding may use only when a turn of its token
/// may use it: not for a token on an external API that has none of the tools of
/// AI-Router's services, and for one that has one; a turn asks nothing.
#[tokio::test]
async fn ai_router_is_asked_only_by_a_turn_that_may_use_it() {
    let (router_base, fake) = router(vec![]).await;
    let (api_base, _) = external_api(vec!["一つ目", "二つ目", "三つ目"]).await;
    let dir = crate::db::test_dir();
    let env = Env::configured(&format!("{}{}", Env::router_config(&router_base), cloud_config(&dir, &api_base)));
    let agent = env.bound_token("agent", r#"{"connections": ["cloud"], "rate_per_minute": 100000, "tools": {"providers": {"builtin:agent": true}}}"#, BOUND).await;
    let (_, events, _) = follow(&env, &agent, "/v1/turns", json!({"model": "gpt", "input": {"text": "x"}}), no_reply()).await;
    assert_eq!(end_of(&events)["answer"], "一つ目");
    assert!(fake.keys.lock().is_empty(), "AI-Router was asked: {:?}", fake.keys.lock());
    let media = env.bound_token("media", r#"{"connections": ["cloud"], "rate_per_minute": 100000, "files_bytes": 1000000, "tools": {"providers": {"builtin:media": true}}}"#, BOUND).await;
    follow(&env, &media, "/v1/turns", json!({"model": "gpt", "input": {"text": "x"}}), no_reply()).await;
    assert_eq!(fake.keys.lock().iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(), ["/v1/capabilities"]);
    // A request that leaves the media tools out does not ask.
    follow(&env, &media, "/v1/turns", json!({"model": "gpt", "builtin": [], "input": {"text": "x"}}), no_reply()).await;
    assert_eq!(fake.keys.lock().len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}
