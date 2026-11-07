use super::*;

// The tools' definitions and a call's result are the contract's (what the app's
// tools give back, and what the screen reads); the state the steps build up is
// the loop's.
pub use ai_host_contract::result::*;

#[derive(Debug, Clone, Default)]
pub struct ChatSessionState {
    pub sources: Vec<Value>,
    pub presented_files: Vec<Value>,
    pub tool_trace: Vec<Value>,
    pub pending_operations: Vec<Value>,
    /// The model's checklist for this turn (`todo_write`).
    pub todos: Vec<Value>,
    pub failed_calls: Vec<Value>,
    /// Refuses a call that keeps failing with the same arguments.
    pub repeat_guard: RepeatGuard,
    /// File operations that failed and were not redone, checked before an
    /// answer is taken as final (ai-chat-write-file-args-2026-09-27.md).
    pub file_operations: FileOperationLedger,
    /// What the loop knows of each tool by its name (the table, and the rows
    /// of the apps of the process the turn holds).
    pub tools: ToolIndex,
    pub final_answer: String,
    pub mode: String,
    /// The last step's token accounting, for the composer's context gauge.
    pub context_usage: Option<ContextUsage>,
    /// Language the user is reading the UI in; tool feedback that tells the
    /// model how to phrase things back has to agree with the system prompt.
    pub language: language::Language,
    /// The conversation holds what a tool read (files, search results, MCP
    /// results, attachments): from then on a web search is a card
    /// (security-review-2026-10-07.md SC-51).
    pub has_read: bool,
    /// The row wants each read confirmed: what an edit card shows of the
    /// file (its diff, a near match) is the user's, not the model's (SC-57).
    pub confirm_reads: bool,
    /// The questions this turn's follow-up answered or went past
    /// (`ask_user`): asked again, they are refused.
    pub answered_questions: AnsweredQuestions,
}

impl ChatSessionState {
    /// Keeps a failed call where the loop tells the model of it again: the
    /// ledger of unfinished work, the repeat guard (whose refusal repeats the
    /// last error) and `failed_calls` (the next tool message's workflow state
    /// and the retry reprompt). All three get the one text this row is told
    /// (`ToolResult::error_for_model`); each of them used to take `error`
    /// whole, and a miss that quoted the file went out through them after
    /// the tool result itself had been cut (security-review-2026-10-10.md
    /// SD-66).
    pub fn note_failed_call(&mut self, call: &ToolCall, signature: String, result: &ToolResult) {
        let Some(error) = result.error_for_model(self.confirm_reads).map(str::to_string) else {
            return;
        };
        // A refused repeat: the failure it repeats is remembered already.
        if !result.repeated {
            self.file_operations.record(&self.tools, &call.name, &call.arguments, Some(&error));
            self.repeat_guard.record_failure(signature, &error);
        }
        self.failed_calls.push(json!({
            "tool": call.name,
            "tool_call_id": call.id,
            "arguments": call.arguments,
            "error": error,
            "retryable": result.retryable,
        }));
    }
}

