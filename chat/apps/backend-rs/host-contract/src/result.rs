//! What a turn's tools give back and what the loop keeps of it: the tools' definitions,
//! a call's result as the screen and the model read it, and the state of the
//! conversation the steps build up.

use super::*;

#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    /// Whether the tool starts out named in one line instead of given in
    /// full (`ToolSet`): the app's tools say it themselves (`HostToolSpec::defer`);
    /// `None` leaves it to the table (a built-in tool's `defer`) and to the
    /// rule for MCP tools.
    pub defer: Option<bool>,
}

/// Whether a call's result is its answer or its failure: the `type` of the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ToolEventKind {
    ToolResult,
    ToolError,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields, rename = "ToolResultFields"))]
pub struct ToolResult {
    #[serde(rename = "type")]
    pub event_type: ToolEventKind,
    pub tool: String,
    pub call_id: String,
    pub step: usize,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
    pub duration_ms: Option<u128>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub sources: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub images: Vec<Value>,
    /// LLM 入力へ直接添付する base64 画像。イベント(SSE)には含めない。
    #[serde(skip)]
    pub llm_images: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "unknown"))]
    pub pending_operation: Option<Value>,
    /// Set when the pending operation ran without the user's click:
    /// `full_access` or `always` (chat-agent-upgrade-2026-09-20.md).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_approved: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "unknown"))]
    pub operation_result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "unknown"))]
    pub raw: Option<Value>,
    /// `error` told without what it quotes of a file, when it quotes any
    /// (`EditError`). What the model is told on a row whose reads wait for a
    /// click; the screen and the trace keep `error` whole. Not sent.
    #[serde(skip)]
    pub file_free_error: Option<String>,
    /// The error is the loop guard's refusal, not a failure of the call.
    /// Not sent.
    #[serde(skip)]
    pub repeated: bool,
    /// The chat's files an app's tool handed the conversation
    /// (`HostToolOutcome::Done::files`), until the loop makes them the
    /// conversation's (`hand_over_files`). Not sent.
    #[serde(skip)]
    pub given_files: Vec<String>,
    /// The result handed the conversation files: what they are called (which a
    /// third party may have named) is in what the model reads, so the loop counts
    /// it as read whether or not the tool says it reads (SC-51). Not sent.
    #[serde(skip)]
    pub brings_files: bool,
    /// A sub-agent's call carries the sub-agent's id and name (`tag_agent`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_label: Option<String>,
    /// What only some tools' results carry: the fields of one of the payloads.
    /// The TypeScript has them all, each one optional (`ToolResult` there is
    /// `ToolResultFields` with the payloads of `ToolPayload`).
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub payload: ToolPayload,
}

/// What only some tools' results carry (AR-56): the result was one struct of
/// every tool's fields. Flattened into the event, so the screen reads the
/// same fields.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(untagged)]
pub enum ToolPayload {
    #[default]
    Plain,
    /// A high resolution's or a conversion's card, and the jobs it started.
    Job(JobPayload),
    /// A download's files.
    Uploads(UploadsPayload),
    /// What `run_code` ran and drew.
    Code(CodePayload),
    /// The frames `video_frames` took.
    Frames(FramesPayload),
    /// The files `present_files` shows.
    Presented(PresentedPayload),
    /// The page `create_simulation` filed in the conversation.
    Simulation(SimulationPayload),
    /// What a generation filed in the conversation (`output=chat`).
    Generated(GeneratedPayload),
    /// The fields an app's tool gave its result for the screen, beyond the
    /// ones every result has (`HostToolOutcome::Done::data`).
    #[cfg_attr(feature = "ts", ts(type = "{ [key in string]?: unknown }"))]
    Fields(Map<String, Value>),
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct JobPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_uuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_to_storage: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_filename: Option<String>,
    /// The first job's id, which the trace's card follows (an upscale's
    /// progress).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub jobs: Vec<Value>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct UploadsPayload {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub uploaded: Vec<Value>,
    pub uploaded_count: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct CodePayload {
    /// The code `run_code` ran, so the screen can show what was executed.
    pub code: String,
    /// Pictures it drew, as rows pointing at the conversation's attachment
    /// store. The bytes never ride in the trace: a JSON column over
    /// `MAX_JSON_CHARS` is dropped whole on the way into SQLite.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub figures: Vec<Value>,
    /// Whether its outputs go to storage (a card asks), when they were
    /// asked to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_to_storage: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct FramesPayload {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub figures: Vec<Value>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct PresentedPayload {
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub presented_files: Vec<Value>,
}

impl ToolResult {
    pub fn ok(tool: &str, call_id: &str, step: usize, content: String) -> Self {
        Self {
            event_type: ToolEventKind::ToolResult,
            agent_id: None,
            agent_label: None,
            tool: tool.to_string(),
            call_id: call_id.to_string(),
            step,
            content,
            summary: None,
            error: None,
            retryable: None,
            detail: None,
            duration_ms: None,
            source_count: None,
            file_count: None,
            unit_count: None,
            mode: None,
            sources: Vec::new(),
            images: Vec::new(),
            llm_images: Vec::new(),
            pending_operation: None,
            auto_approved: None,
            operation_result: None,
            raw: None,
            file_free_error: None,
            repeated: false,
            given_files: Vec::new(),
            brings_files: false,
            payload: ToolPayload::Plain,
        }
    }

