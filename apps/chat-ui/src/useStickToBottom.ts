import type React from 'react';
import { useEffect, useRef } from 'react';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import { READER_SCROLL_EVENT } from '@rag-system/ui-kit/components/readerScroll';
import type { Message } from './chatTypes';

const NEAR_BOTTOM_PX = 96;
/** How long after a wheel turn or a key a scroll is still the reader's. */
const READER_MS = 600;
/** After a touch ends the list may still be flinging. */
const TOUCH_COAST_MS = 1500;

/** What a scroll event does to following the bottom. */
export type FollowChange = 'follow' | 'release' | 'keep';

/**
 * Whether a scroll event lets go of the bottom. Near the bottom, the list
 * follows it again. Away from it, only the reader moving the list up lets
 * go: a scroll that is not the reader's (rows off screen give up the height
 * they were drawn at, `content-visibility`, and the browser moves
 * `scrollTop` to match) does not, whichever way `scrollTop` went.
 */
export const followChange = (distanceFromBottom: number, top: number, lastTop: number, byReader: boolean): FollowChange => {
    if (distanceFromBottom < NEAR_BOTTOM_PX) return 'follow';
    return byReader && top < lastTop ? 'release' : 'keep';
};

/**
 * Keep a scrolling list at its bottom as messages grow, unless the reader
 * scrolled away from it. An empty list, or a last message that has just
 * started streaming (a message sent, a running turn joined), follows the
 * bottom again. The bottom is followed when the rows change height too (a
 * row drawn for real after a guess, an image that arrives), not only when a
 * message changes. Returns the list's scroll and key handlers, and `release`.
 *
 * The reader is told by what they did: a wheel turned up, a finger moved
 * down, a key that scrolls up (`onKeyDown`), the scrollbar's thumb dragged
 * (`READER_SCROLL_EVENT`). The size of the content going the other way is
 * not them (chat-stop-and-follow-2026-10-30.md CF1).
 */
export const useStickToBottom = (scrollRef: React.RefObject<HTMLDivElement | null>, messages: Message[]) => {
    const stickRef = useRef(true);
    const lastStreamingRef = useRef(false);
    const lastTopRef = useRef(0);
    // Until when a scroll is the reader's (a finger on the list: forever).
    const readerUntilRef = useRef(0);
    const touchingRef = useRef(false);
    const touchYRef = useRef(0);

    const onScroll = useEventCallback(() => {
        const element = scrollRef.current;
        if (!element) return;
        const top = element.scrollTop;
        const byReader = touchingRef.current || performance.now() < readerUntilRef.current;
        const change = followChange(element.scrollHeight - top - element.clientHeight, top, lastTopRef.current, byReader);
        if (change === 'follow') stickRef.current = true;
        else if (change === 'release') stickRef.current = false;
        lastTopRef.current = top;
    });

    // The reader is reading above the bottom for another reason than a
    // gesture on the list (the button that reads the page above, say).
    const release = useEventCallback(() => {
        stickRef.current = false;
    });

    // A key that scrolls the list up: the list takes the focus when the
    // reader clicks in it (`tabIndex={-1}`), and the key reaches it there.
    const onKeyDown = useEventCallback((event: React.KeyboardEvent) => {
        if (event.key === 'ArrowUp' || event.key === 'PageUp' || event.key === 'Home' || (event.key === ' ' && event.shiftKey)) {
            readerUntilRef.current = performance.now() + READER_MS;
        }
    });

    // What else the reader does to the list. Passive: none of it is held back.
    useEffect(() => {
        const element = scrollRef.current;
        if (!element) return undefined;
        const byReaderFor = (ms: number) => { readerUntilRef.current = performance.now() + ms; };
        const onWheel = (event: WheelEvent) => { if (event.deltaY < 0) byReaderFor(READER_MS); };
        const onTouchStart = (event: TouchEvent) => {
            touchingRef.current = true;
            touchYRef.current = event.touches[0]?.clientY ?? 0;
        };
        const onTouchMove = (event: TouchEvent) => {
            const y = event.touches[0]?.clientY ?? touchYRef.current;
            // A finger moving down takes the list up.
            if (y > touchYRef.current) byReaderFor(TOUCH_COAST_MS);
            touchYRef.current = y;
        };
        const onTouchEnd = () => {
            touchingRef.current = false;
        };
        const onReaderScroll = () => byReaderFor(READER_MS);
        element.addEventListener('wheel', onWheel, { passive: true });
        element.addEventListener('touchstart', onTouchStart, { passive: true });
        element.addEventListener('touchmove', onTouchMove, { passive: true });
        element.addEventListener('touchend', onTouchEnd, { passive: true });
        element.addEventListener('touchcancel', onTouchEnd, { passive: true });
        element.addEventListener(READER_SCROLL_EVENT, onReaderScroll);
        return () => {
            element.removeEventListener('wheel', onWheel);
            element.removeEventListener('touchstart', onTouchStart);
            element.removeEventListener('touchmove', onTouchMove);
            element.removeEventListener('touchend', onTouchEnd);
            element.removeEventListener('touchcancel', onTouchEnd);
            element.removeEventListener(READER_SCROLL_EVENT, onReaderScroll);
        };
    }, [scrollRef]);

    // The rows change height after the messages did (a row that was a guess
    // is drawn, an image arrives): a list that follows its bottom stays on it.
    useEffect(() => {
        const element = scrollRef.current;
        if (!element) return undefined;
        let frame = 0;
        const follow = () => {
            if (!stickRef.current || frame) return;
            frame = window.requestAnimationFrame(() => {
                frame = 0;
                if (stickRef.current) element.scrollTop = element.scrollHeight;
            });
        };
        const observer = new ResizeObserver(follow);
        const watch = (node: Element) => observer.observe(node);
        watch(element);
        Array.from(element.children).forEach(watch);
        const rows = new MutationObserver((records) => {
            records.forEach((record) => record.addedNodes.forEach((node) => { if (node instanceof Element) watch(node); }));
            follow();
        });
        rows.observe(element, { childList: true });
        return () => {
            window.cancelAnimationFrame(frame);
            observer.disconnect();
            rows.disconnect();
        };
    }, [scrollRef]);

    useEffect(() => {
        const last = messages.length > 0 ? messages[messages.length - 1] : undefined;
        const streaming = Boolean(last?.isStreaming);
        if (messages.length === 0 || (streaming && !lastStreamingRef.current)) stickRef.current = true;
        lastStreamingRef.current = streaming;
        if (!stickRef.current) return undefined;
        const frame = window.requestAnimationFrame(() => {
            const element = scrollRef.current;
            if (element) element.scrollTop = element.scrollHeight;
        });
        return () => window.cancelAnimationFrame(frame);
    }, [messages, scrollRef]);

    return { onScroll, onKeyDown, release };
};
