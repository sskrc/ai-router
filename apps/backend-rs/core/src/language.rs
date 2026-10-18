//! The languages the backend speaks: the chat's replies, the index's
//! captions, and the few pages the server writes itself
//! (architecture-review-language-2026-10-17.md). The app's own screens are
//! translated by the frontend's catalogs; the API answers with codes they
//! translate, not sentences. A third language is a variant here and a row in
//! each table that matches on it.

/// A language the backend answers in. As a setting, its primary subtag
/// (`"ja"`, `"en"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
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

    /// First understood language in an `Accept-Language` header, in the order
    /// the client listed them. Quality values are ignored: browsers already
    /// emit the list in preference order, and honouring `q=` would only change
    /// the answer for hand-written headers.
    pub fn from_accept_language(header: &str) -> Option<Self> {
        header
            .split(',')
            .filter_map(|part| Self::from_tag(part.split(';').next().unwrap_or_default()))
            .next()
    }

    /// The language for one request: what it asks for explicitly (the UI's
    /// live language, which is what the user is reading), then its
    /// `Accept-Language`, then the instance's default (the setting
    /// `default_language`).
    pub fn resolve(requested: Option<&str>, accept_language: Option<&str>, instance_default: Self) -> Self {
        requested
            .and_then(Self::from_tag)
            .or_else(|| accept_language.and_then(Self::from_accept_language))
            .unwrap_or(instance_default)
    }

    /// [`Self::resolve`] for a request with no explicit choice: its
    /// `Accept-Language`, then the instance's default.
    pub fn of_request(headers: &axum::http::HeaderMap, instance_default: Self) -> Self {
        let accept = headers.get(axum::http::header::ACCEPT_LANGUAGE).and_then(|value| value.to_str().ok());
        Self::resolve(None, accept, instance_default)
    }

    /// The primary subtag (`ja`, `en`): an HTML `lang`, a stored tag.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
        }
    }

    /// The Open Graph locale (`og:locale`).
    pub fn og_locale(self) -> &'static str {
        match self {
            Self::Ja => "ja_JP",
            Self::En => "en_US",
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
    fn accept_language_takes_the_first_understood_entry() {
        assert_eq!(Language::from_accept_language("fr-CA,fr;q=0.9,en;q=0.8"), Some(Language::En));
        assert_eq!(Language::from_accept_language("de,it"), None);
    }

    #[test]
    fn request_field_wins_then_header_then_instance_default() {
        assert_eq!(Language::resolve(Some("en"), Some("ja"), Language::Ja), Language::En);
        assert_eq!(Language::resolve(None, Some("en-GB,en"), Language::Ja), Language::En);
        assert_eq!(Language::resolve(None, None, Language::En), Language::En);
        // Unknown values fall through rather than picking the wrong language.
        assert_eq!(Language::resolve(Some("fr"), Some("de"), Language::Ja), Language::Ja);
    }
}
