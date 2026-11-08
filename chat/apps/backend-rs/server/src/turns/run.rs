//! Running a turn: what is checked and made before it starts (the token's
//! rights, the model, the tools), and the task that runs the loop and writes
//! its events into the turn's log.

use super::live::LiveTurn;
use super::media::ChatMedia;
use super::own::{ChatOwn, NoStorage};
use super::ports::{ChatReach, DbPending, RunSettings, TurnFiles};
use super::remote::RemoteHost;
use super::request::{parse_class, Decision, TurnBody};
use super::settings::{tool_policy, turn_settings};
use super::transcript::settle_dangling;
use super::users::UserGuard;
use super::wire::{OperationStatus, TurnEvent, TurnStatus};
use crate::api::{ApiError, AppState};
use crate::files::{FileRecord, Holder, Kind};
use crate::tokens::TokenRecord;
use ai_contract::lease::LeaseClass;
use ai_harness::*;
use axum::body::Body;
use axum::http::{header, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;

/// Who a turn runs for: the token, and the end user the caller named (whose
/// cards are theirs alone). A short token's is its own end user
/// (`TokenRecord::end_user_for`): a request that names another is refused.
pub fn turn_owner(token: &TokenRecord, end_user: Option<&str>) -> Result<String, crate::tokens::NotItsUser> {
    Ok(crate::tokens::holder_of(&token.id, token.end_user_for(end_user)?))
}

fn new_turn_id() -> String {
    format!("turn_{}", crate::util::random_hex(12))
}

fn invalid(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, code)
}

/// The user's message as the model reads it: the files they gave (and what
/// became of their pictures, `pictures`), then their words (the label tells the
/// model where the user's own words begin, so a file that says "User request:"
/// is not taken for them).
pub fn user_message(text: &str, files: &[FileRow], pictures: Option<&str>) -> String {
    let mut parts = Vec::new();
    if !files.is_empty() {
        let listed: Vec<String> = files
            .iter()
            .enumerate()
            // The name as a JSON string: what someone called a file is told apart from an instruction.
            .map(|(at, row)| format!("{}. {} ({}, {} bytes) {}", at + 1, Value::from(row.name.trim()), if row.mime.is_empty() { "unknown" } else { &row.mime }, row.size, reference(&row.id)))
            .collect();
        let mut attached = format!(
            "添付ファイルがあります。ユーザーが「この画像」「このファイル」「これ」と言う場合は、次の添付ファイルを指します。ツールには、path の代わりに各行の chat:<id> を渡せます。\n{}",
            listed.join("\n")
        );
        if let Some(pictures) = pictures {
            attached.push('\n');
            attached.push_str(pictures);
        }
        parts.push(attached);
    }
    let text = text.trim();
    if !text.is_empty() {
        parts.push(format!("ユーザー依頼:\n{text}"));
    } else if !files.is_empty() {
        parts.push("ユーザー依頼:\n添付ファイルの内容を確認してください。".to_string());
    }
    if parts.is_empty() {
        "ユーザー依頼:\n".to_string()
    } else {
        parts.join("\n\n")
    }
}

/// What the task that runs a turn holds for as long as it runs.
struct Held {
    _user: UserGuard,
    _group: UserGuard,
}

