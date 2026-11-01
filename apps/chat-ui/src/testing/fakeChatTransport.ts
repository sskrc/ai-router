import type { ChatTransport } from '../chatTransport';
import { ChatTransportError } from '../chatTransport';

const noServer = () => Promise.reject(new ChatTransportError({ message: 'no server' }));

/**
 * A transport for tests: no server, so every call that would reach one
 * rejects, and URLs named the way RAG-System names them (a test that reads
 * one is reading what the chat is given). Override what a test cares about.
 */
export const fakeChatTransport = (overrides: Partial<ChatTransport> = {}): ChatTransport => ({
    listSessions: noServer,
    createSession: noServer,
    fetchSession: noServer,
    fetchMessageDetails: noServer,
    patchSession: noServer,
    deleteSession: noServer,
    searchSessions: noServer,
    truncateSession: noServer,
    startTurn: noServer,
    followTurn: noServer,
    stopTurn: noServer,
    reportActivity: noServer,
    executeOperation: noServer,
    attachmentUrl: (attachmentId) => `/api/fs/ai/chat/attachments/${attachmentId}`,
    fileUrl: (uuid) => `/api/fs/files/${uuid}`,
    readUrl: noServer,
    saveAttachment: noServer,
    deleteCameraWords: noServer,
    uploadMedia: noServer,
    uploadStatus: noServer,
    transcribe: noServer,
    fileRecord: noServer,
    getPreferences: noServer,
    setCustomInstructions: noServer,
    fetchStatus: noServer,
    speech: {
        fetchEngine: noServer,
        // The player is never asked by a test that does not override this.
        get player(): never {
            throw new Error('the fake transport has no speech player');
        },
    },
    ...overrides,
});
