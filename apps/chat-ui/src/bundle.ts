// The entry of the one-file build for a page with no bundler (`pnpm build:bundle`,
// `vite.bundle.config.ts`): `<script type="module" src="ai-chat.bundle.js">` and
// `<link rel="stylesheet" href="ai-chat.bundle.css">` are the whole install.
//
// Importing it registers `<ai-chat>`. React, the kit and the types are inside.
// What the page's own script needs to give the element is exported from here
// (a page cannot reach the package's other modules: there is no resolver to
// read `@rag-system/chat-ui/...` with).
import './register';

export { defineAiChatElement } from './aiChatElement';
export { ChatTransportError } from './chatTransport';
export type { ChatTransport, ChatTurnRequest } from './chatTransport';
export { noSpeech, unsupportedTransport } from './unsupportedTransport';
