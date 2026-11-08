/**
 * The chat choices the browser keeps: the model row a new conversation
 * starts on, the permission mode ("ask" or "full access") and whether the
 * model thinks ("off"; none saved is on) and how deeply, among the depths the
 * admin offered (none saved is the row's own), and the voice the spoken
 * conversation reads with (none saved is the first of the page's language).
 *
 * Kept per user (the app's id of them, `ChatHostUser.id`). They used to sit under one key for everyone who used this
 * browser, and a logout left them: on a family or shared computer the next
 * person's chat started in the previous one's full access, or on an outside
 * API row they had not picked (security-review-2026-10-07.md SC-70).
 */

import type { AlwaysAllowGrant } from './operationFollowUp';

export type ChatPreference = 'modelId' | 'permissionMode' | 'thinking' | 'thinkingLevel' | 'voice';

const key = (name: ChatPreference, userId: string) => `aiChat.${name}.${userId}`;

/** The user's (`userId`, the app's id of them) saved choice, or null (none saved, no user yet, blocked storage). */
export const readChatPreference = (name: ChatPreference, userId: string | null | undefined): string | null => {
    try {
        return userId == null ? null : window.localStorage.getItem(key(name, userId));
    } catch {
        return null;
    }
};

/** Save the user's choice; null forgets it. Without a user nothing is kept. */
export const writeChatPreference = (name: ChatPreference, userId: string | null | undefined, value: string | null): void => {
    if (userId == null) return;
    try {
        if (value) window.localStorage.setItem(key(name, userId), value);
        else window.localStorage.removeItem(key(name, userId));
    } catch {
        // Private windows and blocked storage: the choice just does not persist.
    }
};

/**
 * The "always allow" clicks, kept for the tab (`sessionStorage`), per user.
 * They lived in the page's memory, and a dropped connection that reloaded
 * the page (a phone putting the tab away and back) asked for every kind
 * again (chat-ui-feedback-2026-10-29.md U3a). Closing the tab still forgets
 * them, as it always did.
 */
const grantsKey = (userId: string) => `aiChat.alwaysAllow.${userId}`;

export const readAlwaysAllow = (userId: string | null | undefined): AlwaysAllowGrant[] => {
    if (userId == null) return [];
    try {
        const parsed: unknown = JSON.parse(window.sessionStorage.getItem(grantsKey(userId)) || '[]');
        if (!Array.isArray(parsed)) return [];
        return parsed.filter((item): item is AlwaysAllowGrant => (
            Boolean(item) && typeof item === 'object'
            && typeof (item as AlwaysAllowGrant).key === 'string' && (item as AlwaysAllowGrant).key !== ''
            && ((item as AlwaysAllowGrant).scope === null || typeof (item as AlwaysAllowGrant).scope === 'string')
        ));
    } catch {
        return [];
    }
};

export const writeAlwaysAllow = (userId: string | null | undefined, grants: readonly AlwaysAllowGrant[]): void => {
    if (userId == null) return;
    try {
        window.sessionStorage.setItem(grantsKey(userId), JSON.stringify(grants));
    } catch {
        // Blocked storage: the clicks last as long as the page.
    }
};
