import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { READER_SCROLL_EVENT } from './readerScroll';

/**
 * A scrollbar that takes no layout width.
 *
 * `::-webkit-scrollbar { width: 6px }` in index.css makes every scroll
 * container a *classic* scrollbar, and a classic scrollbar is part of the
 * layout: 6px off the right of the file list and the photo grid at every
 * width, occupied whether or not anything is scrolling. Measured 2026-09-23:
 * `offsetWidth - clientWidth` was 6 on every scroller in the app.
 *
 * CSS has no way to turn that into an overlay scrollbar -- `overflow: overlay`
 * is gone from Chrome, and the platform's own overlay bars (Android, macOS)
 * are exactly what the 6px rule overrides. So the container hides its native
 * bar (`.ui-oscroll`) and this draws one over the content instead:
 *
 *   - invisible while nothing is happening,
 *   - fading in while you scroll and for a moment after,
 *   - staying while the pointer is over the container -- but not popping in
 *     there when the content alone grows past it (a panel still loading),
 *     only once the pointer moves again, and
 *   - draggable, which is the part a platform overlay bar on a phone does
 *     not give you.
 *
 * The thumb is `position: fixed` and portalled out of the container, because
 * the containers it serves are `overflow: hidden` grids and flex children
 * that would clip it. It is portalled into `#root` rather than `<body>`:
 * `#root` is one stacking context, so a sibling of it would paint over every
 * drawer and dialog in the app no matter what z-index they carry.
 */

/** How long the thumb stays up after the last scroll event. */
const FADE_AFTER_MS = 900;
/** Never draw a thumb shorter than this, however long the content is. */
const MIN_THUMB = 28;
/** Inset from the container's top and bottom edges. The right edge has none:
 *  the bar sits flush against it, where the native scrollbar was. */
const INSET = 2;

interface Metrics {
    top: number;
    left: number;
    height: number;
    trackTop: number;
    trackHeight: number;
}

interface Props {
    /** The element that scrolls. It needs the `ui-oscroll` class. */
    targetRef: RefObject<HTMLElement | null>;
    /** Added to the thumb: for a scroller in a layer above `--z-scrollbar`,
     *  whose thumb would otherwise be painted under it. */
    className?: string;
}

