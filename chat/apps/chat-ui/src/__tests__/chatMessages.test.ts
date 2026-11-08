import { describe, expect, it } from 'vitest';
import {
    appendDraftToken,
    attachmentsToShow,
    contextUsageFromPayload,
    contextUsageLevel,
    contextUsagePercent,
    drawnSearchImages,
    appFileKind,
    appFilesOf,
    generatedFilesOf,
    mergeAppFiles,
    presentedFileLayout,
    previewableAppFiles,
    takeBackDraft,
    todoItemsFromPayload,
    updateOperationCard,
} from '../chatMessages';
import type { StreamedAnswer } from '../chatMessages';
import type { Message, ToolTraceItem } from '../chatTypes';
import { fakeChatTransport } from '../testing/fakeChatTransport';

describe('appFilesOf', () => {
    it('reads the rows of the app by their id, and drops a row that has none', () => {
        const files = appFilesOf([
            { id: 'u1', name: 'a.mp4', kind: 'video', size: 10, place: '/media' },
            { id: ' u2 ', name: '', kind: 'file', size: -1, mime: 'audio/mpeg' },
            { name: 'no id' },
            { id: '', name: 'empty id' },
            'junk',
            null,
        ]);
        expect(files).toEqual([
            { id: 'u1', name: 'a.mp4', kind: 'video', size: 10, place: '/media' },
            // A kind the chat does not know, and a size that is none, are left out; a row with no name is named by its id.
            { id: 'u2', name: 'u2', mime: 'audio/mpeg' },
        ]);
        expect(appFilesOf(null)).toEqual([]);
    });

    it('keeps what else the app put in a row, for the app\'s own pieces', () => {
        const [file] = appFilesOf([{ id: '12', name: 'v.mp4', uuid: 'u-12', content_version: 3 }]);
        expect(file).toEqual({ id: '12', name: 'v.mp4', uuid: 'u-12', content_version: 3 });
    });

    it('merges by id, keeping the first of each', () => {
        const [a, b] = appFilesOf([{ id: 'a', name: 'a.txt' }, { id: 'b', name: 'b.txt' }]);
        const [again] = appFilesOf([{ id: 'a', name: 'renamed.txt' }]);
        expect(mergeAppFiles([a], [again, b])).toEqual([a, b]);
        expect(mergeAppFiles()).toEqual([]);
    });

    it('takes a picture\'s or a video\'s kind from its name when the row says none', () => {
        expect(appFileKind({ id: '1', name: 'x.PNG' })).toBe('image');
        expect(appFileKind({ id: '1', name: 'x.mov' })).toBe('video');
        expect(appFileKind({ id: '1', name: 'x.mov', kind: 'document' })).toBe('document');
        expect(appFileKind({ id: '1', name: 'notes.txt' })).toBeUndefined();
    });
});

describe('previewableAppFiles', () => {
    it('keeps the files in order and skips folders', () => {
        const files = previewableAppFiles(appFilesOf([
            { id: 'u1', name: 'a.txt' },
            { id: 'u2', name: 'dir', kind: 'folder' },
            { id: 'u3', name: 'c.txt' },
        ]));
        expect(files.map((file) => file.id)).toEqual(['u1', 'u3']);
        expect(previewableAppFiles()).toEqual([]);
    });
});

describe('todoItemsFromPayload', () => {
    it('keeps well-formed items, defaults ids and statuses, caps at 30', () => {
        const items = todoItemsFromPayload([
            { content: 'read', status: 'in_progress', priority: 'high' },
            { id: 'x', content: 'edit', status: 'bogus' },
            { content: '   ' },
            null,
        ]);
        expect(items).toEqual([
            { id: 't1', content: 'read', status: 'in_progress', priority: 'high' },
            { id: 'x', content: 'edit', status: 'pending' },
        ]);
        expect(todoItemsFromPayload(Array.from({ length: 40 }, (_, i) => ({ content: `c${i}`, status: 'pending' })))).toHaveLength(30);
        expect(todoItemsFromPayload('nope')).toEqual([]);
    });
});

