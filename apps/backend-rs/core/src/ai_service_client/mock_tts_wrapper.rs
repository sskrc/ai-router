//! A server that speaks the VOICEVOX/COEIROINK wrapper's API (`:50031`, the
//! document `docs/NewBackends/VOICEVOX and COEIROINK.md`), for the tests only: the
//! backend's side of a `tts-wrapper` row is tried against it
//! (`tts_wrapper::TtsWrapper`). No engine is started; VOICEVOX's start is a number.
//!
//! It keeps the wrapper's shapes where the backend reads them: `GET /health` asks no
//! key, every other route asks the key (`X-API-Key` or a bearer) when one is set, and
//! **`GET /speakers` without `engine` and with `engine=voicevox` start VOICEVOX**
//! ([`MockTtsWrapper::voicevox_starts`] counts it, a reading in a `voicevox:` or `coeiroink:`
//! voice starts it too, and `POST /unload` stops it); COEIROINK's list is read from "disk" and
//! starts nothing. A test turns the misbehaviours on with [`MockTtsWrapper::set`].

use super::mock::wav_bytes;
use axum::body::Body;
use axum::extract::{Query, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Json;
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// What the server does wrong, or how many it has.
#[derive(Debug, Clone)]
pub struct WrapperBehavior {
    /// VOICEVOX's speakers (each has two talk styles and one sung style).
    pub voicevox_speakers: usize,
    /// COEIROINK's speakers (each has one style).
    pub coeiroink_speakers: usize,
    /// Its speakers are what a hostile server would say: names of a thousand characters with
    /// control and direction marks, ids that are not numbers or do not fit, the same id twice.
    pub hostile_speakers: bool,
    /// The next this many `POST /unload` are answered `409`.
    pub unload_conflicts: u32,
    /// `/tts` answers a sound that is not a WAV (HTML, with a WAV's `Content-Type`).
    pub not_a_wav: bool,
    /// `/tts` answers a WAV of a stream: its lengths are `0xFFFFFFFF`.
    pub streaming_wav: bool,
    /// `/tts` answers without end (past the limit of a sound).
    pub endless_sound: bool,
    /// `/tts` answers a WAV that is `audio/mpeg`.
    pub wrong_content_type: bool,
    /// `/tts` answers a WAV that is not 16 bit.
    pub wide_samples: bool,
    /// `/tts` does not know this style number (`404`, "style ... is not installed").
    pub unknown_style: Option<u32>,
    /// `/tts` answers this status for a text it will not take, with a detail that is not about a style.
    pub tts_status: Option<u16>,
    /// `/tts` refuses a text sent as kana notation (`kana: true`) with a `422` coded
    /// `invalid_kana` and the problems in its `detail`, as the wrapper does.
    pub refuse_kana: bool,
    /// `GET /speakers?engine=coeiroink` is `500` (a wrapper with no COEIROINK).
    pub coeiroink_fails: bool,
    /// `/engines` is `500`.
    pub engines_fail: bool,
    /// `/health` says `{"ok": false}`.
    pub unwell: bool,
    /// VOICEVOX is starting: `GET /engines` says `running: false`, `starting: true` and one request in
    /// flight, as the wrapper does while the process answers nothing yet (`GET /speakers?engine=voicevox`
    /// then waits for it, and is not asked).
    pub voicevox_starting: bool,
    /// Every refusal's body is the wrapper's present form, `{"detail": ..., "error": {"code", "message"}}`
    /// (a style that is not there is `404 unknown_voice` with a `message` that has no word `style`); off: FastAPI's
    /// `{"detail": ...}` alone, as an older wrapper.
    pub error_bodies: bool,
    /// The wrapper has none of the routes of a reading's accents (`POST /kana`, `/raw/*`): a wrapper
    /// older than them (`404 Not Found`, FastAPI's).
    pub no_accent_routes: bool,
    /// `/raw/voicevox/synthesis` answers a WAV with a `LIST` chunk before its `fmt ` and a stream's unknown
    /// lengths (VOICEVOX's own sound is passed on as it is, not made plain by the wrapper).
    pub raw_wav_not_plain: bool,
}

impl Default for WrapperBehavior {
    fn default() -> Self {
        Self {
            voicevox_speakers: 3,
            coeiroink_speakers: 2,
            hostile_speakers: false,
            unload_conflicts: 0,
            not_a_wav: false,
            streaming_wav: false,
            endless_sound: false,
            wrong_content_type: false,
            wide_samples: false,
            unknown_style: None,
            tts_status: None,
            refuse_kana: false,
            coeiroink_fails: false,
            engines_fail: false,
            unwell: false,
            voicevox_starting: false,
            error_bodies: false,
            no_accent_routes: false,
            raw_wav_not_plain: false,
        }
    }
}

/// One request as the server saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub query: Option<String>,
    pub x_api_key: Option<String>,
    pub authorization: Option<String>,
}

