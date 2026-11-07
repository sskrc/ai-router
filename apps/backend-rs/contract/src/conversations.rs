//! A conversation as the chat's screen reads it: the list's rows, a message as
//! the thread draws it, the page that opens one, and the folded parts fetched
//! when a message's panel is opened (chat-history-light-2026-10-23.md). The
//! chat (`chat/apps/chat-ui`) reads these from the app that hosts it, and the SDK
//! (`chat/apps/chat-sdk-ts`) writes them for an app that has none; the
//! TypeScript is written by this crate's test.
//!
//! What the app keeps beside them (the id AI-Router knows an attachment by,
//! the raw trace) is the app's own and not here.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    User,
    Assistant,
    System,
}

impl MessageRole {
    pub fn as_str(self) -> &'static str {
        match self {
            MessageRole::User => "user",
            MessageRole::Assistant => "assistant",
            MessageRole::System => "system",
        }
    }

    /// The role a stored name says; an unknown one is the user's.
    pub fn from_name(value: &str) -> Self {
        match value {
            "assistant" => MessageRole::Assistant,
            "system" => MessageRole::System,
            _ => MessageRole::User,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum MessageStatus {
    Complete,
    Streaming,
    Stopped,
    Error,
}

impl MessageStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MessageStatus::Complete => "complete",
            MessageStatus::Streaming => "streaming",
            MessageStatus::Stopped => "stopped",
            MessageStatus::Error => "error",
        }
    }

    /// The status a stored name says; an unknown one is a complete message.
    pub fn from_name(value: &str) -> Self {
        match value {
            "streaming" => MessageStatus::Streaming,
            "stopped" => MessageStatus::Stopped,
            "error" => MessageStatus::Error,
            _ => MessageStatus::Complete,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct ChatSession {
    pub id: String,
    pub title: String,
    pub title_overridden: bool,
    pub model_id: Option<String>,
    pub pinned: bool,
    pub last_prompt_tokens: Option<i64>,
    pub last_context_length: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub message_count: i64,
    /// First line of the newest visible message, for the list's subtitle.
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct ChatAttachmentRow {
    pub id: String,
    pub position: i64,
    pub kind: String,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub truncated: bool,
    /// The opening of a text attachment, for the chip in the bubble.
    pub preview: Option<String>,
}

/// A message as the thread draws it before anything in it is opened.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct MessageView {
    pub id: String,
    pub seq: i64,
    pub role: MessageRole,
    pub content: String,
    /// How long the thinking was (0 when there was none). Its text comes
    /// from `details?part=thinking`.
    pub thinking_chars: i64,
    /// The thinking's last line, for the folded card.
    pub thinking_tail: Option<String>,
    /// The trace, its long strings cut.
    #[cfg_attr(any(test, feature = "test-support"), ts(type = "Array<Record<string, unknown>> | null"))]
    pub tool_trace: Option<Value>,
    #[cfg_attr(any(test, feature = "test-support"), ts(type = "Array<Record<string, unknown>> | null"))]
    pub sources: Option<Value>,
    #[cfg_attr(any(test, feature = "test-support"), ts(type = "Array<Record<string, unknown>> | null"))]
    pub presented_files: Option<Value>,
    #[cfg_attr(any(test, feature = "test-support"), ts(type = "Array<Record<string, unknown>> | null"))]
    pub todos: Option<Value>,
    pub status: MessageStatus,
    pub created_at: i64,
    pub updated_at: i64,
    /// The endpoint-table row that answered (an assistant message); under a
    /// bundle, the member that took the turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "test-support"), ts(optional))]
    pub row_id: Option<String>,
    pub attachments: Vec<ChatAttachmentRow>,
}

/// `GET /ai/chat/sessions/:id`: the conversation and one page of what it shows.
#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct SessionDetailResponse {
    #[serde(flatten)]
    pub session: ChatSession,
    /// Oldest first. The newest page, or the page before `before`.
    pub messages: Vec<MessageView>,
    /// Older messages remain: ask again with `before` = the first one's id.
    pub has_more: bool,
}

/// `GET /ai/chat/sessions/:id/messages/:message_id/details?part=`.
#[derive(Debug, Default, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[cfg_attr(any(test, feature = "test-support"), ts(optional_fields))]
pub struct MessageDetails {
    /// `part=thinking`: the first `MAX_THINKING_CHARS` the server kept;
    /// `thinking_chars` says how long it was in all.
    pub thinking: Option<String>,
    pub thinking_chars: Option<i64>,
    /// `part=trace`.
    #[cfg_attr(any(test, feature = "test-support"), ts(type = "Array<Record<string, unknown>>"))]
    pub tool_trace: Option<Value>,
}
