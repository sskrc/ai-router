//! The typed client (`ai-router-client`) against the real router: the router's
//! own `api::router` served on a port, the client calling it over HTTP, and the
//! engines behind it made in the tests. What a call answers is read into the
//! client's types here, so a route whose answer changes shape fails this
//! before it fails an app.

use crate::liveness::Reach;
use crate::testing::{Env, Worker, WIDE_FILES};
use ai_router_client::files::StoredFile;
use ai_router_client::jobs::{JobKind, JobRequest, JobState};
use ai_router_client::search::{SearchAnswer, SearchInfobox, SearchInstantAnswer, SearchRequest, SearchResult};
use ai_router_client::services::{GeneratedImage, ImageRequest, SpeechRequest, Upload};
use ai_router_client::session_tokens::SessionTokenRequest;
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
    let clients = ai_router_core::http::Clients::new(None).unwrap();
    RouterClient::of(&clients.ai, &format!("http://{address}/"), token).expect("an address and a token")
}

/// An embedding server (llama-server's `/v1/embeddings` and `/health`): a text's vector says which it is.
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
        .route("/health", get(|| async { Json(json!({"status": "ok"})) }))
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

const POLICY: &str = r#"{"models": ["*"], "services": ["llm", "embedding", "whisper", "ocr", "faces", "clip", "tts", "separation", "image-gen"], "max_class": "interactive", "concurrency": {"interactive": 50, "user_job": 50, "batch": 50}, "rate_per_minute": 100000, "files_bytes": 104857600, "files_ttl_seconds": 3600, "tools": {"providers": {"builtin:agent": true}}}"#;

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
    let clients = ai_router_core::http::Clients::new(None).unwrap();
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

/// A file is kept, listed, read back and removed, and the bytes are the ones sent.
#[tokio::test]
async fn a_file_is_kept_listed_read_and_removed() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let client = serve(&r.env, &token).await;
    let sound = wav_bytes(16_000);
    let kept: StoredFile = client.upload_file("talk.wav", sound.clone()).await.unwrap();
    assert!(kept.id.starts_with("file_") && kept.bytes == sound.len() as u64);
    assert_eq!((kept.kind.as_str(), kept.purpose.as_str(), kept.filename.as_str()), ("audio", "input", "talk.wav"));
    assert_eq!(client.upload_file("again.wav", sound.clone()).await.unwrap().id, kept.id, "the same bytes are the same file");
    assert_eq!(client.file(&kept.id).await.unwrap(), kept);
    assert_eq!(client.files().await.unwrap().len(), 1);
    assert_eq!(client.file_content(&kept.id, 1 << 20).await.unwrap(), sound);
    let too_long = client.file_content(&kept.id, 100).await.unwrap_err();
    assert!(matches!(too_long, ai_router_client::Error::Unreadable(_)), "{too_long}");

    let not_media = client.upload_file("x.txt", b"words".to_vec()).await.unwrap_err();
    assert_eq!((not_media.status(), not_media.code()), (Some(415), Some("unsupported_media")));
    client.delete_file(&kept.id).await.unwrap();
    assert_eq!(client.file(&kept.id).await.unwrap_err().code(), Some("file_not_found"));
    assert!(client.files().await.unwrap().is_empty());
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

    // A recording by its bytes, and the same one by its id.
    let sound = wav_bytes(16_000);
    let said = client.transcribe(Upload::bytes("talk.wav", sound.clone()), Some("whisper"), &options).await.unwrap();
    assert_eq!((said.text.as_str(), said.language.as_deref()), ("こんにちは 世界", Some("ja")));
    assert_eq!(said.segments.len(), 2);
    assert_eq!((said.segments[1].id, said.segments[1].start, said.segments[1].end, said.segments[1].text.as_str()), (1, 1.5, 3725.25, "世界"));
    let id = client.upload_file("talk.wav", sound).await.unwrap().id;
    assert_eq!(client.transcribe(Upload::stored(&id), None, &options).await.unwrap().segments.len(), 2);

    // A reading aloud.
    let spoken = client.speech(&SpeechRequest { voice: Some("af_heart"), speed: Some(1.25), ..SpeechRequest::new("hello") }, &options).await.unwrap();
    assert_eq!(&spoken[..4], b"RIFF");
    assert_eq!(r.engine.last_body("speech").unwrap()["speed"].as_f64(), Some(1.25));

    // Pictures: made, kept in the store, and read.
    let painted = client.generate_images(&ImageRequest { size: Some((64, 64)), ..ImageRequest::new("a cat") }, &options).await.unwrap();
    assert!(matches!(&painted[..], [GeneratedImage::Png(bytes)] if bytes.starts_with(&[0x89, b'P', b'N', b'G'])), "{painted:?}");
    let kept = client.generate_images(&ImageRequest { keep: true, ..ImageRequest::new("a dog") }, &options).await.unwrap();
    let GeneratedImage::Stored(file) = &kept[0] else { panic!("{kept:?}") };
    assert_eq!(client.file(file).await.unwrap().kind, "image");

    let picture = png_bytes(8, 8);
    let read = client.ocr(Upload::bytes("a.png", picture.clone()), "cpu", None, &options).await.unwrap();
    assert_eq!(read["coordinate_space"], "normalized");
    assert_eq!(r.worker.seen.devices.lock().last().map(String::as_str), Some("cpu"));
    let stored = client.upload_file("b.png", picture.clone()).await.unwrap().id;
    // Pictures brought come first and stored ones after, as the router answers.
    let faces: Vec<Value> = client.faces(vec![Upload::stored(&stored), Upload::bytes("a.png", picture.clone()), Upload::bytes("c.png", picture.clone())], &[Some(5_000), None, Some(0)], &options).await.unwrap();
    assert_eq!(faces.len(), 3);
    assert_eq!(faces[2]["faces"][0]["index"], 2);
    // The moments follow the pictures to the worker in the router's order: brought, then stored.
    assert_eq!(r.worker.seen.options.lock().last().unwrap()["frame_ms"], json!([null, 0, 5000]));
    let vectors: Vec<Value> = client.clip_images(vec![Upload::bytes("a.png", picture)], &[], true, &options).await.unwrap();
    assert_eq!(vectors[0]["embedding"], json!([0.0, 0.5]));
    assert_eq!(r.worker.seen.options.lock().last().unwrap()["include_perceptual_hash"], true);
    let texts = client.clip_text(&["cat".to_string(), "dog food".to_string()], None, &options).await.unwrap();
    assert_eq!((texts.model.as_deref(), texts.vectors.len()), (Some("clip-fake"), 2));
    assert_eq!(texts.vectors[1].as_deref(), Some(&[8.0, 1.0][..]));
}