#[derive(Default)]
struct Server {
    key: Option<String>,
    behavior: Mutex<WrapperBehavior>,
    seen: Mutex<Vec<Seen>>,
    voicevox_running: Mutex<bool>,
    coeiroink_running: Mutex<bool>,
    voicevox_starts: Mutex<usize>,
    last_tts: Mutex<Option<Value>>,
    /// The last JSON body a route of the accents (`/kana`, `/raw/*`) was sent, by path.
    last_bodies: Mutex<HashMap<String, Value>>,
    coeiroink_starts: Mutex<usize>,
}

impl Server {
    /// VOICEVOX starts when it does not run (and is counted).
    fn start_voicevox(&self) {
        let mut running = self.voicevox_running.lock();
        if !*running {
            *running = true;
            *self.voicevox_starts.lock() += 1;
        }
    }
}

/// A running mock of the wrapper.
pub struct MockTtsWrapper {
    /// Its base URL (a row's `url`).
    pub url: String,
    server: Arc<Server>,
}

/// The key check, for every route but `/health` (the wrapper's own: `X-API-Key` or a bearer).
async fn guard(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
    let (x_api_key, authorization) = (header("x-api-key"), header("authorization"));
    server.seen.lock().push(Seen {
        method: request.method().to_string(),
        path: request.uri().path().to_string(),
        query: request.uri().query().map(str::to_string),
        x_api_key: x_api_key.clone(),
        authorization: authorization.clone(),
    });
    if let Some(key) = &server.key {
        let sent = x_api_key.or_else(|| authorization.and_then(|value| value.strip_prefix("Bearer ").map(str::to_string)));
        if request.uri().path() != "/health" && sent.as_deref() != Some(key.as_str()) {
            return (StatusCode::UNAUTHORIZED, [("www-authenticate", "Bearer")], Json(json!({"detail": "invalid or missing API key"}))).into_response();
        }
    }
    next.run(request).await
}

async fn health(State(server): State<Arc<Server>>) -> Json<Value> {
    Json(json!({"ok": !server.behavior.lock().unwell}))
}

