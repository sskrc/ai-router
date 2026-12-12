//! The long jobs (router-holds-no-files-2026-11-20.md J3, J4): a separation, a song, a
//! cover, an upscale, a video, a 3D mesh. One request does it all: the input files go in the
//! request, and the answer is a stream that tells how far the job is, carries each file it
//! made as it is made, and ends with `Done` or `Failed`. The router keeps nothing of it.

use crate::client::RouterClient;
use crate::error::{Error, Result};
use crate::extensions::class_name;
use crate::mixed::{Mixed, Piece};
use ai_contract::ai_services::Family;
use ai_contract::lease::LeaseClass;
use bytes::Bytes;
use futures_util::Stream;
use reqwest::multipart::{Form, Part};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::mpsc;

/// How long the router may take to begin its answer: the input is sent first, and what can be checked
/// is checked, before the stream starts.
const HEAD_WAIT: Duration = Duration::from_secs(30 * 60);
/// How long the stream may be silent before it is given up on. The router says it is alive every
/// 15 seconds; a stream that says nothing for four times that is cut.
const IDLE_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Separation,
    Music,
    Cover,
    Upscale,
    /// A picture from a prompt: an `image-gen` engine.
    Image,
    /// A video with its sound, from a prompt and, optionally, a first picture
    /// (the input `input`): a `hyperflow` engine.
    Video,
    /// A 3D mesh from a picture (the input `input`): a `triposr` engine.
    Mesh,
}

/// Where a job is, as the router says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// Waiting for its turn (the engine's, or the GPU's).
    Queued,
    /// Its model is being loaded.
    Loading,
    Running,
}

/// What a job is asked for. `params` is the kind's own (`docs/ai-router.md`,
/// the table of the jobs).
#[derive(Debug, Clone, PartialEq)]
pub struct JobRequest {
    pub kind: JobKind,
    /// A row's id or model name; none lets the router pick a row of the kind.
    pub model: Option<String>,
    /// The family of engine that makes a song (`music-gen`, `yue2-turbo`):
    /// none takes any the token may use (a cover is YuE2-Turbo's alone). The
    /// router picks the row among those of the family, one that takes what is asked.
    pub engine: Option<Family>,
    /// The kind of engine by its name in the router's table (`ace-step`, `music-gen`): only its
    /// rows are given the job. Sent as `engine`, in place of [`Self::engine`] (a family names
    /// every kind that speaks its protocol only on a router before 0.13.0; since then `engine`
    /// is read as the kind's name, and a family's name is the name of its first kind).
    pub service: Option<String>,
    pub params: Value,
    pub class: Option<LeaseClass>,
}

impl JobRequest {
    pub fn new(kind: JobKind) -> Self {
        Self { kind, model: None, engine: None, service: None, params: Value::Object(Default::default()), class: None }
    }

    /// The request's `spec` part.
    fn spec(&self) -> Value {
        let mut body = json!({"kind": self.kind, "params": self.params});
        if let Some(model) = &self.model {
            body["model"] = json!(model);
        }
        match (&self.service, self.engine) {
            (Some(service), _) => body["engine"] = json!(service),
            (None, Some(engine)) => body["engine"] = json!(engine),
            (None, None) => {}
        }
        if let Some(class) = self.class {
            body["priority"] = json!(class_name(class));
        }
        body
    }
}

/// A file a job reads: the part `input`, sent as the body streams. The router takes one, and only for
/// the kinds that read one (a separation, a cover, an upscale, a mesh; a video's first picture).
pub struct JobInput {
    /// The part's name: `input`.
    pub name: String,
    pub filename: String,
    pub content_type: String,
    pub body: reqwest::Body,
}

impl JobInput {
    /// The one input of a job, from `body`.
    pub fn input(filename: &str, content_type: &str, body: impl Into<reqwest::Body>) -> Self {
        Self { name: "input".to_string(), filename: filename.to_string(), content_type: content_type.to_string(), body: body.into() }
    }
}

