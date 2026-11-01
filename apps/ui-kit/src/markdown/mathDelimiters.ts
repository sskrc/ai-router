// Code regions that math-delimiter rewriting must leave untouched. Unclosed
// fences (mid-stream chunks) match to the end of the string so their contents
// are never rewritten.
const CODE_SEGMENT_PATTERN = /```[\s\S]*?(?:```|$)|~~~[\s\S]*?(?:~~~|$)|`[^`\n]+`/g;

/**
 * Every `open ... close` of `text` made into `render(what is between them)`, the first closer that
 * leaves something between (at least one character) and, for `sameLine`, no line break.
 *
 * It is one pass over the text. The same rewriting as a lazy regular expression
 * (`/\\\[([\s\S]+?)\\\]/g`) searches to the end of the text from every opener that has no closer, so
 * a reply that is a long run of `\[` takes time that grows with the square of its length, once for
 * each chunk of a streamed answer (ai-router-security-review-2026-11-01.md U-2: 80,000 characters
 * took 0.4 s, 800,000 would take 40 s). Here an opener with no closer ends the search for the rest
 * of the text (a later opener has none either), and the closer and the line break found are kept
 * until the openers pass them.
 */
const replaceDelimited = (text: string, open: string, close: string, sameLine: boolean, render: (inside: string) => string): string => {
    let result = '';
    let cursor = 0;
    let search = 0;
    // The first closer at or after `closerFrom`, and the first line break at or after `breakFrom`; -1 none.
    let closer = -2;
    let closerFrom = -1;
    let lineBreak = -2;
    let breakFrom = -1;
    for (;;) {
        const start = text.indexOf(open, search);
        if (start === -1) break;
        const inside = start + open.length;
        if (closer !== -1 && (closer < inside + 1 || closerFrom > inside + 1)) {
            closerFrom = inside + 1;
            closer = text.indexOf(close, closerFrom);
        }
        if (closer === -1) break;
        if (sameLine) {
            if (lineBreak !== -1 && (lineBreak < inside || breakFrom > inside)) {
                breakFrom = inside;
                lineBreak = text.indexOf('\n', breakFrom);
            }
            if (lineBreak !== -1 && lineBreak < closer) {
                // This opener and the others of its line have their closer on another line.
                search = lineBreak + 1;
                continue;
            }
        }
        result += text.slice(cursor, start) + render(text.slice(inside, closer));
        cursor = closer + close.length;
        search = cursor;
    }
    return result + text.slice(cursor);
};

export const convertMathDelimiters = (text: string): string => {
    const display = replaceDelimited(text, '\\[', '\\]', false, (expression) => `\n$$\n${expression.trim()}\n$$\n`);
    return replaceDelimited(display, '\\(', '\\)', true, (expression) => `$${expression.trim()}$`);
};

/** The model's `\(…\)` and `\[…\]` as the Markdown's own `$…$` and `$$…$$`, outside code. */
export const normalizeLlmMathDelimiters = (content: string): string => {
    if (!content.includes('\\(') && !content.includes('\\[')) {
        return content;
    }

    CODE_SEGMENT_PATTERN.lastIndex = 0;
    let result = '';
    let cursor = 0;
    let match: RegExpExecArray | null;
    while ((match = CODE_SEGMENT_PATTERN.exec(content)) !== null) {
        result += convertMathDelimiters(content.slice(cursor, match.index));
        result += match[0];
        cursor = match.index + match[0].length;
    }
    result += convertMathDelimiters(content.slice(cursor));
    return result;
};
