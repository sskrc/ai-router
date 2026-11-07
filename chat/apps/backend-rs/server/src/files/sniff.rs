//! What a file of the chat is, from its first bytes. The kind a caller says (a
//! file name, a content type) is not believed: the bytes are looked at. The
//! table of pictures, sound and video is AI-Router's (`router/src/sniff.rs`);
//! unlike AI-Router, the chat keeps any file (a table for `run_code`, a PDF), so
//! what is none of those is a text when its bytes read as one, and a plain
//! document when they do not. The name is read only to say which text it is
//! (`text/csv` for `.csv`), never to make a file a picture or a page.

/// The most bytes [`sniff`] reads.
pub const HEAD_BYTES: usize = 4096;

/// What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Audio,
    Video,
    Text,
    Document,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Audio => "audio",
            Kind::Video => "video",
            Kind::Text => "text",
            Kind::Document => "document",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "image" => Kind::Image,
            "audio" => Kind::Audio,
            "video" => Kind::Video,
            "text" => Kind::Text,
            "document" => Kind::Document,
            _ => return None,
        })
    }

    /// The kind the loop's files have (`FileRow::kind`): `image`, `text` or
    /// `document` (sound and video are documents there, their type says what).
    pub fn row_kind(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Text => "text",
            Kind::Audio | Kind::Video | Kind::Document => "document",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sniffed {
    pub kind: Kind,
    pub mime: &'static str,
}

const fn found(kind: Kind, mime: &'static str) -> Option<Sniffed> {
    Some(Sniffed { kind, mime })
}

/// The picture, sound or video that begins with `head`, if it is one.
pub fn media(head: &[u8]) -> Option<Sniffed> {
    let starts = |magic: &[u8]| head.starts_with(magic);
    let at = |offset: usize, magic: &[u8]| head.len() >= offset + magic.len() && &head[offset..offset + magic.len()] == magic;
    if starts(b"\x89PNG\r\n\x1a\n") {
        return found(Kind::Image, "image/png");
    }
    if starts(&[0xFF, 0xD8, 0xFF]) {
        return found(Kind::Image, "image/jpeg");
    }
    if starts(b"GIF87a") || starts(b"GIF89a") {
        return found(Kind::Image, "image/gif");
    }
    if starts(b"RIFF") && at(8, b"WEBP") {
        return found(Kind::Image, "image/webp");
    }
    if starts(b"RIFF") && at(8, b"WAVE") {
        return found(Kind::Audio, "audio/wav");
    }
    if starts(b"II*\0") || starts(b"MM\0*") {
        return found(Kind::Image, "image/tiff");
    }
    // A bitmap's header: `BM`, then the size of the DIB header that follows
    // the 14 bytes of the file header, which is one of a few values.
    if starts(b"BM") && head.len() >= 18 && matches!(u32::from_le_bytes([head[14], head[15], head[16], head[17]]), 12 | 40 | 52 | 56 | 64 | 108 | 124) {
        return found(Kind::Image, "image/bmp");
    }
    if starts(b"fLaC") {
        return found(Kind::Audio, "audio/flac");
    }
    if starts(b"OggS") {
        return found(Kind::Audio, "audio/ogg");
    }
    if starts(b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")) {
        return found(Kind::Audio, "audio/aiff");
    }
    if starts(b"ID3") {
        return found(Kind::Audio, "audio/mpeg");
    }
    // A frame header: eleven bits of sync. Its layer bits are 00 for AAC's
    // ADTS, which is not MP3 (and is not what a frame of layer I-III is).
    if head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0 {
        let layer = head[1] & 0x06;
        let version = head[1] & 0x18;
        if layer == 0 && head[1] & 0xF0 == 0xF0 {
            return found(Kind::Audio, "audio/aac");
        }
        if layer != 0 && version != 0x08 {
            return found(Kind::Audio, "audio/mpeg");
        }
    }
    if starts(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return found(Kind::Video, "video/webm");
    }
    if at(4, b"ftyp") && head.len() >= 12 {
        return match &head[8..12] {
            b"M4A " | b"M4B " | b"F4A " => found(Kind::Audio, "audio/mp4"),
            b"qt  " => found(Kind::Video, "video/quicktime"),
            // A phone's picture: a picture, which the copy a model is shown is made from (`ImageCopies`).
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1" => found(Kind::Image, "image/heic"),
            b"avif" | b"avis" => found(Kind::Image, "image/avif"),
            _ => found(Kind::Video, "video/mp4"),
        };
    }
    None
}

/// What the file that begins with `head` is. `whole`: `head` is the whole file
/// (a text cut in the middle of a character is still a text when it is not).
/// `name` says only which text a text is.
pub fn sniff(head: &[u8], whole: bool, name: &str) -> Sniffed {
    if let Some(media) = media(head) {
        return media;
    }
    if head.starts_with(b"%PDF-") {
        return Sniffed { kind: Kind::Document, mime: "application/pdf" };
    }
    if is_text(head, whole) {
        return Sniffed { kind: Kind::Text, mime: text_type(name) };
    }
    Sniffed { kind: Kind::Document, mime: "application/octet-stream" }
}

/// Whether `head` reads as text: UTF-8 (a character the cut ended in the middle
/// of aside), and no control character but the ones text has (tab, line ends,
/// form feed, escape).
fn is_text(head: &[u8], whole: bool) -> bool {
    let valid = match std::str::from_utf8(head) {
        Ok(_) => true,
        // A character the cut ended in the middle of.
        Err(error) => !whole && error.error_len().is_none(),
    };
    valid && !head.iter().any(|byte| matches!(byte, 0x00..=0x08 | 0x0E..=0x1A | 0x1C..=0x1F | 0x7F))
}

/// Which text a file of the name `name` is. Nothing a browser would run or draw
/// as a page (HTML, SVG): those are plain text here.
fn text_type(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "csv" => "text/csv",
        "tsv" => "text/tab-separated-values",
        "json" => "application/json",
        "md" | "markdown" => "text/markdown",
        _ => "text/plain",
    }
}

