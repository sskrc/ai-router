import { useEffect, useState } from 'react';
import { COMPACT_CHROME } from '../theme/breakpoints';

/**
 * Whether the viewport wants the compact chrome.
 *
 * `useIsMobile` asks `window.innerWidth <= n` and cannot see a screen that is
 * wide but short. A phone on its side is 844x390: every width test says
 * "desktop" while the window is 390px tall, so the views that pick what to
 * draw from `useIsMobile()` kept drawing the desktop branch -- six tab labels
 * wrapping to two lines, a gallery sized for a large screen -- in a window
 * with 390px of height to spend.
 *
 * This subscribes to the same condition `index.css` uses as the prelude of
 * every compact-chrome block, so a component and the stylesheet cannot
 * disagree about which screens are compact.
 *
 * `useIsMobile` stays: `FileExplorer` passes it `BREAKPOINT.WIDE` to ask a
 * different question ("is there room for a sidebar beside the content"),
 * which is about width and only width.
 */
export const useIsCompact = (): boolean => {
    const [isCompact, setIsCompact] = useState<boolean>(() => (
        typeof window === 'undefined' ? false : window.matchMedia(COMPACT_CHROME).matches
    ));

    useEffect(() => {
        if (typeof window === 'undefined') return;

        const query = window.matchMedia(COMPACT_CHROME);
        const apply = () => setIsCompact(query.matches);

        apply();
        query.addEventListener('change', apply);
        return () => query.removeEventListener('change', apply);
    }, []);

    return isCompact;
};
