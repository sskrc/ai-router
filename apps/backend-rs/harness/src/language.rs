//! Which language the assistant answers in.
//!
//! The prompts used to end with a hard-coded "返答は自然な日本語で簡潔に。"
//! while the rest of the app has a complete ja/en catalog and a per-user
//! language switch, so an English UI got Japanese answers.
//!
//! Only the *instruction* is swapped, not the whole prompt: the tool rules are
//! long, load-bearing and validated against the models in use, and maintaining
//! two translations of them would let the two drift apart silently. Models
//! follow an explicit output-language directive regardless of the language the
//! surrounding instructions are written in.

pub use rag_core::language::Language;

/// What the chat asks of a model in each language.
pub trait ChatPhrases {
    /// The line appended to the system prompt.
    fn reply_instruction(self) -> &'static str;
    /// How to phrase a refusal/constraint back to the user, used inside tool
    /// feedback where the old text said "ユーザーに日本語で説明してください".
    fn explain_instruction(self) -> &'static str;
    /// What a vision model is asked about an image in a chat turn.
    fn image_description_prompt(self, context: &str) -> String;
    /// The whole of `direct_system_prompt`'s language clause.
    fn direct_reply_instruction(self) -> &'static str;
}

impl ChatPhrases for Language {
    /// The line appended to the system prompt.
    fn reply_instruction(self) -> &'static str {
        match self {
            Self::Ja => "返答は自然な日本語で簡潔に。",
            Self::En => "Reply in natural English, concisely. Write every user-facing sentence in English even though these instructions are in Japanese.",
        }
    }

    /// How to phrase a refusal/constraint back to the user, used inside tool
    /// feedback where the old text said "ユーザーに日本語で説明してください".
    fn explain_instruction(self) -> &'static str {
        match self {
            Self::Ja => "制約をユーザーに日本語で説明してください",
            Self::En => "explain the constraint to the user in English",
        }
    }

    /// What a vision model is asked about an image in a chat turn: a short
    /// description in the reply language, with the text in the image. The
    /// one place the instruction is written; the attachment, the read tool,
    /// the video frames and both API families used to carry their own
    /// Japanese copy of it (AR-35).
    fn image_description_prompt(self, context: &str) -> String {
        let context = crate::text::trim_text(context, 400);
        match self {
            Self::Ja => format!(
                "この画像を日本語で簡潔に説明してください。必要なら画像内テキストもできるだけ抽出してください。質問の文脈: {context}"
            ),
            Self::En => format!(
                "Describe this image concisely in English. If it contains text, extract as much of it as you can. Context of the question: {context}"
            ),
        }
    }

    /// The whole of `direct_system_prompt`'s language clause.
    fn direct_reply_instruction(self) -> &'static str {
        match self {
            Self::Ja => "挨拶、雑談、一般説明、確認に自然な日本語で簡潔に答えてください。",
            Self::En => "Answer greetings, small talk, general explanations and confirmations in natural English, concisely. Write every user-facing sentence in English even though these instructions are in Japanese.",
        }
    }
}
