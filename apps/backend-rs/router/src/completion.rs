//! The compatible chat API: `POST /v1/chat/completions` (OpenAI) and
//! `POST /v1/messages` (Anthropic), and `GET /v1/models`
//! (ai-router-2026-11-01.md sections 2 and 6).
//!
//! A request is read into a [`ChatRequest`] (`openai_wire`, `anthropic_wire`),
//! counted against its token's limits (`limits`), resolved to a row or a bundle
//! by the token's policy (`models`), given a row (`llm_bundles::choose_member`)
//! and a slot of it (`llm_slots`: the token's turn, and within it its end
//! user's), given its row's model
//! on the GPU (the arbiter's `use_model`, for the length of the call), and sent to
//! the row with `LlmClient`, whichever family the row speaks. A request of the
//! `batch` class is taken only under a window (`X-AI-Window`, `windows`), which
//! holds the model for it. The reply is written back
//! in the family the request came in by. The router runs none of the
//! caller's tools: they go to the model and its calls come back. The one tool
//! it runs is the server tool `web_search` that an Anthropic request declares
//! the standard way (`web_search`, ai-router-web-search-2026-11-07.md section
//! 2): the request is then a loop of steps on its row, the router searching
//! between them.
//!
//! Two headers extend the API for a caller that runs conversations for many
//! users, and change nothing for one that sends none
//! (chat-product-split-2026-11-07.md section 2): `X-AI-End-User` (the user's
//! turn within the token's) and `X-AI-Wait-Events` (the wait for a slot told
//! in the stream). A bundle is one model to the caller
//! (bundle-is-one-model-2026-11-16.md): the row that takes a turn is not told,
//! nor can it be asked for; the router keeps a conversation on its row itself.

use crate::anthropic_wire;
use crate::api::{ApiError, AppState, Principal};
use crate::chat_request::{invalid, ChatRequest, Dialect, StreamWriter};
use crate::limits::{Limits, Permit, Refused};
use crate::models::{self, Target};
use crate::policy::ServiceKind;
use ai_router_client::extensions::{self, class_name, class_of, WaitStage};
use ai_router_core::arbiter::models::ModelWait;
use crate::openai_wire;
use crate::tokens::end_user_name;
use crate::web_search;
use crate::window_api::{refused as window_refused, window_class};
use crate::windows::{Refusal, WindowConfig, WindowPermit, Windows};
use ai_router_core::arbiter::gpu::GpuGroups;
use ai_router_core::gpu_group::{use_llm_noting, ModelHeld};
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use llm_wire::chat_error::{ChatError, ChatFailure};
use parking_lot::Mutex;
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::config::LlmModel;
use llm_wire::llm::{AssistantReply, ContextUsage, LlmClient, LlmHttp, LlmProvider, LlmRow, ModelCatalog, ReplySink, WIRE_BLOCKS};
use llm_wire::tool_draft::{DraftThrottle, Drafted, ToolDraft};
use ai_router_core::llm_bundles::choose_member;
use llm_wire::llm_call::{CallField, CallOptions, ToolChoice};
use ai_router_core::llm_slots::{Caller, LlmSlot, LlmSlots, Patience, NOTICE_AFTER};
use llm_wire::ollama::{Ollama, PullModel};
use ai_router_core::row_choice::{RowChoice, RowUse};
use llm_wire::{anthropic_compat as ant, openai_compat as oai};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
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
/// How many times one `batch` step is stopped for an interactive call; past
/// it, the step runs to its end, so that a long one does not start over for
/// ever (batch-preemption-2026-11-29.md).
pub const MAX_STOPS: u32 = 2;
/// The largest request body: an image goes in as base64.
pub const MAX_BODY_BYTES: usize = 64 << 20;
/// How many conversations of one token (its end users on the bundles they
/// use) the row that answered is remembered for. Past it, the token's own
/// least recently used one is forgotten, never another token's. 1024 holds an
/// app whose users chat at once in the hundreds on a few bundles. A conversation
/// forgotten is served as a first request is, and its thoughts go to whichever
/// row takes it, which an Anthropic server may refuse if another row signed
/// them (bundle-is-one-model-2026-11-16.md). A
/// token that names a new user at every request holds no more than this (a
/// name is up to 256 characters: a MiB or so for a token at the most).
const REMEMBERED_PER_TOKEN: usize = 1024;

/// A conversation of a token: its end user (none: the token's own) and the
/// bundle.
type Conversation = (Option<String>, String);

/// The rows a token's conversations were last answered by. Bounded by
/// [`REMEMBERED_PER_TOKEN`], the least recently used forgotten first: what a
/// caller names for its end users fills its own token's memory and no other.
#[derive(Default)]
struct Recent {
    rows: HashMap<Conversation, (u64, String)>,
    uses: u64,
}

impl Recent {
    fn get(&mut self, conversation: &Conversation) -> Option<String> {
        self.uses += 1;
        let uses = self.uses;
        self.rows.get_mut(conversation).map(|(used, row)| {
            *used = uses;
            row.clone()
        })
    }