describe('contextUsageFromPayload', () => {
    it('reads a step reading and keeps an absent window size as null', () => {
        expect(contextUsageFromPayload({ prompt_tokens: 1200, completion_tokens: 40, context_length: 8192 }))
            .toEqual({ promptTokens: 1200, completionTokens: 40, contextLength: 8192 });
        // A hosted API publishes no window size; the gauge must not invent one.
        expect(contextUsageFromPayload({ prompt_tokens: 1200, context_length: null }))
            .toEqual({ promptTokens: 1200, completionTokens: 0, contextLength: null });
    });

    // chat-ui-feedback-2026-10-29.md U2: the guess before a step says so.
    it('keeps whether a reading is a guess', () => {
        expect(contextUsageFromPayload({ prompt_tokens: 900, completion_tokens: 0, context_length: 8192, estimated: true }))
            .toEqual({ promptTokens: 900, completionTokens: 0, contextLength: 8192, estimated: true });
        expect(contextUsageFromPayload({ prompt_tokens: 900, context_length: 8192, estimated: false })?.estimated).toBeUndefined();
    });

    it('drops a reading with no prompt count, which says nothing about the window', () => {
        expect(contextUsageFromPayload({ completion_tokens: 40, context_length: 8192 })).toBeNull();
        expect(contextUsageFromPayload({ prompt_tokens: -1 })).toBeNull();
        expect(contextUsageFromPayload(null)).toBeNull();
        expect(contextUsageFromPayload('nope')).toBeNull();
    });
});

describe('contextUsagePercent', () => {
    it('floors the fill and clamps a server that counts past its own window', () => {
        expect(contextUsagePercent({ promptTokens: 4096, completionTokens: 0, contextLength: 8192 })).toBe(50);
        // 99.9% must not read as full while there is still room.
        expect(contextUsagePercent({ promptTokens: 8191, completionTokens: 0, contextLength: 8192 })).toBe(99);
        expect(contextUsagePercent({ promptTokens: 9000, completionTokens: 0, contextLength: 8192 })).toBe(100);
        expect(contextUsagePercent({ promptTokens: 10, completionTokens: 0, contextLength: null })).toBeNull();
        expect(contextUsagePercent(null)).toBeNull();
    });
});

describe('contextUsageLevel', () => {
    it('turns amber at 75% and red at 90%', () => {
        expect(contextUsageLevel(74)).toBe('ok');
        expect(contextUsageLevel(75)).toBe('warn');
        expect(contextUsageLevel(89)).toBe('warn');
        expect(contextUsageLevel(90)).toBe('danger');
    });
});

// chat-ui-feedback-2026-10-29.md U7: a search's grid draws the thumbnails
// the server filed, or a picture the chat may load; never an empty frame.
describe('drawnSearchImages', () => {
    it('draws a filed thumbnail or a loadable picture, and nothing else', () => {
        const trace = {
            type: 'tool_result',
            tool: 'web_search',
            images: [
                { title: 'filed', image_url: 'https://x.example/a.jpg', thumbnail_url: 'https://x.example/a_t.jpg', thumbnail_id: 'att-1' },
                { title: 'elsewhere', image_url: 'https://x.example/b.jpg', thumbnail_url: 'https://x.example/b_t.jpg' },
                { title: 'inline', image_url: 'data:image/png;base64,AAAA', thumbnail_url: 'data:image/png;base64,AAAA' },
            ],
        } as ToolTraceItem;
        const drawn = drawnSearchImages(trace, { attachmentUrl: fakeChatTransport().attachmentUrl, mayLoad: (src) => src.startsWith('data:') });
        expect(drawn.map(({ image, src }) => [image.title, src])).toEqual([
            ['filed', '/api/app/chat/attachments/att-1'],
            ['inline', 'data:image/png;base64,AAAA'],
        ]);
        // Drawn by the grid, not again as the answer's attachment.
        const thumb = { id: 'att-1', kind: 'image' as const, name: 'search-thumbnail-1.webp', mime: 'image/webp', size: 5 };
        expect(attachmentsToShow({ role: 'assistant', content: '', attachments: [thumb], toolTrace: [trace] })).toBeUndefined();
    });
});

