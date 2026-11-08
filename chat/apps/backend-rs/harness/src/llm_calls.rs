//! Which model serves a turn's step, and the step itself
//! (chat-product-split-2026-11-07.md section 2, C2).
//!
//! A turn runs on a row of one connection (`rows`): a row or a bundle of
//! AI-Router's, called in Anthropic's form with the extension headers
//! (`router_call`), or a model of an external API, called through `llm-wire`'s
//! client. Which row of a bundle answers, the row's slots and its GPU are
//! AI-Router's: a step here holds nothing of them. The row that answered
//! (`X-AI-Row`) is kept for the turn: its next step asks AI-Router for it again,
//! a card names it, and the turn's events report it.

use super::*;
use ai_contract::thinking::{ThinkingAsk, ThinkingLevel, ThinkingMode};
use llm_wire::llm::{LlmClient, ReplySink};
use llm_wire::openai_compat as oai;

/// The clients an LLM row is called through (`llm_wire::llm::LlmHttp`): the AI
/// client for a server of the operator's network, the external one for a
/// provider's API.
pub fn llm_http(clients: &ai_chat_base::http::Clients) -> llm_wire::llm::LlmHttp {
    llm_wire::llm::LlmHttp { ai: clients.ai.clone(), external: clients.external.clone() }
}

/// `row`'s client: what of the row a call reads. A step goes through a
/// [`RowClient`], which keeps the row with it.
fn client_for(state: &ChatContext, row: &ModelRow) -> LlmClient {
    LlmClient::new(&row.wire, &llm_http(&state.clients))
}

/// Where a turn on AI-Router stands: the row that answered its last step, and
/// the row it is held to.
#[derive(Debug, Default)]
struct Route {
    /// The row that answered the last step (`X-AI-Row`), or the one a follow-up
    /// is to go to: asked for again (`X-AI-Prefer-Row`).
    answered: Option<String>,
    /// The row the steps name in place of the turn's bundle, so that AI-Router
    /// gives them no other: a bundle that may reach a hosted API, once a row the
    /// token may name has answered (SE-33).
    held: Option<String>,
}

/// A row and its client, made together, and where the turn stands on it.
#[derive(Debug, Clone)]
pub struct RowClient {
    row: ModelRow,
    client: LlmClient,
    route: Arc<parking_lot::Mutex<Route>>,
}

impl RowClient {
    pub fn new(state: &ChatContext, row: &ModelRow) -> Self {
        Self { row: row.clone(), client: client_for(state, row), route: Arc::default() }
    }

    pub fn row(&self) -> &ModelRow {
        &self.row
    }

    pub fn client(&self) -> &LlmClient {
        &self.client
    }

    /// The row that answered the last step, as AI-Router said (`X-AI-Row`).
    pub fn answered(&self) -> Option<String> {
        self.route.lock().answered.clone()
    }

    /// The same row, asking `ask` of the model's thinking.
    fn with_thinking(self, ask: ThinkingAsk) -> Self {
        Self { client: self.client.with_thinking(ask), ..self }
    }

    /// The same row, at the depth the user chose.
    fn with_thinking_level(self, level: Option<ThinkingLevel>) -> Self {
        Self { client: self.client.with_thinking_level(level), ..self }
    }

    /// What a step on AI-Router asks of the model's thinking: what the user asked,
    /// which AI-Router reads for the row that answers (`thinking` and
    /// `output_config.effort`), whatever the row's server says. A depth goes when
    /// the row or the bundle offers it.
    fn router_thinking(&self) -> ThinkingMode {
        let wire = &self.row.wire;
        let level = ai_contract::thinking::pick_level(self.client.thinking_level_chosen(), &wire.thinking_levels, wire.thinking_level);
        match self.client.thinking_ask() {
            ThinkingAsk::On => ThinkingMode::On(level),
            ThinkingAsk::Off | ThinkingAsk::Least => ThinkingMode::Off,
        }
    }
}

pub fn no_chat_model_error() -> String {
    "no chat model is configured: the turn's connection has no model".to_string()
}

/// The rows a turn runs with, resolved once at its start
/// (architecture-review-turn-context-2026-10-18.md AR-65): the rows of the
/// turn's connection as they were then, the row the turn runs on, and its
/// client. What in the turn asks "which row" (the tools it offers, the row an
/// image goes to, a task's rows, `confirm_reads`, a read card) asks this.
#[derive(Debug, Clone)]
pub struct TurnModels {
    rows: Arc<Vec<ModelRow>>,
    /// The row the turn runs on, with its client.
    call: RowClient,
    /// The user's thinking switch for the turn; a task's child follows it.
    thinking: Option<bool>,
    /// The depth the user chose; a task's child follows it where its row
    /// offers it.
    thinking_level: Option<ThinkingLevel>,
}

