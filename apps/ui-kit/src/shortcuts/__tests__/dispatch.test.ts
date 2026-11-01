import { describe, expect, it, vi } from 'vitest';
import {
    byPrecedence,
    dispatchShortcut,
    isScopeReachable,
    orderScopes,
    type ScopeRecord,
    type ShortcutHandlerMap,
} from '../dispatch';
import { findShortcutConflicts } from '../registry';
import type { ShortcutScopeName } from '../registry';

const scope = (
    name: ShortcutScopeName,
    handlers: ShortcutHandlerMap,
    overrides: Partial<ScopeRecord> = {}
): ScopeRecord => ({
    sequence: 0,
    name,
    enabled: true,
    exclusive: false,
    handlers,
    ...overrides,
});

/** A KeyboardEvent stand-in that records preventDefault/stopPropagation. */
const keyEvent = (init: Partial<KeyboardEvent>) => {
    const event = {
        key: '',
        code: '',
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        repeat: false,
        ...init,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
    };
    return event as unknown as KeyboardEvent & {
        preventDefault: ReturnType<typeof vi.fn>;
        stopPropagation: ReturnType<typeof vi.fn>;
    };
};

const IDLE = { editable: false, typing: false };
const TYPING = { editable: true, typing: true };
const CONTROL_FOCUSED = { editable: true, typing: false };

describe('scope ordering', () => {
    it('sorts by priority, then by mount order within a tie', () => {
        const app = scope('app', {}, { sequence: 5 });
        const explorerOld = scope('explorer', {}, { sequence: 1 });
        const explorerNew = scope('explorer', {}, { sequence: 2 });
        const modal = scope('modal', {}, { sequence: 0 });

        expect(orderScopes([app, explorerOld, modal, explorerNew]))
            .toEqual([modal, explorerNew, explorerOld, app]);
        expect(byPrecedence(modal, app)).toBeLessThan(0);
    });
});

describe('isScopeReachable', () => {
    it('stops at an active exclusive scope above', () => {
        const explorer = scope('explorer', {});
        const modal = scope('modal', {}, { exclusive: true });
        expect(isScopeReachable([explorer, modal], explorer)).toBe(false);
        expect(isScopeReachable([explorer, modal], modal)).toBe(true);
    });

    it('ignores a disabled exclusive scope', () => {
        const explorer = scope('explorer', {});
        const modal = scope('modal', {}, { exclusive: true, enabled: false });
        expect(isScopeReachable([explorer, modal], explorer)).toBe(true);
    });

    it('reports a disabled scope as unreachable', () => {
        const explorer = scope('explorer', {}, { enabled: false });
        expect(isScopeReachable([explorer], explorer)).toBe(false);
    });
});

describe('dispatchShortcut', () => {
    it('runs the matching handler and applies preventDefault', () => {
        const onRename = vi.fn();
        const event = keyEvent({ key: 'F2' });

        const handled = dispatchShortcut(
            [scope('explorer', { 'explorer.rename': onRename })],
            event, 'bubble', IDLE
        );

        expect(handled?.id).toBe('explorer.rename');
        expect(onRename).toHaveBeenCalledOnce();
        expect(event.preventDefault).toHaveBeenCalledOnce();
    });

    it('leaves the event alone when nothing matches', () => {
        const event = keyEvent({ key: 'F9' });
        expect(dispatchShortcut([scope('explorer', {})], event, 'bubble', IDLE)).toBeNull();
        expect(event.preventDefault).not.toHaveBeenCalled();
    });

    it('keeps looking when a handler declines by returning false', () => {
        const decline = vi.fn(() => false);
        const event = keyEvent({ key: 'F2' });

        const handled = dispatchShortcut(
            [scope('explorer', { 'explorer.rename': decline })],
            event, 'bubble', IDLE
        );

        expect(decline).toHaveBeenCalledOnce();
        expect(handled).toBeNull();
        // A declined key must reach the browser untouched.
        expect(event.preventDefault).not.toHaveBeenCalled();
    });

    it('only runs handlers registered for the current phase', () => {
        // modal.close is a capture-phase binding.
        const onClose = vi.fn();
        const scopes = [scope('modal', { 'modal.close': onClose })];

        expect(dispatchShortcut(scopes, keyEvent({ key: 'Escape' }), 'bubble', IDLE)).toBeNull();
        expect(dispatchShortcut(scopes, keyEvent({ key: 'Escape' }), 'capture', IDLE)?.id)
            .toBe('modal.close');
    });

    it('steps aside for focus according to whenFocused', () => {
        // explorer.rename defaults to `idle`.
        const onRename = vi.fn();
        expect(dispatchShortcut(
            [scope('explorer', { 'explorer.rename': onRename })],
            keyEvent({ key: 'F2' }), 'bubble', CONTROL_FOCUSED
        )).toBeNull();

        // explorer.focusSearch is `always`: it fires even mid-typing.
        const onSearch = vi.fn();
        expect(dispatchShortcut(
            [scope('explorer', { 'explorer.focusSearch': onSearch })],
            keyEvent({ key: 'f', ctrlKey: true }), 'bubble', TYPING
        )?.id).toBe('explorer.focusSearch');
    });

    it('does not consult scopes below an exclusive one', () => {
        const onRename = vi.fn();
        const onClose = vi.fn();
        const scopes = [
            scope('explorer', { 'explorer.rename': onRename }),
            scope('modal', { 'modal.close': onClose }, { exclusive: true }),
        ];

        expect(dispatchShortcut(scopes, keyEvent({ key: 'F2' }), 'bubble', IDLE)).toBeNull();
        expect(onRename).not.toHaveBeenCalled();
    });

    it('skips disabled scopes entirely', () => {
        const onRename = vi.fn();
        expect(dispatchShortcut(
            [scope('explorer', { 'explorer.rename': onRename }, { enabled: false })],
            keyEvent({ key: 'F2' }), 'bubble', IDLE
        )).toBeNull();
        expect(onRename).not.toHaveBeenCalled();
    });

    it('ignores key repeat unless the binding opts in', () => {
        const onRename = vi.fn();
        expect(dispatchShortcut(
            [scope('explorer', { 'explorer.rename': onRename })],
            keyEvent({ key: 'F2', repeat: true }), 'bubble', IDLE
        )).toBeNull();
    });

    it('never dispatches a reference-only binding', () => {
        // explorer.move is documented for the help sheet but implemented by the
        // grid's own onKeyDown.
        const onMove = vi.fn();
        expect(dispatchShortcut(
            [scope('explorer', { 'explorer.move': onMove })],
            keyEvent({ key: 'ArrowUp' }), 'bubble', IDLE
        )).toBeNull();
        expect(onMove).not.toHaveBeenCalled();
    });
});

