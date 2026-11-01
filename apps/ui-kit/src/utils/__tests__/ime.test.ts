import { describe, expect, it } from 'vitest';
import { isImeComposing } from '../ime';

describe('isImeComposing', () => {
    it('is true for a DOM event sent while composing', () => {
        expect(isImeComposing({ isComposing: true, keyCode: 27 })).toBe(true);
    });

    it('is true for the keyCode 229 Safari sends for the Enter that ends a composition', () => {
        expect(isImeComposing({ isComposing: false, keyCode: 229 })).toBe(true);
    });

    it('reads a React synthetic event through nativeEvent', () => {
        expect(isImeComposing({ keyCode: 13, nativeEvent: { isComposing: true, keyCode: 13 } })).toBe(true);
        expect(isImeComposing({ keyCode: 13, nativeEvent: { isComposing: false, keyCode: 13 } })).toBe(false);
    });

    it('is false for an ordinary key', () => {
        expect(isImeComposing({ isComposing: false, keyCode: 27 })).toBe(false);
        expect(isImeComposing({})).toBe(false);
    });
});
