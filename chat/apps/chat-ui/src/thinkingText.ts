/** The thinking card's text: its folded window and its opened tail (ThinkingPanel.tsx). */

/** Lines an opened card draws of a thinking until "show all". */
export const THINKING_TAIL_LINES = 20;

const splitLines = (text: string) => text.replace(/\r\n?/g, '\n').split('\n');

/** A line the folded card's window is drawn from, and where it starts in the text. */
export interface TickerLine {
    start: number;
    text: string;
}

/**
 * What the folded card's window is drawn from: the last two lines that are
 * not blank, each with where it starts in the text (a place that stays put
 * while the text grows), and whether the last of them is still being
 * written (the thinking is live and no line break has come after it).
 */
export const tickerLines = (text: string, live: boolean): { lines: TickerLine[]; open: boolean } => {
    const lines: TickerLine[] = [];
    let end = text.length;
    while (end > 0 && lines.length < 2) {
        const start = text.lastIndexOf('\n', end - 1) + 1;
        const line = text.slice(start, end).trimEnd();
        if (line.trim()) lines.unshift({ start, text: line });
        end = start - 1;
    }
    const last = lines[lines.length - 1];
    return { lines, open: live && last !== undefined && !text.includes('\n', last.start) };
};

/**
 * The last `count` lines of `text` (trailing blank lines dropped), and how
 * many lines came before them.
 */
export const thinkingTail = (text: string, count: number): { text: string; hidden: number } => {
    const lines = splitLines(text.trimEnd());
    const hidden = Math.max(0, lines.length - count);
    return { text: lines.slice(hidden).join('\n'), hidden };
};
