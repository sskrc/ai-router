import { matchesStroke } from './keys';
import { SCOPE_PRIORITY, SHORTCUTS_BY_SCOPE, type ShortcutDefinition, type ShortcutScopeName } from './registry';

// The resolution rules, kept free of React and of the DOM so they can be
// reasoned about (and exercised) on their own. `ShortcutProvider` supplies the
// scope list and the `editable` verdict; everything else happens here.

/**
 * What currently has focus, in the two granularities the registry cares about.
 * Computed once per event by `ShortcutProvider`.
 */
export interface FocusVerdict {
    /** Anything focusable that plausibly wants the key: a control, an editor. */
    editable: boolean;
    /** Text is actually being typed (a field, or an embedded editor). */
    typing: boolean;
}

export interface ShortcutEventInfo extends FocusVerdict {
    id: string;
    event: KeyboardEvent;
}

/**
 * Returning `false` declines the key: the dispatcher keeps looking (within the
 * same scope, then below it unless the scope is exclusive) and leaves the
 * event untouched. Use it for state the registry cannot express, such as "this
 * file has no previous sibling".
 */
export type ShortcutHandler = (info: ShortcutEventInfo) => void | boolean;

export type ShortcutHandlerMap = Record<string, ShortcutHandler | undefined>;

export interface ScopeRecord {
    /** Mount order, or when it was last enabled, so the newest of two equal-priority scopes wins. */
    sequence: number;
    name: ShortcutScopeName;
    enabled: boolean;
    /** Nothing below this scope is consulted while it is active. */
    exclusive: boolean;
    handlers: ShortcutHandlerMap;
}

export const byPrecedence = (a: ScopeRecord, b: ScopeRecord) =>
    SCOPE_PRIORITY[b.name] - SCOPE_PRIORITY[a.name] || b.sequence - a.sequence;

/** Active scopes, highest priority first. */
export const orderScopes = (scopes: readonly ScopeRecord[]) => [...scopes].sort(byPrecedence);

/**
 * Whether `record` is still consulted, or whether an exclusive scope above it
 * has taken the keyboard. Used by the DOM `onKeyDown` handlers that stay
 * outside the dispatcher but need the same answer.
 */
export const isScopeReachable = (scopes: readonly ScopeRecord[], record: ScopeRecord) => {
    if (!record.enabled) return false;
    for (const scope of orderScopes(scopes)) {
        if (scope === record) return true;
        if (scope.enabled && scope.exclusive) return false;
    }
    return false;
};

/**
 * Runs the first handler that claims `event`, applying the definition's
 * `preventDefault` / `stopPropagation`. Returns the definition that handled it,
 * or `null` if the key was left alone.
 */
export const dispatchShortcut = (
    scopes: readonly ScopeRecord[],
    event: KeyboardEvent,
    phase: 'capture' | 'bubble',
    focus: FocusVerdict,
): ShortcutDefinition | null => {
    for (const scope of orderScopes(scopes)) {
        if (!scope.enabled) continue;

        for (const definition of SHORTCUTS_BY_SCOPE.get(scope.name) ?? []) {
            // Documented in the registry, implemented by a focused widget.
            if (definition.reference) continue;
            if ((definition.phase ?? 'bubble') !== phase) continue;

            const handler = scope.handlers[definition.id];
            if (!handler) continue;

            // How much focus the binding tolerates: 'always' ignores focus
            // entirely, 'controls' only steps aside for typing, and the default
            // stands aside for anything focusable.
            const whenFocused = definition.whenFocused ?? 'idle';
            if (whenFocused === 'idle' && focus.editable) continue;
            if (whenFocused === 'controls' && focus.typing) continue;

            if (event.repeat && !definition.repeatable) continue;
            if (!definition.keys.some((stroke) => matchesStroke(event, stroke))) continue;

            if (handler({ id: definition.id, event, ...focus }) === false) continue;

            if (definition.preventDefault !== false) event.preventDefault();
            if (definition.stopPropagation) event.stopPropagation();
            return definition;
        }

        if (scope.exclusive) return null;
    }

    return null;
};
