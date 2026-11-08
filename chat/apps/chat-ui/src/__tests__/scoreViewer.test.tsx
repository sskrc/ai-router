// @vitest-environment jsdom
import abcjs from 'abcjs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ChatScoreDialog from '../ChatScoreDialog';
import ScoreViewer from '../ScoreViewer';
import type { ChatTransport } from '../chatTransport';
import type { ChatAttachment } from '../chatTypes';
import { drawWithStylesThroughCssom, scoreTextOf } from '../scoreDrawing';
import { MAX_SCORE_BYTES, MAX_SCORE_CHARS, MAX_SCORE_OPENINGS } from '../scoreLimits';
import { fakeChatHost } from '../testing/fakeChatHost';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import { WithChatHost } from '../testing/WithChatHost';

// chat-product-split-2026-11-07.md G9: the score a music generation makes is
// drawn by the chat itself (abcjs, in the page), for every app. It draws the
// text, reading it once, says why when it draws nothing, never holds the page
// on a long or intricate one (what abcjs reads in time that grows with the
// square of it is not drawn), and a score it could not fetch is said, not a crash.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/** `examples/score.abc` of multimodal-art-projection/YuE (Apache-2.0): YuE2's dialect, two voices and the chords. */
const SCORE = `X:1
T:
M:4/4
L:1/16
Q:1/4=88
V: Vocal clef=treble name="Vocal Melody" snm="Vocal"
V: Ins clef=treble name="Ins Melody" snm="Inst."
K:C
% verse
V: Vocal
"C"E2G2A2G2E2D2C4|"G"D2E2G2E2D2C2D4|"Am"E2G2A2c2B2A2G4|"F"F2E2D2E2G2E2C4|
V: Ins
Z4|
`;

const bytesOf = (text: string) => new TextEncoder().encode(text);

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(() => {
    act(() => root.unmount());
    document.body.replaceChildren();
    vi.restoreAllMocks();
});

/** `SCORE` and comment lines after it, `length` characters in all. */
const scoreOf = (length: number) => {
    const line = '% a line the model wrote, about the song\n';
    let text = SCORE;
    while (text.length + line.length <= length) text += line;
    return text + '%'.repeat(length - text.length - 1) + '\n';
};

/** abcjs's two ways of reading a score, counted. */
const readings = () => ({ render: vi.spyOn(abcjs, 'renderAbc'), parse: vi.spyOn(abcjs, 'parseOnly') });

const draw = (bytes: Uint8Array) => act(() => root.render(<ScoreViewer name="song.abc" bytes={bytes} />));
const notes = () => container.querySelectorAll('svg .abcjs-note').length;
const button = (key: string) => Array.from(container.querySelectorAll('button')).find((item) => item.textContent === key);

describe('the score viewer', () => {
    it('draws a score of YuE2\'s dialect, and shows its text on asking', () => {
        draw(bytesOf(SCORE));
        expect(notes()).toBeGreaterThan(20);
        expect(container.textContent).toContain('C');
        // abcjs's own <style> (for dragging notes) is not put in the page, whose policy may refuse it.
        expect(container.querySelector('style')).toBeNull();
        expect(button('chat.attachments.score')?.getAttribute('aria-pressed')).toBe('true');
        act(() => button('chat.score.text')?.click());
        expect(container.querySelector('pre')?.textContent).toBe(SCORE);
        act(() => button('chat.attachments.score')?.click());
        expect(container.querySelector('pre')).toBeNull();
        expect(notes()).toBeGreaterThan(20);
    });

    it('reads the score once, as it draws it', () => {
        const read = readings();
        draw(bytesOf(SCORE));
        expect(notes()).toBeGreaterThan(20);
        expect(read.render).toHaveBeenCalledTimes(1);
        expect(read.parse).not.toHaveBeenCalled();
    });

    it('draws a score of 16,000 characters, and none a character longer, which it does not read', () => {
        // The limit is a measure (chat-product-split-g9-2026-11-08.md), not only a constant: written out here.
        expect(MAX_SCORE_CHARS).toBe(16_000);
        const longest = scoreOf(16_000);
        expect(longest.length).toBe(16_000);
        draw(bytesOf(longest));
        expect(notes()).toBeGreaterThan(20);
        expect(container.textContent).not.toContain('chat.score.tooLong');
        const read = readings();
        const longer = scoreOf(16_001);
        const began = performance.now();
        draw(bytesOf(longer));
        expect(performance.now() - began).toBeLessThan(1000);
        expect(read.render).not.toHaveBeenCalled();
        expect(notes()).toBe(0);
        expect(container.textContent).toContain('chat.score.tooLong');
        expect(container.querySelector('pre')?.textContent).toBe(longer);
        expect(button('chat.attachments.score')?.disabled).toBe(true);
    });

    it('folds the blanks in a line before it draws, and draws nothing of a text that is all blanks', () => {
        // A run of blanks inside a line of music costs abcjs time that grows with the square of its length.
        const spaced = SCORE.replace('"C"E2', `"C"E2${' '.repeat(200_000)}`);
        expect(scoreTextOf(bytesOf(spaced))).toEqual({ text: spaced, draw: SCORE.replace('"C"E2', '"C"E2 ') });
        const began = performance.now();
        draw(bytesOf(spaced));
        expect(performance.now() - began).toBeLessThan(1000);
        expect(notes()).toBeGreaterThan(20);
        const read = readings();
        const blank = ` \n\t${' '.repeat(MAX_SCORE_CHARS - 3)}`;
        draw(bytesOf(blank));
        expect(read.render).not.toHaveBeenCalled();
        expect(container.textContent).toContain('chat.score.notDrawn');
    });

    it('draws no score with more ( than it draws (nested, they cost abcjs time that grows with the square of their number)', () => {
        const head = 'X:1\nT:\nM:4/4\nL:1/16\nK:C\n';
        expect('draw' in scoreTextOf(bytesOf(`${head}${'('.repeat(MAX_SCORE_OPENINGS)}C|\n`))).toBe(true);
        const read = readings();
        const nested = `${head}${'('.repeat(MAX_SCORE_OPENINGS + 1)}C|\n`;
        draw(bytesOf(nested));
        expect(read.render).not.toHaveBeenCalled();
        expect(container.textContent).toContain('chat.score.tooIntricate');
        expect(container.querySelector('pre')?.textContent).toBe(nested);
    });

    it('reads no more than its limit, and nothing that is not text', () => {
        expect(scoreTextOf(new Uint8Array(MAX_SCORE_BYTES + 1))).toEqual({ refused: 'tooLarge' });
        draw(new Uint8Array(MAX_SCORE_BYTES + 1));
        expect(container.textContent).toContain('chat.score.tooLarge');
        expect(container.querySelector('pre')).toBeNull();
        draw(new Uint8Array([0x58, 0x3a, 0xff, 0xfe]));
        expect(container.textContent).toContain('chat.score.unreadable');
    });

    it('says so when the text holds nothing it can draw', () => {
        const words = '% the request the song was made from, and no tune under it\n';
        draw(bytesOf(words));
        expect(notes()).toBe(0);
        expect(container.textContent).toContain('chat.score.notDrawn');
        expect(container.querySelector('pre')?.textContent).toBe(words);
    });
});

