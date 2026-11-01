import { describe, expect, it } from 'vitest';
import {
    WHEEL_DELTA_LINE,
    WHEEL_DELTA_PAGE,
    WHEEL_DELTA_PIXEL,
    applyRotationToSize,
    arePointsClose,
    calculateFitZoom,
    centerOffsetForZoom,
    clamp,
    clampImageOffset,
    getTouchById,
    normalizeAngleDelta,
    normalizeWheelAxisDelta,
    sourceSwapScale,
    touchAngleDeg,
    touchCenter,
    touchDistance,
} from '../previewZoomMath';

const CONTAINER = { width: 800, height: 600 };

describe('clamp', () => {
    it('bounds on both sides and passes values through', () => {
        expect(clamp(5, 0, 10)).toBe(5);
        expect(clamp(-1, 0, 10)).toBe(0);
        expect(clamp(11, 0, 10)).toBe(10);
    });
});

describe('calculateFitZoom', () => {
    it('picks the limiting axis', () => {
        // 1600x600 into 800x600: width binds at 0.5.
        expect(calculateFitZoom(CONTAINER, { width: 1600, height: 600 })).toBe(0.5);
        // 800x1200: height binds at 0.5.
        expect(calculateFitZoom(CONTAINER, { width: 800, height: 1200 })).toBe(0.5);
    });

    it('falls back to 1 for degenerate sizes rather than 0 or Infinity', () => {
        expect(calculateFitZoom({ width: 0, height: 600 }, { width: 100, height: 100 })).toBe(1);
        expect(calculateFitZoom(CONTAINER, { width: 0, height: 0 })).toBe(1);
        expect(calculateFitZoom(CONTAINER, { width: -10, height: 10 })).toBe(1);
    });
});

describe('centerOffsetForZoom', () => {
    it('centers the rendered image', () => {
        expect(centerOffsetForZoom(CONTAINER, { width: 400, height: 300 }, 1))
            .toEqual({ x: 200, y: 150 });
    });

    it('goes negative once the image overflows', () => {
        expect(centerOffsetForZoom(CONTAINER, { width: 1600, height: 1200 }, 1))
            .toEqual({ x: -400, y: -300 });
    });
});

describe('clampImageOffset', () => {
    const natural = { width: 1600, height: 1200 };

    it('keeps a zoomed-in image from panning past its edges', () => {
        // At zoom 1 the image is 1600x1200 in an 800x600 box: pan range is
        // [-800, 0] horizontally and [-600, 0] vertically.
        expect(clampImageOffset({ x: 100, y: 100 }, 1, CONTAINER, natural)).toEqual({ x: 0, y: 0 });
        expect(clampImageOffset({ x: -5000, y: -5000 }, 1, CONTAINER, natural))
            .toEqual({ x: -800, y: -600 });
        expect(clampImageOffset({ x: -100, y: -100 }, 1, CONTAINER, natural))
            .toEqual({ x: -100, y: -100 });
    });

    it('re-centers instead of clamping when the image is smaller than the box', () => {
        // 0.25 zoom -> 400x300, so the offset is forced to the centered value
        // whatever was passed in.
        expect(clampImageOffset({ x: 999, y: -999 }, 0.25, CONTAINER, natural))
            .toEqual({ x: 200, y: 150 });
    });

    it('clamps each axis independently', () => {
        // Wide but short: x is pannable, y is centered.
        const wide = { width: 1600, height: 300 };
        expect(clampImageOffset({ x: -5000, y: 999 }, 1, CONTAINER, wide))
            .toEqual({ x: -800, y: 150 });
    });
});

describe('applyRotationToSize', () => {
    const size = { width: 1600, height: 900 };

    it('leaves the size alone at 0 and 180 degrees', () => {
        expect(applyRotationToSize(size, 0)).toEqual(size);
        expect(applyRotationToSize(size, 180)).toEqual(size);
        expect(applyRotationToSize(size, 360)).toEqual(size);
    });

    it('swaps the axes at 90 and 270', () => {
        expect(applyRotationToSize(size, 90)).toEqual({ width: 900, height: 1600 });
        expect(applyRotationToSize(size, 270)).toEqual({ width: 900, height: 1600 });
    });
});

describe('sourceSwapScale', () => {
    it('returns the shared ratio when the aspect matches', () => {
        expect(sourceSwapScale({ width: 800, height: 600 }, { width: 1600, height: 1200 })).toBe(0.5);
    });

    it('averages when the aspect drifts', () => {
        // 800/1600 = 0.5, 600/1000 = 0.6 -> beyond the 0.05 tolerance.
        expect(sourceSwapScale({ width: 800, height: 600 }, { width: 1600, height: 1000 }))
            .toBeCloseTo(0.55, 10);
    });

    it('is a no-op scale for missing or degenerate sizes', () => {
        expect(sourceSwapScale(null, { width: 10, height: 10 })).toBe(1);
        expect(sourceSwapScale({ width: 10, height: 10 }, null)).toBe(1);
        expect(sourceSwapScale({ width: 0, height: 10 }, { width: 10, height: 10 })).toBe(1);
    });
});

describe('arePointsClose', () => {
    it('treats sub-half-pixel differences as equal', () => {
        expect(arePointsClose({ x: 1, y: 1 }, { x: 1.4, y: 0.6 })).toBe(true);
        expect(arePointsClose({ x: 1, y: 1 }, { x: 1.6, y: 1 })).toBe(false);
    });
});

describe('normalizeWheelAxisDelta', () => {
    it('passes pixel deltas through', () => {
        expect(normalizeWheelAxisDelta(WHEEL_DELTA_PIXEL, 120)).toBe(120);
    });

    it('scales line deltas', () => {
        expect(normalizeWheelAxisDelta(WHEEL_DELTA_LINE, 3)).toBe(72);
    });

    it('scales page deltas by the viewport height', () => {
        // No window in the node test environment: the helper falls back to 800.
        expect(normalizeWheelAxisDelta(WHEEL_DELTA_PAGE, 2))
            .toBe(2 * (typeof window !== 'undefined' ? window.innerHeight : 800));
    });
});

describe('touch geometry', () => {
    const a = { clientX: 0, clientY: 0, identifier: 1 };
    const b = { clientX: 30, clientY: 40, identifier: 2 };

    it('measures distance, center and angle between two touches', () => {
        expect(touchDistance(a, b)).toBe(50);
        expect(touchCenter(a, b)).toEqual({ clientX: 15, clientY: 20 });
        expect(touchAngleDeg(a, { clientX: 10, clientY: 0, identifier: 2 })).toBe(0);
        expect(touchAngleDeg(a, { clientX: 0, clientY: 10, identifier: 2 })).toBe(90);
    });

    it('finds a touch by identifier and reports null when it lifted', () => {
        expect(getTouchById([a, b], 2)).toBe(b);
        expect(getTouchById([a, b], 9)).toBeNull();
        expect(getTouchById([], 1)).toBeNull();
    });
});

describe('normalizeAngleDelta', () => {
    it('maps any rotation onto (-180, 180]', () => {
        expect(normalizeAngleDelta(10)).toBe(10);
        expect(normalizeAngleDelta(190)).toBe(-170);
        expect(normalizeAngleDelta(-190)).toBe(170);
        expect(normalizeAngleDelta(360)).toBe(0);
        expect(normalizeAngleDelta(540)).toBe(180);
    });
});
