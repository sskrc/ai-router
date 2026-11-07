import { describe, expect, it } from 'vitest';
import type { ToolTraceItem } from '../chatTypes';
import { callEntries } from '../traceTimeline';

// ai-router-2026-11-01.md A4: the reads of one reply run together, so the
// stream carries the starts first and the results after, in the order of the
// calls. The screen joins a call's start and result by `call_id`, so each call
// is one line whichever order they come in.

const start = (tool: string, callId: string, detail: string): ToolTraceItem => ({ type: 'tool_start', tool, call_id: callId, label: tool, detail });
const result = (tool: string, callId: string, summary: string): ToolTraceItem => ({ type: 'tool_result', tool, call_id: callId, summary });
const failure = (tool: string, callId: string, error: string): ToolTraceItem => ({ type: 'tool_error', tool, call_id: callId, error });

const lines = (traces: ToolTraceItem[]) => callEntries(traces).map((entry) => (entry.kind === 'call' ? entry.trace : undefined));

describe('reads that ran together', () => {
    it('are one line each, in the order of the calls, with the arguments of their starts', () => {
        const drawn = lines([
            start('read_file', 'c1', '/a'), start('read_file', 'c2', '/b'), start('grep_files', 'c3', 'x'),
            result('read_file', 'c1', '1 行'), result('read_file', 'c2', '2 行'), failure('grep_files', 'c3', '見つからない'),
        ]);
        expect(drawn.map((trace) => trace?.call_id)).toEqual(['c1', 'c2', 'c3']);
        expect(drawn.map((trace) => trace?.type)).toEqual(['tool_result', 'tool_result', 'tool_error']);
        expect(drawn.map((trace) => trace?.detail)).toEqual(['/a', '/b', 'x']);
    });

    it('leave the ones still running as their starts, beside the ones that are done', () => {
        const drawn = lines([
            start('read_file', 'c1', '/a'), start('read_file', 'c2', '/b'), start('read_file', 'c3', '/c'),
            result('read_file', 'c1', '1 行'), result('read_file', 'c2', '2 行'),
        ]);
        // In the order of the calls, not the order they ended in: the one still running is not above the done ones.
        expect(drawn.map((trace) => `${trace?.call_id}:${trace?.type}`)).toEqual(['c1:tool_result', 'c2:tool_result', 'c3:tool_start']);
    });

    it('keep the order of the calls when a later one ends first', () => {
        const drawn = lines([
            start('read_file', 'c1', '/a'), start('read_file', 'c2', '/b'),
            result('read_file', 'c2', '2 行'),
        ]);
        expect(drawn.map((trace) => `${trace?.call_id}:${trace?.type}`)).toEqual(['c1:tool_start', 'c2:tool_result']);
    });
});