/// A job is asked for with its file, followed to the end, and its outputs are files of the store.
#[tokio::test]
async fn a_job_is_started_followed_and_removed() {
    let r = rig().await;
    let token = r.env.token("app", WIDE_FILES);
    let client = serve(&r.env, &token).await;
    let file = client.upload_file("song.wav", wav_bytes(24_000)).await.unwrap();
    let request = JobRequest { input_file_id: Some(file.id.clone()), model: Some("sep".to_string()), class: Some(LeaseClass::UserJob), ..JobRequest::new(JobKind::Separation) };
    let started = client.create_job(&request).await.unwrap();
    assert!(started.id.starts_with("job_") && started.kind == JobKind::Separation);
    assert!(!started.state.is_over() || started.state == JobState::Done);
    let mut job = started;
    for _ in 0..600 {
        if job.state.is_over() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
        job = client.job(&job.id).await.unwrap();
    }
    assert_eq!(job.state, JobState::Done, "{job:?}");
    assert_eq!(job.progress, Some(1.0));
    assert_eq!(job.outputs.iter().map(|output| output.name.as_str()).collect::<Vec<_>>(), ["vocals.wav", "instrumental.wav"]);
    let stem = &job.outputs[0];
    assert_eq!(client.file_content(&stem.file_id, 1 << 24).await.unwrap().len() as u64, stem.bytes);
    assert_eq!(client.jobs().await.unwrap().len(), 1);
    client.delete_job(&job.id).await.unwrap();
    assert_eq!(client.job(&job.id).await.unwrap_err().code(), Some("job_not_found"));
    assert_eq!(client.file(&stem.file_id).await.unwrap_err().code(), Some("file_not_found"), "what it made goes with it");

    let no_file = client.create_job(&JobRequest { model: Some("sep".to_string()), ..JobRequest::new(JobKind::Separation) }).await.unwrap_err();
    assert_eq!(no_file.status(), Some(400));
    assert_eq!(no_file.code(), Some("input_missing"));
}

/// A turn is started, its events are read as they come (the type from the event's own `type`, the
/// number in order), and it can be followed again from a number; its calls and stop answer by the codes.
#[tokio::test]
async fn a_turn_is_started_and_followed_and_its_answers_are_coded() {
    let r = rig().await;
    let token = r.env.token("app", POLICY);
    let client = serve(&r.env, &token).await;
    let mut stream = client.start_turn(&json!({"model": "chat", "input": {"text": "hi"}})).await.unwrap();
    let turn_id = stream.turn_id().expect("the turn's id is in the header").to_string();
    let mut events = Vec::new();
    while let Some(event) = stream.next().await {
        events.push(event.unwrap());
    }
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds.first(), Some(&"turn_started"), "{kinds:?}");
    assert_eq!(kinds.last(), Some(&"turn_end"), "{kinds:?}");
    assert!(events.windows(2).all(|pair| pair[0].seq < pair[1].seq), "numbered in order");
    let said: String = events.iter().filter(|event| event.kind == "content").filter_map(|event| event.data["content"].as_str()).collect();
    assert_eq!(said, "hello");
    let end = events.last().unwrap();
    assert_eq!((end.data["status"].as_str(), end.data["answer"].as_str()), (Some("done"), Some("hello")));
    assert!(end.data["transcript_append"].is_array());

    // From a number on: what came after it.
    let after = events[1].seq;
    let mut again = client.follow_turn(&turn_id, Some(after)).await.unwrap();
    let mut seqs = Vec::new();
    while let Some(event) = again.next().await {
        seqs.push(event.unwrap().seq);
    }
    assert_eq!(seqs, events.iter().map(|event| event.seq).filter(|seq| *seq > after).collect::<Vec<_>>());

    assert!(!client.stop_turn(&turn_id).await.unwrap(), "a turn that is over was not running");
    assert_eq!(client.stop_turn("turn_nothing").await.unwrap_err().code(), Some("turn_not_found"));
    let call = client.answer_host_call(&turn_id, "call_1", &json!({"status": "done", "content": "x"})).await.unwrap_err();
    assert_eq!(call.code(), Some("call_not_waiting"));
    assert_eq!(client.follow_turn("turn_nothing", None).await.unwrap_err().code(), Some("turn_not_found"));
    let unknown = client.start_turn(&json!({"model": "nothing", "input": {"text": "hi"}})).await.unwrap_err();
    assert_eq!(unknown.code(), Some("model_not_found"));
}

