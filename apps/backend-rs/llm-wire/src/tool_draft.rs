//! A file-writing tool call while the model is still writing its arguments
//! (chat-features-2026-10-22.md B).
//!
//! A `write_file` call is one long JSON string the model produces token by
//! token, and the card for it used to appear only when the whole call had
//! been read. The stream readers of the OpenAI-compatible and Anthropic
//! wires feed the argument fragments to a [`DraftScan`]; what comes out is
//! a [`ToolDraft`]: which file, how many lines and bytes so far. The body
//! itself is never sent on.
//!
//! The scan is a small state machine over the JSON text, not a parser: the
//! text is incomplete until the call ends, and a string left open still
//! counts its newlines.

use std::sync::Arc;
use std::time::{Duration, Instant};

/// The harness's file-writing tools, which a call drafts when its caller names
/// none ([`Drafted::harness_files`]). The names are the chat's, not the wire's:
/// they go when the last caller that leans on them (the frozen copy of the
/// harness, and AI-Router's compatible API) names its own or goes, in A1
/// (chat-product-split-l2a-2026-11-08.md).
const HARNESS_FILES: [&str; 3] = ["write_file", "edit_file_replace", "edit_file_lines"];

/// The tools whose arguments are a file's text, as the caller names them. The
/// same set decides which calls get a draft as their arguments stream in, and
/// which get `eager_input_streaming` on the Anthropic wire (without it that API
/// holds the arguments back until they are done). The tools are the caller's:
/// the wire names none of its own. [`Default`] drafts nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drafted(Arc<[String]>);

impl Drafted {
    /// The tools named by `names`.
    pub fn of<S: Into<String>>(names: impl IntoIterator<Item = S>) -> Self {
        Self(names.into_iter().map(Into::into).collect())
    }

    /// The harness's file-writing tools: what the calls that take no set
    /// draft (`StreamAccumulator::new`, `convert_tools`, `build_chat_body`,
    /// `LlmClient::new`), until A1 (chat-product-split-l2a-2026-11-08.md).
    pub fn harness_files() -> Self {
        Self::of(HARNESS_FILES)
    }

    pub fn contains(&self, tool: &str) -> bool {
        self.0.iter().any(|name| name == tool)
    }
}

/// The argument names that say which file, in the order the tools read them
/// (`write_file_destination`).
const TARGET_KEYS: [&str; 3] = ["target", "path", "file"];

/// Longest file name kept for the draft card.
const MAX_TARGET_CHARS: usize = 512;

/// Where a call stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDraft {
    /// The call's slot in the reply (the stream's own index).
    pub index: u64,
    pub tool: String,
    /// The file, once its value has been read in full.
    pub target: Option<String>,
    /// Newlines written so far inside the arguments' strings.
    pub lines: usize,
    pub bytes: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum State {
    /// Outside a string.
    #[default]
    Plain,
    /// Inside the string of a key at depth 1.
    Key,
    /// Inside a string value at depth 1.
    Value,
    /// Inside a string that is neither (a nested one).
    Other,
}

/// Reads one call's arguments as they arrive.
#[derive(Debug, Default)]
pub struct DraftScan {
    state: State,
    depth: usize,
    escaped: bool,
    /// The key just read at depth 1, which the next string value belongs to.
    key: String,
    reading_key: String,
    value: String,
    lines: usize,
    bytes: usize,
    target: Option<String>,
}