const OverlayScrollbar = ({ targetRef, className }: Props) => {
    const [metrics, setMetrics] = useState<Metrics | null>(null);
    const [visible, setVisible] = useState(false);
    const [dragging, setDragging] = useState(false);
    const hoveringRef = useRef(false);
    // Whether the last measure found anything to scroll; see `measure`.
    const scrollableRef = useRef(false);
    const fadeTimer = useRef<number | undefined>(undefined);
    // Read by the pointermove handler, which is registered once per drag.
    const dragStart = useRef({ pointerY: 0, scrollTop: 0, metrics: null as Metrics | null });

    const measure = useCallback(() => {
        const el = targetRef.current;
        const rect = el?.getBoundingClientRect();
        // A container that fits its content has nothing to point at.
        if (!el || !rect || rect.height < 1 || el.scrollHeight - el.clientHeight < 1) {
            scrollableRef.current = false;
            return setMetrics(null);
        }
        const { scrollHeight, clientHeight, scrollTop } = el;

        // Content that has only just outgrown the container -- a panel
        // mid-load, as often as not about to shrink back -- does not bring
        // the thumb up by itself, even under a resting pointer. A scroll or
        // the pointer moving does (both set `visible` after this).
        if (!scrollableRef.current) {
            scrollableRef.current = true;
            setVisible(false);
        }

        const trackTop = rect.top + INSET;
        const trackHeight = rect.height - INSET * 2;
        const height = Math.max(MIN_THUMB, (clientHeight / scrollHeight) * trackHeight);
        const progress = scrollTop / (scrollHeight - clientHeight);
        setMetrics({
            top: trackTop + (trackHeight - height) * Math.min(1, Math.max(0, progress)),
            left: rect.right,
            height,
            trackTop,
            trackHeight,
        });
    }, [targetRef]);

    const wake = useCallback(() => {
        setVisible(true);
        window.clearTimeout(fadeTimer.current);
        fadeTimer.current = window.setTimeout(() => {
            // A pointer resting on the list, or a thumb being dragged, keeps
            // it up -- both are read from refs so this timer never restarts.
            if (!hoveringRef.current) setVisible(false);
        }, FADE_AFTER_MS);
    }, []);

    useEffect(() => {
        const el = targetRef.current;
        if (!el) return;

        const onScroll = () => { measure(); wake(); };
        const onEnter = () => {
            // Chrome fires pointerenter again, with no pointerleave before it,
            // when the element under a resting pointer is replaced -- the
            // details panel swapping one file's thumbnail for the next. That
            // is not the pointer arriving, so it does not bring the thumb up.
            if (hoveringRef.current) return;
            hoveringRef.current = true; measure(); setVisible(true);
        };
        const onLeave = () => { hoveringRef.current = false; wake(); };
        const onMove = () => { if (hoveringRef.current) setVisible(true); };

        el.addEventListener('scroll', onScroll, { passive: true });
        el.addEventListener('pointerenter', onEnter);
        el.addEventListener('pointerleave', onLeave);
        el.addEventListener('pointermove', onMove, { passive: true });

        // The thumb's length depends on the content, which grows as pages
        // load and as rows are filtered. Watching the scroll element alone
        // misses that, so watch what is inside it too.
        const observer = new ResizeObserver(measure);
        observer.observe(el);
        for (const child of Array.from(el.children)) observer.observe(child);

        const mutations = new MutationObserver(measure);
        mutations.observe(el, { childList: true, subtree: true });

        window.addEventListener('resize', measure);
        // No explicit first measure: a ResizeObserver reports once when
        // observation starts, after layout and before the first paint.

        return () => {
            el.removeEventListener('scroll', onScroll);
            el.removeEventListener('pointerenter', onEnter);
            el.removeEventListener('pointerleave', onLeave);
            el.removeEventListener('pointermove', onMove);
            observer.disconnect();
            mutations.disconnect();
            window.removeEventListener('resize', measure);
            window.clearTimeout(fadeTimer.current);
        };
    }, [targetRef, measure, wake]);

    const onPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
        const el = targetRef.current;
        if (!el || !metrics) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        dragStart.current = { pointerY: event.clientY, scrollTop: el.scrollTop, metrics };
        hoveringRef.current = true;
        setDragging(true);
        setVisible(true);
    };

    const onPointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
        const el = targetRef.current;
        const start = dragStart.current;
        if (!dragging || !el || !start.metrics) return;
        const travel = start.metrics.trackHeight - start.metrics.height;
        if (travel <= 0) return;
        const ratio = (event.clientY - start.pointerY) / travel;
        // The reader's hand is on the thumb: a list that follows its bottom
        // lets go of it for this scroll.
        el.dispatchEvent(new Event(READER_SCROLL_EVENT));
        el.scrollTop = start.scrollTop + ratio * (el.scrollHeight - el.clientHeight);
    };

    const endDrag = (event: React.PointerEvent<HTMLDivElement>) => {
        if (!dragging) return;
        if (event.currentTarget.hasPointerCapture(event.pointerId)) {
            event.currentTarget.releasePointerCapture(event.pointerId);
        }
        setDragging(false);
        hoveringRef.current = false;
        wake();
    };

    const host = typeof document === 'undefined' ? null : document.getElementById('root');
    if (!metrics || !host) return null;

    return createPortal(
        <div
            className={`ui-oscroll-thumb${visible || dragging ? ' is-visible' : ''}${dragging ? ' is-dragging' : ''}${className ? ` ${className}` : ''}`}
            style={{ top: `${metrics.top}px`, left: `${metrics.left}px`, height: `${metrics.height}px` }}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={endDrag}
            onPointerCancel={endDrag}
            onPointerEnter={() => { hoveringRef.current = true; setVisible(true); }}
            onPointerLeave={() => { if (!dragging) { hoveringRef.current = false; wake(); } }}
        >
            <span className="ui-oscroll-thumb-bar" />
        </div>,
        host,
    );
};

export default OverlayScrollbar;
