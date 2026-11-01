import {
    MERMAID_FRAME_ERROR,
    MERMAID_FRAME_READY,
    MERMAID_FRAME_RESULT,
    parseRenderRequest,
    type MermaidFrameReply,
} from './protocol';
import { renderChart, type MermaidApi } from './render';

/**
 * What the frame needs of its window. A parameter and not the global, so the
 * checks below (opaque origin, parent, source, origin) can be tested with a
 * window that is not jsdom's.
 */
export interface FrameWindow {
    /** 'null' in an opaque origin, which is what `sandbox` without allow-same-origin makes. */
    origin: string;
    parent: { postMessage(message: unknown, targetOrigin: string): void };
    addEventListener(type: 'message', listener: (event: MessageEvent) => void): void;
}

/**
 * Starts the frame's side of protocol.ts. Returns whether it started.
 *
 * It works only as a sandboxed frame of the app (an opaque origin, which
 * `win.origin === 'null'` says, with a parent that is another window): opened
 * as a page of its own on the app's origin it would be a mermaid with the
 * app's rights, so it stays idle. Only the parent, from `appOrigin` (the
 * URL's origin, which is the app's even when the document is opaque), is
 * listened to.
 */
export const startFrame = (win: FrameWindow, appOrigin: string, mermaid: MermaidApi): boolean => {
    if (win.origin !== 'null' || (win.parent as unknown) === win) return false;

    const reply = (message: MermaidFrameReply) => {
        win.parent.postMessage(message, appOrigin);
    };

    // One chart at a time: initialize() sets mermaid's one config, and a
    // second request must not change it under a chart that is being drawn.
    let queue: Promise<void> = Promise.resolve();

    win.addEventListener('message', (event: MessageEvent) => {
        if (event.source !== win.parent || event.origin !== appOrigin) return;
        const request = parseRenderRequest(event.data);
        if (!request) return;
        queue = queue.then(async () => {
            try {
                reply({ type: MERMAID_FRAME_RESULT, id: request.id, svg: await renderChart(mermaid, request) });
            } catch (err) {
                reply({
                    type: MERMAID_FRAME_ERROR,
                    id: request.id,
                    message: err instanceof Error ? err.message : String(err),
                });
            }
        });
    });
    reply({ type: MERMAID_FRAME_READY });
    return true;
};
