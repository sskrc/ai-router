//! One step of the agent loop, the same for the conversation and a task's
//! child (architecture-review-agent-step-2026-10-18.md AR-61).
//!
//! The conversation's loop (`runtime`) and a sub-agent's (`subagent`) each
//! wrote the step out: the model's call, the reply, and for each tool call
//! the loop guard, the tools offered, the read card, the web search card,
//! `has_read`, the dispatch, the run of an approved card, the failure record
//! and the ledger of file operations. The two had drifted: only the
//! conversation recorded its failures' file operations as settled, retried
//! after a retryable error and sent back an answer with work left undone, so
//! a `general` child that could edit files got none of it, and a guard added
//! to the chain had to go in twice (SD-67). [`AgentLoop::step`] is the one
//! step; what differs is the [`AgentRole`]: whether the answer streams,
//! whose row hears what a card returns, and whether the turn's own tools
//! (`task`, `todo_write`, the media tools' progress) are here.
//!
//! The calls of one reply run one by one, except the plain reads that come
//! in a row: they start together, and their results are taken in the order
//! they were called (`Batch`, ai-router-2026-11-01.md A4).

use super::*;
use rag_core::config::LlmModel;

/// Who runs the loop.
pub enum AgentRole<'a> {
    /// The conversation's own loop: its answer streams to the screen, and
    /// its events are the turn's.
    Conversation,
    /// A task's child: its events carry its id, nothing of it streams, and
    /// a card it makes is the parent turn's, handed to the parent's row
    /// (`receiver`; SD-69, SD-73).
    Task { agent_id: &'a str, description: &'a str, receiver: &'a LlmModel },
}

/// How a step ended.
pub enum StepEnd {
    /// The tools ran; the model is asked again.
    Next,
    /// The model answered without a tool call (already on screen in the
    /// conversation).
    Answer(String),
    /// A call made a card the policy does not run now: the loop stops for the
    /// user.
    Pending { result: Box<ToolResult>, pending: Value },
    /// The turn was stopped. What the model had written, when it was
    /// writing.
    Stopped(Option<String>),
    /// The model could not be asked.
    Failed(String),
}

/// The loop's state across steps.
pub struct AgentLoop<'a> {
    pub state: &'a ChatContext,
    pub uid: u32,
    pub models: &'a TurnModels,
    pub approval: &'a ApprovalPolicy,
    pub turn: Option<&'a TurnRecord>,
    pub selected_parent_path: &'a str,
    /// What the model can call, growing as it loads tools (`ToolSet`).
    pub tools: ToolSet,
    /// The app's tools, offered after the built-in ones (`HostToolSet`);
    /// empty in a task's child.
    pub hosts: HostToolSet,
    pub tx: &'a mpsc::Sender<Value>,
    pub role: AgentRole<'a>,
    pub max_steps: usize,
    pub messages: Vec<Value>,
    pub ctx: ChatSessionState,
    /// What the model thought, across the steps.
    pub thinking: String,
    /// Tool calls run, across the steps.
    pub tool_calls: usize,
    pub had_retryable_error: bool,
    pub had_result: bool,
    pub retryable_reprompts: usize,
    pub generic_reprompts: usize,
    pub unfinished_reprompted: bool,
    /// The step's calls come right after a retryable failure.
    pub after_failure: bool,
    /// A question asked right after one was refused (once a turn).
    pub refused_early_question: bool,
    /// The last step the server counted, against what it was sent: the
    /// gauge's guess before the next step starts from it.
    pub measured: Option<MeasuredStep>,
    /// Stands in for the tools of a batch of reads (the tests').
    #[cfg(any(test, feature = "test-support"))]
    pub read_hook: Option<ReadHook>,
}

/// A tool call's run, as the tests stand it in for the real tools.
#[cfg(any(test, feature = "test-support"))]
pub type ReadHook = Arc<dyn Fn(ToolCall) -> futures::future::BoxFuture<'static, Result<ToolResult, ToolError>> + Send + Sync>;

/// What a step was sent, as the gauge's guess counts it: the text's bytes,
/// and the pictures (a base64 picture's bytes say nothing of its tokens).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PromptSize {
    pub bytes: u64,
    pub images: u64,
}

