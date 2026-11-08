import { useRef } from 'react';
import useEventCallback from '@sskrc/ui-kit/hooks/useEventCallback';
import type { ChatJobKind } from '@sskrc/chat-types/chatJobs';
import { useChatHost, type JobSeed } from './chatHost';

type JobFields = Record<string, unknown>;
const text = (value: unknown) => (typeof value === 'string' ? value : '');
const KINDS: readonly ChatJobKind[] = ['conversion', 'upscale', 'separation', 'dubbing'];
const kindOf = (value: unknown): ChatJobKind => KINDS.find((kind) => kind === value) ?? 'conversion';

/** A job's id. */
export const chatJobId = (job: JobFields) => String(job.job_id || '').trim();

/**
 * A job the chat started (a conversion, an upscale), as the transfer widget
 * follows it from the start. The tool's event and the executed operation
 * name it the same way (`job_id`, `kind`, `output_name`, `source`,
 * `save_to_app`).
 */
export const chatJobSeed = (job: JobFields): JobSeed => ({
    id: chatJobId(job),
    kind: kindOf(job.kind),
    source_name: text(job.source).split('/').pop() || null,
    outputs: text(job.output_name) ? [{ name: text(job.output_name), id: null, ready: false }] : [],
    save_to_app: typeof job.save_to_app === 'boolean' ? job.save_to_app : true,
});

/**
 * The jobs a conversation started, handed to the app's own list of jobs
 * (`ChatHost.jobs`) once each. The list is the whole app's, not the
 * conversation's: a job is followed whichever thread is on screen. The jobs of
 * a conversation opened again are asked about by `useJobRows`. An app that
 * follows no jobs is handed none.
 */
export const useChatJobs = () => {
    const track = useChatHost().jobs?.track;
    const registeredRef = useRef(new Set<string>());

    const registerJobs = useEventCallback((jobs: JobFields[]) => {
        if (!track) return;
        for (const job of jobs) {
            const id = chatJobId(job);
            // The widget gets each job once.
            if (!id || registeredRef.current.has(id)) continue;
            registeredRef.current.add(id);
            track(chatJobSeed(job));
        }
    });

    /** Leaving the conversation: its jobs keep running; the next one starts its own list. */
    const reset = useEventCallback(() => registeredRef.current.clear());

    return { registerJobs, reset };
};