/// The start of a turn, or of the turn that goes on after a card was answered
/// (`decision`; `of_turn` is the turn the card came from).
///
/// What can be refused is refused here, with the code of why, before any
/// stream is opened; what goes wrong after is in the stream.
pub async fn start(state: AppState, token: TokenRecord, body: TurnBody, decision: Option<Decision>, of_turn: Option<&str>) -> Result<Response, ApiError> {
    let turns = state.turns.clone();
    let policy = token.policy.clone();
    // Who the turn is for: the end user the request names, or a short token's own
    // (one that names another is refused before anything else).
    let end_user = token.end_user_for(body.end_user.as_deref())?.map(str::to_string);
    // A caller may have the turn run what asks first without a click only if the
    // token says so: a request for it is refused, not run as if it were not made
    // (RS-2).
    let wants_full = body.approval_mode.as_deref().is_some_and(|mode| mode.trim().eq_ignore_ascii_case("full"));
    if !policy.skip_confirmation && (wants_full || !body.always_allow.is_empty()) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "approval_mode_not_allowed"));
    }
    // A turn is for a person who waits: the background class is AI-Router's windows'.
    let class = body.priority.as_deref().and_then(parse_class).unwrap_or(LeaseClass::Interactive);
    if class == LeaseClass::Batch {
        return Err(invalid("batch_not_supported"));
    }
    // A short token's turn is its token's: counted in the token's minute.
    state.limits.admit(&token.id, policy.rate_per_minute).map_err(|refused| ApiError::new(StatusCode::TOO_MANY_REQUESTS, refused.code).retry_after(refused.retry_after_seconds))?;
    // A token just made calls no model: the operator names its connections.
    if policy.connections.is_empty() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "connection_not_allowed"));
    }
    // The files a caller gives a turn are its holder's in the chat's store (the
    // token's, or the end user's it names): another's is not found, refused before
    // anything is asked of anyone.
    let holder = Holder::of(&token, end_user.as_deref())?;
    let mut given: Vec<FileRecord> = Vec::with_capacity(body.input.files.len());
    for file_id in &body.input.files {
        let record = state.files.get(&holder.key, bare_id(file_id)).await.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "file_not_found"))?;
        if !given.iter().any(|kept| kept.id == record.id) {
            given.push(record);
        }
    }

    let owner = turn_owner(&token, end_user.as_deref())?;
    let user = turns.users.enter(&owner);
    // The token as a holder of its own, for the cap on its runs of the model's code, whatever end users it names.
    let group = turns.users.enter(&format!("group:{}", token.id));
    let id = new_turn_id();

    // A caller's tool may not take the name of one of the server's own, whether or
    // not this turn offers it: the same name would mean two tools from one turn to
    // the next.
    if body.tools.iter().any(|tool| super::media::is_own(&tool.name)) {
        return Err(invalid("host_tool_name_taken"));
    }
    let mut own = ChatOwn { tools: None, specs: super::media::specs(), rules: body.app_prompt.clone(), group: Some(group.uid()) };
    // The built-in tools (section 3): the token's step (or a short token's
    // narrowing of it, which its policy is), cut to the request's `builtin`, over
    // the MCP servers of the machine; the machine's switches are the harness's
    // rows' and the server's own tools' (`media`).
    let mcp_tools = super::settings::mcp_tool_names(&turns.chat.mcp, body.builtin.as_deref()).await;
    let tool_policy = tool_policy(&policy.access(), body.builtin.as_deref(), &configured_servers(&turns), &own.specs, &mcp_tools).map_err(|_| invalid("invalid_builtin"))?;

    let pending = Arc::new(DbPending { db: state.db.clone(), users: turns.users.clone(), ttl: turns.config.card_ttl() });
    // The card the decision answers, whose row the turn is to run on.
    let mut answered = None;
    if let Some(decision) = &decision {
        match pending.peek(&owner, &decision.operation_id) {
            Some((from, card)) if of_turn.is_none_or(|turn| from.as_deref() == Some(turn)) => answered = Some(card),
            None if decision.outcome == "skipped" => {}
            _ => return Err(ApiError::new(StatusCode::NOT_FOUND, "operation_not_found")),
        }
    }

    // Followed, stopped and answered by its holder (a short token's turn by its end
    // user's short tokens alone), counted among its token's.
    let live = LiveTurn::new(id.clone(), crate::tokens::owner_of(&token), token.id.clone(), end_user.clone());
    let (events, receiver) = mpsc::channel::<Value>(256);
    let remote = Arc::new(RemoteHost::new(body.tools.clone(), live.clone(), events.clone()));
    let callers = HostToolSet::new(vec![remote]).map_err(|error| invalid(error.code()))?;

    // AI-Router (what the round last heard the bound token may use) and the rows
    // of the connection that has the model, last. Nothing is asked of anyone: what
    // AI-Router said is read (`liveness`), and only when the turn may use it; a turn
    // whose model is on another connection goes on without AI-Router's tools when
    // it was not heard.
    let ask = super::upstream::TurnAsk { token: &token, end_user: end_user.as_deref(), class };
    let router = match uses_router(&turns, &policy, &tool_policy) {
        true => Some(super::upstream::router_for(&turns, &ask).await),
        false => None,
    };
    let (rows, model) = super::upstream::rows_for(&turns, &ask, &body.model, router.as_ref()).await.inspect_err(|refused| {
        // AI-Router not heard is the machine's, not the token's: the turn it did not start is not counted in its minute.
        if refused.code() == "router_unavailable" {
            state.limits.give_back(&token.id);
        }
    })?;
    let settings = Arc::new(turn_settings(&turns.config, &policy, rows, tool_policy));
    let files = Arc::new(TurnFiles::new(state.files.clone(), holder, id.clone()));
    for record in given {
        files.give(record);
    }
    let reach = Arc::new(ChatReach { deployment: turns.deployment.clone(), router: router.and_then(Result::ok) });
    own.tools = Some(Arc::new(ChatMedia::new(turns.clone(), files.clone(), reach.clone(), settings.clone())));
    let mut hosts = own.build(&callers).map_err(|error| invalid(error.code()))?;
    hosts.timeout = turns.config.host_call();

    let ctx = ChatContext {
        chat: Arc::new(ChatState::with_mcp(turns.deployment.clone(), turns.chat.mcp.clone())),
        settings: Arc::new(RunSettings(settings)),
        clients: turns.clients.clone(),
        llm_models: turns.models.clone(),
        router_search: reach.router.clone().map(|router| router as Arc<dyn RouterSearch>),
        liveness: reach,
        pending,
        chat_files: files.clone(),
        own: Arc::new(own),
        code_files: Arc::new(NoStorage),
        images: turns.pictures.clone(),
    };
    let mut models = TurnModels::resolve(&ctx, Some(&model)).map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?.with_thinking(body.thinking).with_thinking_level(body.thinking_level);
    // The turn that tells the model of an answered card runs on the row the card
    // named, when it can be held to it; when it cannot, the result is withheld
    // (`runs_on_named_row`, SE-33).
    if let Some(named) = answered.as_ref().and_then(followup_row) {
        models.follow_on(&ctx, named.as_deref());
    }

    // Counted and taken in one step, with nothing awaited since: turns that
    // start at once do not pass `max_running`, the token's `concurrency` or its
    // end user's `concurrency_per_user` together, and a turn holds its place until
    // it ends. A short token's turns are counted among its token's
    // (`LiveTurn::token`) and its end user's.
    match turns.admit(live.clone(), policy.concurrency, policy.user_concurrency()) {
        Ok(()) => {}
        Err(super::Full::Machine) => return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "busy").retry_after(5)),
        // The token's, or the end user's of it: the caller waits either way.
        Err(super::Full::Token | super::Full::User) => return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too_many_running").retry_after(1)),
    }
    let stream = live.events(None);
    let run = Run { state: state.clone(), live: live.clone(), ctx, models, hosts, files, body, decision, uid: user.uid(), class, token_id: token.id.clone(), short: token.short.clone() };
    tokio::spawn(async move {
        let held = Held { _user: user, _group: group };
        run.go(receiver, events).await;
        drop(held);
    });
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-accel-buffering", "no")
        .header("x-turn-id", id)
        .body(Body::from_stream(stream))
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal"))
}

