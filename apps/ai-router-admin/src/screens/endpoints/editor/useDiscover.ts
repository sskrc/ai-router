import { useCallback, useRef, useState } from 'react';
import { AdminApiError } from '../../../api/client';
import type { AdminApi } from '../../../api/client';
import type { DiscoverAnswer, DiscoverRequest } from '../../../api/types';

/** Where a question to a server stands; `for` is the request it was asked with (`askKey`). */
export type AskState<A> =
    | { phase: 'idle' }
    | { phase: 'loading'; for: string }
    | { phase: 'done'; for: string; answer: A }
    | { phase: 'failed'; for: string; error: AdminApiError };

/** Where a fetch of a server's model list stands. */
export type DiscoverState = AskState<DiscoverAnswer>;

/** The request a question was asked with, as `AskState.for` holds it: the same text for the same request. */
export const askKey = (request: unknown): string => JSON.stringify(request);

/**
 * A question to a server through the router, asked on a press and not by itself: it reaches out to the address
 * typed, up to half a minute. An answer that arrives after a newer press, or after `reset`, is dropped.
 */
export function useAsk<R, A>(ask: (request: R) => Promise<A>): { state: AskState<A>; run: (request: R) => void; reset: () => void } {
    const [state, setState] = useState<AskState<A>>({ phase: 'idle' });
    const latest = useRef(0);
    const run = useCallback((request: R) => {
        const mine = ++latest.current;
        const key = askKey(request);
        setState({ phase: 'loading', for: key });
        ask(request).then(
            (answer) => { if (mine === latest.current) setState({ phase: 'done', for: key, answer }); },
            (error: unknown) => { if (mine === latest.current) setState({ phase: 'failed', for: key, error: error instanceof AdminApiError ? error : new AdminApiError(0, 'unreachable') }); },
        );
    }, [ask]);
    const reset = useCallback(() => { latest.current++; setState({ phase: 'idle' }); }, []);
    return { state, run, reset };
}

/** The fetch of a server's model list (`POST /admin/models/discover`). */
export function useDiscover(api: AdminApi): { state: DiscoverState; run: (request: DiscoverRequest) => void; reset: () => void } {
    return useAsk(useCallback((request: DiscoverRequest) => api.discoverModels(request), [api]));
}
