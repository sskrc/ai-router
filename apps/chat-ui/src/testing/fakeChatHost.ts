import type { ChatHost } from '../chatHost';

/** A host for tests: no user, nothing followed, and stand-ins that draw nothing. Override what a test cares about. */
export const fakeChatHost = (overrides: Partial<ChatHost> = {}): ChatHost => ({
    user: null,
    fullAccessEnabled: true,
    jobs: { list: [], track: () => {}, look: () => Promise.reject(new Error('no server')) },
    FilePreview: () => null,
    ScoreViewer: () => null,
    PathPicker: () => null,
    PresentedFiles: () => null,
    PresentedThumbnailSync: () => null,
    BackLayer: ({ children }) => children(() => {}),
    openInExplorer: () => {},
    cardKinds: {},
    ...overrides,
});
