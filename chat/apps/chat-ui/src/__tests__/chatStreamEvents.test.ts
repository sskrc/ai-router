import { describe, expect, it } from 'vitest';
import type { LoopEvent, ToolResult } from '@sskrc/chat-types/turn';
import type { Message } from '../chatTypes';
import {
    appendChildTrace,
    appendThinkingChunk,
    applyMetadata,
    downloadStageLabel,
    markStopped,
    numberTurnRows,
    traceItemFromResult,
    traceItemFromStart,
    upsertSubagent,
    withEventFilesAndSources,
    withoutDraftOf,
    withoutDrafts,
    withStatus,
    withToolDraft,
    withToolProgress,
} from '../chatStreamEvents';

const answering = (over: Partial<Message> = {}): Message => ({ role: 'assistant', content: '', toolTrace: [], isStreaming: true, ...over });

// The events as the server's types name them, with what a test does not look at filled in.
type EventOf<Kind extends LoopEvent['type']> = Extract<LoopEvent, { type: Kind }>;
const result = (over: Partial<ToolResult> = {}): ToolResult => ({ type: 'tool_result', tool: 't', call_id: 'c', step: 1, content: '', ...over });
const subagentStart = (over: Partial<EventOf<'subagent_start'>> = {}): EventOf<'subagent_start'> => ({
    type: 'subagent_start', agent_id: 'a1', description: 'look', agent: 'explore', model_id: 'm', model_label: 'M', group: 'g', step: 1, call_id: 'c', ...over,
});
const subagentDone = (over: Partial<EventOf<'subagent_done'>> = {}): EventOf<'subagent_done'> => ({
    type: 'subagent_done', agent_id: 'a1', description: 'look', agent: 'explore', model_id: 'm', model_label: 'M', report: '', steps: 0, tool_calls: 0, error: null, pending: false, duration_ms: 0, step: 1, call_id: 'c', ...over,
});
const status = (over: Partial<EventOf<'status'>> = {}): EventOf<'status'> => ({ type: 'status', stage: 'inference', ...over });

describe('the trace card of a call', () => {
    it('is made of the call as it starts, and of its result', () => {
        const start = traceItemFromStart({ type: 'tool_start', tool: 'search', label: '検索', detail: 'q', call_id: 'c1', step: 2 });
        expect(start).toMatchObject({ type: 'tool_start', tool: 'search', label: '検索', detail: 'q', call_id: 'c1', step: 2 });
        const trace = traceItemFromResult(result({ tool: 'search', call_id: 'c1', step: 2, duration_ms: 5, summary: 's' }));
        expect(trace).toMatchObject({ type: 'tool_result', tool: 'search', call_id: 'c1', step: 2, duration_ms: 5, summary: 's' });
        expect(traceItemFromResult(result({ type: 'tool_error', error: 'x' }))).toMatchObject({ type: 'tool_error', error: 'x' });
    });

    it('marks a card pending while an operation waits, executed once it ran', () => {
        expect(traceItemFromResult(result({ pending_operation: { operation_id: 'o' } })).operation_status).toBe('pending');
        expect(traceItemFromResult(result({ operation_result: { ok: true } })).operation_status).toBe('executed');
        expect(traceItemFromResult(result()).operation_status).toBeUndefined();
    });

    it('reads web images and drops empty ones', () => {
        const trace = traceItemFromResult(result({ images: [
            { image_url: 'https://i/a.jpg', thumbnail_url: 'https://i/a_t.jpg', title: 'A', page_url: 'https://p/a' },
            { title: 'none' },
            'junk',
        ] }));
        expect(trace.images).toEqual([{ title: 'A', image_url: 'https://i/a.jpg', thumbnail_url: 'https://i/a_t.jpg', page_url: 'https://p/a', engine: undefined, category: undefined }]);
    });

    it('keeps figures that name their stored file', () => {
        const trace = traceItemFromResult(result({ figures: [{ id: 'f1', name: 'a.png' }, { name: 'no id' }, null] }));
        expect(trace.figures?.map((figure) => figure.id)).toEqual(['f1']);
    });
});

describe('sub-agents', () => {
    it('creates the card on start and settles it on done', () => {
        const started = upsertSubagent(answering(), subagentStart());
        expect(started.toolTrace?.[0].subagent?.status).toBe('running');
        const done = upsertSubagent(started, subagentDone({ report: 'found', steps: 3 }));
        expect(done.toolTrace).toHaveLength(1);
        expect(done.toolTrace?.[0].subagent).toMatchObject({ status: 'done', report: 'found', steps: 3, description: 'look' });
        expect(upsertSubagent(started, subagentDone({ error: 'x' })).toolTrace?.[0].subagent?.status).toBe('error');
    });

    it('files a tool event under its card, making the card when the start has not come', () => {
        const child = traceItemFromStart({ type: 'tool_start', tool: 'read', label: 'read', detail: '', call_id: 'c', step: 1, agent_id: 'a2' });
        const message = appendChildTrace(answering(), 'a2', 'reader', child);
        expect(message.toolTrace?.[0]).toMatchObject({ type: 'subagent', agent_id: 'a2', label: 'reader' });
        expect(message.toolTrace?.[0].children).toEqual([child]);
    });
});

describe('thinking', () => {
    it("grows the step's card and starts a new one for the next step", () => {
        let message = appendThinkingChunk(answering(), 'ab', 1, '考え中');
        message = appendThinkingChunk(message, 'cd', 1, '考え中');
        message = appendThinkingChunk(message, 'ef', 2, '考え中');
        expect(message.toolTrace?.map((trace) => trace.content)).toEqual(['abcd', 'ef']);
    });
});

