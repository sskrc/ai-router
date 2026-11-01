//! The caller's tools: what an app that embeds the chat gives the turn
//! besides the built-in tools (ai-router-2026-11-01.md §7, B3a).
//!
//! The chat becomes a server other apps call (AI-Router). The app has tools of
//! its own, which only it can run: the files of RAG-System, the notes of a note
//! app. The turn never runs them itself. It asks the app: a call comes out
//! of the turn as a [`HostToolCall`], and the app answers with a
//! [`HostToolOutcome`]. A tool that changes something goes in two calls, so
//! that the user can see what it will do first:
//!
//! 1. `Preview`: the app answers with a card ([`ApprovalCard`]) and an
//!    `operation_ref`, a mark by which it pins the operation on its side. The
//!    turn registers the card with the other approval cards and ends for the
//!    user's click.
//! 2. `Execute`, with the same `operation_ref`, when the card is approved (by
//!    the click, or by the policy: full access, "always allow" by the card's
//!    `approval_key`). Its answer is what the model reads.
//!
//! Whether a call is a card is decided by the tool's own facts
//! ([`HostToolSpec::approval`], [`HostToolSpec::reads`]), and the card goes
//! through the one place that decides whether it runs now
//! (`approval::settle_pending_result`), as an MCP call's does.
//!
//! The wire (types that go to JSON as they are, and the trait an app
//! implements) is `ai_harness::contract`. This file is how the loop uses it:
//! the set a turn holds, the tool definitions it makes of it, the card it
//! makes of a call and the run of the approved card.


use super::*;
use std::time::Duration;

// ---------------------------------------------------------------------------
// How the loop uses it
// ---------------------------------------------------------------------------

/// How long the turn waits for an app to answer one call. The caller is on
/// the other end of a stream; one that never answers must not hold the turn
/// (§7).
pub const HOST_CALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// The kind of the card a call of an app's tool becomes. The app's own kind
/// of card is `card.kind`, inside it.
pub const HOST_TOOL_KIND: &str = "host_tool";

/// Why a set of tools cannot start a turn. Nothing builds a set yet: the
/// files' tools (B3b) and the turn API (R6) are its first users, so until
/// then only the tests do (`dead_code` is allowed for what only a set's
/// making uses).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum HostToolError {
    /// The name is not one a model can call (`[A-Za-z0-9_-]`, 64 at most).
    InvalidName(String),
    /// The name is a built-in tool's, an MCP tool's (`mcp__…`) or the search
    /// for tools'.
    TakenByBuiltin(String),
    /// Two apps (or one app twice) gave the same name.
    Duplicate(String),
    /// The schema of the arguments is not an object.
    InvalidSchema(String),
    /// Two apps have the same id: a card would be run by the wrong one.
    DuplicateHost(String),
}

#[cfg_attr(not(test), allow(dead_code))]
impl HostToolError {
    /// The answer's code (the API says codes, not sentences).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidName(_) => "host_tool_invalid_name",
            Self::TakenByBuiltin(_) => "host_tool_name_taken",
            Self::Duplicate(_) => "host_tool_duplicate",
            Self::InvalidSchema(_) => "host_tool_invalid_schema",
            Self::DuplicateHost(_) => "host_duplicate",
        }
    }

    /// The name (or id) it is about.
    pub fn subject(&self) -> &str {
        match self {
            Self::InvalidName(name)
            | Self::TakenByBuiltin(name)
            | Self::Duplicate(name)
            | Self::InvalidSchema(name)
            | Self::DuplicateHost(name) => name,
        }
    }
}

impl std::fmt::Display for HostToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.subject())
    }
}

impl std::error::Error for HostToolError {}

/// A tool of an app, with the app that runs it.
#[derive(Clone)]
pub struct HostEntry {
    pub host: Arc<dyn HostTools>,
    pub spec: HostToolSpec,
}

