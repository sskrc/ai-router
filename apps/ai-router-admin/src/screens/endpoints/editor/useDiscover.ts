import { useCallback, useRef, useState } from 'react';
import { AdminApiError } from '../../../api/client';
import type { AdminApi } from '../../../api/client';
import type { DiscoverAnswer, DiscoverRequest } from '../../../api/types';

/** Where a fetch of a server's model list stands. */
export type DiscoverState =
    | { phase: 'idle' }
    | { phase: 'loading' }
    | { phase: 'done'; answer: DiscoverAnswer }
    | { phase: 'failed'; error: AdminApiError };

/**
 * The fetch of a server's model list (`POST /admin/models/discover`), asked on a press and not by itself: it
 * reaches out to the address typed, up to half a minute. An answer that arrives after a newer press, or after
 * `reset`, is dropped.
 */
export function useDiscover(api: AdminApi): { state: DiscoverState; run: (request: DiscoverRequest) => void; reset: () => void } {
    const [state, setState] = useState<DiscoverState>({ phase: 'idle' });
    const latest = useRef(0);
    const run = useCallback((request: DiscoverRequest) => {
        const mine = ++latest.current;
        setState({ phase: 'loading' });
        api.discoverModels(request).then(
            (answer) => { if (mine === latest.current) setState({ phase: 'done', answer }); },
            (error: unknown) => { if (mine === latest.current) setState({ phase: 'failed', error: error instanceof AdminApiError ? error : new AdminApiError(0, 'unreachable') }); },
        );
    }, [api]);
    const reset = useCallback(() => { latest.current++; setState({ phase: 'idle' }); }, []);
    return { state, run, reset };
}
