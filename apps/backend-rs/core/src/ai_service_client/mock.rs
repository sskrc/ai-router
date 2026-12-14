//! An engine that speaks the heavy AI services' protocols
//! (docs/ai-service-protocols.md), for the tests only: the backend's side of
//! speech, separation and generation is tried against it, as no engine for
//! image or music generation is part of this repository
//! (chat-features-2026-10-22.md S).
//!
//! It serves every family at once (the routes do not overlap: `generate`
//! tells an image job from a music job by its fields), and a test turns its
//! misbehaviours on with [`MockEngine::set`].

use axum::extract::{FromRequest, Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What the engine does wrong, or how long it takes.
#[derive(Debug, Clone)]
pub struct Behavior {
    /// How many answers a job is running for before it is done.
    pub polls_to_finish: u32,
    /// Jobs fail instead of finishing.
    pub fail_jobs: bool,
    /// Speech and outputs say they are one kind and are bytes of another.
    pub wrong_magic: bool,
    /// An output's body goes on past what the job said it is.
    pub longer_than_said: bool,
    /// A job's answer carries an id outside the protocol.
    pub bad_job_id: bool,
    /// What `GET /api/ai/music` answers; `None`: it is not there (an engine
    /// of the old protocol).
    pub music: Option<Value>,
    /// A music job says it was cut at its limit.
    pub truncated: bool,
    /// What `GET /api/ai/image` answers, and what a picture request is then held to (`steps` not in
    /// its list and a `negative` when it says `negative: false` are `400 invalid_request`, a side
    /// under `min_side` too); `None`: no such route (an engine that says nothing of what it takes).
    pub image: Option<Value>,
    /// The engine has no `POST /api/ai/load` (`404`): the protocol lets it leave `load` out.
    pub no_load: bool,
    /// A running job says no progress (`null`) until it is done, as ACE-Step's does.
    pub no_progress: bool,
    /// Every output's kind carries a parameter (`audio/wav; foo=bar`), in the job and in the
    /// body's header alike.
    pub type_parameters: bool,
    /// What `GET /api/ai/transcribe` answers (YuE2-V100's way of transcribing,
    /// music-gen-transcribe-formats-2026-12-14.md); `None`: no such route.
    pub transcribe: Option<Value>,
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            polls_to_finish: 2,
            fail_jobs: false,
            wrong_magic: false,
            longer_than_said: false,
            bad_job_id: false,
            music: Some(yue2_music()),
            truncated: false,
            image: None,
            no_load: false,
            no_progress: false,
            type_parameters: false,
            transcribe: None,
        }
    }
}

/// What YuE2-V100 answers on `GET /api/ai/transcribe` (`88014be`).
pub fn yue2_transcribe() -> Value {
    json!({ "score": "abc-yue2", "modes": ["melody", "full"], "formats": ["all", "abc", "json", "midi"], "defaults": {"mode": "full", "format": "all"}, "input": "multipart/form-data", "max_bytes": 67_108_864, "max_files": 8 })
}

/// The events of a recording as YuE2-V100 writes them (a note of each voice, a chord, the structure).
pub const SAMPLE_EVENTS: &str = r#"{"duration": 4.0, "beats": [{"time": 0.0, "eighth_position": 0, "meter": [4, 4]}], "keys": [{"start": 0.0, "end": 4.0, "key": "C"}], "chords": [{"start": 0.0, "end": 4.0, "chord": "C"}], "structure": [{"start": 0.0, "end": 4.0, "label": "verse"}], "notes": [{"start": 0.0, "end": 1.0, "pitch": 60, "track": "Vocal"}, {"start": 0.0, "end": 2.0, "pitch": 64, "track": "Ins"}]}"#;

/// A MIDI file of one note (format 1, a track).
pub fn midi_bytes() -> Vec<u8> {
    let track = [0x00, 0x90, 60, 90, 0x83, 0x60, 0x80, 60, 0, 0x00, 0xFF, 0x2F, 0x00];
    let mut bytes = b"MThd\x00\x00\x00\x06\x00\x01\x00\x01\x01\xe0MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    bytes
}


/// What an engine that makes a piece of the asked length says: no scores,
/// and an instrumental when there are no lyrics.
pub fn timed_music() -> Value {
    json!({ "length": "duration", "max_seconds": 600, "score": null, "plans": [], "instrumental": true })
}