/// The apps' tools a turn holds, checked once: no name is taken, none is
/// given twice. A set that exists is a set a turn can start with.
#[derive(Clone)]
pub struct HostToolSet {
    pub entries: Vec<HostEntry>,
    pub timeout: Duration,
    /// The rows of the tools of the apps of this process (`with_own`).
    pub own: Vec<ToolSpec>,
}

impl Default for HostToolSet {
    fn default() -> Self {
        Self { entries: Vec::new(), timeout: HOST_CALL_TIMEOUT, own: Vec::new() }
    }
}

impl std::fmt::Debug for HostToolSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.entries.iter().map(|entry| format!("{}/{}", entry.host.id(), entry.spec.name))).finish()
    }
}

/// What a model can call a tool (the providers' rule).
#[cfg_attr(not(test), allow(dead_code))]
pub fn callable_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl HostToolSet {
    /// The tools of `hosts`. Refused when a name is not callable, is taken
    /// by a built-in tool, an MCP tool (every one is `mcp__…`) or the search
    /// for tools, or is given twice: the turn is not started with a name that
    /// could mean two tools.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(hosts: Vec<Arc<dyn HostTools>>) -> Result<Self, HostToolError> {
        let mut entries: Vec<HostEntry> = Vec::new();
        let mut ids = HashSet::new();
        for host in hosts {
            if !ids.insert(host.id().to_string()) {
                return Err(HostToolError::DuplicateHost(host.id().to_string()));
            }
            for spec in host.tools() {
                if !callable_name(&spec.name) {
                    return Err(HostToolError::InvalidName(spec.name));
                }
                // A name of the harness's table is not an app's to take. (A name
                // of another app of the process is found when two are put in one
                // set: it is given twice.)
                if Tool::named(&spec.name).is_some() || spec.name.starts_with("mcp__") {
                    return Err(HostToolError::TakenByBuiltin(spec.name));
                }
                if entries.iter().any(|entry| entry.spec.name == spec.name) {
                    return Err(HostToolError::Duplicate(spec.name));
                }
                if !spec.input_schema.is_object() {
                    return Err(HostToolError::InvalidSchema(spec.name));
                }
                entries.push(HostEntry { host: host.clone(), spec });
            }
        }
        Ok(Self { entries, timeout: HOST_CALL_TIMEOUT, own: Vec::new() })
    }

    /// This set with one more app, put first: the tools of the server's own
    /// (the files) come before the tools of whoever calls the chat. The same
    /// checks as `new`: the set is not made when a name could mean two tools.
    pub fn with_host(&self, host: Arc<dyn HostTools>) -> Result<Self, HostToolError> {
        let mut hosts = vec![host];
        for entry in &self.entries {
            if !hosts.iter().any(|kept| kept.id() == entry.host.id()) {
                hosts.push(entry.host.clone());
            }
        }
        let mut set = Self::new(hosts)?;
        set.timeout = self.timeout;
        set.own = self.own.clone();
        Ok(set)
    }

    /// This set with one more app of the process, put first, and the rows of
    /// its tools (`ToolIndex`): what the loop knows of a tool beyond what it
    /// offers.
    pub fn with_own(&self, host: Arc<dyn HostTools>, specs: Vec<ToolSpec>) -> Result<Self, HostToolError> {
        let mut set = self.with_host(host)?;
        set.own = specs.into_iter().chain(self.own.iter().cloned()).collect();
        Ok(set)
    }

    /// What the loop knows of each tool of this set by its name.
    pub fn index(&self) -> ToolIndex {
        ToolIndex::new(self.own.clone()).with_tracked(self.entries.iter().map(|entry| &entry.spec))
    }

    /// How long one call may take (the tests').
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    pub fn find(&self, name: &str) -> Option<&HostEntry> {
        self.entries.iter().find(|entry| entry.spec.name == name)
    }

    /// What the screen calls a tool: its `display`, or its name.
    pub fn label<'a>(&'a self, name: &'a str) -> &'a str {
        self.find(name).and_then(|entry| entry.spec.display.as_deref()).unwrap_or(name)
    }

    /// Whether a call of `name` is one of an app's tools that reads.
    pub fn reads(&self, name: &str) -> bool {
        self.find(name).is_some_and(|entry| entry.spec.reads)
    }

    /// The tools as the turn offers them, after the built-in ones. A deferred
    /// one says so (`ToolDef::defer`); the others are given in full.
    pub fn definitions(&self) -> Vec<ToolDef> {
        self.entries
            .iter()
            .map(|entry| ToolDef {
                name: entry.spec.name.clone(),
                description: entry.spec.description.clone(),
                parameters: entry.spec.input_schema.clone(),
                defer: Some(entry.spec.defer),
            })
            .collect()
    }
}

