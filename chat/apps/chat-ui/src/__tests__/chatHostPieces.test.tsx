// @vitest-environment jsdom
import { createInstance } from 'i18next';
import { act, type ReactNode } from 'react';
import { I18nextProvider } from 'react-i18next';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MessageView } from '@sskrc/chat-types/chatApi';
import AIChat from '../AIChat';
import type { ChatBackLayerProps, ChatFilePreviewProps, ChatFileThumbnailProps, ChatHost, ChatPlacePickerProps } from '../chatHost';
import type { ChatSessionSummary } from '../chatSessionsApi';
import type { ChatTransport } from '../chatTransport';
import type { AppFile } from '../chatTypes';
import { fakeChatHost } from '../testing/fakeChatHost';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import { WithChatHost } from '../testing/WithChatHost';
import { noSpeech } from '../unsupportedTransport';

// chat-product-split-2026-11-07.md G9: every piece of the app's in `ChatHost`
// is optional. A host that gives none of them holds the whole chat, and the
// chat offers nothing that needs one: no saving into the app, no viewer, no
// button that shows a file in the app, no thumbnails, no jobs. Each piece
// given adds its own operations and no other. A file of the app's is named by
// the app's id, and the row is what the app's pieces are handed back.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

beforeAll(() => {
    window.matchMedia = ((query: string) => ({ matches: false, media: query, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof window.matchMedia;
    class Observer { observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } }
    Object.assign(globalThis, { ResizeObserver: Observer, IntersectionObserver: Observer });
    // jsdom has no scrolling: the thread asks to stay at its end.
    Element.prototype.scrollTo = function scrollTo() {};
});

const SCORE = 'X:1\nT:\nM:4/4\nL:1/16\nQ:1/4=88\nV: Vocal clef=treble name="Vocal Melody" snm="Vocal"\nV: Ins clef=treble name="Ins Melody" snm="Inst."\nK:C\n% verse\nV: Vocal\n"C"E2G2A2G2E2D2C4|\nV: Ins\nZ|\n';

const summary: ChatSessionSummary = {
    id: 's1', title: '', title_overridden: false, model_id: null, pinned: false, last_prompt_tokens: null, last_context_length: null,
    created_at: 1, updated_at: 1, message_count: 0, preview: null,
};

const message = (fields: Partial<MessageView> & Pick<MessageView, 'id' | 'seq' | 'role' | 'content'>): MessageView => ({
    thinking_chars: 0, thinking_tail: null, tool_trace: null, sources: null, presented_files: null, todos: null,
    status: 'complete', created_at: 1, updated_at: 1, attachments: [], ...fields,
});

/** The files of the app's the answer pointed at, as the app's own tool wrote them: its ids, and a field of its own. */
const PRESENTED = [
    { id: '7', name: 'graph.png', kind: 'image', size: 2048, place: '/work', uuid: 'u-7' },
    { id: '8', name: 'report.pdf', kind: 'document', size: 4096, place: '/work' },
    { id: '9', name: 'drafts', kind: 'folder', place: '/work' },
];

/** One conversation: the user's file, and an answer with files a call made, a job an app's tool started, and the app's files. */
const conversation = (): MessageView[] => [
    message({
        id: 'm1', seq: 1, role: 'user', content: 'make me a song',
        attachments: [{ id: 'a-csv', position: 0, kind: 'text', name: 'table.csv', mime: 'text/csv', size: 12, truncated: false, preview: 'a,b\n1,2\n' }],
    }),
    message({
        id: 'm2', seq: 2, role: 'assistant', content: 'Here it is.',
        tool_trace: [
            {
                type: 'tool_result', tool: 'generate_music', call_id: 'g1', step: 1, summary: 'made',
                generated: [
                    { id: 'f-song', name: 'song.abc', mime: 'text/vnd.abc', size: SCORE.length, kind: 'text' },
                    { id: 'f-cover', name: 'cover.png', mime: 'image/png', size: 100, kind: 'image' },
                ],
            },
            { type: 'tool_result', tool: 'app_convert', call_id: 'j1', step: 2, summary: 'started', jobs: [{ job_id: 'job-1', kind: 'conversion', output_name: 'clip.mp4' }] },
        ],
        presented_files: PRESENTED,
    }),
];

const transport = (): ChatTransport => fakeChatTransport({
    speech: noSpeech,
    listSessions: async () => [summary],
    createSession: async () => summary,
    fetchSession: async () => ({ ...summary, messages: conversation(), has_more: false }),
    getPreferences: async () => ({ custom_instructions: '', enabled: true, max_chars: 2000, prompt_section: '' }),
    fetchStatus: async () => ({ status: 'online', photo: { status: 'off' }, voice_input: false, speech_output: false, tools: [], models: { chat: { provider: 'x', model: 'x', available: [] } } }),
    readUrl: async (url) => {
        if (url.endsWith('/f-song')) return new TextEncoder().encode(SCORE).buffer as ArrayBuffer;
        throw new Error(`nothing at ${url}`);
    },
});

/** An i18next of the test's own with no words: a component shows the key it asks for. */
const i18n = createInstance();
void i18n.init({ lng: 'en', resources: {} });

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

const settle = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 30)); });

