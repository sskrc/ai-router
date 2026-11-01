// The definition table for the keyboard shortcuts of a page.
//
// Everything the dispatcher, the help sheet and the conflict check know about a
// shortcut lives in this table; components only supply the behaviour, keyed by
// `id`. The kit owns the keyboard (the dispatcher, the scopes) and the rows its
// own pieces answer to: the shortcut sheet's key and Escape for a dialog or a
// menu. An app adds its own scopes, groups and rows once, at start-up, with
// `registerShortcuts` (RAG-System's web app does it in `shortcuts/appShortcuts.ts`), before the
// first component asks for a scope; adding a binding is a row in that call and
// one `useShortcuts` entry in the component that owns the action.

/** A scope's name: the kit's (`app`, `modal`) or one an app registered. */
export type ShortcutScopeName = string;

export interface ShortcutGroup {
    id: string;
    titleKey: string;
    fallback: string;
}

export interface ShortcutDefinition {
    id: string;
    scope: ShortcutScopeName;
    group: string;
    /** Any of these strokes fires the shortcut. See `keys.ts` for the notation. */
    keys: string[];
    labelKey: string;
    fallback: string;
    /**
     * `bubble` (the default) lets a focused widget -- Monaco, a media player,
     * the file grid -- handle the key first and call `preventDefault`.
     * `capture` runs before them, and is reserved for keys that must win no
     * matter what has focus (Escape, and Ctrl+L over Monaco's line selection).
     */
    phase?: 'bubble' | 'capture';
    /**
     * How much focus the binding tolerates:
     * - `idle` (default): only when nothing focusable claims the key.
     * - `controls`: also when a button, slider or media player has focus --
     *   but never while text is being typed. Single-letter bindings want this,
     *   otherwise clicking a toolbar button silently disarms them.
     * - `always`: even mid-sentence. For chords and Escape only.
     */
    whenFocused?: 'idle' | 'controls' | 'always';
    /** Auto-repeat while the key is held. Off by default: toggles fire once. */
    repeatable?: boolean;
    /** Default `true`. Turn off for keys that should keep their native effect. */
    preventDefault?: boolean;
    /** Default `false`. Only for keys that must not reach anything else. */
    stopPropagation?: boolean;
    /**
     * Documented here but implemented elsewhere (the file grid's own
     * `onKeyDown`, `mediaShortcuts.ts`). The dispatcher never fires these; they
     * exist so the help sheet is complete and the conflict check can see them.
     */
    reference?: boolean;
    /** Shown in the help sheet instead of `keys`, for rows that merge aliases. */
    helpKeys?: string[];
    /** Kept out of the help sheet, e.g. the other half of a merged row. */
    hidden?: boolean;
}

/**
 * What an app adds to the kit's table. The scopes are consulted from the
 * highest priority downwards, and an *exclusive* scope (see
 * `useShortcutScope`) stops the walk, which is what replaces the hand-written
 * `if (fullPreviewFile) return;` guards each listener used to carry.
 */
export interface ShortcutSet {
    /** Each scope the app adds, with its priority: above `app` and below `modal`, and unlike any other scope's. */
    scopes: Record<string, number>;
    groups: ShortcutGroup[];
    definitions: ShortcutDefinition[];
    /** Keys of the sentences the help sheet shows under its groups, for what the table cannot say. */
    notes?: string[];
}

/** The kit's own table: the sheet's key, and Escape for a dialog or a menu. */
const KIT_SET: ShortcutSet = {
    scopes: { app: 0, modal: 40 },
    groups: [{ id: 'global', titleKey: 'shortcuts.groups.global', fallback: '全体' }],
    definitions: [
        // ---- app -------------------------------------------------------------
        {
            id: 'app.shortcutHelp',
            scope: 'app',
            group: 'global',
            keys: ['?'],
            labelKey: 'shortcuts.keys.shortcutHelp',
            fallback: 'ショートカット一覧を表示',
        },

        // ---- modal -----------------------------------------------------------
        {
            id: 'modal.close',
            scope: 'modal',
            group: 'global',
            keys: ['Escape'],
            labelKey: 'shortcuts.keys.modalClose',
            fallback: 'ダイアログを閉じる',
            phase: 'capture',
            whenFocused: 'always',
            stopPropagation: true,
        },
    ],
};

