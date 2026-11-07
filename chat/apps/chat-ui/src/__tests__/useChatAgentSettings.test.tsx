// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { useChatAgentSettings } from '../useChatAgentSettings';
import { fakeChatHost } from '../testing/fakeChatHost';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import { WithChatHost } from '../testing/WithChatHost';

// What the transport's `fetchStatus` is asked, and what it answers (`{ data }`: the status).
const get = vi.fn();
const TRANSPORT = fakeChatTransport({ fetchStatus: async (options) => (await get(options)).data });

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Settings = ReturnType<typeof useChatAgentSettings>;
const row = (id: string, chatDefault = false, thinking: string | null = null) => ({ id, label: id, provider: 'ollama', model: id, chat_default: chatDefault, thinking });
const status = { data: { models: { chat: { provider: 'ollama', model: 'a', available: [row('a', true), row('b')] } } } };
const levelStatus = { data: { models: { chat: { provider: 'ollama', model: 'a', available: [
    { ...row('a', true, 'toggle'), thinking_levels: ['low', 'medium', 'high'], thinking_level: 'medium' },
    { ...row('b', false, 'always'), thinking_levels: ['medium'] },
    row('c', false, 'toggle'),
] } } } };
const thinkingStatus = { data: { models: { chat: { provider: 'ollama', model: 'a', available: [row('a', true, 'toggle'), row('b', false, 'always')] } } } };

let host: HTMLElement;
let root: Root;
let settings: Settings;

const HOST = fakeChatHost({ user: { uid: 1000, is_admin: false } });

const Reader = ({ sessionId, out }: { sessionId: string | null; out: (value: Settings) => void }) => {
    out(useChatAgentSettings(sessionId, async () => undefined));
    return null;
};

const Probe = ({ out }: { out: (value: Settings) => void }) => (
    <WithChatHost host={HOST} transport={TRANSPORT}><Reader sessionId={null} out={out} /></WithChatHost>
);

const ProbeIn = ({ sessionId, out }: { sessionId: string; out: (value: Settings) => void }) => (
    <WithChatHost host={HOST} transport={TRANSPORT}><Reader sessionId={sessionId} out={out} /></WithChatHost>
);

beforeEach(() => {
    window.localStorage.clear();
    window.sessionStorage.clear();
    vi.useFakeTimers();
    get.mockReset();
    host = document.createElement('div');
    root = createRoot(host);
});

afterEach(() => {
    act(() => root.unmount());
    vi.useRealTimers();
});

