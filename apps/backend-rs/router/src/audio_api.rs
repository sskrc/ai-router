//! `POST /v1/audio/transcriptions` and `POST /v1/audio/speech`: OpenAI's
//! speech-to-text and text-to-speech, over the whisper service and the
//! speech engine of the table (ai-router-2026-11-01.md section 6).
//!
//! **Transcriptions.** The recording is the multipart part `file` or a file the
//! token kept (`file_id`); any sound or video (the service finds the sound track
//! and cuts it into windows itself, whatever the length). The answer is
//! OpenAI's: `json` (`{"text"}`), `text`, `verbose_json` (with the language, the
//! length and the segments with their times in seconds), `srt` and `vtt`.
//! What whisper cannot be asked (`language`, `prompt`, `temperature`, word
//! times) is read and left out, and said in `X-AI-Ignored`. What was
//! transcribed is remembered by the recording's hash for the token that had it
//! done, so the same file is not transcribed twice (`files::memo_get`).
//!
//! **Speech.** `input` is cut at the ends of sentences into pieces the engine
//! takes, read piece by piece, and joined into one WAV. `voice` is one of the
//! engine's, and with none named a row whose engine has the voice is the one
//! that reads (`engine_info`); the answer is PCM WAV (`response_format` may be `wav` only).
//! A wrapper row also takes its settings (`pitch`, `intonation`, `volume`, the silences before and
//! after the voice `pre_phoneme_length` and `post_phoneme_length`, `kana`),
//! the same for every piece; a text in kana notation is not cut (a cut in the middle of
//! the notation breaks its accents) and is one piece or `input_too_long`. A row of another
//! engine leaves them out and says so in `X-AI-Ignored` (`GET /v1/engines` says which
//! fields the answering engines take, `tts.params`).

use crate::api::{ApiError, AppState, Principal};
use crate::calls::{upstream_failed, Call, Wanted};
use crate::chat_request::invalid;
use crate::engine_info::Need;
use crate::inputs::{read_form, FormLimits, Input};
use crate::policy::ServiceKind;
use crate::sniff::Kind;
use crate::speech_text;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use ai_router_core::ai_service_client::heavy::SPEECH_TEXT_MAX_CHARS;
use ai_router_core::ai_service_client::speech::{ReadingSettings, SpeechEngine, INTONATION, PHONEME_LENGTH, PITCH, SPEED, VOLUME};
use ai_router_core::ai_service_client::tts_wrapper::accent::{self, AccentPhrase};
use ai_router_core::ai_service_client::{
    tts_wrapper, AiService, SpeechRequest, TranscribeOptions, TranscribeStreamEvent, Voice,
};
use ai_router_core::transcription::{TranscriptionChunk, TranscriptionResult};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::time::Duration;
use tokio::sync::mpsc;

/// How long a call waits for its engine's turn: a recording and a reading are
/// something a person waits for, but not for ever.
const ENGINE_WAIT: Duration = Duration::from_secs(600);
/// How long a transcription may take at the service (the service's own limit
/// is longer for a long recording; a caller that goes away ends it sooner).
const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(3600);
/// How long one piece of a reading may take.
const PIECE_TIMEOUT: Duration = Duration::from_secs(120);
/// What the first piece of a reading by the wrapper is given more: its call may start VOICEVOX (or both
/// engines), which takes up to 120 seconds, and the synthesis comes after.
const WRAPPER_START_ALLOWANCE: Duration = Duration::from_secs(120);
/// How long the engine may take to list its voices.
const VOICES_TIMEOUT: Duration = Duration::from_secs(30);
/// The most characters one reading takes (OpenAI's own limit).
pub const SPEECH_INPUT_MAX_CHARS: usize = 4096;
/// How long piece `index` of a reading may take: the first piece of the wrapper's is given the time of
/// an engine's start besides; every other piece, and every other engine, [`PIECE_TIMEOUT`].
fn piece_timeout(wrapper: bool, index: usize) -> Duration {
    match wrapper && index == 0 {
        true => PIECE_TIMEOUT + WRAPPER_START_ALLOWANCE,
        false => PIECE_TIMEOUT,
    }
}

/// The route of a transcription takes a body as large as a file may be.
pub fn transcription_body_limit(state: &AppState) -> usize {
    state.files.config().max_file_bytes() as usize + (1 << 20)
}

const FORMATS: [&str; 5] = ["json", "text", "verbose_json", "srt", "vtt"];

