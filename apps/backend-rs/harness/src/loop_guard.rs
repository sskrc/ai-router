//! What the tool loop checks before it runs a call again and before it takes
//! an answer as final (ai-chat-write-file-args-2026-09-27.md).
//!
//! A small model does not notice on its own that it is stuck: gemma4:e4b sent
//! the same failing `write_file` eleven times, each with a freshly rewritten
//! body so that no two calls looked alike, and then reported the three files
//! it never wrote as done.

use super::*;

/// What the refusal says it does.
pub const REFUSAL_MARKER: &str = "これ以上同じ引数では実行しません";
/// Failures of one signature before the call is refused.
pub const REPEAT_LIMIT: usize = 2;

/// What counts as "the same call" for the repeat guard.
pub fn call_signature(index: &ToolIndex, name: &str, arguments: &Value) -> String {
    let body = index.body_arguments(name);
    let args = match arguments {
        Value::Object(map) if !body.is_empty() => {
            let mut map = map.clone();
            for key in body {
                map.remove(*key);
            }
            serde_json::to_string(&Value::Object(map))
        }
        other => serde_json::to_string(other),
    }
    .unwrap_or_else(|_| "{}".to_string());
    format!("{name}:{args}")
}

/// Calls that keep failing with the same arguments.
#[derive(Debug, Clone, Default)]
pub struct RepeatGuard {
    /// signature → (failures, the last error that was not a refusal)
    pub failures: HashMap<String, (usize, String)>,
}

impl RepeatGuard {
    /// The error to return instead of running the call, once it has failed
    /// often enough. It repeats the last real error: "do not repeat" alone
    /// was read by the model as "the system cannot write this content twice".
    pub fn refusal(&self, index: &ToolIndex, tool: &str, signature: &str) -> Option<ToolError> {
        let (count, last_error) = self.failures.get(signature)?;
        if *count < REPEAT_LIMIT {
            return None;
        }
        let body_note = if index.body_arguments(tool).is_empty() {
            ""
        } else {
            " 書き込む内容だけを変えた呼び出しも同じ引数とみなします。"
        };
        Some(ToolError::repeated(format!(
            "同じ引数の {tool} が {count} 回失敗しているため、{REFUSAL_MARKER}。前回のエラー: {}\nエラーの内容に合わせて引数を直すか、別の Tool を使ってください。{body_note}",
            trim_text(last_error, 400)
        )))
    }

    /// A failure of the call (a refusal is not recorded: `note_failed_call`).
    pub fn record_failure(&mut self, signature: String, error: &str) {
        let entry = self.failures.entry(signature).or_insert((0, String::new()));
        entry.0 += 1;
        entry.1 = error.to_string();
    }

    /// Something in storage changed (a folder was made, a file written), so
    /// a call that failed before may go through now.
    pub fn forget(&mut self) {
        self.failures.clear();
    }
}

/// A file operation that failed and has not since gone through for the same
/// path.
#[derive(Debug, Clone)]
pub struct FailedFileOperation {
    pub tool: String,
    pub path: Option<String>,
    pub error: String,
}

/// The turn's file operations that are still failed.
#[derive(Debug, Clone, Default)]
pub struct FileOperationLedger {
    pub failed: Vec<FailedFileOperation>,
}

/// The path a call that changes a place is about: `None` for any other
/// tool, `Some(None)` when the arguments name none (`ToolSpec::target`).
pub fn operation_path(index: &ToolIndex, tool: &str, args: &Value) -> Option<Option<String>> {
    index.spec(tool)?.target.map(|target| target(args))
}

/// Operations that can stand in for each other: a failed `write_file` is
/// done once the same file is edited instead (the tools that edit text).
pub fn family<'a>(index: &ToolIndex, tool: &'a str) -> &'a str {
    match index.class(tool) {
        Some(ToolClass::EditText) => "content",
        _ => tool,
    }
}

/// Whether succeeding at `done` settles a failure at `failed`: the same path,
/// or a folder above it — `write_file` with the folder as `target` fails, and
/// the retry that names the file inside it is the same piece of work.
pub fn settles(done: &str, failed: &str) -> bool {
    done == failed || failed == "/" || done.starts_with(&format!("{failed}/"))
}

impl FileOperationLedger {
    /// Notes how a call ended. A failure stays until the same kind of
    /// operation succeeds on its path (or below it); a failure that named no
    /// path, until the same kind succeeds anywhere.
    pub fn record(&mut self, index: &ToolIndex, tool: &str, args: &Value, error: Option<&str>) {
        let Some(path) = operation_path(index, tool, args) else {
            return;
        };
        let kind = family(index, tool);
        match error {
            Some(error) => {
                self.failed
                    .retain(|item| family(index, &item.tool) != kind || item.path != path);
                self.failed.push(FailedFileOperation {
                    tool: tool.to_string(),
                    path,
                    error: error.to_string(),
                });
            }
            None => self.failed.retain(|item| {
                if family(index, &item.tool) != kind {
                    return true;
                }
                match (&item.path, &path) {
                    (None, _) => false,
                    (Some(failed), Some(done)) => !settles(done, failed),
                    (Some(_), None) => true,
                }
            }),
        }
    }
}

/// Sent back instead of accepting the answer while work is visibly
/// unfinished: an operation that failed and was never redone, or a checklist
/// item left open. The loop asks once per turn; a model that then says
/// plainly what it could not do is taken at its word.
pub fn unfinished_work_reprompt(
    ledger: &FileOperationLedger,
    todos: &[Value],
    language: super::language::Language,
) -> Option<Value> {
    let open_todos = todos
        .iter()
        .filter_map(|todo| {
            let status = todo.get("status").and_then(Value::as_str)?;
            matches!(status, "pending" | "in_progress").then(|| {
                let content = todo.get("content").and_then(Value::as_str).unwrap_or("");
                format!("- [{status}] {}", trim_text(content, 120))
            })
        })
        .collect::<Vec<_>>();
    if ledger.failed.is_empty() && open_todos.is_empty() {
        return None;
    }
    let mut text = String::from(
        "まだ最終回答にしないでください。このターンの作業に終わっていないものがあります。\n",
    );
    if !ledger.failed.is_empty() {
        text.push_str("\n失敗したまま、後で成功していない操作:\n");
        for item in ledger.failed.iter().take(8) {
            text.push_str(&format!(
                "- {} {}: {}\n",
                item.tool,
                item.path.as_deref().unwrap_or("(path 未指定)"),
                trim_text(&item.error, 200)
            ));
        }
    }
    if !open_todos.is_empty() {
        text.push_str("\n作業リストで未完了のままの項目:\n");
        for line in open_todos.iter().take(10) {
            text.push_str(line);
            text.push('\n');
        }
    }
    text.push_str(
        "\n成功していない操作を「完了した」「作成した」と書いてはいけません。\
         続けられるなら Tool を呼んで続けてください。既に終わっている項目は todo_write で状態を更新してください。\
         どうしても続けられないときだけ、何ができて何ができなかったかをそのまま最終回答してください。\n\
         この確認はシステムからのもので、ユーザーには見えていません。最終回答ではこの確認に触れず (「ご指摘の通り」などと書かず)、\
         元の依頼への回答として書いてください。",
    );
    text.push('\n');
    text.push_str(language.reply_instruction());
    Some(json!({"role": "user", "content": text}))
}
