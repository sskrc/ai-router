//! What the loop does around a step and a result that is not the model's call
//! or a tool's own work: taking a draft back, closing the stream, what the
//! screen is shown of a tool's result, how a call is told on its card, and
//! the nudges that tell the model to carry on.

use super::*;

/// What a tool that was running when the user stopped the turn reports.
pub const STOPPED_TOOL_ERROR: &str = "stopped by the user";

/// Step `step`'s `draft_token`s were not the answer after all: the client
/// takes them back out of the answer and files the text in the trace, where
/// a reload finds it too (ai-chat-answer-streaming-2026-09-28.md).
/// `discarded` names the reprompt that threw a finished-looking reply away.
/// Blank text only takes the draft back.
pub async fn take_back_draft(
    tx: &mpsc::Sender<Value>,
    ctx: &mut ChatSessionState,
    step: usize,
    content: &str,
    discarded: Option<&str>,
) {
    let event = LoopEvent::AssistantText { content: content.to_string(), step, discarded: discarded.map(str::to_string) }.into_value();
    if !content.trim().is_empty() {
        ctx.tool_trace.push(event.clone());
    }
    let _ = tx.send(event).await;
}

/// The turn's closing event: what the answer cites and shows, and how full
/// the context is. The model's raw outputs and the whole trace went out
/// here for a "details" panel, which is gone
/// (chat-media-output-and-noise-2026-10-28.md).
pub async fn send_metadata_and_done(tx: &mpsc::Sender<Value>, ctx: &ChatSessionState) {
    let metadata = LoopEvent::Metadata {
        phase: "final".to_string(),
        sources: ctx.sources.clone(),
        presented_files: ctx.presented_files.clone(),
        context_usage: ctx.context_usage.map(UsageReading::from),
    };
    let _ = tx.send(metadata.into_value()).await;
    let _ = tx.send(LoopEvent::Done.into_value()).await;
}

/// Whether a result's sources are sources of the answer (`ToolSpec::sources`).
pub fn should_merge_sources(index: &ToolIndex, tool_name: &str) -> bool {
    index.spec(tool_name).is_some_and(|spec| spec.sources != Sources::Dropped)
}

/// Whether a result's sources go out with its event.
pub fn should_send_sources(index: &ToolIndex, tool_name: &str) -> bool {
    index.spec(tool_name).is_some_and(|spec| spec.sources == Sources::Kept)
}

pub fn event_result_for_user(index: &ToolIndex, tool_name: &str, mut result: ToolResult) -> ToolResult {
    let status_text = if result.error.is_some() {
        "Tool execution failed."
    } else {
        "Tool execution completed. The result was returned to the AI."
    };
    let default_summary = if is_web_search(tool_name) {
        trim_text(&web_search_result_for_user(&result.content), 700)
    } else {
        trim_text(&result.content, 900)
    };
    if result.summary.is_none() && !default_summary.is_empty() {
        result.summary = Some(default_summary);
    }
    if is_outside_tool_event(tool_name) {
        let summary = if is_web_search(tool_name) {
            trim_text(&web_search_result_for_user(&result.content), 700)
        } else {
            trim_text(&result.content, 700)
        };
        if result.summary.is_none() && !summary.is_empty() {
            result.summary = Some(summary.clone());
        }
        result.content = result
            .summary
            .clone()
            .unwrap_or_else(|| status_text.to_string());
        if result.auto_approved.is_none() {
            result.operation_result = None;
        }
        result.raw = None;
    } else if !index.spec(tool_name).is_some_and(|spec| spec.shown_whole) {
        let summary = trim_text(&result.content, 900);
        if result.summary.is_none() && !summary.is_empty() {
            result.summary = Some(summary);
        }
        result.content = result
            .summary
            .clone()
            .unwrap_or_else(|| status_text.to_string());
        result.images.clear();
        if result.auto_approved.is_none() {
            result.operation_result = None;
        }
        result.raw = None;
    }
    if !should_send_sources(index, tool_name) {
        result.sources.clear();
        result.source_count = None;
    }
    result
}