pub async fn transcriptions(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, request: Request) -> Result<Response, ApiError> {
    let token = principal.0;
    if !token.policy.allows_service(ServiceKind::Whisper) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    let mut form = read_form(&state, &token.id, request, FormLimits { file_fields: &["file"], max_files: 1, max_total: state.files.config().max_file_bytes(), long_texts: &[] }).await?;
    let format = form.text("response_format").unwrap_or("json").to_string();
    if !FORMATS.contains(&format.as_str()) {
        return Err(invalid("unsupported_response_format"));
    }
    let stream = match form.text("stream").map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("false") => false,
        Some("true") => true,
        Some(_) => return Err(invalid("invalid_stream")),
    };
    if stream && !matches!(format.as_str(), "json" | "verbose_json") {
        return Err(invalid("unsupported_response_format"));
    }
    let language = form.text("language").map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let prompt = form.text("prompt").map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    // What whisper is not asked: said, not done.
    let mut ignored: Vec<&str> = ["temperature"].into_iter().filter(|field| form.text(field).is_some()).collect();
    if form.texts_of("timestamp_granularities[]").contains(&"word") || form.texts_of("timestamp_granularities").contains(&"word") {
        ignored.push("timestamp_granularities");
    }
    let input = Input::of_form(&mut form, "file")?;
    input.must_be(&[Kind::Audio, Kind::Video])?;
    let (model, priority) = (form.text("model").map(str::to_string), form.text("priority").map(str::to_string));
    let call = Call::begin(&state, &token, &headers, Wanted { model: model.as_deref(), priority: priority.as_deref(), ..Wanted::of(ServiceKind::Whisper) }).await?;

    // The same recording from the same token, by the same row and options: what was made.
    let key = match (&language, &prompt) {
        (None, None) => format!("{}:{}", input.sha256, call.row_id),
        _ => format!("{}:{}:{:?}:{:?}", input.sha256, call.row_id, language, prompt),
    };
    let remembered = state.files.memo_get(&call.owner, "transcription", &key).await.and_then(|note| serde_json::from_value::<TranscriptionResult>(note).ok());

    if stream {
        let verbose = format == "verbose_json";
        if let Some(transcript) = remembered {
            let (tx, rx) = mpsc::channel(32);
            tokio::spawn(async move {
                emit_transcript_sse(&tx, &transcript, verbose).await;
            });
            return Ok(call.answer(sse_response(rx)?, &ignored));
        }
        let turn = call.engage(&state, ENGINE_WAIT).await?;
        let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
        let opts = TranscribeOptions { language: language.as_deref(), prompt: prompt.as_deref() };
        let mut upstream_rx = service
            .transcribe_stream(&input.path, &input.sent_as("audio"), &opts, TRANSCRIBE_TIMEOUT)
            .await
            .map_err(|error| upstream_failed(&call.row, &error))?;
        let (tx, rx) = mpsc::channel(32);
        let state_bg = state.clone();
        let owner = call.owner.clone();
        let policy = token.policy.clone();
        let row = call.row.clone();
        let sse = sse_response(rx)?;
        let response = call.answer(sse, &ignored);
        tokio::spawn(async move {
            // The call (the token's place among its running calls, and its window's) is held
            // until the stream ends, as a completion's is: not let go when the answer starts
            // (issue-audit-fixes-2026-11-24.md).
            let _call = call;
            let _turn = turn;
            let _input = input;
            while let Some(event) = upstream_rx.recv().await {
                match event {
                    Ok(TranscribeStreamEvent::Delta { delta, chunk }) => {
                        let frame = delta_sse_frame(&delta, chunk.as_ref(), verbose);
                        if tx.send(frame).await.is_err() {
                            return;
                        }
                    }
                    Ok(TranscribeStreamEvent::Done(made)) => {
                        state_bg.files.memo_put(&owner, &policy, "transcription", &key, &serde_json::to_value(&made).unwrap_or(Value::Null)).await;
                        let _ = tx.send(done_sse_frame(&made, verbose)).await;
                        return;
                    }
                    Err(error) => {
                        let _ = upstream_failed(&row, &error);
                        let _ = tx.send(sse_frame("error", &json!({"error": {"code": "upstream_error", "message": "upstream_error"}}))).await;
                        return;
                    }
                }
            }
        });
        return Ok(response);
    }

    let transcript = match remembered {
        Some(transcript) => transcript,
        None => {
            let _turn = call.engage(&state, ENGINE_WAIT).await?;
            let service = AiService::for_row(state.serving.http.ai.clone(), &call.row);
            let opts = TranscribeOptions { language: language.as_deref(), prompt: prompt.as_deref() };
            let made: TranscriptionResult = service
                .transcribe(&input.path, &input.sent_as("audio"), &opts, TRANSCRIBE_TIMEOUT)
                .await
                .map_err(|error| upstream_failed(&call.row, &error))?;
            state.files.memo_put(&call.owner, &token.policy, "transcription", &key, &serde_json::to_value(&made).unwrap_or(Value::Null)).await;
            made
        }
    };
    Ok(call.answer(transcript_response(&format, &transcript), &ignored))
}

