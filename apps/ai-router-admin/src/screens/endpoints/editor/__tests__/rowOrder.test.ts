import { describe, expect, it } from 'vitest';
import { nextSort, sortedIndices } from '../rowOrder';
import type { BackendRow } from '../kinds';
import type { RowStatus } from '../../../../api/types';

const row = (id: string, group: string): BackendRow => ({ service: 'ollama', url: 'http://127.0.0.1:11434', group, model: id, id });
const rows = [row('b', 'gpu2'), row('a', 'gpu10'), row('c', 'gpu2'), { service: 'whisper', url: '', group: 'cloud' }];
const liveness: Record<string, RowStatus['liveness']> = { a: 'down', b: 'up', c: 'unknown' };
const statusOf = (r: BackendRow) => (r.id ? ({ liveness: liveness[r.id] } as RowStatus) : undefined);
const nameOf = (index: number) => rows[index].model ?? 'Whisper';

describe('sortedIndices', () => {
    it('keeps the table order when not sorted', () => {
        expect(sortedIndices(rows, null, nameOf, statusOf)).toEqual([0, 1, 2, 3]);
    });

    it('sorts groups as people read numbers, ties in table order both ways', () => {
        expect(sortedIndices(rows, { column: 'group', descending: false }, nameOf, statusOf)).toEqual([3, 0, 2, 1]);
        expect(sortedIndices(rows, { column: 'group', descending: true }, nameOf, statusOf)).toEqual([1, 0, 2, 3]);
    });

    it('puts reachable rows first, then unchecked, down, and unsaved last', () => {
        expect(sortedIndices(rows, { column: 'liveness', descending: false }, nameOf, statusOf)).toEqual([0, 2, 1, 3]);
    });

    it('sorts by name', () => {
        expect(sortedIndices(rows, { column: 'name', descending: false }, nameOf, statusOf)).toEqual([1, 0, 2, 3]);
    });
});

describe('nextSort', () => {
    it('goes ascending, descending, then back to the table order', () => {
        const asc = nextSort(null, 'group');
        expect(asc).toEqual({ column: 'group', descending: false });
        const desc = nextSort(asc, 'group');
        expect(desc).toEqual({ column: 'group', descending: true });
        expect(nextSort(desc, 'group')).toBeNull();
        expect(nextSort(desc, 'liveness')).toEqual({ column: 'liveness', descending: false });
    });
});