async fn engines(State(server): State<Arc<Server>>) -> Response {
    if server.behavior.lock().engines_fail {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let starting = server.behavior.lock().voicevox_starting;
    let (voicevox, coeiroink) = (*server.voicevox_running.lock() && !starting, *server.coeiroink_running.lock());
    Json(json!({
        "voicevox": {"running": voicevox, "starting": starting, "pid": (voicevox || starting).then_some(3363), "memory_mb": 244.2, "inflight": u32::from(starting), "url": "http://127.0.0.1:50021", "uptime_sec": voicevox.then_some(45)},
        "coeiroink": {"running": coeiroink, "starting": false, "pid": null, "memory_mb": 0, "inflight": 0, "url": "http://127.0.0.1:50032", "uptime_sec": null}
    }))
    .into_response()
}

fn voicevox_list(behavior: &WrapperBehavior) -> Vec<Value> {
    if behavior.hostile_speakers {
        let long = format!("{}\u{202e}\u{0007}あ", "あ".repeat(1_000));
        return vec![
            json!({"engine": "voicevox", "name": long, "speaker_uuid": "x", "styles": [
                {"name": long, "id": 3, "type": "talk"},
                {"name": "same id", "id": 3, "type": "talk"},
                {"name": "text id", "id": "4", "type": "talk"},
                {"name": "negative", "id": -1, "type": "talk"},
                {"name": "huge", "id": 99_999_999_999u64, "type": "talk"},
                {"name": "float", "id": 5.5, "type": "talk"},
                {"name": "no id", "type": "talk"},
                {"name": "sung", "id": 6000, "type": "sing"},
                {"name": "teacher", "id": 6001, "type": "singing_teacher"},
                {"name": "frame", "id": 6002, "type": "frame_decode"},
                {"name": "a kind not known yet", "id": 6003, "type": "whisper_talk"},
                {"name": "not a word", "id": 6004, "type": 1},
                {"name": "also fine", "id": 7, "type": "talk"}
            ]}),
            json!({"engine": "voicevox", "name": " \u{061c} ", "styles": [
                {"name": "\u{e0041}\u{2029}", "id": 9, "type": "talk"},
                {"name": "  padded  ", "id": 10, "type": "talk"}
            ]}),
            json!({"engine": "voicevox", "name": 5, "styles": "not a list"}),
            json!("not an object"),
        ];
    }
    (0..behavior.voicevox_speakers)
        .map(|index| {
            let base = (index * 10) as u64;
            json!({"engine": "voicevox", "name": format!("Speaker {index}"), "speaker_uuid": format!("uuid-{index}"), "styles": [
                // VOICEVOX 0.25 and later say `streaming_talk` of a style that reads (sskrc/ai-router#24); an
                // older one `talk`. Both are here.
                {"name": "ノーマル", "id": base + 1, "type": "streaming_talk", "voice": format!("voicevox:{}", base + 1)},
                {"name": "あまあま", "id": base + 2, "type": "talk", "voice": format!("voicevox:{}", base + 2)},
                {"name": "ハミング", "id": base + 3000, "type": "sing", "voice": format!("voicevox:{}", base + 3000)}
            ]})
        })
        .collect()
}

fn coeiroink_list(behavior: &WrapperBehavior) -> Vec<Value> {
    (0..behavior.coeiroink_speakers)
        .map(|index| {
            let id = 140 + index as u64;
            json!({"engine": "coeiroink", "name": format!("Character {index}"), "speaker_uuid": format!("cc31327e-{index}"), "styles": [
                {"name": "のーまる", "id": id, "voice": format!("coeiroink:cc31327e-{index}:{id}")}
            ]})
        })
        .collect()
}

async fn speakers(State(server): State<Arc<Server>>, Query(query): Query<HashMap<String, String>>) -> Response {
    let behavior = server.behavior.lock().clone();
    let engine = query.get("engine").map(String::as_str);
    let mut list = Vec::new();
    if matches!(engine, None | Some("voicevox")) {
        // The reason the router remembers: asking VOICEVOX's speakers starts it.
        server.start_voicevox();
        list.extend(voicevox_list(&behavior));
    }
    if matches!(engine, None | Some("coeiroink")) {
        if behavior.coeiroink_fails {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        list.extend(coeiroink_list(&behavior));
    }
    Json(list).into_response()
}

async fn tts(State(server): State<Arc<Server>>, body: axum::body::Bytes) -> Response {
    tts_inner(server, body, false).await
}

async fn tts_stream(State(server): State<Arc<Server>>, body: axum::body::Bytes) -> Response {
    tts_inner(server, body, true).await
}

async fn tts_inner(server: Arc<Server>, body: axum::body::Bytes, as_stream: bool) -> Response {
    let Ok(request) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"detail": "invalid json"}))).into_response();
    };
    *server.last_tts.lock() = Some(request.clone());
    let behavior = server.behavior.lock().clone();
    let voice = request.get("voice").and_then(Value::as_str).unwrap_or_default();
    let style = voice.rsplit(':').next().and_then(|id| id.parse::<u32>().ok());
    match (voice.split(':').next(), style) {
        (Some("voicevox"), Some(_)) => server.start_voicevox(),
        (Some("coeiroink"), Some(_)) => {
            *server.coeiroink_running.lock() = true;
            server.start_voicevox();
        }
        _ => return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"detail": "invalid voice"}))).into_response(),
    }
    if style.is_some() && style == behavior.unknown_style {
        let number = style.unwrap_or_default();
        return match behavior.error_bodies {
            // The code says it; the words need not.
            true => (StatusCode::NOT_FOUND, Json(json!({"detail": format!("VOICEVOX style id {number} is not installed"), "error": {"code": "unknown_voice", "message": format!("voice {number} is not installed")}}))).into_response(),
            false => (StatusCode::NOT_FOUND, Json(json!({"detail": format!("style {number} is not installed")}))).into_response(),
        };
    }
    if behavior.refuse_kana && request.get("kana").and_then(Value::as_bool) == Some(true) {
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"detail": {"problems": [{"position": 0, "character": "タ", "reason": "accent_notfound"}]}, "error": {"code": "invalid_kana", "message": "the kana notation does not read"}}))).into_response();
    }
    if let Some(status) = behavior.tts_status {
        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST);
        return match behavior.error_bodies {
            true => (status, Json(json!({"detail": [{"msg": "text is too long"}], "error": {"code": if status == StatusCode::NOT_FOUND { "not_found" } else { "invalid_request" }, "message": "the engine refused the text of the style it names"}}))).into_response(),
            false => (status, Json(json!({"detail": "the engine refused it"}))).into_response(),
        };
    }
    let wav = |bytes: Vec<u8>, content_type: &'static str| ([("content-type", content_type)], bytes).into_response();
    if behavior.not_a_wav {
        return wav(b"<html><body>not a sound at all, but long enough to have a header</body></html>".to_vec(), "audio/wav");
    }
    if behavior.endless_sound {
        let chunk = bytes::Bytes::from(vec![0u8; 1024 * 1024]);
        let stream = futures::stream::iter((0..40).map(move |_| Ok::<_, std::io::Error>(chunk.clone())));
        return ([("content-type", "audio/wav")], Body::from_stream(stream)).into_response();
    }
    let mut sound = wav_bytes(2_400);
    if behavior.streaming_wav || as_stream {
        sound[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        sound[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    }
    if behavior.wide_samples {
        sound[34..36].copy_from_slice(&32u16.to_le_bytes());
    }
    let ct = if behavior.wrong_content_type { "audio/mpeg" } else { "audio/wav" };
    if as_stream {
        let mid = sound.len() / 2;
        let chunks = vec![
            Ok::<_, std::io::Error>(bytes::Bytes::copy_from_slice(&sound[..mid])),
            Ok::<_, std::io::Error>(bytes::Bytes::copy_from_slice(&sound[mid..])),
        ];
        return ([("content-type", ct), ("x-stream-mode", "native")], Body::from_stream(futures::stream::iter(chunks))).into_response();
    }
    wav(sound, ct)
}

// ------------------------------------------------- the accents (sskrc/ai-router#23)

/// A 1x1 PNG, and after its end the words `what` (a reader of PNG stops at the end): which picture it is.
pub fn png_of(what: &str) -> Vec<u8> {
    let mut png = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
        0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
        0x42, 0x60, 0x82,
    ];
    png.extend_from_slice(what.as_bytes());
    png
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The phrases of 「田中太郎」 as VOICEVOX answers them in `speaker`'s voice: the pitch says the speaker
/// (5 and a hundredth of its number), so a test sees whose they are.
fn tanaka_phrases(speaker: u32) -> Value {
    let pitch = 5.0 + f64::from(speaker) / 100.0;
    let mora = |text: &str, consonant: Option<&str>, vowel: &str| json!({"text": text, "consonant": consonant, "consonant_length": consonant.map(|_| 0.05), "vowel": vowel, "vowel_length": 0.1, "pitch": pitch});
    json!([{"moras": [mora("タ", Some("t"), "a"), mora("ナ", Some("n"), "a"), mora("カ", Some("k"), "a"), mora("タ", Some("t"), "a"), mora("ロ", Some("r"), "o"), mora("ー", None, "o")], "accent": 3, "pause_mora": null, "is_interrogative": false}])
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json(json!({"detail": "Not Found"}))).into_response()
}

