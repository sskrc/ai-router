// @vitest-environment jsdom
import { StrictMode, act, useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useOwnedAudioContext, type OwnedAudioContext } from '../useOwnedAudioContext';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

class FakeAudioContext {
    static made: FakeAudioContext[] = [];
    state: 'running' | 'closed' = 'running';
    constructor() { FakeAudioContext.made.push(this); }
    close() { this.state = 'closed'; return Promise.resolve(); }
}

/** Renders a component that acquires the context in its own effect, like VocaloidPreview. */
const mount = (strict: boolean) => {
    const seen: { audio: OwnedAudioContext | null; acquired: (AudioContext | null)[]; signals: AbortSignal[] } = { audio: null, acquired: [], signals: [] };
    const Probe = () => {
        const audio = useOwnedAudioContext();
        useEffect(() => {
            seen.audio = audio;
            seen.acquired.push(audio.acquire());
            seen.signals.push(audio.signal());
        }, [audio]);
        return null;
    };
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => root.render(strict ? <StrictMode><Probe /></StrictMode> : <Probe />));
    return { seen, unmount: () => act(() => root.unmount()) };
};

beforeEach(() => {
    FakeAudioContext.made = [];
    vi.stubGlobal('AudioContext', FakeAudioContext);
});

afterEach(() => {
    vi.unstubAllGlobals();
});

describe('useOwnedAudioContext (PA-214)', () => {
    it('creates one context, closes it and aborts the signal on unmount', () => {
        const { seen, unmount } = mount(false);
        expect(FakeAudioContext.made).toHaveLength(1);
        expect(seen.audio!.acquire()).toBe(seen.acquired[0]);
        expect(seen.signals[0].aborted).toBe(false);
        unmount();
        expect(FakeAudioContext.made[0].state).toBe('closed');
        expect(seen.signals[0].aborted).toBe(true);
        // A setup that resumes after the unmount gets nothing to build on.
        expect(seen.audio!.acquire()).toBeNull();
        expect(seen.audio!.current()).toBeNull();
        expect(seen.audio!.signal().aborted).toBe(true);
    });

    it('gives the StrictMode remount a fresh context and closes the first', () => {
        const { seen, unmount } = mount(true);
        expect(seen.acquired).toHaveLength(2);
        expect(seen.acquired[0]).not.toBe(seen.acquired[1]);
        expect(FakeAudioContext.made.map(c => c.state)).toEqual(['closed', 'running']);
        expect(seen.signals[0].aborted).toBe(true);
        expect(seen.signals[1].aborted).toBe(false);
        unmount();
        expect(FakeAudioContext.made.map(c => c.state)).toEqual(['closed', 'closed']);
    });

    it('does not create a context nobody asked for', () => {
        const Idle = () => { useOwnedAudioContext(); return null; };
        const root = createRoot(document.createElement('div'));
        act(() => root.render(<Idle />));
        act(() => root.unmount());
        expect(FakeAudioContext.made).toHaveLength(0);
    });
});
