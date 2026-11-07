import type { CameraWords, LoopEvent, ToolResult } from '@sskrc/ai-router-types/turn';
import { CAMERA_FRAME_MIME } from './cameraCapture';
import type { Message, PresentedFileItem, RunCodeFigure, SearchImageItem, SimulationRef, SourceItem, ToolTraceItem } from './chatTypes';
import {
    mergePresentedFiles,
    mergeSources,
    messageHasTimelineActivity,
    presentedFilesFromUploaded,
} from './chatMessages';

/**
 * What one chat stream event does to the conversation: pure functions from
 * the message being answered (and the event) to the next one. The screen
 * applies them to the last assistant message; the tests drive them directly.
 *
 * The events are the server's own types (`@sskrc/ai-router-types/turn`, made
 * from the loop's Rust), so a field is read as what it is. What the server
 * leaves open (`unknown`: a card, a job's row, a figure) is narrowed here, to
 * the shape the screen draws it by.
 */

/** An event of the stream, narrowed by its `type`. */
type EventOf<Kind extends LoopEvent['type']> = Extract<LoopEvent, { type: Kind }>;
type JsonRecord = Record<string, unknown>;

/** For what the server leaves open (a row of a job, a figure, a search hit): read as what the screen draws it by. */
const str = (value: unknown): string | undefined => (typeof value === 'string' ? value : undefined);
const num = (value: unknown): number | undefined => (typeof value === 'number' ? value : undefined);
const record = (value: unknown): JsonRecord | undefined => (
    value && typeof value === 'object' && !Array.isArray(value) ? value as JsonRecord : undefined
);
const records = (value: unknown): JsonRecord[] | undefined => (
    Array.isArray(value) ? value.filter((item): item is JsonRecord => Boolean(record(item))) : undefined
);

/** The sources and files an answer shows are rows of the app (what a tool found, what it made): the server carries them as they are. */
const sourcesOf = (items: unknown[]): SourceItem[] => (records(items) ?? []) as unknown as SourceItem[];
const presentedFilesOf = (items: unknown[]): PresentedFileItem[] => (records(items) ?? []) as unknown as PresentedFileItem[];

/** A web image result as the search tool reports it (the server puts every engine's under these names). */
const searchImageOf = (value: unknown): SearchImageItem | null => {
    const image = record(value);
    if (!image) return null;
    const imageUrl = str(image.image_url) ?? '';
    const thumbnailUrl = str(image.thumbnail_url) ?? imageUrl;
    if (!imageUrl && !thumbnailUrl) return null;
    const thumbnailId = str(image.thumbnail_id);
    return {
        title: str(image.title),
        image_url: imageUrl || thumbnailUrl,
        thumbnail_url: thumbnailUrl || imageUrl,
        ...(thumbnailId && !thumbnailId.includes('/') ? { thumbnail_id: thumbnailId } : {}),
        page_url: str(image.page_url),
        engine: str(image.engine),
        category: str(image.category),
    };
};

/** The simulation a `create_simulation` result names, if it names one. */
const simulationOf = (value: unknown): SimulationRef | undefined => {
    const item = record(value);
    const id = str(item?.id);
    if (!item || !id) return undefined;
    return { id, title: str(item.title) ?? '', size: num(item.size) ?? 0 };
};

/** Files a result filed in the conversation (a code run's figures, a generation's output). */
export const filesOf = (value: unknown): RunCodeFigure[] | undefined => (Array.isArray(value)
    ? value.filter((file): file is RunCodeFigure => Boolean(record(file)) && typeof (file as JsonRecord).id === 'string')
    : undefined);

/** The trace card of a `tool_start`. */
export const traceItemFromStart = (event: EventOf<'tool_start'>): ToolTraceItem => ({
    type: 'tool_start',
    tool: event.tool || 'tool',
    call_id: event.call_id,
    step: event.step,
    agent_id: event.agent_id || undefined,
    label: event.label,
    detail: event.detail,
});

/** The trace card of a `tool_result` / `tool_error`. */
export const traceItemFromResult = (event: ToolResult): ToolTraceItem => {
    const pending = record(event.pending_operation);
    const result = record(event.operation_result);
    return {
        type: event.type,
        tool: event.tool || 'tool',
        call_id: event.call_id,
        step: event.step,
        agent_id: event.agent_id || undefined,
        auto_approved: event.auto_approved || undefined,
        detail: event.detail,
        content: event.content,
        summary: event.summary,
        error: event.error,
        duration_ms: event.duration_ms,
        source_count: event.source_count,
        file_count: event.file_count,
        unit_count: event.unit_count,
        mode: event.mode,
        job_id: event.job_id,
        source_uuid: event.source_uuid,
        source_path: event.source_path,
        source_label: event.source_label,
        model_id: event.model_id,
        scale: event.scale,
        output_filename: event.output_filename,
        target_format: event.target_format,
        save_to_storage: event.save_to_storage,
        jobs: records(event.jobs),
        uploaded: records(event.uploaded),
        uploaded_count: event.uploaded_count,
        pending_operation: pending,
        operation_result: result,
        operation_status: pending ? 'pending' : (result ? 'executed' : undefined),
        code: event.code,
        simulation: simulationOf(event.simulation),
        figures: filesOf(event.figures),
        generated: filesOf(event.generated),
        images: event.images?.map(searchImageOf).filter((image): image is SearchImageItem => image !== null),
    };
};

