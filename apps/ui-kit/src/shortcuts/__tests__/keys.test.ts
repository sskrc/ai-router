import { describe, expect, it } from 'vitest';
import { matchesStroke, parseStroke } from '../keys';

/** A KeyboardEvent stand-in: `matchesStroke` only reads these fields. */
const key = (init: Partial<KeyboardEvent>) => ({
    key: '',
    code: '',
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...init,
}) as KeyboardEvent;

describe('parseStroke', () => {
    it('splits modifiers from the key', () => {
        expect(parseStroke('Mod+Shift+Digit1')).toEqual({
            mod: true, alt: false, shift: true, key: 'Digit1', matchBy: 'code',
        });
    });

    it('treats a trailing + as the key, not a separator', () => {
        expect(parseStroke('+')).toMatchObject({ key: '+', mod: false });
        expect(parseStroke('Shift++')).toMatchObject({ key: '+', shift: 'any' });
    });

    it('matches physical position for digits, but the character for letters', () => {
        expect(parseStroke('Mod+Digit1').matchBy).toBe('code');
        expect(parseStroke('Mod+F').matchBy).toBe('key');
        expect(parseStroke('ArrowUp').matchBy).toBe('key');
        expect(parseStroke('Space').matchBy).toBe('space');
    });

    it("leaves shift unconstrained for characters that only exist shifted", () => {
        expect(parseStroke('?').shift).toBe('any');
        expect(parseStroke('N').shift).toBe(false);
        expect(parseStroke('Shift+N').shift).toBe(true);
    });
});

describe('matchesStroke', () => {
    it('accepts Ctrl and Meta interchangeably for Mod', () => {
        expect(matchesStroke(key({ key: 'f', ctrlKey: true }), 'Mod+F')).toBe(true);
        expect(matchesStroke(key({ key: 'f', metaKey: true }), 'Mod+F')).toBe(true);
        expect(matchesStroke(key({ key: 'f' }), 'Mod+F')).toBe(false);
    });

    it('requires the exact modifier set', () => {
        expect(matchesStroke(key({ key: 'f', ctrlKey: true, shiftKey: true }), 'Mod+F')).toBe(false);
        expect(matchesStroke(key({ key: 'f', ctrlKey: true, altKey: true }), 'Mod+F')).toBe(false);
        expect(matchesStroke(key({ key: 'f' }), 'F')).toBe(true);
    });

    it('is case-insensitive on letters', () => {
        expect(matchesStroke(key({ key: 'F', ctrlKey: true }), 'Mod+F')).toBe(true);
    });

    it('matches digits by physical position so layouts do not move them', () => {
        // A layout where Shift+1 produces '!': the code still says Digit1.
        expect(matchesStroke(
            key({ key: '!', code: 'Digit1', ctrlKey: true, shiftKey: true }),
            'Mod+Shift+Digit1'
        )).toBe(true);
        expect(matchesStroke(
            key({ key: '1', code: 'Digit2', ctrlKey: true, shiftKey: true }),
            'Mod+Shift+Digit1'
        )).toBe(false);
    });

    it('accepts Space from either code or key', () => {
        expect(matchesStroke(key({ code: 'Space', key: '' }), 'Space')).toBe(true);
        expect(matchesStroke(key({ key: ' ', code: '' }), 'Space')).toBe(true);
    });

    it('ignores the shift state for incidentally-shifted characters', () => {
        expect(matchesStroke(key({ key: '?', shiftKey: true }), '?')).toBe(true);
        expect(matchesStroke(key({ key: '?' }), '?')).toBe(true);
    });

    it('matches named and function keys verbatim', () => {
        expect(matchesStroke(key({ key: 'Escape' }), 'Escape')).toBe(true);
        expect(matchesStroke(key({ key: 'F2' }), 'F2')).toBe(true);
        expect(matchesStroke(key({ key: 'ArrowUp', shiftKey: true }), 'Shift+ArrowUp')).toBe(true);
        expect(matchesStroke(key({ key: 'ArrowUp' }), 'Shift+ArrowUp')).toBe(false);
    });
});
