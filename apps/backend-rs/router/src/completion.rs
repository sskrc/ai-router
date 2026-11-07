//! The compatible chat API: `POST /v1/chat/completions` (OpenAI) and
//! `POST /v1/messages` (Anthropic), and `GET /v1/models`
//! (ai-router-2026-11-01.md sections 2 and 6).
//!
//! A request is read into a [`ChatRequest`] (`openai_wire`, `anthropic_wire`),
//! counted against its token's limits (`limits`), resolved to a row or a bundle
//! by the token's policy (`models`), given a row (`llm_bundles::choose_member`)
//! and a slot of it (`llm_slots`, the token as the user), given its row's model
//! on the GPU (the arbiter's `use_model`, for the length of the call), and sent to
//! the row with `LlmClient`, whichever family the row speaks. A request of the
//! `batch` class is taken only under a window (`X-AI-Window`, `windows`), which
//! holds the model for it. The reply is written back
//! in the family the request came in by. The router runs no tool: the
//! caller's tools go to the model and its calls come back.

use crate::anthropic_wire;
use crate::api::{ApiError, AppState, Principal};
use crate::chat_request::{invalid, ChatRequest, Dialect, StreamWriter};
use crate::limits::{Limits, Permit, Refused};
use crate::models::{self, Target};
use crate::policy::ServiceKind;
use crate::openai_wire;
use crate::window_api::{refused as window_refused, window_class};
use crate::windows::{Refusal, WindowConfig, WindowPermit, Windows};
use ai_router_core::arbiter::gpu::GpuGroups;
use ai_router_core::gpu_group::{use_llm_in, ModelHeld};
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use parking_lot::Mutex;
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::config::{LlmModel, LlmProvider};
use ai_router_core::llm::{AssistantReply, ContextUsage, LlmClient, LlmHttp, ModelCatalog, ReplySink, WIRE_BLOCKS};
use ai_router_core::llm_bundles::choose_member;
use ai_router_core::llm_call::CallField;
use ai_router_core::llm_slots::LlmSlots;
use ai_router_core::ollama::{Ollama, PullModel};
use ai_router_core::row_choice::{RowChoice, RowUse};
use ai_router_core::{anthropic_compat as ant, openai_compat as oai};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

/// How long a request waits for a slot of its row before it is refused.
pub const SLOT_WAIT: Duration = Duration::from_secs(600);
/// How long a request waits for its row's model to be free of the models in
/// front of it on the group (the arbiter's `use_model`) before it is refused.
pub const MODEL_WAIT: Duration = Duration::from_secs(600);
/// How many requests may wait for one row's slots: past this a request is
/// refused at once (section 4: a short queue, then 429).
pub const MAX_WAITING_PER_ROW: usize = 32;
/// The largest request body: an image goes in as base64.
pub const MAX_BODY_BYTES: usize = 64 << 20;
/// The bundles a token has used lately that are remembered for the row they
/// were answered by.
const MAX_REMEMBERED: usize = 4096;

/// A server that has no pull: the router never downloads a model (the
/// admin does, on the server).
#[derive(Default)]
pub struct NoPull;

impl PullModel for NoPull {
    async fn pull(&self, _ollama: &Ollama, model: &str) -> Result<(), String> {
        Err(format!("the model {model} is not on its server, and the router does not pull models"))
    }
}

/// What serving a chat request holds across requests.
pub struct Serving {
    pub http: LlmHttp,
    pub catalog: ModelCatalog<NoPull>,
    pub slots: Arc<LlmSlots>,
    pub choice: Arc<RowChoice>,
    pub limits: Arc<Limits>,
    pub slot_wait: Duration,
    pub model_wait: Duration,
    /// The GPU groups the models are used in: the process's arbiter's.
    pub gpu: &'static GpuGroups,
    /// The windows background callers send under.
    pub windows: Arc<Windows>,
    /// The order of the calls to each embedding server: one call at a time,
    /// the class and the tokens' turns deciding whose is next
    /// (`embeddings`).
    pub engines: LlmSlots,
    /// What an embedding server takes of its group's memory
    /// (`ArbiterConfig::embedding_mb`): resident, so kept out of the budget.
    pub embedding_bytes: u64,
    /// The upscaler, a program of this machine that jobs of kind `upscale` run
    /// (`upscale`).
    pub upscale: crate::upscale::Upscaler,
    /// The row that answered a token's last request to a bundle: the bundle's
    /// next request keeps to it while it is free (a request is the router's
    /// turn; a conversation stays on its row).
    previous: Mutex<HashMap<(String, String), String>>,
}

