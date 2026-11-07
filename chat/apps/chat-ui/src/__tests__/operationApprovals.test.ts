import { describe, expect, it } from 'vitest';
import { filedBy } from '../useOperationApprovals';

describe('filedBy', () => {
    // The execute answer of a call that filed pictures in the conversation
    // (an MCP call): the card draws them when it settles, not after a reload.
    const picture = { id: 'att-1', name: 'mcp-image-1.jpg', mime: 'image/jpeg', size: 10 };

    it('lists the files on the result, else on its operation_result', () => {
        expect(filedBy({ generated: [picture] }, {})).toEqual([picture]);
        expect(filedBy({}, { generated: [picture] })).toEqual([picture]);
        expect(filedBy({ generated: [] }, { generated: [picture] })).toEqual([picture]);
    });

    it('leaves out what is not a filed file, and is empty when nothing was filed', () => {
        expect(filedBy({ generated: [{ name: 'no id' }, 'text', null, picture] }, {})).toEqual([picture]);
        expect(filedBy({}, {})).toEqual([]);
        expect(filedBy({ generated: 'not a list' }, {})).toEqual([]);
    });
});
