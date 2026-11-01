//! Which LLM serves this chat turn (llm-model-rows-2026-09-20.md).
//!
//! The endpoint table holds one row per (endpoint, model). The chat turn
//! names a row by `model_id`, or falls back to the `chat_default` row; the
//! row is called through `common::llm::LlmClient`, which alone knows its API
//! family (architecture-review-llm-client-2026-10-18.md), so the agent loop
//! never asks which.
//!
//! `model_id` may also name a bundle of rows the admin declared to be one
//! model (`common::llm_bundles`): the turn then runs on the member that is up
//! and has a slot free, and stays on it. The row that answered is recorded on
//! the message (ai-router-2026-11-01.md section 6).

use super::*;
use rag_core::config::{
    caption_models,
    LlmModel, DEFAULT_AI_ENDPOINT_GROUP,
};
use rag_core::arbiter::gpu::LeaseClass;
use rag_core::llm_bundles::{choose_member, chat_target, ChatTarget};
use rag_core::llm_slots::Patience;
use rag_core::row_choice::RowUse;
use rag_core::llm::{LlmClient, LlmHttp, ReplySink};
use rag_core::thinking::{ThinkingAsk, ThinkingLevel};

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

/// `row`, ready to call.
pub fn client_for(state: &ChatContext, row: &LlmModel) -> LlmClient {
    LlmClient::new(row, &LlmHttp::of(&state.clients))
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
    pub rows: Arc<Vec<LlmModel>>,
    pub client: LlmClient,
    /// The user's thinking switch for the turn; a task's child follows it.
    pub thinking: Option<bool>,
    /// The depth the user chose; a task's child follows it where its row
    /// offers it.
    pub thinking_level: Option<ThinkingLevel>,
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
        Ok((Self { client: client_for(state, &row), rows: Arc::new(rows), thinking: None, thinking_level: None }, used))
    }

    /// The turn as the user's thinking switch says (`ChatRequest::thinking`).
    pub fn with_thinking(mut self, thinking: Option<bool>) -> Self {
        self.client = self.client.with_thinking(ThinkingAsk::from_switch(thinking));
        self.thinking = thinking;
        self
    }

    /// The turn at the depth the user chose (`ChatRequest::thinking_level`);
    /// the row decides whether it is offered (`thinking::pick_level`).
    pub fn with_thinking_level(mut self, level: Option<ThinkingLevel>) -> Self {
        self.client = self.client.with_thinking_level(level);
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
        Self { rows: self.rows.clone(), client: client_for(state, row).with_thinking(self.client.thinking_ask()).with_thinking_level(self.thinking_level),
            thinking: self.thinking,
            thinking_level: self.thinking_level,
        }
    }

    /// The row the turn runs on.
    pub fn row(&self) -> &LlmModel {
        self.client.row()
    }

    pub fn client(&self) -> &LlmClient {
        &self.client
    }

    /// The table's LLM rows as the turn found them.
    pub fn rows(&self) -> &[LlmModel] {
        &self.rows
    }

    /// A turn on a stand-in row that nothing answers, for the tests of the
    /// tools.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(state: &ChatContext) -> Self {
        let rows = rag_core::config::llm_models(&rag_core::config::parse_ai_endpoints(
            &json!([{"service": "ollama", "url": "http://127.0.0.1:9", "group": "gpu1", "model": "m", "id": "test-row"}]).to_string(),
        ), &Default::default());
        Self { client: client_for(state, &rows[0]), rows: Arc::new(rows), thinking: None, thinking_level: None }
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
    pub drafts: rag_core::tool_draft::DraftThrottle,
}

