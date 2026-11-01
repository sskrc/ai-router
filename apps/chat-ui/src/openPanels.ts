import { useState } from 'react';

/** Which panels are open, by key: what `useOpenPanels` hands the lines and cards that fold. */
export interface OpenPanels {
    isOpen: (key: string) => boolean;
    toggle: (key: string) => void;
}

/** Which of a message's panels are open, by key; the toggle opens a closed one and closes an open one. */
export const useOpenPanels = (): OpenPanels => {
    const [open, setOpen] = useState<ReadonlySet<string>>(() => new Set());
    const toggle = (key: string) => setOpen((prev) => {
        const next = new Set(prev);
        if (!next.delete(key)) next.add(key);
        return next;
    });
    return { isOpen: (key: string) => open.has(key), toggle };
};
