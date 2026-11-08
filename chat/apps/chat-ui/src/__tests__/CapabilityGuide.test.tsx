// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { createInstance } from 'i18next';
import { I18nextProvider } from 'react-i18next';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Capabilities } from '@sskrc/chat-types/capabilities';
import CapabilityGuide from '../CapabilityGuide';
import type { ChatHost } from '../chatHost';
import { ChatTransportError, type ChatTransport } from '../chatTransport';
import { resources } from '../locales';
import { fakeChatHost } from '../testing/fakeChatHost';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import { WithChatHost } from '../testing/WithChatHost';

// chat-product-split-2026-11-07.md G1: the panel reads what the server offers
// when it opens, and says the generic sentence when it cannot.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

beforeAll(() => {
    class Observer { observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } }
    Object.assign(globalThis, { ResizeObserver: Observer, IntersectionObserver: Observer });
    window.matchMedia = ((query: string) => ({ matches: false, media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;
});

const i18n = createInstance();
void i18n.init({ lng: 'en', resources: { en: { translation: resources.en } } });

const CAPABILITIES: Capabilities = {
    server: { name: 'ai-chat', version: '0.2.0' },
    token: { rate_per_minute: 60, concurrency: 2, concurrency_per_user: 1, files_bytes: 0, files_bytes_per_user: 0, files_ttl_seconds: 60, max_file_bytes: 1, skip_confirmation: false },
    router: { state: 'up' },
    connections: [{ name: 'main', kind: 'ai_router', state: 'up' }],
    rows: [{ id: 'main/gemma', name: 'gemma', connection: 'main', label: 'Gemma', kind: 'row', state: 'up', external: false }],
    services: [{ kind: 'image-gen', state: 'down' }],
    tools: { providers: {}, off: [], names: ['web_search', 'tool_search'] },
    mcp_servers: [],
};

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(async () => {
    await act(async () => root.unmount());
    document.body.replaceChildren();
});

const mount = (transport: ChatTransport, host: ChatHost = fakeChatHost()) => act(async () => root.render(
    <I18nextProvider i18n={i18n}><WithChatHost host={host} transport={transport}><CapabilityGuide /></WithChatHost></I18nextProvider>,
));
const text = () => container.textContent ?? '';

describe('the capability panel', () => {
    it('reads the server when it opens, and tells of what the server offers and what is down', async () => {
        const fetchCapabilities = vi.fn(async () => CAPABILITIES);
        await mount(fakeChatTransport({ fetchCapabilities }));
        expect(fetchCapabilities).toHaveBeenCalledTimes(1);
        expect(text()).toContain('Web search');
        expect(text()).toContain('Gemma');
        expect(text()).toContain('Image generation: not answering');
        expect(text()).not.toContain('Find tools');
        expect(text()).not.toContain('Checking');
    });

    it('says it is checking until the server answers', async () => {
        let answer: (value: Capabilities) => void = () => {};
        await mount(fakeChatTransport({ fetchCapabilities: () => new Promise<Capabilities>((resolve) => { answer = resolve; }) }));
        expect(text()).toContain('Checking');
        expect(text()).not.toContain('Web search');
        await act(async () => answer(CAPABILITIES));
        expect(text()).toContain('Web search');
        expect(text()).not.toContain('Checking');
    });

    it('says the generic sentence, with the app\'s tools, when the read fails', async () => {
        const host = fakeChatHost({ tools: { notes_save: { class: 'edit_text', labels: { en: 'Save a note' }, descriptions: { en: 'Saves a note.' } } } });
        await mount(fakeChatTransport({ fetchCapabilities: () => Promise.reject(new ChatTransportError({ message: 'no server', status: 503 })) }), host);
        expect(text()).toContain('What this chat can do depends on the app it is connected to.');
        expect(text()).toContain('Save a note');
        expect(text()).toContain('Saves a note.');
        expect(text()).not.toContain('Web search');
    });

    it('says the generic sentence for a transport that has no such call at all', async () => {
        const bare = { ...fakeChatTransport() } as Partial<ChatTransport>;
        delete bare.fetchCapabilities;
        await mount(bare as ChatTransport);
        expect(text()).toContain('What this chat can do depends on the app it is connected to.');
    });

    it('draws nothing of the answer if it came after the panel closed', async () => {
        let answer: (value: Capabilities) => void = () => {};
        await mount(fakeChatTransport({ fetchCapabilities: () => new Promise<Capabilities>((resolve) => { answer = resolve; }) }));
        await act(async () => root.unmount());
        root = createRoot(container);
        await act(async () => answer(CAPABILITIES));
        expect(text()).toBe('');
    });
});
