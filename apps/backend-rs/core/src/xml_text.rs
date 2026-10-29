//! Text in XML: the one escape for text and attribute values the backend
//! writes, WebDAV's multistatus and a score's MusicXML alike
//! (architecture-review AR-30; security-review-fixes-2026-10-12.md SE-75).

/// A character XML 1.0 allows in a document (Char, production 2). The rest of
/// the control characters, U+FFFE and U+FFFF make a conforming parser refuse
/// the whole document (security-review-fixes-2026-10-12.md SE-75).
pub fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

/// Text and attribute values. A character outside XML's Char is written as
/// U+FFFD: it cannot be written any way, and a name or a stored value with
/// one must not make the whole document unreadable.
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if is_xml_char(c) => out.push(c),
            _ => out.push('\u{FFFD}'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SE-75: the escape for text and attribute values puts U+FFFD where a
    /// character is not one XML 1.0 allows, and keeps the rest.
    #[test]
    fn the_xml_escape_replaces_what_xml_does_not_allow() {
        assert_eq!(escape("a\u{0}b\u{1}c\u{8}\u{B}\u{C}\u{E}\u{1F}\u{FFFE}\u{FFFF}"), "a\u{FFFD}b\u{FFFD}c\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}");
        assert_eq!(escape("t\tn\nr\r \u{D7FF}\u{E000}\u{FFFD}\u{10000}\u{10FFFF}\u{FDD0}"), "t\tn\nr\r \u{D7FF}\u{E000}\u{FFFD}\u{10000}\u{10FFFF}\u{FDD0}");
        assert_eq!(escape("<&>\"'"), "&lt;&amp;&gt;&quot;&apos;");
    }
}
