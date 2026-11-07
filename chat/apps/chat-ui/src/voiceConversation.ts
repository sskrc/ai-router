/**
 * The turns of a spoken conversation, as a state machine
 * (chat-media-input-2026-10-24.md, G2): the user speaks, the words are
 * written, the chat answers, the answer is read aloud, and the user may speak
 * over it. Pure: a step takes the state and an event and returns the next
 * state and what to do (`effects`), so the order of things is tested without
 * a microphone, a socket or a speaker; the hook that owns the devices carries
 * the effects out and feeds back what happened.
 *
 * Phases:
 *  - `listening`: the microphone is open and nothing is going on.
 *  - `hearing`: the user is speaking (the voice activity detector said so).
 *  - `transcribing`: an utterance is on its way to the server for its words.
 *  - `thinking`: the words were sent and the chat is answering.
 *  - `speaking`: the answer is being read aloud (the chat may still be writing it).
 *
 * A conversation that is `off` has no microphone.
 */

export type VoicePhase = 'off' | 'listening' | 'hearing' | 'transcribing' | 'thinking' | 'speaking';

export type VoiceEvent =
    /** The user turned the conversation on. */
    | { type: 'open' }
    /** The user turned it off, or the page is leaving. */
    | { type: 'close' }
    /** The detector heard speech begin. */
    | { type: 'speechStart' }
    /** The detector heard the utterance end; `audio` is whether there is a recording to send. */
    | { type: 'speechEnd'; hasAudio: boolean }
    /** The server's words for the utterance: empty when it heard nothing. */
    | { type: 'transcribed'; text: string }
    /** The transcription failed (the notice says why). */
    | { type: 'transcribeFailed' }
    /** The turn that was started with the words has begun to answer (its first text). */
    | { type: 'answerStarted' }
    /** The turn ended (finished, stopped, or failed). */
    | { type: 'answerEnded' }
    /** The read-aloud of the answer ran out of sentences to read and the answer is over. */
    | { type: 'speechPlaybackEnded' };

export type VoiceEffect =
    | 'openMicrophone'
    | 'closeMicrophone'
    /** Cut off what is being read aloud and forget the sentences waiting. */
    | 'stopPlayback'
    /** Stop the turn that is answering, as the stop button does. */
    | 'stopTurn'
    /** Begin keeping the audio of the utterance (from the pre-roll). */
    | 'startRecording'
    /** Stop keeping it and send it for its words. */
    | 'sendRecording'
    /** Throw it away: nothing was said. */
    | 'discardRecording'
    /** Send the words as the next message. */
    | 'sendMessage'
    /** Read the answer aloud as it comes. */
    | 'startReading';

export interface VoiceState {
    phase: VoicePhase;
    /** The turn is still writing (or reading is still due): an answer not yet over. */
    answering: boolean;
}

export const VOICE_OFF: VoiceState = { phase: 'off', answering: false };

export interface VoiceStep {
    state: VoiceState;
    effects: VoiceEffect[];
}

const stay = (state: VoiceState): VoiceStep => ({ state, effects: [] });

/** One event. Anything that makes no sense in the phase it arrives in changes nothing. */
export const stepVoice = (state: VoiceState, event: VoiceEvent): VoiceStep => {
    if (event.type === 'close') {
        if (state.phase === 'off') return stay(state);
        const effects: VoiceEffect[] = ['stopPlayback', 'discardRecording', 'closeMicrophone'];
        if (state.answering) effects.splice(1, 0, 'stopTurn');
        return { state: VOICE_OFF, effects };
    }
    if (event.type === 'open') {
        return state.phase === 'off' ? { state: { phase: 'listening', answering: false }, effects: ['openMicrophone'] } : stay(state);
    }
    if (state.phase === 'off') return stay(state);

    switch (event.type) {
        case 'speechStart': {
            if (state.phase === 'hearing' || state.phase === 'transcribing') return stay(state);
            // Speaking over the answer: it is cut off at once, and so is the turn still writing it.
            // (A turn writing without reading yet, `thinking`, is stopped the same way.)
            const effects: VoiceEffect[] = [];
            if (state.phase === 'speaking') effects.push('stopPlayback');
            if (state.answering) effects.push('stopTurn');
            effects.push('startRecording');
            return { state: { phase: 'hearing', answering: false }, effects };
        }
        case 'speechEnd': {
            if (state.phase !== 'hearing') return stay(state);
            if (!event.hasAudio) return { state: { phase: 'listening', answering: false }, effects: ['discardRecording'] };
            return { state: { phase: 'transcribing', answering: false }, effects: ['sendRecording'] };
        }
        case 'transcribed': {
            if (state.phase !== 'transcribing') return stay(state);
            if (!event.text.trim()) return { state: { phase: 'listening', answering: false }, effects: [] };
            return { state: { phase: 'thinking', answering: true }, effects: ['sendMessage', 'startReading'] };
        }
        case 'transcribeFailed':
            return state.phase === 'transcribing' ? { state: { phase: 'listening', answering: false }, effects: [] } : stay(state);
        case 'answerStarted':
            // The first words of the answer are what the reading follows; nothing is said until a sentence is whole.
            return state.phase === 'thinking' ? { state: { phase: 'speaking', answering: true }, effects: [] } : stay(state);
        case 'answerEnded': {
            // `speaking` goes on until the last sentence has been read; before any text came, back to listening.
            if (state.phase === 'thinking') return { state: { phase: 'listening', answering: false }, effects: ['stopPlayback'] };
            if (state.phase === 'speaking') return stay({ phase: 'speaking', answering: false });
            return stay({ ...state, answering: false });
        }
        case 'speechPlaybackEnded':
            // Only once the answer is over too: a pause between sentences is not the end.
            return state.phase === 'speaking' && !state.answering ? { state: { phase: 'listening', answering: false }, effects: [] } : stay(state);
        default:
            return stay(state);
    }
};

/** What the screen says of the phase (the always-visible mark of an open microphone). */
export const isMicrophoneOpen = (phase: VoicePhase): boolean => phase !== 'off';
