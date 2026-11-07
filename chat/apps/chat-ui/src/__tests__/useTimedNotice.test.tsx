// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import useTimedNotice from '../useTimedNotice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
let notice: ReturnType<typeof useTimedNotice>;

const Probe = ({ out }: { out: (value: ReturnType<typeof useTimedNotice>) => void }) => {
    const value = useTimedNotice(1000);
    out(value);
    return <span>{value.notice ?? ''}</span>;
};

beforeEach(() => {
    vi.useFakeTimers();
    host = document.createElement('div');
    root = createRoot(host);
    act(() => root.render(<Probe out={(value) => { notice = value; }} />));
});

afterEach(() => {
    act(() => root.unmount());
    vi.useRealTimers();
});

describe('useTimedNotice', () => {
    it('goes away by itself, and showing another restarts the clock', () => {
        act(() => notice.show('first'));
        expect(host.textContent).toBe('first');
        act(() => { vi.advanceTimersByTime(800); });
        act(() => notice.show('second'));
        act(() => { vi.advanceTimersByTime(800); });
        expect(host.textContent).toBe('second');
        act(() => { vi.advanceTimersByTime(300); });
        expect(host.textContent).toBe('');
    });

    it('clears now, and a cleared notice does not come back', () => {
        act(() => notice.show('shown'));
        act(() => notice.clear());
        expect(host.textContent).toBe('');
        act(() => { vi.advanceTimersByTime(2000); });
        expect(host.textContent).toBe('');
    });

    it('keeps the same functions across renders', () => {
        const { show, clear } = notice;
        act(() => notice.show('x'));
        expect(notice.show).toBe(show);
        expect(notice.clear).toBe(clear);
    });
});
