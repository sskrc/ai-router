// What is read aloud of a message: its words, in pieces short enough that the
// first sound comes early (chat-features-2026-10-22.md F). Code and addresses
// are not read, and neither are the marks Markdown draws with.

/** The most characters of one piece: the engine reads a sentence at a time. */
export const MAX_SEGMENT_CHARS = 200;
/** A piece shorter than this is joined to the next, so a short answer is not a string of clicks. */
const MIN_SEGMENT_CHARS = 24;
/** The most characters of one reading; the rest of a very long answer is left. */
export const MAX_READING_CHARS = 20_000;

/** The text with what is not spoken taken out. */
export const speakable = (markdown: string): string => {
    // Fenced code, line by line; an unclosed fence takes the rest.
    let fence: string | null = null;
    const outside: string[] = [];
    for (const line of markdown.replace(/\r\n?/g, '\n').split('\n')) {
        const mark = /^[ \t]*(```|~~~)/.exec(line)?.[1];
        if (fence === null && mark) fence = mark;
        else if (fence !== null && mark === fence) fence = null;
        else if (fence === null) outside.push(line);
    }
    const text = outside
        .join('\n')
        // Inline code.
        .replace(/`[^`\n]*`/g, ' ')
        // Images go; a link is its words.
        .replace(/!\[[^\]]*\]\([^)]*\)/g, ' ')
        .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
        // Addresses and tags.
        .replace(/\bhttps?:\/\/\S+/gi, ' ')
        .replace(/<\/?[a-zA-Z][^>\n]*>/g, ' ')
        // Marks that only draw: rules, headings, quotes, list bullets, tables, emphasis.
        .replace(/^[ \t]*([-*_]\s*){3,}$/gm, ' ')
        .replace(/^[ \t]*(#{1,6}|>+)[ \t]*/gm, '')
        .replace(/^[ \t]*([-*+]|\d+[.)])[ \t]+/gm, '')
        .replace(/^\s*\|?[\s:|-]+\|[\s:|-]*$/gm, ' ')
        .replace(/\|/g, '、')
        .replace(/[*_~]{1,3}/g, '');
    return text.replace(/[ \t\u3000]+/g, ' ');
};

const cut = (piece: string): string[] => {
    if (piece.length <= MAX_SEGMENT_CHARS) return [piece];
    const out: string[] = [];
    let rest = piece;
    while (rest.length > MAX_SEGMENT_CHARS) {
        const window = rest.slice(0, MAX_SEGMENT_CHARS);
        const at = Math.max(window.lastIndexOf('、'), window.lastIndexOf(','), window.lastIndexOf(' '));
        const end = at > MAX_SEGMENT_CHARS / 2 ? at + 1 : MAX_SEGMENT_CHARS;
        out.push(rest.slice(0, end).trim());
        rest = rest.slice(end);
    }
    if (rest.trim()) out.push(rest.trim());
    return out;
};

/**
 * The pieces to read in order: at the sentence ends and line ends, the short
 * ones joined onward and the long ones cut at a comma, none longer than
 * [`MAX_SEGMENT_CHARS`] and the whole no longer than [`MAX_READING_CHARS`].
 */
export const speechSegments = (markdown: string): string[] => {
    const text = speakable(markdown).slice(0, MAX_READING_CHARS);
    const sentences = text
        .split(/\n+|(?<=[。！？!?])|(?<=[.])\s+/)
        .map((sentence) => sentence.trim())
        .filter((sentence) => /[\p{L}\p{N}]/u.test(sentence));
    const segments: string[] = [];
    let pending = '';
    const flush = () => {
        if (pending) segments.push(...cut(pending));
        pending = '';
    };
    for (const sentence of sentences) {
        pending = pending ? `${pending} ${sentence}` : sentence;
        if (pending.length >= MIN_SEGMENT_CHARS) flush();
    }
    flush();
    return segments;
};