/// What ACE-Step 1.5's layer says (sskrc/ai-router#26), with the shortest
/// piece its `audio_duration` takes, which the protocol lets it say
/// (ace-step-music-gen-2026-12-12.md): seconds, no scores, an instrumental
/// when there are no lyrics, no covers.
pub fn ace_step_music() -> Value {
    json!({ "length": "duration", "max_seconds": 240, "min_seconds": 10, "score": null, "plans": [], "instrumental": true, "audio_input": false })
}

/// [`SAMPLE_SCORE`] without its chords: what a transcription for a cover is.
pub const SAMPLE_MELODY: &str = "X:1\nT:\nM:4/4\nL:1/16\nQ:1/4=96\nV: Vocal clef=treble name=\"Vocal Melody\" snm=\"Vocal\"\nV: Ins clef=treble name=\"Ins Melody\" snm=\"Inst.\"\nK:C\n% verse\nV: Vocal\nC4E4G4E4|D4F4G8|\nV: Ins\nZ2|\n% chorus\nV: Vocal\nA4G4F4E4|C16|\nV: Ins\nZ2|\n";

// The materials are the contract's (the callers' tests make by them too).
pub use ai_contract::testing::{png_bytes, wav_bytes, yue2_music, SAMPLE_SCORE};

struct Job {
    polls: u32,
    /// (name, content type, bytes), made when the job is.
    outputs: Vec<(String, &'static str, Vec<u8>)>,
    /// What a done job tells the user (`truncated`).
    warnings: Vec<Value>,
}

#[derive(Default)]
struct Engine {
    key: Option<String>,
    behavior: Mutex<Behavior>,
    jobs: Mutex<HashMap<String, Job>>,
    deleted: Mutex<HashSet<String>>,
    /// Requests by route name.
    requests: Mutex<HashMap<&'static str, usize>>,
    /// The last JSON body of each route.
    bodies: Mutex<HashMap<&'static str, Value>>,
    /// The last audio a route was sent (a separation's WAV, a cover's recording).
    audios: Mutex<HashMap<&'static str, Vec<u8>>>,
}

/// A running mock engine.
pub struct MockEngine {
    /// Its base URL (a row's `url`).
    pub url: String,
    engine: Arc<Engine>,
}

impl MockEngine {
    /// An engine that takes any request.
    pub async fn start() -> Self {
        Self::serve(None).await
    }

    /// An engine that refuses a request without `key` as its bearer, as an
    /// AI node's gateway does.
    pub async fn start_with_key(key: &str) -> Self {
        Self::serve(Some(key.to_string())).await
    }

