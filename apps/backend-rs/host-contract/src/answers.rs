//! What the user answers a card with, as the screen sends it and the app keeps
//! it: a question's shape (`ask_user`), the answer to one, and how an answered
//! card turned out (`operation_followup` of a request). The tools that ask and the
//! loop that checks an answer are the harness's; the shapes are the two sides'.

use serde::{Deserialize, Serialize};

/// One question, as the card shows it and the server keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct Question {
    pub question: String,
    /// A short heading for the card (`形式`, `保存先`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<String>"))]
    pub header: String,
    /// None: the free text is the answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<QuestionOption>>"))]
    pub options: Vec<QuestionOption>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub multi_select: bool,
    /// The answer is a place in storage, chosen from the folder tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<Pick>,
}

/// What a question that asks for a place takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    Folder,
    File,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct QuestionOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<String>"))]
    pub description: String,
}

/// How the user answered one question, as the client sends it: the options
/// chosen (their labels), what was typed, and the place chosen from the
/// folder tree.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct QuestionAnswer {
    #[serde(default)]
    pub selected: Vec<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub path: String,
}

/// How an answered card turned out, as the client says it.
#[derive(Debug, Clone, Deserialize)]
pub struct OperationFollowUpRequest {
    pub operation_id: String,
    /// `approved`, `rejected` or `error`; for a question (`ask_user`),
    /// `answered` or `skipped` (a message sent past it).
    pub outcome: String,
    /// A question's answers, one for each of its questions, in order.
    #[serde(default)]
    pub answers: Vec<QuestionAnswer>,
}