describe('attachmentsToShow', () => {
    const chart = { id: 'att-chart', kind: 'image' as const, name: 'chart.png', mime: 'image/png', size: 10 };
    const upload = { id: 'att-upload', kind: 'image' as const, name: 'photo.jpg', mime: 'image/jpeg', size: 20 };
    const traceWithFigure = [{
        type: 'tool_result',
        tool: 'run_code',
        figures: [{ id: 'att-chart', name: 'chart.png', mime: 'image/png', size: 10 }],
    }];

    it('drops a chart the run_code block already draws', () => {
        const shown = attachmentsToShow({
            role: 'assistant',
            content: '',
            attachments: [chart],
            toolTrace: traceWithFigure as never,
        });
        // Nothing left to draw: no empty card row either.
        expect(shown).toBeUndefined();
    });

    it('drops a generated file the generation call already plays, and lists it from the result', () => {
        const song = { id: 'att-song', kind: 'document' as const, name: 'jazz.wav', mime: 'audio/wav', size: 30 };
        const trace = [{
            type: 'tool_result',
            tool: 'generate_music',
            generated: [{ id: 'att-song', name: 'jazz.wav', mime: 'audio/wav', size: 30 }, 'junk'],
        }] as never as ToolTraceItem[];
        expect(generatedFilesOf(trace[0]).map((file) => file.id)).toEqual(['att-song']);
        expect(generatedFilesOf({ type: 'tool_result', tool: 'generate_music' })).toEqual([]);
        expect(attachmentsToShow({ role: 'assistant', content: '', attachments: [song, upload], toolTrace: trace })).toEqual([upload]);
    });

    it('keeps what the user attached alongside a chart', () => {
        const shown = attachmentsToShow({
            role: 'assistant',
            content: '',
            attachments: [upload, chart],
            toolTrace: traceWithFigure as never,
        });
        expect(shown).toEqual([upload]);
    });

    it('leaves a message with no figures alone', () => {
        const attachments = [upload];
        expect(attachmentsToShow({ role: 'user', content: '', attachments })).toBe(attachments);
    });
});

describe('streamed answer drafts', () => {
    const empty: StreamedAnswer = { content: '', draft: null };

    it('keeps the final step\'s text as the answer', () => {
        let answer = appendDraftToken(empty, 'Hel', 1);
        answer = appendDraftToken(answer, 'lo', 1);
        expect(answer).toEqual({ content: 'Hello', draft: { step: 1, start: 0 } });
    });

    it('takes back only the step that turned out not to be the answer', () => {
        let answer = appendDraftToken(empty, 'Let me look.', 1);
        answer = takeBackDraft(answer, 1);
        expect(answer).toEqual({ content: '', draft: null });
        answer = appendDraftToken(answer, 'Found it.', 2);
        expect(takeBackDraft(answer, 1)).toBe(answer);
        expect(answer.content).toBe('Found it.');
    });

    it('leaves what was there before the turn when taking a draft back', () => {
        const continued: StreamedAnswer = { content: 'Earlier answer\n', draft: null };
        const answer = appendDraftToken(continued, 'retry text', 3);
        expect(answer.draft).toEqual({ step: 3, start: 15 });
        expect(takeBackDraft(answer, 3)).toEqual({ content: 'Earlier answer\n', draft: null });
    });

    it('does nothing when there is no draft', () => {
        expect(takeBackDraft(empty, 1)).toBe(empty);
    });
});