    async fn serve(key: Option<String>) -> Self {
        let engine = Arc::new(Engine { key, ..Engine::default() });
        let app = axum::Router::new()
            .route("/api/ai/status", get(status))
            .route(
                "/api/ai/load",
                post(|State(engine): State<Arc<Engine>>, headers: HeaderMap| async move {
                    match engine.behavior.lock().no_load {
                        true => refuse(StatusCode::NOT_FOUND, "not_found", "no such route"),
                        false => simple(&engine, &headers, "load"),
                    }
                }),
            )
            .route("/api/ai/unload", post(unload))
            .route("/api/ai/about", get(about))
            .route("/api/ai/voices", get(voices))
            .route("/api/ai/speech", post(speech))
            .route("/api/ai/models", get(models))
            .route("/api/ai/music", get(music))
            .route("/api/ai/image", get(image_route))
            .route("/api/ai/transcribe", get(transcribe_route).post(transcribe))
            .route("/api/ai/separate", post(separate))
            .route("/api/ai/generate", post(generate))
            .route("/api/ai/jobs/:id", get(job).delete(delete_job))
            .route("/api/ai/jobs/:id/outputs/:index", get(output))
            // A WAV of a recording is more than axum's default of 2 MB.
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(engine.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock engine");
        let address = listener.local_addr().expect("the mock engine's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url: format!("http://{address}"), engine }
    }

    /// The AI client the backend uses.
    pub fn client(&self) -> reqwest::Client {
        crate::http::Clients::new().expect("the AI client").ai
    }

    /// The key a row of this engine is given.
    pub fn key(&self) -> Option<&str> {
        self.engine.key.as_deref()
    }

    pub fn set(&self, behavior: Behavior) {
        *self.engine.behavior.lock() = behavior;
    }

    /// How many requests reached the route `name` (`speech`, `generate`, ...).
    pub fn requests(&self, name: &str) -> usize {
        self.engine.requests.lock().get(name).copied().unwrap_or(0)
    }

    /// The last JSON body (or a separation's options) sent to `name`.
    pub fn last_body(&self, name: &str) -> Option<Value> {
        self.engine.bodies.lock().get(name).cloned()
    }

    /// The audio the route `name` was last sent (`image`: the input picture of the last image job).
    pub fn last_audio(&self, name: &str) -> Option<Vec<u8>> {
        self.engine.audios.lock().get(name).cloned()
    }

    /// Whether the job `id` was deleted.
    pub fn deleted(&self, id: &str) -> bool {
        self.engine.deleted.lock().contains(id)
    }

    /// The jobs it still has.
    pub fn jobs(&self) -> usize {
        self.engine.jobs.lock().len()
    }
}



fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": { "code": code, "message": message } }))).into_response()
}

/// The key checked and the request counted; a refusal when the key is
/// wrong.
fn admit(engine: &Engine, headers: &HeaderMap, route: &'static str) -> Result<(), Response> {
    if let Some(key) = &engine.key {
        if headers.get(axum::http::header::AUTHORIZATION).and_then(|value| value.to_str().ok()) != Some(format!("Bearer {key}").as_str()) {
            return Err(refuse(StatusCode::UNAUTHORIZED, "unauthorized", "no key"));
        }
    }
    *engine.requests.lock().entry(route).or_default() += 1;
    Ok(())
}

fn simple(engine: &Engine, headers: &HeaderMap, route: &'static str) -> Response {
    match admit(engine, headers, route) {
        Ok(()) => Json(json!({ "status": "ok" })).into_response(),
        Err(refused) => refused,
    }
}

fn busy(engine: &Engine) -> bool {
    let polls_to_finish = engine.behavior.lock().polls_to_finish;
    engine.jobs.lock().values().any(|job| job.polls < polls_to_finish)
}

async fn status(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "status") {
        return refused;
    }
    Json(json!({ "status": "ok", "loaded": true, "busy": busy(&engine), "image_embedding": {"model": "mock/clip-model"} })).into_response()
}

async fn unload(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "unload") {
        return refused;
    }
    if busy(&engine) {
        return refuse(StatusCode::CONFLICT, "busy", "a job is running");
    }
    Json(json!({ "status": "ok" })).into_response()
}

async fn about(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "about") {
        return refused;
    }
    Json(json!({
        "engine": "mock",
        "version": "1",
        "license": "MIT",
        "credits": [{ "text": "Mock voices, after nobody in particular", "url": "javascript:alert(1)" }],
    }))
    .into_response()
}

async fn voices(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "voices") {
        return refused;
    }
    Json(json!({ "voices": [
        // A character's fields are the wrapper's: a protocol engine that says them is not believed.
        { "id": "jf_alpha", "name": "Alpha", "lang": "ja", "speaker": "Alpha", "speaker_uuid": "../../speaker_info" },
        { "id": "af_heart", "name": "Heart", "lang": "en" },
        { "id": "../escape", "name": "Outside the protocol", "lang": "ja" },
    ] }))
    .into_response()
}

fn audio(engine: &Engine, bytes: Vec<u8>) -> Vec<u8> {
    if engine.behavior.lock().wrong_magic {
        b"ID3not a wav at all".to_vec()
    } else {
        bytes
    }
}

async fn speech(State(engine): State<Arc<Engine>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "speech") {
        return refused;
    }
    engine.bodies.lock().insert("speech", body.clone());
    if !matches!(body["voice"].as_str(), Some("jf_alpha" | "af_heart")) {
        return refuse(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", "unknown voice");
    }
    let samples = body["text"].as_str().map_or(0, |text| text.chars().count() as u32 * 2_400);
    ([("content-type", "audio/wav")], audio(&engine, wav_bytes(samples))).into_response()
}

