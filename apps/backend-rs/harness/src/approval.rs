//! Which destructive tool calls run without the user's click
//! (chat-agent-upgrade-2026-09-20.md).
//!
//! A tool that changes files hands back a `pending_operation` instead of
//! acting. The turn used to end there every time: the user clicked, the
//! frontend ran the operation through `/ai/operations/execute` and opened a
//! new turn to tell the model. With the composer in "full access" (or after
//! "always allow" for that kind) the same operation runs here, inside the
//! turn, through the same `execute_pending_operation`, so the SHA-256 check,
//! the backups and the read-before-edit rule all still apply. Only the click
//! is skipped, and only while the admin leaves `ai_chat_full_access_enabled`
//! on.

use super::*;

#[derive(Debug, Clone, Default)]
pub struct ApprovalPolicy {
    /// The composer's "full access" chip, and the admin still allows it.
    pub full_access: bool,
    /// Kinds the user answered "always allow" for in this browser session.
    pub auto_kinds: HashSet<String>,
}

impl ApprovalPolicy {
    /// The policy a turn asks for (`permission_mode`: `ask` or `full`, and the
    /// kinds the user answered "always allow" for), held to what the admin allows.
    pub fn asked_for(state: &ChatContext, permission_mode: Option<&str>, auto_approve_kinds: &[String]) -> Self {
        let wants_full = permission_mode.map(|mode| mode.trim().eq_ignore_ascii_case("full")).unwrap_or(false);
        Self {
            full_access: wants_full && state.settings.current().ai_chat_full_access_enabled,
            auto_kinds: auto_approve_kinds
                .iter()
                .map(|kind| kind.trim().to_string())
                .filter(|kind| !kind.is_empty())
                .collect(),
        }
    }

    /// Why `kind` may run now, or `None` to ask the user.
    pub fn auto_reason(&self, kind: &str) -> Option<&'static str> {
        if self.full_access {
            Some("full_access")
        } else if self.auto_kinds.contains(kind.trim()) {
            Some("always")
        } else {
            None
        }
    }

    pub fn mode_label(&self) -> &'static str {
        if self.full_access {
            "full"
        } else {
            "ask"
        }
    }
}

/// What "always allow" is remembered by for a card: its `approval_key` when
/// it has one (an MCP call: `mcp_call:<server>/<tool>`), else its kind
/// (security-review-2026-10-06.md SR-66). A bare `mcp_call` is never a key:
/// it would let one click allow every tool of every MCP server.
pub fn approval_key(pending: &Value) -> String {
    if let Some(key) = field_str(pending, "approval_key").map(str::trim).filter(|key| !key.is_empty()) {
        return key.to_string();
    }
    match field_str(pending, "kind").unwrap_or("").trim() {
        "mcp_call" => String::new(),
        kind => kind.to_string(),
    }
}

/// Runs the pending operation carried by `result` when the policy allows it
/// and folds the outcome into the result, so the model sees an ordinary
/// executed tool result. Otherwise hands the pending operation back for the
/// ask path (register, tell the user, end the turn).
pub async fn settle_pending_result(
    state: &ChatContext,
    uid: u32,
    policy: &ApprovalPolicy,
    // The message the card's call belongs to: what the card makes in the
    // conversation goes under it.
    file_to: Option<&FileTo>,
    mut result: ToolResult,
) -> (ToolResult, Option<Value>) {
    let Some(pending) = result.pending_operation.clone() else {
        return (result, None);
    };
    // A question is the user's to answer, whatever the policy.
    if is_question(&pending) {
        return (result, Some(pending));
    }
    let key = approval_key(&pending);
    let Some(reason) = policy.auto_reason(&key) else {
        return (result, Some(pending));
    };
    match execute_pending_operation_in(state, uid, &pending, file_to).await {
        Ok(outcome) => {
            result.pending_operation = None;
            result.auto_approved = Some(reason.to_string());
            lift_operation_outcome(&mut result, &outcome);
            let summary = outcome
                .get("context")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    serde_json::to_string(&outcome_for_model(&outcome))
                        .unwrap_or_else(|_| "{}".to_string())
                });
            result.content = format!(
                "{}\n[executed without confirmation: {reason}] {}",
                result.content,
                trim_text(&summary, 4_000)
            );
            result.operation_result = Some(outcome);
            (result, None)
        }
        Err(error) => {
            // A stop is not a failure of the operation: the turn ends at it.
            let message = if turn_stopped() { error.message.clone() } else { format!("操作を確認なしで実行しましたが失敗しました: {error}") };
            let mut failed = ToolResult::err(&result.tool, &result.call_id, result.step, message);
            failed.auto_approved = Some(reason.to_string());
            (failed, None)
        }
    }
}

