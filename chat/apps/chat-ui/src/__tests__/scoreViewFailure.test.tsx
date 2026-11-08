// @vitest-environment jsdom
import { createInstance } from 'i18next';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { I18nextProvider } from 'react-i18next';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MessageView } from '@sskrc/chat-types/chatApi';
import type { ChatSessionSummary } from '../chatSessionsApi';

// The score's view is loaded when a score is first opened. When it cannot be
// (the page outlived a release and its file is gone) or it throws as it draws,
// the dialog says the score could not be loaded, and the chat stays: the
// thread and the composer are still there (chat-product-split-g9-2026-11-08.md).

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

beforeAll(() => {
    window.matchMedia = ((query: string) => ({ matches: false, media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;
    class Observer { observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } }
    Object.assign(globalThis, { ResizeObserver: Observer, IntersectionObserver: Observer });
    Element.prototype.scrollTo = function scrollTo() {};
});

const summary: ChatSessionSummary = {
    id: 's1', title: '', title_overridden: false, model_id: null, pinned: false, last_prompt_tokens: null, last_context_length: null,
    created_at: 1, updated_at: 1, message_count: 0, preview: null,
};

const answer: MessageView = {
    id: 'm1', seq: 1, role: 'assistant', content: 'Here is the song.', thinking_chars: 0, thinking_tail: null, sources: null, presented_files: null, todos: null,
    status: 'complete', created_at: 1, updated_at: 1, attachments: [],
    tool_trace: [{ type: 'tool_result', tool: 'generate_music', call_id: 'g1', step: 1, summary: 'made', generated: [{ id: 'f-song', name: 'song.abc', mime: 'text/vnd.abc', size: 20, kind: 'text' }] }],
};

const i18n = createInstance();
void i18n.init({ lng: 'en', resources: {} });

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
    vi.resetModules();
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
});

afterEach(async () => {
    await act(async () => root.unmount());
    document.body.replaceChildren();
    vi.doUnmock('../ScoreViewer');
    vi.restoreAllMocks();
});

const settle = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 30)); });

/** The whole chat, with the score's view as the test makes it, and the score opened. */
const openScoreWith = async (scoreViewer: () => Record<string, unknown>) => {
    vi.doMock('../ScoreViewer', scoreViewer);
    const { default: AIChat } = await import('../AIChat');
    const { WithChatHost } = await import('../testing/WithChatHost');
    const { fakeChatTransport } = await import('../testing/fakeChatTransport');
    const { noSpeech } = await import('../unsupportedTransport');
    const transport = fakeChatTransport({
        speech: noSpeech,
        listSessions: async () => [summary],
        fetchSession: async () => ({ ...summary, messages: [answer], has_more: false }),
        getPreferences: async () => ({ custom_instructions: '', enabled: true, max_chars: 2000, prompt_section: '' }),
        fetchStatus: async () => ({ status: 'online', photo: { status: 'off' }, voice_input: false, speech_output: false, tools: [], models: { chat: { provider: 'x', model: 'x', available: [] } } }),
        readUrl: async () => new TextEncoder().encode('X:1\nK:C\nCDEF|\n').buffer as ArrayBuffer,
    });
    await act(async () => root.render(<I18nextProvider i18n={i18n}><WithChatHost transport={transport}><AIChat /></WithChatHost></I18nextProvider>));
    await settle();
    await settle();
    const score = Array.from(container.querySelectorAll('button')).find((button) => button.textContent?.includes('chat.attachments.score'));
    expect(score).toBeDefined();
    vi.spyOn(console, 'error').mockImplementation(() => {});
    await act(async () => score?.click());
    await settle();
    await settle();
};

describe('a score whose view fails', () => {
    it('is said in the dialog when its code cannot be loaded, and the chat stays', async () => {
        await openScoreWith(() => {
            throw new Error('the file of the release before is gone');
        });
        expect(document.body.querySelector('[role="dialog"]')?.textContent).toContain('preview.abcScore.loadFailed');
        expect(container.querySelector('textarea')).not.toBeNull();
        expect(container.textContent).toContain('Here is the song.');
    });

    it('is said in the dialog when it throws as it draws, and the chat stays', async () => {
        await openScoreWith(() => ({
            default: () => {
                throw new Error('drawing failed');
            },
        }));
        expect(document.body.querySelector('[role="dialog"]')?.textContent).toContain('preview.abcScore.loadFailed');
        expect(container.querySelector('textarea')).not.toBeNull();
        expect(container.textContent).toContain('Here is the song.');
    });
});
