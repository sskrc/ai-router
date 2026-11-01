// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { motion } from 'framer-motion';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ShortcutProvider, useShortcutScope, useShortcuts } from '../../shortcuts';
import '../../shortcuts/__tests__/testRows';
import { openModalLayer, useModalLayer } from '../useModalLayer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const el = (tag: string, parent: Element, attrs: Record<string, string> = {}) => {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
    parent.appendChild(node);
    return node;
};
const inert = (node: Element) => node.hasAttribute('inert');

let app: HTMLElement;
let appButton: HTMLElement;

beforeEach(() => {
    document.body.innerHTML = '';
    app = el('div', document.body, { id: 'root' });
    appButton = el('button', app);
    appButton.focus();
});

afterEach(() => {
    document.body.innerHTML = '';
});

describe('openModalLayer', () => {
    it('makes the app inert, leaves other body children live, and returns focus', () => {
        // A menu some open dialog portalled to body: not part of the app.
        const menu = el('div', document.body);
        const dialog = el('div', document.body, { role: 'dialog' });
        const close = openModalLayer(dialog);
        expect(inert(app)).toBe(true);
        expect(inert(menu)).toBe(false);
        expect(inert(dialog)).toBe(false);
        expect(document.activeElement).toBe(dialog);
        expect(dialog.getAttribute('tabindex')).toBe('-1');

        dialog.remove();
        close();
        expect(inert(app)).toBe(false);
        expect(document.activeElement).toBe(appButton);
    });

    it('leaves the backdrop in its own portal live, and nothing else there', () => {
        const portal = el('div', document.body);
        const backdrop = el('div', portal, { class: 'modal-backdrop' });
        const other = el('button', portal);
        const dialog = el('div', portal);
        const close = openModalLayer(dialog);
        expect(inert(app)).toBe(true);
        expect([inert(backdrop), inert(other)]).toEqual([false, true]);
        close();
    });

    it('puts the rest of a dialog out of reach under a drawer drawn inside it', () => {
        const preview = el('div', document.body);
        const closePreview = openModalLayer(preview);
        const canvas = el('canvas', preview);
        const scrim = el('div', preview, { 'data-modal-backdrop': '' });
        const drawer = el('aside', preview);
        const closeDrawer = openModalLayer(drawer);
        expect([inert(canvas), inert(scrim), inert(preview), inert(app)]).toEqual([true, false, false, true]);
        expect(document.activeElement).toBe(drawer);
        drawer.remove();
        closeDrawer();
        expect([inert(canvas), inert(app)]).toEqual([false, true]);
        closePreview();
        expect(inert(app)).toBe(false);
    });

    it('puts the layer underneath out of reach too, and gives it back', () => {
        const preview = el('div', document.body);
        const closePreview = openModalLayer(preview);
        const confirm = el('div', document.body);
        const closeConfirm = openModalLayer(confirm);
        expect(inert(preview)).toBe(true);
        expect(inert(app)).toBe(true);

        confirm.remove();
        closeConfirm();
        expect(inert(preview)).toBe(false);
        expect(inert(app)).toBe(true);

        preview.remove();
        closePreview();
        expect(inert(app)).toBe(false);
    });

    it('survives layers closing out of order', () => {
        const first = el('div', document.body);
        const closeFirst = openModalLayer(first);
        const second = el('div', document.body);
        const closeSecond = openModalLayer(second);

        first.remove();
        closeFirst();
        expect(inert(app)).toBe(true);

        second.remove();
        closeSecond();
        expect(inert(app)).toBe(false);
    });

    it('walks up from a dialog drawn inside the app', () => {
        const main = el('main', app);
        const sidebar = el('nav', main);
        const content = el('section', main);
        const list = el('ul', content);
        const backdrop = el('div', content, { 'data-modal-backdrop': '' });
        const dialog = el('div', content);
        const close = openModalLayer(dialog);
        expect([inert(sidebar), inert(list)]).toEqual([true, true]);
        expect(inert(backdrop)).toBe(false);
        expect([inert(app), inert(main), inert(content), inert(dialog)]).toEqual([false, false, false, false]);
        close();
        expect([inert(sidebar), inert(list)]).toEqual([false, false]);
    });

    it('takes a backdrop that is itself a dialog as a layer underneath', () => {
        const page = el('div', app);
        const grid = el('ul', page);
        const group = el('div', page, { class: 'modal-backdrop', role: 'dialog', 'aria-modal': 'true' });
        const closeGroup = openModalLayer(group);
        expect(inert(grid)).toBe(true);
        const confirm = el('div', page, { class: 'modal-backdrop', role: 'alertdialog', 'aria-modal': 'true' });
        const closeConfirm = openModalLayer(confirm);
        expect(inert(group)).toBe(true);
        confirm.remove();
        closeConfirm();
        expect(inert(group)).toBe(false);
        expect(inert(grid)).toBe(true);
        closeGroup();
        expect(inert(grid)).toBe(false);
    });

    it('leaves an element that was inert on its own alone', () => {
        const parked = el('div', app);
        const main = el('div', app);
        parked.setAttribute('inert', '');
        const dialog = el('div', main);
        const close = openModalLayer(dialog);
        close();
        expect(inert(parked)).toBe(true);
    });

    it('puts focus back on the dialog when its content takes the focused element away', async () => {
        const dialog = el('div', document.body);
        const card = el('div', dialog);
        const button = el('button', card);
        const close = openModalLayer(dialog);
        button.focus();
        card.remove();
        await Promise.resolve();
        expect(document.activeElement).toBe(dialog);
        close();
    });

    it('takes away only what a partial layer covers', () => {
        const preview = el('div', document.body);
        const closePreview = openModalLayer(preview);
        const toolbar = el('div', preview);
        const stage = el('div', preview);
        const canvas = el('canvas', stage);
        const scrim = el('div', stage, { 'data-modal-backdrop': '' });
        const drawer = el('aside', stage);
        const closeDrawer = openModalLayer(drawer, 'parent');
        expect([inert(canvas), inert(scrim), inert(toolbar), inert(stage)]).toEqual([true, false, false, false]);
        expect(document.activeElement).toBe(drawer);
        // A full layer above it still takes everything else.
        const confirm = el('div', document.body);
        const closeConfirm = openModalLayer(confirm);
        expect(inert(preview)).toBe(true);
        confirm.remove();
        closeConfirm();
        expect(inert(preview)).toBe(false);
        closeDrawer();
        expect(inert(canvas)).toBe(false);
        closePreview();
    });

    it('gives focus back to the top dialog only, when two share a root', async () => {
        const preview = el('div', document.body);
        const closePreview = openModalLayer(preview);
        const drawer = el('aside', preview);
        const row = el('button', drawer);
        const closeDrawer = openModalLayer(drawer);
        row.focus();
        row.remove();
        await Promise.resolve();
        expect(document.activeElement).toBe(drawer);
        closeDrawer();
        closePreview();
    });

    it('keeps focus that a field in the dialog already took', () => {
        const dialog = el('div', document.body);
        const field = el('input', dialog);
        field.focus();
        const close = openModalLayer(dialog);
        expect(document.activeElement).toBe(field);
        expect(dialog.hasAttribute('tabindex')).toBe(false);
        close();
    });
});

