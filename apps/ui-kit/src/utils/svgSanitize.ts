/**
 * Minimal SVG sanitizer for markup produced by third-party renderers
 * (gerber-to-svg, etc.) that we inject into the app document via
 * dangerouslySetInnerHTML. The generated markup is expected to be pure
 * geometry; anything that could execute or load foreign content is removed:
 * script / foreignObject / iframe-like elements, event handler attributes,
 * and every URL that is not a reference inside the document.
 *
 * Geometry only ever points at itself (`<use href="#pad">`,
 * `mask="url(#clip)"`). An `<image>`, `<feImage>` or `<use>` naming anything
 * else would be fetched the moment the picture is shown, with nothing in the
 * app's CSP to stop it (security-review-2026-10-06.md SR-79). Only a link
 * (`<a>`) keeps an ordinary address, because it needs a click.
 */

const FORBIDDEN_ELEMENTS = new Set([
    'script',
    'foreignobject',
    'iframe',
    'object',
    'embed',
    'animate',
    'set',
    'style',
]);

/**
 * Attributes that name a resource, by local name: `xlink:href` is `href` in
 * the XLink namespace whatever prefix the markup gave it, and `x:href` with
 * `xmlns:x` bound to XLink is the same attribute (SC-69).
 */
const URL_ATTRIBUTES = new Set(['href', 'src']);

/** What a link may point at: this document, this app, or a web page. */
const SAFE_LINK_URL = /^(#|\/|https?:\/\/)/i;

/** CSS that can fetch: `url(...)` is read below; these are refused outright. */
const CSS_FETCHES = /\\|@import|image-set\(/i;
const CSS_URL = /url\(\s*(['"]?)\s*([^'")\s]*)/gi;

/**
 * True when `css` (a `style` attribute, a presentation attribute such as
 * `fill`, or a stylesheet) would fetch something `permitted` refuses. A CSS
 * escape (`u\72l(`) is refused rather than decoded, so a spelling this does
 * not know cannot slip past it.
 */
export const cssFetchesOutside = (css: string, permitted: (target: string) => boolean): boolean =>
    CSS_FETCHES.test(css) || Array.from(css.matchAll(CSS_URL)).some((match) => !permitted(match[2]));

const isInDocumentReference = (value: string) => value.trim().startsWith('#');

/**
 * The wrapper the fragment is re-parsed inside.
 *
 * `xmlns:xlink` is not optional. Callers hand us the INSIDE of an `<svg>` —
 * they strip the root element to re-parent the geometry — and the root is
 * where the generator declared its namespaces. We parse as `image/svg+xml`,
 * which is real XML: an undeclared prefix is a fatal error, not a warning, so
 * a single `xlink:href` anywhere in the fragment fails the whole parse and
 * this function returns '' for the entire layer.
 *
 * That is not hypothetical. gerber-to-svg puts every pad in `<defs>` and
 * places it with `<use xlink:href="#...">`, so before this declaration was
 * here, every Gerber layer carrying a pad — which is every copper, mask,
 * paste and drill layer of every real board — came back empty. Only the
 * silkscreen and the outline, which happen to be pure strokes, survived, and
 * the viewer drew those and looked plausible. Nothing logs when it happens.
 */
const WRAPPER_OPEN =
    '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">';

/**
 * Sanitized markup, ready for {@link replaceWithSvgMarkup}. It is XML: put it
 * into the page only with that function, never through `innerHTML`, whose
 * HTML parser reads `<?…>`, `<![CDATA[…]]>` and some element names (`img`,
 * `p`, `font`…) differently and would let them out of the SVG
 * (security-review-fixes-2026-10-07.md SC-69).
 */
export function sanitizeSvgMarkup(markup: string): string {
    if (!markup) return '';
    let doc: Document;
    try {
        doc = new DOMParser().parseFromString(`${WRAPPER_OPEN}${markup}</svg>`, 'image/svg+xml');
    } catch {
        return '';
    }
    if (doc.querySelector('parsererror')) return '';

    const root = doc.documentElement;
    scrubSvgTree(root);
    return root.innerHTML;
}

/**
 * Puts markup from {@link sanitizeSvgMarkup} into `target` as nodes: parsed as
 * the XML it is, inside the same namespaced wrapper, and imported, so the HTML
 * parser never reads it (SC-69). Anything that does not parse leaves `target`
 * empty.
 */
export function replaceWithSvgMarkup(target: Element, markup: string): void {
    if (!markup) {
        target.replaceChildren();
        return;
    }
    const doc = new DOMParser().parseFromString(`${WRAPPER_OPEN}${markup}</svg>`, 'image/svg+xml');
    if (doc.querySelector('parsererror')) {
        target.replaceChildren();
        return;
    }
    const owner = target.ownerDocument;
    target.replaceChildren(...Array.from(doc.documentElement.childNodes, (node) => owner.importNode(node, true)));
}

/**
 * The same cleaning, applied in place to an SVG element that is about to be
 * inserted into the app document -- e.g. what @viz-js/viz renders, where a
 * node's `URL` attribute becomes `<a xlink:href="javascript:...">` verbatim.
 * Returns the element for chaining.
 */
export function sanitizeSvgElement<T extends Element>(element: T): T {
    scrubSvgTree(element);
    return element;
}

function scrubSvgTree(root: Element): void {
    const doc = root.ownerDocument;
    // Elements, and the nodes that are neither elements nor text: processing
    // instructions, CDATA sections and comments carry nothing geometry needs,
    // and the first two read as something else to an HTML parser (SC-69).
    // Read here, not at load: the module is imported where there is no DOM.
    const shown = NodeFilter.SHOW_ELEMENT
        | NodeFilter.SHOW_PROCESSING_INSTRUCTION
        | NodeFilter.SHOW_CDATA_SECTION
        | NodeFilter.SHOW_COMMENT;
    const walker = doc.createTreeWalker(root, shown);
    const toRemove: Node[] = [];
    let current: Node | null = root;
    while (current) {
        if (current.nodeType !== Node.ELEMENT_NODE) {
            toRemove.push(current);
            current = walker.nextNode();
            continue;
        }
        const node = current as Element;
        const tag = node.localName.toLowerCase();
        if (FORBIDDEN_ELEMENTS.has(tag)) {
            toRemove.push(node);
        } else {
            const isLink = tag === 'a';
            for (const attr of Array.from(node.attributes)) {
                const name = attr.localName.toLowerCase();
                if (name.startsWith('on')) {
                    node.removeAttributeNode(attr);
                } else if (URL_ATTRIBUTES.has(name)) {
                    const value = attr.value.trim();
                    const allowed = isLink ? SAFE_LINK_URL.test(value) : isInDocumentReference(value);
                    if (!allowed) node.removeAttributeNode(attr);
                } else if (cssFetchesOutside(attr.value, isInDocumentReference)) {
                    node.removeAttributeNode(attr);
                }
            }
        }
        current = walker.nextNode();
    }
    for (const node of toRemove) node.parentNode?.removeChild(node);
}
