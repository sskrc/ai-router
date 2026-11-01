import React, { useLayoutEffect, useMemo, useRef } from 'react';

/**
 * A sandboxed frame showing a document that runs its own inline scripts (the
 * HTML preview after "Run scripts", the .tsx preview).
 *
 * Not `srcDoc`: a srcdoc document inherits the app's CSP, which allows no
 * inline script (spa-csp-2026-10-05.md). The frame loads `/preview-frame.html`
 * instead - served with a CSP of its own - and is posted the document once it
 * says it is ready (public/preview-frame.js). That page takes one document, so
 * a different document gets a fresh frame (`key`).
 *
 * Use it only with a `sandbox` that leaves out `allow-same-origin`: the
 * document is the reader's file, and it must not reach the app's origin.
 */

interface ScriptedPreviewFrameProps {
    html: string;
    sandbox: string;
    title: string;
    /**
     * The page that becomes the document. The default takes the reader's own
     * file; `/simulation-frame.html` is the closed one the chat's simulations
     * run in (same hand-over, a policy that connects nowhere).
     */
    src?: string;
    className?: string;
    /** Passed through, for the PAPER frames that pin the light theme. */
    'data-theme'?: string;
}

/** FNV-1a: enough to tell one document from the next for a React key. */
function documentKey(html: string): string {
    let hash = 0x811c9dc5;
    for (let i = 0; i < html.length; i++) {
        hash ^= html.charCodeAt(i);
        hash = Math.imul(hash, 0x01000193);
    }
    return `${html.length}:${(hash >>> 0).toString(36)}`;
}

const ScriptedPreviewFrame: React.FC<ScriptedPreviewFrameProps> = ({ html, sandbox, title, className, src = '/preview-frame.html', ...rest }) => {
    const frameRef = useRef<HTMLIFrameElement>(null);
    const key = useMemo(() => documentKey(html), [html]);

    // A layout effect, so the listener is in place before the frame can load
    // and say it is ready: a message is its own task, and this runs in the
    // commit's.
    useLayoutEffect(() => {
        const onMessage = (event: MessageEvent) => {
            const frame = frameRef.current?.contentWindow;
            if (!frame || event.source !== frame) return;
            if ((event.data as { type?: unknown } | null)?.type !== 'preview-frame:ready') return;
            // The frame is an opaque origin, so '*' is the only target that
            // reaches it; it is the frame we just made, holding the reader's
            // own document.
            frame.postMessage({ type: 'preview-frame:load', html }, '*');
        };
        window.addEventListener('message', onMessage);
        return () => window.removeEventListener('message', onMessage);
    }, [html]);

    return (
        <iframe
            key={`${sandbox}|${src}|${key}`}
            ref={frameRef}
            title={title}
            sandbox={sandbox}
            src={src}
            className={className}
            {...rest}
        />
    );
};

export default ScriptedPreviewFrame;
