//! What a chat host answers to the chat's screen, besides the conversations
//! (`conversations`): the model menu and the status behind it, the user's own
//! instructions, and the words a recording became. The chat (`apps/chat-ui`)
//! and the SDK that serves it for another app (`apps/ai-router-sdk-ts`) read
//! these; the TypeScript is written by this crate's test, so the AI side owns
//! the shape and an app that hosts the chat (RAG-System) answers it.

use crate::thinking::{ThinkingLevel, ThinkingSupport};
use serde::{Deserialize, Serialize};

/// What a menu entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ChatModelKind {
    /// A row of AI-Router's table.
    Row,
    /// Rows AI-Router's administrator declared to be one model.
    Bundle,
}

/// One LLM row, or one bundle of rows, as the chat's model menu (and the
/// dashboard) reads it from `/ai/status`.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct ChatModelRow {
    pub id: String,
    pub label: String,
    /// A bundle's entry takes the kind's name, `bundle`, for its provider.
    pub provider: String,
    /// A bundle's: its first available member's model.
    pub model: String,
    /// A bundle's: empty (its members are on groups of their own).
    pub group: String,
    pub kind: ChatModelKind,
    /// A bundle's members, by row id, in the order they are tried; empty
    /// for a row.
    pub members: Vec<String>,
    /// Checked for the RAG index's captions.
    pub caption: bool,
    pub chat_default: bool,
    /// Whether the row's server answered the last round; null is not asked
    /// yet. A row whose server was found down is not listed at all
    /// (`chat_model_rows`).
    pub reachable: Option<bool>,
    /// How the model thinks (chat-features-2026-10-22.md T): the row's own
    /// setting, else what its server said. The chat offers "off" for a
    /// `toggle` row only; null is not asked yet.
    pub thinking: Option<ThinkingSupport>,
    /// The depths the user may choose from on this row (the admin's list,
    /// where a depth is sent at all); empty = the user does not choose.
    pub thinking_levels: Vec<ThinkingLevel>,
    /// The row's own depth, when it is one of `thinking_levels`: the chat
    /// checks it until the user picks one. Null: the server's default, or
    /// not one of the choices.
    pub thinking_level: Option<ThinkingLevel>,
    /// Whether the model takes images (its server, else the row); null is
    /// not asked yet.
    pub images: Option<bool>,
    /// The window the admin wrote on the row, in tokens (the gauge's own
    /// answer is the server's, while the call runs); null where none is
    /// written. A bundle's: the shortest of its members', null when one of
    /// them has none.
    pub context_length: Option<u64>,
    /// Where the row's server is: an admin's only (SR-51).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "test-support"), ts(optional))]
    pub url: Option<String>,
}

/// `/ai/status`: the chat's model rows for everyone; the services behind
/// them, the benchmarks and the search for an admin (`None` otherwise).
#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
// Every `Option` here is the admin's, left out for anyone else.
#[cfg_attr(any(test, feature = "test-support"), ts(optional_fields))]
pub struct AiStatus {
    /// `online`.
    pub status: &'static str,
    pub models: AiModels,
    pub photo: FeatureState,
    /// Whether the composer's microphone can be used: voice input is on and
    /// the whisper service was not found down (chat-media-input-2026-10-24.md).
    /// Whether the page is a secure context is the browser's to say.
    pub voice_input: bool,
    /// Whether answers can be read aloud: a `tts` row answers. With
    /// `voice_input`, what opens the spoken conversation
    /// (ai-feature-availability-2026-10-27.md).
    pub speech_output: bool,
    /// The built-in tools the chat is given now, in the table's order: the
    /// sections of "what the chat can do" (an engine that does not answer
    /// takes its tool off both).
    pub tools: Vec<String>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[cfg_attr(any(test, feature = "test-support"), ts(optional_fields))]
pub struct AiModels {
    pub chat: ChatModelState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<CaptionModelState>,
}

/// The chat's default row (`disabled` / `none` without one), and every row
/// the model menu offers.
#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[cfg_attr(any(test, feature = "test-support"), ts(optional_fields))]
pub struct ChatModelState {
    pub provider: String,
    pub model: String,
    /// Where the default row's server is: the admin's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub available: Vec<ChatModelRow>,
}

/// The rows checked for the RAG index's captions; the first is the one
/// reported (`disabled` / `none` without any).
#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[cfg_attr(any(test, feature = "test-support"), ts(optional_fields))]
pub struct CaptionModelState {
    pub provider: &'static str,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    pub selected: Vec<CaptionModelRow>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct CaptionModelRow {
    pub id: String,
    pub label: String,
    pub provider: &'static str,
    pub model: String,
    pub url: String,
    pub group: String,
}

/// `enabled` or `disabled`.
#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct FeatureState {
    pub status: &'static str,
}

/// What the box gets.
#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct VoiceTranscript {
    pub text: String,
    /// The language whisper heard, as it names it (`ja`, `en`); empty when it did not say.
    pub language: String,
}

/// The caller's instructions as the settings page shows them.
#[derive(Debug, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct ChatPreferences {
    /// Empty: none.
    pub custom_instructions: String,
    /// Off: the admin took the feature out, and no turn uses them.
    pub enabled: bool,
    pub max_chars: usize,
    /// What the model is given for them, after the rules (empty for none).
    pub prompt_section: String,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct ChatPreferencesUpdate {
    pub custom_instructions: String,
}
