//! What a file is, from its first bytes (ai-router-2026-11-01.md section 8).
//!
//! The router takes a file only for the work it does on it: sound to
//! transcribe, separate or cover, a picture to read, to find faces in, to
//! embed or to enlarge. The kind a caller says (a file name, a content type) is
//! not believed: the bytes are looked at, and a file that is none of these is
//! refused. What is sniffed here is also what the services are sent, so a file
//! that is "audio" was at least the start of one.

use serde::Serialize;

/// The most bytes [`sniff`] reads.
pub const HEAD_BYTES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Audio,
    Video,
    Image,
    /// Only what a job writes (a score); an upload is never text.
    Text,
    /// Only what a job writes (a 3D mesh, glb or obj): an upload is never a
    /// model, since no service reads one and `sniff` does not know its bytes.
    Model,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Audio => "audio",
            Kind::Video => "video",
            Kind::Image => "image",
            Kind::Text => "text",
            Kind::Model => "model",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "audio" => Kind::Audio,
            "video" => Kind::Video,
            "image" => Kind::Image,
            "text" => Kind::Text,
            "model" => Kind::Model,
            _ => return None,
        })
    }

    /// Whether a file of this kind has sound for a transcription (a video
    /// has a sound track; ffmpeg finds it).
    pub fn has_sound(self) -> bool {
        matches!(self, Kind::Audio | Kind::Video)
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

/// The kind and the content type of the file that begins with `head`, or none
/// when it is not one the router works on.
pub fn sniff(head: &[u8]) -> Option<Sniffed> {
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
        // A picture in this container (HEIC, AVIF) is not one the services read.
        return match &head[8..12] {
            b"M4A " | b"M4B " | b"F4A " => found(Kind::Audio, "audio/mp4"),
            b"qt  " => found(Kind::Video, "video/quicktime"),
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1" | b"avif" | b"avis" => None,
            _ => found(Kind::Video, "video/mp4"),
        };
    }
    None
}

