import { CHAT_NARROWING, type Narrowing } from '@sskrc/chat-sdk';

/**
 * What the short token of each user keeps of the app's own token. The turns of this app run under it, and its
 * assistant uses only the app's tools (which run in this server), so it keeps the models and little else:
 * `CHAT_NARROWING` (the app's connections, none of the chat's own tools or MCP servers, no skipping of
 * confirmation) and a small room for files. Its turns are counted among the app's token's (its rate and how many
 * run at once). A real app writes what its assistant needs; `'inherit'` (the app's whole width) is for one that
 * wants that.
 */
export const EXAMPLE_NARROWING: Narrowing = { ...CHAT_NARROWING, files_bytes: 256 * 1024 };