/// A content type a tool gave, as it is kept: `type/subtype` in lower case, of
/// the characters a type has, no longer than a type is; anything else (a
/// parameter, a line end) is `application/octet-stream`. It goes back out in a
/// header, so nothing of a tool's own words rides there.
pub fn clean_mime(mime: &str) -> String {
    let mime = mime.trim().to_ascii_lowercase();
    let token = |part: &str| !part.is_empty() && part.len() <= 64 && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&byte));
    match mime.split_once('/') {
        Some((kind, subtype)) if token(kind) && token(subtype) => mime,
        _ => "application/octet-stream".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_of(head: &[u8]) -> (Kind, &'static str) {
        let sniffed = sniff(head, true, "x");
        (sniffed.kind, sniffed.mime)
    }

    #[test]
    fn pictures_sound_and_video_are_known_by_their_first_bytes() {
        assert_eq!(kind_of(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), (Kind::Image, "image/png"));
        assert_eq!(kind_of(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10]), (Kind::Image, "image/jpeg"));
        assert_eq!(kind_of(b"RIFF\x24\0\0\0WEBPVP8 "), (Kind::Image, "image/webp"));
        assert_eq!(kind_of(b"\0\0\0\x20ftypheic\0\0\0\0"), (Kind::Image, "image/heic"));
        assert_eq!(kind_of(b"RIFF\x24\0\0\0WAVEfmt "), (Kind::Audio, "audio/wav"));
        assert_eq!(kind_of(b"ID3\x04\0\0\0\0\0\0"), (Kind::Audio, "audio/mpeg"));
        assert_eq!(kind_of(b"\0\0\0\x20ftypisom\0\0\x02\0"), (Kind::Video, "video/mp4"));
        assert_eq!(kind_of(b"%PDF-1.7\n"), (Kind::Document, "application/pdf"));
    }

    /// A text is a text whatever it is called, and which text it is goes by its
    /// name; what is not a text is a document whatever it is called.
    #[test]
    fn a_text_is_its_bytes_and_its_name_says_only_which() {
        assert_eq!(sniff(b"a,b\n1,2\n", true, "data.CSV").mime, "text/csv");
        assert_eq!(sniff("日本語のメモ\n".as_bytes(), true, "note").mime, "text/plain");
        assert_eq!(sniff(b"<html><script>alert(1)</script>", true, "page.html"), Sniffed { kind: Kind::Text, mime: "text/plain" }, "a page is plain text here");
        assert_eq!(sniff(b"<svg onload=x>", true, "a.svg").mime, "text/plain");
        assert_eq!(sniff(b"PK\x03\x04\x14\0", true, "book.csv"), Sniffed { kind: Kind::Document, mime: "application/octet-stream" }, "a name does not make a zip a table");
        assert_eq!(sniff(b"MZ\x90\0\x03", true, "photo.png").kind, Kind::Document, "nor a program a picture");
        assert_eq!(sniff(b"", true, "empty.txt").kind, Kind::Text);
        let cut = "あ".as_bytes();
        assert_eq!(sniff(&cut[..2], false, "x").kind, Kind::Text, "a head cut in the middle of a character");
        assert_eq!(sniff(&cut[..2], true, "x").kind, Kind::Document, "a whole file that ends in half a character");
    }

    #[test]
    fn a_tools_type_is_one_type_or_none() {
        assert_eq!(clean_mime(" Image/PNG "), "image/png");
        assert_eq!(clean_mime("image/svg+xml"), "image/svg+xml");
        for bad in ["text/html; charset=utf-8", "text/html\r\nSet-Cookie: x", "nonsense", "/x", "a/", &format!("a/{}", "b".repeat(65))] {
            assert_eq!(clean_mime(bad), "application/octet-stream", "{bad:?}");
        }
    }

    #[test]
    fn kinds_have_one_spelling() {
        for kind in [Kind::Image, Kind::Audio, Kind::Video, Kind::Text, Kind::Document] {
            assert_eq!(Kind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!((Kind::Audio.row_kind(), Kind::Image.row_kind(), Kind::Text.row_kind()), ("document", "image", "text"));
    }
}