describe('the closing metadata', () => {
    it('merges sources and files', () => {
        const message = applyMetadata(answering({ sources: [{ id: 's1', name: 'a.txt' }] }), {
            type: 'metadata',
            phase: 'final',
            sources: [{ id: 's1', name: 'a.txt', score: 0.9 }, { id: 's2', name: 'b.txt', path: '/b.txt' }, { path: '/c.txt' }],
            presented_files: [{ id: 'u', name: 'a.txt' }, { uuid: 'no-id', filename: 'b.txt' }],
            context_usage: null,
        });
        // A source is a file of the app's too: one row for each id, and the app's other fields kept.
        expect(message.sources).toEqual([{ id: 's1', name: 'a.txt' }, { id: 's2', name: 'b.txt', path: '/b.txt' }]);
        // A row is a file by the app's id; one without is none.
        expect(message.presentedFiles?.map((file) => file.id)).toEqual(['u']);
    });
});

describe('progress lines', () => {
    it('puts the latest line on the running card of that call', () => {
        const message = answering({ toolTrace: [{ type: 'tool_start', tool: 'transcribe', call_id: 'c' }, { type: 'tool_start', tool: 'x', call_id: 'd' }] });
        expect(withToolProgress(message, 'c', '30%').toolTrace?.map((trace) => trace.progress)).toEqual(['30%', undefined]);
    });

    it("says what the turn waits on, with a download's bytes", () => {
        expect(withStatus(answering(), status({ stage: 'model_downloading', completed: 5, total: 10 }))).toMatchObject({ statusStage: 'model_downloading', statusProgress: { completed: 5, total: 10 } });
        expect(withStatus(answering(), status({ stage: 'queue_wait', total: 0 })).statusProgress).toBeUndefined();
        expect(withStatus(answering(), status({ stage: 'slot_wait', ahead: 3 }))).toMatchObject({ statusStage: 'slot_wait', statusAhead: 3 });
        expect(withStatus(answering(), status({ stage: 'inference' })).statusAhead).toBeUndefined();
        expect(downloadStageLabel({ completed: 5, total: 10 }, 'DL', (n) => `${n}B`)).toBe('DL 50% (5B / 10B)');
        expect(downloadStageLabel(undefined, 'DL', String)).toBe('DL');
    });

    it('adds the files a download made without a click', () => {
        const message = withEventFilesAndSources(answering(), result({
            auto_approved: 'always',
            uploaded: [{ id: 'u1', name: 'got.pdf' }],
        }));
        expect(message.presentedFiles?.map((file) => file.name)).toEqual(['got.pdf']);
    });
});

describe('numberTurnRows', () => {
    it('numbers the newest unnumbered answer and its question', () => {
        const rows: Message[] = [
            { role: 'user', content: 'old', seq: 1 },
            { role: 'assistant', content: 'old', seq: 2 },
            { role: 'user', content: 'q' },
            { role: 'assistant', content: 'a' },
        ];
        expect(numberTurnRows(rows, 3, 4).map((row) => row.seq)).toEqual([1, 2, 3, 4]);
    });

    it('puts the row that took the turn on the answer, and only on that one', () => {
        const rows: Message[] = [
            { role: 'assistant', content: 'old', seq: 2, rowId: 'old-row' },
            { role: 'user', content: 'q' },
            { role: 'assistant', content: 'a' },
        ];
        expect(numberTurnRows(rows, 3, 4, undefined, 'row-b').map((row) => row.rowId)).toEqual(['old-row', undefined, 'row-b']);
    });
});

describe('markStopped', () => {
    it('keeps what streamed, or says it stopped when nothing did', () => {
        expect(markStopped(answering({ content: 'half' }), '停止').content).toBe('half');
        expect(markStopped(answering(), '停止')).toMatchObject({ content: '停止', isStreaming: false });
        // A turn that did work but wrote no answer: the trace says it.
        expect(markStopped(answering({ toolTrace: [{ type: 'tool_start', tool: 'x' }] }), '停止').content).toBe('');
    });
});

describe('a file being written (tool_draft)', () => {
    const draft = (over: Partial<EventOf<'tool_draft'>> = {}): EventOf<'tool_draft'> => ({ type: 'tool_draft', index: 1, tool: 'write_file', step: 1, lines: 3, bytes: 40, target: '/a.md', ...over });

    it('keeps one card per call of the step, growing', () => {
        let message = withToolDraft(answering(), draft());
        message = withToolDraft(message, draft({ lines: 9 }));
        message = withToolDraft(message, draft({ index: 2, tool: 'edit_file_lines', target: undefined }));
        expect(message.toolTrace?.map((trace) => [trace.tool, trace.draft?.lines])).toEqual([['write_file', 9], ['edit_file_lines', 3]]);
        expect(message.toolTrace?.[0].draft?.target).toBe('/a.md');
    });

    it('is replaced by the call when it starts, first draft of that tool and step first', () => {
        let message = withToolDraft(answering(), draft());
        message = withToolDraft(message, draft({ index: 2, target: '/b.md' }));
        const started = withoutDraftOf(message, 'write_file', 1);
        expect(started.toolTrace?.map((trace) => trace.draft?.target)).toEqual(['/b.md']);
        // Another step's, or another tool's, draft is left alone.
        expect(withoutDraftOf(message, 'write_file', 2)).toBe(message);
        expect(withoutDraftOf(message, 'edit_file_lines', 1)).toBe(message);
    });

    it('goes when the turn ends without its call having started', () => {
        const message = withToolDraft(answering({ toolTrace: [{ type: 'tool_start', tool: 'read_file' }] }), draft());
        expect(withoutDrafts(message).toolTrace?.map((trace) => trace.type)).toEqual(['tool_start']);
        expect(withoutDrafts(answering())).toEqual(answering());
    });
});