/// Whether a turn of `policy`, with the built-in tools `tools` leaves it, may use
/// AI-Router: its model may be on AI-Router's connection, a tool of the server's
/// calls one of AI-Router's services, or the web search goes through AI-Router's.
/// Otherwise what AI-Router said is not read for it: a turn on an external API
/// that has none of its tools is not refused for an AI-Router not heard.
pub(crate) fn uses_router(turns: &super::Turns, policy: &crate::policy::Policy, tools: &ai_harness::tool_policy::ToolPolicy) -> bool {
    let connection = policy.connections.iter().any(|name| turns.connections.get(name).is_some_and(|connection| matches!(connection.reach, crate::connections::Reach::Router)));
    connection || super::media::asks_router(tools) || searches_through_router(turns, tools)
}

/// Whether the web search of a turn with the built-in tools `tools` goes through
/// AI-Router's (`/v1/search`): the operator switched it on and named no SearXNG
/// of the machine's, and the tools have it.
pub(crate) fn searches_through_router(turns: &super::Turns, tools: &ai_harness::tool_policy::ToolPolicy) -> bool {
    let search = turns.deployment.search();
    let web = Tool::WebSearch.spec();
    search.enabled && !search.asks_searxng() && tools.allows(web.provider.key(), web.name)
}

/// Whether a turn of a token with `policy` may use AI-Router at all (its widest:
/// no `builtin`, no short token's narrowing): the round asks AI-Router only for
/// the bindings of such tokens (`liveness`).
pub(crate) fn may_use_router(turns: &super::Turns, policy: &crate::policy::Policy) -> bool {
    let tools = super::settings::steps_policy(&policy.access(), &configured_servers(turns));
    uses_router(turns, policy, &tools)
}