/// The kind of the card a read tool becomes on a row with `confirm_reads`
/// (security-review-fixes-2026-10-06.md SR-25).
pub const READ_TOOL_KIND: &str = "read_tool";

/// The kind of the card a web search becomes once the conversation has read
/// something (security-review-2026-10-07.md SC-51).
pub const WEB_SEARCH_KIND: &str = "web_search";

/// What "always allow" is remembered by for a card that hands a result to a
/// model row: the kind and the rows that see the result, so a click for one
/// row (the one the card named) lets nothing through for another
/// (security-review-fixes-2026-10-10.md SD-73). The rows are a parent's and, for
/// a child's card, the child's too: the result reaches both. `tool` is the
/// tool of a read, which is a key of its own as before.
pub fn row_approval_key(kind: &str, rows: &[&str], tool: Option<&str>) -> String {
    let mut ids: Vec<&str> = rows.iter().copied().filter(|id| !id.is_empty()).collect();
    ids.sort_unstable();
    ids.dedup();
    let rows = ids.join("+");
    match tool {
        Some(tool) => format!("{kind}:{rows}:{tool}"),
        None => format!("{kind}:{rows}"),
    }
}

pub fn is_web_search(name: &str) -> bool {
    Tool::named(name) == Some(Tool::WebSearch)
}

/// The tools that change a file. A miss of theirs can hold the file's text
/// (what `EditError` keeps from a row whose reads wait for a click is shown
/// whole on the others), so a call of one counts as a read for the flag
/// that makes a web search a card (security-review-2026-10-10.md SD-67).
pub fn edits_storage(index: &ToolIndex, name: &str) -> bool {
    index.class(name) == Some(ToolClass::EditText)
}

/// Whether a call of `name` brings what the user can see into the
/// conversation: a read tool, an edit tool (whose miss can quote the file),
/// a task (its children read), or an MCP tool.
pub fn tool_reads(index: &ToolIndex, name: &str, arguments: &Value) -> bool {
    reads_storage(index, name, arguments)
        || edits_storage(index, name)
        || matches!(index.class(name), Some(ToolClass::Delegate | ToolClass::HttpRequest))
        || name.starts_with("mcp__")
}

/// For a conversation that has read files, search results or MCP results,
/// the card a web search becomes, unless the policy runs it now. The query
/// goes to the search engines SearXNG asks, and a prompt injection in what
/// was read could put that into it with no click (SC-51). Before anything
/// is read, the query holds only what the user wrote, and searches run.
pub fn web_search_confirmation_card(
    call: &ToolCall,
    step: usize,
    has_read: bool,
    rows: &[&str],
    policy: &ApprovalPolicy,
) -> Option<ToolResult> {
    let key = row_approval_key(WEB_SEARCH_KIND, rows, None);
    if !has_read || !is_web_search(&call.name) || policy.auto_reason(&key).is_some() {
        return None;
    }
    let query = field_str(&call.arguments, "query").map(|text| trim_text(text, 512)).unwrap_or_default();
    let summary = format!("検索語を外部の検索エンジンへ送ります: {query}");
    let mut pending = pending_operation(
        WEB_SEARCH_KIND,
        json!({"tool": call.name, "arguments": call.arguments}),
        query,
        call.name.clone(),
        summary.clone(),
        "この会話はファイルや検索の結果を読んでいます。検索語にその中身が入っていないか確かめてください。頼んでいない検索なら却下してください。",
    );
    if let Some(obj) = pending.as_object_mut() {
        obj.insert("approval_key".to_string(), Value::String(key));
    }
    if let Some(preview) = pending.get_mut("preview").and_then(Value::as_object_mut) {
        preview.insert(
            "arguments".to_string(),
            Value::String(serde_json::to_string_pretty(&call.arguments).unwrap_or_else(|_| "{}".to_string())),
        );
    }
    Some(ToolResult::pending(
        &call.name,
        &call.id,
        step,
        format!("{summary} ユーザーの確認待ちです。確認されると、結果が次のメッセージで届きます。"),
        pending,
    ))
}

