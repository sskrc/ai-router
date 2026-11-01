// Pure geometry and gesture math for the image preview.
//
// Extracted from FullPreviewOverlay so this logic can be read — and tested —
// without mounting a 3,900-line component. Nothing here touches React state or
// the DOM beyond reading an event target.

export type ZoomPoint = {
    x: number;
    y: number;
};

export type ZoomSize = {
    width: number;
    height: number;
};

export type ZoomAnchor = {
    clientX: number;
    clientY: number;
};

export type ZoomTouchPoint = {
    clientX: number;
    clientY: number;
    identifier: number;
};

export type TouchGestureState =
    | {
        kind: 'pinch';
        startDistance: number;
        startZoom: number;
        startAngle: number;
        startRotation: number;
    }
    | {
        kind: 'pan';
        touchId: number;
        startPoint: ZoomPoint;
        startOffset: ZoomPoint;
    }
    | null;

export const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));

export const IMAGE_ZOOM_MAX = 16;
/** One press of `+` / `-`. Roughly a comfortable notch, not a wheel tick. */
export const IMAGE_KEY_ZOOM_STEP = 1.25;
export const IMAGE_WHEEL_ZOOM_SENSITIVITY = 0.0012;
export const IMAGE_TRACKPAD_ZOOM_SENSITIVITY = 0.004;
export const IMAGE_ZOOM_EPSILON = 0.0001;

export const calculateFitZoom = (container: ZoomSize, natural: ZoomSize) => {
    if (container.width <= 0 || container.height <= 0 || natural.width <= 0 || natural.height <= 0) {
        return 1;
    }
    const fit = Math.min(container.width / natural.width, container.height / natural.height);
    return Number.isFinite(fit) && fit > 0 ? fit : 1;
};

export const centerOffsetForZoom = (container: ZoomSize, natural: ZoomSize, zoom: number): ZoomPoint => ({
    x: (container.width - (natural.width * zoom)) / 2,
    y: (container.height - (natural.height * zoom)) / 2,
});

export const clampImageOffset = (offset: ZoomPoint, zoom: number, container: ZoomSize, natural: ZoomSize): ZoomPoint => {
    const renderedWidth = natural.width * zoom;
    const renderedHeight = natural.height * zoom;
    const x = renderedWidth <= container.width
        ? (container.width - renderedWidth) / 2
        : clamp(offset.x, container.width - renderedWidth, 0);
    const y = renderedHeight <= container.height
        ? (container.height - renderedHeight) / 2
        : clamp(offset.y, container.height - renderedHeight, 0);
    return { x, y };
};

// The image element keeps the pixel data it originally loaded; a session rotation of
// 90/270 degrees swaps the width/height that all layout math (fit zoom, offset
// clamping, transforms) must use.
export const applyRotationToSize = (size: ZoomSize, rotationDegrees: number): ZoomSize => (
    rotationDegrees % 180 === 0 ? size : { width: size.height, height: size.width }
);

export const sourceSwapScale = (from: ZoomSize | null, to: ZoomSize | null) => {
    if (!from || !to || from.width <= 0 || from.height <= 0 || to.width <= 0 || to.height <= 0) {
        return 1;
    }

    const widthScale = from.width / to.width;
    const heightScale = from.height / to.height;
    if (!Number.isFinite(widthScale) || !Number.isFinite(heightScale)) {
        return 1;
    }

    return Math.abs(widthScale - heightScale) < 0.05
        ? widthScale
        : (widthScale + heightScale) / 2;
};

export const arePointsClose = (left: ZoomPoint, right: ZoomPoint) => (
    Math.abs(left.x - right.x) < 0.5 && Math.abs(left.y - right.y) < 0.5
);

export const dataUrlToBlob = (dataUrl: string) => {
    const [header, base64Data] = dataUrl.split(',');
    if (!header || !base64Data) return null;

    const mimeTypeMatch = /^data:([^;]+)(;base64)?$/i.exec(header.trim());
    const mimeType = mimeTypeMatch?.[1] || 'image/png';

    try {
        const binary = atob(base64Data);
        const bytes = new Uint8Array(binary.length);
        for (let index = 0; index < binary.length; index += 1) {
            bytes[index] = binary.charCodeAt(index);
        }
        return new Blob([bytes], { type: mimeType });
    } catch {
        return null;
    }
};

/**
 * `WheelEvent.deltaMode` values, spelled out rather than read off the global.
 * They are fixed by the UI Events spec, and hardcoding them keeps this module
 * usable (and testable) outside a browser.
 */
export const WHEEL_DELTA_PIXEL = 0;
export const WHEEL_DELTA_LINE = 1;
export const WHEEL_DELTA_PAGE = 2;

/** Approximate CSS pixels per line, matching the usual browser step. */
const WHEEL_LINE_HEIGHT_PX = 24;
const WHEEL_PAGE_FALLBACK_PX = 800;

export const normalizeWheelAxisDelta = (deltaMode: number, delta: number) => {
    if (deltaMode === WHEEL_DELTA_LINE) return delta * WHEEL_LINE_HEIGHT_PX;
    if (deltaMode === WHEEL_DELTA_PAGE) {
        const pageHeight = typeof window !== 'undefined' ? window.innerHeight : WHEEL_PAGE_FALLBACK_PX;
        return delta * pageHeight;
    }
    return delta;
};

export const normalizeWheelDelta = (event: { deltaMode: number; deltaY: number }) => {
    return normalizeWheelAxisDelta(event.deltaMode, event.deltaY);
};

export const touchDistance = (first: ZoomTouchPoint, second: ZoomTouchPoint) => Math.hypot(
    second.clientX - first.clientX,
    second.clientY - first.clientY,
);

export const touchCenter = (first: ZoomTouchPoint, second: ZoomTouchPoint): ZoomAnchor => ({
    clientX: (first.clientX + second.clientX) / 2,
    clientY: (first.clientY + second.clientY) / 2,
});

export const touchAngleDeg = (first: ZoomTouchPoint, second: ZoomTouchPoint) => (
    Math.atan2(second.clientY - first.clientY, second.clientX - first.clientX) * (180 / Math.PI)
);

export const normalizeAngleDelta = (deg: number) => {
    let normalized = deg % 360;
    if (normalized > 180) normalized -= 360;
    if (normalized < -180) normalized += 360;
    return normalized;
};

export const getTouchById = (touches: ArrayLike<unknown>, touchId: number): ZoomTouchPoint | null => (
    Array.from(touches as ArrayLike<ZoomTouchPoint>).find((touch) => touch.identifier === touchId) ?? null
);

const ZOOM_IGNORED_SELECTOR = [
    'input',
    'textarea',
    'select',
    'a',
    'iframe',
    '[contenteditable="true"]',
    '.no-preview-zoom',
].join(',');

export const isZoomIgnoredTarget = (target: EventTarget | null) => {
    const element = target instanceof Element ? target : null;
    return Boolean(element?.closest(ZOOM_IGNORED_SELECTOR));
};