/**
 * One keydown delivered the way the browser does it while focus is inside a
 * widget: the provider's window capture listener, then the widget's own
 * listener on its DOM node, then the provider's window bubble listener.
 * `widgetOwns` stands in for Monaco's keybinding service, which calls both
 * preventDefault and stopPropagation for a key it has a binding for.
 */
const pressInsideWidget = (
    scopes: ScopeRecord[],
    init: Partial<KeyboardEvent>,
    widgetOwns: (event: KeyboardEvent) => boolean,
    focus = TYPING
) => {
    let defaultPrevented = false;
    let stopped = false;
    const event = {
        key: '',
        code: '',
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        repeat: false,
        ...init,
        get defaultPrevented() { return defaultPrevented; },
        preventDefault: () => { defaultPrevented = true; },
        stopPropagation: () => { stopped = true; },
    } as unknown as KeyboardEvent;

    // Same guard as ShortcutProvider: a key someone already claimed is left alone.
    const provider = (phase: 'capture' | 'bubble') => {
        if (!event.defaultPrevented) dispatchShortcut(scopes, event, phase, focus);
    };
    const widget = vi.fn();

    provider('capture');
    if (!stopped && widgetOwns(event)) {
        widget();
        event.preventDefault();
        event.stopPropagation();
    }
    if (!stopped) provider('bubble');

    return { widget };
};

const CTRL_L = { key: 'l', code: 'KeyL', ctrlKey: true };
const CTRL_S = { key: 's', code: 'KeyS', ctrlKey: true };
const ownsCtrl = (key: string) => (event: KeyboardEvent) => event.ctrlKey && event.key === key;

describe('a popover inside a dialog or a preview', () => {
    // SelectMenu, the video player's menus and the preview-source menu render
    // a ShortcutModalScope while open (PA-262). Their Escape must close the
    // popover only, not the dialog or the preview underneath.
    it('closes the popover opened last, and nothing beneath it', () => {
        const closeDialog = vi.fn();
        const closeList = vi.fn();
        const closePreview = vi.fn();
        const preview = scope('preview', { 'preview.close': closePreview }, { sequence: 1, exclusive: true });
        const dialog = scope('modal', { 'modal.close': closeDialog }, { sequence: 2, exclusive: true });
        const list = scope('modal', { 'modal.close': closeList }, { sequence: 3, exclusive: true });

        const event = keyEvent({ key: 'Escape', code: 'Escape' });
        expect(dispatchShortcut([preview, dialog, list], event, 'capture', TYPING)?.id).toBe('modal.close');
        expect(closeList).toHaveBeenCalledOnce();
        expect(closeDialog).not.toHaveBeenCalled();
        expect(closePreview).not.toHaveBeenCalled();
        expect(event.stopPropagation).toHaveBeenCalled();
    });
});

describe('keys a focused editor also binds', () => {
    // Monaco binds Ctrl+L to expandLineSelection. Ctrl+L is the chat, inside
    // the editor too (editor-ai-chat-ctrl-l-2026-09-29.md).
    it('toggles the AI chat ahead of the editor\'s line selection', () => {
        const onToggle = vi.fn();
        const preview = scope('preview', { 'preview.toggleAiChat': onToggle }, { exclusive: true });

        const { widget } = pressInsideWidget([preview], CTRL_L, ownsCtrl('l'));

        expect(onToggle).toHaveBeenCalledOnce();
        expect(widget).not.toHaveBeenCalled();
    });

    it('toggles the AI chat exactly once when nothing else wants Ctrl+L', () => {
        const onToggle = vi.fn();
        const preview = scope('preview', { 'preview.toggleAiChat': onToggle }, { exclusive: true });

        pressInsideWidget([preview], CTRL_L, () => false, IDLE);

        expect(onToggle).toHaveBeenCalledOnce();
    });

    // Monaco has no Ctrl+S of its own, but Ctrl+S is the second stroke of the
    // editor's Ctrl+K Ctrl+S chord. Save stays in the bubble phase so the
    // chord wins while it is pending.
    it('saves from inside the editor, but leaves a pending chord to the editor', () => {
        const onSave = vi.fn();
        const preview = scope('preview', { 'preview.save': onSave }, { exclusive: true });

        pressInsideWidget([preview], CTRL_S, () => false);
        expect(onSave).toHaveBeenCalledOnce();

        const { widget } = pressInsideWidget([preview], CTRL_S, ownsCtrl('s'));
        expect(widget).toHaveBeenCalledOnce();
        expect(onSave).toHaveBeenCalledOnce();
    });
});

describe('registry', () => {
    it('has no two bindings claiming the same stroke in one scope', () => {
        expect(findShortcutConflicts()).toEqual([]);
    });
});