impl Serving {
    pub fn new(http: LlmHttp, gpu: &'static GpuGroups, windows: WindowConfig) -> Self {
        Self {
            http,
            catalog: ModelCatalog::new(NoPull),
            slots: Arc::default(),
            choice: Arc::new(RowChoice::default()),
            limits: Arc::new(Limits::default()),
            slot_wait: SLOT_WAIT,
            model_wait: MODEL_WAIT,
            gpu,
            windows: Windows::new(gpu, windows),
            engines: LlmSlots::default(),
            embedding_bytes: crate::config::ArbiterConfig::default().embedding_bytes(),
            upscale: Default::default(),
            previous: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn previous_row(&self, token: &str, bundle: &str) -> Option<String> {
        self.previous.lock().get(&(token.to_string(), bundle.to_string())).cloned()
    }

    pub(crate) fn remember(&self, token: &str, bundle: &str, row: &str) {
        let mut previous = self.previous.lock();
        if previous.len() >= MAX_REMEMBERED {
            previous.clear();
        }
        previous.insert((token.to_string(), bundle.to_string()), row.to_string());
    }
}

pub(crate) fn refused(refused: Refused) -> ApiError {
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, refused.code).retry_after(refused.retry_after_seconds)
}

pub(crate) fn class_name(class: LeaseClass) -> &'static str {
    match class {
        LeaseClass::Interactive => "interactive",
        LeaseClass::UserJob => "user_job",
        LeaseClass::Batch => "batch",
    }
}

/// `X-AI-Priority`: the class a request asks for.
pub(crate) fn requested_class(headers: &HeaderMap) -> Result<Option<LeaseClass>, ApiError> {
    let Some(value) = headers.get("x-ai-priority") else {
        return Ok(None);
    };
    value.to_str().ok().and_then(parse_class).map(Some).ok_or_else(|| invalid("invalid_priority"))
}

/// A class as a caller spells it (`interactive`, `user_job`, `user-job`,
/// `batch`).
pub(crate) fn parse_class(text: &str) -> Option<LeaseClass> {
    match text.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "interactive" => Some(LeaseClass::Interactive),
        "user_job" => Some(LeaseClass::UserJob),
        "batch" => Some(LeaseClass::Batch),
        _ => None,
    }
}

/// What the router tells of how it served a request, in headers: the row that
/// answered (the admin's own id for it) and the class it was served in (a
/// token's request for a more urgent one is lowered).
///
/// `X-AI-Ignored` names the fields of the request that the row's family leaves
/// out because its models refuse them (`LlmProvider::check_call`).
fn served_by(mut response: Response, row: &LlmModel, class: LeaseClass, ignored: &[CallField]) -> Response {
    let headers = response.headers_mut();
    if !ignored.is_empty() {
        let names: Vec<&str> = ignored.iter().map(|field| field.as_str()).collect();
        if let Ok(value) = HeaderValue::from_str(&names.join(",")) {
            headers.insert("x-ai-ignored", value);
        }
    }
    if let Ok(value) = HeaderValue::from_str(&row.id) {
        headers.insert("x-ai-row", value);
    }
    headers.insert("x-ai-class", HeaderValue::from_static(class_name(class)));
    response
}