/// A step the server counted, and what it was sent.
#[derive(Debug, Clone, Copy)]
pub struct MeasuredStep {
    pub usage: ContextUsage,
    pub sent: PromptSize,
}

/// Tokens a picture is guessed at before the server says: a vision model
/// takes some hundreds to a couple of thousand for one.
pub const IMAGE_TOKENS_GUESS: u64 = 1_000;

/// Whether a string is a picture's bytes: a `data:` URL, or a long run of
/// base64 (Ollama's `images`, Anthropic's `source.data`).
pub fn is_inline_picture(text: &str) -> bool {
    text.starts_with("data:image/")
        || (text.len() > 4096 && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=')))
}

/// What the messages and the tool definitions a step sends come to.
pub fn prompt_size(messages: &[Value], tools: &[Value]) -> PromptSize {
    fn walk(value: &Value, size: &mut PromptSize) {
        match value {
            Value::String(text) if is_inline_picture(text) => size.images += 1,
            Value::String(text) => size.bytes += text.len() as u64,
            Value::Array(items) => items.iter().for_each(|item| walk(item, size)),
            Value::Object(map) => map.iter().for_each(|(key, item)| {
                size.bytes += key.len() as u64;
                walk(item, size);
            }),
            _ => size.bytes += 4,
        }
    }
    let mut size = PromptSize::default();
    messages.iter().chain(tools).for_each(|value| walk(value, &mut size));
    size
}

/// The tokens a step about to run is guessed to read: the last counted step
/// and what was added since, at that step's tokens per byte; with none
/// counted yet, `estimate_tokens`'s three bytes a token.
pub fn estimate_prompt(sent: PromptSize, measured: Option<MeasuredStep>) -> u64 {
    let pictures = |count: u64| count * IMAGE_TOKENS_GUESS;
    match measured {
        Some(MeasuredStep { usage, sent: before }) if before.bytes > 0 && sent.bytes >= before.bytes => {
            let text_tokens = usage.prompt_tokens.saturating_sub(pictures(before.images));
            let per_byte = text_tokens as f64 / before.bytes as f64;
            let added = ((sent.bytes - before.bytes) as f64 * per_byte).round() as u64;
            usage.prompt_tokens + added + pictures(sent.images.saturating_sub(before.images))
        }
        _ => sent.bytes.div_ceil(3) + pictures(sent.images),
    }
}

/// What a read of a batch runs with: the loop's shared parts, copied out so
/// that the calls run without borrowing the loop, which takes their results
/// as they finish.
pub struct ReadRun<'x> {
    pub state: &'x ChatContext,
    pub hosts: HostToolSet,
    pub uid: u32,
    pub models: &'x TurnModels,
    pub turn: Option<&'x TurnRecord>,
    pub selected_parent_path: &'x str,
    pub language: language::Language,
    pub step: usize,
    #[cfg(any(test, feature = "test-support"))]
    pub hook: Option<ReadHook>,
}

impl ReadRun<'_> {
    /// One read, and how long it ran. A stop of the turn drops it
    /// (`AgentLoop::route` does the same for a single call).
    pub async fn call(&self, call: &ToolCall) -> (Result<ToolResult, ToolError>, Duration) {
        let started = Instant::now();
        let outcome = tokio::select! {
            outcome = self.dispatch(call) => outcome,
            _ = until_turn_stopped() => Err(stopped_error()),
        };
        (outcome, started.elapsed())
    }

    pub async fn dispatch(&self, call: &ToolCall) -> Result<ToolResult, ToolError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(hook) = &self.hook {
            return hook(call.clone()).await;
        }
        // An app's tool: the app runs it (the files' reads, which run together).
        if let Some(entry) = self.hosts.find(&call.name) {
            return entry.execute(self.hosts.timeout(), call, self.step).await;
        }
        dispatch_tool(self.state, self.uid, call, self.step, self.selected_parent_path, self.models, self.turn, self.language).await
    }
}