/// The apps whose cards may be waiting for a click, by user and id. An
/// approved card is run by the app that made it, and the click is a request
/// of its own, which carries no tools (`run_operation`), so the apps a
/// turn held are kept here from its start (the server's own, which run in
/// the process, are built again for the click: `local_host`). A host kept again under its id
/// replaces the one before. What a restart loses is the apps' connections,
/// and the card of an app that is not back says so when it is clicked.
#[derive(Default)]
pub struct HostRegistry(std::sync::Mutex<HashMap<(u32, String), Arc<dyn HostTools>>>);

impl HostRegistry {
    pub fn keep(&self, uid: u32, hosts: &HostToolSet) {
        let Ok(mut kept) = self.0.lock() else { return };
        for entry in hosts.entries.iter().filter(|entry| !entry.host.in_process()) {
            kept.insert((uid, entry.host.id().to_string()), entry.host.clone());
        }
    }

    pub fn get(&self, uid: u32, id: &str) -> Option<Arc<dyn HostTools>> {
        self.0.lock().ok()?.get(&(uid, id.to_string())).cloned()
    }
}

/// The failure of a call, for the model.
pub fn failure(message: String, retryable: bool) -> ToolError {
    if retryable {
        ToolError::from(message)
    } else {
        ToolError::final_error(message)
    }
}

/// An app's answer that is not the kind the call asked for.
pub fn broke_the_contract(host: &str, tool: &str, phase: HostPhase) -> ToolError {
    ToolError::final_error(format!("{tool}: {host} の答えが {phase:?} への答えの形ではありません"))
}

/// A failure the app reported, as the loop takes it: an error to the model, or
/// (for one that quotes the user's files, and has the same text without them)
/// a failed result that carries both (`ToolResult::error_for_model` picks by
/// the row).
pub fn failed(call: &ToolCall, step: usize, message: String, retryable: bool, without_content: Option<String>) -> Result<ToolResult, ToolError> {
    match without_content {
        Some(without) => Ok(ToolResult::err_without_content(&call.name, &call.id, step, message, without)),
        None => Err(failure(message, retryable)),
    }
}

/// An app's finished call as a result: the text, and the fields it says the
/// screen reads (`HostToolOutcome::Done`).
pub fn done(call: &ToolCall, step: usize, content: String, summary: Option<String>, sources: Vec<Value>, images: Vec<String>, data: Option<Value>) -> ToolResult {
    let mut result = ToolResult::ok(&call.name, &call.id, step, content);
    result.summary = summary;
    result.sources = sources;
    result.llm_images = images;
    if let Some(Value::Object(mut fields)) = data {
        let count = |fields: &mut Map<String, Value>, key: &str| fields.remove(key).and_then(|value| value.as_u64()).map(|count| count as usize);
        result.source_count = count(&mut fields, "source_count");
        result.file_count = count(&mut fields, "file_count");
        result.unit_count = count(&mut fields, "unit_count");
        result.raw = fields.remove("raw");
        if let Some(Value::Array(files)) = fields.remove("presented_files") {
            result.payload = ToolPayload::Presented(PresentedPayload { presented_files: files });
        } else if !fields.is_empty() {
            result.payload = ToolPayload::Fields(fields);
        }
    }
    result
}

