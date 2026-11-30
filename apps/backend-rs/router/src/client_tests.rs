//! The typed client (`ai-router-client`) against the real router: the router's
//! own `api::router` served on a port, the client calling it over HTTP, and the
//! engines behind it made in the tests. What a call answers is read into the
//! client's types here, so a route whose answer changes shape fails this
//! before it fails an app.

use crate::liveness::Reach;
use crate::testing::{Env, Worker, WIDE_FILES};
use ai_router_client::jobs::{JobEvent, JobInput, JobKind, JobRequest, JobState};
use ai_router_client::search::{SearchAnswer, SearchInfobox, SearchInstantAnswer, SearchRequest, SearchResult};
use ai_router_client::services::{GeneratedImage, ImageRequest, SpeechRequest, Upload};
use ai_router_client::windows::{Demand, Renew, WindowWork};
use ai_router_client::{CallOptions, LeaseClass, RouterClient, ServiceKind};
use axum::extract::State as AxumState;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use ai_router_core::ai_service_client::mock::{png_bytes, wav_bytes, Behavior, MockEngine};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// The router of `env`, served; the client that calls it with `token`.
async fn serve(env: &Env, token: &str) -> RouterClient {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = env.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let clients = ai_router_core::http::Clients::new().unwrap();
    RouterClient::of(&clients.ai, &format!("http://{address}/"), token).expect("an address and a token")
}

/// An embedding service (`/v1/embeddings` and `/api/ai/status`): a text's vector says which it is.
async fn embedding_server(calls: Arc<Mutex<Vec<usize>>>) -> String {
    async fn embeddings(AxumState(calls): AxumState<Arc<Mutex<Vec<usize>>>>, Json(body): Json<Value>) -> impl IntoResponse {
        let texts = body["input"].as_array().unwrap();
        calls.lock().push(texts.len());
        let data: Vec<Value> = texts
            .iter()
            .enumerate()
            .map(|(index, text)| json!({"object": "embedding", "index": index, "embedding": [text.as_str().unwrap().len() as f32, 0.5, -0.25]}))
            .collect();
        Json(json!({"object": "list", "data": data, "usage": {"prompt_tokens": texts.len(), "total_tokens": texts.len()}}))
    }
    let app = axum::Router::new()
        .route("/v1/embeddings", post(embeddings))
        .route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": false})) }))
        .with_state(calls);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

/// A chat completions server that says `hello` and then stops.
async fn chat_server() -> String {
    let app = axum::Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            let body = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({"choices": [{"delta": {"content": ""}}]}),
                json!({"choices": [{"delta": {"content": "hello"}}]})
            );
            ([("Content-Type", "text/event-stream")], body)
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}/v1")
}

struct Rig {
    env: Env,
    worker: Worker,
    engine: MockEngine,
    embedded: Arc<Mutex<Vec<usize>>>,
}

async fn rig() -> Rig {
    let worker = Worker::start().await;
    let engine = MockEngine::start().await;
    let embedded = Arc::new(Mutex::new(Vec::new()));
    let embedding = embedding_server(embedded.clone()).await;
    let chat = chat_server().await;
    let env = Env::new(json!([
        {"service": "whisper", "url": worker.url, "id": "whisper", "group": "g1"},
        {"service": "yomitoku", "url": worker.url, "id": "ocr", "group": "g1"},
        {"service": "face", "url": worker.url, "id": "faces", "group": "g1"},
        {"service": "clip", "url": worker.url, "id": "clip", "group": "g1"},
        {"service": "kokoro", "url": engine.url, "id": "voice", "group": "g2"},
        {"service": "separator", "url": engine.url, "id": "sep", "group": "g2"},
        {"service": "image-gen", "url": engine.url, "id": "paint", "group": "g2"},
        {"service": "embedding", "url": embedding, "id": "bge", "model": "bge-m3", "group": "g3"},
        {"service": "openai", "url": chat, "id": "chat", "model": "m", "group": "g4"}
    ]));
    engine.set(Behavior { polls_to_finish: 1, ..Behavior::default() });
    Rig { env, worker, engine, embedded }
}