// The table as the page has it: the kit's, then each app set added in order
// (the help sheet lists groups and rows in that order).
let scopePriorities = new Map<string, number>();
let groups: ShortcutGroup[] = [];
let definitions: ShortcutDefinition[] = [];
let notes: string[] = [];
let definitionsByScope = new Map<ShortcutScopeName, ShortcutDefinition[]>();

/** Adds a set whole or not at all: the checks run on the table the set would make. */
const add = (set: ShortcutSet) => {
    const nextScopes = new Map(scopePriorities);
    for (const [name, priority] of Object.entries(set.scopes)) {
        if (nextScopes.has(name)) throw new Error(`shortcut scope "${name}" is already registered`);
        // `modal` is the top (a dialog hides what is under it) and `app` the bottom.
        if (set !== KIT_SET && !(priority > 0 && priority < (nextScopes.get('modal') ?? 0))) {
            throw new Error(`shortcut scope "${name}" must sit above app (0) and below modal (${nextScopes.get('modal')})`);
        }
        if ([...nextScopes.values()].includes(priority)) throw new Error(`shortcut scope "${name}" has a priority another scope has`);
        nextScopes.set(name, priority);
    }
    const nextGroups = [...groups];
    for (const group of set.groups) {
        if (nextGroups.some((one) => one.id === group.id)) throw new Error(`shortcut group "${group.id}" is already registered`);
        nextGroups.push(group);
    }
    const nextDefinitions = [...definitions];
    for (const definition of set.definitions) {
        if (nextDefinitions.some((one) => one.id === definition.id)) throw new Error(`shortcut "${definition.id}" is already registered`);
        if (!nextScopes.has(definition.scope)) throw new Error(`shortcut "${definition.id}" is in scope "${definition.scope}", which is not registered`);
        if (!nextGroups.some((one) => one.id === definition.group)) throw new Error(`shortcut "${definition.id}" is in group "${definition.group}", which is not registered`);
        nextDefinitions.push(definition);
    }
    scopePriorities = nextScopes;
    groups = nextGroups;
    definitions = nextDefinitions;
    notes = [...notes, ...(set.notes ?? [])];
    definitionsByScope = new Map();
    for (const definition of definitions) definitionsByScope.set(definition.scope, [...(definitionsByScope.get(definition.scope) ?? []), definition]);
};

add(KIT_SET);

/**
 * Add an app's scopes, groups and rows to the table. Once per app, at
 * start-up and before the first component asks for a scope; a scope, group or
 * id that is already there, or a row in a scope or group that is not, is an
 * error.
 */
export const registerShortcuts = (set: ShortcutSet): void => add(set);

/** A scope's priority; an unregistered scope is an error (a typo would otherwise sort as NaN). */
export const scopePriority = (name: ShortcutScopeName): number => {
    const priority = scopePriorities.get(name);
    if (priority === undefined) throw new Error(`shortcut scope "${name}" is not registered`);
    return priority;
};

export const shortcutGroups = (): readonly ShortcutGroup[] => groups;
export const shortcutDefinitions = (): readonly ShortcutDefinition[] => definitions;
export const shortcutNotes = (): readonly string[] => notes;
/** The rows of one scope, in table order. */
export const shortcutsOfScope = (name: ShortcutScopeName): readonly ShortcutDefinition[] => definitionsByScope.get(name) ?? [];

/**
 * Two bindings in one scope that answer to the same stroke would make dispatch
 * depend on table order. Reported once at import time in development.
 */
export const findShortcutConflicts = () => {
    const seen = new Map<string, string>();
    const conflicts: string[] = [];

    for (const definition of definitions) {
        for (const stroke of definition.keys) {
            const slot = `${definition.scope}:${stroke}`;
            const owner = seen.get(slot);
            if (owner) conflicts.push(`${slot} is claimed by both ${owner} and ${definition.id}`);
            else seen.set(slot, definition.id);
        }
    }

    return conflicts;
};