    fn put(&mut self, conversation: Conversation, row: String) {
        self.uses += 1;
        self.rows.insert(conversation, (self.uses, row));
        if self.rows.len() > REMEMBERED_PER_TOKEN {
            if let Some(oldest) = self.rows.iter().min_by_key(|(_, (used, _))| *used).map(|(conversation, _)| conversation.clone()) {
                self.rows.remove(&oldest);
            }
        }
    }
}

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
    /// What the rows' servers said in the last minute: the calls' and the
    /// liveness round's (`row_facts`), so the round's asking serves the calls.
    pub catalog: Arc<ModelCatalog<NoPull>>,
    pub slots: Arc<LlmSlots>,
    pub choice: Arc<RowChoice>,
    pub limits: Arc<Limits>,
    pub slot_wait: Duration,
    /// What the file calls the device of a group (`[groups.<id>] label`), for the admin's screen of the GPUs.
    pub group_labels: HashMap<String, String>,
    /// How long a request waits for a slot before it is told how many are
    /// ahead (`X-AI-Wait-Events`).
    pub slot_notice: Duration,
    pub model_wait: Duration,
    /// The GPU groups the models are used in: the process's arbiter's.
    pub gpu: &'static GpuGroups,
    /// The windows background callers send under.
    pub windows: Arc<Windows>,
    /// The order of the calls to each embedding server: one call at a time,
    /// the class and the tokens' turns deciding whose is next
    /// (`embeddings`).
    pub engines: LlmSlots,
    /// The upscaler, a program of this machine that jobs of kind `upscale` run
    /// (`upscale`).
    pub upscale: crate::upscale::Upscaler,
    /// The machine's SearXNG, which `POST /v1/search` asks (`search`); none: no search.
    pub search: Option<crate::search::Search>,
    /// What seals the search results the compatible API gives a caller to send
    /// back, made from the database's key when it is first needed
    /// (`web_search::sealer`).
    pub sealer: tokio::sync::OnceCell<Arc<web_search::Sealer>>,
    /// Which Anthropic rows are sent the system messages of a conversation in
    /// their place: those that take them (`LlmRow::takes_system_messages`,
    /// ai-router-web-search-w8-2026-11-08.md). A test's server stands in for
    /// the Claude API by another.
    pub system_in_place: fn(&LlmRow) -> bool,
    /// By token, the row that answered the last request of each of its end
    /// users (none: the token's own) to a bundle: the bundle's next request
    /// keeps to it while it is free (a request is the router's turn; a
    /// conversation stays on its row). The caller does not name the row and is
    /// not told it. The tokens are the admin's, so their number is
    /// the table's; each token's memory is bounded on its own ([`Recent`]).
    previous: Mutex<HashMap<String, Recent>>,
}

