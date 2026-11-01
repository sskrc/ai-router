import { describe, expect, it } from 'vitest';
import { isUtaformatixSupported } from '../fileUtils';
import { utaformatixInputFormat } from '../utaformatixFormats';

describe('UtaFormatix input formats', () => {
    it('offers conversion for every format the service reads, compressed MusicXML too (AR-82)', () => {
        expect(isUtaformatixSupported('score.mxl')).toBe(true);
        expect(utaformatixInputFormat('score.MXL')).toBe('mxl');
        expect(utaformatixInputFormat('song.midi')).toBe('mid');
        expect(utaformatixInputFormat('score.xml')).toBe('musicxml');
    });

    it('offers nothing for what it does not read', () => {
        expect(isUtaformatixSupported('notes.txt')).toBe(false);
        expect(isUtaformatixSupported('noextension')).toBe(false);
        expect(utaformatixInputFormat('constructor')).toBeNull();
    });
});
