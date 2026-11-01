//! `todo_write`: the model's own checklist for a multi-step request
//! (chat-agent-upgrade-2026-09-20.md, after OpenCode's `todowrite`).
//!
//! The list lives in the turn's `ChatSessionState`, is re-sent to the model
//! in `workflow_state.todos` with every tool result, and reaches the UI as a
//! `todo` event so the user sees where a long job stands. Each call replaces
//! the whole list; there is no diff form to get wrong.

use super::*;

pub const TODO_TOOL_NAME: &str = "todo_write";
pub const MAX_TODOS: usize = 30;
pub const MAX_TODO_CHARS: usize = 200;
pub const STATUSES: [&str; 4] = ["pending", "in_progress", "completed", "cancelled"];

pub fn todo_tool_definition() -> ToolDef {
    tool_def(
        TODO_TOOL_NAME,
        "複数手順の作業では、最初に作業リストを作り、1 手順進めるごとに状態を更新してください。毎回リスト全体を送ります (差分ではありません)。ユーザーの画面にチェックリストとして表示され、以後の tool 結果の workflow_state.todos にも入ります。単発の質問や 1 手順で終わる依頼には使わないでください。",
        object_schema(
            json!({
                "todos": {
                    "type": "array",
                    "maxItems": MAX_TODOS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string"},
                            "content": {"type": "string"},
                            "status": {"type": "string", "enum": STATUSES},
                            "priority": {"type": "string", "enum": ["high", "medium", "low"]},
                        },
                        "required": ["content", "status"],
                    },
                },
            }),
            &["todos"],
        ),
    )
}

/// Validates and normalises the list the model sent.
pub fn normalize_todos(args: &Value) -> Result<Vec<Value>, String> {
    let items = args
        .get("todos")
        .or_else(|| args.get("items"))
        .and_then(Value::as_array)
        .ok_or_else(|| "todos (配列) が必要です".to_string())?;
    if items.len() > MAX_TODOS {
        return Err(format!("作業リストは {MAX_TODOS} 件までです"));
    }
    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let content = item
            .get("content")
            .or_else(|| item.get("title"))
            .or_else(|| item.get("text"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| format!("todos[{index}].content が空です"))?;
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .map(|value| value.trim().to_ascii_lowercase().replace('-', "_"))
            .unwrap_or_else(|| "pending".to_string());
        if !STATUSES.contains(&status.as_str()) {
            return Err(format!(
                "todos[{index}].status は {} のいずれかにしてください",
                STATUSES.join(" / ")
            ));
        }
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("t{}", index + 1));
        let mut normalized = json!({
            "id": id,
            "content": trim_text(content, MAX_TODO_CHARS),
            "status": status,
        });
        if let Some(priority) = item
            .get("priority")
            .and_then(Value::as_str)
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| matches!(value.as_str(), "high" | "medium" | "low"))
        {
            normalized["priority"] = Value::String(priority);
        }
        out.push(normalized);
    }
    Ok(out)
}

/// Counts per status, for the summary line.
pub fn todo_summary(todos: &[Value]) -> String {
    let count = |status: &str| {
        todos
            .iter()
            .filter(|item| item.get("status").and_then(Value::as_str) == Some(status))
            .count()
    };
    format!(
        "作業リストを更新しました ({} 件: 完了 {} / 進行中 {} / 未着手 {} / 取消 {})",
        todos.len(),
        count("completed"),
        count("in_progress"),
        count("pending"),
        count("cancelled")
    )
}

/// Replaces the turn's list and tells the UI.
pub async fn todo_write_impl(
    ctx: &mut ChatSessionState,
    call: &ToolCall,
    step: usize,
    tx: &mpsc::Sender<Value>,
) -> Result<ToolResult, String> {
    let todos = normalize_todos(&call.arguments)?;
    ctx.todos = todos.clone();
    let _ = tx
        .send(json!({
            "type": "todo",
            "items": todos,
            "step": step,
            "call_id": call.id,
        }))
        .await;
    let summary = todo_summary(&ctx.todos);
    let mut result = ToolResult::ok(TODO_TOOL_NAME, &call.id, step, summary.clone());
    result.summary = Some(summary);
    result.raw = Some(json!({"todos": ctx.todos}));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_ids_statuses_and_rejects_bad_input() {
        let todos = normalize_todos(&json!({"todos": [
            {"content": " read the file ", "status": "In-Progress"},
            {"id": "x", "content": "edit", "status": "pending", "priority": "HIGH"},
        ]}))
        .unwrap();
        assert_eq!(todos[0]["id"], "t1");
        assert_eq!(todos[0]["content"], "read the file");
        assert_eq!(todos[0]["status"], "in_progress");
        assert_eq!(todos[1]["id"], "x");
        assert_eq!(todos[1]["priority"], "high");
        assert!(normalize_todos(&json!({"todos": [{"content": "", "status": "pending"}]})).is_err());
        assert!(normalize_todos(&json!({"todos": [{"content": "a", "status": "done"}]})).is_err());
        assert!(normalize_todos(&json!({})).is_err());
        assert!(todo_summary(&todos).contains("2 件"));
    }
}