impl HostEntry {
    /// One call, and no longer than `timeout`. An app of this process is not
    /// timed: its tools wait on what they wait on, as they did before they
    /// were an app's.
    pub async fn ask(&self, timeout: Duration, call: HostToolCall) -> Result<HostToolOutcome, ToolError> {
        if self.host.in_process() {
            return Ok(self.host.call(call).await);
        }
        let name = call.name.clone();
        tokio::time::timeout(timeout, self.host.call(call))
            .await
            .map_err(|_| ToolError::final_error(format!("{name}: {} が {} 秒以内に答えませんでした", self.host.id(), timeout.as_secs())))
    }

    /// A call of the tool, as the loop makes it: a card or the app's answer
    /// now (`HostToolSpec::needs_card`). `confirm_reads` does not make a card
    /// of an app's own reading tool: the loop's read card did already, by its
    /// own key (`AgentLoop::read_card`).
    pub async fn run(&self, timeout: Duration, call: &ToolCall, step: usize, has_read: bool, confirm_reads: bool) -> Result<ToolResult, ToolError> {
        if self.spec.needs_card(has_read, confirm_reads && !self.host.in_process()) {
            self.propose(timeout, call, step).await
        } else {
            self.execute(timeout, call, step).await
        }
    }

    /// A call that is not a card: run now.
    pub async fn execute(&self, timeout: Duration, call: &ToolCall, step: usize) -> Result<ToolResult, ToolError> {
        let outcome = self
            .ask(
                timeout,
                HostToolCall { call_id: call.id.clone(), name: call.name.clone(), arguments: call.arguments.clone(), phase: HostPhase::Execute, operation_ref: None },
            )
            .await?;
        match outcome {
            HostToolOutcome::Done { content, summary, sources, images, data } => Ok(done(call, step, content, summary, sources, images, data)),
            HostToolOutcome::Failed { message, retryable, message_without_content } => failed(call, step, message, retryable, message_without_content),
            HostToolOutcome::Preview { .. } => Err(broke_the_contract(self.host.id(), &call.name, HostPhase::Execute)),
        }
    }

    /// A call that is a card: what the user is shown (the app's, or one of
    /// the arguments), as a result that holds the card for the user. An app
    /// that finds nothing to approve says `Done`, and the call is over.
    pub async fn propose(&self, timeout: Duration, call: &ToolCall, step: usize) -> Result<ToolResult, ToolError> {
        let (card, operation_ref) = if self.spec.preview {
            let outcome = self
                .ask(
                    timeout,
                    HostToolCall { call_id: call.id.clone(), name: call.name.clone(), arguments: call.arguments.clone(), phase: HostPhase::Preview, operation_ref: None },
                )
                .await?;
            match outcome {
                HostToolOutcome::Preview { card, operation_ref } => (card, operation_ref),
                HostToolOutcome::Done { content, summary, sources, images, data } => return Ok(done(call, step, content, summary, sources, images, data)),
                HostToolOutcome::Failed { message, retryable, message_without_content } => return failed(call, step, message, retryable, message_without_content),
            }
        } else {
            (self.card_of_arguments(call), None)
        };
        if self.host.in_process() {
            if let Some(result) = self.own_card(call, step, &card, operation_ref.as_deref()) {
                return Ok(result);
            }
        }
        let pending = self.pending_operation(call, card, operation_ref);
        let summary = pending["preview"]["summary"].as_str().unwrap_or("").to_string();
        Ok(ToolResult::pending(
            &call.name,
            &call.id,
            step,
            format!("{summary} ユーザーの確認待ちです。確認されると、結果が次のメッセージで届きます。"),
            pending,
        ))
    }

