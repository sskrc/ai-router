// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { sanitizeMermaidSvg } from '../mermaidSvg';

// 47d: the SVG the Mermaid frame sends back is cleaned by the app before it
// goes into the page, whatever the frame did.

// The shape of mermaid's own output: a style, markers, a group per node with
// an HTML label in a foreignObject, and an edge path.
const chart = `<svg xmlns="http://www.w3.org/2000/svg" id="m1" width="100%" viewBox="0 0 200 100" role="graphics-document document" aria-roledescription="flowchart-v2">
<style>#m1{font-family:sans-serif;fill:#333}#m1 .node rect{fill:#ececff;stroke:#9370db}</style>
<g><marker id="m1_flowchart-v2-pointEnd" viewBox="0 0 10 10" refX="5" refY="5" markerUnits="userSpaceOnUse" markerWidth="8" markerHeight="8" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z" class="arrowMarkerPath"/></marker></g>
<g class="root"><g class="nodes"><g class="node default" id="flowchart-A-0" transform="translate(50, 30)"><rect class="basic label-container" x="-20" y="-15" width="40" height="30"/>
<g class="label" transform="translate(-10, -8)"><foreignObject width="20" height="16"><div xmlns="http://www.w3.org/1999/xhtml" style="display: inline-block; white-space: nowrap;"><span class="nodeLabel"><p>Start <b>here</b></p></span></div></foreignObject></g></g></g>
<g class="edgePaths"><path d="M70,30L120,30" class="edge-thickness-normal" marker-end="url(#m1_flowchart-v2-pointEnd)"/></g></g></svg>`;

describe('sanitizeMermaidSvg', () => {
    it('keeps what a chart is made of', () => {
        const out = sanitizeMermaidSvg(chart);
        const doc = new DOMParser().parseFromString(out, 'text/html');
        expect(doc.querySelector('svg')?.getAttribute('viewBox')).toBe('0 0 200 100');
        expect(doc.querySelector('style')?.textContent).toContain('#m1 .node rect');
        expect(doc.querySelector('marker')).not.toBeNull();
        expect(doc.querySelector('path[marker-end]')?.getAttribute('marker-end')).toBe('url(#m1_flowchart-v2-pointEnd)');
        expect(doc.querySelector('foreignObject')).not.toBeNull();
        expect(doc.querySelector('foreignObject .nodeLabel b')?.textContent).toBe('here');
        expect(doc.querySelector('g.node')?.getAttribute('transform')).toBe('translate(50, 30)');
    });

    it('drops script, handlers, javascript: links and frames', () => {
        const out = sanitizeMermaidSvg(
            `<svg xmlns="http://www.w3.org/2000/svg" onload="steal()"><script>steal()</script>` +
                `<g onclick="steal()"><a href="javascript:steal()"><text>x</text></a></g>` +
                `<foreignObject><iframe src="https://evil.example/"></iframe><img src="x" onerror="steal()"><div onmouseover="steal()">t</div></foreignObject>` +
                `<animate attributeName="href" values="javascript:steal()"/><set attributeName="href" to="javascript:steal()"/></svg>`,
        );
        for (const bad of ['<script', 'onload', 'onclick', 'onerror', 'onmouseover', 'javascript:', '<iframe', '<animate', '<set']) {
            expect(out, bad).not.toContain(bad);
        }
        expect(out).toContain('<text>x</text>');
    });

    it('lets a use point only inside the document', () => {
        const out = sanitizeMermaidSvg(
            `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><use href="https://evil.example/a.svg#x"/><use xlink:href="//evil.example/a.svg#x"/><use href="#local"/></svg>`,
        );
        const doc = new DOMParser().parseFromString(out, 'text/html');
        const uses = Array.from(doc.querySelectorAll('use'));
        expect(uses).toHaveLength(3);
        expect(uses.map((u) => u.getAttribute('href') ?? u.getAttribute('xlink:href'))).toEqual([null, null, '#local']);
    });

    it('returns an empty answer as it is', () => {
        expect(sanitizeMermaidSvg('')).toBe('');
    });
});