impl TurnModels {
    /// The row named by `model_id` when the settings have it, else the first.
    /// `Err` when the settings have no row.
    pub fn resolve(state: &ChatContext, model_id: Option<&str>) -> Result<Self, String> {
        let rows = state.settings.current().llm_rows.clone();
        let row = model_id.and_then(|id| find_named(&rows, id)).or_else(|| rows.first()).cloned().ok_or_else(no_chat_model_error)?;
        Ok(Self { call: RowClient::new(state, &row), rows: Arc::new(rows), thinking: None, thinking_level: None })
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

    /// Another row of the same connection: a task's child, which thinks as the
    /// turn does, at its own row's depth.
    pub fn on(&self, state: &ChatContext, row: &ModelRow) -> Self {
        Self {
            rows: self.rows.clone(),
            call: RowClient::new(state, row).with_thinking(self.call.client.thinking_ask()).with_thinking_level(self.thinking_level),
            thinking: self.thinking,
            thinking_level: self.thinking_level,
        }
    }

    /// The row (or the bundle) the turn names.
    pub fn row(&self) -> &ModelRow {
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

    /// The rows of the turn's connection as the turn found them.
    pub fn rows(&self) -> &[ModelRow] {
        &self.rows
    }

    /// The row that answered the turn's last step, as AI-Router said.
    pub fn answered(&self) -> Option<String> {
        self.call.answered()
    }

    /// The row whose the turn's steps are, as a card names it (SE-33): what is
    /// handed on after the click goes to it alone. Always its key
    /// (`<connection>/<name>`), so a row of another connection with the same name
    /// is another row. A row of AI-Router's or a model of an external API is
    /// itself. A bundle on the operator's network (`external` false) is one row:
    /// whichever of its rows answers, what it is given stays there. A bundle that
    /// may reach a hosted API is not: its row is the one that answered (the one
    /// the turn is held to, when the token may name it), and before any row has
    /// said so (no step yet, or an AI-Router that sends no `X-AI-Row`), there is
    /// no row a card may name (`unanswered`), and what a card holds goes nowhere.
    pub fn served(&self) -> String {
        let route = self.call.route.lock();
        let row = self.call.row();
        if let Some(held) = &route.held {
            return ModelRow::key(&row.connection, held);
        }
        if row.on_router() && row.bundle && row.external {
            return match &route.answered {
                Some(answered) => ModelRow::key(&row.connection, answered),
                None => unanswered(&row.connection),
            };
        }
        row.id.clone()
    }

    /// Whether the turn's next step may go to another row than the one a card of
    /// it names (SE-33): on a bundle of AI-Router's that may reach a hosted API,
    /// which the turn is not held to (the bound token may not name the row that
    /// answered), AI-Router chooses the row of every step, and `X-AI-Prefer-Row`
    /// only asks. "Always allow" names a row, so it lets no read through on such
    /// a turn (`AgentLoop::read_card`).
    pub fn may_move(&self) -> bool {
        let row = self.call.row();
        row.on_router() && row.bundle && row.external && self.call.route.lock().held.is_none()
    }

    /// The row the turn's steps go to, as a row of its connection: the one it is
    /// held to (a row of a bundle that may reach a hosted API, once the bound token
    /// may name the row that answered), else the one it names. What a task's child
    /// may be sent is decided by it (`delegable_rows`): a turn held to `cloud-a`
    /// sends to `cloud-a`, so its child may go to `cloud-a` and not to the whole
    /// bundle, whose other rows may be other hosted APIs.
    pub fn steps_row(&self) -> ModelRow {
        let row = self.call.row();
        let Some(held) = self.call.route.lock().held.clone() else { return row.clone() };
        let key = ModelRow::key(&row.connection, &held);
        // The token may name the row it is held to, so the connection's rows have
        // it; were they not to, the row stands alone, never as the bundle: it is
        // called by its own name.
        find_row(&self.rows, &key).cloned().unwrap_or_else(|| {
            let mut wire = row.wire.clone();
            wire.id = key.clone();
            wire.model = held.clone();
            ModelRow { id: key, name: held.clone(), label: held, wire, bundle: false, ..row.clone() }
        })
    }

    /// The row a turn's events report (`turn_started.row`, `turn_end.row`), by
    /// its connection's name of it: the one that answered, else the one the turn
    /// is to run on.
    pub fn shown_row(&self) -> String {
        self.answered().unwrap_or_else(|| self.row().name.clone())
    }

    /// The row a card of this turn names, as the card shows it.
    pub fn card_row(&self) -> CardRow {
        let id = self.served();
        let row = self.call.row();
        let label = if id == row.id {
            row.label.clone()
        } else if let Some(named) = find_row(&self.rows, &id) {
            named.label.clone()
        } else {
            match self.answered() {
                Some(answered) if is_key(&id) => format!("{} ({answered})", row.label),
                _ => format!("{} (答えた行が分からない)", row.label),
            }
        };
        CardRow { id, label, confirm_reads: row.confirm_reads, fixed: !self.may_move() }
    }

    /// The turn that tells the model of an answered card goes to the row the
    /// card named (`named`, a row's key; `None`: the first row): only that row is
    /// handed the result (SE-33). Already on it, or able to name it (a row of the
    /// connection, with the same connection and name), the turn runs on it, and
    /// asks AI-Router for that row (`X-AI-Prefer-Row`). A row it cannot name (a
    /// row of a bundle that may reach a hosted API, which the bound token may not
    /// name; a bundle that may reach one; a row of another connection; a card that
    /// names no row) it cannot be held to: false, and the result is withheld.
    pub fn follow_on(&mut self, state: &ChatContext, named: Option<&str>) -> bool {
        let named = match named.map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) => id.to_string(),
            None => match self.rows.first() {
                Some(row) => row.id.clone(),
                None => return false,
            },
        };
        if !is_key(&named) {
            return false;
        }
        if self.served() == named {
            return true;
        }
        // A bundle that may reach a hosted API is no row a card names.
        let Some(row) = find_row(&self.rows, &named).filter(|row| !(row.bundle && row.external)).cloned() else {
            return false;
        };
        self.call = RowClient::new(state, &row).with_thinking(self.call.client.thinking_ask()).with_thinking_level(self.thinking_level);
        if row.on_router() && !row.bundle {
            self.call.route.lock().answered = Some(row.name);
        }
        true
    }

    /// Whether the row's server says what a step read before it answers. A step
    /// on AI-Router does not: AI-Router says it at the reply's end
    /// (`message_delta`), and its `message_start` holds 0 for most rows.
    pub fn says_prompt_first(&self) -> bool {
        !self.row().on_router() && self.client().says_prompt_first()
    }

    /// The window the turn's row runs in: what AI-Router said of the row or the
    /// bundle, else what the model's server or the connection's file says.
    pub async fn window(&self, state: &ChatContext) -> Option<u64> {
        if self.row().on_router() {
            return self.row().wire.context_length;
        }
        state.llm_models.window(self.client()).await
    }

    /// A turn on a stand-in row that nothing answers, for the tests of the
    /// tools.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(state: &ChatContext) -> Self {
        let rows = crate::testing::rows_of(json!([{"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "m", "id": "test-row"}]));
        Self { call: RowClient::new(state, &rows[0]), rows: Arc::new(rows), thinking: None, thinking_level: None }
    }
}

/// What a card names when no row of a bundle that may reach a hosted API is
/// known to have answered: a value no row's key is (a key has a `/` after the
/// connection's name), so the card's result goes to no row.
fn unanswered(connection: &str) -> String {
    format!("{connection}:unanswered")
}

/// Whether `id` may be a row's key (`ModelRow::key`): a card from before the
/// keys, or one that names no row (`unanswered`), is not.
pub fn is_key(id: &str) -> bool {
    id.split_once('/').is_some_and(|(connection, name)| !connection.is_empty() && !name.is_empty())
}

/// A step's pieces as the chat's events: answer text as `draft_token`,
/// reasoning as `thinking`, both tagged with `step`; and the waits for a slot.
pub struct StepEvents<'a> {
    pub tx: Option<&'a mpsc::Sender<Value>>,
    pub step: Option<usize>,
    /// Which drafts of a file being written go out (`tool_draft`).
    pub drafts: llm_wire::tool_draft::DraftThrottle,
}

impl StepEvents<'_> {
    async fn send(&self, event: LoopEvent) {
        if let Some(tx) = self.tx {
            let _ = tx.send(event.into_value()).await;
        }
    }

    /// The step waits for a slot, with `ahead` calls before it when that is known.
    async fn slot_wait(&self, ahead: Option<usize>) {
        self.send(LoopEvent::Status { stage: "slot_wait".to_string(), ahead, completed: None, total: None, detail: None }).await;
    }
}

impl ReplySink for StepEvents<'_> {
    /// What the step read, as the server said it before answering: the
    /// gauge moves now rather than when the answer is done.
    async fn prompt_read(&mut self, usage: ContextUsage) {
        self.send(LoopEvent::context(self.step, usage, false)).await;
    }

    async fn content(&mut self, text: &str) {
        self.send(LoopEvent::DraftToken { content: text.to_string(), step: self.step }).await;
    }

    async fn thinking(&mut self, text: &str) {
        self.send(LoopEvent::Thinking { content: text.to_string(), step: self.step }).await;
    }

    /// A file being written: which file, how many lines so far, never the
    /// text. Its own event: `tool_progress` is a tool's progress line.
    async fn tool_draft(&mut self, draft: &llm_wire::tool_draft::ToolDraft) {
        if self.tx.is_none() || !self.drafts.allows(draft, std::time::Instant::now()) {
            return;
        }
        self.send(LoopEvent::ToolDraft { index: draft.index, tool: draft.tool.clone(), lines: draft.lines, bytes: draft.bytes, target: draft.target.clone(), step: self.step }).await;
    }
}

impl RouterSink for StepEvents<'_> {
    /// AI-Router's queue, as the screen showed the slots' own: how many are
    /// ahead, and when the slot is had, back to the answer's status.
    async fn waiting(&mut self, ahead: u64, done: bool) {
        if done {
            self.send(LoopEvent::stage("inference")).await;
        } else {
            self.slot_wait(Some(usize::try_from(ahead).unwrap_or(usize::MAX))).await;
        }
    }
}