/// Runs an approved web search card; the results reach the model as the
/// card's follow-up, as an approved read's do.
pub async fn execute_web_search_operation(state: &ChatContext, operation: &Value) -> Result<Value, String> {
    let args = operation.get("arguments").unwrap_or(&Value::Null);
    let arguments = args.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let id = field_str(operation, "operation_id").unwrap_or("approved-search");
    let result = run_web_search(state, &arguments, id, 0, None).await?;
    if let Some(error) = result.error.clone() {
        return Err(error);
    }
    Ok(json!({
        "status": "executed",
        "action": WEB_SEARCH_KIND,
        "context": trim_text(&result.content, READ_RESULT_CHARS),
        "sources": result.sources,
    }))
}

/// What an approved read hands the model through the card's follow-up: the
/// read tools' own cap (`DEFAULT_MAX_READ_CHARS`).
pub const READ_RESULT_CHARS: usize = DEFAULT_MAX_READ_CHARS;

/// Tools whose result carries what is in the user's storage. `run_code` is
/// one when it is given input files, under any of the keys the handler takes
/// them from (`RUN_CODE_INPUT_KEYS`).
/// Whether a call reads what the user can see: a read tool, or `run_code`
/// with files to read (the classes of the table, `Tool::spec`).
pub fn reads_storage(index: &ToolIndex, name: &str, arguments: &Value) -> bool {
    match index.class(name) {
        Some(ToolClass::Read) => true,
        Some(ToolClass::Code) => run_code_reads_inputs(arguments),
        _ => false,
    }
}

/// For a row whose reads wait for a click (`LlmModel::confirm_reads`,
/// security-review-fixes-2026-10-06.md SR-25), the card that stands in for a
/// read tool's call, unless the policy runs it now (full access, or "always
/// allow" for that tool). `None`: dispatch the call as usual.
///
/// The model's row sees everything a read returns. When that row sits on
/// another node, a node taken over could answer every turn with reads and
/// carry off whatever the user can see; the card makes each read the user's
/// decision.
///
/// `seen_by` are the rows that see the result (a child's and its parent's). `row`
/// is the one the approved result is handed to, the conversation's: the
/// card names it, and the follow-up goes to it. A child's read is a card on
/// the parent's turn, so a child on this machine under a parent on another
/// node names the parent's row, not its own (SD-69). `seen_by` are the ids
/// that key "always allow": the child's too, since without the card the
/// child's own model reads the result (SD-73).
pub fn read_confirmation_card_seen_by(
    index: &ToolIndex,
    row: &rag_core::config::LlmModel,
    seen_by: &[&str],
    confirm: bool,
    call: &ToolCall,
    step: usize,
    selected_parent_path: &str,
    policy: &ApprovalPolicy,
    language: super::language::Language,
) -> Option<ToolResult> {
    if !confirm || !reads_storage(index, &call.name, &call.arguments) {
        return None;
    }
    let key = row_approval_key(READ_TOOL_KIND, seen_by, Some(&call.name));
    if policy.auto_reason(&key).is_some() {
        return None;
    }
    let target = field_str_any(&call.arguments, &["target", "path", "query", "pattern", "code"])
        .map(|text| trim_text(text, 200))
        .unwrap_or_default();
    let summary = if target.is_empty() {
        format!("{} の結果をモデル ({}) に渡します。", call.name, row.label)
    } else {
        format!("{} の結果をモデル ({}) に渡します: {target}", call.name, row.label)
    };
    let mut pending = pending_operation(
        READ_TOOL_KIND,
        json!({
            "tool": call.name,
            "arguments": call.arguments,
            "chat_model_id": row.id,
            "selected_parent_path": selected_parent_path,
            "language": language.tag(),
        }),
        target.clone(),
        call.name.clone(),
        summary.clone(),
        if row.confirm_reads {
            "このモデルの行は、ファイルを読んだ結果を渡す前に確かめる設定です (別のノードのモデル)。頼んでいない読み取りなら却下してください。"
        } else {
            "サブエージェントの行は、ファイルを読んだ結果を渡す前に確かめる設定です (別のノードのモデル)。確認すると結果は、この会話のモデルに渡ります。頼んでいない読み取りなら却下してください。"
        },
    );
    if let Some(obj) = pending.as_object_mut() {
        obj.insert("approval_key".to_string(), Value::String(key));
        if let Some(preview) = obj.get_mut("preview").and_then(Value::as_object_mut) {
            preview.insert(
                "arguments".to_string(),
                Value::String(
                    serde_json::to_string_pretty(&call.arguments).unwrap_or_else(|_| "{}".to_string()),
                ),
            );
        }
    }
    Some(ToolResult::pending(
        &call.name,
        &call.id,
        step,
        format!("{summary} ユーザーの確認待ちです。確認されると、結果が次のメッセージで届きます。"),
        pending,
    ))
}

