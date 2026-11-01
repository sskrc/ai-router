import type { ChatHost } from '../chatHost';
import { standaloneChatHost } from '../standaloneChatHost';

/** A host for tests: no user, nothing followed, and stand-ins that draw nothing. Override what a test cares about. */
export const fakeChatHost = (overrides: Partial<ChatHost> = {}): ChatHost => ({
    ...standaloneChatHost,
    // A job's record is read from a server, and a test has none.
    jobs: { ...standaloneChatHost.jobs, look: () => Promise.reject(new Error('no server')) },
    ...overrides,
});