fn sse_frame(event: &str, data: &Value) -> Bytes {
    Bytes::from(format!("event: {event}\ndata: {data}\n\n"))
}

fn delta_sse_frame(delta: &str, chunk: Option<&TranscriptionChunk>, verbose: bool) -> Bytes {
    let mut body = json!({"type": "transcript.text.delta", "delta": delta});
    if verbose {
        if let Some(chunk) = chunk {
            body["start"] = json!(chunk.start);
            body["end"] = json!(chunk.end);
            if let Some(avg_logprob) = chunk.avg_logprob {
                body["avg_logprob"] = json!(avg_logprob);
            }
            if let Some(no_speech_prob) = chunk.no_speech_prob {
                body["no_speech_prob"] = json!(no_speech_prob);
            }
        }
    }
    sse_frame("transcript.text.delta", &body)
}

fn done_sse_frame(transcript: &TranscriptionResult, verbose: bool) -> Bytes {
    let mut body = json!({"type": "transcript.text.done", "text": transcript.text});
    if verbose {
        let duration = transcript.chunks.iter().map(|chunk| chunk.end).fold(0.0, f64::max);
        body["language"] = json!(transcript.language);
        body["duration"] = json!(duration);
        body["segments"] = json!(verbose_segments(transcript));
    }
    sse_frame("transcript.text.done", &body)
}

async fn emit_transcript_sse(tx: &mpsc::Sender<Bytes>, transcript: &TranscriptionResult, verbose: bool) {
    if transcript.chunks.is_empty() {
        if !transcript.text.is_empty() && tx.send(delta_sse_frame(&transcript.text, None, verbose)).await.is_err() {
            return;
        }
    } else {
        for chunk in &transcript.chunks {
            if tx.send(delta_sse_frame(&chunk.text, Some(chunk), verbose)).await.is_err() {
                return;
            }
        }
    }
    let _ = tx.send(done_sse_frame(transcript, verbose)).await;
}

fn sse_response(rx: mpsc::Receiver<Bytes>) -> Result<Response, ApiError> {
    let stream = futures::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|frame| (Ok::<Bytes, Infallible>(frame), rx))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-accel-buffering", "no")
        .body(Body::from_stream(stream))
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal"))
}

fn verbose_segments(transcript: &TranscriptionResult) -> Vec<Value> {
    transcript
        .chunks
        .iter()
        .enumerate()
        .map(|(id, chunk)| {
            let mut seg = json!({"id": id, "start": chunk.start, "end": chunk.end, "text": chunk.text});
            if let Some(avg_logprob) = chunk.avg_logprob {
                seg["avg_logprob"] = json!(avg_logprob);
            }
            if let Some(no_speech_prob) = chunk.no_speech_prob {
                seg["no_speech_prob"] = json!(no_speech_prob);
            }
            seg
        })
        .collect()
}

