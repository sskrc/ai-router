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

    /// The same policy without what "always allow" remembers: full access stays
    /// (the operator's and the app's word for every row), each kind asks. For a
    /// read on a turn whose next step may go to another row than the one the key
    /// names (`TurnModels::may_move`, SE-33).
    pub fn without_always(&self) -> Self {
        Self { full_access: self.full_access, auto_kinds: HashSet::new() }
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

/// Whether a card hands what its call reads to the model when it runs: a read's
/// card on a row that confirms reads (`READ_TOOL_KIND`), or the card of an app's
/// tool that reads (`HostToolSpec::reads`). On a turn whose next step may go to
/// another row, "always allow" lets neither through
/// (`AgentLoop::approval_for_reads`, SE-33).
pub fn hands_on_a_read(pending: &Value) -> bool {
    match field_str(pending, "kind") {
        Some(READ_TOOL_KIND) => true,
        Some(HOST_TOOL_KIND) => pending.pointer("/arguments/reads").and_then(Value::as_bool).unwrap_or(false),
        _ => false,
    }
}

/// The kind of the card a web search becomes once the conversation has read
/// something (security-review-2026-10-07.md SC-51).
pub const WEB_SEARCH_KIND: &str = "web_search";

/// What a read whose result would wait for a click is told on a turn whose next
/// step may go to another row (`AgentLoop::rows_may_move`, SE-33): the click
/// could hand the result to no row, so the read is not made a card. The model
/// passes on what the operator can do.
pub const UNHELD_READ: &str = "この会話のモデルは、公開 API の行を含みうる AI-Router の束で、次にどの行が答えるかが決まっていません。確認しても読み取りの結果を渡せる行が無いので、読み取りは使えません。運用者が束の行を AI-Router のトークンの models に挙げる (答えた行にターンを固定できるようにする) か、接続の confirm_reads を切ると使えます。ユーザーにそう伝えてください。";

/// What "always allow" for an app's reading tool starts with: the rows that see
/// what it read come next, then the app and its key
/// (`HostEntry::pending_operation`).
pub const HOST_READ_KEY: &str = "host_read";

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
/// a task (its children read), an MCP tool, or a tool given one of the
/// conversation's files to work on (`ToolSpec::reads_args`).
pub fn tool_reads(index: &ToolIndex, name: &str, arguments: &Value) -> bool {
    reads_storage(index, name, arguments)
        || edits_storage(index, name)
        || matches!(index.class(name), Some(ToolClass::Delegate | ToolClass::HttpRequest))
        || name.starts_with("mcp__")
        || index.spec(name).is_some_and(|spec| spec.reads_args.iter().any(|key| !parse_source_values(arguments.get(*key)).is_empty()))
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

/// For a row whose reads wait for a click (`ModelRow::confirm_reads`,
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
    row: &CardRow,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(full: bool, kinds: &[&str]) -> ApprovalPolicy {
        ApprovalPolicy {
            full_access: full,
            auto_kinds: kinds.iter().map(|kind| kind.to_string()).collect(),
        }
    }

    #[test]
    fn full_access_runs_every_kind_and_always_runs_only_its_kind() {
        let full = policy(true, &[]);
        assert_eq!(full.auto_reason("delete_file"), Some("full_access"));
        assert_eq!(full.mode_label(), "full");

        let always = policy(false, &["edit_file_replace"]);
        assert_eq!(always.auto_reason("edit_file_replace"), Some("always"));
        assert_eq!(always.auto_reason(" edit_file_replace "), Some("always"));
        assert_eq!(always.auto_reason("delete_file"), None);
        assert_eq!(always.mode_label(), "ask");

        assert_eq!(policy(false, &[]).auto_reason("write_file"), None);
    }

    /// A job's fields and a download's files reach the event as the click
    /// path sends them, flat in the event as before the payload was split.
    #[test]
    fn outcome_fields_reach_the_tool_event() {
        let mut result = ToolResult::ok("image_upscale", "c1", 1, "x".into());
        result.payload = ToolPayload::Job(JobPayload { model_id: Some("x4".into()), ..Default::default() });
        lift_operation_outcome(
            &mut result,
            &json!({
                "jobs": [{"job_id": "u1", "kind": "upscale", "save_to_storage": false, "output_name": "a_x4.png"}],
                "sources": [{"path": "/a.png"}],
            }),
        );
        let event = result.into_event();
        assert_eq!(event["jobs"].as_array().map(Vec::len), Some(1));
        assert_eq!(event["job_id"], "u1");
        assert_eq!(event["save_to_storage"], false);
        assert_eq!(event["output_filename"], "a_x4.png");
        assert_eq!(event["model_id"], "x4", "the card's fields stay");
        assert_eq!(event["source_count"], 1);

        // A result with no payload keeps its fields (the payload is flattened).
        let plain = ToolResult::ok("search_rag", "c0", 1, "x".into()).into_event();
        assert_eq!((plain["tool"].as_str(), plain["content"].as_str()), (Some("search_rag"), Some("x")), "{plain}");

        let mut result = ToolResult::ok("yt_dlp_download", "c2", 1, "x".into());
        lift_operation_outcome(&mut result, &json!({"uploaded": [{"path": "/a.mp4"}]}));
        let event = result.into_event();
        assert_eq!(event["uploaded_count"], 1);
        assert!(event.get("jobs").is_none() && event.get("presented_files").is_none(), "{event}");

        // The files an MCP call put in the conversation are the call's line's.
        let mut result = ToolResult::ok("search", "c3", 1, "x".into());
        lift_operation_outcome(&mut result, &json!({"generated": [{"id": "f1", "name": "mcp-image-1.jpg", "kind": "image"}]}));
        let event = result.into_event();
        assert_eq!(event["generated"][0]["id"], "f1", "{event}");
        let mut result = ToolResult::ok("search", "c4", 1, "x".into());
        lift_operation_outcome(&mut result, &json!({"generated": []}));
        assert!(result.into_event().get("generated").is_none());
    }

    #[test]
    fn outcome_for_model_drops_ui_only_keys() {
        let trimmed = outcome_for_model(&json!({
            "status": "executed", "meta": {"x": 1}, "sources": [1], "raw": {}, "target": {"path": "/p"}
        }));
        assert!(trimmed.get("meta").is_none());
        assert!(trimmed.get("sources").is_none());
        assert!(trimmed.get("raw").is_none());
        assert_eq!(trimmed["target"]["path"], "/p");
    }

    #[test]
    fn outcome_for_model_hides_job_ids() {
        let trimmed = outcome_for_model(&json!({
            "status": "executed",
            "jobs": [{"job_id": "j1", "source": "/a.mov", "source_uuid": "u1", "target_format": "mp4"}],
        }));
        let job = &trimmed["jobs"][0];
        assert_eq!(job["source"], "/a.mov");
        assert!(job.get("job_id").is_none());
        assert!(job.get("source_uuid").is_none());
    }
}

#[cfg(test)]
mod read_confirmation_tests {
    use super::*;
    use crate::testing::{files_hosts, rows_of, test_chat_with_files as test_chat};

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall {
            id: format!("call-{name}"),
            name: name.to_string(),
            arguments,
        }
    }

    /// What `read_confirmation_card_seen_by` makes for a row that sees its result alone.
    fn read_confirmation_card(row: &CardRow, confirm: bool, call: &ToolCall, step: usize, selected_parent_path: &str, policy: &ApprovalPolicy, language: language::Language) -> Option<ToolResult> {
        read_confirmation_card_seen_by(&files_hosts().index(), row, &[row.id.as_str()], confirm, call, step, selected_parent_path, policy, language)
    }

    /// The card row of a row `id` whose connection confirms reads.
    fn card_row(id: &str, label: &str, confirm_reads: bool) -> CardRow {
        CardRow { id: id.to_string(), label: label.to_string(), confirm_reads, fixed: true }
    }

    fn state_with_row(confirm_reads: bool) -> ChatContext {
        let chat = test_chat();
        chat.settings.edit(|layer| layer.llm_rows = Some(rows_of(json!([{"service": "openai", "url": "http://127.0.0.1:9/v1", "model": "m", "id": "row", "confirm_reads": confirm_reads}]))));
        chat.context
    }

    /// SR-25: whether a read waits for a click is the connection's, and the
    /// turn's card names its row, as it runs on it (`TurnModels::card_row`).
    #[test]
    fn whether_a_read_waits_is_the_connections() {
        let state = state_with_row(true);
        let models = TurnModels::resolve(&state, Some("row")).unwrap();
        assert_eq!(models.card_row(), card_row("test/row", "row", true), "named by its name, never the API's name of the model");
        let state = state_with_row(false);
        assert!(!TurnModels::resolve(&state, Some("row")).unwrap().card_row().confirm_reads);
    }

    #[test]
    fn only_reads_become_cards_and_the_policy_still_applies() {
        let row = card_row("row", "m", true);
        let ask = ApprovalPolicy::default();
        let card = read_confirmation_card(&row, true, &call("read_file", json!({"target": "/a.txt"})), 3, "/", &ask, language::Language::Ja)
            .expect("a card");
        let pending = card.pending_operation.clone().unwrap();
        assert_eq!(pending["kind"], READ_TOOL_KIND);
        assert_eq!(pending["approval_key"], "read_tool:row:read_file");
        assert_eq!(pending["target"]["path"], "/a.txt");
        assert_eq!(pending["arguments"]["chat_model_id"], "row");
        assert_eq!(card.call_id, "call-read_file");
        for (name, arguments) in [
            ("grep_files", json!({"pattern": "secret"})),
            ("search_rag", json!({"query": "x"})),
            ("list_files", json!({"target": "/"})),
            ("run_code", json!({"code": "print(open('a.csv').read())", "input_files": ["/a.csv"]})),
        ] {
            assert!(read_confirmation_card(&row, true, &call(name, arguments), 1, "/", &ask, language::Language::Ja).is_some(), "{name}");
        }
        for (name, arguments) in [
            ("write_file", json!({"target": "/a.txt", "content": "x"})),
            ("run_code", json!({"code": "print(1)"})),
            ("web_search", json!({"query": "x"})),
        ] {
            assert!(read_confirmation_card(&row, true, &call(name, arguments), 1, "/", &ask, language::Language::Ja).is_none(), "{name}");
        }
        // The row's setting off: nothing to confirm.
        assert!(read_confirmation_card(&row, false, &call("read_file", json!({"target": "/a"})), 1, "/", &ask, language::Language::Ja).is_none());
        // Full access, and "always allow" for that one tool.
        let full = ApprovalPolicy { full_access: true, auto_kinds: HashSet::new() };
        assert!(read_confirmation_card(&row, true, &call("read_file", json!({"target": "/a"})), 1, "/", &full, language::Language::Ja).is_none());
        let always = ApprovalPolicy { full_access: false, auto_kinds: ["read_tool:row:read_file".to_string()].into() };
        assert!(read_confirmation_card(&row, true, &call("read_file", json!({"target": "/a"})), 1, "/", &always, language::Language::Ja).is_none());
        assert!(read_confirmation_card(&row, true, &call("grep_files", json!({"pattern": "a"})), 1, "/", &always, language::Language::Ja).is_some());
    }

    /// SE-33 (C2b): the cards that hand what was read to the model are a read's
    /// card and an app's reading tool's; the policy for them on a turn that may
    /// move keeps full access and forgets "always allow".
    #[test]
    fn a_card_that_hands_on_a_read_is_known_and_always_allow_can_be_set_aside() {
        assert!(hands_on_a_read(&json!({"kind": READ_TOOL_KIND})));
        assert!(hands_on_a_read(&json!({"kind": HOST_TOOL_KIND, "arguments": {"reads": true}})));
        for other in [json!({"kind": HOST_TOOL_KIND, "arguments": {"reads": false}}), json!({"kind": HOST_TOOL_KIND}), json!({"kind": WEB_SEARCH_KIND}), json!({"kind": "task_delegate"}), json!({})] {
            assert!(!hands_on_a_read(&other), "{other}");
        }
        let always = ApprovalPolicy { full_access: false, auto_kinds: ["read_tool:row:read_file".to_string()].into() };
        assert_eq!(always.without_always().auto_reason("read_tool:row:read_file"), None);
        let full = ApprovalPolicy { full_access: true, auto_kinds: ["k".to_string()].into() };
        assert_eq!(full.without_always().auto_reason("anything"), Some("full_access"));
    }

    /// SE-34: the handler takes its input files from `input_files`, `inputs`
    /// and `files`, so the card and the conversation's read flag have to
    /// answer for every one of them, not only the key the schema declares.
    #[test]
    fn run_code_inputs_under_any_alias_key_are_a_read() {
        let row = card_row("row", "m", true);
        let ask = ApprovalPolicy::default();
        for key in RUN_CODE_INPUT_KEYS {
            for value in [json!(["/a.csv"]), json!("/a.csv"), json!([{"path": "/a.csv"}])] {
                let arguments = json!({"code": "print(open('a.csv').read())", key: value});
                let card = read_confirmation_card(&row, true, &call("run_code", arguments.clone()), 1, "/", &ask, language::Language::Ja);
                assert!(card.is_some(), "{key}: {arguments}");
                assert!(tool_reads(&files_hosts().index(), "run_code", &arguments), "{key}: {arguments}");
            }
            // An empty list is no input, whatever the key.
            let none = json!({"code": "print(1)", key: []});
            assert!(read_confirmation_card(&row, true, &call("run_code", none.clone()), 1, "/", &ask, language::Language::Ja).is_none(), "{key}");
            assert!(!tool_reads(&files_hosts().index(), "run_code", &none), "{key}");
        }
    }

    /// SD-69, SD-73: a child's read card is the parent turn's, so it names the
    /// row the approved result goes to (the parent's) and pins the follow-up
    /// to it; "always allow" is keyed by the parent's row and the child's, so
    /// a click for one pair lets nothing through for another row, and the
    /// parent's own reads have a key of their own.
    #[test]
    fn a_childs_read_card_names_the_parents_row_and_is_keyed_by_the_rows() {
        let rows = [card_row("parent", "remote-model", true), card_row("child", "local-model", false), card_row("other", "other-model", true)];
        let (parent, child, other) = (&rows[0], &rows[1], &rows[2]);
        assert!(parent.confirm_reads && !child.confirm_reads && other.confirm_reads);
        let ask = ApprovalPolicy::default();
        let read = call("read_file", json!({"target": "/a.txt"}));
        let card = read_confirmation_card_seen_by(
            &files_hosts().index(),
            parent,
            &[parent.id.as_str(), child.id.as_str()],
            true,
            &read,
            1,
            "/",
            &ask,
            language::Language::En,
        )
        .expect("a card");
        // The approved read describes images in the turn's language.
        assert_eq!(card.pending_operation.as_ref().unwrap()["arguments"]["language"], "en");
        let pending = card.pending_operation.unwrap();
        assert!(pending["preview"]["summary"].as_str().unwrap().contains(&parent.label), "{pending}");
        assert!(!pending["preview"]["summary"].as_str().unwrap().contains(&child.label), "{pending}");
        assert_eq!(pending["arguments"]["chat_model_id"], "parent");
        assert_eq!(pending["approval_key"], "read_tool:child+parent:read_file");

        let allowed = ApprovalPolicy { full_access: false, auto_kinds: ["read_tool:child+parent:read_file".to_string()].into() };
        let card_for = |row: &CardRow, seen: &[&str], policy: &ApprovalPolicy| {
            read_confirmation_card_seen_by(&files_hosts().index(), row, seen, true, &read, 1, "/", policy, language::Language::Ja)
        };
        assert!(card_for(parent, &["parent", "child"], &allowed).is_none());
        // The same pair named the other way round is the same key.
        assert!(card_for(parent, &["child", "parent"], &allowed).is_none());
        // Another parent row, another child, the parent alone, or the old key.
        assert!(card_for(other, &["other", "child"], &allowed).is_some());
        assert!(card_for(parent, &["parent", "other"], &allowed).is_some());
        assert!(card_for(parent, &["parent"], &allowed).is_some());
        let old = ApprovalPolicy { full_access: false, auto_kinds: ["read_tool:read_file".to_string()].into() };
        assert!(card_for(parent, &["parent", "child"], &old).is_some());
    }

    /// The conversation's step (`AgentLoop::route`) on `state`'s row "row".
    async fn conversation_route(state: &ChatContext, call: &ToolCall, policy: &ApprovalPolicy) -> ToolResult {
        let models = TurnModels::resolve(state, Some("row")).unwrap();
        let tools = ToolSet::for_turn_with(state, Some(&models), &files_hosts()).await;
        let (tx, _rx) = mpsc::channel(16);
        let ctx = ChatSessionState { confirm_reads: models.row().confirm_reads, ..Default::default() };
        let mut agent = AgentLoop::new(state, 1000, &models, policy, None, "/", tools, &tx, AgentRole::Conversation, 0, Vec::new(), ctx).with_hosts(files_hosts());
        agent.route(call, 1, "signature").await.unwrap()
    }

    /// The conversation's step hands back the card instead of reading, and
    /// the approved card reads and passes the result on.
    #[tokio::test]
    async fn the_parent_loop_reads_only_after_the_click() {
        let state = state_with_row(true);
        let ask = ApprovalPolicy::default();
        let list = call("list_files", json!({"target": "/"}));
        let result = conversation_route(&state, &list, &ask).await;
        let pending = result.pending_operation.clone().expect("a card, not a listing");
        assert_ne!(result.content, "list_files の結果", "a card, not a listing");
        let (_, still_pending) = settle_pending_result(&state, 1000, &ask, None, result).await;
        assert!(still_pending.is_some(), "ask leaves it for the user");

        let outcome = execute_pending_operation(&state, 1000, &pending).await.unwrap();
        assert_eq!(outcome["action"], READ_TOOL_KIND);
        assert!(outcome["context"].as_str().unwrap_or("").contains("list_files の結果"), "{outcome}");

        // A connection that does not confirm reads reads at once.
        let local = state_with_row(false);
        let result = conversation_route(&local, &list, &ask).await;
        assert!(result.pending_operation.is_none());
    }
}

