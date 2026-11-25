import { describe, expect, it } from 'vitest';
import { AdminApiError } from '../../../../api/client';
import type { Bundle, TokenRow } from '../../../../api/types';
import { SERVICE_KINDS, kindOf } from '../kinds';
import type { BackendRow } from '../kinds';
import {
    applySelection, canUnloadRow, changeServerKind, discoverErrorKey, discoverRequestFor, canCheckRow, checkErrorKey, filterModels, idMaker, idOf, isLocalAddress, isMixed, isUsableId, modelItems, modelsOf, renameInRows,
    newServerRows, patchServer, referencesOf, removedRows, serversNeedingKey, serversOf, statusOfServer, suggestedGroup, takenIds, typedModels, withAll,
} from '../serverModel';

const strata = (model: string, patch: Partial<BackendRow> = {}): BackendRow =>
    ({ service: 'openai', url: 'http://192.168.1.20:8080/v1', group: 'remote1', id: `s-${model}`, model, router_mode: true, api_key: '', ...patch });
const whisper: BackendRow = { service: 'whisper', url: 'http://127.0.0.1:8604', group: 'gpu1', id: 'w' };
const ids = () => { let n = 0; return () => `new-${++n}`; };

describe('the servers the rows make', () => {
    it('joins chat rows of one kind, address and key, whatever the order of the table', () => {
        const rows = [strata('a'), whisper, strata('b'), strata('c', { url: 'http://192.168.1.20:8080/v1/' })];
        const servers = serversOf(rows);
        expect(servers.map((server) => [server.service, server.indices])).toEqual([['openai', [0, 2, 3]], ['whisper', [1]]]);
        expect(servers[0].key).toBe('s-a');
    });

    it('keeps rows apart that differ in kind, address or key', () => {
        const rows = [
            strata('a'),
            strata('b', { service: 'ollama', router_mode: undefined }),
            strata('c', { url: 'http://192.168.1.21:8080/v1' }),
            strata('d', { api_key: undefined }),
            strata('e', { api_key: 'sk-typed' }),
            strata('f', { api_key: 'sk-typed' }),
            strata('g', { api_key: 'sk-other' }),
        ];
        expect(serversOf(rows).map((server) => server.indices)).toEqual([[0], [1], [2], [3], [4, 5], [6]]);
    });

    it('does not join the rows of a kind that serves no models: each is a server of its own', () => {
        const rows = [whisper, { ...whisper, id: 'w2' }];
        expect(serversOf(rows).map((server) => server.indices)).toEqual([[0], [1]]);
    });

    it('says whether a server\'s rows disagree on a common field', () => {
        const rows = [strata('a'), strata('b', { group: 'gpu1' })];
        const [server] = serversOf(rows);
        expect(isMixed(rows, server, 'group')).toBe(true);
        expect(isMixed(rows, server, 'url')).toBe(false);
    });

    it('takes a server\'s status from the first of its rows the router has answered for', () => {
        const rows = [strata('a'), strata('b')];
        const status = { id: 's-b', service: 'openai', reach: 'other_node' as const, liveness: 'up' as const, latency_ms: 12, error: null, busy: null, loaded: null };
        expect(statusOfServer(rows, serversOf(rows)[0], new Map([['s-b', status]]))).toBe(status);
        expect(statusOfServer(rows, serversOf(rows)[0], new Map())).toBeUndefined();
    });
});

describe('a common field typed once', () => {
    it('is written to every row of the server and to no other', () => {
        const rows = [strata('a'), whisper, strata('b')];
        const [server] = serversOf(rows);
        const next = patchServer(rows, server, { url: 'http://192.168.1.30:8080/v1', group: 'gpu2' });
        expect(next.map((row) => [row.url, row.group])).toEqual([
            ['http://192.168.1.30:8080/v1', 'gpu2'], [whisper.url, whisper.group], ['http://192.168.1.30:8080/v1', 'gpu2'],
        ]);
        expect(patchServer(rows, server, {}, ['api_key', 'router_mode']).map((row) => [row.api_key, row.router_mode])).toEqual([[undefined, undefined], [undefined, undefined], [undefined, undefined]]);
    });
});

