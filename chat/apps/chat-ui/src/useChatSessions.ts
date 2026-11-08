/**
 * The conversation list and which one is open.
 *
 * Split out of `AIChat.tsx` (3,365 lines) rather than added to it: the
 * component already owns the turn, the composer and the trace rendering, and
 * the list is a self-contained piece of state with its own requests.
 *
 * The chat has two mount points — the tab and the preview's Ctrl+L side
 * panel. Each opens on a new conversation (an empty one is reused) and can
 * switch to any other from the list.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ChatSessionPatch, ChatSessionSummary } from './chatSessionsApi';
import { useChatTransport } from './chatTransport';

export interface UseChatSessions {
    sessions: ChatSessionSummary[];
    activeId: string | null;
    /** False until the first listing has come back. */
    ready: boolean;
    error: string | null;
    select: (id: string) => void;
    startNew: (modelId?: string | null) => Promise<string | null>;
    rename: (id: string, title: string) => Promise<void>;
    setPinned: (id: string, pinned: boolean) => Promise<void>;
    setModel: (id: string, modelId: string | null) => Promise<void>;
    remove: (id: string) => Promise<void>;
    /** Pull the list again — after a turn renames or reorders it. */
    refresh: () => Promise<void>;
    /** Apply a title the running turn just assigned, without a round trip. */
    noteTitle: (id: string, title: string) => void;
}

export const useChatSessions = (enabled: boolean): UseChatSessions => {
    const transport = useChatTransport();
    const [sessions, setSessions] = useState<ChatSessionSummary[]>([]);
    const [activeId, setActiveId] = useState<string | null>(null);
    const [ready, setReady] = useState(false);
    const [error, setError] = useState<string | null>(null);
    // Two mounts of the chat can run this effect at once; only the newest
    // request is allowed to set state.
    const loadSeqRef = useRef(0);
    // The conversation being made, while it is: a second ask shares it.
    const creatingRef = useRef<Promise<string | null> | null>(null);
    // The user's choices of a conversation (one picked from the list, a new
    // one, a message sent before one was open), counted: a conversation made
    // earlier opens only if no choice came while it was made.
    const choiceRef = useRef(0);

    const refresh = useCallback(async () => {
        const seq = ++loadSeqRef.current;
        try {
            const listed = await transport.listSessions();
            if (loadSeqRef.current !== seq) return;
            setSessions(listed);
            setError(null);
        } catch (cause) {
            if (loadSeqRef.current !== seq) return;
            setError(cause instanceof Error ? cause.message : String(cause));
        }
    }, [transport]);

    /**
     * Ask the server for a new conversation, one at a time: a double click on
     * "new chat", or a message sent while the chat opens on one, gets the one
     * being made rather than leaving another empty one behind (the server
     * sweeps them, but not right away).
     */
    const create = useCallback((modelId?: string | null): Promise<string | null> => {
        creatingRef.current ??= (async () => {
            try {
                const created = await transport.createSession(modelId ?? null);
                setSessions((previous) => [created, ...previous]);
                return created.id;
            } catch (cause) {
                setError(cause instanceof Error ? cause.message : String(cause));
                return null;
            } finally {
                creatingRef.current = null;
            }
        })();
        return creatingRef.current;
    }, [transport]);

    const startNew = useCallback(async (modelId?: string | null) => {
        const choice = ++choiceRef.current;
        const id = await create(modelId);
        // Opened unless the user chose another meanwhile.
        if (id && choiceRef.current === choice) setActiveId(id);
        return id;
    }, [create]);

    // First load: a new conversation. An empty one left by an earlier open is
    // reused, so opening the chat again does not pile up blank conversations.
    // What the user chose while the list or the new one came stays theirs: the
    // list is drawn before the new conversation is made, and a pick from it, or
    // a message sent, is not taken back when the new one arrives.
    useEffect(() => {
        if (!enabled) return;
        let cancelled = false;
        const open = async () => {
            const choice = choiceRef.current;
            let listed: ChatSessionSummary[] = [];
            try {
                listed = await transport.listSessions();
            } catch (cause) {
                if (cancelled) return;
                setError(cause instanceof Error ? cause.message : String(cause));
                setReady(true);
                return;
            }
            if (cancelled) return;
            setSessions(listed);
            const wanted = listed.find((session) => session.message_count === 0);
            if (choiceRef.current === choice && wanted) setActiveId(wanted.id);
            if (choiceRef.current !== choice || wanted) {
                setReady(true);
                return;
            }
            const id = await create();
            if (cancelled) return;
            if (id && choiceRef.current === choice) setActiveId(id);
            setReady(true);
        };
        void open();
        return () => {
            cancelled = true;
        };
    }, [enabled, create, transport]);

    const select = useCallback((id: string) => {
        choiceRef.current += 1;
        setActiveId(id);
    }, []);

    const patch = useCallback(async (id: string, body: ChatSessionPatch) => {
        // Optimistic: the list is the navigation, and a rename that waits for
        // the server reads as a stutter.
        setSessions((previous) =>
            previous.map((session) => (session.id === id ? { ...session, ...body } as ChatSessionSummary : session)),
        );
        try {
            const updated = await transport.patchSession(id, body);
            setSessions((previous) =>
                previous.map((session) => (session.id === id ? updated : session)),
            );
        } catch (cause) {
            setError(cause instanceof Error ? cause.message : String(cause));
            await refresh();
        }
    }, [refresh, transport]);

    const rename = useCallback(
        async (id: string, title: string) => {
            await patch(id, { title: title.trim().slice(0, 200) });
        },
        [patch],
    );

    const setPinned = useCallback(
        async (id: string, pinned: boolean) => {
            await patch(id, { pinned });
        },
        [patch],
    );

    const setModel = useCallback(
        async (id: string, modelId: string | null) => {
            await patch(id, { model_id: modelId });
        },
        [patch],
    );

    const remove = useCallback(async (id: string) => {
        let nextId: string | null = null;
        setSessions((previous) => {
            const remaining = previous.filter((session) => session.id !== id);
            nextId = remaining[0]?.id ?? null;
            return remaining;
        });
        try {
            await transport.deleteSession(id);
        } catch (cause) {
            setError(cause instanceof Error ? cause.message : String(cause));
            await refresh();
            return;
        }
        setActiveId((current) => {
            if (current !== id) return current;
            return nextId;
        });
    }, [refresh, transport]);

    const noteTitle = useCallback((id: string, title: string) => {
        setSessions((previous) =>
            previous.map((session) =>
                session.id === id && !session.title_overridden ? { ...session, title } : session,
            ),
        );
    }, []);

    // Deleting the last conversation leaves nothing to type into.
    useEffect(() => {
        if (!enabled || !ready || activeId || sessions.length > 0) return;
        void startNew();
    }, [enabled, ready, activeId, sessions.length, startNew]);

    return {
        sessions,
        activeId,
        ready,
        error,
        select,
        startNew,
        rename,
        setPinned,
        setModel,
        remove,
        refresh,
        noteTitle,
    };
};
