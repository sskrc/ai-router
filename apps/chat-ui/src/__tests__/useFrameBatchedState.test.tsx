// @vitest-environment jsdom
import { act, useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useFrameBatchedState } from '../useFrameBatchedState';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('useFrameBatchedState', () => {
    let frames: Array<() => void>;
    beforeEach(() => {
        vi.useFakeTimers();
        frames = [];
        vi.stubGlobal('requestAnimationFrame', (callback: () => void) => frames.push(callback));
        vi.stubGlobal('cancelAnimationFrame', () => {});
    });
    afterEach(() => {
        vi.useRealTimers();
        vi.unstubAllGlobals();
    });

    const mount = () => {
        const seen = { renders: 0, value: [] as string[], update: (() => {}) as (next: string[] | ((previous: string[]) => string[])) => void };
        const Probe = () => {
            const [value, update] = useFrameBatchedState<string[]>([]);
            useEffect(() => {
                seen.renders += 1;
                seen.value = value;
                seen.update = update;
            });
            return null;
        };
        const root = createRoot(document.createElement('div'));
        act(() => root.render(<Probe />));
        return { seen, root };
    };

    it('applies the updates of a frame together, in order, in one render', () => {
        const { seen, root } = mount();
        const before = seen.renders;
        act(() => {
            for (let index = 0; index < 100; index += 1) seen.update((previous) => [...previous, String(index)]);
            seen.update((previous) => previous.slice(-2));
        });
        expect(seen.value).toEqual([]);
        expect(frames).toHaveLength(1);
        act(() => frames[0]());
        expect(seen.value).toEqual(['98', '99']);
        expect(seen.renders).toBe(before + 1);
        act(() => root.unmount());
    });

    it('still applies them when no frame comes (a hidden tab)', () => {
        const { seen, root } = mount();
        act(() => seen.update(['a']));
        act(() => { vi.advanceTimersByTime(100); });
        expect(seen.value).toEqual(['a']);
        act(() => root.unmount());
    });
});
