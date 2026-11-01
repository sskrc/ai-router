import { useEffect, useMemo, useRef } from 'react';

/**
 * An AudioContext owned by one mounted component.
 *
 * `acquire()` creates it on first use; unmounting closes it (an open context
 * keeps an audio thread running, and a preview that is opened per file used to
 * leave one behind every time, PA-214) and aborts `signal()`, so an async
 * setup still running when the preview closes can stop at its next await
 * instead of building synthesizers and voicebanks for nobody.
 *
 * Under StrictMode the mount → unmount → mount cycle closes the first context;
 * the next `acquire()` makes a fresh one, so anything bound to a context must
 * be rebuilt per mount rather than kept in a ref across mounts.
 */
export interface OwnedAudioContext {
    /** The context, created on first call. null once the owner has unmounted. */
    acquire(): AudioContext | null;
    /** The context if one was created and the owner is still mounted. */
    current(): AudioContext | null;
    /** Aborted when the owner unmounts. */
    signal(): AbortSignal;
}

interface Owner {
    ctx: AudioContext | null;
    controller: AbortController;
}

const createContext = (): AudioContext => {
    const Ctor = window.AudioContext
        ?? (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    return new Ctor();
};

export function useOwnedAudioContext(): OwnedAudioContext {
    const owner = useRef<Owner | null>(null);

    // Declared before the caller's own effects, so it has run by the time
    // they acquire the context in the same commit.
    useEffect(() => {
        const state: Owner = { ctx: null, controller: new AbortController() };
        owner.current = state;
        return () => {
            state.controller.abort();
            const ctx = state.ctx;
            state.ctx = null;
            if (owner.current === state) owner.current = null;
            if (ctx && ctx.state !== 'closed') void ctx.close().catch(() => {});
        };
    }, []);

    return useMemo<OwnedAudioContext>(() => {
        const unmounted = new AbortController();
        unmounted.abort();
        return {
            acquire() {
                const state = owner.current;
                if (!state || state.controller.signal.aborted) return null;
                state.ctx ??= createContext();
                return state.ctx;
            },
            current() {
                return owner.current?.ctx ?? null;
            },
            signal() {
                return owner.current?.controller.signal ?? unmounted.signal;
            },
        };
    }, []);
}