/// `POST /kana`: the reading of a text in the wrapper's own shape, whichever voice (VOICEVOX's
/// phonemizer: it starts VOICEVOX, never COEIROINK). A voice it does not have is `404 unknown_voice`;
/// a text with `😀` in it is a warning and no phrases.
async fn kana(State(server): State<Arc<Server>>, Json(request): Json<Value>) -> Response {
    let behavior = server.behavior.lock().clone();
    if behavior.no_accent_routes {
        return not_found();
    }
    server.last_bodies.lock().insert("/kana".to_string(), request.clone());
    let voice = request.get("voice").and_then(Value::as_str).unwrap_or_default();
    let style = voice.rsplit(':').next().and_then(|id| id.parse::<u32>().ok());
    if !(voice.starts_with("voicevox:") || voice.starts_with("coeiroink:")) || style.is_none() {
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"detail": "bad voice", "error": {"code": "invalid_request", "message": "bad voice"}}))).into_response();
    }
    if style == behavior.unknown_style {
        return (StatusCode::NOT_FOUND, Json(json!({"detail": "not installed", "error": {"code": "unknown_voice", "message": "the voice is not installed"}}))).into_response();
    }
    let text = request.get("text").and_then(Value::as_str).unwrap_or_default();
    if let Some(at) = text.chars().position(|ch| ch == '😀') {
        return Json(json!({"kana": "", "accent_phrases": [], "warnings": [{"code": "unreadable_characters", "characters": ["😀"], "positions": [at]}]})).into_response();
    }
    server.start_voicevox();
    let plain: Vec<Value> = tanaka_phrases(3)
        .as_array()
        .into_iter()
        .flatten()
        .map(|phrase| {
            let moras: Vec<Value> = phrase["moras"].as_array().into_iter().flatten().map(|mora| json!({"text": mora["text"], "consonant": mora["consonant"], "vowel": mora["vowel"]})).collect();
            json!({"moras": moras, "accent": phrase["accent"], "pause": false, "is_interrogative": false})
        })
        .collect();
    Json(json!({"kana": "タナカ'タロー", "accent_phrases": plain, "warnings": []})).into_response()
}

