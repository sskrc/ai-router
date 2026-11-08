//! The wire between a turn and the app that calls it: serde types that go to
//! JSON as they are (AI-Router's turn API carries them over its SSE stream and
//! its POSTs) and the trait an app implements (ai-router-2026-11-01.md section 7,
//! B3a). Nothing of the loop is used here.
//!
//! What the loop makes of them (the set a turn holds, the card, the run of an
//! approved card) is `host_tools`.

use crate::tool_error::ToolError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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
    /// The arguments that name what a call changes (the first one the call
    /// has): a call that failed is work left undone until the same is done on
    /// the same place, and the turn is not let end on it without a word
    /// (`FileOperationLedger`). Empty: the tool is not tracked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub target_args: Vec<String>,
    /// Tools of one family stand for each other: a failed call is settled by
    /// the success of any tool of its family on the same place (an edit for a
    /// failed write). Left out, a tool is its own family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// The model writes a file's text into a call's arguments, at length:
    /// while they stream in, the screen is shown the call as it is written
    /// (`tool_draft`: the file, as the argument `target`, `path` or `file`
    /// names it, and how many lines so far; never the text), and an API that
    /// holds a call's arguments back until they are whole (Anthropic's) is
    /// asked to stream them. Which tools write a file is the app's to say: the
    /// chat names none of an app's tools (chat-product-split-l2b-2026-11-08.md).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub drafts: bool,
}

impl HostToolSpec {
    /// A tool that runs at once and reads nothing: the plain form
    /// (`approval: none`, no preview, not deferred, no drafts).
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
            target_args: Vec::new(),
            family: None,
            drafts: false,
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
        /// Files the tool hands the conversation: ids of the chat's files
        /// (`chat:<id>`, or the bare id) the app kept for the turn's holder
        /// (`POST /v1/files` under the turn's token and end user) after it checked
        /// the user may have them. The model is told them and can give them to
        /// its tools (`run_code`, the media tools), and the screen shows them.
        /// One that is not the turn's holder's is not handed (the model is told
        /// how many were not).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
        files: Vec<String>,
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
        Self::Done { content: content.into(), summary: None, sources: Vec::new(), images: Vec::new(), data: None, files: Vec::new() }
    }

    /// A failure that is the message alone.
        pub fn failed(message: impl Into<String>, retryable: bool) -> Self {
        Self::Failed { message: message.into(), retryable, message_without_content: None }
    }
}

pub fn retryable() -> bool {
    true
}

/// What an app says of itself and of how its tools are used, as rules the
/// turn puts among its own (`app_prompt` of a turn's request). They are the
/// app's, and weigh above the user's instructions (`user_instructions_section`
/// says the user's weigh less than all of them): nothing the user writes, and
/// no policy of the token, takes them out. Not a place for what the router's
/// own lines and the tools' guides already say.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
#[serde(deny_unknown_fields)]
pub struct AppRules {
    /// The first sentence: who the assistant is. Left out, the router's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    /// Lines (without their dash) among the rules of the tools.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    /// Lines with the warnings about untrusted data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cautions: Vec<String>,
    /// Lines in the prompt of a task's child.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub child_rules: Vec<String>,
}

impl AppRules {
    /// The most lines of each kind, and the longest one.
    pub const MAX_LINES: usize = 32;
    pub const MAX_LINE_CHARS: usize = 2_000;

    /// Whether it is within the limits a request may carry.
    pub fn within_limits(&self) -> bool {
        let fits = |lines: &[String]| lines.len() <= Self::MAX_LINES && lines.iter().all(|line| line.chars().count() <= Self::MAX_LINE_CHARS);
        fits(&self.rules) && fits(&self.cautions) && fits(&self.child_rules) && self.identity.as_ref().is_none_or(|identity| identity.chars().count() <= Self::MAX_LINE_CHARS)
    }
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

/// The kind of the card a call of an app's tool becomes. The app's own kind
/// of card is `card.kind`, inside it.
pub const HOST_TOOL_KIND: &str = "host_tool";

/// Where a card of an app that runs in this process says what runs on the
/// click: `{host, tool, call_id, operation_ref}`. It is top level, beside the
/// card's own fields, which are the ones the screen has always read.
pub const HOST_CALL_FIELD: &str = "host_call";

/// Where a card of an app that runs in this process keeps what the card's
/// event carries beyond the card (`{summary, payload}`): the app puts it there
/// in its `Preview`, and the turn takes it off before the card is kept.
pub const EVENT_FIELDS: &str = "event_fields";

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

#[cfg(all(test, feature = "ts"))]
mod ts_tests {
    use super::*;
    use ts_rs::TS;

    #[test]
    fn the_types_say_what_a_call_changes() {
        let decl = HostToolSpec::decl(&ts_rs::Config::new());
        assert!(decl.contains("target_args?") && decl.contains("family?") && decl.contains("drafts?: boolean"), "{decl}");
    }

    /// The TypeScript of the wire between a turn and the app that calls it
    /// (`chat/apps/chat-types/src/hostTools.generated.ts`): with `AI_ROUTER_WRITE_GENERATED`
    /// set this test writes it, and either way it fails when the file on disk
    /// is not what the types say.
    #[test]
    fn the_frontend_types_are_generated_from_the_card() {
        let cfg = ts_rs::Config::new().with_large_int("number");
        let exported = |declaration: String| match declaration.strip_prefix("type ") {
            Some(rest) => format!("export type {rest}\n\n"),
            None => format!("{}\n\n", declaration.replacen("\ntype ", "\nexport type ", 1)),
        };
        let mut out = String::from(
            "// Made from chat/apps/backend-rs/host-contract/src/contract.rs by its test\n\
             // `the_frontend_types_are_generated_from_the_card`. Not to be edited:\n\
             // in chat/apps/backend-rs run `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types` and commit it.\n\n",
        );
        for declaration in [
            CardFormat::decl(&cfg),
            CardPreview::decl(&cfg),
            ApprovalCard::decl(&cfg),
            HostApproval::decl(&cfg),
            HostToolSpec::decl(&cfg),
            HostPhase::decl(&cfg),
            HostToolCall::decl(&cfg),
            HostToolOutcome::decl(&cfg),
        ] {
            out.push_str(&exported(declaration));
        }
        let out = out.trim_end().to_string() + "\n";
        crate::testing::settle_generated(&crate::testing::chat_types_dir(), "hostTools.generated.ts", &out);
    }
}
