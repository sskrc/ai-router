import { useCallback, useRef, useState } from 'react';
import { useShortcutScope, useShortcuts } from '../shortcuts';

/**
 * A modal dialog keeps the rest of the app out of reach while it is open.
 *
 * `aria-modal="true"` only tells assistive technology to stop reading outside
 * the dialog; Tab and the pointer still went to the explorer behind the
 * preview and to the page behind every dialog (unnamed-icon-buttons-remaining-2026-10-14.md).
 * While a layer is open, everything underneath it carries `inert`, and focus
 * goes into the dialog and comes back to where it was when the dialog closes.
 *
 * What is underneath is every sibling on the way up from the dialog, wherever
 * it is drawn — inside the app, in a portal of its own, or inside another
 * dialog (a viewer's drawer inside the preview):
 *
 *  - except a backdrop (`.modal-backdrop`, `[data-modal-backdrop]`), which
 *    sits next to the card and still has to take the click that closes it.
 *    A backdrop that is itself a dialog, or holds one, is a layer underneath
 *    and does go inert: the people page draws its group dialog as the
 *    backdrop, and its delete confirmation opens beside it.
 *  - and at `<body>`, only the app (`#root`) and the layers already open. The
 *    other children of body are what open dialogs put there themselves — a
 *    menu or a popover portalled out of a dialog — and they stay live.
 *
 * A layer that covers only part of the screen says so (`covers: 'parent'`):
 * a viewer's drawer lies over the viewer's content behind a scrim, while the
 * viewer's toolbar and the preview's header above it stay visible and in use.
 * Only the drawer's siblings — the content under the scrim — go inert, and
 * the drawer is not `aria-modal`, since what is outside it is still there.
 *
 * Layers can close in any order, so `inert` is counted per element and taken
 * off when the last layer that wanted it closes. An element that was inert
 * before any layer opened is left alone.
 */

/** How many open layers want each element inert. */
const inertCounts = new Map<Element, number>();
/** The body-level element of every open layer, oldest first. */
const layerRoots: Element[] = [];
/** The dialog element of every open layer, oldest first. Two layers can share a root (a drawer inside the preview). */
const layerDialogs: Element[] = [];

const UNRENDERED = new Set(['SCRIPT', 'STYLE', 'TEMPLATE', 'LINK']);

const bodyLevel = (element: Element): Element => {
    let current = element;
    while (current.parentElement && current.parentElement !== document.body) current = current.parentElement;
    return current;
};

const BACKDROP = '.modal-backdrop, [data-modal-backdrop]';
const MODAL = '[aria-modal="true"]';

/** How much of the screen a layer takes away: everything, or what shares its parent. */
export type LayerCoverage = 'all' | 'parent';

const underneath = (dialog: Element, covers: LayerCoverage): Element[] => {
    const found: Element[] = [];
    for (let current: Element = dialog; current.parentElement; current = current.parentElement) {
        const parent = current.parentElement;
        for (const sibling of Array.from(parent.children)) {
            if (sibling === current || UNRENDERED.has(sibling.tagName)) continue;
            if (parent === document.body) {
                if (sibling.id === 'root' || layerRoots.includes(sibling)) found.push(sibling);
                continue;
            }
            if (sibling.matches(BACKDROP) && !sibling.matches(MODAL) && !sibling.querySelector(MODAL)) continue;
            found.push(sibling);
        }
        if (parent === document.body || covers === 'parent') break;
    }
    return found;
};

