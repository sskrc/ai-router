import { defineAiChatElement } from './aiChatElement';

// For a page that only wants the tag: `import '@rag-system/chat-ui/register'`,
// then `<ai-chat>`. An app that picks the name, or the moment, imports
// `defineAiChatElement` from `@rag-system/chat-ui/element` instead.
defineAiChatElement();
