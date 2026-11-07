//! Which LLM serves this chat turn (llm-model-rows-2026-09-20.md).
//!
//! The endpoint table holds one row per (endpoint, model). The chat turn
//! names a row by `model_id`, or falls back to the `chat_default` row; the
//! row is called through `llm_wire::llm::LlmClient`, which alone knows its API
//! family (architecture-review-llm-client-2026-10-18.md), so the agent loop
//! never asks which. The row's slots and its group's model are the queue's
//! (ai-router-core), which the wire does not know: a call takes both here.
//!
//! `model_id` may also name a bundle of rows the admin declared to be one
//! model (`common::llm_bundles`): the turn then runs on the member that is up
//! and has a slot free, and stays on it. The row that answered is recorded on
//! the message (ai-router-2026-11-01.md section 6).

use super::*;
use ai_router_core::config::{
    caption_models,
    LlmModel, DEFAULT_AI_ENDPOINT_GROUP,
};
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::llm_bundles::{choose_member, chat_target, ChatTarget};
use ai_router_core::llm_slots::Patience;
use ai_router_core::row_choice::RowUse;
use llm_wire::llm::{LlmClient, ReplySink};
use ai_router_core::thinking::{ThinkingAsk, ThinkingLevel};

/// The row a turn runs on, and the use of its group the turn holds while it
/// runs. `model_id` names a row, or a bundle (the member that takes the turn
/// is chosen here: `previous` is the row that answered the turn before); one
/// the table no longer has falls to the default (the assignments' bundle,
/// else the `chat_default` row, else the first row). `None` only when the
/// table has no LLM row with a model.
pub fn pick_turn_row(state: &ChatContext, model_id: Option<&str>, previous: Option<&str>) -> Option<(LlmModel, Vec<LlmModel>, RowUse)> {
    let app = state.settings.current();
    let rows = app.llm_models();
    let default_bundle = app.chat_default_bundle().map(|bundle| bundle.id.as_str());
    let (row, used) = match chat_target(&rows, &app.ai_model_bundles, default_bundle, model_id)? {
        ChatTarget::Row(row) => (row.clone(), state.row_choice.use_row(row)),
        ChatTarget::Bundle(bundle) => {
            let members = bundle.rows(&rows);
            let (row, used) = choose_member(&state.row_choice, &state.llm_slots, &state.liveness, &members, previous)?;
            (row.clone(), used)
        }
    };
    Some((row, rows, used))
}

/// `row`'s client: what of the row a call reads (`LlmModel::wire`). A step
/// goes through a [`RowClient`], which keeps the row with it; this is for the
/// calls here that take the row's queue themselves, or none.
fn client_for(state: &ChatContext, row: &LlmModel) -> LlmClient {
    LlmClient::new(&row.wire(), &state.clients.llm())
}

/// A row and its client, made together and only together. A step takes the
/// row's slot and the use of its group's model (the queue, ai-router-core's),
/// and then calls through the client (the wire, `llm-wire`, which knows no
/// queue): holding them as one, a step cannot take the slot of one row and
/// call another.
#[derive(Debug, Clone)]
pub struct RowClient {
    row: LlmModel,
    client: LlmClient,
}

impl RowClient {
    pub fn new(state: &ChatContext, row: &LlmModel) -> Self {
        Self { row: row.clone(), client: client_for(state, row) }
    }

    pub fn row(&self) -> &LlmModel {
        &self.row
    }

    pub fn client(&self) -> &LlmClient {
        &self.client
    }

    /// The same row, asking `ask` of the model's thinking.
    fn with_thinking(self, ask: ThinkingAsk) -> Self {
        Self { client: self.client.with_thinking(ask), ..self }
    }

    /// The same row, at the depth the user chose.
    fn with_thinking_level(self, level: Option<ThinkingLevel>) -> Self {
        Self { client: self.client.with_thinking_level(level), ..self }
    }
}

pub fn no_chat_model_error() -> String {
    "no chat model is configured: add an ollama or openai row with a model to the AI service endpoints"
        .to_string()
}

/// The rows a turn runs with, resolved once at its start
/// (architecture-review-turn-context-2026-10-18.md AR-65): the table's LLM
/// rows as they were then, the row the turn runs on, and its client. What in
/// the turn asks "which row" (the tools it offers, the row an image goes to,
/// a task's rows, `confirm_reads`, a read card, the title at the end) asks
/// this, so a settings change in the middle of a turn cannot send one step to
/// one row and check `confirm_reads` on another, and an id the table no
/// longer has falls back to the default row once, not at each place.
#[derive(Debug, Clone)]
pub struct TurnModels {
    rows: Arc<Vec<LlmModel>>,
    /// The row the turn runs on, with its client.
    call: RowClient,
    /// The user's thinking switch for the turn; a task's child follows it.
    thinking: Option<bool>,
    /// The depth the user chose; a task's child follows it where its row
    /// offers it.
    thinking_level: Option<ThinkingLevel>,
}

impl TurnModels {
    /// The row named by `model_id` when the table still has it (a bundle:
    /// the member that takes the turn), else the default (the assignments'
    /// bundle, else the `chat_default` row, else the first). `Err` when the
    /// table has no LLM row with a model. For what runs outside a turn's
    /// start (a card's follow-up, a task): no row answered before.
    pub fn resolve(state: &ChatContext, model_id: Option<&str>) -> Result<Self, String> {
        Self::resolve_for_turn(state, model_id, None).map(|(models, _)| models)
    }