/**
 * A `task` sub-agent's own card, created on `subagent_start` (or on its first
 * tool event, if that arrives first) and settled on `subagent_done`.
 */
export const upsertSubagent = (message: Message, event: EventOf<'subagent_start' | 'subagent_done'>): Message => {
    const agentId = event.agent_id;
    if (!agentId) return message;
    const toolTrace = [...(message.toolTrace || [])];
    const index = toolTrace.findIndex((trace) => trace.type === 'subagent' && trace.agent_id === agentId);
    const existing = index >= 0 ? toolTrace[index] : undefined;
    // What only the end says: the start has none of it, and keeps what it knew.
    const done = event.type === 'subagent_done' ? event : undefined;
    const next: ToolTraceItem = {
        type: 'subagent',
        tool: 'task',
        agent_id: agentId,
        label: event.description || existing?.label || 'task',
        step: event.step ?? existing?.step,
        call_id: event.call_id ?? existing?.call_id,
        children: existing?.children || [],
        duration_ms: done?.duration_ms ?? existing?.duration_ms,
        subagent: {
            description: event.description || existing?.subagent?.description || '',
            agent: event.agent || existing?.subagent?.agent || 'explore',
            model_id: event.model_id || existing?.subagent?.model_id || '',
            model_label: event.model_label || existing?.subagent?.model_label || '',
            status: done ? (done.error ? 'error' : 'done') : 'running',
            report: done?.report ?? existing?.subagent?.report,
            steps: done?.steps ?? existing?.subagent?.steps,
            tool_calls: done?.tool_calls ?? existing?.subagent?.tool_calls,
            error: done?.error ?? existing?.subagent?.error,
            pending: done?.pending === true || existing?.subagent?.pending === true,
        },
    };
    if (index >= 0) toolTrace[index] = next;
    else toolTrace.push(next);
    return { ...message, toolTrace };
};

/** A sub-agent's tool event, filed under its card (made here if its start has not arrived). */
export const appendChildTrace = (message: Message, agentId: string, agentLabel: string, child: ToolTraceItem): Message => {
    const toolTrace = [...(message.toolTrace || [])];
    let index = toolTrace.findIndex((trace) => trace.type === 'subagent' && trace.agent_id === agentId);
    if (index < 0) {
        toolTrace.push({
            type: 'subagent',
            tool: 'task',
            agent_id: agentId,
            label: agentLabel || 'task',
            children: [],
            subagent: { description: agentLabel, agent: 'explore', model_id: '', model_label: '', status: 'running' },
        });
        index = toolTrace.length - 1;
    }
    const parent = toolTrace[index];
    toolTrace[index] = { ...parent, children: [...(parent.children || []), child] };
    return { ...message, toolTrace };
};

/**
 * A thinking chunk: it grows the step's thinking card, or starts one for a
 * new step. The card is the one place the streamed thinking is kept: it
 * used to be joined into the raw details as well, twice the text for every
 * chunk (chat-history-light-2026-10-23.md).
 */
export const appendThinkingChunk = (message: Message, chunk: string, step: number | undefined, label: string): Message => {
    const toolTrace = [...(message.toolTrace || [])];
    const lastIndex = toolTrace.length - 1;
    const lastTrace = lastIndex >= 0 ? toolTrace[lastIndex] : undefined;
    if (lastTrace?.type === 'thinking' && lastTrace.step === step) {
        toolTrace[lastIndex] = { ...lastTrace, content: `${lastTrace.content || ''}${chunk}` };
    } else {
        toolTrace.push({ type: 'thinking', tool: 'thinking', label, step, content: chunk });
    }
    return { ...message, toolTrace };
};

/** The turn's closing `metadata`: the sources and files the answer shows. */
export const applyMetadata = (message: Message, event: EventOf<'metadata'>): Message => ({
    ...message,
    sources: mergeSources(message.sources, sourcesOf(event.sources)),
    presentedFiles: mergePresentedFiles(message.presentedFiles, presentedFilesOf(event.presented_files)),
});

/** The latest line a long tool (a transcription) reported, on its running card. */
export const withToolProgress = (message: Message, callId: string, line: string): Message => ({
    ...message,
    toolTrace: (message.toolTrace || []).map((trace) => (
        trace.type === 'tool_start' && trace.call_id === callId ? { ...trace, progress: line } : trace
    )),
});

/**
 * A file the model is writing (`tool_draft`): its card grows with the lines
 * so far, one card per call of the step.
 */
