/**
 * The tool trace as the screen draws it (chat-tool-trace-quiet-2026-10-28.md):
 * one line per call, and runs of plain lines folded into one.
 *
 * The stream keeps a call's `tool_start` and its `tool_result` as two items
 * (the details panel and the stored trace read both). Here the start lends
 * the settled item what only it carries (the arguments line, the code) and
 * is not drawn.
 */

import { CHAT_TOOLS } from '@sskrc/chat-types/chatTools';
import type { ChatHostTool, ChatTools } from './chatHost';
import type { ToolTraceItem } from './chatTypes';
import { drawnSearchImages, generatedFilesOf } from './chatMessages';
import type { ChatPictures } from './chatImagePolicy';
import { wordsLanguage } from './hostWords';

/**
 * What the chat knows of a tool: the app's own (`ChatHost.tools`), else
 * AI-Router's (`CHAT_TOOLS`). Undefined for a tool of neither (an MCP server's).
 */
export const toolInfo = (name: string, tools: ChatTools = {}): ChatHostTool | undefined => (
    (Object.hasOwn(tools, name) ? tools[name] : undefined) ?? (Object.hasOwn(CHAT_TOOLS, name) ? CHAT_TOOLS[name] : undefined)
);

/** What the trace draws: an item as it is, a call's line, or a run of lines folded into one. */
export type TimelineEntry =
    | { kind: 'item'; trace: ToolTraceItem; index: number }
    | { kind: 'call'; trace: ToolTraceItem; index: number }
    | { kind: 'run'; entries: TimelineEntry[]; index: number };

/**
 * Plain lines in a row fold into one when there are this many, two calls
 * or more among them. One call is already one line: folding it with the
 * thinking around it would only hide the thinking.
 */
const RUN_MIN_LINES = 3;
const RUN_MIN_CALLS = 2;

const settles = (trace: ToolTraceItem) => trace.type === 'tool_result' || trace.type === 'tool_error';
const isCall = (trace: ToolTraceItem) => trace.type === 'tool_start' || settles(trace);

/**
 * The trace's items with each call as one line: its result once it has
 * one, its start while it runs, in the place its start had. A `task` call
 * whose sub-agents have cards is drawn by those cards.
 */
export const callEntries = (traces: ToolTraceItem[]): TimelineEntry[] => {
    const settled = new Set(traces.filter((trace) => trace.call_id && settles(trace)).map((trace) => trace.call_id));
    const delegated = new Set(traces.filter((trace) => trace.type === 'subagent' && trace.call_id).map((trace) => trace.call_id));
    // A call that has settled keeps the place its start had, so the calls of
    // one reply that ran together stay in the order they were made in while
    // some of them are still running (ai-router-finishing-2026-11-01.md).
    const starts = new Map<string, { trace: ToolTraceItem; slot: number }>();
    const entries: (TimelineEntry | undefined)[] = [];
    traces.forEach((trace, index) => {
        if (!isCall(trace)) {
            entries.push({ kind: 'item', trace, index });
            return;
        }
        const callId = trace.call_id;
        if (callId && delegated.has(callId)) return;
        if (trace.type === 'tool_start' && callId && settled.has(callId)) {
            starts.set(callId, { trace, slot: entries.length });
            entries.push(undefined);
            return;
        }
        const start = callId ? starts.get(callId) : undefined;
        const entry: TimelineEntry = {
            kind: 'call',
            index,
            trace: start
                ? { ...trace, label: trace.label || start.trace.label, detail: trace.detail || start.trace.detail, code: trace.code || start.trace.code }
                : trace,
        };
        if (start) entries[start.slot] = entry;
        else entries.push(entry);
    });
    return entries.filter((entry): entry is TimelineEntry => entry !== undefined);
};

/**
 * Where an operation stands: waiting for the click or running after it, or
 * settled. A question (`ask_user`) settles as `answered` or `skipped`.
 */
export type OperationStatus = 'pending' | 'executing' | 'executed' | 'rejected' | 'error' | 'answered' | 'skipped';

/**
 * The status of the operation a call carries, if it carries one. Only one
 * waiting for the user (or running on their click) is drawn as a card; a
 * settled one is its call's line (chat-media-output-and-noise-2026-10-28.md).
 */
