import { useCallback, useEffect, useRef, useState } from 'react';
import {
    IMAGE_TRACKPAD_ZOOM_SENSITIVITY,
    IMAGE_WHEEL_ZOOM_SENSITIVITY,
    normalizeWheelDelta,
} from '../utils/previewZoomMath';

// Pan and zoom for one piece of DOM content (a canvas, an <img>, an inline
// SVG) centred on a stage: drag or one finger moves it, a second finger
// pinches, the wheel zooms at the cursor, a double tap or double click
// toggles between "whole thing" and a closer look.
//
// `useCanvasViewport` is the same idea for viewers that redraw a canvas
// themselves; this one moves an element with a CSS transform instead, which
// is what the layered-image viewers (PSD, XCF) and the chat's diagram
// lightbox need.
//
// The transform is written to the element directly rather than through React
// state. A finger move arrives every frame, and the PSD viewer re-rendering
// its layer tree on each one is what made dragging there feel heavy.

export interface StageSize {
    width: number;
    height: number;
}

export interface StageView {
    zoom: number;
    /** Offset of the content's centre from the stage's centre, in screen px. */
    x: number;
    y: number;
}

/** Gap kept around the content when it is fitted, as a share of the shorter stage side. */
const FIT_MARGIN_RATIO = 0.06;
const FIT_MARGIN_MAX = 48;
const DOUBLE_TAP_MS = 300;
const DOUBLE_TAP_SLOP_PX = 30;
const TAP_SLOP_PX = 8;
const ANIMATED_TRANSITION = 'transform 0.12s ease-out';

/**
 * The zoom that shows all of `content` inside `stage` with a margin, never
 * enlarging past `maxFitZoom`. `wholeSteps`: pixel art is enlarged by whole
 * steps only (2×, 3×), so every source pixel is the same number of screen
 * pixels.
 */
export function fitZoomFor(stage: StageSize, content: StageSize, maxFitZoom: number, wholeSteps = false): number {
    if (stage.width <= 0 || stage.height <= 0 || content.width <= 0 || content.height <= 0) return 1;
    const margin = Math.min(FIT_MARGIN_MAX, Math.round(Math.min(stage.width, stage.height) * FIT_MARGIN_RATIO));
    const zoom = Math.min(
        (stage.width - margin * 2) / content.width,
        (stage.height - margin * 2) / content.height,
        maxFitZoom,
    );
    if (!Number.isFinite(zoom) || zoom <= 0) return 1;
    return wholeSteps && zoom > 1 ? Math.floor(zoom) : zoom;
}

/**
 * Zoom to `nextZoom` keeping the content point under `anchor` (relative to the
 * stage centre) where it is.
 */
export function zoomAround(view: StageView, nextZoom: number, anchor: { x: number; y: number }): StageView {
    const ratio = nextZoom / view.zoom;
    return {
        zoom: nextZoom,
        x: anchor.x - (anchor.x - view.x) * ratio,
        y: anchor.y - (anchor.y - view.y) * ratio,
    };
}

/**
 * One step of a two-finger pinch: the content point that was under the
 * fingers' starting midpoint follows the midpoint, scaled by how far the
 * fingers have spread.
 */
export function pinchStep(
    start: StageView,
    startMid: { x: number; y: number },
    startDistance: number,
    mid: { x: number; y: number },
    distance: number,
    clampZoom: (zoom: number) => number,
): StageView {
    const zoom = clampZoom(start.zoom * (distance / Math.max(startDistance, 1)));
    const ratio = zoom / start.zoom;
    return {
        zoom,
        x: mid.x - (startMid.x - start.x) * ratio,
        y: mid.y - (startMid.y - start.y) * ratio,
    };
}

/** Where a press may not start a pan: the controls floating on the stage. */
const PAN_IGNORED_SELECTOR = 'button, a, input, select, textarea, label, .vw-plate, .vw-panel';

interface StagePanZoomOptions {
    /** The content's own size at zoom 1, or null until it is known. */
    contentSize: StageSize | null;
    minZoom?: number;
    maxZoom?: number;
    /** Fitting never enlarges past this; 1 keeps small images at their pixel size. */
    maxFitZoom?: number;
    /** Fitting enlarges by whole steps only (pixel art, `fitZoomFor`). */
    wholeSteps?: boolean;
    /** Told the zoom whenever it changes, for a readout. */
    onZoom?: (zoom: number) => void;
}

