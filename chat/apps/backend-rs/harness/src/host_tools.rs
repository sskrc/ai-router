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

    /// The tools whose calls the screen is shown as they are written: the
    /// apps' that say they write a file's text (`HostToolSpec::drafts`). The
    /// wire drafts these and no other: the chat names none of an app's tools.
    pub fn drafted(&self) -> Drafted {
        Drafted::of(self.entries.iter().filter(|entry| entry.spec.drafts).map(|entry| entry.spec.name.clone()))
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
/// screen reads (`HostToolOutcome::Done`). The files it hands the conversation
/// ride on it until the loop makes them the conversation's (`hand_over_files`).
#[allow(clippy::too_many_arguments)]
pub fn done(call: &ToolCall, step: usize, content: String, summary: Option<String>, sources: Vec<Value>, images: Vec<String>, data: Option<Value>, files: Vec<String>) -> ToolResult {
    let mut result = ToolResult::ok(&call.name, &call.id, step, content);
    result.summary = summary;
    result.sources = sources;
    result.llm_images = images;
    result.given_files = files;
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
    /// own key (`AgentLoop::read_card`). `seen_by` are the model rows that see
    /// what the call returns (`AgentLoop::viewers`), which the card of a reading
    /// tool is allowed for (`pending_operation`).
    pub async fn run(&self, timeout: Duration, call: &ToolCall, step: usize, has_read: bool, confirm_reads: bool, seen_by: &[&str]) -> Result<ToolResult, ToolError> {
        if self.spec.needs_card(has_read, confirm_reads && !self.host.in_process()) {
            self.propose(timeout, call, step, seen_by).await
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
            HostToolOutcome::Done { content, summary, sources, images, data, files } => Ok(done(call, step, content, summary, sources, images, data, files)),
            HostToolOutcome::Failed { message, retryable, message_without_content } => failed(call, step, message, retryable, message_without_content),
            HostToolOutcome::Preview { .. } => Err(broke_the_contract(self.host.id(), &call.name, HostPhase::Execute)),
        }
    }

    /// A call that is a card: what the user is shown (the app's, or one of
    /// the arguments), as a result that holds the card for the user. An app
    /// that finds nothing to approve says `Done`, and the call is over.
    pub async fn propose(&self, timeout: Duration, call: &ToolCall, step: usize, seen_by: &[&str]) -> Result<ToolResult, ToolError> {
        let (card, operation_ref) = if self.spec.preview {
            let outcome = self
                .ask(
                    timeout,
                    HostToolCall { call_id: call.id.clone(), name: call.name.clone(), arguments: call.arguments.clone(), phase: HostPhase::Preview, operation_ref: None },
                )
                .await?;
            match outcome {
                HostToolOutcome::Preview { card, operation_ref } => (card, operation_ref),
                HostToolOutcome::Done { content, summary, sources, images, data, files } => return Ok(done(call, step, content, summary, sources, images, data, files)),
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
        let pending = self.pending_operation(call, card, operation_ref, seen_by);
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
    /// the tool when the app gives none. A reading tool's key names the model
    /// rows that see what it read (`seen_by`, `host_read:<rows>:<app>:<key>`):
    /// a click for one row lets nothing through for another, as a built-in
    /// read's does (security-review-fixes-2026-10-10.md SD-73). The other tools'
    /// keys are the app's action, which is the same whichever row asks for it
    /// (`host:<app>:<key>`, as a built-in write's and an MCP call's are).
    pub fn pending_operation(&self, call: &ToolCall, mut card: ApprovalCard, operation_ref: Option<String>, seen_by: &[&str]) -> Value {
        let key = card.approval_key.as_deref().map(str::trim).filter(|key| !key.is_empty()).unwrap_or(&self.spec.name);
        let key = if self.spec.reads {
            row_approval_key(HOST_READ_KEY, seen_by, Some(&format!("{}:{}", self.host.id(), key)))
        } else {
            format!("host:{}:{}", self.host.id(), key)
        };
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
        // A reading tool's card where the rows may move would hand its result to
        // no row: refused, as a built-in read is (`AgentLoop::read_card`).
        let carded = entry.spec.needs_card(had_read, self.ctx.confirm_reads && !entry.host.in_process());
        if entry.spec.reads && carded && self.rows_may_move() && !self.approval.full_access {
            return Err(ToolError::final_error(UNHELD_READ));
        }
        let (_, seen_by) = self.viewers();
        let seen_by: Vec<&str> = seen_by.iter().map(String::as_str).collect();
        let mut result = entry.run(self.hosts.timeout, call, step, had_read, self.ctx.confirm_reads, &seen_by).await?;
        hand_over_files(self.state, self.uid, &mut result);
        Ok(result)
    }
}

/// The most files one result of an app's tool hands the conversation.
pub const MAX_HANDED_FILES: usize = 32;

/// The files an app's tool handed the conversation, as the conversation's files
/// have them: the rows the screen draws (`id`, `name`, `mime`, `size`, `kind`), and
/// how many were not handed.
#[derive(Debug, Default)]
pub struct HandedFiles {
    pub rows: Vec<Value>,
    pub refused: usize,
}

impl HandedFiles {
    /// What the model reads of them, after the tool's own words.
    pub fn note(&self) -> Option<String> {
        let mut lines = Vec::new();
        if !self.rows.is_empty() {
            lines.push("アプリがこの会話にファイルを渡しました。ツールには path の代わりに各行の chat:<id> を渡せます。".to_string());
            for (at, row) in self.rows.iter().enumerate() {
                // The name as a JSON string: what a third party called a file is told apart from an instruction.
                lines.push(format!(
                    "{}. {} ({}, {} bytes) {}",
                    at + 1,
                    Value::from(row["name"].as_str().unwrap_or_default()),
                    row["mime"].as_str().unwrap_or_default(),
                    row["size"].as_u64().unwrap_or_default(),
                    reference(row["id"].as_str().unwrap_or_default())
                ));
            }
        }
        if self.refused > 0 {
            lines.push(format!("渡されたファイルのうち {} 件は、この会話のファイルではないので渡していません。", self.refused));
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

/// The files `ids` an app's tool handed, as the conversation's: each one must be a
/// file of the conversation's holder that is there (`ChatFiles::find`, which finds
/// nothing of another holder's), not a search's thumbnail, and is handed once.
/// Which files the user may have is the app's to have checked; that a file is the
/// turn's own is the loop's.
pub fn handed_files(state: &ChatContext, uid: u32, ids: &[String]) -> HandedFiles {
    let mut handed = HandedFiles::default();
    let mut seen = HashSet::new();
    for id in ids.iter().take(MAX_HANDED_FILES) {
        let id = bare_id(id);
        if !seen.insert(id.to_string()) {
            continue;
        }
        match state.chat_files.find(uid, id) {
            Ok(Some((session, row))) if is_file(&row) && state.chat_files.path_of(&session, &row.id).is_some() => {
                handed.rows.push(json!({"id": row.id, "name": row.name, "mime": row.mime, "size": row.size.max(0), "kind": row.kind}));
            }
            _ => handed.refused += 1,
        }
    }
    handed.refused += ids.len().saturating_sub(MAX_HANDED_FILES);
    handed
}

/// The files an app's tool handed (`ToolResult::given_files`) made the
/// conversation's: the model is told them after the tool's words, and the screen
/// is given their rows as it is given the files a tool filed in the conversation
/// (`generated`, which it draws whatever the tool).
pub fn hand_over_files(state: &ChatContext, uid: u32, result: &mut ToolResult) {
    let ids = std::mem::take(&mut result.given_files);
    if ids.is_empty() {
        return;
    }
    let handed = handed_files(state, uid, &ids);
    if let Some(note) = handed.note() {
        result.content = if result.content.trim().is_empty() { note } else { format!("{}\n\n{note}", result.content) };
    }
    if handed.rows.is_empty() {
        return;
    }
    result.brings_files = true;
    let rows = Value::Array(handed.rows);
    result.payload = match std::mem::take(&mut result.payload) {
        ToolPayload::Plain => ToolPayload::Generated(GeneratedPayload { generated: rows.as_array().cloned().unwrap_or_default() }),
        ToolPayload::Fields(mut fields) => {
            fields.insert("generated".to_string(), rows);
            ToolPayload::Fields(fields)
        }
        ToolPayload::Presented(presented) => {
            let mut fields = Map::new();
            fields.insert("presented_files".to_string(), Value::Array(presented.presented_files));
            fields.insert("generated".to_string(), rows);
            ToolPayload::Fields(fields)
        }
        // An app's result carries no payload of a built-in tool's.
        other => other,
    };
}

/// An approved card's answer with the files it handed made the conversation's:
/// the model reads them with what the card did (`approved_outcome`), in the card's
/// own words or, when the app said what it did in its own fields, among them.
pub fn with_handed_files(state: &ChatContext, uid: u32, outcome: HostToolOutcome) -> HostToolOutcome {
    let HostToolOutcome::Done { mut content, summary, sources, images, mut data, files } = outcome else {
        return outcome;
    };
    if files.is_empty() {
        return HostToolOutcome::Done { content, summary, sources, images, data, files };
    }
    let handed = handed_files(state, uid, &files);
    if let Some(note) = handed.note() {
        match data.as_mut().and_then(Value::as_object_mut) {
            Some(fields) => {
                fields.insert("handed_files".to_string(), json!(note));
            }
            None => content = if content.trim().is_empty() { note } else { format!("{content}\n\n{note}") },
        }
    }
    HostToolOutcome::Done { content, summary, sources, images, data, files: Vec::new() }
}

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
    approved_outcome(host_id, tool, with_handed_files(state, uid, outcome))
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
    approved_outcome(host_id, tool, with_handed_files(state, uid, host.call(call).await))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{drive, click_card, recording_model, test_chat, Turn, TestChat};
    use std::time::Duration;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    /// An app with five tools: a read, a card that the app makes, a tool that is
    /// a card only after a read, a deferred one, and a card the turn makes from
    /// the arguments.
    #[derive(Default)]
    struct NoteHost {
        log: Mutex<Vec<String>>,
        execute_fails: AtomicBool,
        hangs: AtomicBool,
        wrong_answer: AtomicBool,
        preview_fails: AtomicBool,
    }

    impl NoteHost {
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    fn schema() -> Value {
        json!({"type": "object", "properties": {"title": {"type": "string"}}})
    }

    #[async_trait::async_trait]
    impl HostTools for NoteHost {
        fn id(&self) -> &str {
            "notes"
        }

        fn tools(&self) -> Vec<HostToolSpec> {
            vec![
                HostToolSpec { reads: true, display: Some("メモを探す".into()), ..HostToolSpec::new("find_note", "メモを探して中身を返します。", schema()) },
                HostToolSpec { approval: HostApproval::Always, preview: true, ..HostToolSpec::new("save_note", "メモを保存します。", schema()) },
                HostToolSpec { approval: HostApproval::AfterRead, ..HostToolSpec::new("rename_note", "メモの名前を変えます。", schema()) },
                HostToolSpec { defer: true, ..HostToolSpec::new("archive_notes", "古いメモをまとめて書庫へ移します。", schema()) },
                HostToolSpec { approval: HostApproval::Always, ..HostToolSpec::new("trash_note", "メモを捨てます。", schema()) },
            ]
        }

        async fn call(&self, call: HostToolCall) -> HostToolOutcome {
            self.log.lock().unwrap().push(format!("{}:{:?}:{}", call.name, call.phase, call.operation_ref.as_deref().unwrap_or("-")));
            if self.hangs.load(Ordering::SeqCst) {
                futures::future::pending::<()>().await;
            }
            if self.wrong_answer.load(Ordering::SeqCst) {
                let card = ApprovalCard { title: "t".into(), summary: "s".into(), preview: None, approval_key: None, kind: None, fields: None };
                return HostToolOutcome::Preview { card, operation_ref: None };
            }
            match (call.name.as_str(), call.phase) {
                ("find_note", HostPhase::Execute) => HostToolOutcome::Done { content: "メモ: 買い物リスト".into(), summary: Some("1 件見つかりました".into()), sources: Vec::new(), images: Vec::new(), data: None, files: Vec::new() },
                ("save_note", HostPhase::Preview) if self.preview_fails.load(Ordering::SeqCst) => {
                    HostToolOutcome::Failed { message: "title is required".into(), retryable: true, message_without_content: None }
                }
                ("save_note", HostPhase::Preview) => HostToolOutcome::Preview {
                    card: ApprovalCard {
                        title: "メモを保存".into(),
                        summary: "「買い物」を保存します".into(),
                        preview: Some(CardPreview { format: CardFormat::Diff, body: "+牛乳".into() }),
                        approval_key: Some("save".into()),
                        kind: Some("note_diff".into()),
                        fields: None,
                    },
                    operation_ref: Some("ref-1".into()),
                },
                ("save_note", HostPhase::Execute) if self.execute_fails.load(Ordering::SeqCst) => {
                    HostToolOutcome::Failed { message: "disk full".into(), retryable: false, message_without_content: None }
                }
                ("save_note", HostPhase::Execute) if call.operation_ref.as_deref() == Some("ref-1") => {
                    HostToolOutcome::Done { content: format!("saved:{}", call.arguments["title"].as_str().unwrap_or("")), summary: None, sources: Vec::new(), images: Vec::new(), data: None, files: Vec::new() }
                }
                ("rename_note", HostPhase::Execute) => HostToolOutcome::Done { content: "renamed".into(), summary: None, sources: Vec::new(), images: Vec::new(), data: None, files: Vec::new() },
                ("trash_note", HostPhase::Execute) => HostToolOutcome::Done { content: "trashed".into(), summary: None, sources: Vec::new(), images: Vec::new(), data: None, files: Vec::new() },
                (name, phase) => HostToolOutcome::Failed { message: format!("{name} cannot {phase:?} here"), retryable: false, message_without_content: None },
            }
        }
    }

    fn set_of(host: &Arc<NoteHost>) -> HostToolSet {
        HostToolSet::new(vec![host.clone()]).unwrap()
    }

    fn calls(id: &str, name: &str, arguments: Value) -> Value {
        json!({"tool_calls": [{"index": 0, "id": id, "function": {"name": name, "arguments": arguments.to_string()}}]})
    }

    /// A chat whose only row is the scripted model's.
    fn state_on(base: &str) -> TestChat {
        state_with(base, false)
    }

    fn state_with(base: &str, confirm_reads: bool) -> TestChat {
        let chat = test_chat();
        let mut row = json!({"service": "openai", "url": base, "group": "cloud", "model": "m", "id": "row"});
        if confirm_reads {
            row["confirm_reads"] = json!(true);
        }
        chat.settings.edit(|layer| layer.llm_rows = Some(crate::testing::rows_of(json!([row]))));
        chat
    }

    /// What the user sent, and how: the app's tools, and what was allowed.
    #[derive(Clone)]
    struct Req {
        hosts: HostToolSet,
        full_access: bool,
        auto_approve_kinds: Vec<String>,
        followup: Option<OperationFollowUpRequest>,
    }

    fn request(hosts: &HostToolSet) -> Req {
        Req { hosts: hosts.clone(), full_access: false, auto_approve_kinds: Vec::new(), followup: None }
    }

    fn turn_of(request: Req) -> Turn {
        Turn { hosts: request.hosts, text: "メモを保存して".into(), full_access: request.full_access, auto_kinds: request.auto_approve_kinds, followup: request.followup, has_read: false }
    }

    async fn run_turn(state: &TestChat, request: Req) -> Vec<Value> {
        drive(&state.context, 1000, "row", turn_of(request)).await.0
    }

    fn answered(hosts: &HostToolSet, operation_id: &str) -> Req {
        Req { followup: Some(OperationFollowUpRequest { operation_id: operation_id.to_string(), outcome: "approved".into(), answers: Vec::new() }), ..request(hosts) }
    }

    fn card_of(events: &[Value]) -> Value {
        events.iter().find_map(|event| event.get("pending_operation").filter(|pending| !pending.is_null())).expect("a card").clone()
    }

    fn tool_names(body: &Value) -> Vec<String> {
        body["tools"].as_array().into_iter().flatten().filter_map(|tool| tool.pointer("/function/name").and_then(Value::as_str)).map(str::to_string).collect()
    }

    /// The wire: the tools and the answers go to JSON as they are, with the
    /// fields an app may leave out left out.
    #[test]
    fn the_contract_goes_to_json_as_it_is() {
        let spec: HostToolSpec = serde_json::from_value(json!({"name": "a", "description": "d", "input_schema": {"type": "object"}})).unwrap();
        assert_eq!(spec, HostToolSpec::new("a", "d", json!({"type": "object"})), "every fact has a plain default");
        let spec: HostToolSpec = serde_json::from_value(json!({
            "name": "a", "description": "d", "input_schema": {"type": "object"},
            "approval": "after_read", "reads": true, "preview": true, "defer": true, "display": "あ",
        }))
        .unwrap();
        assert_eq!((spec.approval, spec.reads, spec.preview, spec.defer, spec.display.as_deref()), (HostApproval::AfterRead, true, true, true, Some("あ")));

        let call = HostToolCall { call_id: "c1".into(), name: "a".into(), arguments: json!({"x": 1}), phase: HostPhase::Preview, operation_ref: None };
        assert_eq!(serde_json::to_value(&call).unwrap(), json!({"call_id": "c1", "name": "a", "arguments": {"x": 1}, "phase": "preview"}));
        let executing = HostToolCall { phase: HostPhase::Execute, operation_ref: Some("r".into()), ..call };
        assert_eq!(serde_json::to_value(&executing).unwrap()["operation_ref"], "r");

        let outcomes = [
            (json!({"status": "done", "content": "ok"}), HostToolOutcome::Done { content: "ok".into(), summary: None, sources: Vec::new(), images: Vec::new(), data: None, files: Vec::new() }),
            (json!({"status": "failed", "message": "no"}), HostToolOutcome::Failed { message: "no".into(), retryable: true, message_without_content: None }),
            (
                json!({"status": "preview", "card": {"title": "t", "summary": "s", "preview": {"format": "markdown", "body": "b"}}, "operation_ref": "r"}),
                HostToolOutcome::Preview {
                    card: ApprovalCard {
                        title: "t".into(),
                        summary: "s".into(),
                        preview: Some(CardPreview { format: CardFormat::Markdown, body: "b".into() }),
                        approval_key: None,
                        kind: None,
                        fields: None,
                    },
                    operation_ref: Some("r".into()),
                },
            ),
        ];
        for (json, outcome) in outcomes {
            assert_eq!(serde_json::from_value::<HostToolOutcome>(json.clone()).unwrap(), outcome);
            assert_eq!(serde_json::to_value(&outcome).unwrap()["status"], json["status"]);
        }
        // G11: the files a result hands the conversation, by id; none is no field.
        let handing = HostToolOutcome::Done { content: "ok".into(), summary: None, sources: Vec::new(), images: Vec::new(), data: None, files: vec!["chat:file_a".into()] };
        assert_eq!(serde_json::from_value::<HostToolOutcome>(json!({"status": "done", "content": "ok", "files": ["chat:file_a"]})).unwrap(), handing);
        assert_eq!(serde_json::to_value(&handing).unwrap()["files"], json!(["chat:file_a"]));
        assert!(serde_json::to_value(HostToolOutcome::done("ok")).unwrap().get("files").is_none());
    }

    /// Whether a call is a card is the tool's own facts: `approval`, and
    /// `reads` on a row that confirms reads.
    #[test]
    fn a_call_is_a_card_by_the_tools_own_facts() {
        let spec = |approval, reads| HostToolSpec { approval, reads, ..HostToolSpec::new("t", "d", schema()) };
        for (approval, reads, has_read, confirm, card) in [
            (HostApproval::None, false, true, true, false),
            (HostApproval::Always, false, false, false, true),
            (HostApproval::AfterRead, false, false, false, false),
            (HostApproval::AfterRead, false, true, false, true),
            (HostApproval::None, true, false, false, false),
            (HostApproval::None, true, false, true, true),
            (HostApproval::Always, true, true, false, true),
        ] {
            assert_eq!(spec(approval, reads).needs_card(has_read, confirm), card, "{approval:?} reads={reads} has_read={has_read} confirm_reads={confirm}");
        }
    }

    /// A name that could mean two tools does not start a turn: the set is
    /// not made.
    #[test]
    fn a_name_that_means_two_tools_makes_no_set() {
        struct One(String, String, Value);
        #[async_trait::async_trait]
        impl HostTools for One {
            fn id(&self) -> &str {
                &self.0
            }
            fn tools(&self) -> Vec<HostToolSpec> {
                vec![HostToolSpec::new(self.1.clone(), "d", self.2.clone())]
            }
            async fn call(&self, _: HostToolCall) -> HostToolOutcome {
                HostToolOutcome::Done { content: String::new(), summary: None, sources: Vec::new(), images: Vec::new(), data: None, files: Vec::new() }
            }
        }
        let object = json!({"type": "object"});
        let one = |id: &str, name: &str, schema: &Value| -> Arc<dyn HostTools> { Arc::new(One(id.to_string(), name.to_string(), schema.clone())) };
        let error = |hosts: Vec<Arc<dyn HostTools>>| HostToolSet::new(hosts).unwrap_err();

        assert_eq!(error(vec![one("a", TOOL_SEARCH_TOOL, &object)]), HostToolError::TakenByBuiltin("tool_search".into()));
        assert_eq!(error(vec![one("a", "mcp__srv__tool", &object)]), HostToolError::TakenByBuiltin("mcp__srv__tool".into()), "every MCP tool is mcp__");
        for tool in Tool::ALL {
            assert!(matches!(error(vec![one("a", tool.name(), &object)]), HostToolError::TakenByBuiltin(_)), "{}", tool.name());
        }
        assert_eq!(error(vec![one("a", "same", &object), one("b", "same", &object)]), HostToolError::Duplicate("same".into()));
        assert_eq!(error(vec![one("a", "x", &object), one("a", "y", &object)]), HostToolError::DuplicateHost("a".into()));
        assert_eq!(error(vec![one("a", "has space", &object)]), HostToolError::InvalidName("has space".into()));
        assert_eq!(error(vec![one("a", "", &object)]), HostToolError::InvalidName(String::new()));
        let long = "x".repeat(65);
        assert_eq!(error(vec![one("a", &long, &object)]).code(), "host_tool_invalid_name");
        assert_eq!(error(vec![one("a", "x", &json!("not a schema"))]), HostToolError::InvalidSchema("x".into()));
        assert_eq!(error(vec![one("a", "run_code", &object)]).code(), "host_tool_name_taken");

        let ok = HostToolSet::new(vec![one("a", "x", &object), one("b", "y", &object)]).unwrap();
        assert!(ok.find("x").is_some() && ok.find("y").is_some() && ok.find("z").is_none());
        assert!(HostToolSet::new(Vec::new()).unwrap().definitions().is_empty());
    }

    /// The app's tools come after the built-in ones: in full, except the one that
    /// says it is deferred, which is named in the prompt and loaded by
    /// `tool_search` (or by its name) like any other.
    #[tokio::test]
    async fn the_apps_tools_follow_the_built_in_ones_and_a_deferred_one_is_loaded_when_asked() {
        let state = test_chat();
        let host = Arc::new(NoteHost::default());
        let hosts = set_of(&host);
        let mut tools = ToolSet::for_turn_with(&state.context, None, &hosts).await;
        let names = tools.names();
        let built_in = ToolSet::from_offered(build_tool_definitions(&state.context, None, &ToolIndex::default()).await, ToolIndex::default()).names();
        assert_eq!(names[..built_in.len()], built_in[..], "the built-in tools keep their places");
        assert_eq!(names[built_in.len()..], ["find_note", "save_note", "rename_note", "trash_note"]);
        assert!(!names.contains(&"archive_notes".to_string()));
        assert!(tools.index_lines().contains("  - archive_notes: 古いメモをまとめて書庫へ移します。"), "{}", tools.index_lines());

        let call = ToolCall { id: "s".into(), name: TOOL_SEARCH_TOOL.into(), arguments: json!({"query": "書庫"}) };
        let found = tools.search(&call, 1);
        assert_eq!(found.raw.as_ref().unwrap()["loaded"], json!(["archive_notes"]));
        assert_eq!(tools.names().last().map(String::as_str), Some("archive_notes"), "a loaded definition goes at the end");
        // Named straight away, it is loaded too.
        let mut again = ToolSet::for_turn_with(&state.context, None, &hosts).await;
        assert!(again.check("archive_notes").is_err() && again.names().contains(&"archive_notes".to_string()));
    }

    /// The whole way: a read runs at once; a tool that changes something becomes a
    /// card, `Preview` first, and the turn ends for the click; the approved
    /// card is run by the app that made it (`Execute` with the `operation_ref`
    /// of `Preview`), and the turn that answers it goes on from the result.
    #[tokio::test]
    async fn a_read_then_a_card_then_the_approved_run_then_the_next_turn() {
        let (base, seen) = recording_model(vec![
            calls("c1", "find_note", json!({"title": "買い物"})),
            calls("c2", "save_note", json!({"title": "買い物"})),
            json!({"content": "保存しました"}),
        ])
        .await;
        let state = state_on(&base);
        let host = Arc::new(NoteHost::default());
        let hosts = set_of(&host);
        let first = request(&hosts);

        let events = run_turn(&state, first).await;
        assert_eq!(host.log(), ["find_note:Execute:-", "save_note:Preview:-"], "the read ran; the write only said what it would do");
        assert_eq!(seen.lock().unwrap().len(), 2, "the turn stopped at the card");
        let offered = tool_names(&seen.lock().unwrap()[0]);
        assert!(offered.contains(&"find_note".to_string()) && offered.contains(&TODO_TOOL_NAME.to_string()) && !offered.contains(&"archive_notes".to_string()), "{offered:?}");
        let started = events.iter().find(|event| event["type"] == "tool_start" && event["tool"] == "find_note").expect("the read starts");
        assert_eq!(started["label"], "メモを探す", "the screen's name for the call");
        let read = events.iter().find(|event| event["type"] == "tool_result" && event["tool"] == "find_note").expect("the read's result");
        assert_eq!(read["summary"], "1 件見つかりました");

        let card = card_of(&events);
        assert_eq!(card["kind"], HOST_TOOL_KIND);
        assert_eq!(card["card"]["title"], "メモを保存");
        assert_eq!(card["card"]["kind"], "note_diff", "the app's own kind of card stays inside the card");
        assert_eq!(card["card"]["preview"], json!({"format": "diff", "body": "+牛乳"}));
        assert_eq!(card["approval_key"], "host:notes:save", "the app's key, under the app");
        assert_eq!(card["card"]["approval_key"], "host:notes:save");
        assert_eq!(card["preview"]["summary"], "「買い物」を保存します");
        let operation_id = field_str(&card, "operation_id").unwrap().to_string();

        let done = click_card(&state.context, 1000, &operation_id).await.unwrap();
        assert_eq!(done["status"], "executed");
        assert_eq!(done["context"], "saved:買い物");
        assert_eq!(host.log()[2], "save_note:Execute:ref-1", "the card is run with the mark Preview gave");
        assert!(click_card(&state.context, 1000, &operation_id).await.is_err(), "once");

        let followup = answered(&hosts, &operation_id);
        let events = run_turn(&state, followup).await;
        let sent = seen.lock().unwrap()[2]["messages"].clone();
        let messages = sent.as_array().unwrap();
        let call = messages.iter().find(|message| message.get("tool_calls").is_some_and(|calls| calls[0]["function"]["name"] == "save_note")).expect("the call of the card");
        assert_eq!(call["tool_calls"][0]["function"]["arguments"], json!({"title": "買い物"}).to_string());
        let result = messages.iter().rev().find(|message| message["role"] == "tool").expect("the result");
        assert!(result["content"].as_str().unwrap().contains("saved:買い物"), "{result}");
        assert!(events.iter().any(|event| event["type"] == "token" || event["type"] == "draft_token"), "the turn goes on from the result");
        assert!(tool_names(&seen.lock().unwrap()[2]).contains(&"save_note".to_string()), "the answered card's tool is in the request");
    }

    /// The card goes through the one place that says whether it runs now: in
    /// full access it runs inside the turn (the app is asked `Preview`, then
    /// `Execute`), and "always allow" by the card's key does the same, only
    /// for that key.
    #[tokio::test]
    async fn full_access_and_always_allow_run_the_card_inside_the_turn() {
        let host = Arc::new(NoteHost::default());
        let hosts = set_of(&host);
        let script = || vec![calls("c1", "save_note", json!({"title": "a"})), json!({"content": "済み"})];

        let (base, seen) = recording_model(script()).await;
        let state = state_on(&base);
        let events = run_turn(&state, Req { full_access: true, ..request(&hosts) }).await;
        assert_eq!(host.log(), ["save_note:Preview:-", "save_note:Execute:ref-1"]);
        let result = events.iter().find(|event| event["type"] == "tool_result" && event["tool"] == "save_note").expect("the result");
        assert_eq!(result["auto_approved"], "full_access");
        assert_eq!(seen.lock().unwrap().len(), 2, "the turn went on");
        let told = seen.lock().unwrap()[1]["messages"].to_string();
        assert!(told.contains("executed without confirmation: full_access") && told.contains("saved:a"), "{told}");

        // By the card's key; the key of another tool does not let this one through.
        let (base, _) = recording_model(script()).await;
        let state = state_on(&base);
        let events = run_turn(&state, Req { auto_approve_kinds: vec!["host:notes:save".into()], ..request(&hosts) }).await;
        let result = events.iter().find(|event| event["type"] == "tool_result" && event["tool"] == "save_note").expect("the result");
        assert_eq!(result["auto_approved"], "always");

        let (base, seen) = recording_model(script()).await;
        let state = state_on(&base);
        let events = run_turn(&state, Req { auto_approve_kinds: vec!["save_note".into(), "host:other:save".into(), HOST_TOOL_KIND.into()], ..request(&hosts) }).await;
        assert_eq!(card_of(&events)["kind"], HOST_TOOL_KIND, "a key of someone else's is no key");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    /// `after_read`: before the conversation has read anything the call runs
    /// at once; after a read (an app's reading tool counts) it is a card. A tool
    /// with no `preview` gets a card made of its arguments, and `Execute` with
    /// no mark.
    #[tokio::test]
    async fn after_read_is_a_card_only_once_something_was_read() {
        let (base, seen) = recording_model(vec![
            calls("c1", "rename_note", json!({"title": "a"})),
            calls("c2", "find_note", json!({})),
            calls("c3", "rename_note", json!({"title": "b"})),
            json!({"content": "unused"}),
        ])
        .await;
        let state = state_on(&base);
        let host = Arc::new(NoteHost::default());
        let hosts = set_of(&host);
        let events = run_turn(&state, request(&hosts)).await;
        assert_eq!(host.log(), ["rename_note:Execute:-", "find_note:Execute:-"], "the second rename is a card, and waits");
        assert_eq!(seen.lock().unwrap().len(), 3);
        let card = card_of(&events);
        assert_eq!(field_str(&card, "approval_key"), Some("host:notes:rename_note"), "the tool, when the app gives no key");
        assert_eq!(card["card"]["preview"]["format"], "json");
        assert!(card["card"]["preview"]["body"].as_str().unwrap().contains("\"title\": \"b\""), "{card}");
        assert_eq!(card["arguments"]["operation_ref"], Value::Null);
        // The conversation is marked as one that read, for the turns after.
        let (_, outcome) = {
            let (base, _) = recording_model(vec![calls("c1", "find_note", json!({})), json!({"content": "x"})]).await;
            let again = state_on(&base);
            drive(&again.context, 1000, "row", turn_of(request(&set_of(&host)))).await
        };
        assert!(outcome.ctx.has_read);
    }

    /// A row that confirms reads (one on another node) makes a card of an app's
    /// reading tool too: what it reads goes to a model the user does not run.
    /// The card names the row, and the result goes to that row only.
    #[tokio::test]
    async fn a_row_that_confirms_reads_makes_a_card_of_the_apps_read() {
        let (base, seen) = recording_model(vec![calls("c1", "find_note", json!({})), json!({"content": "x"})]).await;
        let state = state_with(&base, true);
        let host = Arc::new(NoteHost::default());
        let hosts = set_of(&host);
        let first = request(&hosts);
        let events = run_turn(&state, first).await;
        let card = card_of(&events);
        assert_eq!(host.log(), Vec::<String>::new(), "the app was not asked: nothing was read yet");
        assert_eq!((card["kind"].as_str(), card["arguments"]["reads"].as_bool()), (Some(HOST_TOOL_KIND), Some(true)));
        assert_eq!(card[CARD_ROW_FIELD], "test/row", "the row the turn ran on, with its connection");
        assert_eq!(card["approval_key"], "host_read:test/row:notes:find_note", "allowed for the row that sees the result");
        assert_eq!(seen.lock().unwrap().len(), 1);

        let operation_id = field_str(&card, "operation_id").unwrap().to_string();
        click_card(&state.context, 1000, &operation_id).await.unwrap();
        assert_eq!(host.log(), ["find_note:Execute:-"]);
        let followup = |_model: &str| answered(&hosts, &operation_id);
        run_turn(&state, followup("row")).await;
        let told = seen.lock().unwrap()[1]["messages"].to_string();
        assert!(told.contains("メモ: 買い物リスト"), "the row the card named sees the result: {told}");
    }

    /// SD-73 for an app's reading tool: "always allow" names the rows that see
    /// what it read, so the click given on one row lets the read through there
    /// and asks again on another (the user switched the model to another
    /// connection's row), as a built-in read does. A tool that does not read
    /// keeps a key of the app's action alone.
    #[tokio::test]
    async fn always_allow_for_an_apps_read_is_for_the_row_it_was_given_on() {
        let host = Arc::new(NoteHost::default());
        let hosts = set_of(&host);
        let allowed = Req { auto_approve_kinds: vec!["host_read:test/row:notes:find_note".to_string()], ..request(&hosts) };
        for (row, carded) in [("row", false), ("other", true)] {
            let (base, _) = recording_model(vec![calls("c1", "find_note", json!({})), json!({"content": "x"})]).await;
            let state = test_chat();
            let rows = json!([
                {"service": "openai", "url": base, "model": "m", "id": "row", "confirm_reads": true},
                {"service": "openai", "url": base, "model": "m", "id": "other", "connection": "cloud", "confirm_reads": true},
            ]);
            state.settings.edit(|layer| layer.llm_rows = Some(crate::testing::rows_of(rows)));
            let (events, _) = drive(&state.context, 1000, row, turn_of(allowed.clone())).await;
            let card = events.iter().find_map(|event| event.get("pending_operation").filter(|pending| !pending.is_null()).cloned());
            assert_eq!(card.is_some(), carded, "on {row}: {card:?}");
            if let Some(card) = card {
                assert_eq!(card["approval_key"], "host_read:cloud/other:notes:find_note");
            }
        }
        let save = HostEntry { host: host.clone(), spec: host.tools().into_iter().find(|spec| spec.name == "save_note").unwrap() };
        let card = ApprovalCard { title: "t".into(), summary: "s".into(), preview: None, approval_key: Some("save".into()), kind: None, fields: None };
        let call = ToolCall { id: "c1".into(), name: "save_note".into(), arguments: json!({}) };
        assert_eq!(save.pending_operation(&call, card, None, &["test/row"])["approval_key"], "host:notes:save", "the app's action is the same on every row");
    }

    /// An app that does not answer what was asked, that fails, or that does not
    /// answer at all is an error the model reads, not a card and not a hang.
    #[tokio::test]
    async fn an_app_that_fails_or_breaks_the_contract_or_never_answers_is_an_error() {
        let host = Arc::new(NoteHost::default());
        let tool_error = |events: &[Value], tool: &str| events.iter().find(|event| event["type"] == "tool_error" && event["tool"] == tool).cloned().expect("a tool error");

        // Preview fails: the model may try other arguments.
        host.preview_fails.store(true, Ordering::SeqCst);
        let (base, _) = recording_model(vec![calls("c1", "save_note", json!({})), json!({"content": "x"})]).await;
        let state = state_on(&base);
        let events = run_turn(&state, request(&set_of(&host))).await;
        let error = tool_error(&events, "save_note");
        assert!(error["error"].as_str().unwrap().contains("title is required") && error["retryable"] == true, "{error}");
        assert!(events.iter().all(|event| event.get("pending_operation").is_none_or(Value::is_null)), "no card for a failed preview");
        host.preview_fails.store(false, Ordering::SeqCst);

        // An answer of the wrong kind (a card to a call that runs): said, and not retried.
        host.wrong_answer.store(true, Ordering::SeqCst);
        let (base, _) = recording_model(vec![calls("c1", "find_note", json!({})), json!({"content": "x"})]).await;
        let state = state_on(&base);
        let events = run_turn(&state, request(&set_of(&host))).await;
        let error = tool_error(&events, "find_note");
        assert!(error["error"].as_str().unwrap().contains("Execute") && error["retryable"] == false, "{error}");
        host.wrong_answer.store(false, Ordering::SeqCst);

        // No answer: the turn waits as long as the set says, and then goes on.
        host.hangs.store(true, Ordering::SeqCst);
        let (base, seen) = recording_model(vec![calls("c1", "find_note", json!({})), json!({"content": "x"})]).await;
        let state = state_on(&base);
        let hosts = set_of(&host).with_timeout(Duration::from_millis(50));
        let events = run_turn(&state, request(&hosts)).await;
        let error = tool_error(&events, "find_note");
        assert!(error["error"].as_str().unwrap().contains("答えませんでした") && error["retryable"] == false, "{error}");
        assert_eq!(seen.lock().unwrap().len(), 2, "the model heard of it and answered");
    }

    /// A click on a card the app cannot run says why, and the card stays for
    /// another click: the app failed, or is not back (a restart), or has taken
    /// the tool away.
    #[tokio::test]
    async fn an_approved_card_that_cannot_run_says_why_and_stays() {
        let (base, _) = recording_model(vec![calls("c1", "save_note", json!({"title": "a"})), json!({"content": "x"})]).await;
        let state = state_on(&base);
        let host = Arc::new(NoteHost::default());
        let events = run_turn(&state, request(&set_of(&host))).await;
        let card = card_of(&events);
        let id = field_str(&card, "operation_id").unwrap().to_string();
        async fn click(state: &TestChat, id: &str) -> Result<Value, String> {
            click_card(&state.context, 1000, id).await
        }

        host.execute_fails.store(true, Ordering::SeqCst);
        match click(&state, &id).await {
            Err(message) => assert!(message.contains("disk full"), "{message}"),
            other => panic!("{other:?}"),
        }
        host.execute_fails.store(false, Ordering::SeqCst);
        assert_eq!(click(&state, &id).await.unwrap()["context"], "saved:a", "put back, and run on the next click");

        // An app that is not here (a state that never saw it), and the user's own:
        // the card is kept by user, so another user's turn does not find the app.
        let elsewhere = test_chat().context;
        let error = execute_host_operation(&elsewhere, 1000, &card).await.unwrap_err();
        assert!(error.message.contains("つながっていません") && error.kind == Failure::Final, "{error}");
        let error = execute_host_operation(&state.context, 1001, &card).await.unwrap_err();
        assert!(error.message.contains("つながっていません"), "another user's tools are not this user's: {error}");
    }

    /// G11: the files an app's tool hands (`HostToolOutcome::Done::files`) are made
    /// the conversation's: the user's own that are there are told to the model as
    /// `chat:<id>` and given to the screen (`generated`), once each; another user's,
    /// one that is not there and a search's thumbnail are not handed, and are
    /// counted. An approved card's answer tells them in its words, or among the
    /// fields the app gave.
    #[test]
    fn the_files_an_apps_tool_hands_are_the_users_own() {
        let chat = test_chat();
        chat.files.attach(1000, "s1", "file_a", "a.csv", "text/csv", b"1,2");
        chat.files.attach(1001, "s1", "file_b", "b.csv", "text/csv", b"3,4");
        chat.files.make(1000, "s1", "thumb", &format!("{SEARCH_THUMBNAIL_PREFIX}1.webp"), "image/webp", b"RIFF");
        let call = ToolCall { id: "c1".into(), name: "find_note".into(), arguments: json!({}) };
        let handed = vec!["chat:file_a".to_string(), "file_b".into(), "thumb".into(), "file_gone".into(), "file_a".into()];
        let mut result = done(&call, 1, "見つけました".into(), None, Vec::new(), Vec::new(), Some(json!({"presented_files": [{"path": "/x"}]})), handed.clone());
        hand_over_files(&chat.context, 1000, &mut result);
        assert!(result.given_files.is_empty());
        assert!(result.content.starts_with("見つけました\n\n") && result.content.contains("1. \"a.csv\" (text/csv, 3 bytes) chat:file_a") && result.content.contains("3 件"), "{}", result.content);
        assert!(result.brings_files, "what it brings in is read");
        assert!(!result.content.contains("file_b") && !result.content.contains("2. "), "{}", result.content);
        assert_eq!(result.presented_files().len(), 1, "what the app presented stays");
        let event = result.into_event();
        assert_eq!(event["generated"], json!([{"id": "file_a", "name": "a.csv", "mime": "text/csv", "size": 3, "kind": "document"}]), "{event}");
        assert_eq!(event["presented_files"], json!([{"path": "/x"}]));

        let too_many: Vec<String> = (0..MAX_HANDED_FILES + 3).map(|at| format!("file_{at}")).collect();
        assert_eq!(handed_files(&chat.context, 1000, &too_many).refused, MAX_HANDED_FILES + 3);

        let outcome = |data: Option<Value>, files: Vec<String>| HostToolOutcome::Done { content: "保存しました".into(), summary: None, sources: Vec::new(), images: Vec::new(), data, files };
        let HostToolOutcome::Done { content, files, .. } = with_handed_files(&chat.context, 1000, outcome(None, handed.clone())) else { panic!("done") };
        assert!(content.contains("chat:file_a") && files.is_empty(), "{content}");
        let HostToolOutcome::Done { content, data, .. } = with_handed_files(&chat.context, 1000, outcome(Some(json!({"saved": 1})), handed)) else { panic!("done") };
        assert_eq!(content, "保存しました");
        assert!(data.unwrap()["handed_files"].as_str().unwrap().contains("chat:file_a"));
        assert_eq!(with_handed_files(&chat.context, 1000, outcome(None, Vec::new())), outcome(None, Vec::new()), "no files: the answer as it was");
    }
}