async fn models(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "models") {
        return refused;
    }
    Json(json!({ "models": [
        { "id": "two-stems", "label": "Two stems", "stems": ["vocals", "instrumental"] },
        { "id": "four-stems", "label": "Four stems", "stems": ["vocals", "drums", "bass", "other"] },
    ] }))
    .into_response()
}

async fn music(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "music") {
        return refused;
    }
    match engine.behavior.lock().music.clone() {
        Some(music) => Json(music).into_response(),
        None => refuse(StatusCode::NOT_FOUND, "not_found", "no such route"),
    }
}

async fn image_route(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "image") {
        return refused;
    }
    match engine.behavior.lock().image.clone() {
        Some(image) => Json(image).into_response(),
        None => refuse(StatusCode::NOT_FOUND, "not_found", "no such route"),
    }
}

async fn transcribe_route(State(engine): State<Arc<Engine>>, headers: HeaderMap) -> Response {
    if let Err(refused) = admit(&engine, &headers, "transcribe-info") {
        return refused;
    }
    match engine.behavior.lock().transcribe.clone() {
        Some(said) => Json(said).into_response(),
        None => refuse(StatusCode::NOT_FOUND, "not_found", "no such route"),
    }
}

/// A transcription as YuE2-V100 makes one: one score for a recording, named `score` whatever it is
/// written as, or the three (`score`, `events`, `midi`) for `all`. `wrong_magic` makes the MIDI and
/// the events lie about what they are.
async fn transcribe(State(engine): State<Arc<Engine>>, headers: HeaderMap, mut form: Multipart) -> Response {
    if let Err(refused) = admit(&engine, &headers, "transcribe") {
        return refused;
    }
    let behavior = engine.behavior.lock().clone();
    let Some(said) = behavior.transcribe.clone() else {
        return refuse(StatusCode::NOT_FOUND, "not_found", "no such route");
    };
    let (mut mode, mut format, mut recordings) = (None, None, 0);
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("audio") => {
                let bytes = field.bytes().await.map(|bytes| bytes.to_vec()).unwrap_or_default();
                engine.audios.lock().insert("transcribe", bytes);
                recordings += 1;
            }
            Some("mode") => mode = field.text().await.ok(),
            Some("format") => format = field.text().await.ok(),
            _ => return refuse(StatusCode::BAD_REQUEST, "invalid_request", "unexpected part"),
        }
    }
    engine.bodies.lock().insert("transcribe", json!({ "mode": mode, "format": format, "recordings": recordings }));
    let (Some(mode), Some(format)) = (mode.clone(), format.clone()) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid_request", "mode and format are sent");
    };
    let known = |key: &str, value: &str| said[key].as_array().is_some_and(|names| names.iter().any(|name| name == value));
    if recordings != 1 || !known("modes", &mode) || !known("formats", &format) {
        return refuse(StatusCode::BAD_REQUEST, "invalid_request", "one recording, a mode and a format it names");
    }
    let lying = behavior.wrong_magic;
    let abc = || ("text/vnd.abc; charset=utf-8", if mode == "melody" { SAMPLE_MELODY } else { SAMPLE_SCORE }.as_bytes().to_vec());
    let events = || ("application/json", if lying { b"[1, 2, 3]".to_vec() } else { SAMPLE_EVENTS.as_bytes().to_vec() });
    let midi = || ("audio/midi", if lying { b"RIFF not a midi".to_vec() } else { midi_bytes() });
    let outputs = match format.as_str() {
        "abc" => vec![("score".to_string(), abc())],
        "json" => vec![("score".to_string(), events())],
        "midi" => vec![("score".to_string(), midi())],
        _ => vec![("score".to_string(), abc()), ("events".to_string(), events()), ("midi".to_string(), midi())],
    };
    new_job(&engine, outputs.into_iter().map(|(name, (kind, bytes))| (name, kind, bytes)).collect())
}

