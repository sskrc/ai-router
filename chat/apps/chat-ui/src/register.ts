import { defineAiChatElement } from './aiChatElement';

// For a page that only wants the tag: `import '@sskrc/chat-ui/register'`,
// then `<ai-chat>`. An app that picks the name, or the moment, imports
// `defineAiChatElement` from `@sskrc/chat-ui/element` instead.
defineAiChatElement();