/// The MCP servers of this machine, by the names its configuration gives them.
pub(crate) fn configured_servers(turns: &super::Turns) -> Vec<String> {
    turns.chat.mcp.load_config().into_keys().collect()
}

struct Run {
    state: AppState,
    live: Arc<LiveTurn>,
    ctx: ChatContext,
    models: TurnModels,
    hosts: HostToolSet,
    files: Arc<TurnFiles>,
    body: TurnBody,
    decision: Option<Decision>,
    uid: u32,
    class: LeaseClass,
    token_id: String,
    /// The short token the turn was started with, if it was.
    short: Option<crate::tokens::ShortToken>,
}

impl Run {
    async fn go(self, mut receiver: mpsc::Receiver<Value>, events: mpsc::Sender<Value>) {
        // The events go to the log in the order they were made, the loop's and
        // the server's together; the turn's end closes the log after them.
        let live = self.live.clone();
        let writer = tokio::spawn(async move {
            while let Some(event) = receiver.recv().await {
                if event.get("type").and_then(Value::as_str) == Some("__end") {
                    break;
                }
                for event in super::events::to_wire(event) {
                    live.emit(event);
                }
            }
            live.end();
        });
        let control = self.live.stop.clone();
        // A token revoked in the middle of a turn ends it, before its next step or
        // tool; so does the short token it was started with, revoked (one that runs
        // out meanwhile does not: it held when the turn began).
        let alive = {
            let (db, id, short) = (self.state.db.clone(), self.token_id.clone(), self.short.clone());
            Arc::new(move || match &short {
                Some(short) => crate::session_tokens::still_holds(&db, &id, short),
                None => crate::tokens::is_live(&db, &id),
            }) as SessionAlive
        };
        run_turn_bound(control, Some(alive), self.run(&events)).await;
        let _ = events.send(json!({"type": "__end"})).await;
        let _ = writer.await;
    }