/// A picture request held to what `GET /api/ai/image` says (an engine that says nothing takes any).
fn image_refusal(engine: &Engine, body: &Value) -> Option<Response> {
    let image = engine.behavior.lock().image.clone()?;
    let bad = |message: String| Some(refuse(StatusCode::BAD_REQUEST, "invalid_request", &message));
    if let (Some(steps), Some(asked)) = (image["steps"].as_array(), body["steps"].as_u64()) {
        if !steps.iter().any(|step| step.as_u64() == Some(asked)) {
            return bad(format!("steps {asked} is not one of the steps this engine takes"));
        }
    }
    if image["negative"] == false && body["negative"].as_str().is_some_and(|text| !text.trim().is_empty()) {
        return bad("a negative prompt has no effect on this engine".to_string());
    }
    let min = image["min_side"].as_u64().unwrap_or(0);
    if [&body["width"], &body["height"]].iter().any(|side| side.as_u64().is_some_and(|side| side < min)) {
        return bad(format!("a side is at least {min}"));
    }
    None
}

fn new_job(engine: &Engine, outputs: Vec<(String, &'static str, Vec<u8>)>) -> Response {
    new_job_warning(engine, outputs, Vec::new())
}

fn new_job_warning(engine: &Engine, outputs: Vec<(String, &'static str, Vec<u8>)>, warnings: Vec<Value>) -> Response {
    let id = uuid::Uuid::new_v4().simple().to_string();
    engine.jobs.lock().insert(id.clone(), Job { polls: 0, outputs, warnings });
    (StatusCode::ACCEPTED, Json(json!({ "job": { "id": id, "state": "queued", "progress": null, "outputs": [] } }))).into_response()
}

/// A music job as the engine's `GET /api/ai/music` says it works: the
/// fields it does not take refused as the protocol says, a score made (or
/// the one it was given kept) when it makes scores.
fn music_job(engine: &Engine, body: &Value) -> Response {
    let behavior = engine.behavior.lock().clone();
    let Some(music) = behavior.music else {
        // An engine of the old protocol: the piece, of the asked length.
        let seconds = body["duration"].as_u64().unwrap_or(5) as u32;
        return new_job(engine, vec![("music".to_string(), "audio/wav", audio(engine, wav_bytes(seconds * 100)))]);
    };
    let bad = |message: &str| refuse(StatusCode::BAD_REQUEST, "invalid_request", message);
    // A field it does not know is refused, never dropped: so is `quality` to an engine that says
    // none (music-gen-yue2-recommendations-2026-12-14.md).
    const FIELDS: [&str; 8] = ["tags", "lyrics", "duration", "seed", "plan", "score", "only_score", "quality"];
    if body.as_object().is_none_or(|fields| fields.keys().any(|field| !FIELDS.contains(&field.as_str()))) {
        return bad("an unknown field");
    }
    if let Some(quality) = body.get("quality") {
        let said = music["qualities"].as_array().is_some_and(|qualities| qualities.contains(quality));
        if !said {
            return bad("a quality this engine does not take");
        }
    }
    // `lyrics` takes no seconds, `duration` needs them, `capped` takes them or not.
    let fits = match music["length"].as_str() {
        Some("lyrics") => body["duration"].is_null(),
        Some("duration") => !body["duration"].is_null(),
        _ => true,
    };
    if !fits {
        return bad("duration does not match the engine's length");
    }
    let (shortest, longest) = (music["min_seconds"].as_u64().unwrap_or(5), music["max_seconds"].as_u64().unwrap_or(3_600));
    if body["duration"].as_u64().is_some_and(|seconds| seconds < shortest || seconds > longest) {
        return bad("duration is outside the engine's range");
    }
    let only_score = body["only_score"].as_bool().unwrap_or(false);
    if !only_score && body["lyrics"].is_null() && music["instrumental"] != true {
        return bad("lyrics are required");
    }
    let scores = !music["score"].is_null();
    let plan = body["plan"].as_str();
    if !scores && (plan.is_some() || !body["score"].is_null() || only_score) {
        return bad("this engine makes no scores");
    }
    if (!body["score"].is_null() || only_score) && plan == Some("off") {
        return bad("a score needs a plan");
    }
    if only_score && !body["score"].is_null() {
        return bad("only_score makes a score; one was given");
    }
    if body["score"].as_str().is_some_and(|score| score.contains("INVALID")) {
        return refuse(StatusCode::BAD_REQUEST, "invalid_score", "the score cannot be generated");
    }
    let mut outputs = Vec::new();
    if !only_score {
        // The lyrics make 3 seconds (a capped engine's seconds are at least 5, so they never stop it).
        let seconds = if music["length"] == "duration" { body["duration"].as_u64().unwrap_or(5) as u32 } else { 3 };
        outputs.push(("music".to_string(), "audio/wav", audio(engine, wav_bytes(seconds * 24_000))));
    }
    if scores && plan != Some("off") {
        let score = body["score"].as_str().unwrap_or(if plan == Some("melody") { SAMPLE_MELODY } else { SAMPLE_SCORE });
        outputs.push(("score".to_string(), "text/vnd.abc; charset=utf-8", score.as_bytes().to_vec()));
    }
    let warnings = if behavior.truncated { vec![json!({ "code": "truncated", "message": "the song reached the token limit" })] } else { Vec::new() };
    new_job_warning(engine, outputs, warnings)
}

async fn separate(State(engine): State<Arc<Engine>>, headers: HeaderMap, mut form: Multipart) -> Response {
    if let Err(refused) = admit(&engine, &headers, "separate") {
        return refused;
    }
    let (mut options, mut input) = (Value::Null, Vec::new());
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("options") => options = serde_json::from_str(&field.text().await.unwrap_or_default()).unwrap_or(Value::Null),
            Some("audio") => input = field.bytes().await.map(|bytes| bytes.to_vec()).unwrap_or_default(),
            _ => return refuse(StatusCode::BAD_REQUEST, "invalid_request", "unexpected part"),
        }
    }
    engine.bodies.lock().insert("separate", options.clone());
    engine.audios.lock().insert("separate", input.clone());
    if !(input.len() >= 12 && &input[..4] == b"RIFF" && &input[8..12] == b"WAVE") {
        return refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media", "not a WAV");
    }
    let stems: Vec<String> = match options["model"].as_str() {
        Some("two-stems") => vec!["vocals".into(), "instrumental".into()],
        Some("four-stems") => vec!["vocals".into(), "drums".into(), "bass".into(), "other".into()],
        _ => return refuse(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", "unknown model"),
    };
    let stems = match options["stems"].as_array() {
        Some(asked) => stems.into_iter().filter(|stem| asked.iter().any(|one| one.as_str() == Some(stem))).collect(),
        None => stems,
    };
    let samples = (input.len().saturating_sub(44) / 2) as u32;
    let outputs = stems.into_iter().map(|stem| (stem, "audio/wav", audio(&engine, wav_bytes(samples)))).collect();
    new_job(&engine, outputs)
}

async fn generate(State(engine): State<Arc<Engine>>, headers: HeaderMap, request: axum::extract::Request) -> Response {
    if let Err(refused) = admit(&engine, &headers, "generate") {
        return refused;
    }
    let form = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.starts_with("multipart/form-data"));
    let (body, recording) = if form {
        let mut form = match Multipart::from_request(request, &engine).await {
            Ok(form) => form,
            Err(_) => return refuse(StatusCode::BAD_REQUEST, "invalid_request", "a form that does not read"),
        };
        let (mut options, mut recording, mut picture) = (Value::Null, Vec::new(), None);
        while let Ok(Some(field)) = form.next_field().await {
            match field.name() {
                Some("options") => options = serde_json::from_str(&field.text().await.unwrap_or_default()).unwrap_or(Value::Null),
                Some("audio") => recording = field.bytes().await.map(|bytes| bytes.to_vec()).unwrap_or_default(),
                Some("image") => picture = Some(field.bytes().await.map(|bytes| bytes.to_vec()).unwrap_or_default()),
                _ => return refuse(StatusCode::BAD_REQUEST, "invalid_request", "unexpected part"),
            }
        }
        if let Some(picture) = picture {
            // An image job from an input picture: only an engine that says it takes one.
            if engine.behavior.lock().image.as_ref().is_none_or(|image| image["image_input"] != true) {
                return refuse(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", "this engine takes no input picture");
            }
            engine.audios.lock().insert("image", picture);
            (options, None)
        } else {
            (options, Some(recording))
        }
    } else {
        match Json::<Value>::from_request(request, &engine).await {
            Ok(Json(body)) => (body, None),
            Err(_) => return refuse(StatusCode::BAD_REQUEST, "invalid_request", "a body that is not JSON"),
        }
    };
    engine.bodies.lock().insert("generate", body.clone());
    if let Some(recording) = &recording {
        engine.audios.lock().insert("generate", recording.clone());
    }
    if body.get("prompt").is_some() {
        if let Some(refused) = image_refusal(&engine, &body) {
            return refused;
        }
        let (width, height) = (body["width"].as_u64().unwrap_or(0) as u32, body["height"].as_u64().unwrap_or(0) as u32);
        let count = body["count"].as_u64().unwrap_or(1);
        let image = || if engine.behavior.lock().wrong_magic { b"GIF89a....".to_vec() } else { png_bytes(width, height) };
        let outputs = (1..=count).map(|index| (format!("image-{index}"), "image/png", image())).collect();
        return new_job(&engine, outputs);
    }
    if body.get("tags").is_some() {
        if recording.is_some() {
            // A music job with a recording, as the protocol has it: only an
            // engine that takes one, and never with a score of the caller's.
            if !body["score"].is_null() {
                return refuse(StatusCode::BAD_REQUEST, "invalid_request", "a request with a recording takes no score");
            }
            let behavior = engine.behavior.lock().clone();
            if behavior.music.as_ref().is_some_and(|music| music["audio_input"] != true) {
                return refuse(StatusCode::UNPROCESSABLE_ENTITY, "unsupported", "this engine takes no recording");
            }
        }
        return music_job(&engine, &body);
    }
    refuse(StatusCode::BAD_REQUEST, "invalid_request", "neither an image nor a music request")
}

async fn job(State(engine): State<Arc<Engine>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "job") {
        return refused;
    }
    let behavior = engine.behavior.lock().clone();
    let mut jobs = engine.jobs.lock();
    let Some(job) = jobs.get_mut(&id) else {
        return refuse(StatusCode::NOT_FOUND, "not_found", "no such job");
    };
    job.polls += 1;
    let shown_id = if behavior.bad_job_id { "../other".to_string() } else { id.clone() };
    if job.polls < behavior.polls_to_finish {
        let progress = (!behavior.no_progress).then(|| f64::from(job.polls) / f64::from(behavior.polls_to_finish));
        return Json(json!({ "id": shown_id, "state": "running", "progress": progress, "stage": "working", "outputs": [] })).into_response();
    }
    if behavior.fail_jobs {
        return Json(json!({ "id": shown_id, "state": "failed", "error": { "code": "failed", "message": "out of memory" }, "outputs": [] }))
            .into_response();
    }
    let outputs: Vec<Value> = job
        .outputs
        .iter()
        .map(|(name, content_type, bytes)| json!({ "name": name, "content_type": typed(&behavior, content_type), "bytes": bytes.len() }))
        .collect();
    Json(json!({ "id": shown_id, "state": "done", "progress": 1.0, "outputs": outputs, "warnings": job.warnings })).into_response()
}

