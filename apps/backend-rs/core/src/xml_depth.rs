//! How deep an XML document nests, counted before it is parsed.
//!
//! roxmltree parses an element by calling itself for each child, with no
//! limit on the depth. A body of a few hundred thousand nested start tags
//! overflows the thread's stack, which aborts the whole process (catch_unwind
//! does not catch it): a WebDAV PROPFIND took the API, FUSE and SMB down with
//! it (security-review-2026-10-06.md SR-19). Counting needs no recursion, so
//! a document is measured here first and parsed only when it is shallow
//! enough.

/// The deepest nesting parsed anywhere. WebDAV bodies are four levels plus a
/// dead property's value, a MusicXML score about eight, and an office
/// document's part (a table in a table in the body) stays within a few dozen. Each level costs the parser frames
/// on a 2 MiB thread stack: an unoptimised build overflowed it at 256.
pub const MAX_XML_NESTING: usize = 64;

/// Whether no element in `xml` is nested deeper than `max` levels.
///
/// A lexical scan: start tags open a level, end tags close one, and
/// comments, CDATA, processing instructions and declarations are skipped
/// (a `>` inside quotes does not end a tag). It does not check that the
/// document is well formed: something it cannot follow (an unterminated
/// comment, say) is left to the parser, which rejects it without nesting any
/// further. Entities cannot add elements here, since the parser is never
/// allowed a DTD to declare them in (a MusicXML score's named DTD is let
/// through only without an internal subset, `music_score::import`).
pub fn nesting_within(xml: &str, max: usize) -> bool {
    let bytes = xml.as_bytes();
    let find = |from: usize, needle: &[u8]| -> Option<usize> {
        bytes
            .get(from..)?
            .windows(needle.len())
            .position(|window| window == needle)
            .map(|at| from + at)
    };
    // The index of the `>` closing the tag or declaration that starts at
    // `from`, outside quotes (and, in a declaration, outside `[...]`).
    let close = |from: usize| -> Option<usize> {
        let mut quote = None;
        let mut brackets = 0usize;
        for (offset, &byte) in bytes.get(from..)?.iter().enumerate() {
            match quote {
                Some(open) if byte == open => quote = None,
                Some(_) => {}
                None => match byte {
                    b'"' | b'\'' => quote = Some(byte),
                    b'[' => brackets += 1,
                    b']' => brackets = brackets.saturating_sub(1),
                    b'>' if brackets == 0 => return Some(from + offset),
                    _ => {}
                },
            }
        }
        None
    };

    let mut depth = 0usize;
    let mut at = 0usize;
    while let Some(offset) = bytes.get(at..).and_then(|rest| rest.iter().position(|&b| b == b'<')) {
        let start = at + offset;
        let rest = &bytes[start..];
        let end = if rest.starts_with(b"<!--") {
            find(start + 4, b"-->").map(|end| end + 2)
        } else if rest.starts_with(b"<![CDATA[") {
            find(start + 9, b"]]>").map(|end| end + 2)
        } else if rest.starts_with(b"<?") {
            find(start + 2, b"?>").map(|end| end + 1)
        } else if rest.starts_with(b"<!") {
            close(start + 2)
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            close(start + 2)
        } else {
            let end = close(start + 1);
            if let Some(end) = end {
                if bytes[end - 1] != b'/' {
                    depth += 1;
                    if depth > max {
                        return false;
                    }
                }
            }
            end
        };
        let Some(end) = end else {
            return true;
        };
        at = end + 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nesting_is_counted_by_start_and_end_tags() {
        assert!(nesting_within("", 0));
        assert!(nesting_within("<a/>", 0));
        assert!(!nesting_within("<a></a>", 0));
        assert!(nesting_within("<a><b/><c></c></a>", 2));
        assert!(!nesting_within("<a><b><c/></b></a>", 1));
        assert!(nesting_within("<a><b><c/></b></a>", 2));
        // Siblings do not add up.
        let siblings = format!("<r>{}</r>", "<x></x>".repeat(10_000));
        assert!(nesting_within(&siblings, 2));
    }

    #[test]
    fn markup_that_is_not_an_element_does_not_count() {
        let deep_in_comment = format!("<r><!--{}--></r>", "<a>".repeat(1_000));
        assert!(nesting_within(&deep_in_comment, 1));
        let deep_in_cdata = format!("<r><![CDATA[{}]]></r>", "<a>".repeat(1_000));
        assert!(nesting_within(&deep_in_cdata, 1));
        assert!(nesting_within("<?xml version=\"1.0\"?><!DOCTYPE r><r/>", 1));
        // A `>` or `/>` in an attribute value neither ends nor closes a tag.
        assert!(!nesting_within("<a t='/>'><b x=\">\"><c/></b></a>", 1));
        assert!(nesting_within("<a t='/>'><b x=\">\"/></a>", 2));
    }

    #[test]
    fn a_deep_body_is_caught_before_the_parser_sees_it() {
        let deep = format!("{}{}", "<a>".repeat(300_000), "</a>".repeat(300_000));
        assert!(!nesting_within(&deep, MAX_XML_NESTING));
        let shallow = format!(
            "{}{}",
            "<a>".repeat(MAX_XML_NESTING),
            "</a>".repeat(MAX_XML_NESTING)
        );
        assert!(nesting_within(&shallow, MAX_XML_NESTING));
        assert!(roxmltree::Document::parse(&shallow).is_ok());
        // What the scan cannot follow is left to the parser to refuse.
        assert!(nesting_within("<r><!-- never closed", 1));
        assert!(roxmltree::Document::parse("<r><!-- never closed").is_err());
    }
}