impl Serving {
    pub fn new(http: LlmHttp, gpu: &'static GpuGroups, windows: WindowConfig) -> Self {
        Self {
            http,
            catalog: Arc::new(ModelCatalog::new(NoPull).with_ollama_window(ai_router_core::config::ollama_window())),
            slots: Arc::default(),
            choice: Arc::new(RowChoice::default()),
            limits: Arc::new(Limits::default()),
            slot_wait: SLOT_WAIT,
            group_labels: HashMap::new(),
            slot_notice: NOTICE_AFTER,
            model_wait: MODEL_WAIT,
            gpu,
            windows: Windows::new(gpu, windows),
            engines: LlmSlots::default(),
            upscale: Default::default(),
            search: None,
            sealer: tokio::sync::OnceCell::new(),
            system_in_place: LlmRow::takes_system_messages,
            previous: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn previous_row(&self, token: &str, end_user: Option<&str>, bundle: &str) -> Option<String> {
        self.previous.lock().get_mut(token)?.get(&(end_user.map(str::to_string), bundle.to_string()))
    }

    /// `row` answered the conversation: kept for its next request. Said only
    /// once the row has answered, so a request refused before the call (400,
    /// 429, 503) adds nothing.
    pub(crate) fn remember(&self, token: &str, end_user: Option<&str>, bundle: &str, row: &str) {
        self.previous.lock().entry(token.to_string()).or_default().put((end_user.map(str::to_string), bundle.to_string()), row.to_string());
    }

    /// A slot of `row` for `caller` in `class` (the more urgent first), waited
    /// for up to `slot_wait`; `on_wait` hears how many calls are ahead once the
    /// wait is past `slot_notice`, and again when the number changes.
    pub(crate) async fn take_slot(&self, row: &LlmModel, caller: Caller, class: LeaseClass, on_wait: impl FnMut(usize)) -> Result<LlmSlot, ApiError> {
        let patience = Patience { give_up_after: self.slot_wait, notice_after: self.slot_notice };
        self.slots.acquire_for(&row.id, row.max_parallel, caller, class, patience, on_wait).await.map_err(|_| rows_busy())
    }

    /// [`Self::take_slot`] for a step that was stopped to make way: ahead of
    /// the rest of its class.
    async fn take_slot_again(&self, row: &LlmModel, caller: Caller, class: LeaseClass) -> Result<LlmSlot, ApiError> {
        let patience = Patience { give_up_after: self.slot_wait, notice_after: self.slot_notice };
        self.slots.acquire_again(&row.id, row.max_parallel, caller, class, patience, |_| {}).await.map_err(|_| rows_busy())
    }

    /// The row's model, for this call and no longer: another call of the same
    /// model goes on beside it, a different one on the group waits its turn,
    /// and nobody unloads it while it answers. Under a window (`windowed`),
    /// the window holds it.
    pub(crate) async fn take_model(&self, row: &LlmModel, class: LeaseClass, windowed: bool) -> Result<Option<ModelHeld>, ApiError> {
        self.take_model_noting(row, class, windowed, |_| {}).await
    }

    /// [`Self::take_model`] that says how it waits: `on_wait` hears how many are ahead for the GPU group
    /// (`ModelWait::Queued`) and when this call is the one that unloads what is in its way (`Loading`).
    pub(crate) async fn take_model_noting(&self, row: &LlmModel, class: LeaseClass, windowed: bool, on_wait: impl FnMut(ai_router_core::arbiter::models::ModelWait) + Send) -> Result<Option<ModelHeld>, ApiError> {
        if windowed {
            return Ok(None);
        }
        use_llm_noting(self.gpu, row, class, self.model_wait, on_wait).await.map(Some).map_err(|_| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_busy").retry_after(5))
    }
}

fn rows_busy() -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "rows_busy").retry_after(5)
}

/// Who within its token a request is for: `X-AI-End-User`, else the body's
/// (OpenAI's `user`, Anthropic's `metadata.user_id`). The name decides only whose
/// turn a call takes within the token's share (`llm_slots::Caller`) and which row
/// a bundle keeps it on.
fn end_user_of(headers: &HeaderMap, request: &ChatRequest) -> Result<Option<String>, ApiError> {
    match headers.get(extensions::END_USER) {
        // The header is the extension's own: a name it cannot take is refused.
        Some(value) => Ok(Some(value.to_str().ok().and_then(end_user_name).ok_or_else(|| invalid("invalid_end_user"))?)),
        None => Ok(request.end_user.clone()),
    }
}

/// `X-AI-Wait-Events`: `1` to be told in the stream of the wait for a slot
/// (`StreamWriter::wait`), `0` not to, as without the header.
fn wants_wait_events(headers: &HeaderMap) -> Result<bool, ApiError> {
    match headers.get(extensions::WAIT_EVENTS).map(|value| value.to_str().map(str::trim)) {
        None | Some(Ok("0")) => Ok(false),
        Some(Ok("1")) => Ok(true),
        Some(_) => Err(invalid("invalid_wait_events")),
    }
}

pub(crate) fn refused(refused: Refused) -> ApiError {
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, refused.code).retry_after(refused.retry_after_seconds)
}

/// `X-AI-Priority`: the class a request asks for.
pub(crate) fn requested_class(headers: &HeaderMap) -> Result<Option<LeaseClass>, ApiError> {
    let Some(value) = headers.get(extensions::PRIORITY) else {
        return Ok(None);
    };
    value.to_str().ok().and_then(class_of).map(Some).ok_or_else(|| invalid("invalid_priority"))
}

/// What the router tells of how it served a request, in headers: the class it
/// was served in (a token's request for a more urgent one is lowered). Not the
/// row: a bundle's is not the caller's to know, and a row's is the model it
/// named.
///
/// `X-AI-Ignored` names the fields of the request that the row's family leaves
/// out because its models refuse them (`LlmProvider::check_call`).
fn served_by(mut response: Response, class: LeaseClass, ignored: &[CallField], row: &LlmModel) -> Response {
    let headers = response.headers_mut();
    if !ignored.is_empty() {
        let names: Vec<&str> = ignored.iter().map(|field| field.as_str()).collect();
        if let Ok(value) = HeaderValue::from_str(&names.join(",")) {
            headers.insert(extensions::IGNORED, value);
        }
    }
    headers.insert(extensions::CLASS, HeaderValue::from_static(class_name(class)));
    response.extensions_mut().insert(crate::activity::Served { row_id: row.id.clone(), model: Some(row.model.clone()), waited_ms: None });
    response
}