/// Give the thoughts a caller sent back to the row that will read them. Only an
/// Anthropic row reads them, and only if they were made by this row
/// (`bind_blocks` marks them with the row and the tools): `keep` is false for a
/// bundle's request that a different row than the last one takes, and the
/// thoughts are then left out (what `llm_bundles` says of thinking across rows).
fn attach_thinking(request: &mut ChatRequest, row: &LlmModel, keep: bool) {
    if !keep || row.provider != LlmProvider::Anthropic {
        request.thinking_blocks.clear();
        return;
    }
    let body = if request.tools.is_empty() { json!({}) } else { json!({"tools": ant::convert_tools(&request.tools)}) };
    for (at, blocks) in std::mem::take(&mut request.thinking_blocks) {
        let mut reply = oai::ChatReply { wire_blocks: Some(Value::Array(blocks)), ..Default::default() };
        ant::bind_blocks(&mut reply, &body, &row.id);
        if let (Some(wire), Some(message)) = (reply.wire_blocks, request.messages.get_mut(at).and_then(Value::as_object_mut)) {
            message.insert(WIRE_BLOCKS.to_string(), wire);
        }
    }
}

/// The row of a request and what holds it for the request's length.
struct Picked {
    row: LlmModel,
    /// The row's slot in its group's tally for choosing (`RowChoice`).
    _used: RowUse,
    /// Whether thoughts sent back are still good for this row.
    keeps_thinking: bool,
}

fn pick(state: &AppState, token_id: &str, target: &Target) -> Result<Picked, ApiError> {
    let serving = &state.serving;
    let (row, used, keeps_thinking) = match target {
        Target::Row(row) => (row.clone(), serving.choice.use_row(row), true),
        Target::Bundle { bundle, members } => {
            let members: Vec<&LlmModel> = members.iter().collect();
            let previous = serving.previous_row(token_id, &bundle.id);
            let (row, used) = choose_member(&serving.choice, &serving.slots, &state.liveness, &members, previous.as_deref())
                .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
            let keeps = previous.as_deref().is_none_or(|previous| previous == row.id);
            serving.remember(token_id, &bundle.id, &row.id);
            (row.clone(), used, keeps)
        }
    };
    if state.liveness.reach_of(row.provider.as_str(), &row.url) == crate::liveness::Reach::Down {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
    }
    Ok(Picked { row, _used: used, keeps_thinking })
}

pub(crate) async fn load_tables(state: &AppState) -> Result<(Vec<ai_router_core::config::AiEndpoint>, Vec<ai_router_core::llm_bundles::ModelBundle>), ApiError> {
    state.db.run(|db| Ok((crate::endpoints::load(db)?, crate::bundles::load(db)?))).await.map_err(|error| {
        tracing::error!(%error, "the endpoint table could not be read");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    })
}

/// What a request failed with at its model's server: said in the log with
/// the row (never the request), and to the caller as a code.
fn upstream_failed(row: &LlmModel, error: &str) -> ApiError {
    let said: String = error.chars().take(200).collect();
    tracing::warn!(row = %row.id, error = %said, "a row failed a chat request");
    ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error")
}

pub async fn chat_completions(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    serve(state, principal, headers, Dialect::OpenAi, body).await
}

pub async fn messages(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    serve(state, principal, headers, Dialect::Anthropic, body).await
}

