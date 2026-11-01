//! The wire between a turn and the app that calls it: serde types that go to
//! JSON as they are (AI-Router's turn API carries them over its SSE stream and
//! its POSTs) and the trait an app implements (ai-router-2026-11-01.md section 7,
//! B3a). Nothing of the loop is used here.
//!
//! What the loop makes of them (the set a turn holds, the card, the run of an
//! approved card) is `host_tools`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
/// When a call of a tool is a card the user answers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum HostApproval {
    /// Never: the call runs at once (`Execute`).
    #[default]
    None,
    /// Always.
    Always,
    /// Only once the conversation has read something (what a tool read, an
    /// attachment): before that, the call holds only what the user wrote.
    AfterRead,
}

/// One tool of the caller, as it is offered to the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct HostToolSpec {
    /// What the model calls it. Not a name of a built-in tool.
    pub name: String,
    pub description: String,
    /// JSON Schema of the arguments (an object).
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub input_schema: Value,
    #[serde(default)]
    pub approval: HostApproval,
    /// A call brings in what the user can see: it counts as a read for
    /// `after_read` and for the web search's card, and on a row that
    /// confirms reads it is a card.
    #[serde(default)]
    pub reads: bool,
    /// The app makes the card's content (`Preview`). Otherwise the turn makes
    /// a card of the arguments and calls `Execute` alone.
    #[serde(default)]
    pub preview: bool,
    /// Named in one line, its definition loaded when the model asks
    /// (`tool_search`): for the tools a turn seldom needs.
    #[serde(default)]
    pub defer: bool,
    /// The name the screen shows for a call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
}

impl HostToolSpec {
    /// A tool that runs at once and reads nothing: the plain form
    /// (`approval: none`, no preview, not deferred).
        pub fn new(name: impl Into<String>, description: impl Into<String>, input_schema: Value) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            input_schema,
            approval: HostApproval::None,
            reads: false,
            preview: false,
            defer: false,
            display: None,
        }
    }

    /// Whether a call is a card now. `has_read`: the conversation has read
    /// something. `confirm_reads`: the row that sees the result wants each
    /// read confirmed (a row on another node).
    pub fn needs_card(&self, has_read: bool, confirm_reads: bool) -> bool {
        let by_approval = match self.approval {
            HostApproval::None => false,
            HostApproval::Always => true,
            HostApproval::AfterRead => has_read,
        };
        by_approval || (self.reads && confirm_reads)
    }
}

/// Which of the two calls of a tool this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum HostPhase {
    /// Say what the call would do, and change nothing.
    Preview,
    /// Do it.
    Execute,
}

/// The turn's request to the caller to run a tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct HostToolCall {
    /// The model's call. Its `Preview` and its `Execute` carry the same one.
    pub call_id: String,
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub arguments: Value,
    pub phase: HostPhase,
    /// What `Preview` answered, given back to `Execute` of an approved card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_ref: Option<String>,
}

/// How the card's `preview` is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CardFormat {
    Diff,
    Markdown,
    Json,
    Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CardPreview {
    pub format: CardFormat,
    pub body: String,
}

/// What the user is asked to approve. The same shape for every app: the
/// screen draws it from these fields, or by `kind` when the app has
/// registered its own way of drawing it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct ApprovalCard {
    pub title: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<CardPreview>,
    /// What "always allow" is remembered by. Left out, it is the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_key: Option<String>,
    /// The app's own kind of card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// What the app's own kind of card is drawn from: the screen reads
    /// these when it has registered a way to draw `kind`, and draws the
    /// fields above when it has not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub fields: Option<Value>,
}

/// The caller's answer to a [`HostToolCall`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum HostToolOutcome {
    /// To `Preview`: the card, and the mark that pins the operation.
    Preview {
        card: ApprovalCard,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        operation_ref: Option<String>,
    },
    /// To `Execute`: what the model reads, and what the user is shown of it
    /// (the content, cut, when left out). To `Preview`, when there is
    /// nothing to approve (the folder is there already): the call is done
    /// and no card is made.
    Done {
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// What the answer rests on, as the screen lists them
        /// (files, hits): the answer's sources, if the tool says so.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
        sources: Vec<Value>,
        /// Pictures the model is shown with the result (base64).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<String>,
        /// The result's other fields, an object: they go to the screen's
        /// event as they are (`source_count`, `file_count`,
        /// `unit_count`, `raw`, `presented_files`). To an approved card's
        /// `Execute`, what the app says of what it did.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        data: Option<Value>,
    },
    /// The tool failed. `retryable`: other arguments may do it.
    Failed {
        message: String,
        #[serde(default = "retryable")]
        retryable: bool,
        /// `message` without what it quotes of the user's files, for a
        /// row whose reads wait for a click (what an edit that did not
        /// match shows of the file is the user's, not the model's).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_without_content: Option<String>,
    },
}

impl HostToolOutcome {
    /// A result that is the text alone.
        pub fn done(content: impl Into<String>) -> Self {
        Self::Done { content: content.into(), summary: None, sources: Vec::new(), images: Vec::new(), data: None }
    }

    /// A failure that is the message alone.
        pub fn failed(message: impl Into<String>, retryable: bool) -> Self {
        Self::Failed { message: message.into(), retryable, message_without_content: None }
    }
}

pub fn retryable() -> bool {
    true
}

/// An app's tools. A turn holds any number of them.
#[async_trait::async_trait]
pub trait HostTools: Send + Sync {
    /// Names the app's tools to the cards it made: an approved card is
    /// run by the same one.
    fn id(&self) -> &str;

    /// The tools, read once when the turn starts.
    fn tools(&self) -> Vec<HostToolSpec>;

    /// Whether this app runs in the server's own process, in the server's
    /// own name (the files). Its calls are not timed (the tools wait on
    /// what they wait on), its cards take the `kind` they name and are
    /// kept by that kind ("always allow" remembers the kind), and a click
    /// on one is run by a host built for it (`local_host`), not by one a
    /// turn left in the registry: it needs no connection. An app that
    /// the server only talks to is never in process.
    fn in_process(&self) -> bool {
        false
    }

    /// Runs one call. Never returns while it waits for a person: the user's
    /// click is the turn's, not the app's.
    async fn call(&self, call: HostToolCall) -> HostToolOutcome;
}
