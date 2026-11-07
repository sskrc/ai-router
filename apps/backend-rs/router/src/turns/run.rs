//! Running a turn: what is checked and made before it starts (the token's
//! rights, the row, the files, the tools), and the task that runs the loop and
//! writes its events into the turn's log.

use super::live::LiveTurn;
use super::own::{NoStorage, RouterOwn, RouterPictures};
use super::ports::{RouterPending, RouterReach, RunSettings, TurnFiles};
use super::remote::RemoteHost;
use super::request::{Decision, TurnBody};
use super::settings::{turn_settings, TurnPolicy};
use super::transcript::settle_dangling;
use super::users::UserGuard;
use super::wire::{OperationStatus, TurnEvent, TurnStatus};
use crate::api::{ApiError, AppState};
use crate::completion::{load_tables, refused};
use ai_router_client::extensions::class_of;
use crate::limits::Permit;
use crate::models::{self, Target};
use crate::policy::ServiceKind;
use crate::tokens::TokenRecord;
use ai_harness::*;
use axum::body::Body;
use axum::http::{header, StatusCode};
use axum::response::Response;
use ai_router_core::arbiter::gpu::LeaseClass;
use rand::RngCore;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;

/// Who a turn runs for: the token, and the end user the caller named. A short
/// token's is its own (`TokenRecord::end_user_for`), the holder of its files
/// (`files::owner_of`).
pub fn turn_owner(token: &TokenRecord, end_user: Option<&str>) -> String {
    crate::files::holder_of(&token.id, token.end_user_for(end_user))
}

fn new_turn_id() -> String {
    let mut bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("turn_{}", hex::encode(bytes))
}

fn invalid(code: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, code)
}

