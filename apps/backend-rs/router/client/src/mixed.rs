//! A `multipart/mixed` body read as it arrives (the answer of `POST /v1/jobs`).
//!
//! The router frames its parts as `--B\r\n<headers>\r\n\r\n<body>\r\n--B\r\n...--B--\r\n`, with a
//! boundary of its own that no body holds. [`Mixed::push`] takes the pieces of the body as they come,
//! in any size (a piece may end anywhere, inside a header or a delimiter), and says what they made:
//! the head of a part, the pieces of its body, its end, and the end of all.

use bytes::Bytes;

/// The most a part's head may be (the router's are a few hundred bytes).
const HEAD_MAX_BYTES: usize = 64 * 1024;

/// What the body made of the pieces it was given.
#[derive(Debug, PartialEq)]
pub(crate) enum Piece {
    /// A part begins: its headers, by name (lower case) and value.
    Head(Vec<(String, String)>),
    /// A piece of the part's body.
    Body(Bytes),
    /// The part's body is over.
    PartEnd,
    /// The closing delimiter: nothing follows.
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Opening,
    AfterDelimiter,
    Headers,
    Body,
    Done,
}

pub(crate) struct Mixed {
    /// `--B`
    opening: Vec<u8>,
    /// `\r\n--B`
    between: Vec<u8>,
    buffer: Vec<u8>,
    state: State,
}

impl Mixed {
    pub(crate) fn new(boundary: &str) -> Self {
        let opening = format!("--{boundary}").into_bytes();
        let mut between = b"\r\n".to_vec();
        between.extend_from_slice(&opening);
        Self { opening, between, buffer: Vec::new(), state: State::Opening }
    }

    /// Whether the closing delimiter was read.
    pub(crate) fn is_over(&self) -> bool {
        self.state == State::Done
    }


    pub(crate) fn push(&mut self, data: &[u8]) -> Result<Vec<Piece>, String> {
        self.buffer.extend_from_slice(data);
        let mut made = Vec::new();
        loop {
            match self.state {
                State::Done => {
                    self.buffer.clear();
                    return Ok(made);
                }
                State::Opening => {
                    if self.buffer.len() < self.opening.len() {
                        return Ok(made);
                    }
                    if !self.buffer.starts_with(&self.opening) {
                        return Err("the answer does not begin with its boundary".to_string());
                    }
                    self.buffer.drain(..self.opening.len());
                    self.state = State::AfterDelimiter;
                }
                State::AfterDelimiter => {
                    if self.buffer.len() < 2 {
                        return Ok(made);
                    }
                    if self.buffer.starts_with(b"--") {
                        self.state = State::Done;
                        made.push(Piece::End);
                    } else if self.buffer.starts_with(b"\r\n") {
                        self.buffer.drain(..2);
                        self.state = State::Headers;
                    } else {
                        return Err("a boundary is followed by neither a line break nor `--`".to_string());
                    }
                }
                State::Headers => {
                    let Some(at) = find(&self.buffer, b"\r\n\r\n") else {
                        if self.buffer.len() > HEAD_MAX_BYTES {
                            return Err("a part's head does not end".to_string());
                        }
                        return Ok(made);
                    };
                    let head = String::from_utf8_lossy(&self.buffer[..at]).into_owned();
                    self.buffer.drain(..at + 4);
                    let headers = head
                        .split("\r\n")
                        .filter_map(|line| line.split_once(':'))
                        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
                        .collect();
                    made.push(Piece::Head(headers));
                    self.state = State::Body;
                }
                State::Body => {
                    if let Some(at) = find(&self.buffer, &self.between) {
                        if at > 0 {
                            made.push(Piece::Body(Bytes::copy_from_slice(&self.buffer[..at])));
                        }
                        self.buffer.drain(..at + self.between.len());
                        made.push(Piece::PartEnd);
                        self.state = State::AfterDelimiter;
                        continue;
                    }
                    // What cannot be the start of a delimiter yet is the body's.
                    let safe = self.buffer.len().saturating_sub(self.between.len() - 1);
                    if safe > 0 {
                        made.push(Piece::Body(Bytes::copy_from_slice(&self.buffer[..safe])));
                        self.buffer.drain(..safe);
                    }
                    return Ok(made);
                }
            }
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer() -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(b"--B1\r\nContent-Type: application/json\r\n\r\n{\"type\":\"heartbeat\"}\r\n");
        body.extend_from_slice(b"--B1\r\nContent-Type: audio/wav\r\nX-AI-Output-Meta: {\"name\":\"a\"}\r\n\r\nRIFF\r\n--B\r\n--B2-not\r\nxx\r\n");
        body.extend_from_slice(b"--B1\r\nContent-Type: text/plain\r\n\r\n\r\n--B1--\r\n");
        body
    }

    fn collect(pieces: Vec<Piece>, into: &mut Vec<Piece>) {
        for piece in pieces {
            // Bodies are joined: how they were cut is not what is meant.
            match (piece, into.last_mut()) {
                (Piece::Body(more), Some(Piece::Body(held))) => {
                    let mut joined = held.to_vec();
                    joined.extend_from_slice(&more);
                    *held = Bytes::from(joined);
                }
                (piece, _) => into.push(piece),
            }
        }
    }

    /// The parts are the same however the answer is cut: in one piece, byte by byte, or in threes.
    #[test]
    fn parts_are_read_however_the_answer_is_cut() {
        let whole = answer();
        let mut reference = Vec::new();
        let mut mixed = Mixed::new("B1");
        let pieces = mixed.push(&whole).unwrap();
        collect(pieces, &mut reference);
        assert!(mixed.is_over());
        assert_eq!(reference.len(), 9, "{reference:?}");
        assert_eq!(reference[4], Piece::Body(Bytes::from_static(b"RIFF\r\n--B\r\n--B2-not\r\nxx")), "a body may hold a near miss of the boundary");
        for size in [1, 2, 3, 7, 64] {
            let mut got = Vec::new();
            let mut mixed = Mixed::new("B1");
            for chunk in whole.chunks(size) {
                let pieces = mixed.push(chunk).unwrap();
                collect(pieces, &mut got);
            }
            assert_eq!(got, reference, "cut by {size}");
            assert!(mixed.is_over());
        }
    }

    #[test]
    fn an_answer_that_is_not_the_router_s_is_refused() {
        assert!(Mixed::new("B1").push(b"<html>a proxy's page</html>").is_err());
    }
}