#[cfg(test)]
mod stopped_card_tests {
    use super::*;
    use crate::testing::{test_chat, AllUp};

    /// CS1: a card run at once under full access is held to the turn's
    /// stop: it does not start after it, and the result is the stop, not a
    /// failure of the operation.
    #[tokio::test]
    async fn an_automatic_run_ends_with_the_turn() {
        // A deployment with a web search (the machine says where it is).
        let deployment = FixedDeployment { search: SearchConfig { enabled: true, url: "http://127.0.0.1:1".to_string(), ..SearchConfig::default() }, ..FixedDeployment::default() };
        let state = ChatContext { chat: Arc::new(ChatState::new(Arc::new(deployment.clone()))), liveness: Arc::new(AllUp { deployment }), ..test_chat().context };
        let pending = pending_operation(
            WEB_SEARCH_KIND,
            json!({"tool": "web_search", "arguments": {"query": "x"}}),
            "x".to_string(),
            "web_search".to_string(),
            "summary".to_string(),
            "",
        );
        let result = ToolResult::pending("web_search", "call-1", 1, "waiting".to_string(), pending);
        let everything = ApprovalPolicy { full_access: true, auto_kinds: Default::default() };
        let stop = tokio_util::sync::CancellationToken::new();
        stop.cancel();
        let (settled, still_pending) =
            run_turn_stoppable(stop, settle_pending_result(&state, 1000, &everything, None, result)).await;
        assert!(still_pending.is_none());
        assert_eq!(settled.error.as_deref(), Some(STOPPED_TOOL_ERROR), "{settled:?}");
    }
}