    /// [`Self::resolve`], with the use of the row the turn holds while it
    /// runs: the other uses that pick among rows (the captions' and the
    /// subtitles') count it (`common::row_choice`). `previous` is the row
    /// that answered the turn before, which a bundle keeps the conversation
    /// on while it can.
    pub fn resolve_for_turn(state: &ChatContext, model_id: Option<&str>, previous: Option<&str>) -> Result<(Self, RowUse), String> {
        let (row, rows, used) = pick_turn_row(state, model_id, previous).ok_or_else(no_chat_model_error)?;
        Ok((Self { call: RowClient::new(state, &row), rows: Arc::new(rows), thinking: None, thinking_level: None }, used))
    }

    /// The turn as the user's thinking switch says (`ChatRequest::thinking`).
    pub fn with_thinking(mut self, thinking: Option<bool>) -> Self {
        self.call = self.call.with_thinking(ThinkingAsk::from_switch(thinking));
        self.thinking = thinking;
        self
    }

    /// The turn at the depth the user chose (`ChatRequest::thinking_level`);
    /// the row decides whether it is offered (`thinking::pick_level`).
    pub fn with_thinking_level(mut self, level: Option<ThinkingLevel>) -> Self {
        self.call = self.call.with_thinking_level(level);
        self.thinking_level = level;
        self
    }

    /// The depth the user chose, for a card that runs the turn's tasks.
    pub fn thinking_level_chosen(&self) -> Option<ThinkingLevel> {
        self.thinking_level
    }

    /// The user's thinking switch, for a card that runs the turn's tasks
    /// after the click.
    pub fn thinking_switch(&self) -> Option<bool> {
        self.thinking
    }

    /// Another row of the same table: a task's child, which thinks as the
    /// turn does, at its own row's depth.
    pub fn on(&self, state: &ChatContext, row: &LlmModel) -> Self {
        Self {
            rows: self.rows.clone(),
            call: RowClient::new(state, row).with_thinking(self.call.client.thinking_ask()).with_thinking_level(self.thinking_level),
            thinking: self.thinking,
            thinking_level: self.thinking_level,
        }
    }

    /// The row the turn runs on.
    pub fn row(&self) -> &LlmModel {
        self.call.row()
    }

    pub fn client(&self) -> &LlmClient {
        self.call.client()
    }

    /// The row the turn runs on with its client, as a step takes it
    /// ([`chat_once`]).
    pub fn call(&self) -> &RowClient {
        &self.call
    }

    /// The table's LLM rows as the turn found them.
    pub fn rows(&self) -> &[LlmModel] {
        &self.rows
    }

    /// A turn on a stand-in row that nothing answers, for the tests of the
    /// tools.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(state: &ChatContext) -> Self {
        let rows = ai_router_core::config::llm_models(&ai_router_core::config::parse_ai_endpoints(
            &json!([{"service": "ollama", "url": "http://127.0.0.1:9", "group": "gpu1", "model": "m", "id": "test-row"}]).to_string(),
        ), &Default::default());
        Self { call: RowClient::new(state, &rows[0]), rows: Arc::new(rows), thinking: None, thinking_level: None }
    }
}

/// GPU group of the selected chat row (the default group when there is no
/// row at all, which is also what the batch workers assume).
pub fn chat_group(state: &ChatContext, model_id: Option<&str>) -> String {
    pick_turn_row(state, model_id, None)
        .map(|(row, ..)| row.group)
        .unwrap_or_else(|| DEFAULT_AI_ENDPOINT_GROUP.to_string())
}

/// A step's pieces as the chat's events: answer text as `draft_token`,
/// reasoning as `thinking`, both tagged with `step`.
pub struct StepEvents<'a> {
    pub tx: Option<&'a mpsc::Sender<Value>>,
    pub step: Option<usize>,
    /// Which drafts of a file being written go out (`tool_draft`).
    pub drafts: llm_wire::tool_draft::DraftThrottle,
}

impl ReplySink for StepEvents<'_> {
    /// What the step read, as the server said it before answering: the
    /// gauge moves now rather than when the answer is done.
    async fn prompt_read(&mut self, usage: ContextUsage) {
        if let Some(tx) = self.tx {
            let _ = tx.send(LoopEvent::context(self.step, usage, false).into_value()).await;
        }
    }

    async fn content(&mut self, text: &str) {
        if let Some(tx) = self.tx {
            let _ = tx.send(LoopEvent::DraftToken { content: text.to_string(), step: self.step }.into_value()).await;
        }
    }

    async fn thinking(&mut self, text: &str) {
        if let Some(tx) = self.tx {
            let _ = tx.send(LoopEvent::Thinking { content: text.to_string(), step: self.step }.into_value()).await;
        }
    }

    /// A file being written: which file, how many lines so far, never the
    /// text. Its own event: `tool_progress` is a tool's progress line.
    async fn tool_draft(&mut self, draft: &llm_wire::tool_draft::ToolDraft) {
        let Some(tx) = self.tx else { return };
        if !self.drafts.allows(draft, std::time::Instant::now()) {
            return;
        }
        let event = LoopEvent::ToolDraft {
            index: draft.index,
            tool: draft.tool.clone(),
            lines: draft.lines,
            bytes: draft.bytes,
            target: draft.target.clone(),
            step: self.step,
        };
        let _ = tx.send(event.into_value()).await;
    }
}