/// A time as `HH:MM:SS` with a separator before the milliseconds.
fn clock(seconds: f64, separator: char) -> String {
    let millis = (seconds.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{separator}{:03}", millis / 3_600_000, millis / 60_000 % 60, millis / 1000 % 60, millis % 1000)
}

fn transcript_response(format: &str, transcript: &TranscriptionResult) -> Response {
    let plain = |text: String, content_type: &'static str| ([(header::CONTENT_TYPE, HeaderValue::from_static(content_type))], text).into_response();
    match format {
        "text" => plain(transcript.text.clone(), "text/plain; charset=utf-8"),
        "srt" => {
            let body: String = transcript
                .chunks
                .iter()
                .enumerate()
                .map(|(index, chunk)| format!("{}\n{} --> {}\n{}\n\n", index + 1, clock(chunk.start, ','), clock(chunk.end, ','), chunk.text.trim()))
                .collect();
            plain(body, "text/plain; charset=utf-8")
        }
        "vtt" => {
            let body: String = transcript.chunks.iter().map(|chunk| format!("{} --> {}\n{}\n\n", clock(chunk.start, '.'), clock(chunk.end, '.'), chunk.text.trim())).collect();
            plain(format!("WEBVTT\n\n{body}"), "text/vtt; charset=utf-8")
        }
        "verbose_json" => {
            let segments = verbose_segments(transcript);
            let duration = transcript.chunks.iter().map(|chunk| chunk.end).fold(0.0, f64::max);
            Json(json!({"task": "transcribe", "language": transcript.language, "duration": duration, "text": transcript.text, "segments": segments, "warnings": transcript.warnings})).into_response()
        }
        _ => Json(json!({"text": transcript.text})).into_response(),
    }
}

// ---------------------------------------------------------------- speech

struct Reading {
    model: Option<String>,
    priority: Option<String>,
    /// The text, or none when the reading is of `phrases`.
    input: String,
    /// Accent phrases a caller edited (`accent_phrases`, sskrc/ai-router#23 B), read instead of `input`.
    phrases: Option<Vec<AccentPhrase>>,
    voice: Option<String>,
    speed: f32,
    stream: bool,
    /// The wrapper's settings; a row of another engine leaves them out (`X-AI-Ignored`).
    settings: ReadingSettings,
}

fn parse_reading(body: &Bytes) -> Result<Reading, ApiError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| invalid("invalid_json"))?;
    let text = |field: &str| value.get(field).filter(|value| !value.is_null()).map(|value| value.as_str().map(|text| text.trim().to_string()).ok_or_else(|| invalid("invalid_request"))).transpose();
    // `input` or `accent_phrases`, one of them.
    let phrases = match value.get("accent_phrases").filter(|phrases| !phrases.is_null()) {
        None => None,
        Some(phrases) => Some(accent::phrases_of(phrases).map_err(|why| invalid("invalid_accent_phrases").detail(why))?),
    };
    let input = match (value.get("input").filter(|input| !input.is_null()), &phrases) {
        (Some(_), Some(_)) => return Err(invalid("invalid_input").detail("input or accent_phrases, not both".to_string())),
        (None, Some(_)) => String::new(),
        (input, None) => input.and_then(Value::as_str).map(str::trim).filter(|input| !input.is_empty()).ok_or_else(|| invalid("invalid_input"))?.to_string(),
    };
    if input.chars().count() > SPEECH_INPUT_MAX_CHARS {
        return Err(invalid("input_too_long"));
    }
    let speed = match value.get("speed").filter(|speed| !speed.is_null()) {
        None => 1.0,
        Some(speed) => speed.as_f64().filter(|speed| SPEED.contains(*speed)).ok_or_else(|| invalid("invalid_speed"))? as f32,
    };
    // The wrapper's settings, each in the range the wrapper takes; not the wrapper's row, not asked.
    let setting = |field: &str, range: ai_router_core::ai_service_client::speech::SettingRange, code: &'static str| match value.get(field).filter(|setting| !setting.is_null()) {
        None => Ok(None),
        Some(setting) => setting.as_f64().filter(|number| range.contains(*number)).map(Some).ok_or_else(|| invalid(code)),
    };
    let kana = match value.get("kana").filter(|kana| !kana.is_null()) {
        None => false,
        Some(kana) => kana.as_bool().ok_or_else(|| invalid("invalid_request"))?,
    };
    if kana && phrases.is_some() {
        return Err(invalid("invalid_request").detail("kana is of an input, not of accent_phrases".to_string()));
    }
    let stream = match value.get("stream").filter(|stream| !stream.is_null()) {
        None => false,
        Some(stream) => stream.as_bool().ok_or_else(|| invalid("invalid_stream"))?,
    };
    let settings = ReadingSettings {
        pitch: setting("pitch", PITCH, "invalid_pitch")?,
        intonation: setting("intonation", INTONATION, "invalid_intonation")?,
        volume: setting("volume", VOLUME, "invalid_volume")?,
        pre_phoneme_length: setting("pre_phoneme_length", PHONEME_LENGTH, "invalid_phoneme_length")?,
        post_phoneme_length: setting("post_phoneme_length", PHONEME_LENGTH, "invalid_phoneme_length")?,
        kana,
    };
    // The engine's own sound is WAV; the other formats OpenAI offers are not made.
    if let Some(format) = text("response_format")?.filter(|format| !format.is_empty()) {
        if format != "wav" {
            return Err(invalid("unsupported_response_format"));
        }
    }
    Ok(Reading { model: text("model")?, priority: text("priority")?, input, phrases, voice: text("voice")?.filter(|voice| !voice.is_empty()), speed, stream, settings })
}

fn map_speech_error(row: &ai_router_core::config::AiEndpoint, error: &str) -> ApiError {
    match (tts_wrapper::is_voice_refusal(error), tts_wrapper::is_kana_refusal(error)) {
        (true, _) => invalid("unknown_voice"),
        (_, true) => kana_refused(error),
        _ => upstream_failed(row, error),
    }
}