/// Give the thoughts a caller sent back to the row that will read them. Only an
/// Anthropic row reads them, and only if they were made by this row
/// (`bind_blocks` marks them with the row and the tools): `keep` is false for a
/// request that a different row takes than the one that made them, and the
/// thoughts are then left out (what `llm_bundles` says of thinking across rows).
fn attach_thinking(request: &mut ChatRequest, row: &LlmModel, keep: bool) {
    if !keep || !row.provider.speaks_anthropic() {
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

/// The row that takes a request, and whether the thoughts it sends back go
/// with it. A bundle's request keeps to the row that answered the token's end
/// user last (`Serving::remember`, said once the row has answered), while it is
/// up and a slot is free, else it goes to another of its rows. The thoughts go
/// only when the row that takes the request is the one remembered, or nothing
/// is. The caller is told none of it.
fn pick(state: &AppState, token_id: &str, end_user: Option<&str>, target: &Target) -> Result<Picked, ApiError> {
    let serving = &state.serving;
    let (row, used, made_by) = match target {
        Target::Row(row) => (row.clone(), serving.choice.use_row(row), None),
        Target::Bundle { bundle, members } => {
            let members: Vec<&LlmModel> = members.iter().collect();
            let made_by = serving.previous_row(token_id, end_user, &bundle.id);
            let (row, used) = choose_member(&serving.choice, &serving.slots, serving.gpu, &state.liveness, &members, made_by.as_deref())
                .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
            (row.clone(), used, made_by)
        }
    };
    let keeps_thinking = made_by.is_none_or(|made_by| made_by == row.id);
    if state.liveness.reach_of(row.provider.as_str(), &row.url) == crate::liveness::Reach::Down {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
    }
    Ok(Picked { row, _used: used, keeps_thinking })
}

/// The endpoint table, the bundles and what of them the admin has turned off
/// (`disabled`), read together for a request.
pub(crate) async fn load_tables(state: &AppState) -> Result<(Vec<ai_router_core::config::AiEndpoint>, Vec<ai_router_core::llm_bundles::ModelBundle>, crate::disabled::Disabled), ApiError> {
    state.db.run(|db| Ok((crate::endpoints::load(db)?, crate::bundles::load(db)?, crate::disabled::load(db)?))).await.map_err(|error| {
        tracing::error!(%error, "the endpoint table could not be read");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    })
}

/// What a request failed with at its model's server: said in the log with
/// the row (never the request), and to the caller as a code.
fn upstream_failed(row: &LlmModel, error: &ChatError) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, upstream_said(row, error))
}

/// A row's failure in the log, and its code for the caller: whether the same
/// request asked again may pass (stream-whole-timeout-2026-12-09.md).
///
/// - `upstream_refused`: the model's server refused the request (a 4xx other
///   than 408 and 429), or the row cannot take it. It is refused again.
/// - `upstream_silent`: the model's server said nothing for the idle limit.
/// - `upstream_error`: the rest (not reached, a 5xx, a stream that broke off).
///   Asked again, it may pass.
fn upstream_said(row: &LlmModel, error: &ChatError) -> &'static str {
    let said: String = error.said.chars().take(200).collect();
    tracing::warn!(row = %row.id, error = %said, "a row failed a chat request");
    match error.failure {
        ChatFailure::Refused => "upstream_refused",
        ChatFailure::Silent => "upstream_silent",
        ChatFailure::Broken => "upstream_error",
    }
}

pub async fn chat_completions(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    serve(state, principal, headers, Dialect::OpenAi, body).await
}

pub async fn messages(State(state): State<AppState>, Extension(principal): Extension<Principal>, headers: HeaderMap, body: Bytes) -> Result<Response, ApiError> {
    serve(state, principal, headers, Dialect::Anthropic, body).await
}

/// [`serve_noted`], whose failure is recorded with what it was for: the row it
/// picked, else the model the call named (failed-call-row-in-activity-2026-12-09.md).
/// Before, only an answer said its row, and the record of calls showed a
/// failed chat call with no model.
async fn serve(state: AppState, principal: Principal, headers: HeaderMap, dialect: Dialect, body: Bytes) -> Result<Response, ApiError> {
    let mut note = crate::activity::Served { row_id: String::new(), model: None, waited_ms: None };
    serve_noted(state, principal, headers, dialect, body, &mut note).await.map_err(|error| error.served(note))
}