/// One model step of the agent loop on `call`'s row. While streaming, the
/// pieces go to `events` (`StepEvents`), the calls of the tools `drafted`
/// names among them as they are written (the turn's apps say which:
/// `HostToolSet::drafted`; the wire drafts no tool of its own choosing), and a
/// stop of the turn ends the reply where it is (PA-194). A failure that names
/// an address (a reqwest error of an external API's call names the URL)
/// reaches the app without it: the loop shows every step's failure through
/// `shown_error`.
pub async fn chat_once(
    state: &ChatContext,
    call: &RowClient,
    messages: Vec<Value>,
    tools: Option<Vec<Value>>,
    drafted: &Drafted,
    stream: bool,
    events: Option<&mpsc::Sender<Value>>,
    step: Option<usize>,
) -> Result<AssistantReply, String> {
    let mut sink = StepEvents { tx: events, step, drafts: Default::default() };
    match call.row.router_link() {
        Some(link) => router_step(state, call, link, messages, tools, drafted, stream, &mut sink).await,
        None => {
            let client = call.client().clone().with_drafted(drafted.clone());
            state.llm_models.chat(&client, messages, tools, stream, &mut sink, until_turn_stopped()).await
        }
    }
}

/// A step on AI-Router (`router_call`): a place among the bound token's calls,
/// then the step, which asks for the row the turn is on and keeps the row that
/// answered.
async fn router_step(
    state: &ChatContext,
    call: &RowClient,
    link: &RouterLink,
    messages: Vec<Value>,
    tools: Option<Vec<Value>>,
    drafted: &Drafted,
    stream: bool,
    sink: &mut StepEvents<'_>,
) -> Result<AssistantReply, String> {
    // AI-Router counts the token's calls at once and refuses one past them: a
    // step waits for a place here instead (the token's `concurrency`).
    let _place = match link.calls.clone().try_acquire_owned() {
        Ok(place) => place,
        Err(_) => {
            sink.slot_wait(None).await;
            let place = tokio::select! {
                place = link.calls.clone().acquire_owned() => place.map_err(|_| "the calls to AI-Router were closed".to_string())?,
                _ = until_turn_stopped() => return Ok(AssistantReply::default()),
            };
            sink.send(LoopEvent::stage("inference")).await;
            place
        }
    };
    let (model, prefer) = {
        let route = call.route.lock();
        (route.held.clone().unwrap_or_else(|| call.row.wire.model.clone()), route.answered.clone())
    };
    let endpoint = oai::Endpoint { base_url: call.row.wire.url.clone(), api_key: call.row.wire.api_key.clone() };
    let ask = RouterAsk { model: &model, prefer: prefer.as_deref(), end_user: link.end_user.as_deref(), class: link.class, window: call.row.wire.context_length, idle: link.idle, drafted };
    let answer = router_call::call(&state.clients.ai, &endpoint, &ask, &messages, tools.as_deref(), call.router_thinking(), stream, sink, until_turn_stopped()).await?;
    if let Some(row) = &answer.row {
        let mut route = call.route.lock();
        route.answered = Some(row.clone());
        // A bundle that may reach a hosted API: the turn stays on the row that
        // answered when the token may name it, so what the step was given goes
        // to no other row of the bundle.
        if call.row.bundle && call.row.external && route.held.is_none() && link.named_rows.contains(row) {
            route.held = Some(row.clone());
        }
    }
    Ok(answer.reply)
}

/// The user the tests' calls are made for.
#[cfg(any(test, feature = "test-support"))]
pub const TEST_UID: u32 = 1000;

/// Whether `row`'s model takes images: what AI-Router said of the row (a bundle:
/// of all its rows), or for a model of an external API, its server, else the
/// connection's file (`LlmClient::image_capability`). Not known is no.
pub async fn model_supports_images(state: &ChatContext, row: &ModelRow) -> bool {
    if row.on_router() {
        return row.wire.images == Some(true);
    }
    match state.llm_models.image_capability(&client_for(state, row)).await {
        Ok(images) => images,
        Err(error) => {
            tracing::warn!(model = row.wire.model, %error, "the vision check failed");
            false
        }
    }
}