const mount = (host: ChatHost, chatTransport: ChatTransport = transport()) => act(async () => root.render(
    <I18nextProvider i18n={i18n}><WithChatHost host={host} transport={chatTransport}><AIChat /></WithChatHost></I18nextProvider>,
));

const show = async (host: ChatHost) => {
    await mount(host);
    await settle();
    await settle();
    expect(container.textContent).toContain('Here it is.');
};

const text = () => document.body.textContent ?? '';
const buttons = () => Array.from(document.body.querySelectorAll('button'));
const labelled = (key: string) => buttons().filter((button) => (button.getAttribute('aria-label') ?? '').startsWith(key) || (button.textContent ?? '').includes(key));
/** A button whose text holds the name of a file of the app's: a card that opens it. */
const opening = (name: string) => buttons().filter((button) => button.textContent?.includes(name));

/** What a host that gives no piece of the app's leaves out, as the DOM shows it. */
const nothingOfTheApp = {
    save: () => labelled('chat.attachments.save').length,
    showInApp: () => labelled('chat.presentedFiles.openInApp').length,
    opens: () => opening('graph.png').length + opening('report.pdf').length,
    jobs: () => (text().includes('chat.progress.jobChecking') || text().includes('chat.progress.jobGone') ? 1 : 0),
};

describe('a host that gives none of the app\'s pieces', () => {
    it('draws the whole chat, and offers no operation that needs one', async () => {
        await show(fakeChatHost());
        expect(container.querySelector('textarea')).not.toBeNull();
        expect(text()).not.toContain('chat.messageFailed');
        // The app's files are their names, kinds and sizes, and nothing to click.
        expect(text()).toContain('graph.png');
        expect(text()).toContain('report.pdf');
        expect(text()).toContain('drafts');
        expect(text()).toContain('chat.attachments.document');
        expect(text()).toContain('/work');
        expect([nothingOfTheApp.save(), nothingOfTheApp.showInApp(), nothingOfTheApp.opens(), nothingOfTheApp.jobs()]).toEqual([0, 0, 0, 0]);
        // The files the call made are the conversation's, read where the transport serves them.
        expect(Array.from(container.querySelectorAll('img')).map((image) => image.getAttribute('src'))).toContain('/api/app/chat/attachments/f-cover');
    });

    it('opens a score in the chat\'s own viewer, which draws it, with no layer of the app\'s', async () => {
        await show(fakeChatHost());
        const [score] = labelled('chat.attachments.score');
        expect(score).toBeDefined();
        await act(async () => score.click());
        await settle();
        await settle();
        const dialog = document.body.querySelector('[role="dialog"]');
        expect(dialog?.textContent).toContain('song.abc');
        // abcjs's score (its notes carry its classes), not only the dialog's icons.
        expect(dialog?.querySelectorAll('svg .abcjs-note').length).toBeGreaterThan(0);
        // Closed by its own button, there being no Back of the app's.
        const close = Array.from(dialog?.querySelectorAll('button') ?? []).find((button) => button.getAttribute('aria-label') === 'common.close');
        await act(async () => close?.click());
        expect(document.body.querySelector('[role="dialog"]')).toBeNull();
    });
});