export function useStagePanZoom({ contentSize, minZoom = 0.05, maxZoom = 16, maxFitZoom = 1, wholeSteps = false, onZoom }: StagePanZoomOptions) {
    // The stage is state, so the listeners attach whenever it appears - the
    // viewers mount it only once the file has loaded. The moved element is a
    // ref: it is written to, never rendered from.
    const [stage, setStage] = useState<HTMLElement | null>(null);
    const contentElRef = useRef<HTMLElement | null>(null);
    const viewRef = useRef<StageView>({ zoom: 1, x: 0, y: 0 });
    // Until the reader moves or zooms, the content keeps being fitted as the
    // stage changes size (a panel opening, the phone turning).
    const touchedRef = useRef(false);
    const sizeRef = useRef(contentSize);
    const limitsRef = useRef({ minZoom, maxZoom, maxFitZoom, wholeSteps });
    const onZoomRef = useRef(onZoom);
    useEffect(() => {
        sizeRef.current = contentSize;
        limitsRef.current = { minZoom, maxZoom, maxFitZoom, wholeSteps };
        onZoomRef.current = onZoom;
    });

    const apply = useCallback((animated: boolean) => {
        const content = contentElRef.current;
        if (!content) return;
        const v = viewRef.current;
        content.style.transition = animated ? ANIMATED_TRANSITION : 'none';
        content.style.transform = `translate(-50%, -50%) translate(${v.x}px, ${v.y}px) scale(${v.zoom})`;
        onZoomRef.current?.(v.zoom);
    }, []);

    // An element mounting late (an <img> swapped in) picks up the view as it stands.
    const contentRef = useCallback((element: HTMLElement | null) => {
        contentElRef.current = element;
        if (element) apply(false);
    }, [apply]);

    const stageSize = useCallback((): StageSize => (
        stage ? { width: stage.clientWidth, height: stage.clientHeight } : { width: 0, height: 0 }
    ), [stage]);

    const currentFit = useCallback(() => {
        const size = sizeRef.current;
        return size ? fitZoomFor(stageSize(), size, limitsRef.current.maxFitZoom, limitsRef.current.wholeSteps) : 1;
    }, [stageSize]);

    // The fitted zoom is always reachable, however small the minimum.
    const clampZoom = useCallback((zoom: number) => {
        const { minZoom: lo, maxZoom: hi } = limitsRef.current;
        return Math.min(hi, Math.max(Math.min(lo, currentFit()), zoom));
    }, [currentFit]);

    const fit = useCallback((animated = true) => {
        touchedRef.current = false;
        viewRef.current = { zoom: currentFit(), x: 0, y: 0 };
        apply(animated);
    }, [apply, currentFit]);

    const zoomBy = useCallback((factor: number) => {
        touchedRef.current = true;
        viewRef.current = zoomAround(viewRef.current, clampZoom(viewRef.current.zoom * factor), { x: 0, y: 0 });
        apply(true);
    }, [apply, clampZoom]);

    const actualSize = useCallback(() => {
        touchedRef.current = true;
        viewRef.current = { zoom: clampZoom(1), x: 0, y: 0 };
        apply(true);
    }, [apply, clampZoom]);

    // A new file, or the first time its size is known: start fitted.
    const width = contentSize?.width ?? 0;
    const height = contentSize?.height ?? 0;
    useEffect(() => {
        if (width > 0 && height > 0) fit(false);
    }, [width, height, fit]);

    useEffect(() => {
        if (!stage) return;
        const observer = new ResizeObserver(() => {
            if (!touchedRef.current) fit(false);
        });
        observer.observe(stage);
        return () => observer.disconnect();
    }, [stage, fit]);

    useEffect(() => {
        if (!stage) return;

        // Pointer positions relative to the stage centre, which is the
        // origin the view's offset is measured from.
        const local = (clientX: number, clientY: number) => {
            const rect = stage.getBoundingClientRect();
            return { x: clientX - rect.left - rect.width / 2, y: clientY - rect.top - rect.height / 2 };
        };
        const pointers = new Map<number, { x: number; y: number }>();
        let pan: { pointerId: number; from: { x: number; y: number }; view: StageView } | null = null;
        let pinch: { view: StageView; mid: { x: number; y: number }; distance: number } | null = null;
        let pressStart: { x: number; y: number } | null = null;
        let moved = false;
        let lastTap: { at: number; x: number; y: number } | null = null;
        // Chrome also fires `dblclick` for a double tap on a page that cannot
        // be zoomed, which would toggle a second time right after the tap
        // detection below.
        let lastPointerType = 'mouse';

        const startPan = (pointerId: number) => {
            const from = pointers.get(pointerId);
            if (from) pan = { pointerId, from, view: { ...viewRef.current } };
        };
        const startPinch = () => {
            const [a, b] = [...pointers.values()];
            pinch = {
                view: { ...viewRef.current },
                mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
                distance: Math.hypot(a.x - b.x, a.y - b.y),
            };
            pan = null;
        };

        const toggleZoom = (at: { x: number; y: number }) => {
            const fitted = currentFit();
            if (viewRef.current.zoom > fitted * 1.05) {
                fit(true);
                return;
            }
            touchedRef.current = true;
            const target = clampZoom(Math.max(fitted * 2, 1));
            viewRef.current = zoomAround(viewRef.current, target, at);
            apply(true);
        };

        const onPointerDown = (event: PointerEvent) => {
            lastPointerType = event.pointerType;
            if (event.pointerType === 'mouse' && event.button !== 0 && event.button !== 1) return;
            const target = event.target instanceof Element ? event.target : null;
            if (target?.closest(PAN_IGNORED_SELECTOR)) return;
            if (event.button === 1) event.preventDefault();
            stage.setPointerCapture?.(event.pointerId);
            pointers.set(event.pointerId, local(event.clientX, event.clientY));
            if (pointers.size === 1) {
                pressStart = pointers.get(event.pointerId) ?? null;
                moved = false;
                startPan(event.pointerId);
            } else if (pointers.size === 2) {
                moved = true;
                startPinch();
            }
        };

        const onPointerMove = (event: PointerEvent) => {
            if (!pointers.has(event.pointerId)) return;
            const point = local(event.clientX, event.clientY);
            pointers.set(event.pointerId, point);
            if (pinch && pointers.size >= 2) {
                const [a, b] = [...pointers.values()];
                viewRef.current = pinchStep(
                    pinch.view,
                    pinch.mid,
                    pinch.distance,
                    { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
                    Math.hypot(a.x - b.x, a.y - b.y),
                    clampZoom,
                );
            } else if (pan && pan.pointerId === event.pointerId) {
                const dx = point.x - pan.from.x;
                const dy = point.y - pan.from.y;
                if (!moved && pressStart && Math.hypot(point.x - pressStart.x, point.y - pressStart.y) < TAP_SLOP_PX) return;
                moved = true;
                viewRef.current = { ...pan.view, x: pan.view.x + dx, y: pan.view.y + dy };
            } else {
                return;
            }
            touchedRef.current = true;
            apply(false);
        };

        const onPointerEnd = (event: PointerEvent) => {
            if (!pointers.has(event.pointerId)) return;
            const point = pointers.get(event.pointerId);
            pointers.delete(event.pointerId);
            if (pointers.size === 1) {
                // One finger lifted off a pinch: carry on as a pan from where
                // the other one is, instead of jumping.
                pinch = null;
                startPan([...pointers.keys()][0]);
                return;
            }
            if (pointers.size > 0) return;
            pan = null;
            pinch = null;
            if (event.type !== 'pointerup' || event.pointerType === 'mouse' || moved || !point) return;
            // A touch double tap. Mouse double clicks come through `dblclick`.
            const now = event.timeStamp;
            if (lastTap && now - lastTap.at < DOUBLE_TAP_MS && Math.hypot(point.x - lastTap.x, point.y - lastTap.y) < DOUBLE_TAP_SLOP_PX) {
                lastTap = null;
                toggleZoom(point);
            } else {
                lastTap = { at: now, x: point.x, y: point.y };
            }
        };

        const onDoubleClick = (event: MouseEvent) => {
            if (lastPointerType !== 'mouse') return;
            const target = event.target instanceof Element ? event.target : null;
            if (target?.closest(PAN_IGNORED_SELECTOR)) return;
            toggleZoom(local(event.clientX, event.clientY));
        };

        // Not passive: the page must not scroll under a zooming stage, and
        // React attaches `onWheel` passively, where preventDefault is ignored.
        const onWheel = (event: WheelEvent) => {
            const target = event.target instanceof Element ? event.target : null;
            if (target?.closest('.vw-panel')) return;
            const delta = normalizeWheelDelta(event);
            if (!Number.isFinite(delta) || delta === 0) return;
            event.preventDefault();
            const sensitivity = event.ctrlKey ? IMAGE_TRACKPAD_ZOOM_SENSITIVITY : IMAGE_WHEEL_ZOOM_SENSITIVITY;
            touchedRef.current = true;
            const view = viewRef.current;
            viewRef.current = zoomAround(view, clampZoom(view.zoom * Math.exp(-delta * sensitivity)), local(event.clientX, event.clientY));
            apply(false);
        };

        stage.addEventListener('pointerdown', onPointerDown);
        stage.addEventListener('pointermove', onPointerMove);
        stage.addEventListener('pointerup', onPointerEnd);
        stage.addEventListener('pointercancel', onPointerEnd);
        stage.addEventListener('dblclick', onDoubleClick);
        stage.addEventListener('wheel', onWheel, { passive: false });
        return () => {
            stage.removeEventListener('pointerdown', onPointerDown);
            stage.removeEventListener('pointermove', onPointerMove);
            stage.removeEventListener('pointerup', onPointerEnd);
            stage.removeEventListener('pointercancel', onPointerEnd);
            stage.removeEventListener('dblclick', onDoubleClick);
            stage.removeEventListener('wheel', onWheel);
        };
    }, [stage, apply, clampZoom, currentFit, fit]);

    return { stageRef: setStage, contentRef, fit, zoomBy, actualSize };
}

export default useStagePanZoom;