impl DraftScan {
    pub fn lines(&self) -> usize {
        self.lines
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// Take in the next fragment of the arguments.
    pub fn push(&mut self, fragment: &str) {
        self.bytes += fragment.len();
        let mut state = self.state;
        for c in fragment.chars() {
            match state {
                State::Plain => match c {
                    '"' => {
                        state = if self.depth == 1 && self.key.is_empty() { State::Key } else if self.depth == 1 { State::Value } else { State::Other };
                        self.reading_key.clear();
                        self.value.clear();
                    }
                    '{' | '[' => {
                        self.depth += 1;
                        self.key.clear();
                    }
                    '}' | ']' => {
                        self.depth = self.depth.saturating_sub(1);
                        self.key.clear();
                    }
                    ',' if self.depth == 1 => self.key.clear(),
                    _ => {}
                },
                State::Key | State::Value | State::Other => {
                    if self.escaped {
                        self.escaped = false;
                        match c {
                            'n' => self.lines += 1,
                            // A `\uXXXX` or an escaped quote keeps its raw letters out of the
                            // target: only the common escapes are folded in.
                            '"' | '\\' | '/' => self.take(state, c),
                            _ => {}
                        }
                        continue;
                    }
                    match c {
                        '\\' => self.escaped = true,
                        '"' => {
                            if state == State::Key {
                                self.key = std::mem::take(&mut self.reading_key);
                            } else if state == State::Value {
                                if TARGET_KEYS.contains(&self.key.as_str()) && self.target.is_none() && !self.value.is_empty() {
                                    self.target = Some(std::mem::take(&mut self.value));
                                }
                                self.key.clear();
                            }
                            state = State::Plain;
                        }
                        '\n' => {
                            self.lines += 1;
                            self.take(state, c);
                        }
                        _ => self.take(state, c),
                    }
                }
            }
        }
        self.state = state;
    }

    fn take(&mut self, state: State, c: char) {
        match state {
            State::Key if self.reading_key.chars().count() < 64 => self.reading_key.push(c),
            State::Value if TARGET_KEYS.contains(&self.key.as_str()) && self.value.chars().count() < MAX_TARGET_CHARS => self.value.push(c),
            _ => {}
        }
    }
}

/// Lets a draft through when it has news, not more than [`BURST`] times in
/// [`WINDOW`] for one call: a model writing a file at 80 tokens a second
/// would otherwise send an event per token.
#[derive(Debug, Default)]
pub struct DraftThrottle {
    sent: std::collections::HashMap<u64, Sent>,
}

#[derive(Debug)]
struct Sent {
    at: Vec<Instant>,
    lines: usize,
    target: bool,
}

const WINDOW: Duration = Duration::from_secs(1);
const BURST: usize = 4;

impl DraftThrottle {
    /// Whether `draft` goes out now. It does when the call is new, when its
    /// file name has just been read, or when its line count changed and the
    /// window has room.
    pub fn allows(&mut self, draft: &ToolDraft, now: Instant) -> bool {
        let sent = match self.sent.get_mut(&draft.index) {
            Some(sent) => sent,
            None => {
                self.sent.insert(draft.index, Sent { at: vec![now], lines: draft.lines, target: draft.target.is_some() });
                return true;
            }
        };
        sent.at.retain(|at| now.duration_since(*at) < WINDOW);
        let named = draft.target.is_some() && !sent.target;
        let moved = draft.lines != sent.lines;
        // Its file name goes out whatever the window holds; a line count only when there is room.
        if !named && (!moved || sent.at.len() >= BURST) {
            return false;
        }
        sent.at.push(now);
        sent.lines = draft.lines;
        sent.target = draft.target.is_some();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(fragments: &[&str]) -> DraftScan {
        let mut scan = DraftScan::default();
        for fragment in fragments {
            scan.push(fragment);
        }
        scan
    }

    #[test]
    fn it_counts_the_newlines_of_the_text_so_far() {
        let one = scan(&[r#"{"target":"/a/b.md","content":"one\ntwo\nth"#]);
        assert_eq!((one.lines(), one.target()), (2, Some("/a/b.md")));
        // A raw newline inside a string counts too; one between tokens does not.
        let raw = scan(&["{\n \"path\": \"/x\",\n \"content\": \"a\nb"]);
        assert_eq!((raw.lines(), raw.target()), (1, Some("/x")));
    }

    #[test]
    fn it_reads_the_target_through_escapes_and_split_fragments() {
        let scan = scan(&["{\"tar", "get\": \"/q\\\"uo", "te\\\\d.txt\", \"cont", "ent\":\"x\\"]);
        assert_eq!(scan.target(), Some("/q\"uote\\d.txt"));
        assert_eq!(scan.lines(), 0, "the backslash that opens an escape is not a newline yet");
    }

    #[test]
    fn it_leaves_a_nested_value_and_a_second_target_alone() {
        let scan = scan(&[r#"{"options":{"path":"/nested"},"content":"a\nb","target":"/real.md"}"#]);
        assert_eq!(scan.target(), Some("/real.md"));
        assert_eq!(scan.lines(), 1);
        // The value of "content" is not read as a name even when it is first.
        let early = scan_of(r#"{"content":"/looks/like/a/path","target":"/t"}"#);
        assert_eq!(early.target(), Some("/t"));
    }

    fn scan_of(text: &str) -> DraftScan {
        scan(&[text])
    }

    #[test]
    fn the_target_is_not_known_before_its_closing_quote() {
        assert_eq!(scan(&[r#"{"target":"/a/b"#]).target(), None);
    }

    /// The harness's set, which the calls that take none draft: its
    /// file-writing tools only.
    #[test]
    fn only_the_file_writing_tools_get_a_draft() {
        let harness = Drafted::harness_files();
        assert!(["write_file", "edit_file_replace", "edit_file_lines"].iter().all(|tool| harness.contains(tool)));
        assert!(!harness.contains("read_file") && !harness.contains("run_code"));
    }

    /// The tools drafted are the caller's: those it names, and none by default.
    #[test]
    fn a_caller_names_the_tools_it_drafts() {
        let drafted = Drafted::of(["save_note"]);
        assert!(drafted.contains("save_note") && !drafted.contains("write_file"));
        assert!(!Drafted::default().contains("write_file"), "the default drafts nothing");
    }

    #[test]
    fn the_throttle_lets_four_a_second_and_only_when_the_lines_moved() {
        let mut throttle = DraftThrottle::default();
        let start = Instant::now();
        let draft = |lines: usize, target: Option<&str>| ToolDraft { index: 0, tool: "write_file".into(), target: target.map(str::to_string), lines, bytes: lines * 10 };
        assert!(throttle.allows(&draft(0, None), start), "a new call");
        assert!(!throttle.allows(&draft(0, None), start), "nothing new");
        assert!(throttle.allows(&draft(0, Some("/a")), start), "its file is known now");
        assert!(throttle.allows(&draft(1, Some("/a")), start));
        assert!(throttle.allows(&draft(2, Some("/a")), start));
        assert!(!throttle.allows(&draft(3, Some("/a")), start), "the fifth in the window waits");
        assert!(throttle.allows(&draft(4, Some("/a")), start + Duration::from_millis(1100)), "the window has passed");
        // Another call has its own window.
        let other = ToolDraft { index: 1, ..draft(1, Some("/b")) };
        assert!(throttle.allows(&other, start));
    }
}