/// One model step of the agent loop on `call`'s row, for `uid`. While
/// streaming, the pieces go to `events` (`StepEvents`), and a stop of the turn
/// ends the reply where it is (PA-194).
pub async fn chat_once(
    state: &ChatContext,
    call: &RowClient,
    uid: u32,
    messages: Vec<Value>,
    tools: Option<Vec<Value>>,
    stream: bool,
    events: Option<&mpsc::Sender<Value>>,
    step: Option<usize>,
) -> Result<AssistantReply, String> {
    let mut sink = StepEvents { tx: events, step, drafts: Default::default() };
    // One of the row's slots for the call, and only for it
    // (chat-features-2026-10-22.md L). The slots go to the users in turn, and
    // a call that waits says how many are ahead of it. A turn stopped while
    // waiting gets no reply.
    let waited = std::sync::atomic::AtomicBool::new(false);
    let user = slot_user(uid);
    let slot = tokio::select! {
        slot = state.llm_slots.acquire_noting(
            call.row(),
            &user,
            Patience::up_to(slot_wait(state)),
            |ahead| {
                waited.store(true, std::sync::atomic::Ordering::Relaxed);
                if let Some(tx) = events {
                    let _ = tx.try_send(LoopEvent::Status { stage: "slot_wait".to_string(), ahead: Some(ahead), completed: None, total: None, detail: None }.into_value());
                }
            },
        ) => slot.map_err(|timeout| timeout.to_string())?,
        _ = until_turn_stopped() => return Ok(AssistantReply::default()),
    };
    let _slot = slot;
    // The wait is over: the answer's status goes back to what it was before
    // the queue.
    if let (true, Some(tx)) = (waited.load(std::sync::atomic::Ordering::Relaxed), events) {
        let _ = tx.try_send(LoopEvent::stage("inference").into_value());
    }
    // The row's model, used for the call and only for it: another call of
    // the same model goes on beside it, a different one on the group waits,
    // and nobody unloads the model while it answers
    // (ai-router-2026-11-01.md section 3). A hosted API has none to keep.
    let _model = tokio::select! {
        held = ai_router_core::gpu_group::use_llm(call.row(), LeaseClass::Interactive, ai_router_core::gpu_group::CHAT_MODEL_WAIT) => held.map_err(|busy| busy.to_string())?,
        _ = until_turn_stopped() => return Ok(AssistantReply::default()),
    };
    state.llm_models.chat(call.client(), messages, tools, stream, &mut sink, until_turn_stopped()).await
}

/// The user the tests' calls are made for.
#[cfg(any(test, feature = "test-support"))]
pub const TEST_UID: u32 = 1000;

/// The user a call of `uid`'s is, for the order the row's slots are given in.
pub fn slot_user(uid: u32) -> String {
    ai_router_core::llm_slots::user_of_uid(uid)
}

/// How long a call waits for a slot of a row, as the settings say.
pub fn slot_wait(state: &ChatContext) -> Duration {
    Duration::from_secs(state.settings.current().ai_llm_slot_wait_seconds)
}

/// A model the index worker needs (`api::ai_chat::make_llm_ready`): its
/// server's facts, a missing Ollama model pulled in the chat's table, one
/// pull per model at a time.
pub async fn make_ready(state: &ChatContext, row: &LlmModel) -> Result<(), String> {
    state.llm_models.facts(&client_for(state, row)).await
}

/// Whether `row`'s model takes images (`LlmClient::image_capability`: its
/// server, else the row, else whether the captions are assigned to it,
/// `LlmModel::wire`).
pub async fn model_supports_images(state: &ChatContext, row: &LlmModel) -> bool {
    match state.llm_models.image_capability(&client_for(state, row)).await {
        Ok(images) => images,
        Err(error) => {
            tracing::warn!(model = row.model, %error, "the vision check failed");
            false
        }
    }
}

/// Whether the turn's own row takes images (so tool results can attach
/// them directly instead of captioning first).
pub async fn turn_takes_images(state: &ChatContext, models: &TurnModels) -> bool {
    model_supports_images(state, models.row()).await
}

