// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from 'vitest';
import { readChatPreference, writeChatPreference } from '../chatPreferences';

// security-review-2026-10-07.md SC-70: the chat's model and permission mode
// are kept per user, so one person's choice never reaches the next.

describe('chat preferences', () => {
    beforeEach(() => window.localStorage.clear());

    it('are kept per user', () => {
        writeChatPreference('permissionMode', 1000, 'full');
        writeChatPreference('modelId', 1000, 'remote-row');
        writeChatPreference('thinking', 1000, 'off');
        expect(readChatPreference('thinking', 1000)).toBe('off');
        expect(readChatPreference('thinking', 2000)).toBeNull();
        expect(readChatPreference('permissionMode', 1000)).toBe('full');
        expect(readChatPreference('permissionMode', 2000)).toBeNull();
        expect(readChatPreference('modelId', 2000)).toBeNull();
        writeChatPreference('modelId', 1000, null);
        expect(readChatPreference('modelId', 1000)).toBeNull();
    });

    it('read no key that is not the user\'s own', () => {
        window.localStorage.setItem('aiChat.permissionMode', 'full');
        window.localStorage.setItem('aiChat.modelId', 'remote-row');
        expect(readChatPreference('permissionMode', 2000)).toBeNull();
        expect(readChatPreference('modelId', 2000)).toBeNull();
    });

    it('keep nothing before the user is known', () => {
        writeChatPreference('permissionMode', undefined, 'full');
        expect(window.localStorage.length).toBe(0);
        expect(readChatPreference('permissionMode', undefined)).toBeNull();
    });
});
