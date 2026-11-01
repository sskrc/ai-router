// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
    MERMAID_FRAME_ERROR,
    MERMAID_FRAME_READY,
    MERMAID_FRAME_RENDER,
    MERMAID_FRAME_RESULT,
    parseFrameReply,
    parseRenderRequest,
} from '../protocol';
import { startFrame, type FrameWindow } from '../frame';
import { renderChart, type MermaidApi } from '../render';

// security-review-2026-10-12.md SE-3: the page and the messages of the frame
// that lays a chart out for the app.

afterEach(() => {
    vi.restoreAllMocks();
});

describe('what the frame accepts', () => {
    const base = { type: MERMAID_FRAME_RENDER, id: 3, chart: 'graph TD; A-->B', themeVariables: { darkMode: true, lineColor: '#fff' } };

    it('takes a render request of numbers, strings and plain theme variables', () => {
        expect(parseRenderRequest(base)).toEqual(base);
    });

    it('refuses anything else, theme variables that are not strings or booleans included', () => {
        expect(parseRenderRequest(null)).toBeNull();
        expect(parseRenderRequest('x')).toBeNull();
        expect(parseRenderRequest({ ...base, type: 'other' })).toBeNull();
        expect(parseRenderRequest({ ...base, id: '3' })).toBeNull();
        expect(parseRenderRequest({ ...base, chart: 3 })).toBeNull();
        expect(parseRenderRequest({ ...base, themeVariables: null })).toBeNull();
        expect(parseRenderRequest({ ...base, themeVariables: [] })).toBeNull();
        expect(parseRenderRequest({ ...base, themeVariables: { a: { b: 1 } } })).toBeNull();
        expect(parseRenderRequest({ ...base, themeVariables: { a: 1 } })).toBeNull();
    });

    it('lets the app read the three things the frame says, and nothing else', () => {
        expect(parseFrameReply({ type: MERMAID_FRAME_READY })).toEqual({ type: MERMAID_FRAME_READY });
        expect(parseFrameReply({ type: MERMAID_FRAME_RESULT, id: 1, svg: '<svg/>' })).toEqual({ type: MERMAID_FRAME_RESULT, id: 1, svg: '<svg/>' });
        expect(parseFrameReply({ type: MERMAID_FRAME_ERROR, id: 1, message: 'm' })).toEqual({ type: MERMAID_FRAME_ERROR, id: 1, message: 'm' });
        expect(parseFrameReply({ type: MERMAID_FRAME_RESULT, id: 1, svg: 2 })).toBeNull();
        expect(parseFrameReply({ type: MERMAID_FRAME_ERROR, message: 'm' })).toBeNull();
        expect(parseFrameReply({ type: 'x' })).toBeNull();
        expect(parseFrameReply(undefined)).toBeNull();
    });
});

describe('drawing a chart in the frame', () => {
    it('keeps its own settings: strict, and only the palette from the request', async () => {
        const initialize = vi.fn();
        const api: MermaidApi = { initialize, render: async () => ({ svg: '<svg/>' }) };
        const svg = await renderChart(api, { type: MERMAID_FRAME_RENDER, id: 7, chart: 'graph TD; A-->B', themeVariables: { darkMode: true } });
        expect(svg).toBe('<svg/>');
        expect(initialize).toHaveBeenCalledTimes(1);
        const config = initialize.mock.calls[0][0] as Record<string, unknown>;
        expect(config.securityLevel).toBe('strict');
        expect(config.themeVariables).toEqual({ darkMode: true });
        expect(config.startOnLoad).toBe(false);
    });

    it('clears the scratch element mermaid leaves on <body>, on success and on failure', async () => {
        const scratch = () => {
            const el = document.createElement('div');
            el.id = 'dmermaid-1';
            document.body.appendChild(el);
        };
        await renderChart({ initialize: () => {}, render: async () => (scratch(), { svg: '<svg/>' }) }, { type: MERMAID_FRAME_RENDER, id: 1, chart: 'c', themeVariables: {} });
        expect(document.getElementById('dmermaid-1')).toBeNull();
        await expect(
            renderChart(
                {
                    initialize: () => {},
                    render: async () => {
                        scratch();
                        throw new Error('Parse error');
                    },
                },
                { type: MERMAID_FRAME_RENDER, id: 1, chart: 'c', themeVariables: {} },
            ),
        ).rejects.toThrow('Parse error');
        expect(document.getElementById('dmermaid-1')).toBeNull();
    });

    it('draws a chart with the real mermaid and rejects one that does not parse', async () => {
        const box = () => ({ x: 0, y: 0, width: 40, height: 16, top: 0, left: 0, right: 40, bottom: 16 });
        (SVGElement.prototype as unknown as { getBBox: () => unknown }).getBBox = box;
        (SVGElement.prototype as unknown as { getComputedTextLength: () => number }).getComputedTextLength = () => 40;
        const { default: mermaid } = await import('mermaid');
        const svg = await renderChart(mermaid, { type: MERMAID_FRAME_RENDER, id: 2, chart: 'flowchart TD\n  A[Start] --> B[End]', themeVariables: {} });
        expect(svg).toContain('<svg');
        expect(svg).toContain('Start');
        await expect(renderChart(mermaid, { type: MERMAID_FRAME_RENDER, id: 3, chart: 'this is not a chart', themeVariables: {} })).rejects.toThrow();
        // mermaid leaves nothing of its scratch work in the document.
        expect(document.body.querySelectorAll('[id^="dmermaid-"]').length).toBe(0);
    }, 30000);
});

