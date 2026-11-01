/**
 * The simulations whose code the reader was shown and then ran, kept for the tab (`sessionStorage`). A
 * simulation the reader has not run is shown with its code open and a word of what it is, so that the
 * first run is of code that was in front of them; one they have run is not shown that way again, in
 * that tab. It is not "always allow" (`chatPreferences.ts`): that is the user's answer to a card of a
 * tool, kept by the tool's key; this is only that the reader has seen this code, and it runs nothing by
 * itself (ai-router-security-review-2026-11-01.md RS-28).
 */
const KEY = 'aiChat.simulationsRun';
const MAX_KEPT = 200;

const read = (): string[] => {
    try {
        const parsed: unknown = JSON.parse(window.sessionStorage.getItem(KEY) || '[]');
        return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === 'string') : [];
    } catch {
        return [];
    }
};

export const wasRun = (id: string): boolean => read().includes(id);

export const markRun = (id: string): void => {
    try {
        const kept = read().filter((held) => held !== id);
        kept.push(id);
        window.sessionStorage.setItem(KEY, JSON.stringify(kept.slice(-MAX_KEPT)));
    } catch {
        // No storage (a private window, blocked site data): the code is shown again next time.
    }
};
