import { useCallback, useInsertionEffect, useRef } from 'react';

/**
 * A callback with a stable identity that always calls the latest closure.
 *
 * Used to keep memoized list rows from re-rendering: handlers passed down to
 * thousands of tiles must not change identity every time the parent's state
 * moves, but they still need to see current props.
 *
 * (The React `useEffectEvent` proposal, minus the compiler support.)
 */
export function useEventCallback<Args extends unknown[], Result>(
    fn: (...args: Args) => Result
): (...args: Args) => Result {
    const ref = useRef(fn);

    // Insertion effects run before layout effects, so the ref is current before
    // anything can read it during commit.
    useInsertionEffect(() => {
        ref.current = fn;
    }, [fn]);

    return useCallback((...args: Args) => ref.current(...args), []);
}

export default useEventCallback;
