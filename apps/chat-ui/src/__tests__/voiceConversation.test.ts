import { describe, expect, it } from 'vitest';
import { isMicrophoneOpen, stepVoice, VOICE_OFF, type VoiceEffect, type VoiceEvent, type VoiceState } from '../voiceConversation';

/** Feed events in order: the final state and every effect, in order. */
const play = (events: VoiceEvent[], from: VoiceState = VOICE_OFF) => {
    let state = from;
    const effects: VoiceEffect[] = [];
    const phases: string[] = [];
    for (const event of events) {
        const step = stepVoice(state, event);
        state = step.state;
        effects.push(...step.effects);
        phases.push(state.phase);
    }
    return { state, effects, phases };
};

describe('a spoken conversation', () => {
    it('goes through one whole turn', () => {
        const { phases, effects, state } = play([
            { type: 'open' },
            { type: 'speechStart' },
            { type: 'speechEnd', hasAudio: true },
            { type: 'transcribed', text: '今日の予定は?' },
            { type: 'answerStarted' },
            { type: 'answerEnded' },
            { type: 'speechPlaybackEnded' },
        ]);
        expect(phases).toEqual(['listening', 'hearing', 'transcribing', 'thinking', 'speaking', 'speaking', 'listening']);
        expect(effects).toEqual(['openMicrophone', 'startRecording', 'sendRecording', 'sendMessage', 'startReading']);
        expect(state).toEqual({ phase: 'listening', answering: false });
    });

    it('does not end the reading while the answer is still being written', () => {
        const { state } = play([
            { type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: true },
            { type: 'transcribed', text: 'こんにちは' }, { type: 'answerStarted' },
            { type: 'speechPlaybackEnded' },
        ]);
        expect(state.phase).toBe('speaking');
        expect(state.answering).toBe(true);
    });

    it('cuts the reading and the turn when the user speaks over the answer', () => {
        const { effects, state } = play([
            { type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: true },
            { type: 'transcribed', text: 'こんにちは' }, { type: 'answerStarted' },
            { type: 'speechStart' },
        ]);
        expect(effects.slice(-3)).toEqual(['stopPlayback', 'stopTurn', 'startRecording']);
        expect(state).toEqual({ phase: 'hearing', answering: false });
    });

    it('stops a turn that has not begun to answer when the user speaks again', () => {
        const { effects } = play([
            { type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: true },
            { type: 'transcribed', text: 'こんにちは' }, { type: 'speechStart' },
        ]);
        expect(effects.slice(-2)).toEqual(['stopTurn', 'startRecording']);
    });

    it('drops a recording of nothing, and an empty transcription, back to listening', () => {
        expect(play([{ type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: false }]).state.phase).toBe('listening');
        const silent = play([{ type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: true }, { type: 'transcribed', text: '  ' }]);
        expect(silent.state.phase).toBe('listening');
        expect(silent.effects).not.toContain('sendMessage');
        expect(play([{ type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: true }, { type: 'transcribeFailed' }]).state.phase).toBe('listening');
    });

    it('ignores speech while its own words are being transcribed', () => {
        const { phases, effects } = play([
            { type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: true }, { type: 'speechStart' },
        ]);
        expect(phases.at(-1)).toBe('transcribing');
        expect(effects).toEqual(['openMicrophone', 'startRecording', 'sendRecording']);
    });

    it('closes from any phase: everything is cut and the microphone is released', () => {
        const speaking = play([
            { type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: true },
            { type: 'transcribed', text: 'こんにちは' }, { type: 'answerStarted' }, { type: 'close' },
        ]);
        expect(speaking.state).toEqual(VOICE_OFF);
        expect(speaking.effects.slice(-4)).toEqual(['stopPlayback', 'stopTurn', 'discardRecording', 'closeMicrophone']);
        expect(play([{ type: 'open' }, { type: 'close' }]).effects).toEqual(['openMicrophone', 'stopPlayback', 'discardRecording', 'closeMicrophone']);
        expect(play([{ type: 'close' }]).effects).toEqual([]);
    });

    it('says the microphone is open in every phase but off', () => {
        expect(isMicrophoneOpen('off')).toBe(false);
        for (const phase of ['listening', 'hearing', 'transcribing', 'thinking', 'speaking'] as const) {
            expect(isMicrophoneOpen(phase)).toBe(true);
        }
    });

    it('goes back to listening when the turn ends before it said anything', () => {
        const { state, effects } = play([
            { type: 'open' }, { type: 'speechStart' }, { type: 'speechEnd', hasAudio: true },
            { type: 'transcribed', text: 'こんにちは' }, { type: 'answerEnded' },
        ]);
        expect(state.phase).toBe('listening');
        expect(effects.at(-1)).toBe('stopPlayback');
    });

    it('does nothing for events that do not belong to the phase', () => {
        for (const event of [{ type: 'speechEnd', hasAudio: true }, { type: 'transcribed', text: 'x' }, { type: 'answerStarted' }, { type: 'speechStart' }] as VoiceEvent[]) {
            expect(stepVoice(VOICE_OFF, event)).toEqual({ state: VOICE_OFF, effects: [] });
        }
        expect(stepVoice({ phase: 'listening', answering: false }, { type: 'transcribed', text: 'x' }).effects).toEqual([]);
    });
});