describe('the frame script', () => {
    it('stays idle anywhere but a sandboxed frame of the app', async () => {
        // jsdom's window is a top-level page of a real origin: opened that way
        // the page would be a mermaid with the app's rights.
        const listen = vi.spyOn(window, 'addEventListener');
        const post = vi.spyOn(window.parent, 'postMessage');
        await import('../entry');
        expect(listen.mock.calls.filter(([type]) => type === 'message')).toEqual([]);
        expect(post).not.toHaveBeenCalled();
    }, 30000);
});

describe('the frame, started in a window of its own', () => {
    const APP = 'https://app.example';
    const ask = (id: number, chart = 'graph TD; A-->B') => ({
        type: MERMAID_FRAME_RENDER,
        id,
        chart,
        themeVariables: {},
    });

    /** A frame window: an opaque origin with a parent, and the listener it registered. */
    const setup = (overrides: Partial<{ origin: string; sameParent: boolean }> = {}) => {
        const posted: { message: unknown; target: string }[] = [];
        const parent = { postMessage: (message: unknown, target: string) => void posted.push({ message, target }) };
        const listeners: ((event: MessageEvent) => void)[] = [];
        const win = {
            origin: overrides.origin ?? 'null',
            parent,
            addEventListener: (_type: 'message', listener: (event: MessageEvent) => void) => void listeners.push(listener),
        } as FrameWindow;
        if (overrides.sameParent) (win as { parent: unknown }).parent = win;
        const send = (data: unknown, source: unknown = parent, origin: string = APP) =>
            listeners.forEach((listener) => listener({ data, source, origin } as unknown as MessageEvent));
        return { win, parent, posted, listeners, send };
    };
    const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

    it('says it is ready to its parent, at the app\'s origin and no other', () => {
        const { win, posted } = setup();
        const api: MermaidApi = { initialize: () => {}, render: async () => ({ svg: '<svg/>' }) };
        expect(startFrame(win, APP, api)).toBe(true);
        expect(posted).toEqual([{ message: { type: MERMAID_FRAME_READY }, target: APP }]);
    });

    it('stays idle when the origin is not opaque, or when it is its own parent', () => {
        const api: MermaidApi = { initialize: vi.fn(), render: vi.fn() };
        for (const options of [{ origin: APP }, { origin: '' }, { sameParent: true }]) {
            const { win, posted, listeners, send } = setup(options);
            expect(startFrame(win, APP, api)).toBe(false);
            send(ask(1));
            expect(listeners).toHaveLength(0);
            expect(posted).toEqual([]);
        }
        expect(api.render).not.toHaveBeenCalled();
    });

    it('draws only what its parent asks from the app\'s origin', async () => {
        const { win, posted, send } = setup();
        const render = vi.fn(async () => ({ svg: '<svg/>' }));
        startFrame(win, APP, { initialize: () => {}, render });
        posted.length = 0;
        // Another window, no source, the parent from another origin, and not a request.
        send(ask(1), {});
        send(ask(2), null);
        send(ask(3), undefined, 'https://evil.example');
        send(ask(4), undefined, 'null');
        send({ type: MERMAID_FRAME_RENDER, id: '5', chart: 'x', themeVariables: {} });
        send('graph TD; A-->B');
        await settled();
        expect(render).not.toHaveBeenCalled();
        expect(posted).toEqual([]);
    });

    it('answers each request with its id, a result or the error', async () => {
        const { win, posted, send } = setup();
        const render = vi.fn(async (_id: string, chart: string) => {
            if (chart === 'bad') throw new Error('Parse error on line 1');
            return { svg: `<svg>${chart}</svg>` };
        });
        startFrame(win, APP, { initialize: () => {}, render });
        posted.length = 0;
        send(ask(7, 'good'));
        send(ask(8, 'bad'));
        await settled();
        expect(posted).toEqual([
            { message: { type: MERMAID_FRAME_RESULT, id: 7, svg: '<svg>good</svg>' }, target: APP },
            { message: { type: MERMAID_FRAME_ERROR, id: 8, message: 'Parse error on line 1' }, target: APP },
        ]);
    });

    it('draws one chart at a time, so a second request cannot change the settings under the first', async () => {
        const { win, send } = setup();
        const log: string[] = [];
        let release: () => void = () => {};
        const api: MermaidApi = {
            initialize: () => void log.push('initialize'),
            render: async (_id, chart) => {
                log.push(`start ${chart}`);
                if (chart === 'slow') await new Promise<void>((resolve) => (release = resolve));
                log.push(`end ${chart}`);
                return { svg: chart };
            },
        };
        startFrame(win, APP, api);
        send(ask(1, 'slow'));
        send(ask(2, 'fast'));
        await settled();
        expect(log).toEqual(['initialize', 'start slow']);
        release();
        await settled();
        expect(log).toEqual(['initialize', 'start slow', 'end slow', 'initialize', 'start fast', 'end fast']);
    });
});
