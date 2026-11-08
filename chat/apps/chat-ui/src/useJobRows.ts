/**
 * What a job's row in the chat shows: what kind of job it is, how far it got
 * and, once done, what it made (the outputs are drawn under the row,
 * chat-media-output-and-noise-2026-10-28.md).
 *
 * The row used to look the job up only in the transfer widget's list and
 * draw "Pending · 0%" when it was not there. Since PA-196 the widget drops a
 * job 3 s after it succeeds, and a conversation opened again later has none
 * of its jobs in the list, so a finished job went back to looking like one
 * that never started (PA-287). This keeps the last state seen of every
 * finished job, and asks the server once about the jobs of a conversation
 * that is opened: one still running goes back to the widget, which follows
 * it; a finished one is remembered here; one the server no longer has (it
 * restarted, or the job expired) is shown as such.
 */

import { useCallback, useMemo, useRef, useState } from 'react';
import { isActiveState } from './jobState';
import type { ChatJobKind, ChatJobOutput, ChatJobState, ChatJob } from '@sskrc/chat-types/chatJobs';
import { useChatHost, type ChatHostJobs } from './chatHost';
import type { Message } from './chatTypes';

/** A job's row: `gone` when the server has no record of it, `unknown` while it is being asked. */
export type JobRow =
    | {
        kind: 'known';
        state: ChatJobState;
        progress: number;
        stage: string | null;
        jobKind: ChatJobKind;
        sourceName: string | null;
        outputs: ChatJobOutput[];
        error: string | null;
    }
    | { kind: 'gone' }
    | { kind: 'unknown' };

/** The ids of the jobs a thread's tool cards show. */
export const jobIdsIn = (messages: Message[]): string[] => {
    const ids = new Set<string>();
    messages.forEach((message) => {
        (message.toolTrace || []).forEach((trace) => {
            (trace.jobs || []).forEach((job) => {
                const id = String(job.job_id || '').trim();
                if (id) ids.add(id);
            });
        });
    });
    return Array.from(ids);
};

/** The row for a job from what is known of it: followed by the widget, or last seen finished. */
const jobRow = (job: ChatJob | 'gone' | undefined): JobRow => {
    if (job === 'gone') return { kind: 'gone' };
    if (!job) return { kind: 'unknown' };
    const progress = job.state === 'completed' ? 100 : Math.max(0, Math.min(100, job.progress ?? 0));
    return {
        kind: 'known',
        state: job.state,
        progress,
        stage: job.stage,
        jobKind: job.kind,
        sourceName: job.source_name,
        outputs: job.outputs ?? [],
        error: job.error,
    };
};

/** The jobs of an app that follows none (`ChatHost.jobs` not given): no row is drawn (`ToolTraceView`), and none is asked about. */
const NO_JOBS: ChatHostJobs = { list: [], track: () => {}, look: () => Promise.resolve('gone') };

export const useJobRows = () => {
    const { list: jobs, track, look } = useChatHost().jobs ?? NO_JOBS;
    const [finished, setFinished] = useState<Record<string, ChatJob | 'gone'>>({});
    // The widget's list as of the last render: a job that finished in it is
    // remembered before the widget lets it go.
    const [seenJobs, setSeenJobs] = useState(jobs);
    if (seenJobs !== jobs) {
        setSeenJobs(jobs);
        const done = jobs.filter((job) => !isActiveState(job.state) && finished[job.id] !== job);
        if (done.length > 0) {
            setFinished((previous) => ({ ...previous, ...Object.fromEntries(done.map((job) => [job.id, job])) }));
        }
    }

    const asked = useRef(new Set<string>());
    /** Ask the server, once per job and mount, about the jobs of a conversation just opened. */
    const lookUp = useCallback((jobIds: string[]) => {
        jobIds.forEach((id) => {
            if (asked.current.has(id)) return;
            asked.current.add(id);
            void look(id)
                .then((job) => {
                    if (job === 'gone') {
                        setFinished((previous) => ({ ...previous, [id]: 'gone' }));
                    } else if (isActiveState(job.state)) {
                        // Followed again, but not downloaded here: the page
                        // that started it did.
                        track(job, { downloaded: true });
                    } else {
                        setFinished((previous) => ({ ...previous, [id]: job }));
                    }
                })
                .catch(() => {
                    // The network or the server: the next open asks again.
                    asked.current.delete(id);
                });
        });
    }, [track, look]);

    const rowFor = useCallback((jobId: string): JobRow => (
        jobRow(jobs.find((job) => job.id === jobId) ?? finished[jobId])
    ), [finished, jobs]);

    // One object while the jobs stand still: the chat's message rows are
    // memoized and take it as a prop.
    return useMemo(() => ({ rowFor, lookUp }), [lookUp, rowFor]);
};