/// The most characters of the sentence an `invalid_kana` says in `error.detail`.
const KANA_DETAIL_MAX_CHARS: usize = 300;

/// `422 invalid_kana` with where the notation does not read: `error.problems` (each `position`,
/// `character`, `reason`, as the wrapper's `/kana/check` says them, checked by the core) for a screen
/// to mark, and the same as a line for people in `error.detail` (sskrc/ai-router#23 C).
fn kana_refused(error: &str) -> ApiError {
    let problems = tts_wrapper::kana_problems(error);
    let refused = ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_kana").problems(json!(problems));
    if problems.is_empty() {
        return refused;
    }
    let said = problems
        .iter()
        .map(|problem| match &problem.character {
            Some(character) => format!("{} at {} ({character})", problem.reason, problem.position),
            None => format!("{} at {}", problem.reason, problem.position),
        })
        .collect::<Vec<_>>()
        .join("; ");
    refused.detail(said.chars().take(KANA_DETAIL_MAX_CHARS).collect())
}

/// The voice a reading (or its accents) is in. The wrapper's VOICEVOX list is known only while VOICEVOX
/// runs, and asking for it starts it: a voice of the form `voicevox.<number>` is taken as it is (the
/// wrapper says if it does not know it), and no list is asked. Any other voice must be of the list. With
/// none named, the first of the list is the voice.
async fn voice_of(service: &SpeechEngine, wanted: Option<&str>, row: &ai_router_core::config::AiEndpoint) -> Result<Voice, ApiError> {
    if let (SpeechEngine::Wrapper(_), Some(wanted)) = (service, wanted) {
        if tts_wrapper::is_voicevox_voice(wanted) {
            return Ok(Voice::plain(wanted, wanted, "ja"));
        }
    }
    let voices = service.voices(VOICES_TIMEOUT).await.map_err(|error| upstream_failed(row, &error))?;
    match wanted {
        Some(wanted) => voices.into_iter().find(|voice| voice.id == wanted).ok_or_else(|| invalid("unknown_voice")),
        None => voices.into_iter().next().ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error")),
    }
}

/// Forward a single piece's WAV stream into `tx`, stripping its WAV header when `strip_header` is true.
async fn forward_wav_piece(mut piece_rx: mpsc::Receiver<Result<Bytes, String>>, tx: &mpsc::Sender<Result<Bytes, Infallible>>, row: &ai_router_core::config::AiEndpoint, strip_header: bool) -> bool {
    let mut header_buf = if strip_header { Some(Vec::new()) } else { None };
    while let Some(item) = piece_rx.recv().await {
        match item {
            Ok(bytes) => {
                if bytes.is_empty() {
                    continue;
                }
                if let Some(buf) = header_buf.as_mut() {
                    buf.extend_from_slice(&bytes);
                    if let Some(offset) = speech_text::wav_data_offset(buf) {
                        let tail = Bytes::copy_from_slice(&buf[offset..]);
                        header_buf = None;
                        if !tail.is_empty() && tx.send(Ok(tail)).await.is_err() {
                            return false;
                        }
                    }
                    continue;
                }
                if tx.send(Ok(bytes)).await.is_err() {
                    return false;
                }
            }
            Err(error) => {
                let _ = upstream_failed(row, &error);
                return false;
            }
        }
    }
    true
}

