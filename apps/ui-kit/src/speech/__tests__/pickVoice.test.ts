import { describe, expect, it } from 'vitest';
import { pickVoice } from '../useSpeech';

const voices = [
    { id: 'en_a', name: 'A', lang: 'en' },
    { id: 'ja_a', name: 'B', lang: 'ja' },
    { id: 'ja_b', name: 'C', lang: 'ja' },
];

describe('the voice to read with', () => {
    it('is the one chosen if the engine has it', () => {
        expect(pickVoice(voices, 'en-US', 'ja_b')).toBe('ja_b');
        expect(pickVoice(voices, 'ja', 'gone')).toBe('ja_a');
    });

    it('is the first of the page language, else the first', () => {
        expect(pickVoice(voices, 'ja-JP')).toBe('ja_a');
        expect(pickVoice(voices, 'en-US')).toBe('en_a');
        expect(pickVoice(voices, 'fr')).toBe('en_a');
        expect(pickVoice([], 'ja')).toBeNull();
    });
});
