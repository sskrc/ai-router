import { useEffect, useRef, useState } from 'react';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';

/**
 * A line of text that goes away by itself `ms` after it was last shown.
 * Showing another restarts the clock; `clear` takes it down now. The timer
 * goes with the component.
 */
export const useTimedNotice = (ms: number) => {
    const [notice, setNotice] = useState<string | null>(null);
    const timerRef = useRef<number | null>(null);

    const stop = () => {
        if (timerRef.current !== null) window.clearTimeout(timerRef.current);
        timerRef.current = null;
    };

    useEffect(() => stop, []);

    const show = useEventCallback((text: string) => {
        stop();
        setNotice(text);
        timerRef.current = window.setTimeout(() => {
            timerRef.current = null;
            setNotice(null);
        }, ms);
    });

    const clear = useEventCallback(() => {
        stop();
        setNotice(null);
    });

    return { notice, show, clear };
};

export default useTimedNotice;
