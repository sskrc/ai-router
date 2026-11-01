import { describe, expect, it } from 'vitest';
import { fitZoomFor, pinchStep, zoomAround, type StageView } from '../useStagePanZoom';

// Where a content point lands on screen, relative to the stage centre.
const project = (view: StageView, point: { x: number; y: number }) => ({
    x: view.x + point.x * view.zoom,
    y: view.y + point.y * view.zoom,
});
// Which content point (relative to the content centre) is under a screen point.
const unproject = (view: StageView, screen: { x: number; y: number }) => ({
    x: (screen.x - view.x) / view.zoom,
    y: (screen.y - view.y) / view.zoom,
});

describe('fitZoomFor', () => {
    // architecture-review-stage-hooks-2026-10-18.md: pixel art is enlarged by
    // whole steps, so every source pixel is the same number of screen pixels.
    it('enlarges pixel art by whole steps only, and shrinks it freely', () => {
        expect(fitZoomFor({ width: 1000, height: 800 }, { width: 32, height: 32 }, 12, true)).toBe(12);
        expect(fitZoomFor({ width: 300, height: 300 }, { width: 64, height: 64 }, 12, true)).toBe(4);
        const shrunk = fitZoomFor({ width: 300, height: 300 }, { width: 2000, height: 2000 }, 12, true);
        expect(shrunk).toBeLessThan(1);
        expect(Number.isInteger(shrunk)).toBe(false);
    });

    it('fits the limiting side inside the margin', () => {
        // 390x700 stage: margin is min(48, 6% of 390 = 23) = 23 on each side.
        expect(fitZoomFor({ width: 390, height: 700 }, { width: 1200, height: 800 }, 1)).toBeCloseTo((390 - 46) / 1200);
    });

    it('does not enlarge past the cap', () => {
        expect(fitZoomFor({ width: 1000, height: 800 }, { width: 64, height: 48 }, 1)).toBe(1);
        expect(fitZoomFor({ width: 1000, height: 800 }, { width: 64, height: 48 }, 4)).toBe(4);
    });

    it('answers 1 for an unmeasured stage or content', () => {
        expect(fitZoomFor({ width: 0, height: 0 }, { width: 64, height: 48 }, 1)).toBe(1);
        expect(fitZoomFor({ width: 300, height: 300 }, { width: 0, height: 0 }, 1)).toBe(1);
    });
});

describe('zoomAround', () => {
    it('keeps the anchored content point under the anchor', () => {
        const view = { zoom: 0.5, x: 30, y: -20 };
        const anchor = { x: 100, y: 60 };
        const before = unproject(view, anchor);
        const next = zoomAround(view, 2, anchor);
        expect(next.zoom).toBe(2);
        const after = project(next, before);
        expect(after.x).toBeCloseTo(anchor.x);
        expect(after.y).toBeCloseTo(anchor.y);
    });

    it('zooming around the centre scales the offset', () => {
        expect(zoomAround({ zoom: 1, x: 10, y: 4 }, 3, { x: 0, y: 0 })).toEqual({ zoom: 3, x: 30, y: 12 });
    });
});

describe('pinchStep', () => {
    const noClamp = (zoom: number) => zoom;

    it('scales by the spread and keeps the pinched point under the fingers', () => {
        const start = { zoom: 1, x: 0, y: 0 };
        const startMid = { x: 50, y: -10 };
        const grabbed = unproject(start, startMid);
        // Fingers spread from 100px to 250px apart and drift right by 40px.
        const mid = { x: 90, y: -10 };
        const next = pinchStep(start, startMid, 100, mid, 250, noClamp);
        expect(next.zoom).toBeCloseTo(2.5);
        const after = project(next, grabbed);
        expect(after.x).toBeCloseTo(mid.x);
        expect(after.y).toBeCloseTo(mid.y);
    });

    it('respects the zoom limits', () => {
        const next = pinchStep({ zoom: 1, x: 0, y: 0 }, { x: 0, y: 0 }, 100, { x: 0, y: 0 }, 10_000, (zoom) => Math.min(zoom, 16));
        expect(next.zoom).toBe(16);
    });
});