describe('checking models adds rows and clearing them takes rows out', () => {
    const rows = [strata('a', { label: 'Alpha', max_parallel: 2 }), whisper, strata('b')];
    const [server] = serversOf(rows);

    it('adds a row per newly checked model, with the server\'s common fields and a fresh id, after the server\'s last row', () => {
        const next = applySelection(rows, server, new Set(['a', 'b', 'c', 'd']), ids());
        expect(next.map((row) => row.model)).toEqual(['a', undefined, 'b', 'c', 'd']);
        const added = next[3];
        expect(added).toEqual({ service: 'openai', url: 'http://192.168.1.20:8080/v1', group: 'remote1', api_key: '', router_mode: true, id: 'new-1', model: 'c' });
        // What belongs to a model (name, parallel count, thinking) is not carried over from another model.
        expect(added.label).toBeUndefined();
        expect(added.max_parallel).toBeUndefined();
    });

    it('takes out the row of a model that is cleared and leaves the kept rows as they were', () => {
        const next = applySelection(rows, server, new Set(['b']), ids());
        expect(next.map((row) => row.id)).toEqual(['w', 's-b']);
        expect(next[1]).toBe(rows[2]);
    });

    it('does nothing when the checks are the models the table already has', () => {
        expect(applySelection(rows, server, new Set(modelsOf(rows, server)), ids())).toEqual(rows);
    });

    it('keeps a row that names no model (it is not in the list)', () => {
        const blank: BackendRow = { ...strata('x'), model: undefined, id: 'blank' };
        const withBlank = [strata('a'), blank];
        expect(applySelection(withBlank, serversOf(withBlank)[0], new Set(), ids()).map((row) => row.id)).toEqual(['blank']);
    });

    it('makes a new server\'s rows from one set of common fields', () => {
        const made = newServerRows({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', api_key: 'k' }, ['m1', 'm2'], ids());
        expect(made).toEqual([
            { service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', api_key: 'k', id: 'new-1', model: 'm1' },
            { service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', api_key: 'k', id: 'new-2', model: 'm2' },
        ]);
        expect(serversOf(made)).toHaveLength(1);
    });
});

describe('a new row\'s name in the API (readable-row-ids-2026-11-24.md)', () => {
    it('is the model\'s name, with what an id does not take made a dash', () => {
        expect(idOf('gemma4:e4b')).toBe('gemma4:e4b');
        expect(idOf('Qwen/Qwen3-8B')).toBe('Qwen-Qwen3-8B');
        expect(idOf('  my model (q4) ')).toBe('my-model-q4');
        expect(idOf('/.x./')).toBe('x');
        expect(idOf('名前')).toBe('model');
        expect(idOf('a'.repeat(80))).toHaveLength(64);
        for (const name of ['gemma4:e4b', 'Qwen/Qwen3-8B', '名前', 'a'.repeat(80), '-.-']) expect(isUsableId(idOf(name))).toBe(true);
        expect(isUsableId('a/b')).toBe(false);
        expect(isUsableId('')).toBe(false);
    });

    it('is not one the table, a bundle or a row made before has: the GPU group comes after it, then a number', () => {
        const next = idMaker(takenIds([strata('a', { id: 'qwen' })], ['set']), 'gpu 2');
        expect(next('qwen3')).toBe('qwen3');
        expect(next('qwen3')).toBe('qwen3-gpu-2');
        expect(next('qwen3')).toBe('qwen3-gpu-2-2');
        expect(next('qwen')).toBe('qwen-gpu-2');
        expect(next('set')).toBe('set-gpu-2');
        expect(idMaker(['m'.repeat(64)], 'g')('m'.repeat(64))).toBe(`${'m'.repeat(62)}-g`);
    });

    it('follows a rename in a draft, so that saving it does not put the old id back', () => {
        const rows = [strata('a', { id: 'old', label: 'edited' }), whisper];
        const next = renameInRows(rows, 'old', 'new');
        expect(next.map((row) => row.id)).toEqual(['new', 'w']);
        expect(next[0].label).toBe('edited');
        expect(next[1]).toBe(rows[1]);
    });

    it('names the rows of a new server and the models checked on one', () => {
        const made = newServerRows({ service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1' }, ['gemma4:e4b', 'gemma4:e4b-it'], idMaker([], 'gpu1'));
        expect(made.map((row) => row.id)).toEqual(['gemma4:e4b', 'gemma4:e4b-it']);
        const rows = [strata('a', { id: 'a' })];
        expect(applySelection(rows, serversOf(rows)[0], new Set(['a', 'b']), idMaker(takenIds(rows, []), 'remote1')).map((row) => row.id)).toEqual(['a', 'b']);
    });
});

describe('the checklist', () => {
    it('lists the models the table has that the server does not first, then the table\'s that it does, then the rest, then typed ones', () => {
        const items = modelItems([{ id: 'x', loaded: true }, { id: 'a', loaded: false }, { id: 'y' }], ['a', 'old'], ['mine', 'x', 'a']);
        expect(items.map((item) => [item.id, item.current, item.listed, item.manual, item.loaded])).toEqual([
            ['old', true, false, false, null],
            ['a', true, true, false, false],
            ['x', false, true, false, true],
            ['y', false, true, false, null],
            ['mine', false, false, true, null],
        ]);
    });

    it('carries what the server\'s list says of a model\'s window and images, and nothing it does not say', () => {
        const items = modelItems([{ id: 'gemma4-12b', loaded: false, context_length: 32768, images: true }, { id: 'plain' }], []);
        expect(items[0]).toMatchObject({ id: 'gemma4-12b', context_length: 32768, images: true });
        expect(items[1]).not.toHaveProperty('context_length');
        expect(items[1]).not.toHaveProperty('images');
    });

    it('narrows by every word of the search and checks or clears only what is shown', () => {
        const items = modelItems([{ id: 'Qwen3-VL-2B' }, { id: 'qwen3-8b' }, { id: 'gemma-4' }], []);
        expect(filterModels(items, 'QWEN vl').map((item) => item.id)).toEqual(['Qwen3-VL-2B']);
        expect(filterModels(items, '  ').length).toBe(3);
        const shown = filterModels(items, 'qwen').map((item) => item.id);
        expect([...withAll(new Set(['gemma-4']), shown, true)].sort()).toEqual(['Qwen3-VL-2B', 'gemma-4', 'qwen3-8b']);
        expect([...withAll(new Set(['gemma-4', 'qwen3-8b']), shown, false)]).toEqual(['gemma-4']);
    });

    it('reads typed names split at commas and spaces, none twice and none already known', () => {
        expect(typedModels(' a, b  c,,a、d ', ['b'])).toEqual(['a', 'c', 'd']);
    });
});

describe('what is asked of the server for its models', () => {
    const saved = [strata('a')];
    it('is the kind, the address and, if one is saved, the saved row that stands for the key', () => {
        const rows = [strata('a'), strata('b')];
        expect(discoverRequestFor(rows, serversOf(rows)[0], saved)).toEqual({ service: 'openai', url: 'http://192.168.1.20:8080/v1', row_id: 's-a' });
    });

    it('carries a key typed now, and no row to borrow one from', () => {
        const rows = [strata('a', { api_key: 'sk-typed' })];
        expect(discoverRequestFor(rows, serversOf(rows)[0], saved)).toEqual({ service: 'openai', url: 'http://192.168.1.20:8080/v1', api_key: 'sk-typed' });
    });

    it('stands on no saved row when the address was changed or the row is new', () => {
        const moved = [strata('a', { url: 'http://192.168.1.99:8080/v1' })];
        expect(discoverRequestFor(moved, serversOf(moved)[0], saved)?.row_id).toBeUndefined();
        const fresh = [strata('z', { api_key: undefined })];
        expect(discoverRequestFor(fresh, serversOf(fresh)[0], saved)).toEqual({ service: 'openai', url: 'http://192.168.1.20:8080/v1' });
    });

    it('is none for a kind with no list or an empty address', () => {
        expect(discoverRequestFor([whisper], serversOf([whisper])[0], [])).toBeUndefined();
        const blank = [strata('a', { url: '  ' })];
        expect(discoverRequestFor(blank, serversOf(blank)[0], saved)).toBeUndefined();
    });

    it('words each code the router answers with, and any other', () => {
        for (const code of ['invalid_url', 'discover_unreachable', 'discover_refused', 'discover_timeout', 'discover_unreadable']) {
            expect(discoverErrorKey(new AdminApiError(502, code))).toBe(`admin.servers.discover.errors.${code}`);
        }
        expect(discoverErrorKey(new AdminApiError(0, 'unreachable'))).toBe('admin.servers.discover.errors.router_unreachable');
        expect(discoverErrorKey(new AdminApiError(403, 'admin_required'))).toBe('admin.servers.discover.errors.not_allowed');
        expect(discoverErrorKey(new AdminApiError(500, 'internal'))).toBe('admin.servers.discover.errors.other');
    });
});

describe('a key the router holds follows its server, not a move', () => {
    it('needs nothing typed for a model added to a server whose key is saved, and typing again for a server moved', () => {
        const saved = [strata('a')];
        const added = [strata('a'), strata('b', { id: 'new-b' })];
        expect(serversNeedingKey(added, serversOf(added), saved).size).toBe(0);
        const slash = [strata('a', { url: `${strata('a').url}/` })];
        expect(serversNeedingKey(slash, serversOf(slash), saved).size).toBe(0);
        const moved = [strata('a', { url: 'http://192.168.1.21:8080/v1' })];
        expect([...serversNeedingKey(moved, serversOf(moved), saved)]).toEqual(['s-a']);
        const movedWithNew = [strata('a', { url: 'http://192.168.1.21:8080/v1' }), strata('b', { id: 'new-b', url: 'http://192.168.1.21:8080/v1' })];
        expect([...serversNeedingKey(movedWithNew, serversOf(movedWithNew), saved)]).toEqual(['s-a']);
        expect(serversNeedingKey(saved, serversOf(saved), saved).size).toBe(0);
        const typed = [strata('a', { api_key: 'sk-new' }), strata('b', { id: 'new-b', api_key: 'sk-new' })];
        expect(serversNeedingKey(typed, serversOf(typed), saved).size).toBe(0);
    });
});

describe('the unload button', () => {
    it('works for a saved router-mode or Ollama row held as drawn, not for a new, changed or other row', () => {
        const saved = [strata('a'), strata('o', { service: 'ollama', router_mode: undefined, url: 'http://127.0.0.1:11434' })];
        expect(canUnloadRow(saved[0], saved)).toBe(true);
        expect(canUnloadRow(saved[1], saved)).toBe(true);
        expect(canUnloadRow(strata('n', { id: 'new' }), saved)).toBe(false);
        const real = [strata('s', { service: 'strata', router_mode: undefined, url: 'http://192.168.1.20:8080' })];
        expect(canUnloadRow(real[0], real), 'a Strata row has its own way').toBe(true);
        expect(canUnloadRow({ ...saved[0], router_mode: undefined }, saved)).toBe(false);
        expect(canUnloadRow({ ...saved[0], model: 'other' }, saved)).toBe(false);
        const cloud = [strata('c', { router_mode: undefined })];
        expect(canUnloadRow(cloud[0], cloud)).toBe(false);
    });
});

describe('rows taken out that something still names', () => {
    const rows = [strata('a'), strata('b'), strata('c')];
    const bundle = (id: string, members: string[]): Bundle => ({ id, label: null, members });
    const token = (name: string, models: string[], revoked: number | null = null): TokenRow => ({
        id: `t-${name}`, name, created_at: 0, revoked_at: revoked,
        policy: { models, services: ['llm'], external_providers: false, default_class: 'interactive', max_class: 'interactive', concurrency: { interactive: 1, user_job: 1, batch: 1 }, rate_per_minute: 0, jobs: false, memo: false, admin: false },
    });

    it('finds the saved rows a table no longer has', () => {
        expect(removedRows(rows, [rows[1]]).map((row) => row.id)).toEqual(['s-a', 's-c']);
        expect(removedRows(rows, rows)).toEqual([]);
    });

    it('names each model set and each live token that lists a removed row, and whether the set is left empty', () => {
        const gone = removedRows(rows, [rows[2]]);
        const found = referencesOf(
            gone,
            [bundle('chat', ['s-a', 's-c']), bundle('pair', ['s-a', 's-b']), bundle('other', ['s-c'])],
            [token('app', ['s-a', 'x']), token('wild', ['*']), token('old', ['s-b'], 123)],
        );
        expect(found).toEqual([
            { rowId: 's-a', row: 'a', bundles: [{ id: 'chat', label: null, emptied: false }, { id: 'pair', label: null, emptied: true }], tokens: [{ id: 't-app', name: 'app' }] },
            { rowId: 's-b', row: 'b', bundles: [{ id: 'pair', label: null, emptied: true }], tokens: [] },
        ]);
    });

    it('says nothing for rows nobody names', () => {
        expect(referencesOf(removedRows(rows, []), [], [token('wild', ['*'])])).toEqual([]);
    });
});

describe('changing the kind of a whole server', () => {
    it('changes every row of a chat server to another chat kind, once the notices are merged', () => {
        const rows = [strata('a', { images: true }), strata('b')];
        const done = changeServerKind(rows, serversOf(rows)[0], 'ollama');
        expect(done.rows.map((row) => row.service)).toEqual(['ollama', 'ollama']);
        expect(done.notices.filter((notice) => notice.kind === 'fields_dropped')).toHaveLength(1);
    });

    it('keeps one row when the kind serves no models', () => {
        const rows = [strata('a'), strata('b'), whisper];
        const done = changeServerKind(rows, serversOf(rows)[0], 'whisper');
        expect(done.rows.map((row) => [row.service, row.id])).toEqual([['whisper', 's-a'], ['whisper', 'w']]);
        expect(done.rows[0].model).toBeUndefined();
    });
});

describe('the sentences by where a server is', () => {
    it('takes loopback, private and .local addresses for our own and a public name for a service', () => {
        for (const url of ['http://127.0.0.1:8080/v1', 'http://localhost:11434', 'http://192.168.1.20:8080/v1', 'http://10.1.2.3/v1', 'http://172.20.0.5', 'http://strata.local:8080/v1', 'http://[::1]:8080', 'http://strata:8080']) {
            expect(isLocalAddress(url), url).toBe(true);
        }
        for (const url of ['https://api.openai.com/v1', 'https://generativelanguage.googleapis.com/v1beta/openai', 'http://172.32.0.1', 'https://8.8.8.8', 'not a url', '']) {
            expect(isLocalAddress(url), url).toBe(false);
        }
    });

    it('starts a chat server of a hosted kind at our own address in a GPU, not in the cloud', () => {
        const openai = kindOf(SERVICE_KINDS, 'openai');
        const groups = [{ name: 'cloud' }, { name: 'remote1' }];
        expect(suggestedGroup(openai, 'http://192.168.1.20:8080/v1', groups)).toBe('remote1');
        expect(suggestedGroup(openai, 'http://192.168.1.20:8080/v1', [{ name: 'cloud' }])).toBe('gpu1');
        expect(suggestedGroup(openai, 'https://api.openai.com/v1', groups)).toBe('cloud');
        expect(suggestedGroup(kindOf(SERVICE_KINDS, 'ollama'), 'http://127.0.0.1:11434', groups)).toBe('gpu1');
    });
});

// model-checks-2026-11-25.md: the router tries a row as saved.
describe('whether a row can be tried', () => {
    const saved = [strata('a')];
    it('is a row saved as it is drawn, with a model', () => {
        expect(canCheckRow(strata('a'), saved)).toBe(true);
        expect(canCheckRow(strata('a', { url: 'http://192.168.1.20:8080/v1/' }), saved)).toBe(true);
        expect(canCheckRow(strata('a', { model: 'other' }), saved)).toBe(false);
        expect(canCheckRow(strata('a', { url: 'http://192.168.1.99:8080/v1' }), saved)).toBe(false);
        expect(canCheckRow(strata('a', { api_key: 'sk-typed' }), saved)).toBe(false);
        expect(canCheckRow(strata('z'), saved)).toBe(false);
    });

    it('words the trial\'s own codes, and the rest as a discovery does', () => {
        expect(checkErrorKey(new AdminApiError(502, 'check_failed'))).toBe('rowEditor.check.errors.check_failed');
        expect(checkErrorKey(new AdminApiError(0, 'unreachable'))).toBe('admin.servers.discover.errors.router_unreachable');
    });
});
