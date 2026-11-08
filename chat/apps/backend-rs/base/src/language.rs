//! The languages the chat answers in: a turn's `language` (`ja`, `en`), the
//! replies the model is asked for, the words of the tools. The screen's own
//! words are chat-ui's catalogs. A third language is a variant here and a row in
//! each table that matches on it. (The copy's source is `core/src/language.rs` of
//! AI-Router's `ai-router-core`; the chat reads no `Accept-Language` and writes
//! no page, so those readers did not come.)

/// A language the chat answers in. On the wire, its primary subtag (`"ja"`,
/// `"en"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Ja,
    En,
}

impl Language {
    /// Parse a BCP-47-ish tag (`en`, `en-US`, `ja_JP`); unknown tags are `None`
    /// so the caller can fall through to the next source.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag.trim().split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
        match primary.as_str() {
            "ja" => Some(Self::Ja),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    /// The primary subtag (`ja`, `en`).
    pub fn tag(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_matched_on_the_primary_subtag() {
        assert_eq!(Language::from_tag("en-US"), Some(Language::En));
        assert_eq!(Language::from_tag("ja_JP"), Some(Language::Ja));
        assert_eq!(Language::from_tag(" EN "), Some(Language::En));
        assert_eq!(Language::from_tag("fr"), None);
        assert_eq!(Language::from_tag(""), None);
    }

    #[test]
    fn the_wire_says_the_primary_subtag() {
        for language in [Language::Ja, Language::En] {
            let said = serde_json::to_value(language).unwrap();
            assert_eq!(said, language.tag());
            assert_eq!(serde_json::from_value::<Language>(said).unwrap(), language);
            assert_eq!(Language::from_tag(language.tag()), Some(language));
        }
        assert!(serde_json::from_value::<Language>(serde_json::json!("fr")).is_err());
    }
}
