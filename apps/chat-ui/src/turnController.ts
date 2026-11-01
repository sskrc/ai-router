/**
 * Which conversation the chat is showing, and the turn this mount reads.
 *
 * The turn used to be loose refs (the AbortController, the conversation id,
 * a load counter), and work that finished after the user had moved on wrote
 * into whatever was on screen by then. An approval executed in conversation
 * A drew its result and its continuation into B, and the continuation left
 * the conversation id pointing at A, so editing a message in B truncated A
 * on the server (PA-195). Work that awaits now takes a stamp of the view it
 * started in and draws only while that view is still the one shown.
 *
 * It also holds, per conversation, the server-side clean-up a next message
 * has to wait for: a turn that was stopped winding down, an edit's truncate
 * (PA-194).
 *
 * Plain object, no React: the component keeps one per mount.
 */

import type { StreamedAnswer } from './chatMessages';

/** Where the screen was when some work started. */
export interface ViewStamp {
    readonly sessionId: string | null;
    /**
     * Bumped on every switch, so A → B → A is not the A the work started
     * in: what it would draw was loaded again since.
     */
    readonly generation: number;
}

/** A turn this mount reads: one it sent, or one already running that it joined. */
export interface ChatTurn extends ViewStamp {
    readonly sessionId: string;
    readonly joined: boolean;
    /** Aborts the reading only; the server's turn runs on. */
    readonly controller: AbortController;
    /** The answer as streamed so far, draft tokens included. */
    readonly answer: { current: StreamedAnswer };
    /** Settles when the turn finishes or this mount stops reading it. */
    readonly ended: Promise<void>;
}

export interface ChatTurnController {
    view(): ViewStamp;
    /**
     * The screen moves to `sessionId` (or to nothing). The turn being read
     * is left: its reading is aborted and nothing it still delivers is drawn.
     */
    show(sessionId: string | null): ViewStamp;
    /** Whether the screen still shows what it showed at `stamp`. */
    isShowing(stamp: ViewStamp): boolean;
    current(): ChatTurn | null;
    /** Start reading a turn in the conversation on screen. */
    begin(sessionId: string, options?: { content?: string; joined?: boolean }): ChatTurn;
    /** Whether what `turn` delivers may still be drawn. */
    isLive(turn: ChatTurn): boolean;
    /** `turn` ended by itself. True when it was still the one being read. */
    finish(turn: ChatTurn): boolean;
    /** Stop reading the current turn (stop, edit, unmount). Returns it, if any. */
    leave(): ChatTurn | null;
    /**
     * Server-side work on `sessionId` that the next message must wait for:
     * a stopped turn winding down, an edit's truncate. Sending before it is
     * done is refused (409), or lands before the truncate (PA-194).
     */
    settle(sessionId: string, work: Promise<unknown>): void;
    /**
     * True once nothing is settling for `sessionId`; false when that takes
     * longer than `timeoutMs`.
     */
    settled(sessionId: string, timeoutMs: number): Promise<boolean>;
}

interface TurnEntry extends ChatTurn {
    resolveEnded: () => void;
}

export const createTurnController = (): ChatTurnController => {
    let view: ViewStamp = { sessionId: null, generation: 0 };
    let turn: TurnEntry | null = null;
    const settling = new Map<string, Promise<void>>();

    const isShowing = (stamp: ViewStamp) =>
        stamp.generation === view.generation && stamp.sessionId === view.sessionId;

    const leave = (): ChatTurn | null => {
        const left = turn;
        if (!left) return null;
        turn = null;
        left.controller.abort();
        left.resolveEnded();
        return left;
    };

    return {
        view: () => view,
        show(sessionId) {
            leave();
            view = { sessionId, generation: view.generation + 1 };
            return view;
        },
        isShowing,
        current: () => turn,
        begin(sessionId, options = {}) {
            leave();
            let resolveEnded = () => {};
            const ended = new Promise<void>((resolve) => {
                resolveEnded = resolve;
            });
            const started: TurnEntry = {
                sessionId,
                generation: view.generation,
                joined: options.joined ?? false,
                controller: new AbortController(),
                answer: { current: { content: options.content ?? '', draft: null } },
                ended,
                resolveEnded,
            };
            turn = started;
            return started;
        },
        isLive: (candidate) => candidate === turn && isShowing(candidate),
        finish(candidate) {
            if (candidate !== turn) return false;
            turn = null;
            (candidate as TurnEntry).resolveEnded();
            return true;
        },
        leave,
        settle(sessionId, work) {
            const done = Promise.all([settling.get(sessionId), work.catch(() => undefined)]).then(() => undefined);
            settling.set(sessionId, done);
            void done.then(() => {
                if (settling.get(sessionId) === done) settling.delete(sessionId);
            });
        },
        async settled(sessionId, timeoutMs) {
            const pending = settling.get(sessionId);
            if (!pending) return true;
            let timer: ReturnType<typeof setTimeout> | undefined;
            const timeout = new Promise<boolean>((resolve) => {
                timer = setTimeout(() => resolve(false), timeoutMs);
            });
            try {
                return await Promise.race([pending.then(() => true), timeout]);
            } finally {
                clearTimeout(timer);
            }
        },
    };
};