impl<'a> AgentLoop<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: &'a ChatContext,
        uid: u32,
        models: &'a TurnModels,
        approval: &'a ApprovalPolicy,
        turn: Option<&'a TurnRecord>,
        selected_parent_path: &'a str,
        tools: ToolSet,
        tx: &'a mpsc::Sender<Value>,
        role: AgentRole<'a>,
        max_steps: usize,
        messages: Vec<Value>,
        ctx: ChatSessionState,
    ) -> Self {
        Self {
            state,
            uid,
            models,
            approval,
            turn,
            selected_parent_path,
            tools,
            hosts: HostToolSet::default(),
            tx,
            role,
            max_steps,
            messages,
            ctx,
            thinking: String::new(),
            tool_calls: 0,
            had_retryable_error: false,
            had_result: false,
            retryable_reprompts: 0,
            generic_reprompts: 0,
            unfinished_reprompted: false,
            after_failure: false,
            refused_early_question: false,
            measured: None,
            #[cfg(any(test, feature = "test-support"))]
            read_hook: None,
        }
    }

    /// The loop gives the model the app's tools too (`ToolSet::for_turn_with`
    /// has put their definitions in `tools`) and runs their calls.
    pub fn with_hosts(mut self, hosts: HostToolSet) -> Self {
        self.ctx.tools = hosts.index();
        self.hosts = hosts;
        self
    }

    pub fn streams(&self) -> bool {
        matches!(self.role, AgentRole::Conversation)
    }

    /// An event for the screen: a child's carries its id.
    pub async fn send(&self, event: Value) {
        let event = match &self.role {
            AgentRole::Conversation => event,
            AgentRole::Task { agent_id, description, .. } => tag_agent(event, agent_id, description),
        };
        let _ = self.tx.send(event).await;
    }

    /// Step `step`'s streamed text was not the answer after all
    /// (`take_back_draft`); nothing streamed in a child.
    pub async fn take_back(&mut self, step: usize, content: &str, discarded: Option<&str>) {
        if self.streams() {
            take_back_draft(self.tx, &mut self.ctx, step, content, discarded).await;
        }
    }

    pub async fn step(&mut self, step: usize) -> StepEnd {
        // The turn was stopped, or the session it runs for ended: no more
        // asking the row, no more tools (PA-194, SE-31).
        if turn_stopped() {
            return StepEnd::Stopped(None);
        }
        let tools_offered = !self.tools.schema().is_empty();
        log_chat_trace(&self.state.chat.trace, "llm_input", || {
            json!({
                "step": step,
                "mode": self.ctx.mode,
                "message_count": self.messages.len(),
                "messages": self.messages.clone(),
                "tools_count": self.tools.schema().len(),
                "tool_names": self.tools.names(),
            })
        })
        .await;
        // What is sent, measured once: the gauge's guess before the step, and
        // what the step's own count is taken against for the next guess. A
        // server that says what it read only with the reply leaves the gauge
        // on the last step until the answer is done, so the guess goes first
        // (chat-ui-feedback-2026-10-29.md U2).
        let sent_bytes = if self.streams() { prompt_size(&self.messages, self.tools.schema()) } else { PromptSize::default() };
        if self.streams() && !self.models.client().says_prompt_first() {
            if let Some(window) = self.models.client().window(&self.state.llm_models).await {
                let guess = ContextUsage { prompt_tokens: estimate_prompt(sent_bytes, self.measured), completion_tokens: 0, context_length: Some(window) };
                self.send(context_event(Some(step), guess, true)).await;
            }
        }
        let events = self.streams().then_some(self.tx);
        let reply = match chat_once(
            self.state,
            self.models.client(),
            self.uid,
            self.messages.clone(),
            tools_offered.then(|| self.tools.schema().to_vec()),
            true,
            events,
            Some(step),
        )
        .await
        {
            Ok(reply) => reply,
            Err(error) => return StepEnd::Failed(error),
        };

        // The gauge in the composer: the latest step's prompt is the whole
        // window as it stands, so this replaces the last value instead of
        // adding to it (chat-context-gauge-2026-09-22.md).
        if let (Some(usage), true) = (reply.usage, self.streams()) {
            self.ctx.context_usage = Some(usage);
            self.measured = Some(MeasuredStep { usage, sent: sent_bytes });
            self.send(context_event(Some(step), usage, false)).await;
        }
        let calls = || {
            reply
                .tool_calls
                .iter()
                .map(|call| json!({"id": call.id, "name": call.name, "arguments": call.arguments}))
                .collect::<Vec<_>>()
        };
        log_chat_trace(&self.state.chat.trace, "llm_output", || {
            json!({
                "step": step,
                "mode": self.ctx.mode,
                "content": reply.content.clone(),
                "thinking": reply.thinking.clone(),
                "tool_calls": calls(),
            })
        })
        .await;
        if !reply.thinking.trim().is_empty() {
            self.thinking.push_str(&reply.thinking);
        }
        self.messages.push(assistant_message_from_reply(&reply));
        let content = reply.content.clone();

        // Stopped while the model was writing: the reply stops where the
        // stream did, and what the screen shows is the answer (PA-194).
        if turn_stopped() {
            return StepEnd::Stopped(Some(content));
        }
        if reply.tool_calls.is_empty() {
            return self.answer_or_reprompt(step, content).await;
        }
        if !content.is_empty() {
            self.take_back(step, &content, None).await;
        }

        self.after_failure = self.had_retryable_error;
        self.had_retryable_error = false;
        self.had_result = false;
        let width = self.state.settings.current().ai_chat_max_parallel_reads as usize;
        let mut calls = std::collections::VecDeque::from(reply.tool_calls);
        while let Some(call) = calls.pop_front() {
            if turn_stopped() {
                return StepEnd::Stopped(None);
            }
            let mut batch = self.take_batch(call, &mut calls, width, step);
            let end = match batch.len() {
                1 => self.run_call(batch.remove(0), step).await,
                _ => self.run_reads(batch, step).await,
            };
            if let Some(end) = end {
                return end;
            }
        }
        StepEnd::Next
    }

    /// `first`, and the calls after it that run together with it: while they
    /// are plain reads (the tools of the class `Read` that the conversation
    /// does not run itself), up to `width`. Any other call ends the run and
    /// starts the next one's turn alone, so a tool that changes something
    /// never overlaps a read; so does a call that is the same as one in the
    /// run, which the loop guard looks at only after the first one failed.
    pub fn take_batch(&self, first: ToolCall, rest: &mut std::collections::VecDeque<ToolCall>, width: usize, step: usize) -> Vec<ToolCall> {
        let mut batch = vec![first];
        if width < 2 || !self.runs_alongside(&batch[0], step) {
            return batch;
        }
        let mut signatures = vec![call_signature(&self.ctx.tools, &batch[0].name, &batch[0].arguments)];
        while batch.len() < width {
            let Some(next) = rest.front() else { break };
            let signature = call_signature(&self.ctx.tools, &next.name, &next.arguments);
            if signatures.contains(&signature) || !self.runs_alongside(next, step) {
                break;
            }
            signatures.push(signature);
            batch.extend(rest.pop_front());
        }
        batch
    }

    /// Whether a call may run at the same time as other reads: a read tool of
    /// the table that this loop has loaded, that the loop guard does not
    /// refuse, and that is not a card (a row that confirms reads asks the user
    /// first, and a card stops the loop). An MCP tool counts when its server
    /// says it only reads and the admin lets it run unasked. Nothing here
    /// changes the loop.
    pub fn runs_alongside(&self, call: &ToolCall, step: usize) -> bool {
        let Some(spec) = self.ctx.tools.spec(&call.name) else {
            // An MCP tool its server says only reads, which the admin lets run
            // unasked (`McpHost::runs_alongside`).
            return self.state.chat.mcp.runs_alongside(&call.name)
                && self.tools.loaded().iter().any(|def| def.name == call.name)
                && self.ctx.repeat_guard.refusal(&self.ctx.tools, &call.name, &call_signature(&self.ctx.tools, &call.name, &call.arguments)).is_none();
        };
        spec.class == ToolClass::Read
            && !spec.heavy
            && !Tool::named(&call.name).is_some_and(Tool::runs_in_the_conversation)
            && self.tools.loaded().iter().any(|def| def.name == call.name)
            && self.ctx.repeat_guard.refusal(&self.ctx.tools, &call.name, &call_signature(&self.ctx.tools, &call.name, &call.arguments)).is_none()
            && self.read_card(call, step).is_none()
    }

    /// The row that hears what a card returns, and the ids of the rows that
    /// see a call's result (a child's and its parent's).
    pub fn viewers(&self) -> (&'a LlmModel, Vec<&'a str>) {
        let models: &'a TurnModels = self.models;
        let row = models.row();
        let (receiver, child) = match &self.role {
            AgentRole::Conversation => (row, None),
            AgentRole::Task { receiver, .. } => (*receiver, Some(row)),
        };
        let seen_by = std::iter::once(receiver.id.as_str()).chain(child.map(|row| row.id.as_str())).collect();
        (receiver, seen_by)
    }

    /// The card a read becomes on a row that confirms reads (SR-25).
    pub fn read_card(&self, call: &ToolCall, step: usize) -> Option<ToolResult> {
        let (receiver, seen_by) = self.viewers();
        read_confirmation_card_seen_by(
            &self.ctx.tools,
            receiver,
            &seen_by,
            self.ctx.confirm_reads,
            call,
            step,
            self.selected_parent_path,
            self.approval,
            self.ctx.language,
        )
    }

    /// A reply with no tool call: the answer, or, once in a while, sent back.
    /// After a retryable failure (twice at most); while work is visibly
    /// unfinished (once a turn, and not on the last step, where the answer
    /// would be lost to the step limit; ai-chat-write-file-args-2026-09-27.md);
    /// and for a generic offer of help right after a result (twice at most).
    pub async fn answer_or_reprompt(&mut self, step: usize, content: String) -> StepEnd {
        if self.had_retryable_error && self.retryable_reprompts < 2 {
            self.retryable_reprompts += 1;
            if !content.is_empty() {
                self.take_back(step, &content, Some("retryable_error")).await;
            }
            self.messages.push(retryable_tool_error_reprompt(&self.ctx));
            self.had_retryable_error = false;
            self.had_result = false;
            return StepEnd::Next;
        }
        if !self.unfinished_reprompted && (self.max_steps == 0 || step < self.max_steps) {
            if let Some(reprompt) = unfinished_work_reprompt(&self.ctx.file_operations, &self.ctx.todos, self.ctx.language) {
                self.unfinished_reprompted = true;
                if !content.is_empty() {
                    self.take_back(step, &content, Some("unfinished_work")).await;
                }
                self.messages.push(reprompt);
                self.had_result = false;
                return StepEnd::Next;
            }
        }
        if self.had_result && self.generic_reprompts < 2 && is_generic_help_reply(&content) {
            self.generic_reprompts += 1;
            self.take_back(step, &content, Some("generic_reply")).await;
            self.messages.push(generic_tool_result_reprompt(self.ctx.language));
            self.had_result = false;
            return StepEnd::Next;
        }
        StepEnd::Answer(content)
    }

    /// One tool call: its card or its result to the model, or the card that
    /// stops the loop.
    pub async fn run_call(&mut self, call: ToolCall, step: usize) -> Option<StepEnd> {
        let signature = call_signature(&self.ctx.tools, &call.name, &call.arguments);
        self.start_call(&call, step).await;
        let started = Instant::now();
        let outcome = self.route(&call, step, &signature).await;
        self.finish_call(&call, signature, outcome, started.elapsed(), step).await
    }

    /// The call begins: counted, and shown on the screen as running.
    pub async fn start_call(&mut self, call: &ToolCall, step: usize) {
        self.tool_calls += 1;
        let start_event = json_event(
            "tool_start",
            [
                ("tool", Value::String(call.name.clone())),
                ("label", Value::String(self.hosts.label(&call.name).to_string())),
                ("detail", Value::String(tool_call_detail(&self.ctx.tools, &call.name, &call.arguments))),
                ("call_id", Value::String(call.id.clone())),
                ("step", Value::Number(step.into())),
            ],
        );
        self.send(start_event.clone()).await;
        self.ctx.tool_trace.push(start_event);
    }

    /// A run of reads (`take_batch`): all of them begin, then they run at the
    /// same time, and each is taken as the ones before it are done, so the
    /// screen, the trace and the messages to the model are in the order the
    /// calls were made. A stop of the turn drops what is still running, and
    /// each of those reports it, as a single call does.
    pub async fn run_reads(&mut self, calls: Vec<ToolCall>, step: usize) -> Option<StepEnd> {
        let mut signatures = Vec::with_capacity(calls.len());
        for call in &calls {
            signatures.push(call_signature(&self.ctx.tools, &call.name, &call.arguments));
            self.start_call(call, step).await;
        }
        // Every call here is a read (`runs_alongside`): the conversation has
        // read from now on, as `route` marks it.
        self.ctx.has_read = true;
        let run = ReadRun {
            state: self.state,
            hosts: self.hosts.clone(),
            uid: self.uid,
            models: self.models,
            turn: self.turn,
            selected_parent_path: self.selected_parent_path,
            language: self.ctx.language,
            step,
            #[cfg(any(test, feature = "test-support"))]
            hook: self.read_hook.clone(),
        };
        let mut done = futures::stream::FuturesOrdered::new();
        for call in &calls {
            done.push_back(run.call(call));
        }
        let mut stops = None;
        for (call, signature) in calls.iter().zip(signatures) {
            let Some((outcome, took)) = futures::StreamExt::next(&mut done).await else { break };
            if let Some(end) = self.finish_call(call, signature, outcome, took, step).await {
                stops.get_or_insert(end);
            }
        }
        stops
    }

    /// A call's outcome, taken: a card the policy runs now is run, a card it
    /// does not stops the loop; the failure and the ledger; the event for the
    /// screen; the result to the model. `took` is how long the tool ran.
    pub async fn finish_call(
        &mut self,
        call: &ToolCall,
        signature: String,
        outcome: Result<ToolResult, ToolError>,
        took: Duration,
        step: usize,
    ) -> Option<StepEnd> {
        let mut result = match outcome {
            Ok(result) => {
                // Full access / "always allow" run the card now instead of
                // stopping the loop (chat-agent-upgrade-2026-09-20.md).
                let settled = Instant::now();
                let file_to = self.turn.map(FileTo::of_turn);
                let (mut result, still_pending) = settle_pending_result(self.state, self.uid, self.approval, file_to.as_ref(), result).await;
                if let Some(pending) = still_pending {
                    return Some(StepEnd::Pending { result: Box::new(result), pending });
                }
                result.duration_ms = Some((took + settled.elapsed()).as_millis());
                // What an app's reading tool brought in is in the conversation
                // (the built-in reads are marked on the way to their tool).
                if self.hosts.reads(&call.name) && result.error.is_none() {
                    self.ctx.has_read = true;
                }
                result
            }
            Err(error) => {
                let mut result = ToolResult::err(&call.name, &call.id, step, error);
                result.duration_ms = Some(took.as_millis());
                result
            }
        };
        result.mode = Some(self.ctx.mode.clone());
        let failed = result.error.is_some();
        if failed {
            self.ctx.note_failed_call(call, signature, &result);
            self.had_retryable_error = result.retryable.unwrap_or(true) || self.had_retryable_error;
        } else {
            self.ctx.file_operations.record(&self.ctx.tools, &call.name, &call.arguments, None);
            if result.auto_approved.is_some() {
                // A card ran: storage is not what the earlier failures saw.
                self.ctx.repeat_guard.forget();
            }
            if should_merge_sources(&self.ctx.tools, &call.name) && !result.sources.is_empty() {
                merge_unique_items(&mut self.ctx.sources, &result.sources);
            }
            if !result.presented_files().is_empty() {
                merge_unique_items(&mut self.ctx.presented_files, result.presented_files());
            }
        }
        let event = if failed { result.clone() } else { event_result_for_user(&self.ctx.tools, &call.name, result.clone()) }.into_event();
        self.ctx.tool_trace.push(event.clone());
        self.send(event).await;
        let tool_message = tool_result_message(&result, &self.ctx);
        self.had_result = true;
        log_chat_trace(&self.state.chat.trace, "tool_result_to_ai", || {
            json!({"step": step, "tool": call.name, "call_id": call.id, "tool_message": tool_message.clone()})
        })
        .await;
        self.messages.push(tool_message);
        None
    }

    /// A call's way to its tool: the loop guard's refusal, the tools
    /// offered, the read card on a row that confirms reads (SR-25), the web
    /// search card after a read (SC-51), `has_read`, and the tool. A stop of
    /// the turn drops a running tool: its child processes are killed on drop
    /// and its scratch files removed (PA-194, SE-31).
    pub async fn route(&mut self, call: &ToolCall, step: usize, signature: &str) -> Result<ToolResult, ToolError> {
        if let Some(refusal) = self.ctx.repeat_guard.refusal(&self.ctx.tools, &call.name, signature) {
            return Err(refusal);
        }
        // Only a tool this loop offers runs; one it has not loaded yet is
        // loaded and asked for again (`ToolSet::check`). The search for
        // tools is the loop's own: it changes what the loop offers.
        self.tools.check(&call.name)?;
        if call.name == TOOL_SEARCH_TOOL {
            return Ok(self.tools.search(call, step));
        }
        // A read on a row that confirms reads is a card first, an app's reading
        // tool (the files') too: the card is the loop's, by its own key.
        if let Some(card) = self.read_card(call, step) {
            return Ok(card);
        }
        let (_, seen_by) = self.viewers();
        if let Some(card) = web_search_confirmation_card(call, step, self.ctx.has_read, &seen_by, self.approval) {
            return Ok(card);
        }
        let allow_hosts = self.state.settings.current().ai_chat_http_allow_hosts.clone();
        if let Some(card) = http_request_confirmation_card(call, step, self.ctx.has_read, &seen_by, self.approval, &allow_hosts) {
            return Ok(card);
        }
        let had_read = self.ctx.has_read;
        if tool_reads(&self.ctx.tools, &call.name, &call.arguments) {
            self.ctx.has_read = true;
        }
        let dispatched = async {
            match (&self.role, Tool::named(&call.name)) {
                (AgentRole::Conversation, Some(tool)) if tool.runs_in_the_conversation() => {
                    self.run_conversation_tool(tool, call, step, had_read).await
                }
                // An app's tool: the app runs it, and decides nothing the loop's
                // cards do (`run_host_call`).
                _ => match self.hosts.find(&call.name).cloned() {
                    Some(entry) => self.run_host_call(&entry, call, step).await,
                    None => {
                        dispatch_tool(
                            self.state,
                            self.uid,
                            call,
                            step,
                            self.selected_parent_path,
                            self.models,
                            self.turn,
                            self.ctx.language,
                        )
                        .await
                    }
                },
            }
        };
        tokio::select! {
            outcome = dispatched => outcome,
            _ = until_turn_stopped() => Err(stopped_error()),
        }
    }

    /// The tools the conversation runs in its own loop: the delegation (its
    /// children stream into the turn), the checklist, and the media tools
    /// with a progress line on their card (chat-media-input-2026-09-25.md 1-D).
    pub async fn run_conversation_tool(&mut self, tool: Tool, call: &ToolCall, step: usize, had_read: bool) -> Result<ToolResult, ToolError> {
        match tool {
            Tool::Task => Ok(run_task_tool(
                self.state,
                self.uid,
                call,
                step,
                self.selected_parent_path,
                self.models,
                self.approval,
                self.tx,
                self.ctx.language,
                self.turn,
                had_read,
            )
            .await?),
            Tool::TodoWrite => Ok(todo_write_impl(&mut self.ctx, call, step, self.tx).await?),
            // Asking back right after a retryable failure is what the prompt
            // forbids of an answer; the question is sent back once, too.
            Tool::AskUser if self.after_failure && !self.refused_early_question => {
                self.refused_early_question = true;
                Err(asked_after_failure(self.ctx.language))
            }
            Tool::AskUser => ask_user_impl(call, step, &self.ctx),
            other => Err(ToolError::final_error(format!("{} is not the conversation's own tool", other.name()))),
        }
    }
}
