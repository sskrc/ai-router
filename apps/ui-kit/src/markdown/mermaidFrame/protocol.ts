/**
 * What the app and the Mermaid frame say to each other (postMessage).
 *
 * The frame (public/mermaid-frame.html, entry.ts) lays a chart out for the
 * app. A chart is whatever the AI chat's model, a file or a tool wrote, so
 * mermaid runs there and not in the app's own window: it fetches a node's
 * `img` while it lays out, before any policy on the finished SVG can apply
 * (security-review-2026-10-12.md SE-3). The frame is sandboxed (an opaque
 * origin) and its CSP lets it load no image from the network, so the only
 * thing that leaves it is the SVG text below.
 */

export const MERMAID_FRAME_PATH = '/mermaid-frame.html';

/** The frame has loaded its script and listens. Frame to app. */
export const MERMAID_FRAME_READY = 'mermaid-frame:ready';
/** Draw `chart` with `themeVariables`. App to frame. */
export const MERMAID_FRAME_RENDER = 'mermaid-frame:render';
/** The finished SVG for request `id`. Frame to app. */
export const MERMAID_FRAME_RESULT = 'mermaid-frame:result';
/** Request `id` failed with `message`. Frame to app. */
export const MERMAID_FRAME_ERROR = 'mermaid-frame:error';

export type MermaidThemeVariables = Record<string, string | boolean>;

export interface MermaidRenderRequest {
    type: typeof MERMAID_FRAME_RENDER;
    id: number;
    chart: string;
    themeVariables: MermaidThemeVariables;
}

export type MermaidFrameReply =
    | { type: typeof MERMAID_FRAME_READY }
    | { type: typeof MERMAID_FRAME_RESULT; id: number; svg: string }
    | { type: typeof MERMAID_FRAME_ERROR; id: number; message: string };

/** What the frame accepts: a number, a string, and plain strings and booleans. */
export const parseRenderRequest = (data: unknown): MermaidRenderRequest | null => {
    if (typeof data !== 'object' || data === null) return null;
    const { type, id, chart, themeVariables } = data as Record<string, unknown>;
    if (type !== MERMAID_FRAME_RENDER || typeof id !== 'number' || typeof chart !== 'string') return null;
    if (typeof themeVariables !== 'object' || themeVariables === null || Array.isArray(themeVariables)) return null;
    const variables: MermaidThemeVariables = {};
    for (const [key, value] of Object.entries(themeVariables)) {
        if (typeof value !== 'string' && typeof value !== 'boolean') return null;
        variables[key] = value;
    }
    return { type, id, chart, themeVariables: variables };
};

/** What the app accepts from the frame. */
export const parseFrameReply = (data: unknown): MermaidFrameReply | null => {
    if (typeof data !== 'object' || data === null) return null;
    const { type, id, svg, message } = data as Record<string, unknown>;
    if (type === MERMAID_FRAME_READY) return { type };
    if (type === MERMAID_FRAME_RESULT && typeof id === 'number' && typeof svg === 'string') return { type, id, svg };
    if (type === MERMAID_FRAME_ERROR && typeof id === 'number' && typeof message === 'string') return { type, id, message };
    return null;
};
