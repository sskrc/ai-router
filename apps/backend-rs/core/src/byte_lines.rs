//! Line-oriented streams (SSE, NDJSON) cut into lines while still bytes.
//!
//! A network chunk can end in the middle of a UTF-8 character. Decoding each
//! chunk on its own turned such a character into two replacement characters
//! — Japanese from a streaming model came out garbled at random points
//! (PA-50). Cutting at the newline first and decoding whole lines cannot
//! split a character, since `\n` never occurs inside one.

/// The longest line taken before the stream is cut off. A model's SSE or
/// NDJSON line carries one delta, or at most one whole tool call; nothing
/// honest comes near this, while a line that never ends would otherwise grow
/// until the process ran out of memory (security-review-2026-10-10.md SD-23).
pub const DEFAULT_MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

/// A line that went past the limit before its newline came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineTooLong {
    pub max: usize,
}

impl std::fmt::Display for LineTooLong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a line of the stream is longer than {} bytes", self.max)
    }
}

#[derive(Debug)]
pub struct ByteLineBuffer {
    pending: Vec<u8>,
    max_line: usize,
}

impl Default for ByteLineBuffer {
    fn default() -> Self {
        Self::with_max_line(DEFAULT_MAX_LINE_BYTES)
    }
}

impl ByteLineBuffer {
    pub fn with_max_line(max_line: usize) -> Self {
        Self { pending: Vec::new(), max_line }
    }

    /// Add a chunk; the complete lines it finished, without `\n` / `\r\n`.
    /// A line that would pass the limit (counted before its newline) is an
    /// error, and nothing past the limit is kept: the chunk is looked at in
    /// place, so one huge chunk cannot grow the buffer either.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<String>, LineTooLong> {
        let too_long = LineTooLong { max: self.max_line };
        let mut lines = Vec::new();
        let mut rest = bytes;
        while let Some(offset) = rest.iter().position(|byte| *byte == b'\n') {
            if self.pending.len() + offset > self.max_line {
                return Err(too_long);
            }
            self.pending.extend_from_slice(&rest[..offset]);
            rest = &rest[offset + 1..];
            let line = std::mem::take(&mut self.pending);
            let line = line.strip_suffix(b"\r").unwrap_or(&line);
            lines.push(String::from_utf8_lossy(line).into_owned());
        }
        if self.pending.len() + rest.len() > self.max_line {
            return Err(too_long);
        }
        self.pending.extend_from_slice(rest);
        Ok(lines)
    }

    /// The last line, when the stream ended without a newline after it.
    pub fn finish(&mut self) -> Option<String> {
        if self.pending.is_empty() {
            return None;
        }
        let rest = std::mem::take(&mut self.pending);
        let rest = rest.strip_suffix(b"\r").unwrap_or(&rest);
        Some(String::from_utf8_lossy(rest).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_split_between_chunks_survives() {
        let text = "data: 日本語\r\ndata: 二行目\n";
        let bytes = text.as_bytes();
        // Cut inside the second byte of 本.
        let cut = text.find('本').unwrap() + 1;
        let mut buffer = ByteLineBuffer::default();
        let mut lines = buffer.push(&bytes[..cut]).unwrap();
        assert!(lines.is_empty());
        lines.extend(buffer.push(&bytes[cut..]).unwrap());
        assert_eq!(lines, ["data: 日本語", "data: 二行目"]);
        assert_eq!(buffer.finish(), None);
        assert!(buffer.push(b"tail").unwrap().is_empty());
        assert_eq!(buffer.finish().as_deref(), Some("tail"));
    }

    /// SD-23: a line with no end is cut off at the limit instead of growing,
    /// whether it comes in small pieces or in one chunk; a line of exactly
    /// the limit, and many short lines in one chunk, are fine.
    #[test]
    fn a_line_without_an_end_stops_at_the_limit() {
        let mut buffer = ByteLineBuffer::with_max_line(10);
        assert!(buffer.push(b"01234").unwrap().is_empty());
        assert!(buffer.push(b"56789").unwrap().is_empty());
        assert_eq!(buffer.push(b"x"), Err(LineTooLong { max: 10 }));

        let mut buffer = ByteLineBuffer::with_max_line(10);
        assert_eq!(buffer.push(&[b'a'; 11]), Err(LineTooLong { max: 10 }));
        assert!(buffer.pending.len() <= 10);

        // The newline ends a line of exactly ten; the next one is its own.
        let mut buffer = ByteLineBuffer::with_max_line(10);
        let lines = buffer.push(b"0123456789\nabc\r\nlast").unwrap();
        assert_eq!(lines, ["0123456789", "abc"]);
        assert_eq!(buffer.finish().as_deref(), Some("last"));

        // A long line finished inside one chunk is refused as well.
        let mut buffer = ByteLineBuffer::with_max_line(10);
        assert!(buffer.push(b"short\n01234567890\n").is_err());
    }
}