/// `/raw/voicevox/<path>` and `/raw/coeiroink/<path>`: the engines' own routes, as the wrapper passes
/// them on (starting the engine; VOICEVOX's and COEIROINK's own answers and errors, FastAPI's `detail`).
async fn raw(State(server): State<Arc<Server>>, axum::extract::Path((engine, path)): axum::extract::Path<(String, String)>, Query(query): Query<HashMap<String, String>>, body: axum::body::Bytes) -> Response {
    let behavior = server.behavior.lock().clone();
    if behavior.no_accent_routes {
        return not_found();
    }
    let sent: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    server.last_bodies.lock().insert(format!("/raw/{engine}/{path}"), sent.clone());
    let speaker = query.get("speaker").and_then(|id| id.parse::<u32>().ok());
    let refused_style = || (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"detail": "該当するスタイルが見つかりません"}))).into_response();
    // VOICEVOX's `Mora` (Engine 0.26.1) requires these: a request without them is its 422.
    let moras_whole = |phrases: &Value| {
        phrases.as_array().is_some_and(|phrases| {
            phrases.iter().all(|phrase| {
                phrase["moras"].as_array().is_some_and(|moras| moras.iter().chain(phrase.get("pause_mora").filter(|pause| !pause.is_null())).all(|mora| ["text", "vowel", "vowel_length", "pitch"].iter().all(|field| mora.get(*field).is_some_and(|value| !value.is_null()))))
            })
        })
    };
    let incomplete = || (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"detail": [{"msg": "Field required", "loc": ["body", 0, "moras", 0, "pitch"]}]}))).into_response();
    match (engine.as_str(), path.as_str()) {
        ("voicevox", "accent_phrases") => {
            server.start_voicevox();
            let Some(speaker) = speaker.filter(|speaker| Some(*speaker) != behavior.unknown_style) else {
                return refused_style();
            };
            if query.get("is_kana").map(String::as_str) != Some("true") || query.get("text").map(String::as_str) != Some("タナカ'タロー") {
                return (StatusCode::BAD_REQUEST, Json(json!({"detail": {"error_name": "ParseKanaError"}}))).into_response();
            }
            Json(tanaka_phrases(speaker)).into_response()
        }
        ("voicevox", "mora_data") => {
            server.start_voicevox();
            let Some(speaker) = speaker.filter(|speaker| Some(*speaker) != behavior.unknown_style) else {
                return refused_style();
            };
            if !moras_whole(&sent) {
                return incomplete();
            }
            let pitch = 5.0 + f64::from(speaker) / 100.0;
            let mut phrases = sent;
            for phrase in phrases.as_array_mut().into_iter().flatten() {
                let pause = phrase.get_mut("pause_mora").filter(|pause| !pause.is_null()).cloned();
                for mora in phrase["moras"].as_array_mut().into_iter().flatten() {
                    mora["pitch"] = json!(pitch);
                    mora["vowel_length"] = json!(0.12);
                    if mora.get("consonant").is_some_and(|consonant| !consonant.is_null()) {
                        mora["consonant_length"] = json!(0.06);
                    }
                }
                if pause.is_some() {
                    phrase["pause_mora"]["vowel_length"] = json!(0.3);
                    phrase["pause_mora"]["pitch"] = json!(0.0);
                }
            }
            Json(phrases).into_response()
        }
        ("voicevox", "synthesis") => {
            server.start_voicevox();
            if speaker.is_none() || speaker == behavior.unknown_style {
                return refused_style();
            }
            let required = ["accent_phrases", "speedScale", "pitchScale", "intonationScale", "volumeScale", "prePhonemeLength", "postPhonemeLength", "outputSamplingRate", "outputStereo"];
            if required.iter().any(|field| sent.get(field).is_none()) || !moras_whole(&sent["accent_phrases"]) {
                return incomplete();
            }
            let mut sound = wav_bytes(2_400);
            if behavior.raw_wav_not_plain {
                let extra = [b"LIST".as_slice(), &4u32.to_le_bytes(), b"INFO"].concat();
                sound = [&sound[..12], &extra, &sound[12..]].concat();
                sound[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
            }
            ([("content-type", "audio/wav")], sound).into_response()
        }
        ("voicevox", "speaker_info") => {
            server.start_voicevox();
            let uuid = query.get("speaker_uuid").cloned().unwrap_or_default();
            let Some(index) = uuid.strip_prefix("uuid-").and_then(|index| index.parse::<u64>().ok()).filter(|index| *index < behavior.voicevox_speakers as u64) else {
                return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"detail": "該当する話者が見つかりません"}))).into_response();
            };
            let base = index * 10;
            let styles: Vec<Value> = [base + 1, base + 2, base + 3000].iter().map(|id| json!({"id": id, "icon": base64_of(&png_of(&format!("icon {id}"))), "voice_samples": [base64_of(&wav_bytes(240))]})).collect();
            Json(json!({"policy": format!("# Speaker {index} の利用規約"), "portrait": base64_of(&png_of(&format!("portrait {uuid}"))), "style_infos": styles})).into_response()
        }
        ("coeiroink", "v1/speakers") => {
            *server.coeiroink_running.lock() = true;
            *server.coeiroink_starts.lock() += 1;
            Json(
                (0..behavior.coeiroink_speakers)
                    .map(|index| {
                        let id = 140 + index as u64;
                        let uuid = format!("cc31327e-{index}");
                        json!({"speakerName": format!("Character {index}"), "speakerUuid": uuid, "version": "1.0.0", "base64Portrait": base64_of(&png_of(&format!("portrait {uuid}"))),
                               "styles": [{"styleName": "のーまる", "styleId": id, "base64Icon": base64_of(&png_of(&format!("icon {id}"))), "base64Portrait": null}]})
                    })
                    .collect::<Vec<_>>(),
            )
            .into_response()
        }
        ("coeiroink", "v1/speaker_policy") => {
            *server.coeiroink_running.lock() = true;
            let uuid = query.get("speakerUuid").cloned().unwrap_or_default();
            Json(json!({"policy": format!("{uuid} の規約"), "license": "CC BY 4.0"})).into_response()
        }
        _ => (StatusCode::NOT_FOUND, Json(json!({"detail": "no such route"}))).into_response(),
    }
}