async fn delete_job(State(engine): State<Arc<Engine>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "delete") {
        return refused;
    }
    if engine.jobs.lock().remove(&id).is_none() {
        return refuse(StatusCode::NOT_FOUND, "not_found", "no such job");
    }
    engine.deleted.lock().insert(id);
    StatusCode::NO_CONTENT.into_response()
}

async fn output(State(engine): State<Arc<Engine>>, headers: HeaderMap, Path((id, index)): Path<(String, usize)>) -> Response {
    if let Err(refused) = admit(&engine, &headers, "output") {
        return refused;
    }
    let behavior = engine.behavior.lock().clone();
    let longer = behavior.longer_than_said;
    let jobs = engine.jobs.lock();
    let Some((_, content_type, bytes)) = jobs.get(&id).and_then(|job| job.outputs.get(index)) else {
        return refuse(StatusCode::NOT_FOUND, "not_found", "no such output");
    };
    let mut body = bytes.clone();
    if longer {
        body.extend_from_slice(&[0; 4096]);
    }
    ([("content-type", typed(&behavior, content_type))], body).into_response()
}

/// An output's kind as the engine says it: with a parameter when it is set to.
fn typed(behavior: &Behavior, content_type: &str) -> String {
    match behavior.type_parameters {
        true => format!("{content_type}; foo=bar"),
        false => content_type.to_string(),
    }
}
