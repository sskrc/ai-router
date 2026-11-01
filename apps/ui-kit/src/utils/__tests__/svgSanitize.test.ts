// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { replaceWithSvgMarkup, sanitizeSvgElement, sanitizeSvgMarkup } from '../svgSanitize';

const SVG_NS = 'http://www.w3.org/2000/svg';
const XLINK_NS = 'http://www.w3.org/1999/xlink';

describe('sanitizeSvgElement', () => {
    it('drops javascript: links and handlers from a rendered graph, keeps ordinary links', () => {
        const svg = document.createElementNS(SVG_NS, 'svg');
        const bad = document.createElementNS(SVG_NS, 'a');
        bad.setAttributeNS(XLINK_NS, 'xlink:href', 'javascript:void(0)');
        bad.setAttribute('onclick', 'void(0)');
        const good = document.createElementNS(SVG_NS, 'a');
        good.setAttributeNS(XLINK_NS, 'xlink:href', 'https://example.com/');
        svg.append(bad, good, document.createElementNS(SVG_NS, 'script'));

        sanitizeSvgElement(svg);

        expect(bad.getAttribute('xlink:href')).toBeNull();
        expect(bad.getAttribute('onclick')).toBeNull();
        expect(good.getAttribute('xlink:href')).toBe('https://example.com/');
        expect(svg.querySelector('script')).toBeNull();
    });

    it('cleans the root element itself too', () => {
        const svg = document.createElementNS(SVG_NS, 'svg');
        svg.setAttribute('onload', 'void(0)');
        sanitizeSvgElement(svg);
        expect(svg.getAttribute('onload')).toBeNull();
    });
});

describe('sanitizeSvgMarkup', () => {
    it('still keeps xlink references to local defs', () => {
        const out = sanitizeSvgMarkup('<defs><circle id="p" r="1"/></defs><use xlink:href="#p"/>');
        // jsdom writes the xlink prefix as ns1; browsers keep `xlink:`.
        expect(out).toMatch(/:href="#p"/);
    });
});

// security-review-2026-10-06.md SR-79: the SVG goes into the app's DOM, so a
// URL in it is fetched as soon as it is shown.
describe('external references', () => {
    it('keeps only references inside the document on anything but a link', () => {
        const out = sanitizeSvgMarkup(
            '<image href="https://evil.example/p.png" width="5"/>'
            + '<image xlink:href="//evil.example/q.png"/>'
            + '<filter id="f"><feImage href="https://evil.example/r.svg"/></filter>'
            + '<use href="/api/fs/files/x/content#a"/>'
            + '<use xlink:href="blob:https://rag.example/0b3c"/>'
            + '<use xlink:href="#pad"/>',
        );
        expect(out).not.toContain('evil.example');
        expect(out).not.toContain('/api/fs/files');
        expect(out).not.toContain('blob:');
        expect(out).toContain('width="5"');
        expect(out).toMatch(/:href="#pad"/);
    });

    it('drops CSS that would fetch, keeps url(#...) masks and clips', () => {
        const out = sanitizeSvgMarkup(
            '<rect id="a" style="fill:url(https://evil.example/x)"/>'
            + '<rect id="b" fill="url(\'//evil.example/y\')"/>'
            + '<rect id="c" style="background:u\\72l(https://evil.example/z)"/>'
            + '<rect id="d" mask="url(#m)" clip-path="url( #c )"/>',
        );
        expect(out).not.toContain('evil.example');
        expect(out).toContain('mask="url(#m)"');
        expect(out).toContain('clip-path="url( #c )"');
    });

    it('lets a link keep a web address (it needs a click) but not a script', () => {
        const svg = document.createElementNS(SVG_NS, 'svg');
        const link = document.createElementNS(SVG_NS, 'a');
        link.setAttributeNS(XLINK_NS, 'xlink:href', 'https://example.com/doc');
        const image = document.createElementNS(SVG_NS, 'image');
        image.setAttributeNS(XLINK_NS, 'xlink:href', 'https://example.com/p.png');
        svg.append(link, image);
        sanitizeSvgElement(svg);
        expect(link.getAttribute('xlink:href')).toBe('https://example.com/doc');
        expect(image.getAttribute('xlink:href')).toBeNull();
    });
});

// security-review-fixes-2026-10-07.md SC-69: nothing in the cleaned markup reads as
// HTML, and it goes into the page as nodes, never through the HTML parser.
describe('markup that an HTML parser would read differently', () => {
    it('drops processing instructions, CDATA and comments', () => {
        const out = sanitizeSvgMarkup(
            '<g><?x a><img src=x>?><![CDATA[<img src=y>]]><!-- <img src=z> --><circle r="1"/></g>',
        );
        for (const bad of ['<?', 'CDATA', '<!--', 'img']) expect(out, bad).not.toContain(bad);
        expect(out).toContain('<circle');
    });

    it('judges attributes by local name, whatever the prefix', () => {
        const out = sanitizeSvgMarkup(
            '<g xmlns:x="http://www.w3.org/1999/xlink"><image x:href="https://evil.example/p.png" x:onload="void(0)"/><use x:href="#pad"/></g>',
        );
        expect(out).not.toContain('evil.example');
        expect(out).not.toContain('onload');
        expect(out).toMatch(/:href="#pad"/);
    });

    it('puts the markup in as the SVG nodes it was parsed into', () => {
        const svg = document.createElementNS(SVG_NS, 'svg');
        document.body.appendChild(svg);
        // An element named like an HTML one stays an SVG element: the HTML
        // parser, by the current spec, would take `img` out of the SVG.
        replaceWithSvgMarkup(svg, '<img/><circle r="1"/>');
        expect(Array.from(svg.childNodes, (node) => (node as Element).namespaceURI)).toEqual([SVG_NS, SVG_NS]);
        replaceWithSvgMarkup(svg, '<g><circle r="2"/></g>');
        expect(svg.querySelectorAll('circle')).toHaveLength(1);
        replaceWithSvgMarkup(svg, '<not closed');
        expect(svg.childNodes).toHaveLength(0);
        svg.remove();
    });
});