async fn unload(State(server): State<Arc<Server>>) -> Response {
    {
        let mut behavior = server.behavior.lock();
        if behavior.unload_conflicts > 0 {
            behavior.unload_conflicts -= 1;
            return (StatusCode::CONFLICT, Json(json!({"detail": "engine voicevox is busy"}))).into_response();
        }
    }
    *server.voicevox_running.lock() = false;
    *server.coeiroink_running.lock() = false;
    Json(json!({"stopped": ["voicevox", "coeiroink"]})).into_response()
}

impl MockTtsWrapper {
    pub async fn start() -> Self {
        Self::serve(None).await
    }

    /// A wrapper whose `TTS_API_KEY` is `key`.
    pub async fn start_with_key(key: &str) -> Self {
        Self::serve(Some(key.to_string())).await
    }

    async fn serve(key: Option<String>) -> Self {
        let server = Arc::new(Server { key, ..Server::default() });
        let app = axum::Router::new()
            .route("/health", get(health))
            .route("/engines", get(engines))
            .route("/speakers", get(speakers))
            .route("/tts", post(tts))
            .route("/tts/stream", post(tts_stream))
            .route("/unload", post(unload))
            .route("/kana", post(kana))
            .route("/raw/:engine/*path", get(raw).post(raw))
            .layer(axum::middleware::from_fn_with_state(server.clone(), guard))
            .with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock");
        let address = listener.local_addr().expect("the mock's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        let url = format!("http://{address}");
        // A port the system gives again is another wrapper: what was remembered of the last is not its.
        super::tts_wrapper::forget_voices(&url);
        Self { url, server }
    }

    /// The AI client the backend uses.
    pub fn client(&self) -> reqwest::Client {
        crate::http::Clients::new().expect("the AI client").ai
    }

    pub fn set(&self, behavior: WrapperBehavior) {
        *self.server.behavior.lock() = behavior;
    }

    /// How many requests reached `path` (`/health`, `/speakers`, ...).
    pub fn requests(&self, path: &str) -> usize {
        self.server.seen.lock().iter().filter(|seen| seen.path == path).count()
    }

    /// Every request, in order.
    pub fn seen(&self) -> Vec<Seen> {
        self.server.seen.lock().clone()
    }

    /// How many times VOICEVOX was started (0 until something asked for it).
    pub fn voicevox_starts(&self) -> usize {
        *self.server.voicevox_starts.lock()
    }

    pub fn voicevox_running(&self) -> bool {
        *self.server.voicevox_running.lock()
    }

    /// Start VOICEVOX as an operator or another caller would.
    pub fn start_voicevox(&self) {
        self.server.start_voicevox();
    }

    /// The last JSON body `path` (`/kana`, `/raw/voicevox/synthesis`, ...) was sent.
    pub fn last_body(&self, path: &str) -> Option<Value> {
        self.server.last_bodies.lock().get(path).cloned()
    }

    /// How many times COEIROINK was asked its own list (`/raw/coeiroink/v1/speakers`, which starts it).
    pub fn coeiroink_lists(&self) -> usize {
        *self.server.coeiroink_starts.lock()
    }

    /// The last body `/tts` was sent.
    pub fn last_tts(&self) -> Option<Value> {
        self.server.last_tts.lock().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `/speakers` for VOICEVOX starts it and is counted; COEIROINK's does not.
    #[tokio::test]
    async fn speakers_of_voicevox_start_it_and_those_of_coeiroink_do_not() {
        let mock = MockTtsWrapper::start().await;
        let get = |path: &str| mock.client().get(format!("{}{path}", mock.url)).send();
        assert_eq!(get("/speakers?engine=coeiroink").await.unwrap().status(), 200);
        assert_eq!((mock.voicevox_starts(), mock.voicevox_running()), (0, false));
        assert_eq!(get("/speakers?engine=voicevox").await.unwrap().status(), 200);
        assert_eq!((mock.voicevox_starts(), mock.voicevox_running()), (1, true));
        assert_eq!(get("/speakers").await.unwrap().status(), 200);
        assert_eq!(mock.voicevox_starts(), 1, "it was running already");
    }
}