/// What the job's stream says, in the order it comes.
#[derive(Debug)]
pub enum JobEvent {
    /// A change of state, stage or progress. `progress` is 0 to 1, when the engine says; `ahead` is how
    /// many are in front of a job that is queued.
    Progress { state: JobState, stage: Option<String>, progress: Option<f64>, ahead: Option<usize> },
    /// The router is alive and has nothing new to say.
    Heartbeat,
    /// A file the job made. Its `body` is read to its end before the next event comes (a caller that
    /// drops it unread has the rest of it dropped).
    Output { name: String, filename: String, content_type: String, meta: Value, body: JobOutputBody },
    /// What the job says of how it went (`truncated`, `partial_failed`), before `Done`.
    Warning { code: String },
    Done,
    /// The job failed: the router's `code` (`engine_failed`, `model_busy`, ...), or `router_restarted`
    /// when the stream ended before the job did (the router stopped; the job is not run again).
    Failed { code: String, message: String },
}

/// The bytes of a file a job made, as they arrive: a stream, to be written to a file as it is read.
#[derive(Debug)]
pub struct JobOutputBody {
    pieces: mpsc::Receiver<Result<Bytes>>,
}

impl Stream for JobOutputBody {
    type Item = Result<Bytes>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.pieces.poll_recv(cx)
    }
}