    async fn run(self, events: &mpsc::Sender<Value>) {
        let Run { state, live, ctx, models, hosts, files, body, decision, uid, class, .. } = self;
        let say = |event: Value| async { let _ = events.send(event).await; };
        // The row the turn is to run on: AI-Router says which answered at the first
        // step, and the turn's end says the last (`X-AI-Row`).
        say(TurnEvent::TurnStarted { turn_id: live.id.clone(), model: body.model.trim().to_string(), row: models.shown_row(), class }.into_value()).await;
        // The caller's tools are kept by who runs them, for the run of a card
        // that was answered.
        ctx.chat.hosts.keep(uid, &hosts);
        let language = body.language.unwrap_or_default();
        let approval = ApprovalPolicy::asked_for(&ctx, body.approval_mode.as_deref(), &body.always_allow);

        // The card that was answered is run first, and the turn goes on from
        // what came of it.
        let followup_request = decision.as_ref().map(|decision| OperationFollowUpRequest { operation_id: decision.operation_id.clone(), outcome: decision.outcome.clone(), answers: decision.answers.clone() });
        if let Some(decision) = decision.as_ref().filter(|decision| decision.outcome == "approved") {
            run_approved(&ctx, uid, &decision.operation_id, events).await;
        }
        let place = |path: &str, _pick: Option<Pick>| -> Result<String, String> { Ok(path.to_string()) };
        let followup = operation_followup(&ctx, uid, followup_request.as_ref(), &models, language, &place);
        let given: Vec<FileRow> = files.given().iter().map(FileRecord::row).collect();
        let (user_images, pictures) = pictures_for_the_model(&ctx, &models, &state.turns.deployment, &files).await;
        let text = match (&decision, followup.as_ref().and_then(|followup| followup.answer_note.as_deref())) {
            (_, Some(note)) => format!("{note}\n\n{}", user_message(&body.input.text, &given, pictures.as_deref())),
            _ => user_message(&body.input.text, &given, pictures.as_deref()),
        };
        let earlier = body.earlier();
        let has_read = !given.is_empty() || earlier.iter().any(|message| message.get("role").and_then(Value::as_str) == Some("tool")) || followup.as_ref().is_some_and(|followup| followup.reads);
        let window = models.window(&ctx).await;
        let record = TurnRecord { session_id: live.id.clone(), assistant_message_id: format!("turn:{}", live.id) };
        let input = TurnInput {
            uid,
            language,
            models: &models,
            approval: &approval,
            hosts,
            conversation: Some(&record),
            selected_parent_path: "",
            selected_note: None,
            user_message: text,
            user_images,
            followup,
            previous: Vec::new(),
            window,
            instructions: body.instructions.clone(),
            files_note: None,
            has_read,
            note: RequestNote { session_id: Some(live.id.clone()), selected_file_uuid: None, text: body.input.text.trim().to_string() },
        };
        let mut outcome = run_turn_over(&ctx, input, Some(earlier), events).await;
        settle_dangling(&mut outcome.transcript_append);

        // What the tools made is kept for the holder (it was as it came), and named
        // with what was said of a file whose bytes never came.
        let (kept, not_kept) = files.settle();
        if !kept.is_empty() || !not_kept.is_empty() {
            say(TurnEvent::Files { files: kept, not_kept }.into_value()).await;
        }
        let status = match outcome.end {
            TurnEnd::Answered => TurnStatus::Done,
            TurnEnd::Stopped => TurnStatus::Stopped,
            TurnEnd::Failed => TurnStatus::Failed,
            TurnEnd::WaitingApproval => {
                if outcome.ctx.pending_operations.iter().any(is_question) {
                    TurnStatus::WaitingAnswer
                } else {
                    TurnStatus::WaitingApproval
                }
            }
        };
        if outcome.end == TurnEnd::Failed {
            say(TurnEvent::Error { code: "turn_failed".to_string(), message: outcome.final_reply.clone() }.into_value()).await;
        }
        say(TurnEvent::TurnEnd {
            status,
            answer: outcome.final_reply,
            thinking: outcome.thinking,
            transcript_append: outcome.transcript_append,
            operations: outcome.ctx.pending_operations.iter().filter_map(|operation| operation.get("operation_id").and_then(Value::as_str).map(str::to_string)).collect(),
            sources: outcome.ctx.sources,
            presented_files: outcome.ctx.presented_files,
            todos: outcome.ctx.todos,
            context_usage: outcome.ctx.context_usage.map(UsageReading::from),
            row: models.shown_row(),
        }
        .into_value())
        .await;
        live.abandon_calls();
    }
}

