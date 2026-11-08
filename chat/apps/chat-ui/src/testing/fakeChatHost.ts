import type { ChatHost } from '../chatHost';
import { standaloneChatHost } from '../standaloneChatHost';

/** A host for tests: no user, and none of the app's pieces. Give what a test cares about. */
export const fakeChatHost = (overrides: Partial<ChatHost> = {}): ChatHost => ({
    ...standaloneChatHost,
    ...overrides,
});
