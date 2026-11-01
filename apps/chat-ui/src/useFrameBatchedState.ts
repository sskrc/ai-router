import { useEffect, useRef, useState } from 'react';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';

type Update<T> = T | ((previous: T) => T);

/** How long a queued update waits when no frame comes (a hidden tab draws none). */
const HIDDEN_FLUSH_MS = 100;

/**
 * A state whose updates are applied together, once per frame.
 *
 * A chat turn streams an event per token and per thinking chunk. Setting the
 * thread on each one copied it and drew the answer again, and 3,000 chunks
 * of thinking held a phone's main thread for 4 seconds
 * (chat-history-light-2026-10-23.md). The updates here wait in order and go
 * in as one `setState` on the next animation frame, or after
 * HIDDEN_FLUSH_MS when the tab is hidden and frames stop. Each update sees
 * the result of the ones queued before it, as with `setState`.
 */
export const useFrameBatchedState = <T,>(initial: T | (() => T)) => {
    const [state, setState] = useState(initial);
    const queue = useRef<Array<Update<T>>>([]);
    const scheduled = useRef<{ frame: number; timer: number } | null>(null);

    const flush = useEventCallback(() => {
        if (scheduled.current) {
            window.cancelAnimationFrame(scheduled.current.frame);
            window.clearTimeout(scheduled.current.timer);
            scheduled.current = null;
        }
        const updates = queue.current;
        if (updates.length === 0) return;
        queue.current = [];
        setState((previous) => updates.reduce<T>(
            (value, update) => (typeof update === 'function' ? (update as (previous: T) => T)(value) : update),
            previous,
        ));
    });

    const update = useEventCallback((next: Update<T>) => {
        queue.current.push(next);
        if (scheduled.current) return;
        scheduled.current = {
            frame: window.requestAnimationFrame(flush),
            timer: window.setTimeout(flush, HIDDEN_FLUSH_MS),
        };
    });

    useEffect(() => () => {
        if (!scheduled.current) return;
        window.cancelAnimationFrame(scheduled.current.frame);
        window.clearTimeout(scheduled.current.timer);
    }, []);

    return [state, update] as const;
};

export default useFrameBatchedState;
