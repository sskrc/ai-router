import type { ChatHost } from './chatHost';

/**
 * What an app that says nothing of itself gets: nobody signed in, full access
 * allowed, no card kinds or tools of its own, and none of the app's pieces
 * (`ChatHost`: no viewer, picker, jobs …). `<ai-chat>` fills the `host` an app
 * gives it from this (`aiChatElement.tsx`), so a page with no React and no
 * files still holds a chat: the conversation, the composer, the cards, the
 * voice. What an app with files or jobs adds on top is its own, piece by piece
 * (`FilePreview`, `PlacePicker`, `FileThumbnail` … are React components, so an
 * app that draws them has React).
 *
 * No tools of its own (a call of a tool the chat does not know is drawn plainly).
 * No `simulationPage` (the chat does not offer to run a simulation, says so,
 * and shows the source) and no card kinds of its own (every card is drawn
 * generically).
 */
export const standaloneChatHost: ChatHost = {
    user: null,
    fullAccessEnabled: true,
    cardKinds: {},
    tools: {},
};
