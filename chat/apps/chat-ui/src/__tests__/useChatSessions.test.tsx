// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { ChatSessionSummary } from '../chatSessionsApi';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import { WithChatHost } from '../testing/WithChatHost';
import { useChatSessions, type UseChatSessions } from '../useChatSessions';

// The chat opens on a new conversation, which it asks the server for once it
// has the list; the list is drawn first. What the user does while the new one
// is made (picks one from the list, or sends a message, which makes one) is
// not taken back when it arrives (chat-product-split-g9-2026-11-08.md: the
// example's check lost a message and a pick to it when the server was slow).

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const summary = (id: string, messageCount: number): ChatSessionSummary => ({
    id, title: id, title_overridden: false, model_id: null, pinned: false, last_prompt_tokens: null, last_context_length: null,
    created_at: 1, updated_at: 1, message_count: messageCount, preview: null,
});

/** A server whose new conversations come when the test says. */
const slowServer = (listed: ChatSessionSummary[]) => {
    const asked: Array<(made: ChatSessionSummary) => void> = [];
    let made = 0;
    const transport = fakeChatTransport({
        listSessions: async () => listed,
        createSession: () => new Promise<ChatSessionSummary>((resolve) => {
            made += 1;
            asked.push(resolve);
        }),
    });
    return { transport, made: () => made, answer: (id: string) => asked.shift()?.(summary(id, 0)) };
};

let host: HTMLDivElement;
let root: Root;
let sessions: UseChatSessions;

const Probe = ({ out }: { out: (value: UseChatSessions) => void }) => {
    out(useChatSessions(true));
    return null;
};

beforeEach(() => {
    host = document.createElement('div');
    root = createRoot(host);
});

afterEach(() => {
    act(() => root.unmount());
});

const flush = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)); });

const mount = async (server: ReturnType<typeof slowServer>) => {
    await act(async () => root.render(<WithChatHost transport={server.transport}><Probe out={(value) => { sessions = value; }} /></WithChatHost>));
    await flush();
};

describe('the first conversation the chat opens', () => {
    it('is the new one when the user does nothing meanwhile', async () => {
        const server = slowServer([summary('old', 3)]);
        await mount(server);
        expect(sessions.sessions.map((session) => session.id)).toEqual(['old']);
        expect(sessions.activeId).toBeNull();
        await act(async () => server.answer('new'));
        await flush();
        expect(sessions.activeId).toBe('new');
        expect(sessions.sessions.map((session) => session.id)).toEqual(['new', 'old']);
        expect(sessions.ready).toBe(true);
    });

    it('does not take back a conversation the user picked from the list while it was made', async () => {
        const server = slowServer([summary('old', 3)]);
        await mount(server);
        act(() => sessions.select('old'));
        await act(async () => server.answer('new'));
        await flush();
        expect(sessions.activeId).toBe('old');
        // The new one is in the list all the same, to be picked or swept.
        expect(sessions.sessions.map((session) => session.id)).toEqual(['new', 'old']);
    });

    it('is the one a message sent while it was made goes to, and only one is made', async () => {
        const server = slowServer([summary('old', 3)]);
        await mount(server);
        let sentTo: Promise<string | null> = Promise.resolve(null);
        // What the thread does with a message when no conversation is open.
        act(() => { sentTo = sessions.startNew(); });
        await act(async () => server.answer('new'));
        await flush();
        expect(await sentTo).toBe('new');
        expect(server.made()).toBe(1);
        expect(sessions.activeId).toBe('new');
    });

    it('is the one the user started last when they start one and then pick another', async () => {
        const server = slowServer([summary('old', 3)]);
        await mount(server);
        act(() => { void sessions.startNew(); });
        act(() => sessions.select('old'));
        await act(async () => server.answer('new'));
        await flush();
        expect(sessions.activeId).toBe('old');
    });

    it('reuses an empty one, and makes none', async () => {
        const server = slowServer([summary('empty', 0), summary('old', 3)]);
        await mount(server);
        expect(sessions.activeId).toBe('empty');
        expect(server.made()).toBe(0);
    });
});