pub async fn speech(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    let reading = parse_reading(&body)?;
    drop(body);
    let call = Call::begin(&state, &token, &headers, Wanted { model: reading.model.as_deref(), priority: reading.priority.as_deref(), need: reading.voice.as_deref().map(Need::Voice), ..Wanted::of(ServiceKind::Tts) }).await?;
    // By the row's family: the protocols' engine or the VOICEVOX/COEIROINK wrapper.
    let service = SpeechEngine::for_row(state.serving.http.ai.clone(), &call.row).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
    if let Some(phrases) = &reading.phrases {
        return speech_of_phrases(&state, call, &service, &reading, phrases).await;
    }
    let turn = call.engage(&state, ENGINE_WAIT).await?;
    // The reading's settings are the wrapper's: another engine has no pitch, intonation or
    // volume to set and reads no kana notation, so they are left out of the reading (a text
    // in kana notation is read as plain text) and the caller is told which (`X-AI-Ignored`),
    // the way a field whisper cannot be asked is.
    let wrapper = matches!(service, SpeechEngine::Wrapper(_));
    let (settings, ignored) = match wrapper {
        true => (reading.settings, Vec::new()),
        false => (ReadingSettings::default(), reading.settings.asked()),
    };
    let voice = voice_of(&service, reading.voice.as_deref(), &call.row).await?;
    // A text in kana notation is one piece: a cut in the middle of the notation breaks its accents.
    let pieces = match settings.kana {
        true if reading.input.chars().count() > SPEECH_TEXT_MAX_CHARS => return Err(invalid("input_too_long")),
        true => vec![reading.input.clone()],
        false => speech_text::pieces(&reading.input, SPEECH_TEXT_MAX_CHARS),
    };
    if reading.stream {
        let mut iter = pieces.into_iter();
        let first_piece = iter.next().ok_or_else(|| invalid("invalid_input"))?;
        let first_request = SpeechRequest { text: &first_piece, voice: &voice.id, speed: reading.speed, lang: &voice.lang };
        let mut first_rx = service
            .speech_stream(&first_request, &settings, piece_timeout(wrapper, 0))
            .await
            .map_err(|error| map_speech_error(&call.row, &error))?;
        let rest: Vec<String> = iter.collect();
        let first_chunk = match first_rx.recv().await {
            Some(Ok(bytes)) => {
                if !rest.is_empty() {
                    let mut patched = bytes.to_vec();
                    speech_text::patch_streaming_wav_header(&mut patched);
                    Bytes::from(patched)
                } else {
                    bytes
                }
            }
            Some(Err(error)) => return Err(map_speech_error(&call.row, &error)),
            None => return Err(ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error")),
        };
        let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(16);
        let row = call.row.clone();
        let response = ([(header::CONTENT_TYPE, HeaderValue::from_static("audio/wav"))], Body::from_stream(futures::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|item| (item, rx)) }))).into_response();
        let answer = call.answer(response, &ignored);
        tokio::spawn(async move {
            // Held until the stream ends, as the transcription's (issue-audit-fixes-2026-11-24.md).
            let _call = call;
            let _turn = turn;
            if tx.send(Ok(first_chunk)).await.is_err() {
                return;
            }
            if !forward_wav_piece(first_rx, &tx, &row, false).await {
                return;
            }
            for (offset, piece) in rest.into_iter().enumerate() {
                let request = SpeechRequest { text: &piece, voice: &voice.id, speed: reading.speed, lang: &voice.lang };
                match service.speech_stream(&request, &settings, piece_timeout(wrapper, offset + 1)).await {
                    Ok(piece_rx) => {
                        if !forward_wav_piece(piece_rx, &tx, &row, true).await {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = upstream_failed(&row, &error);
                        return;
                    }
                }
            }
        });
        return Ok(answer);
    }

    let _turn = turn;
    let mut sounds = Vec::new();
    for (index, piece) in pieces.into_iter().enumerate() {
        let request = SpeechRequest { text: &piece, voice: &voice.id, speed: reading.speed, lang: &voice.lang };
        // A style the wrapper says is not there is the caller's mistake (`unknown_voice`), and a
        // kana notation it refuses is the caller's too (`422 invalid_kana`); neither is the engine's failure.
        let sound = service.speech(&request, &settings, piece_timeout(wrapper, index)).await.map_err(|error| map_speech_error(&call.row, &error))?;
        sounds.push(sound);
    }
    let sound = speech_text::join(&sounds).map_err(|error| upstream_failed(&call.row, &error))?;
    let response = ([(header::CONTENT_TYPE, HeaderValue::from_static("audio/wav"))], sound).into_response();
    Ok(call.answer(response, &ignored))
}

// ---------------------------------------------------------------- accents (sskrc/ai-router#23)

