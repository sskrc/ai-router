import { SpeechError } from './speechError';
import type { SpeechFailure } from './speechError';

// The one player of spoken text (chat-features-2026-10-22.md F): a reading
// is a list of pieces, each made into sound as the one before it plays, so
// the first sound comes after one piece and not after the whole text. A new
// reading stops the one going, so two never sound at once, and a piece is
// never made while the one before it is still being made (the server takes
// one reading of a user's at a time).

export type PlayerStatus = 'idle' | 'loading' | 'playing';

export interface PlayerState {
    status: PlayerStatus;
    /** Who asked for the reading going now (a message, a line of a project). */
    owner: string | null;
    /** Why the last reading stopped short, until the next one starts. */
    failure: SpeechFailure | null;
    /** Whose reading it was, for the one that asked to say so. */
    failedOwner: string | null;
}

/** The sound of one piece, as the player plays it (an `HTMLAudioElement`'s part). */
export interface Playback {
    play(): Promise<void>;
    pause(): void;
    onended: ((...args: never[]) => unknown) | null;
    onerror: ((...args: never[]) => unknown) | null;
}

export interface PlayerDeps {
    synthesize(text: string, voice: string, speed: number, signal: AbortSignal): Promise<Blob>;
    /** The sound of a piece, and the way to let go of what it holds. */
    open(blob: Blob): { playback: Playback; release: () => void };
}

export interface Reading {
    owner: string;
    segments: string[];
    voice: string;
    speed: number;
}

/** The sound of a piece in the browser: an `Audio` on an object URL. */
export const browserOpen: PlayerDeps['open'] = (blob) => {
    const url = URL.createObjectURL(blob);
    return { playback: new Audio(url), release: () => URL.revokeObjectURL(url) };
};

/** A reading going now: its way to be stopped, and how to stop the piece that sounds. */
interface Run {
    controller: AbortController;
    stopPlayback: () => void;
}

export class AudioPlayer {
    private state: PlayerState = { status: 'idle', owner: null, failure: null, failedOwner: null };
    private readonly listeners = new Set<() => void>();
    private current: Run | null = null;

    constructor(private readonly deps: PlayerDeps) {}

    subscribe = (listener: () => void): (() => void) => {
        this.listeners.add(listener);
        return () => this.listeners.delete(listener);
    };

    getState = (): PlayerState => this.state;

    private set(next: Partial<PlayerState>) {
        this.state = { ...this.state, ...next };
        for (const listener of this.listeners) listener();
    }

    /** Stops what is going, if anything. */
    stop(): void {
        const current = this.current;
        this.current = null;
        if (current) {
            current.controller.abort();
            current.stopPlayback();
        }
        if (this.state.status !== 'idle' || this.state.owner !== null) this.set({ status: 'idle', owner: null });
    }

    /** Reads the pieces in order, in place of a reading going now. Resolves when it ends or is stopped. */
    async read(reading: Reading): Promise<void> {
        this.stop();
        if (reading.segments.length === 0) return;
        const mine: Run = { controller: new AbortController(), stopPlayback: () => undefined };
        this.current = mine;
        const { signal } = mine.controller;
        this.set({ status: 'loading', owner: reading.owner, failure: null, failedOwner: null });
        const make = (index: number) => {
            const made = this.deps.synthesize(reading.segments[index], reading.voice, reading.speed, signal);
            // Looked at when its turn comes; a stop must not leave it unhandled.
            made.catch(() => undefined);
            return made;
        };
        try {
            let next: Promise<Blob> = make(0);
            for (let index = 0; index < reading.segments.length; index++) {
                const blob = await next;
                if (signal.aborted) return;
                // The piece after this one is made while this one plays.
                if (index + 1 < reading.segments.length) next = make(index + 1);
                await this.playOne(blob, mine, reading.owner);
                if (signal.aborted) return;
            }
        } catch (error) {
            if (signal.aborted) return;
            this.set({ failure: error instanceof SpeechError ? error.failure : 'failed', failedOwner: reading.owner });
        } finally {
            if (this.current === mine) {
                this.current = null;
                this.set({ status: 'idle', owner: null });
            }
        }
    }

    private async playOne(blob: Blob, mine: Run, owner: string): Promise<void> {
        const { playback, release } = this.deps.open(blob);
        try {
            await new Promise<void>((resolve, reject) => {
                playback.onended = () => resolve();
                playback.onerror = () => reject(new SpeechError('failed'));
                mine.stopPlayback = () => {
                    playback.pause();
                    resolve();
                };
                playback.play().then(() => {
                    // A stop that came while it was starting is not undone.
                    if (!mine.controller.signal.aborted) this.set({ status: 'playing', owner });
                }, reject);
            });
        } finally {
            playback.onended = null;
            playback.onerror = null;
            mine.stopPlayback = () => undefined;
            release();
        }
    }
}