    /// The files the result shows (`present_files`, or an app's tool's
    /// `presented_files` among its other fields).
    pub fn presented_files(&self) -> &[Value] {
        match &self.payload {
            ToolPayload::Presented(presented) => &presented.presented_files,
            ToolPayload::Fields(fields) => fields.get("presented_files").and_then(Value::as_array).map_or(&[], Vec::as_slice),
            _ => &[],
        }
    }

    /// A failed call, and whether the model may try it again
    /// (`ToolError::kind`; AR-8).
    pub fn err(tool: &str, call_id: &str, step: usize, error: impl Into<ToolError>) -> Self {
        let error = error.into();
        let message = shown_error(&error.message);
        let mut out = Self::ok(tool, call_id, step, message.clone());
        out.event_type = ToolEventKind::ToolError;
        out.error = Some(message);
        out.retryable = Some(error.kind == Failure::Retryable);
        out.repeated = error.kind == Failure::Repeated;
        out
    }

    /// A failure of what a file holds: `error` told as it is, and `file_free` where the
    /// model may not be told what the file holds (`EditError`).
    pub fn err_with_file_free(tool: &str, call_id: &str, step: usize, message: String, file_free: Option<&str>) -> Self {
        let mut out = Self::err(tool, call_id, step, message);
        out.file_free_error = file_free.map(str::to_string);
        out
    }

    /// A failure that quotes the user's files, and the same told without them.
    pub fn err_without_content(tool: &str, call_id: &str, step: usize, message: String, without_content: String) -> Self {
        let mut out = Self::err(tool, call_id, step, message);
        out.file_free_error = Some(without_content);
        out
    }

    /// The failure as the model is told it. A row whose reads wait for a
    /// click is not told what the failure quotes of a file: that is a read
    /// without a card (security-review-2026-10-10.md SD-66). Every place the
    /// loop keeps a failure for the model asks here, so the same text is
    /// told in each.
    pub fn error_for_model(&self, confirm_reads: bool) -> Option<&str> {
        let error = self.error.as_deref()?;
        Some(self.file_free_error_for(confirm_reads).unwrap_or(error))
    }

    /// The sentence that stands in for the error, if one does on this row.
    pub fn file_free_error_for(&self, confirm_reads: bool) -> Option<&str> {
        self.file_free_error.as_deref().filter(|_| confirm_reads)
    }

    pub fn pending(
        tool: &str,
        call_id: &str,
        step: usize,
        content: String,
        pending_operation: Value,
    ) -> Self {
        let mut out = Self::ok(tool, call_id, step, content);
        out.pending_operation = Some(pending_operation);
        out
    }

    pub fn into_event(self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

/// What the screen is told of the files an `output=chat` call filed in the
/// conversation: the call's card shows them.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct GeneratedPayload {
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub generated: Vec<Value>,
}

/// What the screen is told of the page: where to fetch it and what to call it.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SimulationPayload {
    /// `id`, `title`, `size` of the page the conversation holds.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub simulation: Value,
}