/// A reading of accent phrases a caller edited (`accent_phrases` instead of `input`): only the wrapper
/// reads them (another engine's row is `400 accent_not_supported`, before it is waited for). A VOICEVOX
/// voice takes every mora's pitch and lengths; a COEIROINK voice takes the accents only, and the pitch and
/// lengths that were sent are said in `X-AI-Ignored`. The sound is made whole: with `stream: true` it is
/// answered at once when made, as a protocol engine's is.
async fn speech_of_phrases(state: &AppState, call: Call, service: &SpeechEngine, reading: &Reading, phrases: &[AccentPhrase]) -> Result<Response, ApiError> {
    let SpeechEngine::Wrapper(wrapper) = service else {
        return Err(invalid("accent_not_supported"));
    };
    let _turn = call.engage(state, ENGINE_WAIT).await?;
    let voice = voice_of(service, reading.voice.as_deref(), &call.row).await?;
    let coeiroink = voice.id.starts_with("coeiroink.");
    // COEIROINK's reading is the phrases' notation, one piece of the wrapper's.
    if coeiroink && accent::create_kana(phrases).chars().count() > SPEECH_TEXT_MAX_CHARS {
        return Err(invalid("input_too_long"));
    }
    let ignored: Vec<&str> = match coeiroink {
        true => [
            ("accent_phrases.moras.pitch", phrases.iter().flat_map(|phrase| &phrase.moras).any(|mora| mora.pitch.is_some())),
            ("accent_phrases.moras.vowel_length", phrases.iter().flat_map(|phrase| phrase.moras.iter().chain(phrase.pause_mora.iter())).any(|mora| mora.vowel_length.is_some())),
            ("accent_phrases.moras.consonant_length", phrases.iter().flat_map(|phrase| &phrase.moras).any(|mora| mora.consonant_length.is_some())),
        ]
        .into_iter()
        .filter_map(|(field, said)| said.then_some(field))
        .collect(),
        false => Vec::new(),
    };
    let sound = wrapper.speech_of_phrases(phrases, &voice.id, reading.speed, &reading.settings, piece_timeout(true, 0)).await.map_err(|error| map_speech_error(&call.row, &error))?;
    let response = ([(header::CONTENT_TYPE, HeaderValue::from_static("audio/wav"))], sound).into_response();
    Ok(call.answer(response, &ignored))
}

/// `POST /v1/audio/accent-phrases`: what a text reads as in a voice — its accent phrases (VOICEVOX's
/// shape), its AquesTalk-style notation, and what of it no engine reads — for an editor of a reading's
/// accents to start from (and give back to `POST /v1/audio/speech` as `accent_phrases`). Only the
/// VOICEVOX/COEIROINK wrapper reads accents: another engine's row is `400 accent_not_supported`. It
/// starts VOICEVOX, so it takes the row's turn as a reading does, with the time of a start.
pub async fn accent_phrases(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    let value: Value = serde_json::from_slice(&body).map_err(|_| invalid("invalid_json"))?;
    drop(body);
    let text = |field: &str| value.get(field).filter(|value| !value.is_null()).map(|value| value.as_str().map(|text| text.trim().to_string()).ok_or_else(|| invalid("invalid_request"))).transpose();
    let input = value.get("input").and_then(Value::as_str).map(str::trim).filter(|input| !input.is_empty()).ok_or_else(|| invalid("invalid_input"))?.to_string();
    // One reading is one piece of the wrapper's: no more than it reads at once.
    if input.chars().count() > SPEECH_TEXT_MAX_CHARS {
        return Err(invalid("input_too_long"));
    }
    let (model, priority, wanted) = (text("model")?, text("priority")?, text("voice")?.filter(|voice| !voice.is_empty()));
    let call = Call::begin(&state, &token, &headers, Wanted { model: model.as_deref(), priority: priority.as_deref(), need: wanted.as_deref().map(Need::Voice), ..Wanted::of(ServiceKind::Tts) }).await?;
    let service = SpeechEngine::for_row(state.serving.http.ai.clone(), &call.row).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
    if !matches!(service, SpeechEngine::Wrapper(_)) {
        return Err(invalid("accent_not_supported"));
    }
    let _turn = call.engage(&state, ENGINE_WAIT).await?;
    let voice = voice_of(&service, wanted.as_deref(), &call.row).await?;
    let SpeechEngine::Wrapper(wrapper) = &service else {
        return Err(invalid("accent_not_supported"));
    };
    let read = wrapper.accent_phrases(&input, &voice.id, piece_timeout(true, 0)).await.map_err(|error| map_speech_error(&call.row, &error))?;
    let mut answer = serde_json::to_value(&read).unwrap_or(Value::Null);
    answer["voice"] = json!(voice.id);
    Ok(call.answer(Json(answer).into_response(), &[]))
}

/// What of a voice's character is asked (`GET /v1/audio/voices/{id}/<what>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceWanted {
    Icon,
    Portrait,
    Policy,
}

pub async fn voice_icon(state: State<AppState>, principal: Extension<Principal>, headers: HeaderMap, id: axum::extract::Path<String>) -> Result<Response, ApiError> {
    voice_face(state, principal, headers, id, FaceWanted::Icon).await
}

pub async fn voice_portrait(state: State<AppState>, principal: Extension<Principal>, headers: HeaderMap, id: axum::extract::Path<String>) -> Result<Response, ApiError> {
    voice_face(state, principal, headers, id, FaceWanted::Portrait).await
}