impl ReplySink for StepEvents<'_> {
    /// What the step read, as the server said it before answering: the
    /// gauge moves now rather than when the answer is done.
    async fn prompt_read(&mut self, usage: ContextUsage) {
        if let Some(tx) = self.tx {
            let _ = tx.send(context_event(self.step, usage, false)).await;
        }
    }

    async fn content(&mut self, text: &str) {
        if let Some(tx) = self.tx {
            let _ = tx.send(step_chunk_event("draft_token", text, self.step)).await;
        }
    }

    async fn thinking(&mut self, text: &str) {
        if let Some(tx) = self.tx {
            let _ = tx.send(step_chunk_event("thinking", text, self.step)).await;
        }
    }

    /// A file being written: which file, how many lines so far, never the
    /// text. Its own event: `tool_progress` is a tool's progress line.
    async fn tool_draft(&mut self, draft: &rag_core::tool_draft::ToolDraft) {
        let Some(tx) = self.tx else { return };
        if !self.drafts.allows(draft, std::time::Instant::now()) {
            return;
        }
        let mut fields = vec![
            ("index", Value::from(draft.index)),
            ("tool", Value::String(draft.tool.clone())),
            ("lines", Value::from(draft.lines)),
            ("bytes", Value::from(draft.bytes)),
        ];
        if let Some(target) = &draft.target {
            fields.push(("target", Value::String(target.clone())));
        }
        if let Some(step) = self.step {
            fields.push(("step", Value::from(step)));
        }
        let _ = tx.send(json_event("tool_draft", fields)).await;
    }
}

/// One model step of the agent loop, for `uid`. While streaming, the pieces
/// go to `events` (`StepEvents`), and a stop of the turn ends the reply where
/// it is (PA-194).
pub async fn chat_once(
    state: &ChatContext,
    client: &LlmClient,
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
            client.row(),
            &user,
            Patience::up_to(slot_wait(state)),
            |ahead| {
                waited.store(true, std::sync::atomic::Ordering::Relaxed);
                if let Some(tx) = events {
                    let _ = tx.try_send(json!({"type": "status", "stage": "slot_wait", "ahead": ahead}));
                }
            },
        ) => slot.map_err(|timeout| timeout.to_string())?,
        _ = until_turn_stopped() => return Ok(AssistantReply::default()),
    };
    let _slot = slot;
    // The wait is over: the answer's status goes back to what it was before
    // the queue.
    if let (true, Some(tx)) = (waited.load(std::sync::atomic::Ordering::Relaxed), events) {
        let _ = tx.try_send(json!({"type": "status", "stage": "inference"}));
    }
    // The row's model, used for the call and only for it: another call of
    // the same model goes on beside it, a different one on the group waits,
    // and nobody unloads the model while it answers
    // (ai-router-2026-11-01.md section 3). A hosted API has none to keep.
    let _model = tokio::select! {
        held = rag_core::gpu_group::use_llm(client.row(), LeaseClass::Interactive, rag_core::gpu_group::CHAT_MODEL_WAIT) => held.map_err(|busy| busy.to_string())?,
        _ = until_turn_stopped() => return Ok(AssistantReply::default()),
    };
    client.chat(&state.llm_models, messages, tools, stream, &mut sink, until_turn_stopped()).await
}

/// The user the tests' calls are made for.
#[cfg(any(test, feature = "test-support"))]
pub const TEST_UID: u32 = 1000;

/// The user a call of `uid`'s is, for the order the row's slots are given in.
pub fn slot_user(uid: u32) -> String {
    rag_core::llm_slots::user_of_uid(uid)
}

/// How long a call waits for a slot of a row, as the settings say.
pub fn slot_wait(state: &ChatContext) -> Duration {
    Duration::from_secs(state.settings.current().ai_llm_slot_wait_seconds)
}

/// A model the index worker needs (`api::ai_chat::make_llm_ready`): its
/// server's facts, a missing Ollama model pulled in the chat's table, one
/// pull per model at a time.
pub async fn make_ready(state: &ChatContext, row: &LlmModel) -> Result<(), String> {
    client_for(state, row).facts(&state.llm_models).await.map(|_| ())
}

/// Whether `row`'s model takes images (`LlmClient::image_capability`: its
/// server, else the row).
pub async fn model_supports_images(state: &ChatContext, row: &LlmModel) -> bool {
    match client_for(state, row).image_capability(&state.llm_models).await {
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
    let _model = rag_core::gpu_group::use_llm(row, LeaseClass::Interactive, rag_core::gpu_group::CHAT_MODEL_WAIT)
        .await
        .map_err(|busy| busy.to_string())?;
    client_for(state, row)
        .describe_image(&state.llm_models, prompt, bytes, Some(mime), rag_core::http::INFERENCE_REQUEST_TIMEOUT)
        .await
}