    /// The card of an app that runs in this process, made as the card of a
    /// built-in tool always was: the card is the `kind` it names, with the
    /// fields it draws from (`ApprovalCard::fields`), and "always allow"
    /// remembers the kind. What runs on the click is `host_call`: the app, the
    /// tool and the mark `Preview` gave. `None` when the card has no such
    /// fields: it is then made as an app's card is.
    pub fn own_card(&self, call: &ToolCall, step: usize, card: &ApprovalCard, operation_ref: Option<&str>) -> Option<ToolResult> {
        let mut pending = card.fields.clone().filter(|fields| fields.get("operation_id").is_some() && fields.get("kind").is_some())?;
        let summary = pending.pointer("/preview/summary").and_then(Value::as_str).unwrap_or(&card.summary).to_string();
        let event = pending.as_object_mut()?.remove(EVENT_FIELDS);
        pending.as_object_mut()?.insert(
            HOST_CALL_FIELD.to_string(),
            json!({"host": self.host.id(), "tool": call.name, "call_id": call.id, "operation_ref": operation_ref}),
        );
        let mut result = ToolResult::pending(&call.name, &call.id, step, summary, pending);
        if let Some(event) = event {
            result.summary = event.get("summary").and_then(Value::as_str).map(str::to_string);
            if let Some(Value::Object(fields)) = event.get("payload") {
                result.payload = ToolPayload::Fields(fields.clone());
            }
        }
        Some(result)
    }

    /// The card of a tool whose app does not make one.
    pub fn card_of_arguments(&self, call: &ToolCall) -> ApprovalCard {
        let title = self.spec.display.clone().unwrap_or_else(|| self.spec.name.clone());
        ApprovalCard {
            summary: format!("{title} を実行します"),
            title,
            preview: Some(CardPreview {
                format: CardFormat::Json,
                body: serde_json::to_string_pretty(&call.arguments).unwrap_or_else(|_| "{}".to_string()),
            }),
            approval_key: None,
            kind: None,
            fields: None,
        }
    }

    /// The operation the card is registered as. What "always allow" is
    /// remembered by is the app's key under the app's id (a key written to
    /// match a built-in tool's would otherwise let that one through), and
    /// the tool when the app gives none.
    pub fn pending_operation(&self, call: &ToolCall, mut card: ApprovalCard, operation_ref: Option<String>) -> Value {
        let key = card.approval_key.as_deref().map(str::trim).filter(|key| !key.is_empty()).unwrap_or(&self.spec.name);
        let key = format!("host:{}:{}", self.host.id(), key);
        card.approval_key = Some(key.clone());
        let summary = trim_text(&card.summary, 400);
        let mut pending = pending_operation(
            HOST_TOOL_KIND,
            json!({
                "host": self.host.id(),
                "tool": call.name,
                "call_id": call.id,
                "arguments": call.arguments,
                "operation_ref": operation_ref,
                "reads": self.spec.reads,
            }),
            String::new(),
            self.spec.display.clone().unwrap_or_else(|| call.name.clone()),
            summary,
            "",
        );
        if let Some(object) = pending.as_object_mut() {
            object.insert("approval_key".to_string(), Value::String(key));
            object.insert("card".to_string(), serde_json::to_value(&card).unwrap_or(Value::Null));
        }
        pending
    }
}

impl<'a> AgentLoop<'a> {
    /// A call of an app's tool: a card, or the app's answer now. Whether it is
    /// a card is the tool's own facts (`HostToolSpec::needs_card`); whether the
    /// card runs without a click is `settle_pending_result`'s, after this.
    /// `had_read` is whether the conversation had read before this call: a
    /// reading tool is not made a card by its own read.
    pub async fn run_host_call(&mut self, entry: &HostEntry, call: &ToolCall, step: usize, had_read: bool) -> Result<ToolResult, ToolError> {
        entry.run(self.hosts.timeout, call, step, had_read, self.ctx.confirm_reads).await
    }
}

/// Where a card of an app that runs in this process says what runs on the
/// click: `{host, tool, call_id, operation_ref}`. It is top level, beside the
/// card's own fields, which are the ones the screen has always read.
pub const HOST_CALL_FIELD: &str = "host_call";

/// Where a card of an app that runs in this process keeps what the card's
/// event carries beyond the card (`{summary, payload}`): the app puts it there
/// in its `Preview`, and the turn takes it off before the card is kept.
pub const EVENT_FIELDS: &str = "event_fields";

