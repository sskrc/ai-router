import { describe, expect, it, vi } from 'vitest';
import { ChatTransportError } from '../chatTransport';
import { fakeChatTransport } from '../testing/fakeChatTransport';
import {
    hydrateStoredMessage,
    hydrateStoredMessages,
    isChatBusy,
    isTurnInProgress,
    restoreAbridgedTrace,
    stopChatTurn,
    waitForTurnToEnd,
} from '../chatSessionsApi';
import type { StoredMessage } from '../chatSessionsApi';

const { attachmentUrl } = fakeChatTransport();

const row = (overrides: Partial<StoredMessage>): StoredMessage => ({
    id: 'm1',
    seq: 1,
    role: 'assistant',
    content: '',
    thinking_chars: 0,
    thinking_tail: null,
    tool_trace: null,
    sources: null,
    presented_files: null,
    todos: null,
    status: 'complete',
    created_at: 0,
    updated_at: 0,
    attachments: [],
    ...overrides,
});

describe('hydrateStoredMessage', () => {
    it('keeps the row that answered', () => {
        expect(hydrateStoredMessage(row({ row_id: 'row-b' }), 'stopped', attachmentUrl).rowId).toBe('row-b');
        expect(hydrateStoredMessage(row({}), 'stopped', attachmentUrl).rowId).toBeUndefined();
    });

    it('points an attachment at its URL instead of inlining the bytes', () => {
        const message = hydrateStoredMessage(
            row({
                role: 'user',
                content: '見て',
                attachments: [{
                    id: 'att-1',
                    position: 0,
                    kind: 'image',
                    name: 'a.png',
                    mime: 'image/png',
                    size: 1234,
                    truncated: false,
                    preview: null,
                }],
            }),
            'stopped',
            attachmentUrl,
        );
        expect(message.attachments?.[0].previewUrl).toBe('/api/fs/ai/chat/attachments/att-1');
        // Nothing base64 comes back with the conversation any more.
        expect(message.attachments?.[0].dataUrl).toBeUndefined();
    });

    it('keeps a text attachment readable from its stored preview', () => {
        const message = hydrateStoredMessage(
            row({
                role: 'user',
                attachments: [{
                    id: 'att-2',
                    position: 0,
                    kind: 'text',
                    name: 'notes.txt',
                    mime: 'text/plain',
                    size: 20,
                    truncated: true,
                    preview: 'first lines',
                }],
            }),
            'stopped',
            attachmentUrl,
        );
        expect(message.attachments?.[0].content).toBe('first lines');
        expect(message.attachments?.[0].truncated).toBe(true);
    });

    it('marks a text attachment whose preview is only the start of what was stored (PA-246)', () => {
        const text = (preview: string, size: number) => hydrateStoredMessage(
            row({
                role: 'user',
                attachments: [{ id: 'att-3', position: 0, kind: 'text', name: 'a.txt', mime: 'text/plain', size, truncated: false, preview }],
            }),
            'stopped',
            attachmentUrl,
        ).attachments?.[0];
        expect(text('a'.repeat(512), 4000)?.partialContent).toBe(true);
        // 512 kana are 1536 bytes: a preview that is the whole text is not partial.
        expect(text('あ'.repeat(512), 1536)?.partialContent).toBeUndefined();
        expect(text('short', 5)?.partialContent).toBeUndefined();
    });

    it('labels an interrupted turn that produced nothing', () => {
        const message = hydrateStoredMessage(row({ status: 'stopped', content: '' }), '中断しました', attachmentUrl);
        expect(message.content).toBe('中断しました');
    });

    it('leaves an interrupted turn that did produce a trace alone', () => {
        const message = hydrateStoredMessage(
            row({ status: 'stopped', content: '', tool_trace: [{ type: 'tool_start', tool: 'read_file' }] }),
            '中断しました',
            attachmentUrl,
        );
        // The timeline speaks for itself; a "stopped" line on top reads as
        // if the tools had not run.
        expect(message.content).toBe('');
    });

    it('never restores a message as still streaming', () => {
        // The row belongs to a turn some other tab is running; this one is
        // not receiving its tokens and must not show a live cursor.
        const message = hydrateStoredMessage(row({ status: 'streaming', content: '途中' }), 'stopped', attachmentUrl);
        expect(message.isStreaming).toBe(false);
    });

    it('carries the row number an edit truncates from', () => {
        expect(hydrateStoredMessage(row({ seq: 7 }), 'stopped', attachmentUrl).seq).toBe(7);
    });

    // chat-history-light-2026-10-23.md: the thinking is its length and last
    // line until its card is opened; the id is what the details are fetched by.
    it('keeps the thinking folded, by its length and last line', () => {
        const message = hydrateStoredMessage(row({ id: 'm9', thinking_chars: 60_000, thinking_tail: '最後の行' }), 'stopped', attachmentUrl);
        expect(message).toMatchObject({ thinkingChars: 60_000, thinkingTail: '最後の行', storedId: 'm9', rowKey: 'm9' });
        expect(message.thinking).toBeUndefined();
        expect(hydrateStoredMessage(row({}), 'stopped', attachmentUrl).thinkingChars).toBeUndefined();
    });
});

