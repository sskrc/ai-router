// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from 'vitest';
import { readChatPreference, writeChatPreference } from '../chatPreferences';

// security-review-2026-10-07.md SC-70: the chat's model and permission mode
// are kept per user, so one person's choice never reaches the next.

describe('chat preferences', () => {
    beforeEach(() => window.localStorage.clear());

    it('are kept per user', () => {
        writeChatPreference('permissionMode', 'user-1', 'full');
        writeChatPreference('modelId', 'user-1', 'remote-row');
        writeChatPreference('thinking', 'user-1', 'off');
        expect(readChatPreference('thinking', 'user-1')).toBe('off');
        expect(readChatPreference('thinking', 'user-2')).toBeNull();
        expect(readChatPreference('permissionMode', 'user-1')).toBe('full');
        expect(readChatPreference('permissionMode', 'user-2')).toBeNull();
        expect(readChatPreference('modelId', 'user-2')).toBeNull();
        writeChatPreference('modelId', 'user-1', null);
        expect(readChatPreference('modelId', 'user-1')).toBeNull();
    });

    it('read no key that is not the user\'s own', () => {
        window.localStorage.setItem('aiChat.permissionMode', 'full');
        window.localStorage.setItem('aiChat.modelId', 'remote-row');
        expect(readChatPreference('permissionMode', 'user-2')).toBeNull();
        expect(readChatPreference('modelId', 'user-2')).toBeNull();
    });

    it('keep nothing before the user is known', () => {
        writeChatPreference('permissionMode', undefined, 'full');
        expect(window.localStorage.length).toBe(0);
        expect(readChatPreference('permissionMode', undefined)).toBeNull();
    });
});
