/**
 * Telling speech from silence, without the browser (chat-media-input-2026-10-24.md,
 * G2). The conversation's microphone is open for a long time; what is sent to
 * the server is each stretch of speech, cut where the speaker stops. This is
 * the cutting: an energy detector with hysteresis and an adaptive floor, fed
 * the loudness of each short frame, answering with the moments speech starts
 * and ends. Pure: the clock comes in with each frame, so a test needs no audio.
 */

/** The root mean square of PCM `samples` in -1..1: the loudness of one frame. */
export const rmsOf = (samples: ArrayLike<number>): number => {
    if (samples.length === 0) return 0;
    let sum = 0;
    for (let i = 0; i < samples.length; i += 1) sum += samples[i] * samples[i];
    return Math.sqrt(sum / samples.length);
};

export interface VadConfig {
    /** Never call a frame speech below this loudness, whatever the floor says. */
    minLevel: number;
    /** Speech starts above `floor × startRatio` (and `minLevel`). */
    startRatio: number;
    /** It goes on above `floor × stopRatio`: lower than the start, so a word's quiet tail is not cut. */
    stopRatio: number;
    /** Loud this long before speech is called started: a click or a cough is shorter. */
    minSpeechMs: number;
    /** Quiet this long ends the utterance. */
    endSilenceMs: number;
    /** An utterance is cut at this length (the server takes 60 seconds). */
    maxUtteranceMs: number;
    /** How fast the floor follows the quiet frames, 0..1 per frame. */
    floorRate: number;
    /**
     * The first stretch after the microphone opens: every frame sets the
     * floor (quickly) and nothing is called speech, so a loud room is learnt
     * before it can be mistaken for a speaker.
     */
    calibrateMs: number;
    calibrateRate: number;
}

export const DEFAULT_VAD: VadConfig = {
    minLevel: 0.012,
    startRatio: 3,
    stopRatio: 1.8,
    minSpeechMs: 200,
    endSilenceMs: 900,
    maxUtteranceMs: 55_000,
    floorRate: 0.05,
    calibrateMs: 400,
    calibrateRate: 0.3,
};

export type VadEvent =
    /** Speech began at `at` (the first loud frame of the run that proved it). */
    | { type: 'start'; at: number }
    /** The utterance that began at `startedAt` ended at `at`; `forced` when cut for its length. */
    | { type: 'end'; startedAt: number; at: number; forced: boolean };

export interface Vad {
    /** The next frame: its loudness and the time it was heard (ms). At most one event. */
    push(level: number, now: number): VadEvent | null;
    /** The detector forgets what it heard (the microphone was closed). */
    reset(): void;
    /** What the floor stands at now, for a test and for a meter. */
    floor(): number;
}

/** A first guess for the floor before any quiet has been heard. */
const INITIAL_FLOOR = 0.004;

export const createVad = (config: VadConfig = DEFAULT_VAD): Vad => {
    let floor = INITIAL_FLOOR;
    // `candidate`: loud since this time, not yet long enough to be speech.
    let candidate: number | null = null;
    let speechStart: number | null = null;
    let lastLoud = 0;
    let firstFrame: number | null = null;

    const reset = () => {
        floor = INITIAL_FLOOR;
        candidate = null;
        speechStart = null;
        lastLoud = 0;
        firstFrame = null;
    };

    const push = (level: number, now: number): VadEvent | null => {
        firstFrame ??= now;
        if (now - firstFrame < config.calibrateMs) {
            floor += (level - floor) * config.calibrateRate;
            return null;
        }
        const startAt = Math.max(config.minLevel, floor * config.startRatio);
        const stopAt = Math.max(config.minLevel * 0.6, floor * config.stopRatio);

        if (speechStart === null) {
            if (level >= startAt) {
                candidate ??= now;
                lastLoud = now;
                if (now - candidate >= config.minSpeechMs) {
                    speechStart = candidate;
                    candidate = null;
                    return { type: 'start', at: speechStart };
                }
                return null;
            }
            // Quiet: the floor follows, and a run that was not long enough is forgotten.
            candidate = null;
            floor += (level - floor) * config.floorRate;
            return null;
        }

        if (level >= stopAt) lastLoud = now;
        const quietFor = now - lastLoud;
        const length = now - speechStart;
        if (quietFor >= config.endSilenceMs || length >= config.maxUtteranceMs) {
            const startedAt = speechStart;
            speechStart = null;
            candidate = null;
            return { type: 'end', startedAt, at: now, forced: quietFor < config.endSilenceMs };
        }
        return null;
    };

    return { push, reset, floor: () => floor };
};
