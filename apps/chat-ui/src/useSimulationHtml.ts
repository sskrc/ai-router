import { useEffect, useState } from 'react';
import { fetchAttachmentText } from './chatSessionsApi';
import { useChatTransport } from './chatTransport';

/** The most a page may be: the tool's limit and the frame's own (simulation-frame.html). */
export const SIMULATION_MAX_CHARS = 200 * 1024;

export type SimulationHtml =
    | { status: 'idle' }
    | { status: 'loading' }
    | { status: 'ready'; html: string }
    | { status: 'error' };

/** A page the server gives, or why not: gone, or past the frame's limit. */
export const checkSimulationHtml = (text: string | null): SimulationHtml =>
    text !== null && text.length > 0 && text.length <= SIMULATION_MAX_CHARS
        ? { status: 'ready', html: text }
        : { status: 'error' };

/**
 * The page of a simulation (`create_simulation`), read from the
 * conversation's attachments once it is wanted: to run it or to show its
 * source. The conversation keeps only the id; the page is never read before
 * someone asks.
 */
export const useSimulationHtml = (attachmentId: string, wanted: boolean): SimulationHtml => {
    const transport = useChatTransport();
    const [loaded, setLoaded] = useState<{ id: string; page: SimulationHtml } | null>(null);
    useEffect(() => {
        if (!wanted || loaded?.id === attachmentId) return undefined;
        let cancelled = false;
        void fetchAttachmentText(transport, attachmentId).then((text) => {
            if (!cancelled) setLoaded({ id: attachmentId, page: checkSimulationHtml(text) });
        });
        return () => {
            cancelled = true;
        };
    }, [attachmentId, wanted, loaded?.id, transport]);
    if (loaded?.id === attachmentId) return loaded.page;
    return wanted ? { status: 'loading' } : { status: 'idle' };
};