/// A tool whose result comes from outside (the web search, an MCP
/// server): the user is shown its summary.
pub fn is_outside_tool_event(tool_name: &str) -> bool {
    is_web_search(tool_name) || tool_name.starts_with("mcp__")
}

/// The line next to a running call: the tool's own (`Detail::Own`), or the
/// arguments its row shows; anything else as compact JSON.
pub fn tool_call_detail(index: &ToolIndex, tool_name: &str, arguments: &Value) -> String {
    match index.spec(tool_name).map(|spec| spec.detail) {
        Some(Detail::Own(detail)) => return detail(arguments),
        Some(Detail::Args(keys)) => {
            if let Some(detail) = shown_arguments(keys, arguments) {
                return detail;
            }
        }
        None => {}
    }
    let compact = ai_visible_arguments(arguments);
    trim_text(
        &serde_json::to_string(&compact).unwrap_or_else(|_| "{}".to_string()),
        500,
    )
}

/// The one line worth showing next to `run_code` while it runs.
///
/// The generic path would paste the first 200 characters of a multi-line
/// script into a single-line slot. The panel shows the whole source in its
/// own block once the result lands, so all this needs to say is what the
/// script starts with and which files went in.
pub fn run_code_call_detail(arguments: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(code) = field_str_any(arguments, &["code", "source", "script", "python"]) {
        if let Some(line) = code
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with('#'))
        {
            parts.push(trim_text(line, 120));
        }
    }
    let inputs = run_code_input_paths(arguments);
    if !inputs.is_empty() {
        parts.push(format!("input: {}", trim_text(&inputs.join(", "), 160)));
    }
    if as_bool(arguments.get("save_outputs")).unwrap_or(false) {
        parts.push("save_outputs".to_string());
    }
    parts.join(" / ")
}

pub fn shown_arguments(keys: &[&str], arguments: &Value) -> Option<String> {
    let parts = keys
        .iter()
        .filter_map(|key| {
            arguments.get(*key).and_then(|value| {
                if value.is_null() {
                    None
                } else {
                    Some(format!("{key}: {}", display_argument_value(value, 180)))
                }
            })
        })
        .collect::<Vec<_>>();
    if parts.is_empty() {
        None
    } else {
        Some(trim_text(&parts.join(" / "), 500))
    }
}

pub fn display_argument_value(value: &Value, limit: usize) -> String {
    match value {
        Value::String(text) => trim_text(text, limit),
        Value::Array(items) => {
            let values = items
                .iter()
                .take(5)
                .map(|item| display_argument_value(item, 80))
                .collect::<Vec<_>>();
            let suffix = if items.len() > 5 { ", ..." } else { "" };
            format!("[{}{}]", values.join(", "), suffix)
        }
        Value::Object(_) => trim_text(
            &serde_json::to_string(&ai_visible_argument_value(value))
                .unwrap_or_else(|_| "{}".to_string()),
            limit,
        ),
        other => trim_text(&other.to_string(), limit),
    }
}

pub fn ai_visible_arguments(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map.iter() {
                let key_lower = key.to_ascii_lowercase();
                if key_lower.contains("token")
                    || key_lower.contains("secret")
                    || key_lower.contains("password")
                    || key_lower.contains("authorization")
                    || key_lower.contains("cookie")
                    || key_lower.contains("api_key")
                {
                    continue;
                }
                out.insert(key.clone(), ai_visible_argument_value(item));
            }
            Value::Object(out)
        }
        other => ai_visible_argument_value(other),
    }
}

