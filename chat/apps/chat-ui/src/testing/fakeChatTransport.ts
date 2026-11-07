import { ChatTransportError, type ChatTransport } from '../chatTransport';
import { unsupportedTransport } from '../unsupportedTransport';

/**
 * A transport for tests: no server, so every call that would reach one
 * rejects, and URLs of a made-up app (`/api/app/…`: the chat knows no app's
 * own paths, a test that reads one is reading what the chat is given).
 * Override what a test cares about.
 */
export const fakeChatTransport = (overrides: Partial<ChatTransport> = {}): ChatTransport => unsupportedTransport({
    attachmentUrl: (attachmentId) => `/api/app/chat/attachments/${attachmentId}`,
    fileUrl: (uuid) => `/api/app/files/${uuid}`,
    speech: {
        fetchEngine: () => Promise.reject(new ChatTransportError({ message: 'no server' })),
        // The player is never asked by a test that does not override this.
        get player(): never {
            throw new Error('the fake transport has no speech player');
        },
    },
    ...overrides,
});