describe('each piece the app gives adds its own operations, and no other', () => {
    it('a viewer: the cards of the app\'s files open in it, by the row the app wrote, paging through the files', async () => {
        const seen: AppFile[] = [];
        const FilePreview = ({ file, onNext, onClose }: ChatFilePreviewProps) => {
            seen.push(file);
            return (
                <div role="dialog" aria-label="the app's viewer">
                    {file.name}
                    {onNext && <button type="button" onClick={onNext}>next</button>}
                    <button type="button" onClick={onClose}>close</button>
                </div>
            );
        };
        await show(fakeChatHost({ FilePreview }));
        expect(opening('drafts')).toEqual([]);
        expect([nothingOfTheApp.save(), nothingOfTheApp.showInApp(), nothingOfTheApp.jobs()]).toEqual([0, 0, 0]);
        await act(async () => opening('graph.png')[0].click());
        expect(seen.at(-1)).toEqual(PRESENTED[0]);
        // The next file the viewer pages to is the next file, not the folder.
        await act(async () => buttons().find((button) => button.textContent === 'next')?.click());
        expect(seen.at(-1)?.id).toBe('8');
        expect(buttons().some((button) => button.textContent === 'next')).toBe(false);
        await act(async () => buttons().find((button) => button.textContent === 'close')?.click());
        expect(document.body.querySelector('[aria-label="the app\'s viewer"]')).toBeNull();
    });

    it('thumbnails: the app\'s pictures of its files, a picture or a video in a tile, kept current by the ids', async () => {
        const drawn: Array<{ id: string; size: number }> = [];
        const FileThumbnail = ({ file, size }: ChatFileThumbnailProps) => {
            drawn.push({ id: file.id, size });
            return <i data-thumbnail={file.id} />;
        };
        const synced: string[][] = [];
        const ThumbnailSync = ({ ids }: { ids: ReadonlySet<string> }) => {
            synced.push([...ids].sort());
            return null;
        };
        await show(fakeChatHost({ FileThumbnail, ThumbnailSync }));
        expect(drawn).toEqual(expect.arrayContaining([{ id: '7', size: 96 }, { id: '8', size: 28 }, { id: '9', size: 28 }]));
        expect(synced.at(-1)).toEqual(['7', '8']);
        expect([nothingOfTheApp.save(), nothingOfTheApp.showInApp(), nothingOfTheApp.opens(), nothingOfTheApp.jobs()]).toEqual([0, 0, 0, 0]);
    });

    it('a place where the app lists its files: a button on each that hands the row back', async () => {
        const shown = vi.fn();
        await show(fakeChatHost({ showInApp: shown }));
        const show3 = labelled('chat.presentedFiles.openInApp');
        expect(show3).toHaveLength(3);
        await act(async () => show3[2].click());
        expect(shown).toHaveBeenCalledWith(PRESENTED[2]);
        expect([nothingOfTheApp.save(), nothingOfTheApp.opens(), nothingOfTheApp.jobs()]).toEqual([0, 0, 0]);
    });

    it('a picker of a place: the conversation\'s files can be saved into the app, where the picker says', async () => {
        const saved = vi.fn(async (_id: string, place: string) => ({ place: `${place}/table.csv` }));
        const PlacePicker = ({ onPick }: ChatPlacePickerProps) => <button type="button" onClick={() => onPick({ place: 'notes:inbox' })}>here</button>;
        await mount(fakeChatHost({ PlacePicker }), { ...transport(), saveAttachment: saved });
        await settle();
        await settle();
        // The user's file, the score and the picture the call made: each is the conversation's.
        const save = labelled('chat.attachments.save');
        expect(save).toHaveLength(3);
        expect([nothingOfTheApp.showInApp(), nothingOfTheApp.opens(), nothingOfTheApp.jobs()]).toEqual([0, 0, 0]);
        await act(async () => save[0].click());
        await act(async () => buttons().find((button) => button.textContent === 'here')?.click());
        await settle();
        expect(saved).toHaveBeenCalledWith('a-csv', 'notes:inbox');
        expect(text()).toContain('chat.attachments.saved');
    });

    it('jobs: the jobs an app\'s tool started are followed and drawn', async () => {
        const track = vi.fn();
        await show(fakeChatHost({ jobs: { list: [], track, look: () => new Promise(() => {}) } }));
        expect(text()).toContain('clip.mp4');
        expect(nothingOfTheApp.jobs()).toBe(1);
        expect([nothingOfTheApp.save(), nothingOfTheApp.showInApp(), nothingOfTheApp.opens()]).toEqual([0, 0, 0]);
    });

    it('a layer of the app\'s Back: what the chat lays over itself is put in it', async () => {
        const layers: string[] = [];
        const BackLayer = ({ children, onBack }: ChatBackLayerProps): ReactNode => {
            layers.push('open');
            return <>{children(onBack)}</>;
        };
        await show(fakeChatHost({ BackLayer }));
        expect(layers).toEqual([]);
        await act(async () => labelled('chat.attachments.score')[0].click());
        await settle();
        expect(layers.length).toBeGreaterThan(0);
        expect(document.body.querySelector('[role="dialog"]')?.textContent).toContain('song.abc');
    });
});