export const operationStatus = (trace: ToolTraceItem): OperationStatus | undefined => {
    if (!trace.pending_operation && !trace.operation_result && !trace.operation_error) return undefined;
    return trace.operation_status
        ?? (trace.operation_result ? 'executed' : trace.operation_error ? 'error' : 'pending');
};

export const awaitsUser = (status: OperationStatus | undefined): boolean => status === 'pending' || status === 'executing';

/** What the screen draws under a call that depends on the app: the jobs, in an app that follows them (`ChatHost.jobs`). */
export interface DrawnUnderCalls {
    jobs?: boolean;
}

/**
 * A line with nothing under it but what its toggle opens: a thinking line,
 * or a finished call that left no picture, file, job or card to show. An
 * operation that ran is one; one waiting, refused or failed says so under
 * its line. A call's jobs are something to show only where they are drawn
 * (`drawn.jobs`, the default).
 */
export const isPlainLine = (entry: TimelineEntry, pictures: ChatPictures, tools: ChatTools = {}, drawn: DrawnUnderCalls = {}): boolean => {
    if (entry.kind === 'run') return false;
    const { trace } = entry;
    if (entry.kind === 'item') return trace.type === 'thinking' && Boolean(trace.content?.trim());
    if (trace.type === 'tool_start' || toolInfo(trace.tool, tools)?.job) return false;
    const operation = operationStatus(trace);
    const jobs = drawn.jobs !== false && Boolean(trace.jobs?.length);
    return !(trace.figures?.length || drawnSearchImages(trace, pictures).length > 0 || jobs || trace.simulation
        || generatedFilesOf(trace).length > 0
        || (operation && operation !== 'executed'));
};

/**
 * Runs of plain lines (RUN_MIN_LINES, RUN_MIN_CALLS), as one entry each.
 * While the turn streams, the run at the end stays open: it is what the
 * model is doing now.
 */
export const foldRuns = (entries: TimelineEntry[], live: boolean, pictures: ChatPictures, tools: ChatTools = {}, drawn: DrawnUnderCalls = {}): TimelineEntry[] => {
    const out: TimelineEntry[] = [];
    let run: TimelineEntry[] = [];
    const flush = (atEnd: boolean) => {
        const folds = run.length >= RUN_MIN_LINES
            && run.filter((entry) => entry.kind === 'call').length >= RUN_MIN_CALLS
            && !(atEnd && live);
        if (folds) out.push({ kind: 'run', entries: run, index: run[0].index });
        else out.push(...run);
        run = [];
    };
    for (const entry of entries) {
        if (isPlainLine(entry, pictures, tools, drawn)) {
            run.push(entry);
            continue;
        }
        flush(false);
        out.push(entry);
    }
    flush(true);
    return out;
};

/**
 * What a folded run's line says: how many calls, how many failed, the tools
 * (the first call of each, which names it) and how long they took.
 */
export const runSummary = (entries: TimelineEntry[]) => {
    const calls = entries.flatMap((entry) => (entry.kind === 'call' ? [entry.trace] : []));
    return {
        calls: calls.length,
        failed: calls.filter((trace) => trace.type === 'tool_error' || operationStatus(trace) === 'error').length,
        tools: calls.filter((trace, index) => calls.findIndex((other) => other.tool === trace.tool) === index),
        durationMs: calls.reduce((sum, trace) => sum + (trace.duration_ms ?? 0), 0),
    };
};

/**
 * The name a known tool is shown by: the app's own words for its tool (`ChatHost.tools`
 * `labels`, in the language of the screen), else the chat's translation for a tool of
 * AI-Router. Null for the others (an MCP server's), which go by the name the server sent.
 */
export const toolLabel = (tool: string, tools: ChatTools, language: string, t: (key: string) => string): string | null => {
    const own = Object.hasOwn(tools, tool) ? tools[tool] : undefined;
    if (own) return own.labels?.[wordsLanguage(language)] ?? null;
    return Object.hasOwn(CHAT_TOOLS, tool) ? t(`chat.tools.${tool}`) : null;
};

/** A call's time: milliseconds under a second, then seconds to one place. */
export const durationText = (ms: number): { key: 'chat.toolTrace.durationMs' | 'chat.toolTrace.durationSeconds'; value: string } => (
    ms < 1000
        ? { key: 'chat.toolTrace.durationMs', value: String(Math.round(ms)) }
        : { key: 'chat.toolTrace.durationSeconds', value: (ms / 1000).toFixed(1) }
);
