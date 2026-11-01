import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShortcutDefinition } from '../registry';

/**
 * The table an app adds to (`registry.ts`): what a registration may add, and
 * what it refuses. The table is the module's own state, so each test reads a
 * fresh copy of the module.
 */

const load = async () => {
    vi.resetModules();
    return import('../registry');
};

const row = (id: string, overrides: Partial<ShortcutDefinition> = {}): ShortcutDefinition => ({
    id,
    scope: 'explorer',
    group: 'files',
    keys: ['F2'],
    labelKey: `test.${id}`,
    fallback: id,
    ...overrides,
});

const set = { scopes: { explorer: 10, preview: 20 }, groups: [{ id: 'files', titleKey: 'test.files', fallback: 'files' }], definitions: [row('explorer.rename')] };

describe('the kit\'s own table', () => {
    let registry: Awaited<ReturnType<typeof load>>;
    beforeEach(async () => { registry = await load(); });
    afterEach(() => { vi.resetModules(); });

    it('has the sheet\'s key and Escape for a dialog, and the two scopes under and over every app\'s', () => {
        expect(registry.shortcutDefinitions().map((definition) => definition.id)).toEqual(['app.shortcutHelp', 'modal.close']);
        expect(registry.shortcutGroups().map((group) => group.id)).toEqual(['global']);
        expect(registry.scopePriority('app')).toBe(0);
        expect(registry.scopePriority('modal')).toBe(40);
        expect(registry.findShortcutConflicts()).toEqual([]);
    });

    it('adds an app\'s scopes, groups and rows after its own, in order', () => {
        registry.registerShortcuts(set);
        expect(registry.shortcutGroups().map((group) => group.id)).toEqual(['global', 'files']);
        expect(registry.shortcutDefinitions().map((definition) => definition.id)).toEqual(['app.shortcutHelp', 'modal.close', 'explorer.rename']);
        expect(registry.shortcutsOfScope('explorer').map((definition) => definition.id)).toEqual(['explorer.rename']);
        expect(registry.shortcutsOfScope('preview')).toEqual([]);
        expect(registry.scopePriority('preview')).toBe(20);
    });

    it('keeps the notes an app gives the help sheet', () => {
        registry.registerShortcuts({ ...set, notes: ['test.note'] });
        expect(registry.shortcutNotes()).toEqual(['test.note']);
    });

    it('reports two bindings of one stroke in one scope, and not in two', () => {
        registry.registerShortcuts({ ...set, definitions: [row('explorer.rename'), row('explorer.other'), row('preview.rename', { scope: 'preview' })] });
        expect(registry.findShortcutConflicts()).toEqual(['explorer:F2 is claimed by both explorer.rename and explorer.other']);
    });

    it('refuses a scope, a group or an id that is already there', () => {
        registry.registerShortcuts(set);
        expect(() => registry.registerShortcuts({ scopes: { explorer: 11 }, groups: [], definitions: [] })).toThrow(/scope "explorer" is already registered/);
        expect(() => registry.registerShortcuts({ scopes: {}, groups: [{ id: 'files', titleKey: 'x', fallback: 'x' }], definitions: [] })).toThrow(/group "files" is already registered/);
        expect(() => registry.registerShortcuts({ scopes: {}, groups: [], definitions: [row('explorer.rename')] })).toThrow(/"explorer.rename" is already registered/);
    });

    it('refuses a scope that is not between app and modal, or that shares a priority', () => {
        expect(() => registry.registerShortcuts({ scopes: { low: 0 }, groups: [], definitions: [] })).toThrow(/above app \(0\) and below modal \(40\)/);
        expect(() => registry.registerShortcuts({ scopes: { high: 40 }, groups: [], definitions: [] })).toThrow(/above app/);
        registry.registerShortcuts({ scopes: { first: 10 }, groups: [], definitions: [] });
        expect(() => registry.registerShortcuts({ scopes: { second: 10 }, groups: [], definitions: [] })).toThrow(/a priority another scope has/);
    });

    it('refuses a row in a scope or a group that is not registered', () => {
        expect(() => registry.registerShortcuts({ ...set, definitions: [row('x.y', { scope: 'nowhere' })] })).toThrow(/scope "nowhere", which is not registered/);
        expect(() => registry.registerShortcuts({ ...set, definitions: [row('x.y', { group: 'nowhere' })] })).toThrow(/group "nowhere", which is not registered/);
    });

    it('adds a set whole or not at all', () => {
        expect(() => registry.registerShortcuts({ ...set, definitions: [row('explorer.rename'), row('x.y', { group: 'nowhere' })] })).toThrow(/not registered/);
        expect(registry.shortcutGroups().map((group) => group.id)).toEqual(['global']);
        expect(registry.shortcutDefinitions()).toHaveLength(2);
        expect(() => registry.scopePriority('explorer')).toThrow(/not registered/);
        registry.registerShortcuts(set);
        expect(registry.shortcutDefinitions()).toHaveLength(3);
    });

    it('does not take an unregistered scope for one with a priority', () => {
        expect(() => registry.scopePriority('explorer')).toThrow(/"explorer" is not registered/);
    });
});