async fn serve(state: AppState, principal: Principal, headers: HeaderMap, dialect: Dialect, body: Bytes) -> Result<Response, ApiError> {
    let token = principal.0;
    let policy = &token.policy;
    let value: Value = serde_json::from_slice(&body).map_err(|_| invalid("invalid_json"))?;
    let mut request = match dialect {
        Dialect::OpenAi => openai_wire::parse(&value)?,
        Dialect::Anthropic => anthropic_wire::parse(&value)?,
    };
    drop(value);
    if !policy.allows_service(ServiceKind::Llm) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    let asked = requested_class(&headers)?.or(request.tier);
    let window = headers.get("x-ai-window").and_then(|value| value.to_str().ok()).map(str::trim).filter(|id| !id.is_empty()).map(str::to_string);
    // Background work (`batch`) is taken under a window only: what reaches the
    // router is then what it was told it may process (section 4). A request
    // under a window is background work whatever it says.
    let class = match &window {
        Some(_) => window_class(asked)?,
        None => policy.class_for(asked),
    };
    if class == LeaseClass::Batch && window.is_none() {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "window_required").retry_after(5));
    }
    let serving = state.serving.clone();
    let permit = serving.limits.admit(&token.id, policy, class).map_err(refused)?;

    let (rows, bundles) = load_tables(&state).await?;
    let mut target = models::resolve(policy, &rows, &bundles, &request.model).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
    // A request under a window goes to the window's row, a bundle's included.
    let mut under_window: Option<WindowPermit> = None;
    if let Some(id) = &window {
        let window_row = serving.windows.row_of(&token.id, id).ok_or_else(|| window_refused(Refusal::Unknown))?;
        let row = target.rows().into_iter().find(|row| row.id == window_row).cloned().ok_or_else(|| window_refused(Refusal::WrongRow))?;
        under_window = Some(serving.windows.enter(&token.id, id, &[&row.id]).map_err(window_refused)?);
        target = Target::Row(row);
    }
    let picked = pick(&state, &token.id, &target)?;
    let row = picked.row.clone();
    if request.has_images && row.images == Some(false) {
        return Err(invalid("images_not_supported"));
    }
    // A field the row's family cannot take as asked is refused by code; one its
    // models refuse is left out and named in `X-AI-Ignored`.
    let check = row.provider.check_call(&request.options);
    if let Some(field) = check.unsupported.first() {
        return Err(invalid(field.unsupported_code()));
    }
    if serving.slots.waiting(&row) >= MAX_WAITING_PER_ROW {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "queue_full").retry_after(5));
    }
    // The token is the user of the slots: what the row has is given round the
    // tokens that wait for it, not to the one that asks most.
    let slot = serving
        .slots
        .acquire(&row, &token.id, serving.slot_wait)
        .await
        .map_err(|_| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "rows_busy").retry_after(5))?;

    // The row's model, for this call and no longer: another call of the same
    // model goes on beside it, a different one on the group waits its turn, and
    // nobody unloads it while it answers. Under a window, the window holds it.
    let model = match under_window {
        Some(_) => None,
        None => Some(use_llm_in(serving.gpu, &row, class, serving.model_wait).await.map_err(|_| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_busy").retry_after(5))?),
    };

    attach_thinking(&mut request, &row, picked.keeps_thinking);
    let client = LlmClient::new(&row, &serving.http).with_thinking(request.ask).with_thinking_level(request.level).with_options(request.options.clone());
    let tools = (!request.tools.is_empty()).then(|| std::mem::take(&mut request.tools));
    let held = Held { _permit: permit, _slot: slot, _picked: picked, _model: model, _window: under_window };
    let shown_model = target.name().to_string();

    if !request.stream {
        let reply = client
            .chat(&serving.catalog, std::mem::take(&mut request.messages), tools, false, &mut (), std::future::pending())
            .await
            .map_err(|error| upstream_failed(&row, &error))?;
        drop(held);
        let value = match dialect {
            Dialect::OpenAi => openai_wire::render(&shown_model, &reply),
            Dialect::Anthropic => anthropic_wire::render(&shown_model, &reply, request.wants_thinking),
        };
        return Ok(served_by(Json(value).into_response(), &row, class, &check.ignored));
    }

    let writer: Box<dyn StreamWriter> = match dialect {
        Dialect::OpenAi => Box::new(openai_wire::Stream::new(&shown_model, request.include_usage)),
        Dialect::Anthropic => Box::new(anthropic_wire::Stream::new(&shown_model, row.provider == LlmProvider::Anthropic, request.wants_thinking)),
    };
    let (sender, mut receiver) = mpsc::channel::<Piece>(64);
    let messages = std::mem::take(&mut request.messages);
    let task_row = row.clone();
    tokio::spawn(async move {
        // The request's holds last as long as the reply is being made.
        let _held = held;
        let stop = {
            let sender = sender.clone();
            async move { sender.closed().await }
        };
        let mut sink = Forward { sender: sender.clone() };
        let finished = client.chat(&serving.catalog, messages, tools, true, &mut sink, stop).await;
        let last = match finished {
            Ok(reply) => Piece::Done(reply),
            Err(error) => {
                let said: String = error.chars().take(200).collect();
                tracing::warn!(row = %task_row.id, error = %said, "a row failed a chat request");
                Piece::Failed
            }
        };
        let _ = sender.send(last).await;
    });

    // The first piece decides the status: a request that fails at once is an
    // HTTP error, not an event in a stream that already said 200.
    let first = receiver.recv().await.ok_or_else(|| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal"))?;
    if matches!(first, Piece::Failed) {
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "upstream_error"));
    }
    let events = futures::stream::unfold(Events { receiver, writer, queue: VecDeque::new(), first: Some(first), finished: false }, |mut events| async move {
        loop {
            if let Some(text) = events.queue.pop_front() {
                return Some((Ok::<_, Infallible>(Bytes::from(text)), events));
            }
            if events.finished {
                return None;
            }
            let piece = match events.first.take() {
                Some(piece) => Some(piece),
                None => events.receiver.recv().await,
            };
            let out = match piece {
                Some(Piece::Content(text)) => events.writer.content(&text),
                Some(Piece::Thinking(text)) => events.writer.thinking(&text),
                Some(Piece::Prompt(tokens)) => {
                    events.writer.prompt_read(tokens);
                    Vec::new()
                }
                Some(Piece::Done(reply)) => {
                    events.finished = true;
                    events.writer.finish(&reply)
                }
                // A reply that broke off, or a task that is gone without saying.
                Some(Piece::Failed) | None => {
                    events.finished = true;
                    events.writer.fail("upstream_error")
                }
            };
            events.queue.extend(out);
        }
    });
    let response = Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-accel-buffering", "no")
        .body(Body::from_stream(events))
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal"))?;
    Ok(served_by(response, &row, class, &check.ignored))
}

