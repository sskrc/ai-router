// @vitest-environment jsdom
import { act, useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ChatJobState, ChatJob } from '@sskrc/chat-types/chatJobs';
import { jobIdsIn, useJobRows } from '../useJobRows';
import type { JobRow } from '../useJobRows';
import { fakeChatHost } from '../testing/fakeChatHost';
import { WithChatHost } from '../testing/WithChatHost';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const look = vi.fn<(id: string) => Promise<ChatJob | 'gone'>>();

const job = (id: string, state: ChatJobState, progress = 0): ChatJob => ({
    id,
    kind: 'conversion',
    state,
    error: state === 'failed' ? 'codec' : null,
    progress,
    stage: null,
    created_at: 0,
    source_name: 'a.mov',
    outputs: [{ name: 'a.mp4', uuid: null, ready: false }],
    save_to_storage: true,
    warnings: [],
});

/** The hook under a host whose job list the test sets. */
const mount = () => {
    const track = vi.fn();
    const seen: { rowFor: (id: string) => JobRow; lookUp: (ids: string[]) => void } = {
        rowFor: () => ({ kind: 'unknown' }),
        lookUp: () => {},
    };
    const Probe = () => {
        const rows = useJobRows();
        useEffect(() => {
            seen.rowFor = rows.rowFor;
            seen.lookUp = rows.lookUp;
        });
        return null;
    };
    const host = document.createElement('div');
    const root = createRoot(host);
    const render = (jobs: ChatJob[]) => act(() => root.render(
        <WithChatHost host={fakeChatHost({ jobs: { list: jobs, track, look } })}>
            <Probe />
        </WithChatHost>,
    ));
    return { seen, render, track };
};

beforeEach(() => {
    look.mockReset();
});

describe('useJobRows (PA-287)', () => {
    it('keeps a finished job after the widget lets it go', () => {
        const { seen, render } = mount();
        render([job('j1', 'running', 40)]);
        expect(seen.rowFor('j1')).toMatchObject({ kind: 'known', state: 'running', progress: 40, stage: null, jobKind: 'conversion', sourceName: 'a.mov' });
        render([job('j1', 'completed', 100)]);
        // Three seconds later the widget clears the succeeded job.
        render([]);
        expect(seen.rowFor('j1')).toMatchObject({ kind: 'known', state: 'completed', progress: 100, stage: null });
    });

    it('asks the server once about the jobs of a conversation opened again', async () => {
        const { seen, render, track } = mount();
        render([]);
        look.mockImplementation(async (id) => {
            if (id === 'done') return job('done', 'completed', 100);
            if (id === 'failed') return job('failed', 'failed');
            if (id === 'running') return job('running', 'running', 10);
            if (id === 'gone') return 'gone';
            throw new Error('offline');
        });
        expect(seen.rowFor('done')).toEqual({ kind: 'unknown' });
        await act(async () => {
            seen.lookUp(['done', 'failed', 'running', 'gone', 'offline']);
            await Promise.resolve();
        });
        expect(seen.rowFor('done')).toMatchObject({ kind: 'known', state: 'completed', progress: 100, stage: null });
        expect(seen.rowFor('failed')).toMatchObject({ kind: 'known', state: 'failed', progress: 0, stage: null, error: 'codec' });
        expect(seen.rowFor('gone')).toEqual({ kind: 'gone' });
        // Still running: handed to the widget, which follows it, and not
        // downloaded again here.
        expect(track).toHaveBeenCalledWith(expect.objectContaining({ id: 'running' }), { downloaded: true });
        expect(seen.rowFor('offline')).toEqual({ kind: 'unknown' });

        await act(async () => {
            seen.lookUp(['done', 'offline']);
            await Promise.resolve();
        });
        // Answered jobs are not asked again; a failed request is.
        expect(look.mock.calls.map(([id]) => id)).toEqual(['done', 'failed', 'running', 'gone', 'offline', 'offline']);
    });

    it('collects the job ids of the tool cards, whatever the tool', () => {
        expect(jobIdsIn([
            { role: 'user', content: 'convert' },
            { role: 'assistant', content: '', toolTrace: [
                { type: 'tool_result', tool: 'ffmpeg_convert', jobs: [{ job_id: 'a' }, { job_id: 'b' }, { job_id: '' }] },
                { type: 'tool_result', tool: 'image_upscale', jobs: [{ job_id: 'u' }] },
                { type: 'tool_result', tool: 'grep' },
            ] },
            { role: 'assistant', content: '', toolTrace: [{ type: 'tool_result', tool: 'ffmpeg_convert', jobs: [{ job_id: 'a' }] }] },
        ])).toEqual(['a', 'b', 'u']);
    });
});