export const withToolDraft = (message: Message, event: EventOf<'tool_draft'>): Message => {
    const { index, tool, step } = event;
    if (!tool) return message;
    const draft = { index, lines: event.lines, bytes: event.bytes, target: event.target || undefined };
    const toolTrace = [...(message.toolTrace || [])];
    const at = toolTrace.findIndex((trace) => trace.type === 'tool_draft' && trace.step === step && trace.draft?.index === index);
    const next: ToolTraceItem = { type: 'tool_draft', tool, label: tool, step, draft };
    if (at >= 0) toolTrace[at] = next;
    else toolTrace.push(next);
    return { ...message, toolTrace };
};

/**
 * The call's own card has come (`tool_start`): the draft of it goes. The
 * calls of a step start in the order the model wrote them, so it is the
 * first draft of that step for that tool.
 */
export const withoutDraftOf = (message: Message, tool: string, step: number | undefined): Message => {
    const trace = message.toolTrace || [];
    const at = trace.findIndex((item) => item.type === 'tool_draft' && item.tool === tool && item.step === step);
    return at < 0 ? message : { ...message, toolTrace: trace.filter((_, index) => index !== at) };
};

/** Drafts whose call never started (its arguments did not parse) go when the turn ends. */
export const withoutDrafts = (message: Message): Message => (
    (message.toolTrace || []).some((item) => item.type === 'tool_draft')
        ? { ...message, toolTrace: (message.toolTrace || []).filter((item) => item.type !== 'tool_draft') }
        : message
);

/** What the turn is waiting on before its first word (a queue, a model loading or downloading). */
export const withStatus = (message: Message, event: EventOf<'status'>): Message => {
    const total = event.total !== undefined && event.total > 0 ? event.total : null;
    return {
        ...message,
        statusStage: event.stage,
        statusDetail: event.detail,
        statusProgress: total === null ? undefined : { completed: event.completed ?? 0, total },
        statusAhead: event.ahead,
    };
};

/** A file the tool made or downloaded, and sources it found, on the message as they come. */
export const withEventFilesAndSources = (message: Message, event: ToolResult): Message => {
    let next = message;
    if (event.type === 'tool_result' && event.auto_approved && event.uploaded) {
        // A download that ran without a click reports its files on the
        // event; the click path builds the same cards when it executes.
        const uploaded = presentedFilesFromUploaded(event.uploaded);
        if (uploaded.length > 0) next = { ...next, presentedFiles: mergePresentedFiles(next.presentedFiles, uploaded) };
    }
    if (event.presented_files && event.presented_files.length > 0) {
        next = { ...next, presentedFiles: mergePresentedFiles(next.presentedFiles, presentedFilesOf(event.presented_files)) };
    }
    if (event.sources && event.sources.length > 0) {
        next = { ...next, sources: mergeSources(next.sources, sourcesOf(event.sources)) };
    }
    return next;
};

/**
 * The server wrote this turn's rows (`session`): the newest unnumbered
 * assistant and user messages get the numbers editing a message needs, and
 * the answer the row that took the turn (`rowId`).
 */
export const numberTurnRows = (
    messages: Message[],
    userSeq: number | undefined,
    assistantSeq: number | undefined,
    camera?: CameraWords,
    rowId?: string,
): Message[] => {
    const next = [...messages];
    for (let index = next.length - 1; index >= 0; index -= 1) {
        if (next[index].role === 'assistant' && next[index].seq === undefined) {
            next[index] = { ...next[index], seq: assistantSeq, rowId };
            continue;
        }
        if (next[index].role === 'user' && next[index].seq === undefined) {
            next[index] = { ...next[index], seq: userSeq, attachments: withCameraWords(next[index].attachments, camera) };
            break;
        }
    }
    return next;
};

/** The camera marker of `attachments` under the server's id, holding the words it kept. */
const withCameraWords = (attachments: Message['attachments'], camera: CameraWords | undefined): Message['attachments'] =>
    camera && attachments
        ? attachments.map((attachment) =>
            attachment.mime === CAMERA_FRAME_MIME ? { ...attachment, id: camera.id, content: camera.words } : attachment)
        : attachments;

/** The `camera` field of a `session` event: what the frame showed counts only when it showed words. */
export const cameraWordsFromEvent = (camera: CameraWords | undefined): CameraWords | undefined => (camera?.words ? camera : undefined);

/** A turn stopped (here, or as the request went out): what streamed stays, marked stopped. */
export const markStopped = (message: Message, stoppedText: string): Message => ({
    ...message,
    content: message.content || (messageHasTimelineActivity(message) ? '' : stoppedText),
    isStreaming: false,
});

/** "Downloading the model... 42% (1.1 GB / 2.6 GB)"; bytes are per blob, as `ollama pull` shows them. */
export const downloadStageLabel = (
    progress: Message['statusProgress'],
    label: string,
    formatBytes: (bytes: number) => string,
): string => {
    if (!progress) return label;
    const percent = Math.min(100, Math.floor((progress.completed / progress.total) * 100));
    return `${label} ${percent}% (${formatBytes(progress.completed)} / ${formatBytes(progress.total)})`;
};