#[cfg(test)]
mod web_search_card_tests {
    use super::*;
    use crate::testing::files_hosts;

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall {
            id: format!("call-{name}"),
            name: name.to_string(),
            arguments,
        }
    }

    fn policy(full_access: bool, auto: &[&str]) -> ApprovalPolicy {
        ApprovalPolicy {
            full_access,
            auto_kinds: auto.iter().map(|kind| kind.to_string()).collect(),
        }
    }

    /// SC-51: before anything is read a search runs; after, it is a card
    /// that shows the query, unless the user gave full access or always
    /// allows searches. Reads, tasks and MCP tools count; a search does not.
    #[test]
    fn a_search_after_a_read_waits_for_the_user() {
        let search = call("web_search", json!({"query": "社外秘 売上 2026"}));
        let ask = policy(false, &[]);
        let rows = ["row"];
        assert!(web_search_confirmation_card(&search, 1, false, &rows, &ask).is_none());
        let card = web_search_confirmation_card(&search, 1, true, &rows, &ask).unwrap();
        let pending = card.pending_operation.unwrap();
        assert_eq!(pending["kind"], WEB_SEARCH_KIND);
        assert!(pending["preview"]["arguments"].as_str().unwrap().contains("社外秘 売上 2026"));
        assert_eq!(approval_key(&pending), "web_search:row");
        assert!(web_search_confirmation_card(&search, 1, true, &rows, &policy(true, &[])).is_none());
        assert!(web_search_confirmation_card(&search, 1, true, &rows, &policy(false, &["web_search:row"])).is_none());
        // Another row, or the bare kind an old page sends, is not allowed.
        assert!(web_search_confirmation_card(&search, 1, true, &["other"], &policy(false, &["web_search:row"])).is_some());
        assert!(web_search_confirmation_card(&search, 1, true, &rows, &policy(false, &[WEB_SEARCH_KIND])).is_some());
        assert!(web_search_confirmation_card(&call("read_file", json!({})), 1, true, &rows, &ask).is_none());

        for (name, reads) in [
            ("read_file", true),
            ("search_rag", true),
            ("task", true),
            ("edit_file_lines", true),
            ("edit_file_replace", true),
            ("write_file", true),
            ("delete_file", false),
            ("mcp__mail__list", true),
            ("web_search", false),
            // An MCP server named "searxng" is an MCP server like any other.
            ("mcp__searxng__web_search", true),
            ("todo_write", false),
        ] {
            assert_eq!(tool_reads(&files_hosts().index(), name, &json!({})), reads, "{name}");
        }
    }
}