describe('presentedFileLayout', () => {
    const photo = (name: string, note = '', place = '/gallery') => ({ id: `u-${name}`, name, note, place });

    it('draws a note repeated on every file of one call once', () => {
        const layout = presentedFileLayout([photo('a.jpg', 'boats'), photo('b.jpeg', 'boats'), photo('c.mp4', 'boats')], { tiles: true });
        expect(layout.groups).toHaveLength(1);
        expect(layout.groups[0].note).toBe('boats');
        expect(layout.groups[0].tiles.map((file) => file.name)).toEqual(['a.jpg', 'b.jpeg', 'c.mp4']);
        expect(layout.place).toBe('/gallery');
    });

    it('keeps separate calls apart and leaves the place to the rows when places differ', () => {
        const layout = presentedFileLayout([
            photo('a.jpg', 'first'),
            { id: 'u-r', name: 'report.pdf', kind: 'document', note: 'second', place: '/docs' },
            photo('b.jpg', 'second', '/other'),
        ], { tiles: true });
        expect(layout.groups.map((group) => group.note)).toEqual(['first', 'second']);
        expect(layout.groups[1].tiles.map((file) => file.name)).toEqual(['b.jpg']);
        expect(layout.groups[1].rows.map((file) => file.name)).toEqual(['report.pdf']);
        expect(layout.place).toBeNull();
        expect(layout.ordered.map((file) => file.name)).toEqual(['a.jpg', 'b.jpg', 'report.pdf']);
    });

    it('puts folders and documents in rows, and pictures too when the app draws no thumbnails', () => {
        const files = [
            { id: 'u-d', name: 'gallery', kind: 'folder' as const },
            { id: 'u-x', name: 'x.png', kind: 'image' as const },
            { id: 'u-t', name: 'notes.txt', kind: 'text' as const },
        ];
        const drawn = presentedFileLayout(files, { tiles: true });
        expect(drawn.groups[0].tiles.map((file) => file.id)).toEqual(['u-x']);
        expect(drawn.groups[0].rows.map((file) => file.id)).toEqual(['u-d', 'u-t']);
        const plain = presentedFileLayout(files, { tiles: false });
        expect(plain.groups[0].tiles).toEqual([]);
        expect(plain.groups[0].rows).toHaveLength(3);
        // No file says where it is: there is no place to draw.
        expect(plain.place).toBeNull();
    });
});

describe('updateOperationCard', () => {
    const card = (operationId: string): ToolTraceItem => ({
        type: 'tool_result',
        tool: 'yt_dlp_download',
        pending_operation: { operation_id: operationId, kind: 'yt_dlp_download' },
    });
    const thread = (operationId: string): Message[] => [
        { role: 'user', content: 'download it' },
        { role: 'assistant', content: 'may I?', toolTrace: [card(operationId)] },
    ];

    it('finds the card by its operation, wherever it sits', () => {
        const messages: Message[] = [{ role: 'user', content: 'earlier' }, ...thread('op-1')];
        const updated = updateOperationCard(
            messages,
            'op-1',
            (trace) => ({ ...trace, operation_status: 'executed' }),
            (message) => ({ ...message, presentedFiles: [{ id: 'clip', name: 'clip.mp4' }] }),
        );
        expect(updated[2].toolTrace?.[0].operation_status).toBe('executed');
        expect(updated[2].presentedFiles).toEqual([{ id: 'clip', name: 'clip.mp4' }]);
        expect(updated[0]).toBe(messages[0]);
    });

    it('leaves another conversation alone when its card at the same place is another operation (PA-195)', () => {
        const other = thread('op-other');
        const updated = updateOperationCard(other, 'op-1', (trace) => ({ ...trace, operation_status: 'executed' }));
        expect(updated).toBe(other);
        expect(updateOperationCard(other, '', (trace) => trace)).toBe(other);
    });
});