/// The user's message as the model reads it: the files they gave, then their
/// words (the label tells the model where the user's own words begin, so a
/// file that says "User request:" is not taken for them).
pub fn user_message(text: &str, files: &[FileRow]) -> String {
    let mut parts = Vec::new();
    if !files.is_empty() {
        let listed: Vec<String> = files
            .iter()
            .enumerate()
            .map(|(at, row)| format!("{}. {} ({}, {} bytes) {}", at + 1, row.name.trim(), if row.mime.is_empty() { "unknown" } else { &row.mime }, row.size, reference(&row.id)))
            .collect();
        parts.push(format!(
            "添付ファイルがあります。ユーザーが「この画像」「このファイル」「これ」と言う場合は、次の添付ファイルを指します。ツールには、path の代わりに各行の chat:<id> を渡せます。\n{}",
            listed.join("\n")
        ));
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
    _permit: Permit,
    _user: UserGuard,
    _group: UserGuard,
    _row: ai_router_core::row_choice::RowUse,
}

/// The start of a turn, or of the turn that goes on after a card was answered
/// (`decision`; `of_turn` is the turn the card came from).
///
/// What can be refused is refused here, with the code of why, before any
/// stream is opened; what goes wrong after is in the stream.
pub async fn start(state: AppState, token: TokenRecord, body: TurnBody, decision: Option<Decision>, of_turn: Option<&str>) -> Result<Response, ApiError> {
    let turns = state.turns.clone();
    let serving = state.serving.clone();
    let policy = token.policy.clone();
    if !policy.allows_service(ServiceKind::Llm) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "service_not_allowed"));
    }
    // A caller may have the turn run what asks first without a click only if the
    // token says so: a request for it is refused, not run as if it were not made
    // (RS-2).
    let wants_full = body.approval_mode.as_deref().is_some_and(|mode| mode.trim().eq_ignore_ascii_case("full"));
    if !policy.skip_confirmation && (wants_full || !body.always_allow.is_empty()) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "approval_mode_not_allowed"));
    }
    let class = policy.class_for(body.priority.as_deref().and_then(class_of));
    // A turn is for a person who waits: the background class is the windows'.
    if class == LeaseClass::Batch {
        return Err(invalid("batch_not_supported"));
    }
    if turns.running() >= turns.config.max_running {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "busy").retry_after(5));
    }
    let permit = serving.limits.admit(&token.id, &policy, class).map_err(refused)?;

    let (rows, bundles) = load_tables(&state).await?;
    let target = models::resolve(&policy, &rows, &bundles, &body.model).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;

    let owner = turn_owner(&token, body.end_user.as_deref());
    let user = turns.users.enter(&owner);
    // The token as a holder of its own, for the cap on its runs of the model's code, whatever end users it names.
    let group = turns.users.enter(&format!("group:{}", token.id));
    let id = new_turn_id();

    let mut own = RouterOwn { tools: None, specs: super::media::specs(), rules: body.app_prompt.clone(), group: Some(group.uid()) };
    let cut = TurnPolicy { policy: &policy, builtin: body.builtin.as_deref(), servers: configured_servers(&turns), own: own.providers() };
    if !cut.unknown_entries().is_empty() {
        return Err(invalid("invalid_builtin"));
    }
    let tool_policy = cut.tool_policy();
    let settings = turn_settings(&turns.config, &policy, &rows, &bundles, tool_policy.clone());

    let files = Arc::new(TurnFiles::new(state.files.clone(), owner.clone(), policy.clone(), id.clone()));
    own.tools = Some(Arc::new(super::media::RouterMedia::new(state.clone(), token.clone(), files.clone(), tool_policy)));
    for file_id in &body.input.files {
        // The files this end user has, and, for a turn an app asks for one of its end users, what the app itself kept
        // (what it uploaded with its own token to hand to the turn).
        let record = match state.files.get(&files.holder, file_id).await {
            Some(record) => record,
            None => state.files.get(&crate::files::owner_of(&token), file_id).await.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "file_not_found"))?,
        };
        files.give(&record);
    }

    let pending = Arc::new(RouterPending { db: state.db.clone(), users: turns.users.clone(), ttl: turns.config.card_ttl() });
    if let Some(decision) = &decision {
        match pending.peek(&owner, &decision.operation_id) {
            Some(from) if of_turn.is_none_or(|turn| from.as_deref() == Some(turn)) => {}
            None if decision.outcome == "skipped" => {}
            _ => return Err(ApiError::new(StatusCode::NOT_FOUND, "operation_not_found")),
        }
    }

    let live = LiveTurn::new(id.clone(), crate::files::owner_of(&token));
    let (events, receiver) = mpsc::channel::<Value>(256);
    let remote = Arc::new(RemoteHost::new(body.tools.clone(), live.clone(), events.clone()));
    let callers = HostToolSet::new(vec![remote]).map_err(|error| invalid(error.code()))?;
    let mut hosts = own.build(&callers).map_err(|error| invalid(error.code()))?;
    hosts.timeout = turns.config.host_call();

    let ctx = ChatContext {
        chat: Arc::new(ChatState::with_mcp(turns.deployment.clone(), turns.chat.mcp.clone())),
        settings: Arc::new(RunSettings(Arc::new(settings))),
        clients: turns.clients.clone(),
        llm_models: turns.models.clone(),
        llm_slots: serving.slots.clone(),
        row_choice: serving.choice.clone(),
        liveness: Arc::new(RouterReach { liveness: state.liveness.clone(), deployment: turns.deployment.clone() }),
        pending,
        chat_files: files.clone(),
        own: Arc::new(own),
        code_files: Arc::new(NoStorage),
        images: Arc::new(RouterPictures { pictures: state.serving.upscale.pictures_offered().then(|| (state.serving.upscale.clone(), state.files.clone())) }),
    };
    // The end user the turn is for, as the compatible API keeps a bundle's row for it.
    let end_user = token.end_user_for(body.end_user.as_deref());
    let previous = match &target {
        Target::Bundle { bundle, .. } => serving.previous_row(&token.id, end_user, &bundle.id),
        Target::Row(_) => None,
    };
    let (models, row_use) = TurnModels::resolve_for_turn(&ctx, Some(target.name()), previous.as_deref()).map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "model_not_found"))?;
    let models = models.with_thinking(body.thinking).with_thinking_level(body.thinking_level);
    if state.liveness.reach_of(models.row().provider.as_str(), &models.row().url) == crate::liveness::Reach::Down {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "model_down").retry_after(5));
    }
    if let Target::Bundle { bundle, .. } = &target {
        serving.remember(&token.id, end_user, &bundle.id, &models.row().id);
    }

    turns.insert(live.clone());
    let stream = live.events(None);
    let run = Run { state: state.clone(), live: live.clone(), ctx, models, hosts, files, body, decision, uid: user.uid(), class, token_id: token.id.clone(), row_name: target.name().to_string() };
    tokio::spawn(async move {
        let held = Held { _permit: permit, _user: user, _group: group, _row: row_use };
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

/// The MCP servers of this machine, by the names its configuration gives them.
fn configured_servers(turns: &super::Turns) -> Vec<String> {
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
    row_name: String,
}

impl Run {
    async fn go(self, mut receiver: mpsc::Receiver<Value>, events: mpsc::Sender<Value>) {
        // The events go to the log in the order they were made, the loop's and
        // the router's together; the turn's end closes the log after them.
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
        let alive = {
            let (db, id) = (self.state.db.clone(), self.token_id.clone());
            Arc::new(move || db.with(|conn| Ok(conn.query_row("SELECT revoked_at IS NULL FROM tokens WHERE id = ?1", [&id], |row| row.get::<_, bool>(0)).unwrap_or(false))).unwrap_or(false)) as SessionAlive
        };
        run_turn_bound(control, Some(alive), self.run(&events)).await;
        let _ = events.send(json!({"type": "__end"})).await;
        let _ = writer.await;
    }

    async fn run(self, events: &mpsc::Sender<Value>) {
        let Run { live, ctx, models, hosts, files, body, decision, uid, class, row_name, .. } = self;
        let say = |event: Value| async { let _ = events.send(event).await; };
        say(TurnEvent::TurnStarted { turn_id: live.id.clone(), model: row_name.clone(), row: models.row().id.clone(), class }.into_value()).await;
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
        let given = files.list(uid, &live.id).unwrap_or_default();
        let given: Vec<FileRow> = given.into_iter().filter(|listed| listed.made_by == Maker::User).map(|listed| listed.row).collect();
        let text = match (&decision, followup.as_ref().and_then(|followup| followup.answer_note.as_deref())) {
            (_, Some(note)) => format!("{note}\n\n{}", user_message(&body.input.text, &given)),
            _ => user_message(&body.input.text, &given),
        };
        let earlier = body.earlier();
        let has_read = !given.is_empty() || earlier.iter().any(|message| message.get("role").and_then(Value::as_str) == Some("tool")) || followup.as_ref().is_some_and(|followup| followup.reads);
        let window = ctx.llm_models.window(models.client()).await;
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

        // What the tools made is kept for the token, under the names the model
        // read it by, and told.
        let (mut kept, lost) = files.settle().await;
        kept.extend(files.produced_records());
        if !kept.is_empty() || !lost.is_empty() {
            say(TurnEvent::Files { files: kept.iter().map(|record| record.object()).collect(), not_kept: lost }.into_value()).await;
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
            row: models.row().id.clone(),
        }
        .into_value())
        .await;
        live.abandon_calls();
    }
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
