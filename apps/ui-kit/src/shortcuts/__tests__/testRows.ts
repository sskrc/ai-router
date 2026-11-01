import { registerShortcuts } from '../registry';

/**
 * The rows the kit's tests dispatch on. The kit's own table has the sheet's
 * key and Escape for a dialog; an app adds the rest (RAG-System's web
 * app in its `shortcuts/appShortcuts.ts`), so a test of the dispatcher brings a small
 * table of its own with the shapes the rules turn on: a plain binding, one that
 * is read in every focus, one that is only documented.
 *
 * Not a test file: the tests import it for its effect.
 */
registerShortcuts({
    scopes: { explorer: 10, preview: 20 },
    groups: [{ id: 'test', titleKey: 'test.group', fallback: 'test' }],
    definitions: [
        { id: 'explorer.goUp', scope: 'explorer', group: 'test', keys: ['Alt+ArrowUp'], labelKey: 'test.goUp', fallback: 'up' },
        { id: 'explorer.rename', scope: 'explorer', group: 'test', keys: ['F2'], labelKey: 'test.rename', fallback: 'rename' },
        { id: 'explorer.focusSearch', scope: 'explorer', group: 'test', keys: ['Mod+F'], labelKey: 'test.search', fallback: 'search', whenFocused: 'always' },
        // Documented for the help sheet, handled by the grid's own onKeyDown.
        { id: 'explorer.move', scope: 'explorer', group: 'test', keys: ['ArrowUp', 'ArrowDown'], labelKey: 'test.move', fallback: 'move', reference: true },
        { id: 'preview.close', scope: 'preview', group: 'test', keys: ['Escape'], labelKey: 'test.close', fallback: 'close', phase: 'capture', whenFocused: 'always', stopPropagation: true },
    ],
});