/// The card as the screen is shown it: without the mark that pins the
/// operation on the app's side (`operation_ref`), which is the server's.
pub fn without_operation_ref(pending: &mut Value) {
    if let Some(call) = pending.get_mut(HOST_CALL_FIELD).and_then(Value::as_object_mut) {
        call.remove("operation_ref");
    }
}

/// An approved card of an app's tool, run: the app is asked to `Execute` with
/// the mark its `Preview` gave. What the model reads is what the app says.
pub async fn execute_host_operation(state: &ChatContext, uid: u32, operation: &Value) -> Result<Value, ToolError> {
    let args = operation.get("arguments").unwrap_or(&Value::Null);
    let (Some(host_id), Some(tool)) = (field_str(args, "host"), field_str(args, "tool")) else {
        return Err(ToolError::final_error("host and tool are required"));
    };
    let Some(host) = state.chat.hosts.get(uid, host_id) else {
        return Err(ToolError::final_error(format!("{host_id} はつながっていません。もう一度頼んで、新しい確認待ち操作を作ってください")));
    };
    // The app may have taken the tool away since the card was made.
    if !host.tools().iter().any(|spec| spec.name == tool) {
        return Err(ToolError::final_error(format!("{tool} は {host_id} がもう出していません")));
    }
    let call = HostToolCall {
        call_id: field_str(args, "call_id").unwrap_or("approved").to_string(),
        name: tool.to_string(),
        arguments: args.get("arguments").cloned().unwrap_or_else(|| json!({})),
        phase: HostPhase::Execute,
        operation_ref: field_str(args, "operation_ref").map(str::to_string),
    };
    let outcome = tokio::time::timeout(HOST_CALL_TIMEOUT, host.call(call))
        .await
        .map_err(|_| ToolError::final_error(format!("{tool}: {host_id} が {} 秒以内に答えませんでした", HOST_CALL_TIMEOUT.as_secs())))?;
    approved_outcome(host_id, tool, outcome)
}

/// An approved card of an app that runs in this process, run (`host_call`).
/// The app is the one built for the click (`local_host`) and is asked with
/// the card's own arguments; what it says of what it did is the card's result
/// as the screen has always been given it.
pub async fn execute_own_operation(state: &ChatContext, uid: u32, operation: &Value) -> Result<Value, ToolError> {
    let call = operation.get(HOST_CALL_FIELD).unwrap_or(&Value::Null);
    let (Some(host_id), Some(tool)) = (field_str(call, "host"), field_str(call, "tool")) else {
        return Err(ToolError::final_error("host and tool are required"));
    };
    let Some(host) = state.own.for_card(state, uid, host_id) else {
        return Err(ToolError::final_error(format!("{host_id} はこのサーバーの中の呼び手ではありません")));
    };
    let call = HostToolCall {
        call_id: field_str(call, "call_id").unwrap_or("approved").to_string(),
        name: tool.to_string(),
        arguments: operation.get("arguments").cloned().unwrap_or_else(|| json!({})),
        phase: HostPhase::Execute,
        operation_ref: field_str(call, "operation_ref").map(str::to_string),
    };
    approved_outcome(host_id, tool, host.call(call).await)
}

/// What an approved card's `Execute` came to, as the card's result.
pub fn approved_outcome(host_id: &str, tool: &str, outcome: HostToolOutcome) -> Result<Value, ToolError> {
    match outcome {
        // An app that says what it did in its own fields gives the card's
        // result as it is.
        HostToolOutcome::Done { data: Some(Value::Object(mut data)), .. } => {
            data.entry("status").or_insert_with(|| json!("executed"));
            data.entry("action").or_insert_with(|| json!(tool));
            Ok(Value::Object(data))
        }
        HostToolOutcome::Done { content, summary, .. } => Ok(json!({
            "status": "executed",
            "action": tool,
            "context": content,
            "summary": summary,
        })),
        HostToolOutcome::Failed { message, retryable, .. } => Err(failure(message, retryable)),
        HostToolOutcome::Preview { .. } => Err(broke_the_contract(host_id, tool, HostPhase::Execute)),
    }
}
