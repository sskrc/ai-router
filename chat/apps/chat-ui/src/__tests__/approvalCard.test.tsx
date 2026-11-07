import { describe, expect, it } from 'vitest';
import { ARGUMENT_PREVIEW_CHARS, alwaysAllowKey, collapsedArguments, isRowScopedKey, keysInScope } from '../operationFollowUp';

describe('collapsedArguments', () => {
    it('cuts a single long line too, and says how much is left', () => {
        const text = `{"body": "${'x'.repeat(5_000)}"}`;
        const collapsed = collapsedArguments(text) ?? '';
        expect(collapsed.length).toBeLessThan(ARGUMENT_PREVIEW_CHARS + 20);
        expect(collapsed).toMatch(/… \(\+\d+\)$/);
        expect(collapsedArguments('{"a": 1}')).toBeNull();
    });
});

describe('alwaysAllowKey', () => {
    // security-review-2026-10-06.md SR-66: "always allow" on an MCP card
    // remembers the server and the tool, never the bare kind.
    it('takes the approval key, else the kind, and never a bare mcp_call', () => {
        expect(alwaysAllowKey({ kind: 'mcp_call', approval_key: 'mcp_call:mail/send' })).toBe('mcp_call:mail/send');
        expect(alwaysAllowKey({ kind: 'mcp_call' })).toBe('');
        // An app's tool is remembered by its own key, never by the bare kind that would let every app's tool through.
        expect(alwaysAllowKey({ kind: 'host_tool', approval_key: 'host:notes:save' })).toBe('host:notes:save');
        expect(alwaysAllowKey({ kind: 'host_tool' })).toBe('');
        expect(alwaysAllowKey({ kind: 'write_file' })).toBe('write_file');
        expect(alwaysAllowKey(undefined)).toBe('');
    });
});

describe('row-scoped always-allow keys', () => {
    // security-review-fixes-2026-10-10.md SD-73: a read, a search and a delegation
    // allowed for one model row are not still allowed after the conversation
    // or its model changes; the other kinds stay for the tab.
    it('counts a row key only where it was given, and the rest everywhere', () => {
        expect(['read_tool:parent+child:read_file', 'web_search:parent', 'task_delegate:a+b', 'host_read:router/a:notes:find_note'].every(isRowScopedKey)).toBe(true);
        expect(['mcp_call:mail/send', 'write_file', 'host:notes:save'].some(isRowScopedKey)).toBe(false);
        const grants = [
            { key: 'read_tool:parent:read_file', scope: 's1|parent' },
            { key: 'web_search:other', scope: 's2|other' },
            { key: 'write_file', scope: null },
        ];
        expect(keysInScope(grants, 's1|parent')).toEqual(['read_tool:parent:read_file', 'write_file']);
        expect(keysInScope(grants, 's1|other')).toEqual(['write_file']);
        expect(keysInScope(grants, 's2|other')).toEqual(['web_search:other', 'write_file']);
    });

    it('takes the approval key a card carries, row and all', () => {
        expect(alwaysAllowKey({ kind: 'read_tool', approval_key: 'read_tool:row:read_file' })).toBe('read_tool:row:read_file');
        expect(alwaysAllowKey({ kind: 'host_tool', approval_key: 'host_read:router/a:notes:find_note' })).toBe('host_read:router/a:notes:find_note');
    });

    // An app's reading tool allowed on one model row asks again on the next, as a
    // built-in read does; the app's other tools are its action, kept for the tab.
    it('counts an app\'s read only on the row it was allowed on', () => {
        const grants = [
            { key: 'host_read:router/a:notes:find_note', scope: 's1|router-a' },
            { key: 'host:notes:save', scope: null },
        ];
        expect(keysInScope(grants, 's1|router-a')).toEqual(['host_read:router/a:notes:find_note', 'host:notes:save']);
        expect(keysInScope(grants, 's1|cloud-b')).toEqual(['host:notes:save']);
    });
});