describe('the app\'s words for the buttons its pieces add (G1)', () => {
    const labels = () => buttons().map((button) => button.getAttribute('aria-label') ?? '');
    const PlacePicker = ({ title, submitLabel }: ChatPlacePickerProps) => <div role="dialog">{title}|{submitLabel}</div>;

    it('are the labels of the save button and the picker\'s title, with the file\'s name, and the chat\'s general words without them', async () => {
        const words = { en: { save: 'Save "{{name}}" to the folder', saveTitle: 'Folder for "{{name}}"', showInApp: 'Show in the file list' } };
        await mount(fakeChatHost({ PlacePicker, showInApp: vi.fn(), words }), transport());
        await settle();
        await settle();
        expect(labels()).toContain('Save "table.csv" to the folder');
        expect(labels().filter((label) => label === 'Show in the file list')).toHaveLength(3);
        expect(labels().some((label) => label.startsWith('chat.'))).toBe(true);
        expect(labels().some((label) => label.startsWith('chat.attachments.save') || label.startsWith('chat.presentedFiles.openInApp'))).toBe(false);
        await act(async () => buttons().find((button) => button.getAttribute('aria-label') === 'Save "table.csv" to the folder')?.click());
        expect(document.body.querySelector('[role="dialog"]')?.textContent).toBe('Folder for "table.csv"|chat.attachments.saveSubmit');
    });

    it('are the chat\'s own sentence for what the app gave none, and for a language the app has no words in', async () => {
        // Words for Japanese only, on an English screen: the app said nothing for it.
        const words = { ja: { save: '「{{name}}」をフォルダに保存', saveTitle: '保存先', showInApp: 'エクスプローラーで開く' } };
        await mount(fakeChatHost({ PlacePicker, showInApp: vi.fn(), words }), transport());
        await settle();
        await settle();
        expect(labels().some((label) => label.startsWith('chat.attachments.save'))).toBe(true);
        expect(labels().filter((label) => label === 'chat.presentedFiles.openInApp')).toHaveLength(3);
        expect(labels().join('|')).not.toContain('フォルダ');
    });

    it('put a file name that holds `$&` into the sentence as it is', async () => {
        const words = { en: { save: 'Save {{name}}' } };
        const named = message({ id: 'm1', seq: 1, role: 'user', content: 'hi', attachments: [{ id: 'a-odd', position: 0, kind: 'text', name: 'a$&b.csv', mime: 'text/csv', size: 1, truncated: false, preview: 'x' }] });
        await mount(fakeChatHost({ PlacePicker, words }), { ...transport(), fetchSession: async () => ({ ...summary, messages: [named], has_more: false }) });
        await settle();
        await settle();
        expect(labels()).toContain('Save a$&b.csv');
    });
});