/** Opens a layer for `dialog`; the returned function closes it. */
export const openModalLayer = (dialog: HTMLElement, covers: LayerCoverage = 'all'): (() => void) => {
    const returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const root = bodyLevel(dialog);
    const owned: Element[] = [];
    for (const element of underneath(dialog, covers)) {
        const count = inertCounts.get(element) ?? 0;
        if (count === 0) {
            if (element.hasAttribute('inert')) continue;
            element.setAttribute('inert', '');
        }
        inertCounts.set(element, count + 1);
        owned.push(element);
    }
    // A partial layer is no layer for the ones that open above it: they take
    // the whole screen anyway.
    if (covers === 'all') layerRoots.push(root);
    layerDialogs.push(dialog);

    // Into the dialog, unless something in it already took focus (an
    // `autoFocus` field commits before this runs). The container itself is
    // `tabindex="-1"`, which the focus ring in index.css leaves alone.
    const focusDialog = () => {
        if (!dialog.hasAttribute('tabindex')) dialog.setAttribute('tabindex', '-1');
        dialog.focus({ preventScroll: true });
    };
    if (!dialog.contains(document.activeElement)) focusDialog();

    // The dialog's own content can take the focused element away with it —
    // the preview's previous card slides out with the button that had focus.
    // Focus then falls to <body>, outside every layer; put it back on the
    // dialog while this is the top layer.
    const keepFocus = new MutationObserver(() => {
        const active = document.activeElement;
        if ((!active || active === document.body) && layerDialogs[layerDialogs.length - 1] === dialog && dialog.isConnected) focusDialog();
    });
    keepFocus.observe(dialog, { childList: true, subtree: true });

    return () => {
        keepFocus.disconnect();
        for (const element of owned) {
            const count = (inertCounts.get(element) ?? 1) - 1;
            if (count > 0) {
                inertCounts.set(element, count);
            } else {
                inertCounts.delete(element);
                element.removeAttribute('inert');
            }
        }
        const index = covers === 'all' ? layerRoots.lastIndexOf(root) : -1;
        if (index >= 0) layerRoots.splice(index, 1);
        const dialogIndex = layerDialogs.lastIndexOf(dialog);
        if (dialogIndex >= 0) layerDialogs.splice(dialogIndex, 1);

        // Back to where focus was, unless the user has since put it somewhere
        // outside the dialog on purpose.
        const active = document.activeElement;
        const focusWasInDialog = !active || active === document.body || dialog.contains(active);
        if (focusWasInDialog && returnFocus?.isConnected && !returnFocus.closest('[inert]')) {
            returnFocus.focus({ preventScroll: true });
        }
    };
};

/**
 * A callback ref for the element that carries `role="dialog"` and
 * `aria-modal="true"`. The layer is open exactly while that element is
 * mounted, so it follows the dialog through conditional rendering and exit
 * animations without an `open` flag of its own.
 *
 * While it is open the dialog also owns the keyboard: an exclusive `modal`
 * shortcut scope, so nothing underneath (the preview, the explorer, the app)
 * sees a key, and Escape runs `onEscape` when given
 * (architecture-review-shortcuts-2026-10-18.md). The pages used to list their
 * open dialogs to raise that scope themselves, and a dialog built on another
 * shell took no keyboard at all. A layer that answers keys of its own holds
 * the keyboard in its own exclusive scope instead (`keyboard: false`): the
 * preview overlay, whose `preview` scope and the `player` scopes inside it sit
 * below `modal`.
 *
 * It handles both ways a callback ref is let go: React 19 calls the returned
 * cleanup, and framer-motion's `motion.*` components call the ref with `null`.
 */
export const useModalLayer = <T extends HTMLElement = HTMLElement>(
    covers: LayerCoverage = 'all',
    { onEscape, keyboard = true }: { onEscape?: () => void; keyboard?: boolean } = {},
) => {
    const close = useRef<(() => void) | null>(null);
    const [open, setOpen] = useState(false);
    const scope = useShortcutScope('modal', { enabled: open && keyboard, exclusive: true });
    useShortcuts(scope, { 'modal.close': onEscape ? () => { onEscape(); } : undefined });
    return useCallback((element: T | null) => {
        close.current?.();
        close.current = null;
        if (!element) {
            setOpen(false);
            return undefined;
        }
        const closeThis = openModalLayer(element, covers);
        close.current = closeThis;
        setOpen(true);
        return () => {
            if (close.current !== closeThis) return;
            close.current = null;
            closeThis();
            setOpen(false);
        };
    }, [covers]);
};