const POLICY: &str = r#"{"models": ["*"], "services": ["llm", "embedding", "whisper", "ocr", "faces", "clip", "tts", "separation", "image-gen"], "max_class": "interactive", "concurrency": {"interactive": 50, "user_job": 50, "batch": 50}, "rate_per_minute": 100000, "jobs": true, "memo": true}"#;

/// What the token can use is read as the router writes it, and follows the
/// round of the liveness; a token the router does not know is told apart from a router that is away.
#[tokio::test]
async fn the_capabilities_are_read_and_follow_what_the_router_found() {
    let r = rig().await;
    let token = r.env.token("app", POLICY);
    let client = serve(&r.env, &token).await;
    r.env.found("yomitoku", &r.worker.url, Reach::Up);
    r.env.found("whisper", &r.worker.url, Reach::Down);

    let answer = client.capabilities().await.unwrap();
    assert_eq!(answer.token.name, "app");
    assert!(answer.offers(ServiceKind::Ocr) && answer.answers(ServiceKind::Ocr));
    // Whisper and OCR are the same server here: the round found it by service and url.
    assert!(answer.offers(ServiceKind::Whisper) && !answer.answers(ServiceKind::Whisper), "offered, and found down");
    assert!(!answer.offers(ServiceKind::Music) && !answer.offers(ServiceKind::Upscale), "kinds the policy does not list are not the token's");
    assert!(answer.offered().any(|kind| kind == ServiceKind::Embedding));
    assert!(answer.has_engine("kokoro") && answer.engine_answers("kokoro") && !answer.engine_answers("whisper"));
    assert_eq!(answer.rows_of(ServiceKind::Llm).next().map(|row| row.model.as_deref()), Some(Some("m")));
    assert_eq!(answer.token.classes, [LeaseClass::Interactive, LeaseClass::UserJob, LeaseClass::Batch]);
    assert_eq!(answer.token.concurrency.batch, 50);

    // The same router, a narrower token: the answer is cut to it.
    let narrow = r.env.token("narrow", r#"{"models": ["*"], "services": ["ocr"]}"#);
    let narrow = serve(&r.env, &narrow).await.capabilities().await.unwrap();
    assert_eq!(narrow.offered().collect::<Vec<_>>(), [ServiceKind::Ocr]);

    // A token the router does not know is a 401, and an address nothing answers at is not.
    let clients = ai_router_core::http::Clients::new().unwrap();
    let url = serve(&r.env, &token).await.base_url().to_string();
    let wrong = RouterClient::of(&clients.ai, &url, "air_not_a_token").unwrap().capabilities().await.unwrap_err();
    assert!(wrong.is_invalid_token() && !wrong.is_unreachable() && !wrong.is_temporary(), "{wrong}");
    assert_eq!(wrong.code(), Some("invalid_token"));
    let away = RouterClient::of(&clients.ai, "http://127.0.0.1:9", &token).unwrap().capabilities().await.unwrap_err();
    assert!(away.is_unreachable() && away.is_temporary(), "{away}");
    assert!(!away.to_string().contains("127.0.0.1"), "the address is not in the message: {away}");
}

/// A window is asked for with the demand, renewed, and given back; one that is
/// gone says so by `None`, not by an error.
/// What the engines can do is read as the router writes it: the models and voices of
/// the rows that answered, the bounds of a picture; a kind the token lacks has no entry.
#[tokio::test]
async fn what_the_engines_can_do_is_read_in_the_clients_types() {
    let r = rig().await;
    let token = r.env.token("app", POLICY);
    let client = serve(&r.env, &token).await;
    let before = client.engines().await.unwrap();
    assert!(before.checked_at.is_none() && before.separation.as_ref().is_some_and(|separation| separation.models.is_empty()), "nothing was asked yet: a kind the token has is there, empty");

    r.env.learn().await;
    let answer = client.engines().await.unwrap();
    assert!(answer.checked_at.is_some());
    assert_eq!(answer.separation.unwrap().models.iter().map(|model| model.id.as_str()).collect::<Vec<_>>(), ["two-stems"], "the engine's first, until the admin lists more");
    let speech = answer.tts.unwrap();
    assert_eq!((speech.about.map(|about| about.engine), speech.voices.len()), (Some("mock".to_string()), 2));
    assert!(answer.image_gen.is_some_and(|image| image.max_side >= 64 && image.max_count >= 1));
    assert!(answer.music.is_none() && answer.upscale.is_none(), "kinds the policy does not list have no entry");

    let narrow = r.env.token("narrow", r#"{"models": ["*"], "services": ["tts"]}"#);
    let narrow = serve(&r.env, &narrow).await.engines().await.unwrap();
    assert!(narrow.tts.is_some() && narrow.separation.is_none() && narrow.image_gen.is_none());
}

#[tokio::test]
async fn a_window_is_opened_renewed_and_given_back() {
    let r = rig().await;
    let token = r.env.token("app", POLICY);
    let client = serve(&r.env, &token).await;
    let demand = Demand { pending: 40, oldest_age_seconds: 120 };
    let window = client.open_window(&WindowWork::Row("ocr".to_string()), demand, Duration::from_secs(1)).await.unwrap().expect("a window for a free row");
    assert_eq!(window.row, "ocr");
    assert!(window.max_in_flight >= 1 && window.lease_seconds > 0);

    let renewal = client.renew_window(&window.window_id, Some(Demand { pending: 30, oldest_age_seconds: 130 })).await.unwrap().expect("the window is there");
    assert_eq!(renewal.state, Renew::Ok);
    assert_eq!(client.renew_window(&window.window_id, None).await.unwrap().map(|renewal| renewal.state), Some(Renew::Ok), "a renewal without a demand");

    // A call under it is a batch call; without one the router asks for a window.
    let held = CallOptions::in_window(&window.window_id);
    let read = client.ocr(Upload::bytes("a.png", png_bytes(8, 8)), "auto", Some("ocr"), &held).await.unwrap();
    assert!(read["text"].as_str().unwrap().contains("bytes of text"), "{read}");
    let refused = client.ocr(Upload::bytes("a.png", png_bytes(8, 8)), "auto", Some("ocr"), &CallOptions::class(LeaseClass::Batch)).await.unwrap_err();
    assert_eq!((refused.status(), refused.code()), (Some(429), Some("window_required")));
    assert!(refused.is_temporary());
    match refused {
        ai_router_client::Error::Status { retry_after_seconds, .. } => assert_eq!(retry_after_seconds, Some(5)),
        other => panic!("{other}"),
    }

    client.close_window(&window.window_id).await.unwrap();
    assert!(client.renew_window(&window.window_id, None).await.unwrap().is_none(), "a window given back is gone");
    client.close_window(&window.window_id).await.unwrap();

    // A row that is not the token's is not found.
    let missing = client.open_window(&WindowWork::Model("nothing".to_string()), demand, Duration::ZERO).await.unwrap_err();
    assert_eq!(missing.code(), Some("model_not_found"));
}

/// The vectors come back in order as the numbers the server made, with the model
/// the row names; a batch call is refused without a window and goes through with one.
#[tokio::test]
async fn texts_are_embedded_in_order_under_the_class_or_a_window() {
    let r = rig().await;
    let token = r.env.token("app", POLICY);
    let client = serve(&r.env, &token).await;
    let texts: Vec<String> = ["a", "bb", "ccc"].iter().map(|text| text.to_string()).collect();
    let embedded = client.embed("bge", &texts, &CallOptions::class(LeaseClass::Interactive)).await.unwrap();
    assert_eq!(embedded.model, "bge-m3");
    assert_eq!(embedded.vectors, vec![vec![1.0, 0.5, -0.25], vec![2.0, 0.5, -0.25], vec![3.0, 0.5, -0.25]]);
    assert_eq!(embedded.prompt_tokens, 3);
    assert_eq!(*r.embedded.lock(), [3]);

    let many: Vec<String> = (0..40).map(|number| number.to_string()).collect();
    assert_eq!(client.embed("bge", &many, &CallOptions::default()).await.unwrap().vectors.len(), 40);
    assert_eq!(*r.embedded.lock(), [3, 16, 16, 8], "the router sends sixteen at a time");

    let refused = client.embed("bge-m3", &texts, &CallOptions::class(LeaseClass::Batch)).await.unwrap_err();
    assert_eq!(refused.code(), Some("window_required"));
    let window = client.open_window(&WindowWork::Row("bge".to_string()), Demand { pending: 3, oldest_age_seconds: 0 }, Duration::from_secs(1)).await.unwrap().unwrap();
    let under = client.embed("bge-m3", &texts, &CallOptions::in_window(&window.window_id)).await.unwrap();
    assert_eq!(under.vectors.len(), 3, "a row is named by its model's name too");
    assert_eq!(client.embed("nothing", &texts, &CallOptions::default()).await.unwrap_err().code(), Some("model_not_found"));
}

/// Transcription, speech, pictures, OCR, faces and CLIP, each read into the type the client gives it.
#[tokio::test]
async fn the_ai_services_answer_in_the_clients_types() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let client = serve(&r.env, &token).await;
    let options = CallOptions::default();

    // A recording by its bytes.
    let sound = wav_bytes(16_000);
    let said = client.transcribe(Upload::bytes("talk.wav", sound.clone()), Some("whisper"), &options).await.unwrap();
    assert_eq!((said.text.as_str(), said.language.as_deref()), ("こんにちは 世界", Some("ja")));
    assert_eq!(said.segments.len(), 2);
    assert_eq!((said.segments[1].id, said.segments[1].start, said.segments[1].end, said.segments[1].text.as_str()), (1, 1.5, 3725.25, "世界"));

    // A reading aloud.
    let spoken = client.speech(&SpeechRequest { voice: Some("af_heart"), speed: Some(1.25), ..SpeechRequest::new("hello") }, &options).await.unwrap();
    assert_eq!(&spoken[..4], b"RIFF");
    assert_eq!(r.engine.last_body("speech").unwrap()["speed"].as_f64(), Some(1.25));

    // Pictures: made, and read.
    let painted = client.generate_images(&ImageRequest { size: Some((64, 64)), ..ImageRequest::new("a cat") }, &options).await.unwrap();
    assert!(matches!(&painted[..], [GeneratedImage::Png(bytes)] if bytes.starts_with(&[0x89, b'P', b'N', b'G'])), "{painted:?}");

    let picture = png_bytes(8, 8);
    let read = client.ocr(Upload::bytes("a.png", picture.clone()), "cpu", None, &options).await.unwrap();
    assert_eq!(read["coordinate_space"], "normalized");
    assert_eq!(r.worker.seen.devices.lock().last().map(String::as_str), Some("cpu"));
    let faces: Vec<Value> = client.faces(vec![Upload::bytes("b.png", picture.clone()), Upload::bytes("a.png", picture.clone()), Upload::bytes("c.png", picture.clone())], &[Some(5_000), None, Some(0)], &options).await.unwrap();
    assert_eq!(faces.len(), 3);
    assert_eq!(faces[2]["faces"][0]["index"], 2);
    // The moments follow the pictures to the worker in the order they were given.
    assert_eq!(r.worker.seen.options.lock().last().unwrap()["frame_ms"], json!([5000, null, 0]));
    let vectors: Vec<Value> = client.clip_images(vec![Upload::bytes("a.png", picture)], &[], true, &options).await.unwrap();
    assert_eq!(vectors[0]["embedding"], json!([0.0, 0.5]));
    assert_eq!(r.worker.seen.options.lock().last().unwrap()["include_perceptual_hash"], true);
    let texts = client.clip_text(&["cat".to_string(), "dog food".to_string()], None, &options).await.unwrap();
    assert_eq!((texts.model.as_deref(), texts.vectors.len()), (Some("clip-fake"), 2));
    assert_eq!(texts.vectors[1].as_deref(), Some(&[8.0, 1.0][..]));
}

/// A job is asked for with its file in the request, and the client reads the answer as it comes: the
/// progress, each file as a stream (the Japanese name whole), the warnings and the end.
#[tokio::test]
async fn a_job_is_run_and_its_stream_read() {
    use futures::StreamExt;
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let client = serve(&r.env, &token).await;
    let sound = wav_bytes(24_000);
    let request = JobRequest { model: Some("sep".to_string()), class: Some(LeaseClass::UserJob), ..JobRequest::new(JobKind::Separation) };
    let mut stream = client.job(&request, vec![JobInput::input("歌.wav", "audio/wav", sound.clone())]);
    let (mut states, mut files, mut ended) = (Vec::new(), Vec::new(), None);
    while let Some(event) = stream.next().await {
        match event.unwrap() {
            JobEvent::Progress { state, .. } => states.push(state),
            JobEvent::Heartbeat | JobEvent::Warning { .. } => {}
            JobEvent::Output { name, filename, content_type, meta, mut body } => {
                let mut bytes = Vec::new();
                while let Some(piece) = body.next().await {
                    bytes.extend_from_slice(&piece.unwrap());
                }
                assert_eq!(meta["bytes"].as_u64(), Some(bytes.len() as u64));
                files.push((name, filename, content_type, bytes.len()));
            }
            JobEvent::Done => ended = Some("done".to_string()),
            JobEvent::Failed { code, .. } => ended = Some(code),
        }
    }
    assert_eq!(ended.as_deref(), Some("done"));
    assert_eq!(states.first(), Some(&JobState::Queued));
    assert!(states.contains(&JobState::Running));
    assert_eq!(files.iter().map(|file| file.0.as_str()).collect::<Vec<_>>(), ["vocals.wav", "instrumental.wav"]);
    assert!(files.iter().all(|file| file.2 == "audio/wav" && file.3 > 44));

    // What the router refuses before it starts is the first item, and the stream ends.
    let mut refused = client.job(&JobRequest { model: Some("sep".to_string()), ..JobRequest::new(JobKind::Separation) }, Vec::new());
    let error = refused.next().await.unwrap().unwrap_err();
    assert_eq!((error.status(), error.code()), (Some(400), Some("input_missing")));
    assert!(refused.next().await.is_none());

    // A caller that stops reading ends the job: its engine's job is let go.
    r.engine.set(Behavior { polls_to_finish: 100_000, ..Behavior::default() });
    let mut stream = client.job(&request, vec![JobInput::input("song.wav", "audio/wav", sound)]);
    while !matches!(stream.next().await, Some(Ok(JobEvent::Progress { state: JobState::Running, .. }))) {}
    for _ in 0..1000 {
        if r.engine.jobs() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(r.engine.jobs(), 1);
    drop(stream);
    for _ in 0..1000 {
        if r.engine.jobs() == 0 && r.env.state.jobs.running() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!((r.engine.jobs(), r.env.state.jobs.running()), (0, 0));
}

/// A router that stops in the middle of a job is a failed job, `router_restarted`: the stream ends with no
/// `done`, and a file that was cut says so.
#[tokio::test]
async fn a_stream_that_ends_before_the_job_is_a_failed_job() {
    use futures::StreamExt;
    async fn cut() -> impl IntoResponse {
        let body = "--B\r\nContent-Type: application/json\r\n\r\n{\"type\":\"progress\",\"state\":\"running\"}\r\n--B\r\nContent-Type: audio/wav\r\nContent-Disposition: attachment; name=\"a.wav\"; filename=\"a.wav\"\r\nX-AI-Output-Meta: {\"name\":\"a.wav\"}\r\n\r\nRIFFpartial";
        ([("Content-Type", "multipart/mixed; boundary=B")], body)
    }
    let app = axum::Router::new().route("/v1/jobs", post(cut));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let clients = ai_router_core::http::Clients::new().unwrap();
    let client = RouterClient::of(&clients.ai, &format!("http://{address}"), "token").unwrap();
    let mut stream = client.job(&JobRequest::new(JobKind::Music), Vec::new());
    let mut last = None;
    while let Some(event) = stream.next().await {
        match event.unwrap() {
            JobEvent::Output { mut body, .. } => {
                let mut pieces = Vec::new();
                while let Some(piece) = body.next().await {
                    pieces.push(piece);
                }
                assert!(pieces.last().is_some_and(|piece| piece.is_err()), "the file that was cut ends with an error");
            }
            other => last = Some(other),
        }
    }
    assert!(matches!(&last, Some(JobEvent::Failed { code, .. }) if code == "router_restarted"), "{last:?}");
}

/// A reading is handed over as the router makes it (`speech_stream`): the sound of a wrapper's row in its
/// pieces, with the length of the WAV open; and a transcription as it is heard (`transcribe_stream`): the words,
/// then the whole transcript with its times.
#[tokio::test]
async fn a_reading_and_a_transcription_are_streamed_to_the_client() {
    use ai_router_core::ai_service_client::mock_tts_wrapper::MockTtsWrapper;
    use ai_router_client::services::TranscriptEvent;
    use futures::StreamExt;

    // The sound of a wrapper's row.
    let tts = MockTtsWrapper::start().await;
    let env = Env::new(json!([{"service": "tts-wrapper", "url": tts.url, "id": "voices", "group": "g1"}]));
    let token = env.token("app", WIDE_FILES);
    let client = serve(&env, &token).await;
    let options = CallOptions::default();
    let long = "こんにちは。".repeat(400);
    let request = SpeechRequest { model: Some("voices"), voice: Some("voicevox.3"), ..SpeechRequest::new(&long) };
    let (content_type, mut pieces) = client.speech_stream(&request, &options).await.unwrap();
    assert_eq!(content_type, "audio/wav");
    let (mut sound, mut count) = (Vec::new(), 0);
    while let Some(piece) = pieces.next().await {
        sound.extend_from_slice(&piece.unwrap());
        count += 1;
    }
    assert!(sound.starts_with(b"RIFF") && u32::from_le_bytes(sound[4..8].try_into().unwrap()) == u32::MAX, "a WAV whose length is open");
    assert!(count >= 2, "the sound came in pieces, not whole: {count}");
    // What the router refuses before it starts is the `Err`.
    let refused = client.speech_stream(&SpeechRequest { model: Some("nowhere"), ..SpeechRequest::new("a") }, &options).await.err().unwrap();
    assert_eq!(refused.code(), Some("model_not_found"));

    // The words of a recording as they are heard, then the whole.
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let client = serve(&r.env, &token).await;
    let mut events = client.transcribe_stream(Upload::bytes("talk.wav", wav_bytes(16_000)), Some("whisper"), &options);
    let (mut words, mut done) = (Vec::new(), None);
    while let Some(event) = events.next().await {
        match event.unwrap() {
            TranscriptEvent::Delta(text) => words.push(text),
            TranscriptEvent::Done(whole) => done = Some(whole),
        }
    }
    assert_eq!(words, ["こんにちは", "世界"]);
    let whole = done.expect("the whole transcript comes last");
    assert_eq!((whole.text.as_str(), whole.language.as_deref(), whole.segments.len()), ("こんにちは 世界", Some("ja"), 2));
    // A recording that is not one is the first item, an `Err`.
    let mut refused = client.transcribe_stream(Upload::bytes("x.txt", b"words".to_vec()), None, &options);
    assert_eq!(refused.next().await.unwrap().unwrap_err().code(), Some("unsupported_media"));
}

/// The web search, read into the client's types: the request the client writes is the one
/// the router reads, and its answers and refusals come back as such. `search` gives the
/// results, `search_answer` them and what SearXNG says besides.
#[tokio::test]
async fn a_search_is_asked_and_its_results_read() {
    let searxng = axum::Router::new()
        .route(
            "/search",
            get(|axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>| async move {
                let found = json!([{"title": "Rust", "url": "https://www.rust-lang.org/learn", "content": "The book", "engine": "google"},
                                   {"title": "Other", "url": "https://other.example.org/", "content": "else", "engine": "bing"}]);
                Json(json!({"query": query["q"], "results": found,
                            "answers": [{"answer": "A language", "url": "https://www.rust-lang.org/", "template": "answer/legacy.html", "engine": "duckduckgo"}],
                            "infoboxes": [{"infobox": "Rust", "id": "https://www.rust-lang.org/", "content": "Fast, reliable", "title": "", "url": null}],
                            "suggestions": ["rust book"], "corrections": []}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, searxng).await.unwrap() });
    let search = crate::search::Search::of(&crate::config::SearchConfig { searxng_url: Some(url), ..Default::default() }, ai_router_core::http::Clients::new().unwrap().support);
    let env = Env::configured(json!([]), move |serving| serving.search = search);
    let client = serve(&env, &env.token("app", r#"{"services": ["search"]}"#)).await;
    let mut request = SearchRequest::new("rust");
    request.allowed_domains = Some(vec!["rust-lang.org".to_string()]);
    let results = client.search(&request, &CallOptions::default()).await.unwrap();
    let rust = SearchResult { title: "Rust".to_string(), url: "https://www.rust-lang.org/learn".to_string(), snippet: "The book".to_string(), engine: "google".to_string(), ..Default::default() };
    assert_eq!(results, std::slice::from_ref(&rust));
    let answer = client.search_answer(&request, &CallOptions::default()).await.unwrap();
    assert_eq!(
        answer,
        SearchAnswer {
            results: vec![rust],
            answers: vec![SearchInstantAnswer { text: "A language".to_string(), url: Some("https://www.rust-lang.org/".to_string()) }],
            infoboxes: vec![SearchInfobox { title: "Rust".to_string(), content: "Fast, reliable".to_string(), url: Some("https://www.rust-lang.org/".to_string()) }],
            suggestions: vec!["rust book".to_string()],
        }
    );
    request.blocked_domains = Some(vec!["example.org".to_string()]);
    assert_eq!(client.search(&request, &CallOptions::default()).await.unwrap_err().code(), Some("conflicting_domains"));
    assert_eq!(client.search(&SearchRequest::new("rust"), &CallOptions::in_window("win_1")).await.unwrap_err().code(), Some("window_not_supported"));

    let bare = Env::new(json!([]));
    let client = serve(&bare, &bare.token("app", r#"{"services": ["search"]}"#)).await;
    assert_eq!(client.search(&SearchRequest::new("rust"), &CallOptions::default()).await.unwrap_err().code(), Some("not_configured"));
    assert_eq!(client.search_answer(&SearchRequest::new("rust"), &CallOptions::default()).await.unwrap_err().code(), Some("not_configured"));
    assert!(!client.capabilities().await.unwrap().offers(ServiceKind::Search), "a machine without a SearXNG offers no search");
}

/// The compatible API's extensions, spelled in one place
/// (`ai_router_client::extensions`, which the router reads too: the guard
/// `the_router_spells_no_extension_of_its_own`): what a caller asks in the
/// client's spellings is what the router does, and what the router says back is
/// read in them. What this shows is the behavior (the class
/// said, the row a bundle keeps to itself, the wait told in the stream), not the spelling
/// (chat-product-split-l2a-2026-11-08.md, chat-product-split-l2c-2026-11-08.md).
#[tokio::test]
async fn the_extensions_are_asked_and_read_in_the_clients_spellings() {
    use ai_router_client::extensions::{self, Extensions, Wait, WaitStage};
    let (first, second, third) = (chat_server().await, chat_server().await, chat_server().await);
    let env = Env::configured(
        json!([
            {"service": "openai", "url": first, "id": "a", "model": "m", "group": "g1"},
            {"service": "openai", "url": second, "id": "b", "model": "m", "group": "g2"},
            {"service": "openai", "url": third, "id": "c", "model": "m", "group": "g3"}
        ]),
        |serving| serving.slot_notice = Duration::from_millis(50),
    );
    let table = crate::endpoints::load(&env.db).unwrap();
    crate::bundles::replace(&env.db, &crate::bundles::parse(&json!([{"id": "pair", "members": ["a", "b"]}]).to_string(), &table).unwrap()).unwrap();
    let token = env.token("app", POLICY);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1/messages", listener.local_addr().unwrap());
    let app = env.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = reqwest::Client::new();
    let ask = |model: &str, asked: Extensions| {
        http.post(&url).bearer_auth(&token).headers(asked.headers()).json(&json!({"model": model, "max_tokens": 64, "messages": [{"role": "user", "content": "hi"}], "stream": true}))
    };

    // The class a caller asks for, and the head that says it: not the row, which a bundle keeps to itself.
    let answer = ask("pair", Extensions { class: Some(LeaseClass::UserJob), wait_events: false }).send().await.unwrap();
    assert_eq!(answer.status(), 200);
    assert_eq!(extensions::answered_row(answer.headers()), None, "a bundle is one model: its row is not told");
    assert_eq!(answer.headers()[extensions::CLASS], extensions::class_name(LeaseClass::UserJob));
    answer.text().await.unwrap();

    // The wait for a slot, told in the stream when asked.
    let row = ai_router_core::config::llm_models(&table).into_iter().find(|row| row.id == "c").unwrap();
    let held = env.state.serving.slots.acquire(&row, "someone", Duration::from_secs(5)).await.unwrap();
    let waiting = tokio::spawn(ask("c", Extensions { wait_events: true, ..Default::default() }).send());
    let started = std::time::Instant::now();
    while env.state.serving.slots.waiting(&row) == 0 {
        assert!(started.elapsed() < Duration::from_secs(10), "the request did not wait");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(held);
    let text = waiting.await.unwrap().unwrap().text().await.unwrap();
    let told: Vec<Wait> = text.lines().filter_map(|line| line.strip_prefix("data:")).filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok()).filter_map(|event| Wait::of(&event)).filter(|wait| wait.stage == WaitStage::Slot).collect();
    assert_eq!((told.first(), told.last()), (Some(&Wait { stage: WaitStage::Slot, ahead: 0, done: false }), Some(&Wait { stage: WaitStage::Slot, ahead: 0, done: true })), "{text}");
    assert!(text.contains(&format!("event: {}", extensions::WAIT_EVENT)), "{text}");
}

/// The accents and the voices' faces through the client (sskrc/ai-router#23): a text's accent phrases read into
/// the contract's types, edited and read aloud; the silences of a plain reading; a voice's icon, portrait and
/// terms; an id that is not one is not sent.
#[tokio::test]
async fn the_accents_and_the_voices_faces_are_read_by_the_client() {
    use ai_router_client::services::AccentSpeechRequest;
    use ai_router_core::ai_service_client::mock_tts_wrapper::{png_of, MockTtsWrapper};

    let tts = MockTtsWrapper::start().await;
    let env = Env::new(json!([{"service": "tts-wrapper", "url": tts.url, "id": "voices", "group": "g1"}]));
    let token = env.token("app", WIDE_FILES);
    let client = serve(&env, &token).await;
    let options = CallOptions::default();

    let read = client.accent_phrases("田中太郎", Some("voicevox.11"), None, &options).await.unwrap();
    assert_eq!((read.voice.as_str(), read.kana.as_str(), read.warnings.len()), ("voicevox.11", "タナカ'タロー", 0));
    assert_eq!(read.accent_phrases[0].moras[0].pitch, Some(5.11));
    let mut edited = read.accent_phrases.clone();
    edited[0].accent = 1;
    edited[0].moras[1].pitch = Some(6.5);
    let request = AccentSpeechRequest { voice: Some("voicevox.11"), speed: Some(1.2), post_phoneme_length: Some(0.4), ..AccentSpeechRequest::new(&edited) };
    let sound = client.speech_of_accent_phrases(&request, &options).await.unwrap();
    assert!(sound.starts_with(b"RIFF"));
    let query = tts.last_body("/raw/voicevox/synthesis").unwrap();
    assert_eq!((query["accent_phrases"][0]["accent"].as_u64(), query["accent_phrases"][0]["moras"][1]["pitch"].as_f64(), query["postPhonemeLength"].as_f64()), (Some(1), Some(6.5), Some(0.4)));

    let plain = SpeechRequest { voice: Some("voicevox.3"), pre_phoneme_length: Some(0.0), ..SpeechRequest::new("こんにちは") };
    client.speech(&plain, &options).await.unwrap();
    assert_eq!(tts.last_tts().unwrap()["pre_phoneme_length"], json!(0.0));

    assert_eq!(client.voice_icon("voicevox.12", &options).await.unwrap(), png_of("icon 12"));
    assert_eq!(client.voice_portrait("voicevox.12", &options).await.unwrap(), png_of("portrait uuid-1"));
    let policy = client.voice_policy("coeiroink.140", &options).await.unwrap();
    assert_eq!((policy.voice.as_str(), policy.license.as_deref()), ("coeiroink.140", Some("CC BY 4.0")));
    assert_eq!(client.voice_icon("voicevox.3000", &options).await.unwrap_err().code(), Some("unknown_voice"));
    let before = tts.seen().len();
    assert!(client.voice_icon("../admin", &options).await.is_err());
    assert_eq!(tts.seen().len(), before);
    let refused = client.accent_phrases("", Some("voicevox.1"), None, &options).await.unwrap_err();
    assert_eq!(refused.code(), Some("invalid_input"));
}