describe('useChatAgentSettings', () => {
    it('reads the rows the table has', async () => {
        get.mockResolvedValue(status);
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        expect(get).toHaveBeenCalledWith({ timeoutMs: 3000 });
        expect(settings.models.map((model) => model.id)).toEqual(['a', 'b']);
        expect(settings.activeModel?.id).toBe('a');
    });

    // ai-feature-availability-2026-10-27.md: a row whose server goes down
    // leaves the list; the request goes on the row the menu shows, and the
    // pick comes back with its server.
    it('sends the row the menu shows when the one picked is not listed', async () => {
        get.mockResolvedValue(status);
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        act(() => settings.selectModel('b'));
        expect(settings.current().modelId).toBe('b');
        get.mockResolvedValue({ data: { models: { chat: { provider: 'ollama', model: 'a', available: [row('a', true)] } } } });
        await act(async () => { await vi.advanceTimersByTimeAsync(30_000); });
        expect(settings.activeModel?.id).toBe('a');
        expect(settings.current().modelId).toBe('a');
        get.mockResolvedValue(status);
        await act(async () => { await vi.advanceTimersByTimeAsync(30_000); });
        expect(settings.current().modelId).toBe('b');
    });

    it('keeps the rows it read when a later read fails', async () => {
        get.mockResolvedValueOnce(status).mockRejectedValue(new Error('timeout of 3000ms exceeded'));
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        await act(async () => { await vi.advanceTimersByTimeAsync(30_000); });
        expect(get).toHaveBeenCalledTimes(2);
        expect(settings.models.map((model) => model.id)).toEqual(['a', 'b']);
    });

    // chat-features-2026-10-22.md T 5: "off" is a step on a row that can be
    // switched, is kept per user, and rides in every request.
    it('offers "off" on a toggle row only, and sends the switch only there', async () => {
        get.mockResolvedValue(thinkingStatus);
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        expect(settings.thinking.efforts).toEqual(['off', 'on']);
        expect(settings.thinking.effort).toBe('on');
        expect(settings.current().thinking).toBe(true);
        act(() => settings.thinking.select('off'));
        expect(settings.thinking.effort).toBe('off');
        expect(settings.current().thinking).toBe(false);
        expect(window.localStorage.getItem('aiChat.thinking.1000')).toBe('off');
        // A row that always thinks and offers no depth has nothing to choose, and the request leaves the field out.
        act(() => settings.selectModel('b'));
        expect(settings.thinking.efforts).toEqual(['on']);
        expect(settings.thinking.effort).toBe('on');
        expect(settings.current().thinking).toBeNull();
    });

    it('starts on from nothing saved, and off from a saved off', async () => {
        get.mockResolvedValue(thinkingStatus);
        window.localStorage.setItem('aiChat.thinking.1000', 'off');
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        expect(settings.thinking.effort).toBe('off');
        act(() => settings.thinking.select('on'));
        expect(window.localStorage.getItem('aiChat.thinking.1000')).toBeNull();
    });

    it('sends no thinking for a row the server has not answered for', async () => {
        get.mockResolvedValue(status);
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        expect(settings.thinking.efforts).toEqual(['on']);
        expect(settings.current().thinking).toBeNull();
    });

    // chat-features-2026-10-22.md T (10-24): off, then the depths the row
    // offers, its own checked until a pick; the pick is kept per user, and a
    // pick the row does not offer is not sent.
    it('lists off and the offered depths, keeps the pick, and sends only an offered one', async () => {
        get.mockResolvedValue(levelStatus);
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        expect(settings.thinking.efforts).toEqual(['off', 'low', 'medium', 'high']);
        expect(settings.thinking.effort).toBe('medium');
        expect(settings.current().thinkingLevel).toBeNull();
        act(() => settings.thinking.select('high'));
        expect(settings.thinking.effort).toBe('high');
        expect(settings.current().thinkingLevel).toBe('high');
        expect(window.localStorage.getItem('aiChat.thinkingLevel.1000')).toBe('high');
        // 'high' is not offered by the row that always thinks (it lists medium, has no own): back to the row's own, nothing checked.
        act(() => settings.selectModel('b'));
        expect(settings.thinking.efforts).toEqual(['medium']);
        expect(settings.thinking.effort).toBeNull();
        expect(settings.current().thinkingLevel).toBeNull();
        // A row that offers none: off or on.
        act(() => settings.selectModel('c'));
        expect(settings.thinking.efforts).toEqual(['off', 'on']);
        expect(settings.current().thinkingLevel).toBeNull();
        // Back on the first row the saved pick is still there.
        act(() => settings.selectModel('a'));
        expect(settings.current().thinkingLevel).toBe('high');
        // The row's own, picked, is kept like any other depth.
        act(() => settings.thinking.select('medium'));
        expect(settings.thinking.effort).toBe('medium');
        expect(window.localStorage.getItem('aiChat.thinkingLevel.1000')).toBe('medium');
        // The reset goes back to the row's own: on, no depth picked.
        expect(settings.thinking.picked).toBe(true);
        act(() => settings.thinking.reset());
        expect(settings.thinking.picked).toBe(false);
        expect(settings.thinking.effort).toBe('medium');
        expect(window.localStorage.getItem('aiChat.thinkingLevel.1000')).toBeNull();
        // Off keeps the depth for when thinking comes back.
        act(() => settings.thinking.select('high'));
        act(() => settings.thinking.select('off'));
        expect(settings.current()).toMatchObject({ thinking: false, thinkingLevel: 'high' });
    });

    // thinking-levels-all-2026-10-24.md: the deeper and shallower depths are kept like the others.
    it('keeps a pick among every depth a row offers', async () => {
        const wide = { data: { models: { chat: { provider: 'anthropic', model: 'a', available: [
            { ...row('a', true, 'always'), thinking_levels: ['minimal', 'xhigh', 'max'] },
        ] } } } };
        get.mockResolvedValue(wide);
        window.localStorage.setItem('aiChat.thinkingLevel.1000', 'max');
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        expect(settings.thinking.efforts).toEqual(['minimal', 'xhigh', 'max']);
        expect(settings.thinking.effort).toBe('max');
        act(() => settings.thinking.select('minimal'));
        expect(settings.current().thinkingLevel).toBe('minimal');
        expect(window.localStorage.getItem('aiChat.thinkingLevel.1000')).toBe('minimal');
    });

    // chat-voice-call-2026-10-24.md: the spoken conversation opens without
    // thinking, its picks are its own and kept nowhere, and the box's choice
    // is back when it ends.
    it('gives the spoken conversation its own thinking, off when it opens', async () => {
        get.mockResolvedValue(levelStatus);
        window.localStorage.setItem('aiChat.thinkingLevel.1000', 'high');
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        expect(settings.current()).toMatchObject({ thinking: true, thinkingLevel: 'high' });
        act(() => settings.setSpokenConversation(true));
        expect(settings.spokenConversation).toBe(true);
        expect(settings.thinking.effort).toBe('off');
        expect(settings.current()).toMatchObject({ thinking: false, thinkingLevel: null });
        act(() => settings.thinking.select('low'));
        expect(settings.current()).toMatchObject({ thinking: true, thinkingLevel: 'low' });
        expect(window.localStorage.getItem('aiChat.thinkingLevel.1000')).toBe('high');
        expect(window.localStorage.getItem('aiChat.thinking.1000')).toBeNull();
        act(() => settings.thinking.reset());
        expect(settings.thinking.effort).toBe('medium');
        act(() => settings.setSpokenConversation(false));
        expect(settings.current()).toMatchObject({ thinking: true, thinkingLevel: 'high' });
        // Each conversation opens off again.
        act(() => settings.setSpokenConversation(true));
        expect(settings.thinking.effort).toBe('off');
        // A row that cannot be switched thinks as it does.
        act(() => settings.selectModel('b'));
        expect(settings.current().thinking).toBeNull();
    });

    // chat-ui-feedback-2026-10-29.md U3a: a reload (a dropped connection on a
    // phone) keeps the clicks; a row's key counts only in the conversation and
    // on the model it was given in (SD-73).
    it('keeps "always allow" across a reload, a row key only where it was given', async () => {
        get.mockResolvedValue(status);
        const out = (value: Settings) => { settings = value; };
        await act(async () => root.render(<ProbeIn sessionId="s1" out={out} />));
        act(() => {
            settings.allowKindAlways('write_file');
            settings.allowKindAlways('read_tool:a:read_file');
        });
        expect(settings.current().autoApproveKinds).toEqual(['write_file', 'read_tool:a:read_file']);

        act(() => root.unmount());
        root = createRoot(host);
        await act(async () => root.render(<ProbeIn sessionId="s1" out={out} />));
        expect(settings.current().autoApproveKinds).toEqual(['write_file', 'read_tool:a:read_file']);

        await act(async () => root.render(<ProbeIn sessionId="s2" out={out} />));
        expect(settings.current().autoApproveKinds).toEqual(['write_file']);
        await act(async () => root.render(<ProbeIn sessionId="s1" out={out} />));
        expect(settings.current().autoApproveKinds).toEqual(['write_file', 'read_tool:a:read_file']);
        act(() => settings.selectModel('b'));
        expect(settings.current().autoApproveKinds).toEqual(['write_file']);
        // An app's reading tool is allowed for a row too; the app's other tools are its action, for the tab.
        act(() => {
            settings.allowKindAlways('host:notes:save');
            settings.allowKindAlways('host_read:router/b:notes:find_note');
        });
        expect(settings.current().autoApproveKinds).toEqual(['write_file', 'host:notes:save', 'host_read:router/b:notes:find_note']);
        act(() => settings.selectModel('a'));
        expect(settings.current().autoApproveKinds).toEqual(['write_file', 'read_tool:a:read_file', 'host:notes:save']);
        expect(window.localStorage.getItem('aiChat.alwaysAllow.1000')).toBeNull();
    });

    it('ignores a saved depth that means nothing', async () => {
        get.mockResolvedValue(levelStatus);
        window.localStorage.setItem('aiChat.thinkingLevel.1000', 'ultra');
        await act(async () => root.render(<Probe out={(value) => { settings = value; }} />));
        expect(settings.thinking.effort).toBe('medium');
        expect(settings.current().thinkingLevel).toBeNull();
    });
});