/// What a request holds while it runs: its place among the token's running
/// requests, its slot of the row, and its row's share of the group's tally.
struct Held {
    _permit: Permit,
    _slot: ai_router_core::llm_slots::LlmSlot,
    _picked: Picked,
    /// The row's model on its group, when no window holds it.
    _model: Option<ModelHeld>,
    _window: Option<WindowPermit>,
}

/// A piece of a streamed reply, from the task that makes it to the response.
enum Piece {
    Content(String),
    Thinking(String),
    Prompt(u64),
    Done(AssistantReply),
    Failed,
}

struct Forward {
    sender: mpsc::Sender<Piece>,
}

impl ReplySink for Forward {
    async fn content(&mut self, text: &str) {
        let _ = self.sender.send(Piece::Content(text.to_string())).await;
    }

    async fn thinking(&mut self, text: &str) {
        let _ = self.sender.send(Piece::Thinking(text.to_string())).await;
    }

    async fn prompt_read(&mut self, usage: ContextUsage) {
        let _ = self.sender.send(Piece::Prompt(usage.prompt_tokens)).await;
    }
}

struct Events {
    receiver: mpsc::Receiver<Piece>,
    writer: Box<dyn StreamWriter>,
    queue: VecDeque<String>,
    first: Option<Piece>,
    finished: bool,
}

/// `GET /v1/models`: what the token can name. OpenAI's list and Anthropic's
/// together.
pub async fn list_models(State(state): State<AppState>, Extension(principal): Extension<Principal>) -> Result<Json<Value>, ApiError> {
    let (rows, bundles) = load_tables(&state).await?;
    let listed = models::listing(&principal.0.policy, &rows, &bundles, &state.liveness.snapshot());
    let first = listed.first().map(|entry| entry.id.clone());
    let last = listed.last().map(|entry| entry.id.clone());
    Ok(Json(json!({"object": "list", "data": listed, "has_more": false, "first_id": first, "last_id": last})))
}

/// `GET /v1/models/{id}`.
pub async fn model(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let (rows, bundles) = load_tables(&state).await?;
    models::listing(&principal.0.policy, &rows, &bundles, &state.liveness.snapshot())
        .into_iter()
        .find(|entry| entry.id == id)
        .map(|entry| Json(json!(entry)))
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))
}

#[cfg(test)]
mod tests;
