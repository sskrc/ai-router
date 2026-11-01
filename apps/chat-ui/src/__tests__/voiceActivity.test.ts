import { describe, expect, it } from 'vitest';
import { createVad, DEFAULT_VAD, rmsOf, type VadEvent } from '../voiceActivity';

/** Feed `levels` (one per `step` ms, from `from`) and collect the events. */
const run = (levels: number[], step = 20, from = 0, vad = createVad()) => {
    const events: Array<VadEvent & { frame: number }> = [];
    levels.forEach((level, i) => {
        const event = vad.push(level, from + i * step);
        if (event) events.push({ ...event, frame: i });
    });
    return { events, vad };
};

const repeat = (level: number, ms: number, step = 20) => Array.from({ length: Math.round(ms / step) }, () => level);

describe('rmsOf', () => {
    it('is the loudness of a frame', () => {
        expect(rmsOf([])).toBe(0);
        expect(rmsOf([0, 0, 0])).toBe(0);
        expect(rmsOf([0.5, -0.5, 0.5, -0.5])).toBeCloseTo(0.5);
        expect(rmsOf(new Float32Array([1, 1]))).toBeCloseTo(1);
    });
});

describe('voice activity', () => {
    it('hears a sentence in a quiet room: starts at its first loud frame, ends after the silence', () => {
        const levels = [...repeat(0.004, 500), ...repeat(0.1, 1000), ...repeat(0.004, 1500)];
        const { events } = run(levels);
        expect(events.map((event) => event.type)).toEqual(['start', 'end']);
        const [start, end] = events as unknown as [Extract<VadEvent, { type: 'start' }>, Extract<VadEvent, { type: 'end' }>];
        expect(start.at).toBe(500);
        expect(end.startedAt).toBe(500);
        // The silence is counted from the last loud frame (1480), so it ends 900 ms after.
        expect(end.at).toBeGreaterThanOrEqual(1500 + DEFAULT_VAD.endSilenceMs - 20);
        expect(end.forced).toBe(false);
    });

    it('does not take a click or a cough (shorter than the minimum) for speech', () => {
        const { events } = run([...repeat(0.004, 500), ...repeat(0.2, 100), ...repeat(0.004, 2000)]);
        expect(events).toEqual([]);
    });

    it('keeps a pause inside a sentence in one utterance', () => {
        const levels = [...repeat(0.004, 500), ...repeat(0.1, 600), ...repeat(0.004, 500), ...repeat(0.1, 600), ...repeat(0.004, 1500)];
        const { events } = run(levels);
        expect(events.map((event) => event.type)).toEqual(['start', 'end']);
    });

    it('holds a word\'s quiet tail: between the stop and start levels counts as still speaking', () => {
        // Floor 0.004: start needs 0.012, the tail at 0.009 is above the stop level (0.0072).
        const levels = [...repeat(0.004, 500), ...repeat(0.1, 400), ...repeat(0.009, 600), ...repeat(0.004, 1500)];
        const { events } = run(levels);
        const end = events.find((event) => event.type === 'end') as Extract<VadEvent, { type: 'end' }>;
        expect(end.at).toBeGreaterThan(500 + 400 + 600);
    });

    it('follows a noisy room: a steady hum is not speech, speech over it is', () => {
        const hum = repeat(0.03, 3000);
        const { events, vad } = run(hum);
        expect(events).toEqual([]);
        // The room was learnt in the first 400 ms, so its hum was never speech.
        const afterwards = run([...repeat(0.03, 1000), ...repeat(0.3, 800), ...repeat(0.03, 1500)], 20, 3000, vad);
        expect(afterwards.events.map((event) => event.type)).toEqual(['start', 'end']);
    });

    it('cuts an utterance at its maximum length, forced', () => {
        const vad = createVad({ ...DEFAULT_VAD, maxUtteranceMs: 2000 });
        const { events } = run([...repeat(0.004, 500), ...repeat(0.1, 5000)], 20, 0, vad);
        const end = events.find((event) => event.type === 'end') as Extract<VadEvent, { type: 'end' }>;
        expect(end.forced).toBe(true);
        expect(end.at - end.startedAt).toBeGreaterThanOrEqual(2000);
        expect(end.at - end.startedAt).toBeLessThan(2100);
    });

    it('hears a second sentence after the first', () => {
        const sentence = [...repeat(0.1, 600), ...repeat(0.004, 1200)];
        const { events } = run([...repeat(0.004, 500), ...sentence, ...sentence]);
        expect(events.map((event) => event.type)).toEqual(['start', 'end', 'start', 'end']);
    });

    it('forgets everything on reset', () => {
        const { vad } = run([...repeat(0.1, 400)]);
        vad.reset();
        expect(vad.floor()).toBeCloseTo(0.004);
        expect(run(repeat(0.004, 1000), 20, 0, vad).events).toEqual([]);
        // And the calibration starts over: loud right after the reset is the room.
        vad.reset();
        expect(run(repeat(0.05, 2000), 20, 0, vad).events).toEqual([]);
    });
});
