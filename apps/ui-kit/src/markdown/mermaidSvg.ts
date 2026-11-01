import createDOMPurify, { type Config, type DOMPurify as Purifier } from 'dompurify';

/**
 * The SVG a Mermaid chart comes back as, cleaned on the app's side.
 *
 * The chart is laid out in a sandboxed frame and only text comes back
 * (mermaidFrameClient.ts). That text is the answer of a page this module does
 * not control the inside of: mermaid's own escaping (`securityLevel: 'strict'`)
 * is a second reader of the chart, and a bug in it, or in a diagram type added
 * later, would put script into an SVG that then goes into the app's own DOM
 * through `dangerouslySetInnerHTML`. So the app cleans what it receives rather
 * than trust the frame's answer (security-leftovers-fixes-2026-10-30.md 47d).
 *
 * What a chart legitimately holds is kept: its `<style>`, markers and
 * gradients, and the `<foreignObject>` that carries an HTML label, with the
 * HTML a label is made of. What can run is dropped: script, event handlers,
 * `javascript:` URLs, frames, plugins. The reader's image policy
 * (imagePolicy.ts) runs after this, on what is left.
 *
 * `use` stays, but it may only point inside the document: a `use` of another
 * file is how an SVG pulls in someone else's markup.
 */

const OPTIONS: Config = {
    USE_PROFILES: { svg: true, svgFilters: true, html: true },
    ADD_TAGS: ['foreignObject', 'use'],
    // HTML is allowed inside a foreignObject (the label of a node) and nowhere
    // else in the SVG.
    HTML_INTEGRATION_POINTS: { foreignobject: true },
    FORBID_TAGS: ['script', 'iframe', 'frame', 'frameset', 'object', 'embed', 'base', 'meta', 'portal', 'animate', 'set', 'animateTransform', 'animateMotion'],
    // `target` is how a link would take over a window; the link is shown as
    // text and opened by the reader.
    FORBID_ATTR: ['target'],
};

let purifier: Purifier | null = null;

const mermaidPurifier = (): Purifier => {
    if (purifier) return purifier;
    // Its own instance, so the hook does not apply to other callers.
    const instance = createDOMPurify(window);
    instance.addHook('afterSanitizeAttributes', (node) => {
        if (node.localName !== 'use') return;
        for (const name of ['href', 'xlink:href']) {
            const value = node.getAttribute(name);
            if (value !== null && !value.trim().startsWith('#')) node.removeAttribute(name);
        }
    });
    purifier = instance;
    return instance;
};

/** `svg` is the frame's answer, untrusted text. Returns SVG markup. */
export const sanitizeMermaidSvg = (svg: string): string => {
    if (!svg) return svg;
    return mermaidPurifier().sanitize(svg, OPTIONS) as string;
};
