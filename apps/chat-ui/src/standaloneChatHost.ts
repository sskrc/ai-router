import type { ChatHost } from './chatHost';

/**
 * What an app that gives the chat no pieces of its own gets: nobody signed in,
 * nothing followed, and stand-ins that draw nothing. `<ai-chat>` fills the
 * `host` an app gives it from this (`aiChatElement.tsx`), so a page with no
 * React and no file viewer still holds a chat: the conversation, the composer,
 * the cards, the voice. What an app with files or jobs adds on top is its own,
 * piece by piece (`host`: `FilePreview`, `PathPicker`, `PresentedFiles` … are
 * React components, so an app that draws them has React).
 *
 * No tools of its own (a call of a tool the chat does not know is drawn plainly).
 * No `simulationPage` (the chat does not offer to run a simulation, says so,
 * and shows the source) and no card kinds of its own (every card is drawn
 * generically).
 */
export const standaloneChatHost: ChatHost = {
    user: null,
    fullAccessEnabled: true,
    // The chat starts no job; one it learned of that the app does not follow is one the server has no record of.
    jobs: { list: [], track: () => {}, look: () => Promise.resolve('gone') },
    FilePreview: () => null,
    PathPicker: () => null,
    ScoreViewer: () => null,
    PresentedFiles: () => null,
    PresentedThumbnailSync: () => null,
    BackLayer: ({ children }) => children(() => {}),
    openInExplorer: () => {},
    cardKinds: {},
    tools: {},
};
