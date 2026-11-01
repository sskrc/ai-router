import { useRef } from 'react';
import useEventCallback from '@rag-system/ui-kit/hooks/useEventCallback';
import type { JobKind } from '@rag-system/ai-types/userJobs';
import { useChatHost, type JobSeed } from './chatHost';

type JobFields = Record<string, unknown>;
const text = (value: unknown) => (typeof value === 'string' ? value : '');
const KINDS: readonly JobKind[] = ['conversion', 'upscale', 'separation', 'image-generation', 'music-generation', 'dubbing'];
const kindOf = (value: unknown): JobKind => KINDS.find((kind) => kind === value) ?? 'conversion';

/** A job's id. */
export const chatJobId = (job: JobFields) => String(job.job_id || '').trim();

/**
 * A job the chat started (a conversion, an upscale), as the transfer widget
 * follows it from the start. The tool's event and the executed operation
 * name it the same way (`job_id`, `kind`, `output_name`, `source`).
 */
export const chatJobSeed = (job: JobFields): JobSeed => ({
    id: chatJobId(job),
    kind: kindOf(job.kind),
    source_name: text(job.source).split('/').pop() || null,
    outputs: text(job.output_name) ? [{ name: text(job.output_name), uuid: null, ready: false }] : [],
    save_to_storage: typeof job.save_to_storage === 'boolean' ? job.save_to_storage : true,
});

/**
 * The jobs a conversation started, handed to the app-wide transfer widget
 * once each. The widget is the whole app's, not the conversation's: a job is
 * followed whichever thread is on screen. The jobs of a conversation opened
 * again are asked about by `useJobRows`.
 */
export const useChatJobs = () => {
    const { track } = useChatHost().jobs;
    const registeredRef = useRef(new Set<string>());

    const registerJobs = useEventCallback((jobs: JobFields[]) => {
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
