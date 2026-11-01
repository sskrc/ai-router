/**
 * The address of a link the chat draws from what a search or a tool returned: only
 * `http:` and `https:` (and nothing for anything else). React 19 turns a `javascript:`
 * link into an error that is thrown when it is clicked, but that is its own
 * precaution and not the chat's: a link of this kind is a link the reader can follow
 * with a click, so what is allowed is said here (ai-router-security-review-2026-11-01.md U-3).
 */
export const safeLink = (address: string | null | undefined): string | undefined => {
    if (!address) return undefined;
    try {
        const url = new URL(address.trim());
        return url.protocol === 'https:' || url.protocol === 'http:' ? url.href : undefined;
    } catch {
        return undefined;
    }
};