/// A short token is made for an end user, and works as a token of its own.
#[tokio::test]
async fn a_short_token_is_made_and_it_is_narrower() {
    let r = rig().await;
    let token = r.env.token("app", POLICY);
    let client = serve(&r.env, &token).await;
    let made = client
        .create_session_token(&SessionTokenRequest { end_user: "alice".to_string(), ttl_seconds: Some(600), narrow: Some(json!({"services": ["ocr"]})) })
        .await
        .unwrap();
    assert!(made.token.starts_with("airs_") && made.end_user == "alice" && made.ttl_seconds == 600);
    assert!(!format!("{made:?}").contains(&made.token), "the token is not printed");
    let clients = ai_router_core::http::Clients::new(None).unwrap();
    let short = RouterClient::of(&clients.ai, client.base_url(), &made.token).unwrap();
    assert_eq!(short.capabilities().await.unwrap().offered().collect::<Vec<_>>(), [ServiceKind::Ocr]);
    let widened = client
        .create_session_token(&SessionTokenRequest { end_user: "bob".to_string(), narrow: Some(json!({"services": ["music"]})), ..Default::default() })
        .await
        .unwrap_err();
    assert_eq!(widened.code(), Some("narrowing_widens"));
    let nested = short.create_session_token(&SessionTokenRequest { end_user: "carol".to_string(), ..Default::default() }).await.unwrap_err();
    assert_eq!(nested.code(), Some("session_token_not_allowed"));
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
    let search = crate::search::Search::of(&crate::config::SearchConfig { searxng_url: Some(url), ..Default::default() }, ai_router_core::http::Clients::new(None).unwrap().support);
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
/// read in them. What this shows is the behavior (the row named, the class
/// said, the wait told in the stream), not the spelling
/// (chat-product-split-l2a-2026-11-08.md, chat-product-split-l2c-2026-11-08.md).
#[tokio::test]
async fn the_extensions_are_asked_and_read_in_the_clients_spellings() {
    use ai_router_client::extensions::{self, Extensions, Wait};
    let (first, second) = (chat_server().await, chat_server().await);
    let env = Env::configured(
        json!([
            {"service": "openai", "url": first, "id": "a", "model": "m", "group": "g1"},
            {"service": "openai", "url": second, "id": "b", "model": "m", "group": "g2"}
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

    // The row a caller would like and its class, and the head that says them.
    let answer = ask("pair", Extensions { class: Some(LeaseClass::UserJob), prefer_row: Some("b".to_string()), wait_events: false }).send().await.unwrap();
    assert_eq!(answer.status(), 200);
    assert_eq!(extensions::answered_row(answer.headers()).as_deref(), Some("b"), "named, though the bundle starts with a");
    assert_eq!(answer.headers()[extensions::CLASS], extensions::class_name(LeaseClass::UserJob));
    answer.text().await.unwrap();

    // The wait for a slot, told in the stream when asked.
    let row = ai_router_core::config::llm_models(&table, &Default::default()).into_iter().find(|row| row.id == "a").unwrap();
    let held = env.state.serving.slots.acquire(&row, "someone", Duration::from_secs(5)).await.unwrap();
    let waiting = tokio::spawn(ask("a", Extensions { wait_events: true, ..Default::default() }).send());
    let started = std::time::Instant::now();
    while env.state.serving.slots.waiting(&row) == 0 {
        assert!(started.elapsed() < Duration::from_secs(10), "the request did not wait");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(held);
    let text = waiting.await.unwrap().unwrap().text().await.unwrap();
    let told: Vec<Wait> = text.lines().filter_map(|line| line.strip_prefix("data:")).filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok()).filter_map(|event| Wait::of(&event)).collect();
    assert_eq!((told.first(), told.last()), (Some(&Wait { ahead: 0, done: false }), Some(&Wait { ahead: 0, done: true })), "{text}");
    assert!(text.contains(&format!("event: {}", extensions::WAIT_EVENT)), "{text}");
}
