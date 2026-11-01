import { CHAT_NARROWING, type Narrowing } from '@rag-system/ai-router-sdk';

/**
 * What the short token of each user keeps of the app's own token. The turns of this app run under it, and its
 * assistant uses only the app's tools (which run in this server), so it keeps the language model and little else:
 * none of the router's own tools or MCP servers (`CHAT_NARROWING`), a small room for files, and a rate of its own.
 * A real app writes what its assistant needs; `'inherit'` (the app's whole width) is for one that wants that.
 */
export const EXAMPLE_NARROWING: Narrowing = { ...CHAT_NARROWING, files_bytes: 256 * 1024, rate_per_minute: 60 };