async fn serve_noted(state: AppState, principal: Principal, headers: HeaderMap, dialect: Dialect, body: Bytes, note: &mut crate::activity::Served) -> Result<Response, ApiError> {
    let token = principal.0;
    let policy = &token.policy;
    let value: Value = serde_json::from_slice(&body).map_err(|_| invalid("invalid_json"))?;
    let mut request = match dialect {
        Dialect::OpenAi => openai_wire::parse(&value)?,
        Dialect::Anthropic => anthropic_wire::parse(&value)?,
    };
    drop(value);
    note.model = Some(request.model.clone()).filter(|model| !model.is_empty());
    if !policy.allows_service(ServiceKind::Llm) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    // A request that declares the server tool and may not search is refused
    // rather than answered without searching, which the caller would not see.
    if request.web_search.is_some() && !policy.allows_service(ServiceKind::Search) {
        return Err(invalid("web_search_not_allowed"));
    }
    // The results the conversation holds sealed are read back first: one that
    // is not this token's, or was changed, refuses the request.
    let sealer = if request.web_search.is_some() || request.searches.holds_sealed() { Some(web_search::sealer(&state).await?) } else { None };
    if let Some(sealer) = &sealer {
        web_search::open(&mut request.messages, &request.searches, sealer, &token.id)?;
    }
    let end_user = end_user_of(&headers, &request)?;
    // A reply given whole has no stream to tell the wait in.
    let wait_events = wants_wait_events(&headers)? && request.stream;
    let asked = requested_class(&headers)?.or(request.tier);
    let window = headers.get(extensions::WINDOW).and_then(|value| value.to_str().ok()).map(str::trim).filter(|id| !id.is_empty()).map(str::to_string);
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

    let (rows, bundles, disabled) = load_tables(&state).await?;
    let mut target = models::resolve(policy, &rows, &bundles, &disabled, &request.model)?;
    // A request under a window goes to the window's row, a bundle's included.
    let mut under_window: Option<WindowPermit> = None;
    if let Some(id) = &window {
        let window_row = serving.windows.row_of(&token.id, id).ok_or_else(|| window_refused(Refusal::Unknown))?;
        let row = target.rows().into_iter().find(|row| row.id == window_row).cloned().ok_or_else(|| {
            // The window's row of a bundle that the admin has since turned off.
            let off = rows.iter().any(|row| row.id.as_deref() == Some(window_row.as_str()) && disabled.row_off(row));
            if off { models::disabled_error() } else { window_refused(Refusal::WrongRow) }
        })?;
        under_window = Some(serving.windows.enter(&token.id, id, &[&row.id]).map_err(window_refused)?);
        target = Target::Row(row);
    }
    let picked = pick(&state, &token.id, end_user.as_deref(), &target)?;
    let row = picked.row.clone();
    *note = crate::activity::Served { row_id: row.id.clone(), model: Some(row.model.clone()), waited_ms: None };
    // Whether the row takes images is what `/v1/models` says of it: its row,
    // else what was found when its model was tried (`model_checks`), else what
    // its server said in the last round (`row_facts`). Not known is tried.
    let abilities = crate::row_facts::Heard::of(&state).abilities(&row);
    if request.has_images && abilities.images == Some(false) {
        return Err(invalid("images_not_supported"));
    }
    // The server tool is a tool the model calls: a row whose model calls none
    // cannot search (`/v1/models` says so of it).
    if request.web_search.is_some() && abilities.tools == Some(false) {
        return Err(invalid("web_search_not_supported"));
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
    // The slots are given round the tokens that wait for the row, and a
    // token's turn round its end users: not to the one that asks most, and
    // what a token says of its users does not reach another token's share.
    let caller = Caller::of(&token.id, end_user.as_deref());
    // A request taken while its window closes holds a use of its own (`WindowPermit::attached`).
    let windowed = under_window.as_ref().is_some_and(WindowPermit::attached);

    // An Anthropic row that takes the system messages in their place is sent
    // them there, and every thought; any other has the ones said joined to its
    // `system` (`anthropic_wire::Notes`).
    // What the model was found to do when tried fills what the row leaves empty (model-checks-2026-11-25.md).
    let wire = crate::row_facts::Heard::of(&state).call_row(&row);
    let in_place = row.provider == LlmProvider::Anthropic && (serving.system_in_place)(&wire);
    request.settle_system(in_place);
    attach_thinking(&mut request, &row, picked.keeps_thinking);
    let system_messages = if in_place { ant::SystemMessages::InPlace } else { ant::SystemMessages::Joined };
    let client = LlmClient::new(&wire, &serving.http)
        .with_thinking(request.ask)
        .with_thinking_level(request.level)
        .with_options(request.options.clone())
        .with_system_messages(system_messages)
        // The calls the caller asked to see as they are written (`eager_input_streaming`):
        // the row is asked to stream them too, and their drafts are told (tool-draft-events-2026-12-21.md).
        .with_drafted(Drafted::of(std::mem::take(&mut request.drafted)));
    let tools = (!request.tools.is_empty()).then(|| std::mem::take(&mut request.tools));
    let mut held = Held { _permit: permit, _picked: picked, window: under_window };
    // The server tool's part of the request: its searches run between the
    // model's steps, all on this row (`web_search`). None: one step, as ever.
    let pending = request.searches.take_pending();
    let turn = match (request.web_search.take(), &sealer) {
        (Some(declared), Some(sealer)) => Some(web_search::Turn::new(state.clone(), token.clone(), declared, sealer.clone(), request.searches.turn_calls)),
        _ => None,
    };
    let searching = turn.is_some();
    let shown_model = target.name().to_string();
    // What the row is remembered for once it has answered: the end user's
    // conversation on the bundle.
    let conversation = match &target {
        Target::Bundle { bundle, .. } => Some((token.id.clone(), end_user.clone(), bundle.id.clone())),
        Target::Row(_) => None,
    };
    let answered = move |serving: &Serving, row: &str| {
        if let Some((token, end_user, bundle)) = &conversation {
            serving.remember(token, end_user.as_deref(), bundle, row);
        }
    };

    if !request.stream {
        let (mut messages, mut tools, mut client, mut turn) = (std::mem::take(&mut request.messages), tools, client, turn);
        // The blocks of the steps before the last: the searches the last
        // request left (its `pause_turn`, or a tool of the caller's beside
        // them) first, then each step and the results of its searches.
        let mut before = match turn.as_mut() {
            Some(turn) => turn.run_pending(pending, &mut messages).await,
            None => Vec::new(),
        };
        let reply = loop {
            // A step holds the row's slot and model for its call alone, not while
            // its searches run.
            let (sent, sent_tools) = step_input(&mut messages, &mut tools, searching);
            // A `batch` step is stopped when an interactive call needs its slot
            // or another model of its group, and runs again, its caller not told
            // (batch-preemption-2026-11-29.md); at most `MAX_STOPS` times.
            let mut stops = 0;
            let reply = loop {
                let slot = match stops {
                    0 => serving.take_slot(&row, caller.clone(), class, |_| {}).await?,
                    _ => serving.take_slot_again(&row, caller.clone(), class).await?,
                };
                let windowed = held.window.as_ref().is_some_and(WindowPermit::attached);
                let model = serving.take_model(&row, class, windowed).await?;
                let mut sink = ();
                if class != LeaseClass::Batch || stops >= MAX_STOPS {
                    break client.chat(&serving.catalog, sent.clone(), sent_tools.clone(), false, &mut sink, std::future::pending()).await.map_err(|error| upstream_failed(&row, &error))?;
                }
                // Streamed from the row and put together here as a whole reply is: a server stops
                // generating when its stream is closed (PA-194), which a whole reply's server may not.
                let call = client.chat(&serving.catalog, sent.clone(), sent_tools.clone(), true, &mut sink, std::future::pending());
                let window_use = held.window.as_ref().and_then(WindowPermit::model_use);
                let model_wanted = async {
                    match (&model, &window_use) {
                        (Some(held), _) => held.asked_to_yield(LeaseClass::Interactive).await,
                        (None, Some((key, id))) if serving.gpu.asked_to_yield(key, id, LeaseClass::Interactive).await => {}
                        _ => std::future::pending().await,
                    }
                };
                // The call is dropped (its connection closed, and the server stops) before what follows.
                tokio::select! {
                    reply = call => break reply.map_err(|error| upstream_failed(&row, &error))?,
                    _ = slot.preemptible() => {}
                    _ = model_wanted => {
                        // The window's use goes to the interactive caller: the step holds a use of its own when it runs again.
                        if let Some(window) = held.window.as_mut() {
                            window.detach();
                        }
                    }
                }
                drop((slot, model));
                stops += 1;
                tracing::info!(row = %row.id, stops, "a batch step made way for an interactive call; it runs again");
            };
            let Some(turn) = turn.as_mut() else { break reply };
            match turn.plan(reply) {
                web_search::Step::Last(shown) => break turn.finish(shown),
                web_search::Step::Search { shown, reply, calls } => {
                    before.extend(anthropic_wire::blocks_of(&shown, request.wants_thinking, true));
                    let mut results = Vec::with_capacity(calls.len());
                    for call in &calls {
                        let searched = turn.search(call).await;
                        before.push(searched.block);
                        results.push(searched.message);
                    }
                    turn.go_on(&mut messages, reply, &calls, results);
                    client = after_search(client, &request.options);
                }
            }
        };
        drop(held);
        answered(&serving, &row.id);
        let value = match dialect {
            Dialect::OpenAi => openai_wire::render(&shown_model, &reply),
            Dialect::Anthropic => anthropic_wire::render_turn(&shown_model, before, &reply, request.wants_thinking, searching),
        };
        return Ok(served_by(Json(value).into_response(), class, &check.ignored, &row));
    }

    let writer: Box<dyn StreamWriter> = match dialect {
        Dialect::OpenAi => Box::new(openai_wire::Stream::new(&shown_model, request.include_usage)),
        Dialect::Anthropic => Box::new(anthropic_wire::Stream::new(&shown_model, row.provider.speaks_anthropic(), request.wants_thinking).searching(searching)),
    };
    let (sender, mut receiver) = mpsc::channel::<Piece>(64);
    let (mut messages, mut tools, mut client, mut turn) = (std::mem::take(&mut request.messages), tools, client, turn);
    let options = request.options.clone();
    let task_row = row.clone();
    tokio::spawn(async move {
        // The request's holds last as long as the reply is being made.
        let _held = held;
        // The searches the last request left run first, holding no slot. Their
        // results go out once the slot is given: before the model's words, and
        // after a wait the caller is told of.
        let mut first_blocks = match turn.as_mut() {
            Some(turn) => tokio::select! {
                blocks = turn.run_pending(pending, &mut messages) => blocks,
                _ = sender.closed() => return,
            },
            None => Vec::new(),
        };
        loop {
            // The slot and the model are waited for here, so that a caller who
            // asked is told of each wait in the stream, in every step (a step after a search
            // waits like the first: nothing of the reply is open between steps); a caller who
            // goes away while it waits leaves the queue.
            let told = AtomicBool::new(false);
            let slot = tokio::select! {
                slot = serving.take_slot(&task_row, caller.clone(), class, |ahead| {
                    if wait_events {
                        told.store(true, Ordering::Relaxed);
                        let _ = sender.try_send(Piece::Wait { stage: WaitStage::Slot, ahead: Some(ahead) });
                    }
                }) => slot,
                _ = sender.closed() => return,
            };
            let slot = match slot {
                Ok(slot) => slot,
                Err(refused) => {
                    let _ = sender.send(Piece::Refused(refused)).await;
                    return;
                }
            };
            if told.load(Ordering::Relaxed) {
                let _ = sender.send(Piece::Waited(WaitStage::Slot)).await;
            }
            // The GPU group's turn (`queue`), and the model's loading (`loading`): from the arbiter's table.
            let (queued, loading) = (AtomicBool::new(false), AtomicBool::new(false));
            let model = tokio::select! {
                model = serving.take_model_noting(&task_row, class, windowed, |wait| {
                    if !wait_events {
                        return;
                    }
                    match wait {
                        ModelWait::Queued { ahead } => {
                            queued.store(true, Ordering::Relaxed);
                            let _ = sender.try_send(Piece::Wait { stage: WaitStage::Queue, ahead: Some(ahead) });
                        }
                        ModelWait::Loading => {
                            // The turn came: the queue's wait is over, and what was in the way is unloaded.
                            if queued.swap(false, Ordering::Relaxed) {
                                let _ = sender.try_send(Piece::Waited(WaitStage::Queue));
                            }
                            loading.store(true, Ordering::Relaxed);
                            let _ = sender.try_send(Piece::Wait { stage: WaitStage::Loading, ahead: None });
                        }
                    }
                }) => model,
                _ = sender.closed() => return,
            };
            let model = match model {
                Ok(model) => model,
                Err(refused) => {
                    let _ = sender.send(Piece::Refused(refused)).await;
                    return;
                }
            };
            if queued.load(Ordering::Relaxed) {
                let _ = sender.send(Piece::Waited(WaitStage::Queue)).await;
            }
            // A model that was not loaded is loaded by this call: the caller is told, until the
            // model says its first word.
            let loading_open = Arc::new(AtomicBool::new(false));
            if wait_events && (loading.load(Ordering::Relaxed) || model.as_ref().is_some_and(|held| held.is_fresh())) {
                if !loading.load(Ordering::Relaxed) {
                    let _ = sender.send(Piece::Wait { stage: WaitStage::Loading, ahead: None }).await;
                }
                loading_open.store(true, Ordering::Relaxed);
            }
            for block in std::mem::take(&mut first_blocks) {
                let _ = sender.send(Piece::Block(block)).await;
            }
            let stop = {
                let sender = sender.clone();
                async move { sender.closed().await }
            };
            let mut sink = Forward { sender: sender.clone(), loading: loading_open.clone(), drafts: DraftThrottle::default() };
            let (sent, sent_tools) = step_input(&mut messages, &mut tools, searching);
            let finished = client.chat(&serving.catalog, sent, sent_tools, true, &mut sink, stop).await;
            // A step that said nothing (a tool call alone) is as loaded as one that did.
            if loading_open.swap(false, Ordering::Relaxed) {
                let _ = sender.send(Piece::Waited(WaitStage::Loading)).await;
            }
            drop((slot, model));
            let reply = match finished {
                Ok(reply) => reply,
                Err(error) => {
                    let _ = sender.send(Piece::Failed(upstream_said(&task_row, &error))).await;
                    return;
                }
            };
            let Some(turn) = turn.as_mut() else {
                answered(&serving, &task_row.id);
                let _ = sender.send(Piece::Done(reply)).await;
                return;
            };
            match turn.plan(reply) {
                web_search::Step::Last(shown) => {
                    answered(&serving, &task_row.id);
                    let _ = sender.send(Piece::Done(turn.finish(shown))).await;
                    return;
                }
                web_search::Step::Search { shown, reply, calls } => {
                    let _ = sender.send(Piece::Step(shown)).await;
                    let mut results = Vec::with_capacity(calls.len());
                    for call in &calls {
                        // A caller who goes away stops the search, and with it the request.
                        let searched = tokio::select! {
                            searched = turn.search(call) => searched,
                            _ = sender.closed() => return,
                        };
                        let _ = sender.send(Piece::Block(searched.block)).await;
                        results.push(searched.message);
                    }
                    turn.go_on(&mut messages, reply, &calls, results);
                    client = after_search(client, &options);
                }
            }
        }
    });

    // The first piece decides the status: a request that fails at once is an
    // HTTP error, not an event in a stream that already said 200. A wait the
    // caller asked to be told of is a piece: what fails after it is an event.
    let first = receiver.recv().await.ok_or_else(|| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal"))?;
    match first {
        Piece::Failed(code) => return Err(ApiError::new(StatusCode::BAD_GATEWAY, code)),
        Piece::Refused(refused) => return Err(refused),
        _ => {}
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
                Some(Piece::Wait { stage, ahead }) => events.writer.wait(stage, ahead, false),
                // The slot's end says `ahead: 0` as it always has; the others say none.
                Some(Piece::Waited(stage)) => events.writer.wait(stage, (stage == WaitStage::Slot).then_some(0), true),
                Some(Piece::Content(text)) => events.writer.content(&text),
                Some(Piece::Thinking(text)) => events.writer.thinking(&text),
                Some(Piece::Step(reply)) => events.writer.step(&reply),
                Some(Piece::Block(block)) => events.writer.block(&block),
                Some(Piece::Draft(draft)) => events.writer.draft(&draft),
                Some(Piece::Prompt(tokens)) => {
                    events.writer.prompt_read(tokens);
                    Vec::new()
                }
                Some(Piece::Done(reply)) => {
                    events.finished = true;
                    events.writer.finish(&reply)
                }
                // The slot or the model not given after a wait the caller was told of.
                Some(Piece::Refused(refused)) => {
                    events.finished = true;
                    events.writer.fail(refused.code())
                }
                // The row's failure, of its kind (`upstream_said`).
                Some(Piece::Failed(code)) => {
                    events.finished = true;
                    events.writer.fail(code)
                }
                // A task that is gone without saying.
                None => {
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
    Ok(served_by(response, class, &check.ignored, &row))
}

/// What a request holds from the moment it is taken: its place among the
/// token's running requests (a request that waits for a slot is counted), its
/// row's share of the group's tally, and its window. The slot of the row and
/// the row's model are held beside it once given (`Serving::take_slot`,
/// `Serving::take_model`).
struct Held {
    _permit: Permit,
    _picked: Picked,
    window: Option<WindowPermit>,
}

/// A piece of a streamed reply, from the task that makes it to the response.
enum Piece {
    /// Still waiting (`X-AI-Wait-Events`): for `stage`, this many calls ahead where that is said.
    Wait { stage: WaitStage, ahead: Option<usize> },
    /// The wait of `stage` is over, after a wait the caller was told of.
    Waited(WaitStage),
    /// The slot or the model was not given.
    Refused(ApiError),
    Content(String),
    Thinking(String),
    Prompt(u64),
    /// A step the reply goes on from, as the caller is shown it: the router
    /// runs its searches (`web_search`).
    Step(AssistantReply),
    /// A block the router made: a search's results.
    Block(Value),
    /// How far a call of a tool the request drafts is written.
    Draft(extensions::Draft),
    Done(AssistantReply),
    /// The row failed: its code (`upstream_said`).
    Failed(&'static str),
}

/// What a step is sent: the conversation and the tools, taken whole for a
/// request of one step, copied for one that may go on (`goes_on`: the server
/// tool's steps add to them).
fn step_input(messages: &mut Vec<Value>, tools: &mut Option<Vec<Value>>, goes_on: bool) -> (Vec<Value>, Option<Vec<Value>>) {
    if goes_on {
        (messages.clone(), tools.clone())
    } else {
        (std::mem::take(messages), tools.take())
    }
}

/// The client of the steps after one that searched. A tool the request forced
/// (`tool_choice` `any`, or `web_search` by name) has been called: the model
/// goes on free to answer, as it would otherwise be made to search at every
/// step.
fn after_search(client: LlmClient, options: &CallOptions) -> LlmClient {
    match options.tool_choice {
        ToolChoice::Auto => client,
        _ => client.with_options(CallOptions { tool_choice: ToolChoice::Auto, ..options.clone() }),
    }
}

struct Forward {
    sender: mpsc::Sender<Piece>,
    /// The caller was told the model loads: said over with the first thing the model says.
    loading: Arc<AtomicBool>,
    /// The drafts let through: a few a second for each call, not one a token.
    drafts: DraftThrottle,
}

impl Forward {
    async fn loaded(&self) {
        if self.loading.swap(false, Ordering::Relaxed) {
            let _ = self.sender.send(Piece::Waited(WaitStage::Loading)).await;
        }
    }
}

impl ReplySink for Forward {
    async fn content(&mut self, text: &str) {
        self.loaded().await;
        let _ = self.sender.send(Piece::Content(text.to_string())).await;
    }

    async fn thinking(&mut self, text: &str) {
        self.loaded().await;
        let _ = self.sender.send(Piece::Thinking(text.to_string())).await;
    }

    async fn prompt_read(&mut self, usage: ContextUsage) {
        self.loaded().await;
        let _ = self.sender.send(Piece::Prompt(usage.prompt_tokens)).await;
    }

    /// Only for the tools the request drafts (`LlmClient::with_drafted`).
    async fn tool_draft(&mut self, draft: &ToolDraft) {
        self.loaded().await;
        if !self.drafts.allows(draft, std::time::Instant::now()) {
            return;
        }
        let told = extensions::Draft { index: draft.index, tool: draft.tool.clone(), target: draft.target.clone(), lines: draft.lines as u64, bytes: draft.bytes as u64 };
        let _ = self.sender.send(Piece::Draft(told)).await;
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
    let (rows, bundles, disabled) = load_tables(&state).await?;
    let listed = models::listing(&principal.0.policy, &rows, &bundles, &disabled, &state.liveness.snapshot(), &crate::row_facts::Heard::of(&state), state.serving.search.is_some());
    let first = listed.first().map(|entry| entry.id.clone());
    let last = listed.last().map(|entry| entry.id.clone());
    Ok(Json(json!({"object": "list", "data": listed, "has_more": false, "first_id": first, "last_id": last})))
}

/// `GET /v1/models/{id}`.
pub async fn model(State(state): State<AppState>, Extension(principal): Extension<Principal>, Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let (rows, bundles, disabled) = load_tables(&state).await?;
    models::listing(&principal.0.policy, &rows, &bundles, &disabled, &state.liveness.snapshot(), &crate::row_facts::Heard::of(&state), state.serving.search.is_some())
        .into_iter()
        .find(|entry| entry.id == id)
        .map(|entry| Json(json!(entry)))
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))
}

#[cfg(test)]
mod tests;
