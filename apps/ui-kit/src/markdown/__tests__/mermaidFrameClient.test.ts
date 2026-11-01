// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
    MERMAID_FRAME_ERROR,
    MERMAID_FRAME_READY,
    MERMAID_FRAME_RENDER,
    MERMAID_FRAME_RESULT,
} from '../mermaidFrame/protocol';
import { renderMermaid, resetMermaidFrame } from '../mermaidFrameClient';

// security-review-2026-10-12.md SE-3: the app's side of the frame that lays a
// chart out. jsdom does not run the frame, so the frame's window is the one
// the app posts to, and the test says what the frame would say.

const frames = () => Array.from(document.querySelectorAll('iframe'));
const sayFrom = (source: Window | null, data: unknown) => {
    window.dispatchEvent(new MessageEvent('message', { source, data, origin: 'null' }));
};

beforeEach(() => {
    vi.useFakeTimers();
});
afterEach(() => {
    resetMermaidFrame();
    vi.useRealTimers();
    vi.restoreAllMocks();
});

/** Starts a render, brings the frame up, and returns what the app posted. */
const startRender = async (chart: string) => {
    const result = renderMermaid(chart, { darkMode: false });
    result.catch(() => {});
    await vi.advanceTimersByTimeAsync(0);
    const frame = frames().at(-1)!;
    const win = frame.contentWindow!;
    const post = vi.spyOn(win, 'postMessage');
    sayFrom(win, { type: MERMAID_FRAME_READY });
    await vi.advanceTimersByTimeAsync(0);
    return { result, frame, win, post };
};

