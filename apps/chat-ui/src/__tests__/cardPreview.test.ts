import { describe, expect, it } from 'vitest';
import { routerSource } from '@sskrc/ai-router-types/testing/routerSource';
import { SECRET_KEY_WORDS, cardKindOf, cardOf, diffLineCounts, isSecretKey, maskedJson } from '../cardPreview';

const hidden = (count: number) => `[伏せ字: ${count} 文字]`;

describe('cardOf', () => {
    it('takes the card an app\'s operation carries', () => {
        const card = cardOf({
            kind: 'host_tool',
            card: { title: 'メモを保存', summary: '買い物メモを保存します', preview: { format: 'markdown', body: '- 牛乳' }, approval_key: 'host:notes:save', kind: 'note_save', fields: { id: 1 } },
        });
        expect(card).toEqual({
            title: 'メモを保存',
            summary: '買い物メモを保存します',
            preview: { format: 'markdown', body: '- 牛乳' },
            approval_key: 'host:notes:save',
            kind: 'note_save',
            fields: { id: 1 },
        });
    });

    it('draws no preview for a format it does not know, or an empty body', () => {
        const preview = (value: unknown) => cardOf({ kind: 'host_tool', card: { title: 't', summary: 's', preview: value } }).preview;
        expect(preview({ format: 'html', body: '<b>x</b>' })).toBeUndefined();
        expect(preview({ format: 'text', body: '  ' })).toBeUndefined();
        expect(preview({ format: 'text' })).toBeUndefined();
        expect(preview({ format: 'text', body: 'x' })).toEqual({ format: 'text', body: 'x' });
    });

    it('makes a card of an operation the server made before there was one', () => {
        expect(cardOf({ kind: 'edit_file_replace', preview: { summary: '直します', diff: '@@\n+a' } })).toMatchObject({
            title: '',
            summary: '直します',
            preview: { format: 'diff', body: '@@\n+a' },
            kind: 'edit_file_replace',
        });
        expect(cardOf({ kind: 'mcp_call', preview: { summary: 'x', arguments: '{"a": 1}' } }).preview).toEqual({ format: 'json', body: '{"a": 1}' });
        expect(cardOf({ kind: 'delete_file', preview: {} }, 'もう消しました').summary).toBe('もう消しました');
        expect(cardOf(undefined).preview).toBeUndefined();
    });
});

describe('cardKindOf', () => {
    it('is the operation\'s kind, and for an app\'s card the kind the app gave it', () => {
        expect(cardKindOf({ kind: 'write_file' })).toBe('write_file');
        expect(cardKindOf({ kind: 'host_tool', card: { title: 't', summary: 's', kind: 'note_save' } })).toBe('note_save');
        expect(cardKindOf({ kind: 'host_tool', card: { title: 't', summary: 's' } })).toBeUndefined();
        expect(cardKindOf({})).toBeUndefined();
        expect(cardKindOf(undefined)).toBeUndefined();
    });
});

describe('diffLineCounts', () => {
    it('counts the lines added and removed, not the file headers', () => {
        expect(diffLineCounts('--- a\n+++ b\n@@\n-x\n+y\n+z\n context')).toEqual({ added: 2, removed: 1 });
    });
});

describe('maskedJson', () => {
    it('hides the value of a secret-looking key and shows how long it was', () => {
        const masked = JSON.parse(maskedJson('{"to": "a@b.c", "api_key": "sk-live-123", "Authorization": "Bearer x"}', hidden));
        expect(masked).toEqual({ to: 'a@b.c', api_key: '[伏せ字: 11 文字]', Authorization: '[伏せ字: 8 文字]' });
    });

    it('reaches into objects and lists, and counts a value that is not a string by how it is written', () => {
        const masked = JSON.parse(maskedJson('{"calls": [{"auth": {"token": "t0k"}, "n": 1}], "session_id": 123456}', hidden));
        expect(masked.calls[0].auth.token).toBe('[伏せ字: 3 文字]');
        expect(masked.calls[0].n).toBe(1);
        expect(masked.session_id).toBe('[伏せ字: 6 文字]');
    });

    it('hides a secret key\'s whole object and leaves what the server already hid', () => {
        expect(JSON.parse(maskedJson('{"credentials": {"user": "a", "pw": "b"}}', hidden)).credentials).toMatch(/^\[伏せ字: \d+ 文字\]$/);
        const once = maskedJson('{"token": "abc"}', hidden);
        expect(maskedJson(once, hidden)).toBe(once);
        expect(maskedJson('{"token": "[hidden: 40 chars]"}', hidden)).toBe('{"token": "[hidden: 40 chars]"}');
    });

    it('leaves a body with no such key as it is, and one that is not JSON', () => {
        const compact = '{"to":"a@b.c","body":"hi"}';
        expect(maskedJson(compact, hidden)).toBe(compact);
        expect(maskedJson('not json at all', hidden)).toBe('not json at all');
        expect(maskedJson('{"token": "cut off', hidden)).toBe('{"token": "cut off');
    });
});

describe('secret key words', () => {
    // The card of an MCP call hides the values of these keys on the server
    // (`is_secret_mcp_key` in the harness's mcp.rs); an app's card is hidden the same way here.
    it('are the server\'s', () => {
        const source = routerSource('harness/src/mcp.rs');
        const body = source.match(/fn is_secret_mcp_key\(key: &str\) -> bool \{[\s\S]*?\[([\s\S]*?)\]\s*\.iter\(\)/)?.[1] ?? '';
        const words = [...body.matchAll(/"([^"]+)"/g)].map((match) => match[1]);
        expect(words.length).toBeGreaterThan(5);
        expect([...SECRET_KEY_WORDS]).toEqual(words);
    });

    it('match a key by a word in it, in any case', () => {
        expect(isSecretKey('X-Api-Key')).toBe(true);
        expect(isSecretKey('sessionId')).toBe(true);
        expect(isSecretKey('title')).toBe(false);
    });
});