/// A parameter of a part's Content-Disposition (`name`, `filename`, `filename*`).
fn disposition_param(header: &str, param: &str) -> Option<String> {
    for piece in header.split(';').skip(1) {
        let Some((name, value)) = piece.trim().split_once('=') else { continue };
        if name.trim().eq_ignore_ascii_case(param) {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// The percent-encoded `UTF-8''...` value of `filename*`.
fn decode_extended(value: &str) -> Option<String> {
    let encoded = value.split_once("''")?.1;
    let raw = encoded.as_bytes();
    let mut bytes = Vec::new();
    let mut at = 0;
    while at < raw.len() {
        if raw[at] == b'%' && at + 3 <= raw.len() {
            bytes.push(u8::from_str_radix(std::str::from_utf8(&raw[at + 1..at + 3]).ok()?, 16).ok()?);
            at += 3;
        } else {
            bytes.push(raw[at]);
            at += 1;
        }
    }
    String::from_utf8(bytes).ok()
}

fn state_of(text: &str) -> Option<JobState> {
    match text {
        "queued" => Some(JobState::Queued),
        "loading" => Some(JobState::Loading),
        "running" => Some(JobState::Running),
        _ => None,
    }
}

/// What one JSON part of the stream is.
fn events_of(part: &Value) -> Vec<JobEvent> {
    match part.get("type").and_then(Value::as_str) {
        Some("progress") => {
            let Some(state) = part.get("state").and_then(Value::as_str).and_then(state_of) else {
                return Vec::new();
            };
            vec![JobEvent::Progress {
                state,
                stage: part.get("stage").and_then(Value::as_str).map(str::to_string),
                progress: part.get("progress").and_then(Value::as_f64),
                ahead: part.get("ahead").and_then(Value::as_u64).map(|ahead| ahead as usize),
            }]
        }
        Some("heartbeat") => vec![JobEvent::Heartbeat],
        Some("done") => {
            let mut events: Vec<JobEvent> = part
                .get("warnings")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|code| JobEvent::Warning { code: code.to_string() })
                .collect();
            events.push(JobEvent::Done);
            events
        }
        Some("failed") => {
            let error = part.get("error");
            let said = |field: &str| error.and_then(|error| error.get(field)).and_then(Value::as_str).unwrap_or_default().to_string();
            vec![JobEvent::Failed { code: said("code"), message: said("message") }]
        }
        // A kind of part a later router adds: not this client's to read.
        _ => Vec::new(),
    }
}

/// What the part being read is: a JSON event gathered whole, or a file passed on.
enum Current {
    Event(Vec<u8>),
    File { body: Option<mpsc::Sender<Result<Bytes>>> },
}

/// Read the router's answer to its end, sending what it says to `events`.
async fn read_answer(mut response: reqwest::Response, boundary: String, events: mpsc::Sender<Result<JobEvent>>) {
    let mut mixed = Mixed::new(&boundary);
    let mut current: Option<Current> = None;
    let mut ended = false;
    loop {
        let chunk = tokio::select! {
            _ = events.closed() => return,
            chunk = tokio::time::timeout(IDLE_LIMIT, response.chunk()) => chunk,
        };
        let bytes = match chunk {
            Err(_) => {
                let _ = events.send(Err(Error::Unreachable("the router said nothing for 60 seconds".to_string()))).await;
                return;
            }
            Ok(Err(error)) => {
                let _ = events.send(Err(Error::Unreachable(error.without_url().to_string()))).await;
                return;
            }
            Ok(Ok(None)) => break,
            Ok(Ok(Some(bytes))) => bytes,
        };
        let pieces = match mixed.push(&bytes) {
            Ok(pieces) => pieces,
            Err(said) => {
                let _ = events.send(Err(Error::Unreadable(said))).await;
                return;
            }
        };
        for piece in pieces {
            match piece {
                Piece::Head(headers) => {
                    let header = |name: &str| headers.iter().find(|(field, _)| field == name).map(|(_, value)| value.clone());
                    match header("content-disposition") {
                        None => current = Some(Current::Event(Vec::new())),
                        Some(disposition) => {
                            let meta = header("x-ai-output-meta").and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or(Value::Null);
                            let name = meta.get("name").and_then(Value::as_str).map(str::to_string).or_else(|| disposition_param(&disposition, "name")).unwrap_or_default();
                            let filename = disposition_param(&disposition, "filename*").and_then(|value| decode_extended(&value)).or_else(|| disposition_param(&disposition, "filename")).unwrap_or_else(|| name.clone());
                            let (body_tx, body_rx) = mpsc::channel(4);
                            let event = JobEvent::Output { name, filename, content_type: header("content-type").unwrap_or_default(), meta, body: JobOutputBody { pieces: body_rx } };
                            if events.send(Ok(event)).await.is_err() {
                                return;
                            }
                            current = Some(Current::File { body: Some(body_tx) });
                        }
                    }
                }
                Piece::Body(data) => match current.as_mut() {
                    Some(Current::Event(text)) => text.extend_from_slice(&data),
                    // A caller that dropped the body has the rest of it dropped, which is how it goes on to the next event.
                    Some(Current::File { body }) => {
                        if let Some(sender) = body {
                            if sender.send(Ok(data)).await.is_err() {
                                *body = None;
                            }
                        }
                    }
                    None => {}
                },
                Piece::PartEnd => {
                    // A file's end: its sender is dropped with `current`.
                    if let Some(Current::Event(text)) = current.take() {
                        if let Ok(part) = serde_json::from_slice::<Value>(&text) {
                            for event in events_of(&part) {
                                ended |= matches!(event, JobEvent::Done | JobEvent::Failed { .. });
                                if events.send(Ok(event)).await.is_err() {
                                    return;
                                }
                            }
                        }
                    }
                }
                Piece::End => {}
            }
        }
        if mixed.is_over() {
            break;
        }
    }
    if let Some(Current::File { body: Some(body) }) = current.take() {
        let _ = body.send(Err(Error::Unreadable("the answer ended inside a file".to_string()))).await;
    }
    if !ended {
        // The stream ended before the job did: the router stopped, and the job is not run again.
        let _ = events.send(Ok(JobEvent::Failed { code: "router_restarted".to_string(), message: "the stream ended before the job did".to_string() })).await;
    }
}

/// The stream of a job's events (`RouterClient::job`).
struct JobStream {
    events: mpsc::Receiver<Result<JobEvent>>,
}

impl Stream for JobStream {
    type Item = Result<JobEvent>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.events.poll_recv(cx)
    }
}

impl RouterClient {
    /// Run a job. `inputs` are the files it reads (at most one, the part `input`). The request is sent
    /// at once; what the router refuses before it starts (`invalid_params`, `input_missing`,
    /// `jobs_not_allowed`, ...) is the first item, an `Err`, and then the stream ends. The stream goes on
    /// until `Done` or `Failed`; dropping it ends the job.
    pub fn job(&self, request: &JobRequest, inputs: Vec<JobInput>) -> impl Stream<Item = Result<JobEvent>> + Send + Unpin + 'static {
        let client = self.clone();
        let spec = request.spec().to_string();
        let (tx, rx) = mpsc::channel(1);
        tokio::spawn(async move {
            let spec_part = match Part::text(spec).mime_str("application/json") {
                Ok(part) => part,
                Err(error) => {
                    let _ = tx.send(Err(Error::Unreadable(error.to_string()))).await;
                    return;
                }
            };
            let mut form = Form::new().part("spec", spec_part);
            for input in inputs {
                let part = match Part::stream(input.body).file_name(input.filename).mime_str(&input.content_type) {
                    Ok(part) => part,
                    Err(error) => {
                        let _ = tx.send(Err(Error::Unreadable(error.to_string()))).await;
                        return;
                    }
                };
                form = form.part(input.name, part);
            }
            let sent = client.send_streaming(client.request(Method::POST, "/v1/jobs").multipart(form), HEAD_WAIT);
            let response = tokio::select! {
                _ = tx.closed() => return,
                response = sent => response,
            };
            let response = match response {
                Ok(response) => response,
                Err(error) => {
                    let _ = tx.send(Err(error)).await;
                    return;
                }
            };
            let boundary = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(';').filter_map(|piece| piece.trim().strip_prefix("boundary=")).next().map(|boundary| boundary.trim_matches('"').to_string()));
            let Some(boundary) = boundary else {
                let _ = tx.send(Err(Error::Unreadable("the answer is not multipart".to_string()))).await;
                return;
            };
            read_answer(response, boundary, tx).await;
        });
        JobStream { events: rx }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kind is spelled as the router's table and `POST /v1/jobs` spell it, and the `spec` part
    /// carries what the request names.
    #[test]
    fn the_kinds_are_spelled_as_the_router_spells_them() {
        for (kind, spelled) in [
            (JobKind::Separation, "separation"),
            (JobKind::Music, "music"),
            (JobKind::Cover, "cover"),
            (JobKind::Upscale, "upscale"),
            (JobKind::Image, "image"),
            (JobKind::Video, "video"),
            (JobKind::Mesh, "mesh"),
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), spelled);
            assert_eq!(serde_json::from_value::<JobKind>(json!(spelled)).unwrap(), kind);
        }
        let mut request = JobRequest::new(JobKind::Mesh);
        request.params = json!({"format": "glb"});
        assert_eq!(request.spec(), json!({"kind": "mesh", "params": {"format": "glb"}}));
        // A kind of engine named by its table name goes as `engine`, before the family.
        let mut song = JobRequest::new(JobKind::Music);
        song.engine = Some(Family::MusicGen);
        assert_eq!(song.spec()["engine"], "music-gen");
        song.service = Some("ace-step".to_string());
        assert_eq!(song.spec()["engine"], "ace-step");
    }

    #[test]
    fn the_router_s_parts_are_read_as_events() {
        let events = events_of(&json!({"type": "progress", "state": "queued", "stage": "queued", "ahead": 2}));
        assert!(matches!(&events[..], [JobEvent::Progress { state: JobState::Queued, ahead: Some(2), progress: None, .. }]), "{events:?}");
        let events = events_of(&json!({"type": "done", "warnings": ["truncated"]}));
        assert!(matches!(&events[..], [JobEvent::Warning { code }, JobEvent::Done] if code == "truncated"), "{events:?}");
        let events = events_of(&json!({"type": "failed", "error": {"code": "engine_failed", "message": "engine failed"}}));
        assert!(matches!(&events[..], [JobEvent::Failed { code, .. }] if code == "engine_failed"), "{events:?}");
        assert!(events_of(&json!({"type": "something-later"})).is_empty());
        assert_eq!(decode_extended("UTF-8''%E6%9B%B2%20a.wav").as_deref(), Some("曲 a.wav"));
    }
}