describe('hydrateStoredMessages', () => {
    it('drops a system row should one come', () => {
        const thread = hydrateStoredMessages(
            [
                row({ id: 'a', seq: 1, role: 'user', content: 'hi' }),
                row({ id: 'b', seq: 2, role: 'system', content: '操作は成功しました' }),
                row({ id: 'd', seq: 4, role: 'assistant', content: 'done' }),
            ],
            'stopped',
            attachmentUrl,
        );
        expect(thread.map((message) => message.content)).toEqual(['hi', 'done']);
    });
});

describe('restoreAbridgedTrace', () => {
    it('puts back only the cut items, and takes a trace of another length whole', () => {
        const shown = [
            { type: 'tool_result' as const, tool: 'run_code', content: '短', abridged: true, abridged_chars: 5 },
            { type: 'tool_result' as const, tool: 'write_file', operation_status: 'executed' as const },
        ];
        const whole = [
            { type: 'tool_result' as const, tool: 'run_code', content: '短くない' },
            { type: 'tool_result' as const, tool: 'write_file' },
        ];
        // The card answered on this screen keeps what the click made of it.
        expect(restoreAbridgedTrace(shown, whole)).toEqual([whole[0], shown[1]]);
        expect(restoreAbridgedTrace(shown.slice(0, 1), whole)).toBe(whole);
    });
});

describe('a turn still running (PA-194)', () => {
    it('tells the server refusing a second turn apart from a failed connection', () => {
        const refused = new ChatTransportError({ status: 409, code: 'turn_in_progress', message: 'This conversation is already answering' });
        expect(isTurnInProgress(refused)).toBe(true);
        expect(isTurnInProgress(new ChatTransportError({ status: 409, code: 'conflict', message: 'x' }))).toBe(false);
        expect(isTurnInProgress(new ChatTransportError({ message: 'Failed to fetch' }))).toBe(false);
        expect(isTurnInProgress(new Error('409'))).toBe(false);
    });

    it('tells the busy chat apart from a conversation that is still answering', () => {
        const busy = new ChatTransportError({ status: 429, code: 'chat_busy', message: 'The chat is running as many answers as it may' });
        expect(isChatBusy(busy)).toBe(true);
        expect(isTurnInProgress(busy)).toBe(false);
        expect(isChatBusy(new ChatTransportError({ status: 429, code: 'too_many_requests', message: 'x' }))).toBe(false);
        expect(isChatBusy(new ChatTransportError({ message: 'Failed to fetch' }))).toBe(false);
    });

    it('stops the conversation it is given, and reads 404 as nothing to stop', async () => {
        const stopped: string[] = [];
        const transport = fakeChatTransport({
            stopTurn: async (sessionId) => {
                stopped.push(sessionId);
                if (stopped.length > 1) throw new ChatTransportError({ status: 404, message: 'gone' });
            },
        });
        const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
        expect(await stopChatTurn(transport, 'session-1')).toBe(true);
        expect(await stopChatTurn(transport, 'session-1')).toBe(false);
        expect(stopped).toEqual(['session-1', 'session-1']);
        // A 404 is no failure to report; another one is.
        expect(warn).not.toHaveBeenCalled();
        expect(await stopChatTurn(fakeChatTransport(), 'session-1')).toBe(false);
        expect(warn).toHaveBeenCalledTimes(1);
        warn.mockRestore();
    });

    it('waits for a turn to end by reading its stream, and not at all when there is none', async () => {
        const events = new ReadableStream<Uint8Array>({
            start(controller) {
                controller.enqueue(new TextEncoder().encode('data: {"type":"turn_end"}\n\n'));
                controller.close();
            },
        });
        const followed: string[] = [];
        const transport = fakeChatTransport({
            followTurn: async (sessionId) => {
                followed.push(sessionId);
                return followed.length === 1 ? events : 'idle';
            },
        });
        await waitForTurnToEnd(transport, 'session-1');
        await waitForTurnToEnd(transport, 'session-1');
        // A transport that cannot be reached is no reason to hold the caller.
        await waitForTurnToEnd(fakeChatTransport(), 'session-1');
        expect(followed).toEqual(['session-1', 'session-1']);
    });
});