pub async fn voice_policy(state: State<AppState>, principal: Extension<Principal>, headers: HeaderMap, id: axum::extract::Path<String>) -> Result<Response, ApiError> {
    voice_face(state, principal, headers, id, FaceWanted::Policy).await
}

/// `GET /v1/audio/voices/{id}/icon`, `/portrait` (PNG) and `/policy` (JSON): a voice's style's icon, its
/// character's portrait, and the character's terms of use as its engine says them (sskrc/ai-router#23 D), for
/// a screen that offers the voices with their faces and shows the credits they ask for. The router passes the
/// terms on and does not judge them. Only the VOICEVOX/COEIROINK wrapper's voices have them (another
/// engine's voice is `404 not_found`, as is a picture its engine does not have). What was read is remembered
/// ([`tts_wrapper::faces`]): a voice whose character is remembered is answered without its engine's turn;
/// one that is not takes the row's turn, as a reading does (asking starts the engine). Like every answer to a
/// token, it is `Cache-Control: no-store`: a screen keeps the pictures it shows itself.
async fn voice_face(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, axum::extract::Path(id): axum::extract::Path<String>, wanted: FaceWanted) -> Result<Response, ApiError> {
    let token = principal.0;
    let not_found = || ApiError::new(StatusCode::NOT_FOUND, "not_found");
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-')) {
        return Err(invalid("unknown_voice"));
    }
    let terms = wanted == FaceWanted::Policy;
    let need = || Wanted { need: Some(Need::Voice(&id)), ..Wanted::of(ServiceKind::Tts) };
    // A character the router remembers is answered with no place among the token's calls: a screen asks for
    // many pictures at once, and none of these reaches the engine.
    let row = Call::row_for(&state, &token, need()).await?;
    let Some(SpeechEngine::Wrapper(wrapper)) = SpeechEngine::for_row(state.serving.http.ai.clone(), &row) else {
        return Err(not_found());
    };
    // The voice with its character: as the last round found it, else as the wrapper lists it now.
    let known = state.liveness.engines().voice(&row, &id).filter(|voice| voice.speaker_uuid.is_some());
    if let Some(face) = known.as_ref().and_then(|voice| wrapper.remembered_face(voice, terms)) {
        let mut response = face_response(&face, wanted, &id)?;
        if let Ok(value) = HeaderValue::from_str(row.id.as_deref().unwrap_or_default()) {
            response.headers_mut().insert(ai_router_client::extensions::ROW, value);
        }
        return Ok(response);
    }
    // Not remembered: asked of the engine, with the row's turn (asking starts it), on the row the call goes to.
    let call = Call::begin(&state, &token, &headers, need()).await?;
    let Some(SpeechEngine::Wrapper(wrapper)) = SpeechEngine::for_row(state.serving.http.ai.clone(), &call.row) else {
        return Err(not_found());
    };
    let _turn = call.engage(&state, ENGINE_WAIT).await?;
    let voice = match state.liveness.engines().voice(&call.row, &id).filter(|voice| voice.speaker_uuid.is_some()) {
        Some(voice) => voice,
        None => wrapper.voice(&id, VOICES_TIMEOUT).await.map_err(|error| upstream_failed(&call.row, &error))?.ok_or_else(|| invalid("unknown_voice"))?,
    };
    if voice.speaker_uuid.is_none() {
        return Err(not_found());
    }
    let face = wrapper.face(&voice, terms, piece_timeout(true, 0)).await.map_err(|error| upstream_failed(&call.row, &error))?;
    Ok(call.answer(face_response(&face, wanted, &id)?, &[]))
}

/// The answer of what was asked of a voice's character: the style's icon or the character's portrait (PNG), or its
/// terms (JSON). A picture its engine does not have is `404 not_found`.
fn face_response(face: &tts_wrapper::faces::Face, wanted: FaceWanted, id: &str) -> Result<Response, ApiError> {
    let png = |bytes: Option<&Vec<u8>>| -> Result<Response, ApiError> {
        let bytes = bytes.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "not_found"))?.clone();
        Ok(([(header::CONTENT_TYPE, HeaderValue::from_static("image/png"))], bytes).into_response())
    };
    match wanted {
        FaceWanted::Icon => {
            let style = id.split_once('.').and_then(|(_, number)| number.parse::<u32>().ok());
            png(style.and_then(|style| face.icons.get(&style)))
        }
        FaceWanted::Portrait => png(face.portrait.as_ref()),
        FaceWanted::Policy => {
            let terms = face.terms.clone().unwrap_or_default();
            Ok(Json(json!({"voice": id, "policy": terms.policy, "license": terms.license})).into_response())
        }
    }
}

#[cfg(test)]
mod tests;