/// The extension a file of the content type `mime` (one of [`sniff`]'s)
/// is called by when it is sent on: the services pick a decoder by the name
/// of what they get.
pub fn extension(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/tiff" => "tiff",
        "image/bmp" => "bmp",
        "audio/wav" => "wav",
        "audio/flac" => "flac",
        "audio/ogg" => "ogg",
        "audio/aiff" => "aiff",
        "audio/mpeg" => "mp3",
        "audio/aac" => "aac",
        "audio/mp4" => "m4a",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/mp4" => "mp4",
        "text/vnd.abc" => "abc",
        "model/gltf-binary" => "glb",
        "model/obj" => "obj",
        _ => "bin",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_of(head: &[u8]) -> Option<(Kind, &'static str)> {
        sniff(head).map(|sniffed| (sniffed.kind, sniffed.mime))
    }

    #[test]
    fn the_pictures_the_services_read_are_known_by_their_first_bytes() {
        assert_eq!(kind_of(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), Some((Kind::Image, "image/png")));
        assert_eq!(kind_of(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10]), Some((Kind::Image, "image/jpeg")));
        assert_eq!(kind_of(b"GIF89a\x01\0\x01\0"), Some((Kind::Image, "image/gif")));
        assert_eq!(kind_of(b"RIFF\x24\0\0\0WEBPVP8 "), Some((Kind::Image, "image/webp")));
        assert_eq!(kind_of(b"II*\0\x08\0\0\0"), Some((Kind::Image, "image/tiff")));
        let mut bmp = b"BM".to_vec();
        bmp.extend_from_slice(&[0; 12]);
        bmp.extend_from_slice(&40u32.to_le_bytes());
        assert_eq!(kind_of(&bmp), Some((Kind::Image, "image/bmp")));
        assert_eq!(kind_of(b"BM is only two letters of a name"), None, "a bitmap has a header after them");
    }

    #[test]
    fn sound_and_video_are_told_apart_by_their_containers() {
        assert_eq!(kind_of(b"RIFF\x24\0\0\0WAVEfmt "), Some((Kind::Audio, "audio/wav")));
        assert_eq!(kind_of(b"fLaC\0\0\0\"\x10\0"), Some((Kind::Audio, "audio/flac")));
        assert_eq!(kind_of(b"OggS\0\x02\0\0\0\0\0\0"), Some((Kind::Audio, "audio/ogg")));
        assert_eq!(kind_of(b"ID3\x04\0\0\0\0\0\0"), Some((Kind::Audio, "audio/mpeg")));
        assert_eq!(kind_of(&[0xFF, 0xFB, 0x90, 0x00]), Some((Kind::Audio, "audio/mpeg")), "a layer III frame");
        assert_eq!(kind_of(&[0xFF, 0xF1, 0x50, 0x80]), Some((Kind::Audio, "audio/aac")), "an ADTS frame");
        assert_eq!(kind_of(&[0xFF, 0xE9, 0x90, 0x00]), None, "a reserved version");
        assert_eq!(kind_of(b"FORM\0\0\0\x20AIFFCOMM"), Some((Kind::Audio, "audio/aiff")));
        assert_eq!(kind_of(&[0x1A, 0x45, 0xDF, 0xA3, 0x01, 0, 0, 0]), Some((Kind::Video, "video/webm")));
        assert_eq!(kind_of(b"\0\0\0\x20ftypM4A \0\0\0\0"), Some((Kind::Audio, "audio/mp4")));
        assert_eq!(kind_of(b"\0\0\0\x20ftypisom\0\0\x02\0"), Some((Kind::Video, "video/mp4")));
        assert_eq!(kind_of(b"\0\0\0\x14ftypqt  \0\0\0\0"), Some((Kind::Video, "video/quicktime")));
    }

    #[test]
    fn what_the_services_do_not_read_is_none() {
        for head in [&b"MZ\x90\0\x03\0\0\0"[..], b"#!/bin/sh\n", b"<html><body>", b"PK\x03\x04\x14\0", b"%PDF-1.7\n", b"", b"\0\0\0\x20ftypheic\0\0\0\0", b"\0\0\0\x20ftypavif\0\0\0\0"] {
            assert_eq!(kind_of(head), None, "{head:?}");
        }
    }

    #[test]
    fn every_kind_of_file_has_an_extension() {
        for head in [&b"\x89PNG\r\n\x1a\n"[..], &[0xFF, 0xD8, 0xFF, 0xE0], b"GIF89a", b"RIFF\0\0\0\0WEBP", b"II*\0", b"RIFF\0\0\0\0WAVE", b"fLaC", b"OggS", b"ID3\x04", &[0xFF, 0xF1, 0x50, 0x80], b"FORM\0\0\0\0AIFF", &[0x1A, 0x45, 0xDF, 0xA3], b"\0\0\0\x20ftypM4A ", b"\0\0\0\x20ftypisom", b"\0\0\0\x14ftypqt  "] {
            let sniffed = sniff(head).unwrap_or_else(|| panic!("{head:?}"));
            assert_ne!(extension(sniffed.mime), "bin", "{}", sniffed.mime);
        }
    }

    #[test]
    fn kinds_have_one_spelling() {
        for kind in [Kind::Audio, Kind::Video, Kind::Image, Kind::Text, Kind::Model] {
            assert_eq!(Kind::parse(kind.as_str()), Some(kind));
        }
        assert!(Kind::Video.has_sound() && Kind::Audio.has_sound() && !Kind::Image.has_sound() && !Kind::Model.has_sound());
    }

    /// A 3D model is what a job writes, never what a file's first bytes say: a
    /// glb's `glTF` header and an obj's text are not sniffed, so an upload of one is
    /// refused like any file the services do not read; the names of a model's
    /// files are known.
    #[test]
    fn a_model_is_a_job_output_and_never_sniffed() {
        assert_eq!(kind_of(b"glTF\x02\0\0\0\x14\0\0\0"), None);
        assert_eq!(kind_of(b"# Wavefront\nv 0 0 0\n"), None);
        assert_eq!((extension("model/gltf-binary"), extension("model/obj")), ("glb", "obj"));
    }
}