/// Whether the turn's own row takes images (so tool results can attach
/// them directly instead of captioning first).
pub async fn turn_takes_images(state: &ChatContext, models: &TurnModels) -> bool {
    model_supports_images(state, models.row()).await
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

    fn openai_row(base_url: String) -> ModelRow {
        crate::testing::rows_of(json!([{"service": "openai", "url": base_url, "model": "m", "id": "m", "context_length": 4096}])).remove(0)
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
        let reply = run_turn_stoppable(stop, async { chat_once(&state, &call, vec![], None, &Drafted::default(), true, Some(&tx), Some(1)).await })
            .await
            .expect("a stopped reply is still a reply");
        drop(tx);
        let streamed = watcher.await.unwrap();
        assert!(reply.content.starts_with("t0t1t2"), "{}", reply.content);
        assert!(streamed <= 4, "at most the chunk already in flight: {streamed}");
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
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
            async move { chat_once(&state, &call, vec![], None, &Drafted::default(), stream, None, None).await }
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
            layer.llm_rows = Some(crate::testing::rows_of(json!([
                {"service": "openai", "url": url, "model": "a", "id": "a", "thinking": "toggle", "thinking_level": "high", "thinking_levels": ["low", "high"]},
                {"service": "openai", "url": url, "model": "b", "id": "b", "thinking": "toggle", "thinking_level": "low", "thinking_levels": ["medium", "high"]},
            ])));
        });
        let state = chat.context.clone();
        let efforts = || bodies.lock().unwrap().drain(..).map(|body| body["reasoning_effort"].clone()).collect::<Vec<_>>();

        let on = TurnModels::resolve(&state, None).unwrap();
        chat_once(&state, on.call(), vec![], None, &Drafted::default(), false, None, None).await.unwrap();
        let child = on.on(&state, &on.rows()[1]);
        chat_once(&state, child.call(), vec![], None, &Drafted::default(), false, None, None).await.unwrap();
        assert_eq!(efforts(), [json!("high"), json!("low")]);

        let off = TurnModels::resolve(&state, None).unwrap().with_thinking(Some(false));
        assert_eq!(off.thinking_switch(), Some(false));
        chat_once(&state, off.call(), vec![], None, &Drafted::default(), false, None, None).await.unwrap();
        let child = off.on(&state, &off.rows()[1]);
        chat_once(&state, child.call(), vec![], None, &Drafted::default(), false, None, None).await.unwrap();
        assert_eq!(efforts(), [json!("none"), json!("none")]);

        // The depth the user chose: a row uses it where it offers it, and a
        // task's child follows it by the same rule.
        let medium = TurnModels::resolve(&state, None).unwrap().with_thinking_level(Some(ThinkingLevel::Medium));
        assert_eq!(medium.thinking_level_chosen(), Some(ThinkingLevel::Medium));
        chat_once(&state, medium.call(), vec![], None, &Drafted::default(), false, None, None).await.unwrap();
        let child = medium.on(&state, &medium.rows()[1]);
        chat_once(&state, child.call(), vec![], None, &Drafted::default(), false, None, None).await.unwrap();
        assert_eq!(efforts(), [json!("high"), json!("medium")], "the first row does not offer medium; the second does");
    }

    /// AR-65: a turn keeps the rows it started with. A row taken out of the
    /// settings in the middle of the turn is still the one its steps, cards and
    /// pictures use; a turn that starts after it falls back to the first.
    #[test]
    fn a_turn_keeps_the_rows_it_started_with() {
        let local = json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "llama3", "id": "local"});
        let other = json!({"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "qwen", "id": "other", "confirm_reads": true});
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(crate::testing::rows_of(json!([local.clone(), other]))));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("other")).unwrap();
        chat.settings.edit(|layer| layer.llm_rows = Some(crate::testing::rows_of(json!([local]))));
        assert_eq!((models.row().id.as_str(), models.row().name.as_str()), ("test/other", "other"));
        assert!(models.row().confirm_reads);
        assert_eq!(models.rows().len(), 2);
        assert_eq!(TurnModels::resolve(&state, Some("other")).unwrap().row().name, "local");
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

    /// A step that fails reaches the app without the address it was sent to:
    /// reqwest's error names the URL, and the turn's error is the app's
    /// (`shown_error`).
    #[tokio::test]
    async fn a_failure_reaches_the_app_without_the_address() {
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(crate::testing::rows_of(json!([{"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "m", "id": "row"}]))));
        let state = chat.context.clone();
        let direct = chat_once(&state, TurnModels::resolve(&state, Some("row")).unwrap().call(), vec![], None, &Drafted::default(), true, None, None).await.unwrap_err();
        assert!(direct.contains("127.0.0.1:9"), "the wire names it (what the log is told): {direct}");
        let (events, outcome) = crate::testing::drive(&state, TEST_UID, "row", crate::testing::Turn { text: "x".into(), ..Default::default() }).await;
        assert_eq!(outcome.end, TurnEnd::Failed);
        let told = serde_json::to_string(&events).unwrap() + &outcome.final_reply;
        assert!(!told.contains("127.0.0.1") && !told.contains("http://"), "{told}");
        assert!(outcome.final_reply.contains("<url>"), "{}", outcome.final_reply);
    }
}

#[cfg(test)]
mod router_tests {
    use super::*;
    use crate::testing::{test_chat, FakeRouter};
    use ai_contract::lease::LeaseClass;

    /// One step on `models`' row, its events.
    async fn step(state: &ChatContext, models: &TurnModels) -> (Result<AssistantReply, String>, Vec<Value>) {
        step_with(state, models, None, &Drafted::default()).await
    }

    /// One step on `models`' row offering `tools`, the calls of those `drafted`
    /// names drafted; its events.
    async fn step_with(state: &ChatContext, models: &TurnModels, tools: Option<Vec<Value>>, drafted: &Drafted) -> (Result<AssistantReply, String>, Vec<Value>) {
        let (tx, mut rx) = mpsc::channel(64);
        let reply = chat_once(state, models.call(), vec![json!({"role": "user", "content": "x"})], tools, drafted, true, Some(&tx), Some(1)).await;
        drop(tx);
        let mut events = Vec::new();
        while let Some(event) = rx.recv().await {
            events.push(event);
        }
        (reply, events)
    }

    /// A step on AI-Router is its compatible API in Anthropic's form: the bound
    /// token as the key, the row or bundle by its name, the user in
    /// `metadata.user_id` (any script: the header takes ASCII only), the class,
    /// the waits asked for, no limit of its own. The next step asks for the row
    /// that answered.
    #[tokio::test]
    async fn a_step_on_ai_router_carries_the_extensions() {
        let router = FakeRouter::start().await;
        router.answer_with_row("gemma-b");
        let chat = test_chat();
        let rows = router.rows(&[("gemma", true, false)], Some("さくら"), LeaseClass::UserJob, 4, &[]);
        chat.settings.edit(|layer| layer.llm_rows = Some(rows));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("gemma")).unwrap();
        let (reply, events) = step(&state, &models).await;
        let reply = reply.unwrap();
        assert_eq!(reply.content, "はい");
        assert_eq!(reply.usage.map(|usage| usage.prompt_tokens), Some(42), "what the step read is message_delta's");
        assert!(events.iter().all(|event| event["type"] != "context" || event["prompt_tokens"] != 0), "message_start's 0 is not a reading: {events:?}");
        assert_eq!(models.answered().as_deref(), Some("gemma-b"));
        assert_eq!(models.shown_row(), "gemma-b");
        let (second, _) = step(&state, &models).await;
        second.unwrap();
        let seen = router.seen();
        assert_eq!(seen.len(), 2);
        let (first, next) = (&seen[0], &seen[1]);
        assert_eq!(first.path, "/v1/messages");
        assert_eq!(first.header("x-api-key").as_deref(), Some(crate::testing::ROUTER_TOKEN));
        assert_eq!((first.header("x-ai-priority").as_deref(), first.header("x-ai-wait-events").as_deref()), (Some("user_job"), Some("1")));
        assert_eq!(first.header("x-ai-prefer-row"), None, "nothing answered yet");
        assert_eq!(first.header("x-ai-end-user"), None, "the name goes in the body, which takes any script");
        assert_eq!((first.body["model"].as_str(), first.body["metadata"]["user_id"].as_str()), (Some("gemma"), Some("さくら")));
        assert!(first.body.get("max_tokens").is_none(), "{}", first.body);
        assert_eq!(next.header("x-ai-prefer-row").as_deref(), Some("gemma-b"), "the row that answered is asked for again");
        assert_eq!(next.body["model"], "gemma", "a bundle on the operator's network is not held to a row");
    }

    /// AI-Router's waits are the turn's status, as the slots' own were: how many
    /// are ahead, then back to the answer when the slot is had.
    #[tokio::test]
    async fn the_waits_ai_router_tells_are_the_turns_status() {
        let router = FakeRouter::start().await;
        router.wait_first(&[2, 0]);
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("row", false, false)], None, LeaseClass::Interactive, 4, &["row"])));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("row")).unwrap();
        let (reply, events) = step(&state, &models).await;
        assert_eq!(reply.unwrap().content, "はい");
        let statuses: Vec<(String, Option<u64>)> = events.iter().filter(|event| event["type"] == "status").map(|event| (event["stage"].as_str().unwrap().to_string(), event["ahead"].as_u64())).collect();
        assert_eq!(statuses, [("slot_wait".to_string(), Some(2)), ("slot_wait".to_string(), Some(0)), ("inference".to_string(), None)]);
        let first_draft = events.iter().position(|event| event["type"] == "draft_token").unwrap();
        assert!(events.iter().rposition(|event| event["type"] == "status").unwrap() < first_draft, "the waits come before the answer");
    }

    /// SE-33 (C2b): "always allow" names the row a read's result goes to. On a
    /// bundle that may reach a hosted API that the turn is held to (the token may
    /// name the row that answered), the read runs; on one it cannot be held to,
    /// the next step may go to another row, "always allow" is not taken, and the
    /// card that would follow could hand the result to no row: the read is
    /// refused with what the operator can do. Full access stays the operator's
    /// and the app's word for every row.
    #[tokio::test]
    async fn always_allow_lets_a_read_through_only_to_a_row_that_stays() {
        let read = ToolCall { id: "c1".into(), name: "read_file".into(), arguments: json!({"target": "/a"}) };
        for (named, answered, carded) in [(&["cloud-a"][..], "cloud-a", false), (&[][..], "cloud-b", true)] {
            let router = FakeRouter::start().await;
            router.answer_with_row(answered);
            let chat = crate::testing::test_chat_with_files();
            chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("mixed", true, true), ("cloud-a", false, true)], None, LeaseClass::Interactive, 4, named)));
            let state = chat.context.clone();
            let models = TurnModels::resolve(&state, Some("mixed")).unwrap();
            step(&state, &models).await.0.unwrap();
            let always = ApprovalPolicy { full_access: false, auto_kinds: [format!("read_tool:router/{answered}:read_file")].into() };
            let full = ApprovalPolicy { full_access: true, auto_kinds: HashSet::new() };
            for (policy, card) in [(&always, carded), (&full, false)] {
                let tools = ToolSet::for_turn_with(&state, Some(&models), &crate::testing::files_hosts()).await;
                let (tx, _rx) = mpsc::channel(16);
                let ctx = ChatSessionState { confirm_reads: true, ..Default::default() };
                let agent = AgentLoop::new(&state, TEST_UID, &models, policy, None, "/", tools, &tx, AgentRole::Conversation, 0, Vec::new(), ctx).with_hosts(crate::testing::files_hosts());
                assert_eq!(agent.rows_may_move(), carded, "{answered}");
                let made = agent.read_card(&read, 1);
                assert_eq!(made.is_some(), card, "{answered}, full access {}", policy.full_access);
                if let Some(refused) = made {
                    assert!(refused.pending_operation.is_none() && refused.error.as_deref() == Some(UNHELD_READ), "no card that lets nothing through: {refused:?}");
                }
            }
        }
    }

    /// SE-33 (C2b): a turn on a bundle that may reach a hosted API, once held to
    /// the row that answered, sends its children no wider than that row: a task
    /// may go to it and to the rows on the operator's network, not to the bundle,
    /// whose next row may be another hosted API; and its cards say that the row
    /// stays. A turn the token cannot hold may move (its reads take no "always
    /// allow"), and its children may go to the bundle it is on.
    #[tokio::test]
    async fn a_turn_held_to_a_row_sends_its_children_no_wider_than_that_row() {
        let names = |rows: Vec<ModelRow>| rows.into_iter().map(|row| row.name).collect::<Vec<_>>();
        let router = FakeRouter::start().await;
        router.answer_with_row("cloud-a");
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("mixed", true, true), ("cloud-a", false, true), ("local", false, false)], None, LeaseClass::Interactive, 4, &["cloud-a", "local"])));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("mixed")).unwrap();
        assert!(models.may_move() && !models.card_row().fixed, "nothing has answered yet");
        assert_eq!(names(delegable_rows(models.rows(), Some(&models.steps_row()))), ["mixed", "local"], "not held yet: the bundle it is on");
        step(&state, &models).await.0.unwrap();
        assert!(!models.may_move() && models.card_row().fixed);
        assert_eq!(models.steps_row().id, "router/cloud-a");
        assert_eq!(names(delegable_rows(models.rows(), Some(&models.steps_row()))), ["cloud-a", "local"], "held: the row, not the bundle");
        let asked = pick_subagent_row(models.rows(), Some(&models.steps_row()), Some("mixed"), 0).unwrap_err();
        assert!(asked.contains("外部の API の行"), "{asked}");
        assert_eq!(pick_subagent_row(models.rows(), Some(&models.steps_row()), None, 0).unwrap().name, "local");

        // The token may not name the row that answers: not held, and the turn may move.
        let router = FakeRouter::start().await;
        router.answer_with_row("cloud-b");
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("mixed", true, true), ("local", false, false)], None, LeaseClass::Interactive, 4, &["local"])));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("mixed")).unwrap();
        step(&state, &models).await.0.unwrap();
        assert!(models.may_move() && !models.card_row().fixed);
        assert_eq!(models.steps_row().id, "router/mixed");
        let local = TurnModels::resolve(&state, Some("local")).unwrap();
        assert!(!local.may_move() && local.card_row().fixed, "a row is itself");

        // Held to a row the turn's rows do not hold: the row stands alone, called by its own name.
        let router = FakeRouter::start().await;
        router.answer_with_row("cloud-a");
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("mixed", true, true)], None, LeaseClass::Interactive, 4, &["cloud-a"])));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("mixed")).unwrap();
        step(&state, &models).await.0.unwrap();
        let alone = models.steps_row();
        assert_eq!((alone.id.as_str(), alone.name.as_str(), alone.wire.model.as_str(), alone.wire.id.as_str(), alone.bundle), ("router/cloud-a", "cloud-a", "cloud-a", "router/cloud-a", false));
        assert_eq!(names(delegable_rows(models.rows(), Some(&alone))), Vec::<String>::new(), "not the bundle");
    }

    /// SE-33 (C2b), a task's child: its read goes to the parent's row too, so
    /// "always allow" for the two rows lets nothing through while the parent's
    /// turn may move, though the child's own row (one on the operator's network
    /// that confirms reads) stays: the read is refused; once the parent is held,
    /// "always allow" lets it through.
    #[tokio::test]
    async fn a_childs_read_takes_no_always_allow_while_its_parent_may_move() {
        let read = ToolCall { id: "c1".into(), name: "read_file".into(), arguments: json!({"target": "/a"}) };
        for (named, answered, carded) in [(&[][..], "cloud-b", true), (&["cloud-a"][..], "cloud-a", false)] {
            let router = FakeRouter::start().await;
            router.answer_with_row(answered);
            let chat = crate::testing::test_chat_with_files();
            chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("mixed", true, true), ("cloud-a", false, true), ("local", false, false)], None, LeaseClass::Interactive, 4, named)));
            let state = chat.context.clone();
            let parent = TurnModels::resolve(&state, Some("mixed")).unwrap();
            step(&state, &parent).await.0.unwrap();
            let receiver = parent.card_row();
            let child = parent.on(&state, &find_named(parent.rows(), "local").unwrap().clone());
            assert!(!child.may_move() && child.row().confirm_reads);
            let key = row_approval_key(READ_TOOL_KIND, &[receiver.id.as_str(), child.served().as_str()], Some("read_file"));
            assert_eq!(key, format!("read_tool:router/{answered}+router/local:read_file"));
            let always = ApprovalPolicy { full_access: false, auto_kinds: [key].into() };
            let tools = ToolSet::for_turn_with(&state, None, &crate::testing::files_hosts()).await;
            let (tx, _rx) = mpsc::channel(16);
            let ctx = ChatSessionState { confirm_reads: true, ..Default::default() };
            let role = AgentRole::Task { agent_id: "a1", description: "調べる", receiver: &receiver };
            let agent = AgentLoop::new(&state, TEST_UID, &child, &always, None, "/", tools, &tx, role, 0, Vec::new(), ctx).with_hosts(crate::testing::files_hosts());
            assert_eq!(agent.rows_may_move(), carded);
            let made = agent.read_card(&read, 1);
            assert_eq!(made.is_some(), carded, "the parent answered on {answered}");
            assert!(made.is_none_or(|refused| refused.error.as_deref() == Some(UNHELD_READ)));
        }
    }

    /// SE-33: a bundle that may reach a hosted API is held to the row that
    /// answered when the token may name it, and a card names that row; when the
    /// token may not, the row is only asked for, and a card names it still.
    #[tokio::test]
    async fn a_bundle_that_reaches_out_is_held_to_the_row_that_answered() {
        let router = FakeRouter::start().await;
        router.answer_with_row("cloud-a");
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("mixed", true, true), ("cloud-a", false, true)], None, LeaseClass::Interactive, 4, &["cloud-a"])));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("mixed")).unwrap();
        assert_eq!(models.served(), "router:unanswered", "nothing answered yet: no row a card may name");
        assert!(!is_key(&models.served()));
        step(&state, &models).await.0.unwrap();
        assert_eq!((models.served(), models.card_row().id), ("router/cloud-a".to_string(), "router/cloud-a".to_string()));
        step(&state, &models).await.0.unwrap();
        let seen = router.seen();
        assert_eq!((seen[1].body["model"].as_str(), seen[1].header("x-ai-prefer-row").as_deref()), (Some("cloud-a"), Some("cloud-a")), "held to the row by its name");

        // The token may not name the bundle's rows: asked for, not held.
        let router = FakeRouter::start().await;
        router.answer_with_row("cloud-b");
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("mixed", true, true)], None, LeaseClass::Interactive, 4, &[])));
        let state = chat.context.clone();
        let mut models = TurnModels::resolve(&state, Some("mixed")).unwrap();
        step(&state, &models).await.0.unwrap();
        step(&state, &models).await.0.unwrap();
        let seen = router.seen();
        assert_eq!((seen[1].body["model"].as_str(), seen[1].header("x-ai-prefer-row").as_deref()), (Some("mixed"), Some("cloud-b")));
        assert_eq!(models.served(), "router/cloud-b", "a card names the row that answered");
        // A turn that tells the model of that card cannot be held to the row: the result is withheld.
        let mut follow = TurnModels::resolve(&state, Some("mixed")).unwrap();
        assert!(!follow.follow_on(&state, Some("router/cloud-b")));
        assert!(!models.follow_on(&state, Some("router/mixed")), "a bundle that reaches out is no row a card names");
    }

    /// SE-33: a bundle on the operator's network is one row for a card, a row is
    /// itself; a turn that tells the model of a card runs on the row it named,
    /// held to it and asking AI-Router for it, and not on a row it cannot name.
    #[tokio::test]
    async fn the_turn_after_a_card_runs_on_the_row_the_card_named() {
        let router = FakeRouter::start().await;
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("local", true, false), ("row-a", false, false), ("row-b", false, false)], None, LeaseClass::Interactive, 4, &["row-a", "row-b"])));
        let state = chat.context.clone();
        let mut bundle = TurnModels::resolve(&state, Some("local")).unwrap();
        router.answer_with_row("row-a");
        step(&state, &bundle).await.0.unwrap();
        assert_eq!(bundle.served(), "router/local", "whichever of its rows answered");
        assert!(bundle.follow_on(&state, Some("router/local")));
        assert_eq!(bundle.row().name, "local");

        let mut switched = TurnModels::resolve(&state, Some("row-b")).unwrap();
        assert!(switched.follow_on(&state, Some("router/row-a")), "the row the card named, which the token may name");
        assert_eq!((switched.row().name.as_str(), switched.served()), ("row-a", "router/row-a".to_string()));
        step(&state, &switched).await.0.unwrap();
        let seen = router.seen();
        let last = seen.last().unwrap();
        assert_eq!((last.body["model"].as_str(), last.header("x-ai-prefer-row").as_deref()), (Some("row-a"), Some("row-a")));
        assert!(!switched.follow_on(&state, Some("router/row-gone")), "a row the connection does not have");
        assert!(!switched.follow_on(&state, Some("row-a")), "a row named as before the keys");
        let mut default = TurnModels::resolve(&state, Some("row-b")).unwrap();
        assert!(default.follow_on(&state, None) && default.served() == "router/local", "a card that named none was made on the first row");
    }

    /// The thoughts go back to the row that made them: bound to the row AI-Router
    /// said answered, sent while the step asks for it, and left out of a step made
    /// under another name.
    #[tokio::test]
    async fn thoughts_go_back_to_the_row_that_made_them() {
        let router = FakeRouter::start().await;
        router.answer_with_row("claude-a");
        router.think("考え中", "sig-1");
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("claude", true, true), ("claude-a", false, true)], None, LeaseClass::Interactive, 4, &["claude-a"])));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("claude")).unwrap();
        let reply = chat_once(&state, models.call(), vec![json!({"role": "user", "content": "x"})], None, &Drafted::default(), true, None, Some(1)).await.unwrap();
        assert_eq!(reply.thinking, "考え中");
        let assistant = assistant_message_from_reply(&reply);
        let again = vec![json!({"role": "user", "content": "x"}), assistant.clone(), json!({"role": "user", "content": "y"})];
        chat_once(&state, models.call(), again.clone(), None, &Drafted::default(), true, None, Some(2)).await.unwrap();
        let sent = router.seen().last().unwrap().body.clone();
        assert!(sent["messages"].to_string().contains("sig-1"), "the signed thought goes back to its row: {sent}");

        // Another turn on the bundle, with no row asked for: the thought was not made under that name.
        let fresh = TurnModels::resolve(&state, Some("claude")).unwrap();
        chat_once(&state, fresh.call(), again, None, &Drafted::default(), true, None, Some(1)).await.unwrap();
        let sent = router.seen().last().unwrap().body.clone();
        assert!(!sent["messages"].to_string().contains("sig-1"), "{sent}");
    }

    /// The user's switch and depth reach AI-Router as Anthropic's fields, which
    /// AI-Router reads for the row that answers.
    #[tokio::test]
    async fn the_thinking_switch_reaches_ai_router() {
        let router = FakeRouter::start().await;
        let chat = test_chat();
        let mut rows = router.rows(&[("row", false, false)], None, LeaseClass::Interactive, 4, &["row"]);
        rows[0].wire.thinking_levels = vec![ThinkingLevel::Low, ThinkingLevel::High];
        chat.settings.edit(|layer| layer.llm_rows = Some(rows));
        let state = chat.context.clone();
        let on = TurnModels::resolve(&state, Some("row")).unwrap().with_thinking_level(Some(ThinkingLevel::High));
        step(&state, &on).await.0.unwrap();
        let off = TurnModels::resolve(&state, Some("row")).unwrap().with_thinking(Some(false));
        step(&state, &off).await.0.unwrap();
        let seen = router.seen();
        assert_eq!((seen[0].body["thinking"]["type"].as_str(), seen[0].body["output_config"]["effort"].as_str()), (Some("adaptive"), Some("high")));
        assert_eq!(seen[1].body["thinking"]["type"], "disabled");
    }

    /// A step waits for a place among the bound token's calls (AI-Router's
    /// `concurrency`), saying so, rather than being refused by AI-Router; one
    /// stopped while it waits asks nothing.
    #[tokio::test]
    async fn a_step_waits_for_a_place_among_the_tokens_calls() {
        let router = FakeRouter::start().await;
        let chat = test_chat();
        let rows = router.rows(&[("row", false, false)], None, LeaseClass::Interactive, 1, &["row"]);
        let calls = rows[0].router_link().unwrap().calls.clone();
        chat.settings.edit(|layer| layer.llm_rows = Some(rows));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("row")).unwrap();
        let held = calls.clone().try_acquire_owned().unwrap();
        let (tx, mut rx) = mpsc::channel(16);
        let running = tokio::spawn({
            let (state, models) = (state.clone(), models.clone());
            async move { chat_once(&state, models.call(), vec![], None, &Drafted::default(), true, Some(&tx), Some(1)).await }
        });
        let first = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap();
        assert_eq!((first["stage"].as_str(), first.get("ahead")), (Some("slot_wait"), None));
        assert!(router.seen().is_empty(), "AI-Router is not asked while the token has no place");
        drop(held);
        assert_eq!(running.await.unwrap().unwrap().content, "はい");
        assert_eq!(router.seen().len(), 1);
    }

    /// What AI-Router refuses, and an AI-Router that does not answer, fail the
    /// step with the code and without AI-Router's address.
    #[tokio::test]
    async fn a_refusal_says_the_code_and_not_the_address() {
        let router = FakeRouter::start().await;
        router.refuse(429, "too_many_running");
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("row", false, false)], None, LeaseClass::Interactive, 4, &["row"])));
        let state = chat.context.clone();
        let error = step(&state, &TurnModels::resolve(&state, Some("row")).unwrap()).await.0.unwrap_err();
        assert!(error.contains("429") && error.contains("too_many_running"), "{error}");
        assert!(!error.contains(&router.url) && !error.contains("127.0.0.1"), "{error}");

        let away = FakeRouter::away();
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(away.rows(&[("row", false, false)], None, LeaseClass::Interactive, 4, &["row"])));
        let state = chat.context.clone();
        let error = step(&state, &TurnModels::resolve(&state, Some("row")).unwrap()).await.0.unwrap_err();
        assert_eq!(error, "AI-Router could not be reached");
    }

    /// SE-33: a card names its row with its connection. A card made on
    /// AI-Router's `gemma` does not go to a model of an external API that is also
    /// called `gemma`: the turn after it cannot be put on that row, and the result
    /// is withheld.
    #[tokio::test]
    async fn a_card_does_not_go_to_a_row_of_another_connection_with_the_same_name() {
        let router = FakeRouter::start().await;
        let chat = test_chat();
        let mut rows = router.rows(&[("gemma", false, false)], None, LeaseClass::Interactive, 4, &["gemma"]);
        chat.settings.edit(|layer| layer.llm_rows = Some(rows.clone()));
        let state = chat.context.clone();
        let made = TurnModels::resolve(&state, Some("gemma")).unwrap();
        let mut card = json!({"kind": ai_host_contract::contract::HOST_TOOL_KIND, "operation_id": "op", "arguments": {"reads": true}});
        stamp_card_row(&mut card, &made.served());
        assert_eq!(card[CARD_ROW_FIELD], "router/gemma");

        rows = crate::testing::rows_of(json!([
            {"service": "openai", "url": "https://api.example.com/v1", "model": "gpt-x", "id": "gpt", "connection": "cloud"},
            {"service": "openai", "url": "https://api.example.com/v1", "model": "gemma-x", "id": "gemma", "connection": "cloud"},
        ]));
        chat.settings.edit(|layer| layer.llm_rows = Some(rows));
        let mut follow = TurnModels::resolve(&state, Some("gpt")).unwrap();
        assert!(!follow.follow_on(&state, followup_row(&card).unwrap().as_deref()), "cloud/gemma is not router/gemma");
        assert!(!runs_on_named_row(&card, &follow));
        let mut on_gemma = TurnModels::resolve(&state, Some("gemma")).unwrap();
        assert!(!on_gemma.follow_on(&state, Some("router/gemma")) && !runs_on_named_row(&card, &on_gemma), "not even when the turn names it");
    }

    /// SE-33: on a bundle that may reach a hosted API, no row a card may name is
    /// known until AI-Router says which answered: an AI-Router that sends no
    /// `X-AI-Row` leaves a card that goes nowhere; and a card of a bundle that has
    /// come to reach a hosted API since is withheld.
    #[tokio::test]
    async fn a_bundle_that_reaches_out_with_no_row_said_hands_on_nothing() {
        let router = FakeRouter::start().await;
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows(&[("mixed", true, true)], None, LeaseClass::Interactive, 4, &[])));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("mixed")).unwrap();
        step(&state, &models).await.0.unwrap();
        assert_eq!(models.answered(), None, "no X-AI-Row");
        let mut card = json!({"kind": ai_host_contract::contract::HOST_TOOL_KIND, "operation_id": "op", "arguments": {"reads": true}});
        stamp_card_row(&mut card, &models.served());
        assert!(models.card_row().label.contains("答えた行が分からない"), "{:?}", models.card_row());
        let mut follow = TurnModels::resolve(&state, Some("mixed")).unwrap();
        assert!(!follow.follow_on(&state, followup_row(&card).unwrap().as_deref()));
        assert!(!runs_on_named_row(&card, &follow), "the same unknown is no row");

        // Made on the bundle while it stayed on the operator's network, clicked once it reaches out.
        let mut local = json!({"kind": ai_host_contract::contract::HOST_TOOL_KIND, "operation_id": "op2", "arguments": {"reads": true}});
        stamp_card_row(&mut local, "router/mixed");
        let mut follow = TurnModels::resolve(&state, Some("mixed")).unwrap();
        assert!(!follow.follow_on(&state, Some("router/mixed")) && !runs_on_named_row(&local, &follow));
    }

    /// A step on AI-Router is not cut while AI-Router tells of its waits, however
    /// long they last in all; one that hears nothing for the time is given up.
    #[tokio::test]
    async fn a_step_waits_while_ai_router_says_something_and_not_longer() {
        let router = FakeRouter::start().await;
        router.wait_first(&[3, 2, 1]);
        router.wait_every(Duration::from_millis(250));
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(router.rows_waiting(&[("row", false, false)], None, LeaseClass::Interactive, 4, &["row"], Duration::from_millis(600))));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("row")).unwrap();
        let started = std::time::Instant::now();
        assert_eq!(step(&state, &models).await.0.unwrap().content, "はい", "four waits of 250 ms, a second in all, past the 600 ms");
        assert!(started.elapsed() >= Duration::from_millis(900), "{:?}", started.elapsed());

        let quiet = FakeRouter::start().await;
        quiet.silent_for(Duration::from_secs(5));
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(quiet.rows_waiting(&[("row", false, false)], None, LeaseClass::Interactive, 4, &["row"], Duration::from_millis(400))));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("row")).unwrap();
        let started = std::time::Instant::now();
        let error = step(&state, &models).await.0.unwrap_err();
        assert!(error.contains("said nothing"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    }

    /// The place among the token's calls goes back when a step ends, fails or is
    /// stopped; a step stopped while it waits for one asks AI-Router nothing.
    #[tokio::test]
    async fn the_place_of_a_call_goes_back_however_the_step_ends() {
        let router = FakeRouter::start().await;
        let chat = test_chat();
        let rows = router.rows(&[("row", false, false)], None, LeaseClass::Interactive, 1, &["row"]);
        let calls = rows[0].router_link().unwrap().calls.clone();
        chat.settings.edit(|layer| layer.llm_rows = Some(rows));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("row")).unwrap();
        step(&state, &models).await.0.unwrap();
        assert_eq!(calls.available_permits(), 1, "after an answer");
        router.fail_with("rows_busy");
        let error = step(&state, &models).await.0.unwrap_err();
        assert_eq!(error, "AI-Router failed the step: rows_busy", "the code, not the message");
        assert_eq!(calls.available_permits(), 1, "after a failure");

        // Stopped while it waits for the place: nothing is asked, and the place it never had stays the holder's.
        let held = calls.clone().try_acquire_owned().unwrap();
        let asked = router.seen().len();
        let stop = tokio_util::sync::CancellationToken::new();
        let waiting = tokio::spawn({
            let (state, models, stop) = (state.clone(), models.clone(), stop.clone());
            async move { run_turn_stoppable(stop, async move { chat_once(&state, models.call(), vec![], None, &Drafted::default(), true, None, Some(1)).await }).await }
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        stop.cancel();
        let reply = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("the stop ends the wait").unwrap().unwrap();
        assert!(reply.content.is_empty());
        assert_eq!(router.seen().len(), asked, "AI-Router was not asked");
        drop(held);
        assert_eq!(calls.available_permits(), 1);

        // Stopped while AI-Router says nothing: the place goes back.
        router.silent_for(Duration::from_secs(30));
        let stop = tokio_util::sync::CancellationToken::new();
        let running = tokio::spawn({
            let (state, models, stop) = (state.clone(), models.clone(), stop.clone());
            async move { run_turn_stoppable(stop, async move { chat_once(&state, models.call(), vec![], None, &Drafted::default(), true, None, Some(1)).await }).await }
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(calls.available_permits(), 0, "held while the step runs");
        stop.cancel();
        tokio::time::timeout(Duration::from_secs(5), running).await.expect("the stop ends the step").unwrap().unwrap();
        assert_eq!(calls.available_permits(), 1, "after a stop");
    }

    /// A step on AI-Router is guessed before it runs (AI-Router says what it read
    /// at the end), and what it read is `message_delta`'s, on the gauge and in the
    /// reply.
    #[tokio::test]
    async fn what_a_step_on_ai_router_read_is_said_at_its_end() {
        let router = FakeRouter::start().await;
        router.read(1234);
        let chat = test_chat();
        let mut rows = router.rows(&[("gemma", false, false)], None, LeaseClass::Interactive, 4, &["gemma"]);
        rows[0].wire.context_length = Some(8192);
        chat.settings.edit(|layer| layer.llm_rows = Some(rows));
        let state = chat.context.clone();
        let models = TurnModels::resolve(&state, Some("gemma")).unwrap();
        assert!(!models.says_prompt_first(), "AI-Router says it at the end");
        let (reply, _) = step(&state, &models).await;
        let usage = reply.unwrap().usage.expect("the step's usage");
        assert_eq!((usage.prompt_tokens, usage.completion_tokens, usage.context_length), (1234, 2, Some(8192)));
    }
    /// An Anthropic stream at `/v1/messages`, the one a test set (`said`), its
    /// answer said to be the row `row`'s; nothing else is answered. The bodies
    /// it was sent are kept (`sent`).
    async fn one_stream(said: Arc<parking_lot::Mutex<String>>, sent: Arc<parking_lot::Mutex<Vec<Value>>>, row: &'static str) -> String {
        use axum::routing::post;
        let app = axum::Router::new().route(
            "/v1/messages",
            post(move |axum::Json(body): axum::Json<Value>| {
                sent.lock().push(body);
                let said = said.lock().clone();
                async move { axum::response::Response::builder().header("content-type", "text/event-stream").header("x-ai-row", row).body(axum::body::Body::from(said)).unwrap() }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    /// An Anthropic stream that thinks, writes, and calls a tool; what it read is
    /// in `message_start` (`start`) and in `message_delta` (`delta`).
    fn thinking_stream(start: u64, delta: Option<u64>) -> String {
        let event = |data: Value| format!("event: {}\ndata: {data}\n\n", data["type"].as_str().unwrap());
        let mut usage = json!({"output_tokens": 5});
        if let Some(read) = delta {
            usage["input_tokens"] = json!(read);
        }
        [
            json!({"type": "message_start", "message": {"usage": {"input_tokens": start, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "考える"}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "sig"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "ping"}),
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "書きます"}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "content_block_start", "index": 2, "content_block": {"type": "tool_use", "id": "t1", "name": "write_file", "input": {}}}),
            json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{\"path\": \"a.md\", \"content\": \"x\\ny\"}"}}),
            json!({"type": "content_block_stop", "index": 2}),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": usage}),
            json!({"type": "message_stop"}),
        ]
        .into_iter()
        .map(event)
        .collect()
    }

    /// One reader of the stream (`llm-wire`'s `send_message`) serves a step on
    /// AI-Router and a step on an external Anthropic API
    /// (chat-product-split-l2b-2026-11-08.md: before it, the AI-Router side
    /// read with a copy of it, and this test held the two to the same reply).
    /// The same stream gives the turn what it expects on either connection, the
    /// same reply and the same events, in Anthropic's own form (what was read
    /// comes first) and in AI-Router's (0 first, what was read at the end): the
    /// count, the thought and its signature, the text, the call, no gauge at 0,
    /// and a draft of the call only when the turn names its tool, whose
    /// definition alone is asked to stream its arguments. The wire drafts no
    /// tool of its own choosing.
    #[tokio::test]
    async fn one_reader_gives_the_turn_what_it_expects_on_either_connection() {
        let said = Arc::new(parking_lot::Mutex::new(String::new()));
        let sent = Arc::new(parking_lot::Mutex::new(Vec::<Value>::new()));
        let url = one_stream(said.clone(), sent.clone(), "test/anthropic").await;
        let chat = test_chat();
        let mut direct = crate::testing::rows_of(json!([{"service": "anthropic", "url": url, "model": "m", "id": "anthropic", "context_length": 8192}])).remove(0);
        direct.label = "direct".to_string();
        let mut routed = FakeRouter::away().rows(&[("m", false, false)], None, LeaseClass::Interactive, 4, &["m"]).remove(0);
        routed.wire.url = url.clone();
        routed.wire.context_length = Some(8192);
        chat.settings.edit(|layer| layer.llm_rows = Some(vec![direct.clone(), routed.clone()]));
        let state = chat.context.clone();
        let tool = |name: &str| json!({"type": "function", "function": {"name": name, "description": "d", "parameters": {"type": "object", "properties": {}}}});
        let tools = vec![tool("write_file"), tool("save_note")];
        let run = |row: ModelRow, drafted: Drafted| {
            let (state, tools, sent) = (state.clone(), tools.clone(), sent.clone());
            async move {
                let models = TurnModels::resolve(&state, Some(&row.id)).unwrap();
                let (reply, events) = step_with(&state, &models, Some(tools), &drafted).await;
                let body = sent.lock().pop().expect("the step was sent");
                (reply.unwrap(), events, body["tools"].clone())
            }
        };
        let drafts = |events: &[Value]| events.iter().filter(|event| event["type"] == "tool_draft").map(|event| (event["tool"].clone(), event["target"].clone())).collect::<Vec<_>>();
        let eager = |tools: &Value| tools.as_array().unwrap().iter().filter(|tool| tool["eager_input_streaming"] == true).map(|tool| tool["name"].clone()).collect::<Vec<_>>();

        for (start, end) in [(77, None), (0, Some(77))] {
            *said.lock() = thinking_stream(start, end);
            let named = Drafted::of(["write_file"]);
            let (by_wire, wire_events, wire_tools) = run(direct.clone(), named.clone()).await;
            let (by_router, router_events, router_tools) = run(routed.clone(), named).await;
            assert_eq!(format!("{by_router:?}"), format!("{by_wire:?}"), "the same reply ({start}, {end:?})");
            assert_eq!(router_events, wire_events, "the same events ({start}, {end:?})");
            assert_eq!(router_tools, wire_tools, "the same tools asked ({start}, {end:?})");

            let usage = by_router.usage.expect("what the step read");
            assert_eq!((usage.prompt_tokens, usage.completion_tokens, usage.context_length), (77, 5, Some(8192)), "({start}, {end:?})");
            assert_eq!((by_router.content.as_str(), by_router.thinking.as_str(), by_router.finish_reason()), ("書きます", "考える", llm_wire::llm_call::FinishReason::ToolCalls));
            assert_eq!(by_router.tool_calls.iter().map(|call| (call.name.as_str(), call.arguments.clone())).collect::<Vec<_>>(), [("write_file", json!({"path": "a.md", "content": "x\ny"}))]);
            assert!(by_router.wire_blocks.as_ref().is_some_and(|blocks| blocks.to_string().contains("\"sig\"")), "the thought keeps its signature: {:?}", by_router.wire_blocks);
            let gauge: Vec<Value> = router_events.iter().filter(|event| event["type"] == "context").map(|event| event["prompt_tokens"].clone()).collect();
            assert_eq!(gauge, if start > 0 { vec![json!(77)] } else { vec![] }, "said first only when the server says it first; never 0");
            assert_eq!(drafts(&router_events), [(json!("write_file"), json!("a.md"))], "({start}, {end:?})");
            assert_eq!(eager(&router_tools), [json!("write_file")]);

            // A turn that names no tool's drafts gets none, on either connection.
            let (_, wire_events, wire_tools) = run(direct.clone(), Drafted::default()).await;
            let (_, router_events, router_tools) = run(routed.clone(), Drafted::default()).await;
            assert!(drafts(&wire_events).is_empty() && drafts(&router_events).is_empty(), "{router_events:?}");
            assert!(eager(&wire_tools).is_empty() && eager(&router_tools).is_empty(), "{router_tools}");
        }
    }

    /// The tools a turn's apps say write a file's text are the ones it drafts
    /// (`HostToolSpec::drafts`): the chat names none of them itself.
    #[test]
    fn the_apps_say_which_of_their_tools_are_drafted() {
        let hosts = crate::testing::files_hosts();
        let drafted = hosts.drafted();
        for (tool, said) in [("write_file", true), ("edit_file_replace", true), ("edit_file_lines", true), ("read_file", false), ("delete_file", false)] {
            assert_eq!(drafted.contains(tool), said, "{tool}");
        }
        assert_eq!(HostToolSet::default().drafted(), Drafted::default(), "no app, no drafts");
        // On the wire, a tool says it only when it drafts.
        let spec: HostToolSpec = serde_json::from_value(json!({"name": "put_note", "description": "d", "input_schema": {"type": "object"}, "drafts": true})).unwrap();
        assert!(spec.drafts);
        let plain: HostToolSpec = serde_json::from_value(json!({"name": "find_note", "description": "d", "input_schema": {"type": "object"}})).unwrap();
        assert!(!plain.drafts && serde_json::to_value(&plain).unwrap().get("drafts").is_none());
        assert_eq!(serde_json::to_value(&spec).unwrap()["drafts"], true);
    }
}
