// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import GrowiMarkdownPreview from '../GrowiMarkdownPreview';

// security-review-fixes-2026-10-07.md SC-67: a Mermaid diagram goes into the app's
// own DOM, so even in a file's preview (no policy from the caller) it keeps no
// reference to another server.

// The chart is drawn in the Mermaid frame (SE-3); this test is about what the
// app does with the SVG the frame sends back. The frame's own CSP (img-src
// data: blob:) refuses this origin's images too, so a same-origin <image> is
// not what a real frame returns now; the app's policy is kept as the second
// layer, for an SVG that arrives some other way.
vi.mock('../mermaidFrameClient', () => ({
    renderMermaid: async () =>
        '<svg xmlns="http://www.w3.org/2000/svg"><image href="https://t.example/x.png"/><image href="/api/fs/files/u/thumbnail"/><use href="#marker"/></svg>',
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement | null = null;
afterEach(() => {
    host?.remove();
    host = null;
});

describe('a Mermaid diagram in a file preview', () => {
    it('loses references to another server and keeps this origin and the document', async () => {
        host = document.createElement('div');
        document.body.appendChild(host);
        const root = createRoot(host);
        await act(async () => {
            root.render(<GrowiMarkdownPreview content={'```mermaid\ngraph TD; A-->B\n```'} variant="light" />);
        });
        for (let i = 0; i < 40 && !host.querySelector('svg'); i++) {
            await act(async () => {
                await new Promise((resolve) => setTimeout(resolve, 50));
            });
        }
        const svg = host.querySelector('svg');
        expect(svg).not.toBeNull();
        const hrefs = Array.from(svg!.querySelectorAll('image, use')).map((el) => el.getAttribute('href'));
        expect(hrefs).not.toContain('https://t.example/x.png');
        expect(hrefs).toContain('/api/fs/files/u/thumbnail');
        expect(hrefs).toContain('#marker');
        act(() => root.unmount());
    });
});
