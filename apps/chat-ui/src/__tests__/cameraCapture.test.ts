import { describe, expect, it } from 'vitest';
import { cameraFileName, fitWithin } from '../cameraCapture';
import { cameraOffered } from '../chatImagePolicy';

describe('camera capture', () => {
    it('shrinks the long side to the limit and keeps the shape', () => {
        expect(fitWithin(4032, 3024)).toEqual({ width: 1536, height: 1152 });
        expect(fitWithin(3024, 4032)).toEqual({ width: 1152, height: 1536 });
        expect(fitWithin(1920, 1080, 960)).toEqual({ width: 960, height: 540 });
    });

    it('never enlarges, and survives a missing frame', () => {
        expect(fitWithin(640, 480)).toEqual({ width: 640, height: 480 });
        expect(fitWithin(0, 0)).toEqual({ width: 1, height: 1 });
        expect(fitWithin(Number.NaN, 10)).toEqual({ width: 1, height: 1 });
        expect(fitWithin(10000, 1)).toEqual({ width: 1536, height: 1 });
    });

    it('names the file from the time it was taken', () => {
        expect(cameraFileName(new Date(2026, 9, 24, 9, 5, 7))).toBe('camera-20261024-090507.jpg');
    });
});

describe('cameraOffered', () => {
    const row = (images: boolean | null, caption: boolean) => ({ images, caption });

    it('offers the camera when the active model takes images or is not known yet', () => {
        expect(cameraOffered(row(true, false), [row(true, false)])).toBe(true);
        expect(cameraOffered(row(null, false), [row(null, false)])).toBe(true);
        expect(cameraOffered(undefined, [])).toBe(true);
    });

    it('offers it for a model that takes no images when a caption row turns the picture into words', () => {
        expect(cameraOffered(row(false, false), [row(false, false), row(true, true)])).toBe(true);
    });

    it('does not offer it when neither route exists', () => {
        expect(cameraOffered(row(false, false), [row(false, false), row(false, false)])).toBe(false);
    });
});
