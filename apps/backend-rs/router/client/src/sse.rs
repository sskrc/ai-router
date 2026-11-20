//! A server-sent-events body read as it arrives (the router's `stream: true` answers).
//!
//! [`Sse::push`] takes the pieces of the body in any size and gives the frames it completed: the
//! `event:` name if there was one, and the `data:` lines joined with a line break. Comment lines
//! (`: ...`) and a frame with no data are passed over, as every SSE reader does.

/// The most a frame may be before the stream is refused (a line that never ends).
const FRAME_MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Sse {
    buffer: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub event: Option<String>,
    pub data: String,
}

impl Sse {
    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<Vec<Frame>, String> {
        self.buffer.extend_from_slice(bytes);
        let mut frames = Vec::new();
        // A frame ends at an empty line: `\n\n`, `\r\n\r\n` or a mix.
        while let Some((end, skip)) = frame_end(&self.buffer) {
            let text = String::from_utf8_lossy(&self.buffer[..end]).into_owned();
            self.buffer.drain(..end + skip);
            let (mut event, mut data) = (None, Vec::new());
            for line in text.lines() {
                if line.starts_with(':') {
                    continue;
                }
                let (field, value) = line.split_once(':').unwrap_or((line, ""));
                let value = value.strip_prefix(' ').unwrap_or(value);
                match field {
                    "event" => event = Some(value.to_string()),
                    "data" => data.push(value.to_string()),
                    _ => {}
                }
            }
            if !data.is_empty() {
                frames.push(Frame { event, data: data.join("\n") });
            }
        }
        if self.buffer.len() > FRAME_MAX_BYTES {
            return Err("an event of the stream does not end".to_string());
        }
        Ok(frames)
    }
}

/// Where the first frame ends in `buffer`, and how many bytes of separator follow.
fn frame_end(buffer: &[u8]) -> Option<(usize, usize)> {
    let mut at = 0;
    while at < buffer.len() {
        if buffer[at] == b'\n' {
            if buffer.get(at + 1) == Some(&b'\n') {
                return Some((at, 2));
            }
            if buffer.get(at + 1) == Some(&b'\r') && buffer.get(at + 2) == Some(&b'\n') {
                return Some((at, 3));
            }
        }
        at += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_read_however_the_body_is_cut() {
        let body = b": a comment\n\nevent: transcript.text.delta\ndata: {\"delta\":\"a\"}\n\ndata: one\ndata: two\n\r\n\nevent: only-a-name\n\n";
        let whole = Sse::default().push(body).unwrap();
        assert_eq!(whole, vec![Frame { event: Some("transcript.text.delta".into()), data: "{\"delta\":\"a\"}".into() }, Frame { event: None, data: "one\ntwo".into() }]);
        for size in [1, 2, 5, 11] {
            let mut sse = Sse::default();
            let mut got = Vec::new();
            for chunk in body.chunks(size) {
                got.extend(sse.push(chunk).unwrap());
            }
            assert_eq!(got, whole, "cut by {size}");
        }
    }
}
