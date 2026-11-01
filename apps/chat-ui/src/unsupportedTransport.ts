import { AudioPlayer, browserOpen } from '@rag-system/ui-kit/speech/audioPlayer';
import type { SpeechSource } from '@rag-system/ui-kit/speech/speechSource';
import { ChatTransportError, type ChatTransport } from './chatTransport';

const unsupported = (): never => {
    throw new ChatTransportError({ message: 'this app does not offer that to the chat' });
};
/** Where a picture of the chat's own would be served by an app that serves none: nowhere any URL is, so no picture is the chat's own (and the draw does not throw: ai-router-security-review-2026-11-01.md RS-24). */
const nowhere = (): string => 'data:,';
const refused = () => Promise.reject(new ChatTransportError({ message: 'this app does not offer that to the chat' }));

/**
 * Speech for an app that has none: the engine says it is not there, so the
 * chat offers no reading aloud and no spoken conversation.
 */
export const noSpeech: SpeechSource = {
    fetchEngine: () => Promise.resolve({ available: false, about: null, voices: [] }),
    player: new AudioPlayer({ synthesize: refused, open: browserOpen }),
};

/**
 * A `ChatTransport` whose every call refuses (a `ChatTransportError`), for an
 * app to start from: it gives the calls it supports (`overrides`) and the chat
 * gets a refusal, which it shows as a failure of that one action, for the
 * rest. A transport has more than 20 calls and an app that keeps its
 * conversations in one table and offers no uploads or recordings should not
 * have to write the others.
 */
export const unsupportedTransport = (overrides: Partial<ChatTransport> = {}): ChatTransport => ({
    listSessions: refused,
    createSession: refused,
    fetchSession: refused,
    fetchMessageDetails: refused,
    patchSession: refused,
    deleteSession: refused,
    searchSessions: refused,
    truncateSession: refused,
    startTurn: refused,
    followTurn: refused,
    stopTurn: refused,
    executeOperation: refused,
    attachmentUrl: nowhere,
    fileUrl: unsupported,
    readUrl: refused,
    saveAttachment: refused,
    deleteCameraWords: refused,
    uploadMedia: refused,
    uploadStatus: refused,
    transcribe: refused,
    fileRecord: refused,
    getPreferences: refused,
    setCustomInstructions: refused,
    fetchStatus: refused,
    speech: noSpeech,
    ...overrides,
});