/// Runs an approved read card. The result reaches the model as the card's
/// follow-up, in `context`. Pictures do not travel that way: the model is
/// told so.
pub async fn execute_read_tool_operation(
    state: &ChatContext,
    uid: u32,
    operation: &Value,
) -> Result<Value, ToolError> {
    let args = operation.get("arguments").unwrap_or(&Value::Null);
    let tool = field_str(args, "tool").unwrap_or("").to_string();
    let arguments = args.get("arguments").cloned().unwrap_or_else(|| json!({}));
    if !reads_storage(&state.own.index(), &tool, &arguments) {
        return Err(ToolError::final_error(format!("unsupported operation kind: {READ_TOOL_KIND} ({tool})")));
    }
    let call = ToolCall {
        id: field_str(operation, "operation_id").unwrap_or("approved-read").to_string(),
        name: tool.clone(),
        arguments,
    };
    let models = TurnModels::resolve(state, field_str(args, "chat_model_id"))?;
    let result = dispatch_tool(
        state,
        uid,
        &call,
        0,
        field_str(args, "selected_parent_path").unwrap_or("/"),
        &models,
        None,
        field_str(args, "language")
            .and_then(super::language::Language::from_tag)
            .unwrap_or_default(),
    )
    .await?;
    if let Some(error) = result.error.clone() {
        return Err(error.into());
    }
    let mut context = trim_text(&result.content, READ_RESULT_CHARS);
    if result.content.chars().count() > READ_RESULT_CHARS {
        context.push_str(&format!(
            "\n(結果が長いので先頭の {READ_RESULT_CHARS} 文字だけを渡しました。続きは範囲を絞って読み直してください)"
        ));
    }
    if !result.images.is_empty() {
        context.push_str(&format!(
            "\n(画像 {} 枚は、確認待ちの経路ではモデルに渡せません)",
            result.images.len()
        ));
    }
    if result.pending_operation.is_some() {
        context.push_str("\n(この呼び出しが作った確認待ちの操作は、ここでは実行していません。必要ならもう一度依頼してください)");
    }
    Ok(json!({
        "status": "executed",
        "action": READ_TOOL_KIND,
        "tool": tool,
        "context": context,
        "sources": result.sources,
    }))
}

/// The outcome as the model sees it: without the UI-only parts (`meta`
/// repeats `operation_result`, `sources` are for the panel) and through the
/// same projection as every tool result, so a job's ids do not reach it.
pub fn outcome_for_model(outcome: &Value) -> Value {
    let trimmed = match outcome {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| !matches!(key.as_str(), "meta" | "sources" | "raw"))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ),
        other => other.clone(),
    };
    ai_visible_value(&trimmed, 0)
}

/// Copies the job / upload fields the frontend reads off a tool event, so an
/// auto-executed ffmpeg / yt-dlp / upscale operation registers its jobs the
/// same way the click path does.
pub fn lift_operation_outcome(result: &mut ToolResult, outcome: &Value) {
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_string);
    if let Some(jobs) = outcome.get("jobs").and_then(Value::as_array) {
        // The card's fields (the source, the model), and the jobs started.
        let mut job = match std::mem::take(&mut result.payload) {
            ToolPayload::Job(job) => job,
            _ => JobPayload::default(),
        };
        job.jobs = jobs.clone();
        // The first job's id, which the trace's card follows (an upscale's
        // progress).
        if let Some(first) = jobs.first() {
            job.job_id = text(first.get("job_id")).or(job.job_id.take());
            job.output_filename = text(first.get("output_name")).or(job.output_filename.take());
            job.save_to_storage = first.get("save_to_storage").and_then(Value::as_bool).or(job.save_to_storage);
        }
        result.payload = ToolPayload::Job(job);
    }
    let uploaded = outcome.get("uploaded").and_then(Value::as_array);
    let count = outcome.get("uploaded_count").and_then(Value::as_u64).map(|count| count as usize);
    if uploaded.is_some() || count.is_some() {
        let uploaded = uploaded.cloned().unwrap_or_default();
        result.payload = ToolPayload::Uploads(UploadsPayload { uploaded_count: count.unwrap_or(uploaded.len()), uploaded });
    }
    if let Some(sources) = outcome.get("sources").and_then(Value::as_array) {
        result.sources = sources.clone();
        result.source_count = Some(sources.len());
    }
    // The files an MCP call put in the conversation: the call's line shows them.
    if let Some(generated) = outcome.get("generated").and_then(Value::as_array).filter(|list| !list.is_empty()) {
        result.payload = ToolPayload::Generated(GeneratedPayload { generated: generated.clone() });
    }
}
