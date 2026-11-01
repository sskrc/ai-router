import { createContext, useContext, useEffect, useLayoutEffect, useMemo, useRef } from 'react';
import { scopePriority, type ShortcutScopeName } from './registry';
import type { ScopeRecord, ShortcutHandlerMap } from './dispatch';

// Contexts and hooks for the shortcut dispatcher. Kept apart from
// `ShortcutProvider.tsx` so that file exports nothing but components, and from
// `dispatch.ts` so the resolution rules stay free of React.

export interface ShortcutRegistry {
    add: (record: ScopeRecord) => void;
    remove: (record: ScopeRecord) => void;
    /** Active scopes, highest priority first; ties broken by newest mount. */
    ordered: () => ScopeRecord[];
    isReachable: (record: ScopeRecord) => boolean;
}

export const ShortcutRegistryContext = createContext<ShortcutRegistry | null>(null);

export interface ShortcutHelpState {
    isOpen: boolean;
    open: () => void;
    close: () => void;
}

export const ShortcutHelpContext = createContext<ShortcutHelpState>({
    isOpen: false,
    open: () => { },
    close: () => { },
});

/** State of the global shortcut sheet. Read by `ShortcutHelp`. */
export const useShortcutHelp = () => useContext(ShortcutHelpContext);

let scopeSequence = 0;

export interface ShortcutScopeOptions {
    /** A disabled scope is skipped entirely, exclusivity included. */
    enabled?: boolean;
    /** Nothing below this scope is consulted while it is active. */
    exclusive?: boolean;
}

export interface ShortcutScopeHandle {
    name: ShortcutScopeName;
    /**
     * True when an exclusive scope above this one owns the keyboard. Handlers
     * registered through `useShortcuts` are gated automatically; this is for
     * the DOM `onKeyDown` handlers that stay outside the dispatcher, such as
     * the file grid's own navigation keys.
     */
    isBlocked: () => boolean;
    /** @internal Used by `useShortcuts`. */
    setHandlers: (handlers: ShortcutHandlerMap) => void;
}

/**
 * Declares that this component takes part in keyboard dispatch. The scope
 * exists for as long as the component is mounted.
 */
export const useShortcutScope = (
    name: ShortcutScopeName,
    options?: ShortcutScopeOptions,
): ShortcutScopeHandle => {
    const registry = useContext(ShortcutRegistryContext);
    const recordRef = useRef<ScopeRecord | null>(null);
    if (recordRef.current === null) {
        // A scope nobody registered has no place in the order: say so now, not as a key that never fires.
        scopePriority(name);
        recordRef.current = { sequence: ++scopeSequence, name, enabled: true, exclusive: false, handlers: {} };
    }
    const record = recordRef.current;

    // Read at event time rather than at render time, so the dispatcher sees a
    // scope open or close without anything having to re-render.
    useLayoutEffect(() => {
        const enabled = options?.enabled ?? true;
        // A scope that comes on again is the newest of its priority, as if it
        // had just mounted: a dialog that stays mounted and opens over another
        // takes the keyboard from it.
        if (enabled && !record.enabled) record.sequence = ++scopeSequence;
        record.enabled = enabled;
        record.exclusive = options?.exclusive ?? false;
    });

    useEffect(() => {
        if (!registry) return undefined;
        registry.add(record);
        return () => registry.remove(record);
    }, [registry, record]);

    return useMemo(() => ({
        name,
        isBlocked: () => (registry ? !registry.isReachable(record) : false),
        setHandlers: (handlers: ShortcutHandlerMap) => { record.handlers = handlers; },
    }), [name, registry, record]);
};

/**
 * Supplies the behaviour for shortcut ids belonging to `scope`. The map is
 * re-read on every render, so handlers always close over fresh state.
 */
export const useShortcuts = (scope: ShortcutScopeHandle, handlers: ShortcutHandlerMap) => {
    useEffect(() => {
        scope.setHandlers(handlers);
    });

    useEffect(() => () => {
        scope.setHandlers({});
    }, [scope]);
};