pub fn ai_visible_argument_value(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(trim_text(text, 240)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .take(10)
                .map(ai_visible_argument_value)
                .collect(),
        ),
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map.iter().take(20) {
                out.insert(key.clone(), ai_visible_argument_value(item));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

pub fn web_search_result_for_user(content: &str) -> String {
    let mut lines = Vec::new();
    let mut skipping_header = true;
    for line in content.lines() {
        let trimmed = line.trim();
        if skipping_header
            && (trimmed.is_empty()
                || trimmed.starts_with("Query:")
                || trimmed.starts_with("Search URL:")
                || trimmed.starts_with("Categories:")
                || trimmed.starts_with("Language:")
                || trimmed.starts_with("Time range:")
                || trimmed.starts_with("Safesearch:"))
        {
            continue;
        }
        skipping_header = false;
        lines.push(line);
    }
    let result = lines.join("\n").trim().to_string();
    if result.is_empty() {
        content.trim().to_string()
    } else {
        result
    }
}

pub fn retryable_tool_error_reprompt(ctx: &ChatSessionState) -> Value {
    let last_failed = ctx
        .failed_calls
        .last()
        .cloned()
        .unwrap_or_else(|| json!({}));
    json!({
        "role": "user",
        "content": format!(
            "前回の Tool 実行結果には retryable な error が含まれています。\n\
             Tool 結果の error / hint / recommended_retry / workflow_state を読み、別 Tool または別引数で解決できる場合は次の Tool Call を返してください。\n\
             同じ Tool を同じ引数で繰り返してはいけません。\n\
             まだユーザー依頼が完了していないのに、用件を聞き返すだけの最終回答で終了してはいけません。\n\
             どうしても続行不能な場合だけ、その理由と必要な追加情報を最終回答してください。\n\
             {}\n\
             failed_call:\n{}",
            ctx.language.reply_instruction(),
            serde_json::to_string_pretty(&last_failed).unwrap_or_else(|_| "{}".to_string())
        )
    })
}

/// The nudges are instructions to the model, written once in Japanese like
/// the rest of the prompt; only the language of the answer they ask for
/// follows the turn. This one used to ask for the final answer "in
/// Japanese" whatever the user's language (AR-35).
pub fn generic_tool_result_reprompt(language: language::Language) -> Value {
    json!({
        "role": "user",
        "content": format!(
            "直前の Tool 実行結果は既に会話に含まれています。元のユーザー依頼と Tool 結果を読み、必要なら次の Tool Call を返してください。完了できる場合は、用件を聞き返すのではなく、Tool 結果に基づいて最終回答してください。{}",
            language.reply_instruction()
        ),
    })
}

pub fn is_generic_help_reply(content: &str) -> bool {
    let text = normalize_whitespace(content).to_ascii_lowercase();
    if text.is_empty() {
        return false;
    }
    text.contains("どのようなお手伝い")
        || text.contains("何か知りたいこと")
        || text.contains("お気軽にお申し付け")
        || text.contains("ご要望をお聞かせ")
        || text.contains("how can i help")
        || text.contains("what would you like")
}

#[cfg(test)]
mod reply_language_tests {
    use super::*;

    /// AR-35: in an English turn, no nudge asks for the answer in Japanese,
    /// and each one carries the English reply instruction; so does the image
    /// description the vision model is asked for.
    #[test]
    fn an_english_turn_is_not_nudged_into_japanese() {
        let en = crate::language::Language::En;
        let ctx = ChatSessionState {
            language: en,
            ..Default::default()
        };
        let mut ledger = FileOperationLedger::default();
        ledger.record(&crate::testing::files_hosts().index(), "write_file", &json!({"target": "/a.txt"}), Some("denied"));
        let nudges = [
            generic_tool_result_reprompt(en).to_string(),
            retryable_tool_error_reprompt(&ctx).to_string(),
            unfinished_work_reprompt(&ledger, &[], en).unwrap().to_string(),
        ];
        for nudge in &nudges {
            assert!(!nudge.contains("日本語で"), "{nudge}");
            assert!(nudge.contains("Reply in natural English"), "{nudge}");
        }
        let prompt = en.image_description_prompt("what is this?");
        assert!(!prompt.contains("日本語"), "{prompt}");
        assert!(prompt.contains("in English"), "{prompt}");
    }
}
