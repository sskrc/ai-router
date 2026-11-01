//! How the chat's file tools cut text into lines — one rule for all of them
//! (read_file's numbers, grep, edit_file_lines, the edit matcher, the
//! approval card's diff): a line ends at `\n`, `\r\n` is one ending, and a
//! lone `\r` is part of the line. read_file and grep (`str::lines`) worked
//! this way; edit_file_lines also broke lines at a lone `\r`, so the line
//! numbers it took were not the ones read_file had shown (PA-118).

/// The lines of `text` without their endings (`str::lines`).
pub fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

/// The lines of `text` with their endings kept; the last one has none
/// unless the text ends with a newline.
pub fn lines_with_endings(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// Where each line is: `(start, content_end, next_start)` in bytes, the
/// content ending before its `\n` / `\r\n`.
pub fn line_spans(text: &str) -> Vec<(usize, usize, usize)> {
    let mut spans = Vec::new();
    let mut start = 0usize;
    for line in text.split_inclusive('\n') {
        let next = start + line.len();
        let content = line
            .strip_suffix('\n')
            .map(|bare| bare.strip_suffix('\r').unwrap_or(bare))
            .unwrap_or(line);
        spans.push((start, start + content.len(), next));
        start = next;
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PA-118: every tool cuts the same lines, a lone `\r` included.
    #[test]
    fn a_lone_carriage_return_is_inside_a_line() {
        let text = "one\r\ntwo\rstill two\nthree";
        assert_eq!(lines(text), vec!["one", "two\rstill two", "three"]);
        assert_eq!(lines_with_endings(text), vec!["one\r\n", "two\rstill two\n", "three"]);
        let spans = line_spans(text);
        assert_eq!(spans.len(), 3);
        assert_eq!(&text[spans[1].0..spans[1].1], "two\rstill two");
        assert_eq!(&text[spans[0].0..spans[0].1], "one");
        assert_eq!(spans[2], (spans[1].2, text.len(), text.len()));
        assert!(lines("").is_empty() && lines_with_endings("").is_empty() && line_spans("").is_empty());
        assert_eq!(lines("a\n"), vec!["a"]);
    }
}