#[cfg(test)]
mod reads_args_tests {
    use super::*;

    /// A tool of an app's own given one of the conversation's files to work on
    /// (`ToolSpec::reads_args`) reads it, as `run_code` with its inputs does: the
    /// call counts as a read (SC-51), but not a call that names none, and it is no
    /// read of the user's storage that waits for a click on a row that confirms
    /// reads (what the model gets is a new file, not the file's content).
    #[test]
    fn a_tool_given_a_file_reads_it() {
        let convert = ToolSpec { reads_args: &["target"], ..row("convert_it", ai_host_contract::tool_policy::ToolProvider::Media, ToolClass::Bookkeeping, Switch::ALWAYS, |_| tool_def("convert_it", "d", json!({"type": "object", "properties": {}})), Detail::Args(&[]), Sources::Dropped) };
        let index = ToolIndex::new(vec![convert]);
        assert!(tool_reads(&index, "convert_it", &json!({"target": "chat:file_a"})));
        assert!(tool_reads(&index, "convert_it", &json!({"target": ["chat:file_a"]})));
        for none in [json!({}), json!({"target": ""}), json!({"target": "  "}), json!({"format": "flac"})] {
            assert!(!tool_reads(&index, "convert_it", &none), "{none}");
        }
        assert!(!reads_storage(&index, "convert_it", &json!({"target": "chat:file_a"})), "no read card");
    }
}
