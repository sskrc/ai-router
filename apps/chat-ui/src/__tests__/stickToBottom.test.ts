import { describe, expect, it } from 'vitest';
import { followChange } from '../useStickToBottom';

// chat-stop-and-follow-2026-10-30.md CF1: only the reader moving the list
// up lets go of the bottom.
describe('followChange', () => {
    it('follows again near the bottom, whoever scrolled', () => {
        expect(followChange(0, 900, 800, false)).toBe('follow');
        expect(followChange(95, 100, 900, true)).toBe('follow');
    });

    it('lets go when the reader moved the list up, away from the bottom', () => {
        expect(followChange(500, 400, 900, true)).toBe('release');
    });

    it('keeps following when the list moved up without the reader', () => {
        // Rows off screen gave up their height and scrollTop went down with them.
        expect(followChange(500, 400, 900, false)).toBe('keep');
        // The size changed, scrollTop did not move up: nothing changes either way.
        expect(followChange(500, 900, 900, true)).toBe('keep');
        expect(followChange(500, 950, 900, true)).toBe('keep');
    });
});
