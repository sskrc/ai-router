import React, { useEffect, useMemo, useRef, useState } from 'react';
import { isKeyboardEditableTarget, isTypingTarget } from './editableTarget';
import { isImeComposing } from '../utils/ime';
import { findShortcutConflicts } from './registry';
import { isBrowserZoomShortcut } from './keys';
import { dispatchShortcut, isScopeReachable, orderScopes, type ScopeRecord } from './dispatch';
import {
    ShortcutHelpContext,
    ShortcutRegistryContext,
    useShortcutHelp,
    useShortcutScope,
    useShortcuts,
    type ShortcutHelpState,
    type ShortcutRegistry,
} from './context';

/**
 * One `keydown` listener for the whole app.
 *
 * Components no longer decide for themselves whether some other part of the UI
 * is busy; they declare a *scope* and register handlers in it. The dispatcher
 * walks the active scopes from the highest priority down and stops at the first
 * one that handles the key -- and at any scope marked `exclusive`, which is how
 * an open preview or modal takes the keyboard away from everything beneath it.
 */

/**
 * The `app` scope lives in the provider so the baseline bindings exist wherever
 * the provider is mounted. It is a child component because `useShortcutScope`
 * needs the context the provider itself supplies.
 */
const AppScopeShortcuts: React.FC = () => {
    const scope = useShortcutScope('app');
    const help = useShortcutHelp();

    useShortcuts(scope, {
        'app.shortcutHelp': () => help.open(),
    });

    return null;
};

interface ShortcutProviderProps {
    children: React.ReactNode;
}

export const ShortcutProvider: React.FC<ShortcutProviderProps> = ({ children }) => {
    const scopesRef = useRef<ScopeRecord[]>([]);
    const [helpOpen, setHelpOpen] = useState(false);

    const registry = useMemo<ShortcutRegistry>(() => ({
        add: (record) => { scopesRef.current = [...scopesRef.current, record]; },
        remove: (record) => { scopesRef.current = scopesRef.current.filter((entry) => entry !== record); },
        ordered: () => orderScopes(scopesRef.current),
        isReachable: (record) => isScopeReachable(scopesRef.current, record),
    }), []);

    const help = useMemo<ShortcutHelpState>(() => ({
        isOpen: helpOpen,
        open: () => setHelpOpen(true),
        close: () => setHelpOpen(false),
    }), [helpOpen]);

    useEffect(() => {
        const dispatch = (event: KeyboardEvent, phase: 'capture' | 'bubble') => {
            if (event.defaultPrevented) return;
            // The Escape that cancels an IME conversion (and the Enter that
            // confirms one) belongs to the text field, not to preview.close.
            if (isImeComposing(event)) return;

            // Both granularities are computed once and handed to the registry,
            // which decides per binding how much focus it tolerates.
            const focus = {
                editable: isKeyboardEditableTarget(event.target)
                    || isKeyboardEditableTarget(document.activeElement),
                typing: isTypingTarget(event.target)
                    || isTypingTarget(document.activeElement),
            };

            dispatchShortcut(scopesRef.current, event, phase, focus);
        };

        // Capture runs ahead of every focused widget; bubble runs after them, so
        // a player or an editor that calls `preventDefault` simply wins.
        // The browser's page zoom keys are dropped before anything sees them.
        const onCapture = (event: KeyboardEvent) => {
            if (isBrowserZoomShortcut(event)) {
                event.preventDefault();
                return;
            }
            dispatch(event, 'capture');
        };
        const onBubble = (event: KeyboardEvent) => dispatch(event, 'bubble');

        window.addEventListener('keydown', onCapture, true);
        window.addEventListener('keydown', onBubble);
        return () => {
            window.removeEventListener('keydown', onCapture, true);
            window.removeEventListener('keydown', onBubble);
        };
    }, [registry]);

    useEffect(() => {
        if (!import.meta.env.DEV) return;
        const conflicts = findShortcutConflicts();
        if (conflicts.length > 0) {
            console.warn(`[shortcuts] conflicting bindings:\n${conflicts.join('\n')}`);
        }
    }, []);

    return (
        <ShortcutRegistryContext.Provider value={registry}>
            <ShortcutHelpContext.Provider value={help}>
                <AppScopeShortcuts />
                {children}
            </ShortcutHelpContext.Provider>
        </ShortcutRegistryContext.Provider>
    );
};

export default ShortcutProvider;
