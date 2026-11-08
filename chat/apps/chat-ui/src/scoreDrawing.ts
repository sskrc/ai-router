/**
 * Reading and drawing a score in ABC notation, for the chat's own score
 * viewer (`ScoreViewer.tsx`, chat-product-split-2026-11-07.md G9).
 *
 * The score is drawn in the page by abcjs (MIT, its version fixed in
 * package.json): no request, no eval, no server's reading. It shows what the
 * text says and does not check it against YuE2's dialect (the music tool does
 * that before it sends one). The text is read once, by the drawing: what is
 * past the limits (`scoreLimits.ts`) is not drawn, and is shown as text.
 */

import abcjs from 'abcjs';
import { MAX_SCORE_BYTES, MAX_SCORE_CHARS, MAX_SCORE_OPENINGS } from './scoreLimits';

/** Why a score's text is not drawn, before it is read: too long, too many `(`, or nothing but blanks. */
export type Undrawn = 'tooLong' | 'tooIntricate' | 'blank';

/**
 * A score's text, and what of it is drawn (`draw`: the text with each run of
 * blanks in a line folded to one, which reads the same and costs abcjs no
 * time); or why it is not; or why there is no text to show.
 */
export type ScoreText =
    | { text: string; draw: string }
    | { text: string; undrawn: Undrawn }
    | { refused: 'tooLarge' | 'unreadable' };

/** What of `bytes` is shown, with nothing read as music yet: a cheap look at its size and shape. */
export const scoreTextOf = (bytes: Uint8Array): ScoreText => {
    if (bytes.byteLength > MAX_SCORE_BYTES) return { refused: 'tooLarge' };
    let text: string;
    try {
        // A leading byte-order mark is dropped by the decoder.
        text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    } catch {
        return { refused: 'unreadable' };
    }
    const draw = text.replace(/[^\S\n]+/g, ' ');
    if (draw.trim() === '') return { text, undrawn: 'blank' };
    if (draw.length > MAX_SCORE_CHARS) return { text, undrawn: 'tooLong' };
    if (draw.split('(').length - 1 > MAX_SCORE_OPENINGS) return { text, undrawn: 'tooIntricate' };
    return { text, draw };
};

/** `name: value [!important]; …`, as one inline style holds it. */
const declarations = (style: string): Array<[name: string, value: string, priority: string]> =>
    style.split(';').flatMap((declaration): Array<[string, string, string]> => {
        const colon = declaration.indexOf(':');
        if (colon < 0) return [];
        const name = declaration.slice(0, colon).trim();
        const raw = declaration.slice(colon + 1).trim();
        const important = /!\s*important$/i.test(raw);
        const value = important ? raw.replace(/!\s*important$/i, '').trim() : raw;
        return name ? [[name, value, important ? 'important' : '']] : [];
    });

/**
 * Runs `draw` with an element's `setAttribute('style', …)` made through the
 * CSSOM (`style.setProperty`). abcjs sets a few inline styles that way (the
 * box it measures text in, which it puts on `<body>` while it draws, and the
 * small accidental of a chord symbol), and a page whose policy keeps inline
 * styles out (`style-src` with no `'unsafe-inline'`, which `<ai-chat>`
 * promises to need) refuses them: a console error each, and the measuring box
 * laid out in the page. The CSSOM is not held to that policy, which is how the
 * chat sets its own colours too (`aiChatElement.tsx`). Only for as long as
 * `draw` runs, which is synchronous; the prototype is put back however it
 * ends, and a box abcjs left on `<body>` because it stopped half way is taken
 * away.
 */
export const drawWithStylesThroughCssom = <T>(draw: () => T): T => {
    const prototype = Element.prototype;
    const setAttribute = prototype.setAttribute;
    const before = new Set(Array.from(document.body.children));
    prototype.setAttribute = function setStyleThroughCssom(this: Element, name: string, value: string) {
        if (name.toLowerCase() === 'style' && (this instanceof HTMLElement || this instanceof SVGElement)) {
            this.style.cssText = '';
            for (const [property, part, priority] of declarations(String(value))) this.style.setProperty(property, part, priority);
            return;
        }
        setAttribute.call(this, name, value);
    };
    try {
        return draw();
    } finally {
        prototype.setAttribute = setAttribute;
        for (const child of Array.from(document.body.children)) {
            if (!before.has(child) && child instanceof SVGSVGElement) child.remove();
        }
    }
};

/** A score drawn apart from the page, and whether abcjs found a tune with a line of music in it. */
export interface DrawnScore {
    paper: HTMLDivElement;
    tune: boolean;
}

/**
 * Draws `text`, as wide as the box it is put in, in the colour of its text:
 * the one reading of the text (whether it holds a tune is what the drawing
 * found). A failure is an empty paper with no tune.
 *
 * The score is drawn into a box apart from the page, to be put in when it is
 * done, without the `<style>` abcjs puts in every score (a rule for dragging
 * notes, which this view does not do): a page whose policy keeps inline styles
 * out refuses a `<style>` as it joins the page, and a box apart from the page
 * holds one without asking. abcjs styles that box (its height, as it scales the
 * score to the width), so the box is its own.
 */
export const drawScore = (text: string): DrawnScore => {
    const paper = document.createElement('div');
    try {
        const tunes = drawWithStylesThroughCssom(() => abcjs.renderAbc(paper, text, {
            responsive: 'resize',
            add_classes: true,
            foregroundColor: 'currentColor',
        }));
        for (const style of Array.from(paper.querySelectorAll('style'))) style.remove();
        const tune = tunes.length > 0 && tunes[0].lines.length > 0;
        if (!tune) paper.replaceChildren();
        return { paper, tune };
    } catch (error) {
        console.error('Failed to draw the score:', error);
        paper.replaceChildren();
        return { paper, tune: false };
    }
};