describe('abcjs\'s inline styles', () => {
    it('are set through the CSSOM while it draws, and the page\'s own setAttribute is back afterwards', () => {
        const original = Element.prototype.setAttribute;
        const box = document.createElement('div');
        drawWithStylesThroughCssom(() => {
            box.setAttribute('style', 'display: block !important;height: 1px;');
            box.setAttribute('title', 'kept');
        });
        expect(Element.prototype.setAttribute).toBe(original);
        expect(box.style.getPropertyValue('display')).toBe('block');
        expect(box.style.getPropertyPriority('display')).toBe('important');
        expect(box.style.height).toBe('1px');
        expect(box.getAttribute('title')).toBe('kept');
    });

    it('leave nothing on <body> when the drawing stops half way', () => {
        const original = Element.prototype.setAttribute;
        const before = document.body.children.length;
        expect(() => drawWithStylesThroughCssom(() => {
            document.body.append(document.createElementNS('http://www.w3.org/2000/svg', 'svg'));
            throw new Error('stopped');
        })).toThrow('stopped');
        expect(Element.prototype.setAttribute).toBe(original);
        expect(document.body.children.length).toBe(before);
    });
});

describe('the score dialog', () => {
    const attachment: ChatAttachment = { id: 'f-song', kind: 'document', name: 'song.abc', mime: 'text/vnd.abc', size: SCORE.length, previewUrl: '/api/app/chat/attachments/f-song' };
    const open = async (score: ChatAttachment, transport: ChatTransport) => {
        await act(async () => root.render(<WithChatHost host={fakeChatHost()} transport={transport}><ChatScoreDialog attachment={score} onClose={() => {}} /></WithChatHost>));
        await act(async () => { await new Promise((resolve) => setTimeout(resolve, 30)); });
    };

    it('reads the score where the transport serves it and draws it', async () => {
        const readUrl = vi.fn(async () => bytesOf(SCORE).buffer as ArrayBuffer);
        await open(attachment, fakeChatTransport({ readUrl }));
        expect(readUrl).toHaveBeenCalledWith('/api/app/chat/attachments/f-song', expect.any(AbortSignal));
        expect(document.body.querySelectorAll('[role="dialog"] svg .abcjs-note').length).toBeGreaterThan(20);
    });

    it('says a score it could not fetch could not be loaded', async () => {
        const error = vi.spyOn(console, 'error').mockImplementation(() => {});
        await open(attachment, fakeChatTransport({ readUrl: async () => { throw new Error('gone'); } }));
        expect(document.body.querySelector('[role="dialog"]')?.textContent).toContain('preview.abcScore.loadFailed');
        error.mockRestore();
    });

    it('does not fetch a score whose size is past what it reads', async () => {
        const readUrl = vi.fn(async () => new ArrayBuffer(0));
        await open({ ...attachment, size: MAX_SCORE_BYTES + 1 }, fakeChatTransport({ readUrl }));
        expect(readUrl).not.toHaveBeenCalled();
        expect(document.body.querySelector('[role="dialog"]')?.textContent).toContain('chat.score.tooLarge');
    });
});