/// The row to caption an image with: the selected chat row when it takes
/// images, else the first RAG-index (`caption`) row that does, else any row
/// that does. The caption rows come first because the admin already vetted
/// them as vision models.
///
/// A row other than the selected one only where a task could go
/// (`delegable_rows`): the last resort was every row, a hosted API the user
/// never chose included, and the picture and the words the model put in the
/// query went there with no click (security-review-2026-10-07.md SC-54).
///
/// And not a row that asks for each read to be confirmed
/// (`confirm_reads`), unless it is the selected row itself: another node's
/// row is one the user wants to say yes to first, a task to it is a card
/// (`delegation_card`), and a picture with the words the model wrote went to
/// it with no card at all (security-review-fixes-2026-10-10.md SD-68). When no such
/// row takes images, this fails, and the caller says the image cannot be
/// described.
pub async fn resolve_image_model(state: &ChatContext, models: &TurnModels) -> Result<LlmModel, String> {
    let selected = models.row();
    let mut candidates: Vec<LlmModel> = vec![selected.clone()];
    let captions = caption_models(models.rows()).into_iter().cloned().collect::<Vec<_>>();
    for row in delegable_rows(&captions, Some(selected), &state.liveness)
        .into_iter()
        .chain(delegable_rows(models.rows(), Some(selected), &state.liveness))
    {
        if !row.confirm_reads && !candidates.iter().any(|seen| seen.id == row.id) {
            candidates.push(row);
        }
    }
    for row in &candidates {
        if model_supports_images(state, row).await {
            return Ok(row.clone());
        }
    }
    Err(format!(
        "no configured model accepts image input (tried {})",
        candidates
            .iter()
            .map(|row| row.model.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// Describe an image with `row`'s vision model; `prompt` is
/// [`super::language::Language::image_description_prompt`].
pub async fn analyze_image(
    state: &ChatContext,
    row: &LlmModel,
    uid: u32,
    bytes: &[u8],
    mime: &str,
    prompt: &str,
) -> Result<String, String> {
    // One of the row's slots, as a step of the chat takes (the description
    // is a call of the same row; before, it took none and went past the
    // slots' limit and their order), and then the row's model, used for the
    // description (the caption's rows are the same as the chat's when the
    // model is shared: it is not loaded again).
    let _slot = state
        .llm_slots
        .acquire(row, &slot_user(uid), slot_wait(state))
        .await
        .map_err(|timeout| timeout.to_string())?;
    let _model = ai_router_core::gpu_group::use_llm(row, LeaseClass::Interactive, ai_router_core::gpu_group::CHAT_MODEL_WAIT)
        .await
        .map_err(|busy| busy.to_string())?;
    state
        .llm_models
        .describe_image(&client_for(state, row), prompt, bytes, Some(mime), llm_wire::http::INFERENCE_REQUEST_TIMEOUT)
        .await
}

#[cfg(test)]
pub mod test_server {
    use super::*;

    /// A chat completions endpoint that streams `t0` … `t49`, one every
    /// 100 ms.
    pub(crate) async fn slow_stream_server() -> String {
        use axum::routing::post;
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                let chunks = futures::stream::unfold(0usize, |n| async move {
                    if n > 50 {
                        return None;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    let line = if n == 50 {
                        "data: [DONE]\n\n".to_string()
                    } else {
                        format!("data: {}\n\n", json!({"choices": [{"delta": {"content": format!("t{n}")}}]}))
                    };
                    Some((Ok::<_, std::convert::Infallible>(bytes::Bytes::from(line)), n + 1))
                });
                axum::response::Response::builder()
                    .header("Content-Type", "text/event-stream")
                    .body(axum::body::Body::from_stream(chunks))
                    .unwrap()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}/v1")
    }

    /// A chat completions endpoint that answers `status` with a body that
    /// never ends: `piece` repeated for as long as the client reads.
    pub(crate) async fn endless_body_server(status: u16, content_type: &'static str, piece: &'static str) -> String {
        use axum::routing::post;
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            post(move || async move {
                let chunks = futures::stream::repeat_with(move || Ok::<_, std::convert::Infallible>(bytes::Bytes::from(piece.repeat(1024))));
                axum::response::Response::builder()
                    .status(status)
                    .header("Content-Type", content_type)
                    .body(axum::body::Body::from_stream(chunks))
                    .unwrap()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}/v1")
    }
}


#[cfg(test)]
mod chat_once_tests {
    use super::*;
    use crate::testing::test_chat;
    use ai_router_core::config::LlmModel;
    use ai_router_core::thinking::ThinkingLevel;

    fn openai_row(base_url: String) -> LlmModel {
        let rows = ai_router_core::config::parse_ai_endpoints(
            &json!([{"service": "openai", "url": base_url, "group": "cloud", "model": "m", "temperature": "", "context_length": 4096}]).to_string(),
        );
        ai_router_core::config::llm_models(&rows, &Default::default()).remove(0)
    }

    /// PA-194: a stop while the model streams ends the reply there, with
    /// what streamed so far (what the screen shows), instead of reading the
    /// rest of the answer.
    #[tokio::test]
    async fn a_stop_ends_the_reply_where_the_stream_is() {
        let state = test_chat().context;
        let call = RowClient::new(&state, &openai_row(test_server::slow_stream_server().await));
        let stop = tokio_util::sync::CancellationToken::new();
        let (tx, mut rx) = mpsc::channel::<Value>(128);
        let watcher = {
            let stop = stop.clone();
            tokio::spawn(async move {
                let mut seen = 0;
                while let Some(event) = rx.recv().await {
                    if event.get("type").and_then(Value::as_str) == Some("draft_token") {
                        seen += 1;
                        if seen == 3 {
                            stop.cancel();
                        }
                    }
                }
                seen
            })
        };
        let started = std::time::Instant::now();
        let reply = run_turn_stoppable(stop, async { chat_once(&state, &call, TEST_UID, vec![], None, true, Some(&tx), Some(1)).await })
            .await
            .expect("a stopped reply is still a reply");
        drop(tx);
        let streamed = watcher.await.unwrap();
        assert!(reply.content.starts_with("t0t1t2"), "{}", reply.content);
        assert!(streamed <= 4, "at most the chunk already in flight: {streamed}");
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    /// The row's model is in use at the arbiter for the length of the call
    /// and only for it.
    #[tokio::test]
    async fn a_call_uses_its_rows_model_until_it_ends() {
        let state = test_chat().context;
        let group = format!("use-test-{}", Uuid::new_v4().simple());
        let base_url = test_server::slow_stream_server().await;
        let rows = ai_router_core::config::parse_ai_endpoints(
            &json!([{"service": "openai", "url": base_url, "group": group, "model": "used-model", "temperature": "", "context_length": 4096}]).to_string(),
        );
        let row = ai_router_core::config::llm_models(&rows, &Default::default()).remove(0);
        let users = || {
            ai_router_core::arbiter::arbiter()
                .gpu
                .snapshot()
                .into_iter()
                .find(|snapshot| snapshot.group == group)
                .and_then(|snapshot| snapshot.models.into_iter().find(|model| model.model == "used-model").map(|model| model.users))
        };
        let row_call = RowClient::new(&state, &row);
        let call = tokio::spawn({
            let state = state.clone();
            async move { chat_once(&state, &row_call, TEST_UID, vec![], None, true, None, None).await }
        });
        let started = std::time::Instant::now();
        while users() != Some(1) {
            assert!(started.elapsed() < std::time::Duration::from_secs(5), "the call never held its model: {:?}", users());
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        call.abort();
        let _ = call.await;
        assert_eq!(users(), Some(0), "the use is given back when the call ends, aborted or not");
    }

    /// SD-23: a server that streams one line that never ends, or a body that
    /// never ends, is cut off with an error at the limit; before, both grew
    /// in the backend's memory until the 600-second timeout.
    #[tokio::test]
    async fn an_endless_reply_is_cut_off_with_an_error() {
        let state = test_chat().context;
        let chat = |base: String, stream: bool| {
            let call = RowClient::new(&state, &openai_row(base));
            let state = state.clone();
            async move { chat_once(&state, &call, TEST_UID, vec![], None, stream, None, None).await }
        };
        let started = std::time::Instant::now();
        // A streamed line with no newline.
        let error = chat(test_server::endless_body_server(200, "text/event-stream", "x").await, true).await.unwrap_err();
        assert!(error.contains("longer than"), "{error}");
        // A stream of events that never reaches [DONE].
        let events = "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n";
        let error = chat(test_server::endless_body_server(200, "text/event-stream", events).await, true).await.unwrap_err();
        assert!(error.contains("longer than"), "{error}");
        // A non-stream body.
        let error = chat(test_server::endless_body_server(200, "application/json", " ").await, false).await.unwrap_err();
        assert!(error.contains("larger than"), "{error}");
        // The body of a failed answer is read only for its message.
        let error = chat(test_server::endless_body_server(500, "text/plain", "e").await, true).await.unwrap_err();
        assert!(error.contains("HTTP 500"), "{error}");
        assert!(error.len() < 2_000, "{}", error.len());
        assert!(started.elapsed() < std::time::Duration::from_secs(60), "{:?}", started.elapsed());
    }

    /// A row of one slot takes its calls one at a time, three tasks'
    /// children included; a row of two takes two (chat-features-2026-10-22.md L).
    #[tokio::test]
    async fn a_row_takes_its_calls_up_to_its_limit() {
        use axum::routing::post;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (seen_now, seen_most) = (now.clone(), most.clone());
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            post(move || {
                let (now, most) = (seen_now.clone(), seen_most.clone());
                async move {
                    let running = now.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(running, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    now.fetch_sub(1, Ordering::SeqCst);
                    axum::Json(json!({"choices": [{"message": {"content": "ok"}}]}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = test_chat().context;
        let run = |limit: u32| {
            let state = state.clone();
            let url = url.clone();
            async move {
                let rows = ai_router_core::config::parse_ai_endpoints(
                    &json!([{"service": "openai", "url": url, "group": "gpu1", "model": format!("m{limit}"), "max_parallel": limit}]).to_string(),
                );
                let call = RowClient::new(&state, &ai_router_core::config::llm_models(&rows, &Default::default())[0]);
                let calls = (0..3).map(|_| chat_once(&state, &call, TEST_UID, vec![], None, false, None, None));
                futures::future::join_all(calls).await.into_iter().for_each(|reply| assert_eq!(reply.unwrap().content, "ok"));
            }
        };
        run(1).await;
        assert_eq!(most.swap(0, Ordering::SeqCst), 1);
        run(2).await;
        assert_eq!(most.load(Ordering::SeqCst), 2);
    }

    /// The user's switch reaches the turn's row and a task's child on
    /// another row, each at its own row's depth (chat-features-2026-10-22.md
    /// T, decisions 5 and 11).
    #[tokio::test]
    async fn the_switch_reaches_the_turn_and_its_children() {
        use axum::routing::post;
        let bodies = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let kept = bodies.clone();
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            post(move |axum::Json(body): axum::Json<Value>| {
                let kept = kept.clone();
                async move {
                    kept.lock().unwrap().push(body);
                    axum::Json(json!({"choices": [{"message": {"content": "ok"}}]}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let chat = test_chat();
        chat.settings.edit(|layer| {
            layer.ai_endpoints = Some(ai_router_core::config::parse_ai_endpoints(
                &json!([
                    {"service": "openai", "url": url, "group": "cloud", "model": "a", "id": "a", "thinking": "toggle", "thinking_level": "high", "thinking_levels": ["low", "high"]},
                    {"service": "openai", "url": url, "group": "cloud", "model": "b", "id": "b", "thinking": "toggle", "thinking_level": "low", "thinking_levels": ["medium", "high"]},
                ])
                .to_string(),
            ));
        });
        let state = chat.context.clone();
        let efforts = || bodies.lock().unwrap().drain(..).map(|body| body["reasoning_effort"].clone()).collect::<Vec<_>>();

        let on = TurnModels::resolve(&state, None).unwrap();
        chat_once(&state, on.call(), TEST_UID, vec![], None, false, None, None).await.unwrap();
        let child = on.on(&state, &on.rows()[1]);
        chat_once(&state, child.call(), TEST_UID, vec![], None, false, None, None).await.unwrap();
        assert_eq!(efforts(), [json!("high"), json!("low")]);

        let off = TurnModels::resolve(&state, None).unwrap().with_thinking(Some(false));
        assert_eq!(off.thinking_switch(), Some(false));
        chat_once(&state, off.call(), TEST_UID, vec![], None, false, None, None).await.unwrap();
        let child = off.on(&state, &off.rows()[1]);
        chat_once(&state, child.call(), TEST_UID, vec![], None, false, None, None).await.unwrap();
        assert_eq!(efforts(), [json!("none"), json!("none")]);

        // The depth the user chose: a row uses it where it offers it, and a
        // task's child follows it by the same rule.
        let medium = TurnModels::resolve(&state, None).unwrap().with_thinking_level(Some(ThinkingLevel::Medium));
        assert_eq!(medium.thinking_level_chosen(), Some(ThinkingLevel::Medium));
        chat_once(&state, medium.call(), TEST_UID, vec![], None, false, None, None).await.unwrap();
        let child = medium.on(&state, &medium.rows()[1]);
        chat_once(&state, child.call(), TEST_UID, vec![], None, false, None, None).await.unwrap();
        assert_eq!(efforts(), [json!("high"), json!("medium")], "the first row does not offer medium; the second does");
    }
}

#[cfg(test)]
mod image_row_tests {
    use super::*;
    use crate::testing::{test_chat, TestChat};

    fn chat_with_rows(rows: Value) -> TestChat {
        let chat = test_chat();
        chat.settings.edit(|layer| layer.ai_endpoints = Some(ai_router_core::config::parse_ai_endpoints(&rows.to_string())));
        chat
    }

    fn state_with_rows(rows: Value) -> ChatContext {
        chat_with_rows(rows).context
    }

    /// AR-65: a turn keeps the rows it started with. A row taken out of the
    /// table in the middle of the turn is still the one its steps, cards and
    /// pictures use; a turn that starts after it falls back to the default.
    #[test]
    fn a_turn_keeps_the_rows_it_started_with() {
        let local = json!({"service": "ollama", "url": "http://127.0.0.1:9", "group": "gpu1", "model": "llama3", "id": "local"});
        let other = json!({"service": "ollama", "url": "http://127.0.0.1:9", "group": "gpu2", "model": "qwen", "id": "other", "confirm_reads": true});
        let chat = chat_with_rows(json!([local.clone(), other]));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("other")).unwrap();
        chat.settings.edit(|layer| layer.ai_endpoints = Some(ai_router_core::config::parse_ai_endpoints(&json!([local]).to_string())));
        assert_eq!(models.row().id, "other");
        assert!(models.row().confirm_reads);
        assert_eq!(models.rows().len(), 2);
        assert_eq!(TurnModels::resolve(&state, Some("other")).unwrap().row().id, "local");
    }

    /// SC-54: when the chat's row takes no images, a picture is described
    /// only by a row a task could go to. A hosted API the user did not choose
    /// is not one; with nothing else, the description fails rather than
    /// going there. A hosted chat row's own API may describe it.
    #[tokio::test]
    async fn an_image_goes_only_where_a_task_could() {
        // The local row answers nothing (no images); the hosted one takes
        // images by its row and is never reached (.invalid).
        let local = json!({"service": "ollama", "url": "http://127.0.0.1:9", "group": "gpu1", "model": "llama3", "id": "local"});
        let hosted = json!({"service": "openai", "url": "https://api.example.invalid/v1", "group": "cloud", "model": "gpt-4o", "id": "hosted", "images": true});
        let hosted_text = json!({"service": "openai", "url": "https://api.example.invalid/v1", "group": "cloud", "model": "gpt-text", "id": "hosted-text"});
        let state = state_with_rows(json!([local, hosted, hosted_text]));
        let refused = resolve_image_model(&state, &TurnModels::resolve(&state, Some("local")).unwrap()).await.unwrap_err();
        assert!(refused.contains("no configured model accepts image input"), "{refused}");
        assert!(!refused.contains("gpt-4o"), "{refused}");
        let same_api = resolve_image_model(&state, &TurnModels::resolve(&state, Some("hosted-text")).unwrap()).await.unwrap();
        assert_eq!(same_api.id, "hosted");
    }

    /// SD-68: a row that asks for each read to be confirmed is not where a
    /// picture goes when the chat's row cannot take it. The same row without
    /// the setting is.
    #[tokio::test]
    async fn an_image_does_not_go_to_a_row_that_confirms_reads() {
        let local = json!({"service": "ollama", "url": "http://127.0.0.1:9", "group": "gpu1", "model": "llama3", "id": "local"});
        let vision = |confirm: bool| json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "group": "gpu2", "model": "gpt-4o", "id": "vision", "images": true, "confirm_reads": confirm});
        let state = state_with_rows(json!([local.clone(), vision(true)]));
        let refused = resolve_image_model(&state, &TurnModels::resolve(&state, Some("local")).unwrap()).await.unwrap_err();
        assert!(refused.contains("no configured model accepts image input"), "{refused}");
        assert!(!refused.contains("gpt-4o"), "{refused}");
        let state = state_with_rows(json!([local, vision(false)]));
        assert_eq!(resolve_image_model(&state, &TurnModels::resolve(&state, Some("local")).unwrap()).await.unwrap().id, "vision");
        // The selected row is the user's own pick, whatever it asks.
        let state = state_with_rows(json!([
            {"service": "openai", "url": "http://127.0.0.1:9/v1", "group": "gpu2", "model": "gpt-4o", "id": "vision", "images": true, "confirm_reads": true}
        ]));
        assert_eq!(resolve_image_model(&state, &TurnModels::resolve(&state, Some("vision")).unwrap()).await.unwrap().id, "vision");
    }

    /// chat-features-2026-10-22.md B: a file being written goes out as its own
    /// `tool_draft` event (not `tool_progress`, which is a tool's progress
    /// line), without the text, and not on every token.
    #[tokio::test]
    async fn a_draft_is_its_own_event_and_is_thinned_out() {
        use llm_wire::tool_draft::ToolDraft;
        let (tx, mut rx) = mpsc::channel(64);
        let mut sink = StepEvents { tx: Some(&tx), step: Some(2), drafts: Default::default() };
        let draft = |lines: usize| ToolDraft { index: 1, tool: "write_file".into(), target: Some("/a.md".into()), lines, bytes: lines * 9 };
        for lines in 0..10 {
            sink.tool_draft(&draft(lines)).await;
        }
        drop(sink);
        drop(tx);
        let mut events = Vec::new();
        while let Some(event) = rx.recv().await {
            events.push(event);
        }
        assert!(events.len() <= 4, "{} events", events.len());
        assert_eq!(events[0]["type"], "tool_draft");
        assert_eq!(events[0]["target"], "/a.md");
        assert_eq!((events[0]["step"].as_u64(), events[0]["index"].as_u64()), (Some(2), Some(1)));
        assert!(events.iter().all(|event| event.get("content").is_none() && event.get("message").is_none()));
    }
}


#[cfg(test)]
mod bundle_tests {
    use super::*;
    use crate::testing::{test_chat, TestChat};
    use ai_router_core::llm_bundles::ModelBundle;

    /// Three rows, `a`, `bb` and `ccc`, on groups of their own, and a bundle
    /// `trio` of them in that order; the settings' chat default is the
    /// bundle when `default_bundle`.
    fn state_with_bundle(urls: [&str; 3], default_bundle: bool) -> TestChat {
        let chat = test_chat();
        let rows: Vec<Value> = [("a", urls[0]), ("bb", urls[1]), ("ccc", urls[2])]
            .iter()
            .map(|(id, url)| json!({"service": "openai", "url": url, "group": format!("bundle-{id}"), "model": format!("m-{id}"), "id": id, "temperature": ""}))
            .collect();
        chat.settings.edit(|layer| {
            layer.ai_endpoints = Some(ai_router_core::config::parse_ai_endpoints(&Value::Array(rows).to_string()));
            layer.ai_model_bundles = Some(vec![ModelBundle { id: "trio".to_string(), label: Some("Trio".to_string()), members: vec!["a".into(), "bb".into(), "ccc".into()] }]);
            if default_bundle {
                layer.ai_assignments = Some(ai_router_core::ai_backends::AiAssignments { chat: Some("trio".to_string()), ..Default::default() });
            }
        });
        chat
    }

    const URLS: [&str; 3] = ["http://127.0.0.1:9001/v1", "http://127.0.0.1:9002/v1", "http://127.0.0.1:9003/v1"];

    fn row_of(chat: &TestChat, model_id: Option<&str>, previous: Option<&str>) -> String {
        TurnModels::resolve_for_turn(&chat.context, model_id, previous).unwrap().0.row().id.clone()
    }

    /// A model that names a bundle runs on one of its rows: the one that
    /// answered before while it can, else a row that is up with a slot free;
    /// a row named is that row; the assignments' bundle is the default.
    #[tokio::test]
    async fn a_turn_on_a_bundle_runs_on_the_member_that_can_take_it() {
        let state = state_with_bundle(URLS, false);
        let context = state.context.clone();
        assert_eq!(row_of(&state, Some("trio"), None), "a", "the first member");
        assert_eq!(row_of(&state, Some("trio"), Some("bb")), "bb", "the row that answered before");
        assert_eq!(row_of(&state, Some("bb"), Some("ccc")), "bb", "a row named is that row");
        assert_eq!(row_of(&state, None, None), "a", "without a bundle in the assignments, the default row");

        let row = |id: &str| context.settings.current().llm_models().into_iter().find(|row| row.id == id).unwrap();
        let held = context.llm_slots.acquire(&row("bb"), "u", Duration::from_secs(5)).await.unwrap();
        assert_eq!(row_of(&state, Some("trio"), Some("bb")), "a", "its slot is held");
        drop(held);

        state.liveness.down("openai", URLS[1]);
        assert_eq!(row_of(&state, Some("trio"), Some("bb")), "a", "its server is down");
        state.liveness.down("openai", URLS[0]);
        assert_eq!(row_of(&state, Some("trio"), None), "ccc");

        let default = state_with_bundle(URLS, true);
        assert_eq!(row_of(&default, None, Some("ccc")), "ccc", "the assignments' bundle is the default");
        assert_eq!(chat_group(&default.context, Some("trio")), "bundle-a");
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;
    use crate::testing::test_chat;
    use ai_router_core::config::LlmModel;

    /// A row of one slot, its server somewhere nothing listens: a call that
    /// gets the slot fails at the connection, one that does not fails at the
    /// wait.
    fn one_slot_row() -> LlmModel {
        let rows = ai_router_core::config::parse_ai_endpoints(
            &json!([{"service": "openai", "url": "http://127.0.0.1:9/v1", "group": "slot-tests", "model": "m", "id": "slot-row", "temperature": ""}]).to_string(),
        );
        ai_router_core::config::llm_models(&rows, &Default::default()).remove(0)
    }

    fn state_waiting(seconds: u64) -> ChatContext {
        let chat = test_chat();
        chat.settings.edit(|layer| layer.ai_llm_slot_wait_seconds = Some(seconds));
        chat.context
    }

    /// A step that waits for the row's slot says how many are ahead of it,
    /// and past the limit of the wait it fails with the reason, and the
    /// status goes back to what it was when the wait ends.
    #[tokio::test]
    async fn a_step_that_waits_for_its_rows_slot_says_so_and_gives_up() {
        let state = state_waiting(3);
        let row = one_slot_row();
        let held = state.llm_slots.acquire(&row, "uid:7", Duration::from_secs(5)).await.unwrap();
        let call = RowClient::new(&state, &row);
        let (tx, mut rx) = mpsc::channel::<Value>(16);
        let started = std::time::Instant::now();
        let error = chat_once(&state, &call, 8, vec![], None, true, Some(&tx), Some(1)).await.unwrap_err();
        assert!(error.contains("busy"), "{error}");
        assert!(started.elapsed() >= Duration::from_secs(3) && started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        drop(tx);
        let mut events = Vec::new();
        while let Some(event) = rx.recv().await {
            events.push(event);
        }
        assert_eq!(events.len(), 1, "said once: {events:?}");
        assert_eq!(events[0], json!({"type": "status", "stage": "slot_wait", "ahead": 0}));
        drop(held);
        assert_eq!(state.llm_slots.waiting(&row), 0, "the step that gave up is not left in the queue");
    }

    /// A step that waited and then got its slot puts the status back.
    #[tokio::test]
    async fn the_status_goes_back_when_the_wait_ends() {
        let state = state_waiting(30);
        let row = one_slot_row();
        let held = state.llm_slots.acquire(&row, "uid:7", Duration::from_secs(5)).await.unwrap();
        let row_call = RowClient::new(&state, &row);
        let (tx, mut rx) = mpsc::channel::<Value>(16);
        let call = tokio::spawn({
            let state = state.clone();
            async move { chat_once(&state, &row_call, 8, vec![], None, true, Some(&tx), Some(1)).await }
        });
        let first = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await.expect("the wait was said").unwrap();
        assert_eq!((first["stage"].as_str(), first["ahead"].as_u64()), (Some("slot_wait"), Some(0)));
        drop(held);
        let second = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await.expect("the end of the wait was said").unwrap();
        assert_eq!(second["stage"], "inference");
        // The call went on to the connection, and failed there.
        let error = call.await.unwrap().unwrap_err();
        assert!(!error.contains("busy"), "{error}");
    }

    /// A description of a picture takes a slot of its row, as a step does:
    /// held, it waits and fails at the limit of the wait; free, it goes on.
    #[tokio::test]
    async fn a_picture_description_takes_a_slot() {
        let state = state_waiting(1);
        let row = one_slot_row();
        let held = state.llm_slots.acquire(&row, "uid:7", Duration::from_secs(5)).await.unwrap();
        let error = analyze_image(&state, &row, 8, b"x", "image/png", "q").await.unwrap_err();
        assert!(error.contains("busy"), "while the slot is held: {error}");
        drop(held);
        let error = analyze_image(&state, &row, 8, b"x", "image/png", "q").await.unwrap_err();
        assert!(!error.contains("busy"), "with the slot free it reaches the server: {error}");
    }

    use ai_router_core::http::endless_server;
    use llm_wire::http::AI_RESPONSE_MAX_BYTES;

    /// SE-60: the reply to a vision request is read up to a limit, as the
    /// OpenAI-compatible side is; an Ollama that never ends the body does not
    /// fill the root backend's memory.
    #[tokio::test]
    async fn an_endless_ollama_vision_reply_is_cut_at_the_limit() {
        let state = test_chat().context;
        let server = endless_server::serve().await;
        let rows = ai_router_core::config::parse_ai_endpoints(
            &json!([{"service": "ollama", "url": server.url, "group": "gpu1", "model": "m"}]).to_string(),
        );
        let row = ai_router_core::config::llm_models(&rows, &Default::default()).remove(0);
        let result = endless_server::within(analyze_image(&state, &row, 1000, b"x", "image/png", "q")).await;
        assert!(result.unwrap_err().contains("larger than"));
        server.assert_read_at_most(AI_RESPONSE_MAX_BYTES);
    }
}