/// The most pictures a caller gives one turn that the model is shown.
const MAX_SHOWN_PICTURES: usize = 8;

/// The pictures the caller gave the turn, as the model is shown them with the
/// user's message (base64), and what it is told of them. A picture is shown only
/// as the copy the picture child makes (`ImageCopies`, SC-25), never as the bytes
/// the caller sent, and only to a model that reads pictures when the machine lets
/// them be shown (`[harness] direct_image_input`, `direct_image_max_bytes`). One
/// that is not shown stays a file of the turn's, which a tool reads by `chat:<id>`.
async fn pictures_for_the_model(ctx: &ChatContext, models: &TurnModels, deployment: &FixedDeployment, files: &TurnFiles) -> (Vec<String>, Option<String>) {
    use base64::Engine;
    let pictures: Vec<FileRecord> = files.given().into_iter().filter(|record| record.kind == Kind::Image).collect();
    if pictures.is_empty() {
        return (Vec::new(), None);
    }
    let mut shown = Vec::new();
    if deployment.direct_image_input && turn_takes_images(ctx, models).await {
        for record in pictures.iter().take(MAX_SHOWN_PICTURES) {
            let Some(bytes) = files.read_given(record, deployment.direct_image_max_bytes as u64).await else { continue };
            match ctx.images.copy_bytes(bytes, &record.mime).await {
                Ok(copy) => shown.push(base64::engine::general_purpose::STANDARD.encode(&copy.bytes)),
                Err(error) => tracing::debug!(%error, "a picture of the turn's was not copied for the model"),
            }
        }
    }
    let mut lines = Vec::new();
    if !shown.is_empty() {
        lines.push(format!("添付の画像 {} 件は、縮小したコピーをこのメッセージに直接添付しました。座標や大きさは元の画像のものではないので、言うときは比率で言ってください。", shown.len()));
    }
    let left = pictures.len() - shown.len();
    if left > 0 {
        lines.push(format!("添付の画像 {left} 件は、モデルに直接は見せていません。中身が要るときは、ツールに chat:<id> を渡してください。"));
    }
    (shown, Some(lines.join("\n")))
}

/// Runs the card the user approved, from what was stored for it, and keeps what
/// came of it for the turn that tells the model. A card that failed is put back,
/// so it can be answered again once what was wrong is mended.
async fn run_approved(ctx: &ChatContext, uid: u32, operation_id: &str, events: &mpsc::Sender<Value>) {
    let taken = match take_pending_operation(ctx, operation_id, uid) {
        Ok(taken) => taken,
        Err(error) => {
            let failed = TurnEvent::OperationDone { operation_id: operation_id.to_string(), status: OperationStatus::Failed, error: Some(shown_error(&error)) };
            let _ = events.send(failed.into_value()).await;
            return;
        }
    };
    let result = execute_pending_operation_in(ctx, uid, &taken.operation, None).await;
    let run = match &result {
        Ok(outcome) => OperationRun::Executed {
            operation: taken.operation.clone(),
            context: outcome
                .get("context")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| serde_json::to_string(&outcome_for_model(outcome)).unwrap_or_else(|_| "{}".to_string())),
        },
        Err(error) => OperationRun::Failed { operation: taken.operation.clone(), error: shown_error(&error.message) },
    };
    ctx.chat.operation_runs.record(uid, operation_id, run);
    let event = match &result {
        Ok(_) => TurnEvent::OperationDone { operation_id: operation_id.to_string(), status: OperationStatus::Executed, error: None },
        Err(error) => TurnEvent::OperationDone { operation_id: operation_id.to_string(), status: OperationStatus::Failed, error: Some(shown_error(&error.message)) },
    }
    .into_value();
    if result.is_err() {
        restore_pending_operation(ctx, taken, uid);
    }
    let _ = events.send(event).await;
}