describe('useModalLayer', () => {
    let host: HTMLElement;
    let root: Root;

    beforeEach(() => {
        host = el('div', document.body);
        root = createRoot(host);
    });

    afterEach(() => {
        act(() => root.unmount());
    });

    const Plain = ({ open }: { open: boolean }) => {
        const ref = useModalLayer<HTMLDivElement>();
        return open ? <div ref={ref} role="dialog" aria-modal="true" /> : null;
    };

    const Animated = ({ open }: { open: boolean }) => {
        const ref = useModalLayer<HTMLDivElement>();
        return open ? <motion.div ref={ref} role="dialog" aria-modal="true" /> : null;
    };

    for (const [name, Dialog] of [['a plain element', Plain], ['a motion element', Animated]] as const) {
        it(`opens while ${name} is mounted and closes with it`, () => {
            // `host` is a body child the test made, like a portal: the app is `#root`.
            act(() => root.render(<Dialog open />));
            expect(inert(app)).toBe(true);
            act(() => root.render(<Dialog open={false} />));
            expect(inert(app)).toBe(false);
            act(() => root.render(<Dialog open />));
            expect(inert(app)).toBe(true);
            act(() => root.render(<Dialog open={false} />));
            expect(inert(app)).toBe(false);
        });
    }
});

describe('useModalLayer and the keyboard', () => {
    let host: HTMLElement;
    let root: Root;

    beforeEach(() => {
        host = el('div', document.body);
        root = createRoot(host);
    });

    afterEach(() => {
        act(() => root.unmount());
    });

    const Explorer = ({ onGoUp }: { onGoUp: () => void }) => {
        const scope = useShortcutScope('explorer');
        useShortcuts(scope, { 'explorer.goUp': () => { onGoUp(); } });
        return null;
    };

    const Dialog = ({ open, onEscape, keyboard }: { open: boolean; onEscape?: () => void; keyboard?: boolean }) => {
        const ref = useModalLayer<HTMLDivElement>('all', { onEscape, keyboard });
        return open ? <div ref={ref} role="dialog" aria-modal="true" /> : null;
    };

    const press = (init: KeyboardEventInit) => {
        act(() => {
            window.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }));
        });
    };
    const goUp = { key: 'ArrowUp', code: 'ArrowUp', altKey: true };

    it('takes the keyboard while open and gives it Escape', () => {
        const onGoUp = vi.fn();
        const onEscape = vi.fn();
        const page = (open: boolean) => (
            <ShortcutProvider>
                <Explorer onGoUp={onGoUp} />
                <Dialog open={open} onEscape={onEscape} />
            </ShortcutProvider>
        );
        act(() => root.render(page(true)));
        press(goUp);
        press({ key: 'Escape', code: 'Escape' });
        expect(onGoUp).not.toHaveBeenCalled();
        expect(onEscape).toHaveBeenCalledTimes(1);

        act(() => root.render(page(false)));
        appButton.blur();
        press(goUp);
        expect(onGoUp).toHaveBeenCalledTimes(1);
    });

    it('gives Escape to the layer opened last, even one that stayed mounted', () => {
        const first = vi.fn();
        const later = vi.fn();
        const page = (laterOpen: boolean) => (
            <ShortcutProvider>
                <Dialog open={laterOpen} onEscape={later} />
                <Dialog open onEscape={first} />
            </ShortcutProvider>
        );
        act(() => root.render(page(false)));
        act(() => root.render(page(true)));
        press({ key: 'Escape', code: 'Escape' });
        expect(later).toHaveBeenCalledTimes(1);
        expect(first).not.toHaveBeenCalled();
    });

    it('leaves the keyboard alone for a layer that holds it in a scope of its own', () => {
        const onGoUp = vi.fn();
        act(() => root.render(
            <ShortcutProvider>
                <Explorer onGoUp={onGoUp} />
                <Dialog open keyboard={false} />
            </ShortcutProvider>,
        ));
        press(goUp);
        expect(onGoUp).toHaveBeenCalledTimes(1);
    });
});