describe('the Mermaid frame client', () => {
    it('makes a hidden frame that is an opaque origin, and posts it the chart', async () => {
        const { result, frame, win, post } = await startRender('graph TD; A-->B');
        expect(frames()).toHaveLength(1);
        // No allow-same-origin: what mermaid runs there cannot reach the app.
        expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
        expect(frame.getAttribute('src')).toBe('/mermaid-frame.html');
        expect(frame.getAttribute('aria-hidden')).toBe('true');
        expect(post).toHaveBeenCalledTimes(1);
        const request = post.mock.calls[0][0] as { type: string; id: number; chart: string; themeVariables: unknown };
        expect(request).toMatchObject({ type: MERMAID_FRAME_RENDER, chart: 'graph TD; A-->B', themeVariables: { darkMode: false } });
        sayFrom(win, { type: MERMAID_FRAME_RESULT, id: request.id, svg: '<svg id="out"/>' });
        await expect(result).resolves.toBe('<svg id="out"/>');
    });

    it('reuses the one frame for the next chart', async () => {
        const first = await startRender('a');
        const id1 = (first.post.mock.calls[0][0] as { id: number }).id;
        sayFrom(first.win, { type: MERMAID_FRAME_RESULT, id: id1, svg: '1' });
        await first.result;
        const second = renderMermaid('b', {});
        await vi.advanceTimersByTimeAsync(0);
        expect(frames()).toHaveLength(1);
        const id2 = (first.post.mock.calls[1][0] as { id: number }).id;
        expect(id2).not.toBe(id1);
        sayFrom(first.win, { type: MERMAID_FRAME_RESULT, id: id2, svg: '2' });
        await expect(second).resolves.toBe('2');
    });

    it('rejects with the frame\'s message when the chart does not draw', async () => {
        const { result, win, post } = await startRender('nonsense');
        const id = (post.mock.calls[0][0] as { id: number }).id;
        sayFrom(win, { type: MERMAID_FRAME_ERROR, id, message: 'Parse error on line 1' });
        await expect(result).rejects.toThrow('Parse error on line 1');
    });

    it('believes nothing but its own frame', async () => {
        const { result, win, post } = await startRender('graph TD; A-->B');
        const id = (post.mock.calls[0][0] as { id: number }).id;
        const other = document.createElement('iframe');
        document.body.appendChild(other);
        // The app's own window, another frame, and no source at all.
        sayFrom(window, { type: MERMAID_FRAME_RESULT, id, svg: '<svg id="forged-window"/>' });
        sayFrom(other.contentWindow, { type: MERMAID_FRAME_RESULT, id, svg: '<svg id="forged-frame"/>' });
        sayFrom(null, { type: MERMAID_FRAME_RESULT, id, svg: '<svg id="forged-null"/>' });
        // And its own frame, saying something that is not a reply.
        sayFrom(win, { type: MERMAID_FRAME_RESULT, id, svg: 5 });
        sayFrom(win, { type: MERMAID_FRAME_RESULT, id: id + 1, svg: '<svg id="unasked"/>' });
        sayFrom(win, { type: MERMAID_FRAME_RESULT, id, svg: '<svg id="real"/>' });
        await expect(result).resolves.toBe('<svg id="real"/>');
        other.remove();
    });

    it('throws away a frame that does not answer, and the next chart gets a new one', async () => {
        const { result, frame } = await startRender('graph TD; A-->B');
        const failed = expect(result).rejects.toThrow('did not respond');
        await vi.advanceTimersByTimeAsync(31_000);
        await failed;
        expect(frame.isConnected).toBe(false);
        expect(frames()).toHaveLength(0);
        const next = renderMermaid('c', {});
        next.catch(() => {});
        await vi.advanceTimersByTimeAsync(0);
        expect(frames()).toHaveLength(1);
        expect(frames()[0]).not.toBe(frame);
    });

    it('gives up on a frame that never says it is ready', async () => {
        const result = renderMermaid('graph TD; A-->B', {});
        const failed = expect(result).rejects.toThrow('did not start');
        await vi.advanceTimersByTimeAsync(0);
        await vi.advanceTimersByTimeAsync(61_000);
        await failed;
        expect(frames()).toHaveLength(0);
    });

    it('counts the 30 seconds of a chart from when the frame is given it, not from when it was queued', async () => {
        // A heavy chart takes 25 seconds, the one behind it 10: each is within its own time.
        const first = await startRender('heavy');
        const second = renderMermaid('light', {});
        second.catch(() => {});
        await vi.advanceTimersByTimeAsync(0);
        // The frame is given one chart; the second waits in the app.
        expect(first.post).toHaveBeenCalledTimes(1);
        await vi.advanceTimersByTimeAsync(25_000);
        const id1 = (first.post.mock.calls[0][0] as { id: number }).id;
        sayFrom(first.win, { type: MERMAID_FRAME_RESULT, id: id1, svg: '1' });
        await expect(first.result).resolves.toBe('1');
        await vi.advanceTimersByTimeAsync(0);
        expect(first.post).toHaveBeenCalledTimes(2);
        await vi.advanceTimersByTimeAsync(10_000);
        const id2 = (first.post.mock.calls[1][0] as { id: number }).id;
        sayFrom(first.win, { type: MERMAID_FRAME_RESULT, id: id2, svg: '2' });
        await expect(second).resolves.toBe('2');
        expect(frames()).toHaveLength(1);
    });

    it('throws away the frame of a chart that hangs without rejecting the charts queued behind it', async () => {
        const first = await startRender('hangs');
        const failed = expect(first.result).rejects.toThrow('did not respond');
        const second = renderMermaid('behind', {});
        await vi.advanceTimersByTimeAsync(0);
        await vi.advanceTimersByTimeAsync(31_000);
        await failed;
        // The second chart gets a new frame and is drawn there.
        const frame = frames().at(-1)!;
        expect(frame).not.toBe(first.frame);
        const post = vi.spyOn(frame.contentWindow!, 'postMessage');
        sayFrom(frame.contentWindow, { type: MERMAID_FRAME_READY });
        await vi.advanceTimersByTimeAsync(0);
        const id = (post.mock.calls[0][0] as { id: number }).id;
        sayFrom(frame.contentWindow, { type: MERMAID_FRAME_RESULT, id, svg: 'ok' });
        await expect(second).resolves.toBe('ok');
    });
});
