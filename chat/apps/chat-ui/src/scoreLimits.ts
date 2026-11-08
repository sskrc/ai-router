/**
 * How much of a score the chat reads and draws (`scoreDrawing.ts`). Apart
 * from the drawing, which loads its library when a score is first opened, so
 * the dialog can refuse a score before it reads it.
 *
 * What a score costs to draw grows faster than its length (abcjs reads a run
 * of blanks inside a line of music, and nested `(`, in time that grows with
 * the square of their length), and the page waits for it. The limits keep
 * that under a second in Chrome (chat-product-split-g9-2026-11-08.md has the
 * measures). A score past them is shown as its text.
 */

/**
 * The longest score drawn, in characters, once its runs of blanks are folded:
 * a score of YuE2's dialect is some hundreds (the official example is about
 * 400), and a model writes a few thousand at most.
 */
export const MAX_SCORE_CHARS = 16_000;

/** The most `(` (a slur or a tuplet; YuE2's dialect has none) in a score that is drawn. */
export const MAX_SCORE_OPENINGS = 1_000;

/** The most bytes read as a score's text: past this it is not even shown as text. */
export const MAX_SCORE_BYTES = 1024 * 1024;
