import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import useEventCallback from '@sskrc/ui-kit/hooks/useEventCallback';
import { pickVoice, useSpeech } from '@sskrc/ui-kit/speech/useSpeech';
import { useChatHost } from './chatHost';
import { speechSegments } from '@sskrc/ui-kit/speech/speechText';
import { chatReadingOwner } from './chatMessages';
import { spokenQuestions } from './askUser';
import { readChatPreference, writeChatPreference } from './chatPreferences';
import { chatErrorStatus, useChatTransport } from './chatTransport';
import type { Message } from './chatTypes';
import type { VoiceFailure } from './useVoiceInput';
import { VoiceMicrophone } from './voiceMicrophone';
import { recordingFileName } from './voiceRecording';
import { stepVoice, VOICE_OFF, type VoiceEffect, type VoiceEvent, type VoiceState } from './voiceConversation';

/** While the answer is being read, the speaker must be this much louder to count as speech over it. */
const SPEAKING_GATE = 0.5;

interface VoiceConversationArgs {
    /** The conversation on screen. */
    messages: readonly Message[];
    /** A turn is being answered (the thread's `loading`). */
    loading: boolean;
    /** Send `text` as the next message, as the box does. */
    sendText: (text: string) => void;
    /** Stop the turn that is answering, as the stop button does. */
    stopTurn: () => void;
    /** Why something did not work, for the composer's notice. */
    onFailure: (reason: VoiceFailure) => void;
}

/**
 * The spoken conversation, turn by turn (chat-media-input-2026-10-24.md, G2):
 * the open microphone (`VoiceMicrophone`) hears each utterance, the server
 * writes its words (`transcribeVoice`), the words are sent as a message, and
 * the answer is read aloud by the app's one player once it is written.
 * Speaking over the answer cuts the reading and the turn. The order of all of
 * that is `stepVoice`'s; this carries its effects out and tells it what
 * happened.
 *
 * The answer is read when it is complete, not as it comes: the player takes a
 * reading's pieces up front, and reading a half-written answer would stop at
 * its last whole sentence. It is read in the voice the user picked, kept per
 * user (`chatPreferences` `voice`), or the first of the page's language.
 */
export const useVoiceConversation = ({ messages, loading, sendText, stopTurn, onFailure }: VoiceConversationArgs) => {
    const transport = useChatTransport();
    const speech = useSpeech(transport.speech);
    const speechPlayer = transport.speech.player;
    const { t, i18n } = useTranslation();
    const { user } = useChatHost();
    const userId = user?.id;
    const [chosenVoice, setChosenVoice] = useState<string | null>(() => readChatPreference('voice', userId));
    // Another user: their own voice.
    const [voiceUser, setVoiceUser] = useState(userId);
    if (voiceUser !== userId) {
        setVoiceUser(userId);
        setChosenVoice(readChatPreference('voice', userId));
    }
    const voice = pickVoice(speech.voices, i18n.language, chosenVoice);
    const selectVoice = useEventCallback((id: string) => {
        setChosenVoice(id);
        writeChatPreference('voice', userId, id);
    });
    const [state, setState] = useState<VoiceState>(VOICE_OFF);
    const stateRef = useRef<VoiceState>(VOICE_OFF);
    const micRef = useRef<VoiceMicrophone | null>(null);
    const pendingRef = useRef<{ blob: Blob; mime: string } | null>(null);
    const wordsRef = useRef('');
    const abortRef = useRef<AbortController | null>(null);
    // The turn this conversation started and is waiting on.
    const armedRef = useRef(false);
    const busySeenRef = useRef(false);
    const answerStartedRef = useRef(false);

    const dispatch = useEventCallback((event: VoiceEvent) => {
        const step = stepVoice(stateRef.current, event);
        stateRef.current = step.state;
        setState(step.state);
        micRef.current?.setGate(step.state.phase === 'speaking' ? SPEAKING_GATE : 1);
        for (const effect of step.effects) run(effect);
    });

    const disarm = () => {
        armedRef.current = false;
        busySeenRef.current = false;
        answerStartedRef.current = false;
    };

    const transcribe = useEventCallback(async (recording: { blob: Blob; mime: string }) => {
        const controller = new AbortController();
        abortRef.current = controller;
        try {
            const words = await transport.transcribe(recording.blob, recordingFileName(recording.mime), controller.signal);
            if (controller.signal.aborted) return;
            wordsRef.current = words.text.trim();
            dispatch({ type: 'transcribed', text: words.text });
        } catch (error) {
            if (controller.signal.aborted) return;
            const status = chatErrorStatus(error);
            onFailure(status === 429 ? 'busy' : status === 422 ? 'tooLong' : status === 503 ? 'unavailable' : 'failed');
            dispatch({ type: 'transcribeFailed' });
        } finally {
            if (abortRef.current === controller) abortRef.current = null;
        }
    });

    const run = useEventCallback((effect: VoiceEffect) => {
        switch (effect) {
            case 'openMicrophone': {
                const mic = new VoiceMicrophone({
                    onStart: () => dispatch({ type: 'speechStart' }),
                    onEnd: (recording) => {
                        pendingRef.current = recording;
                        dispatch({ type: 'speechEnd', hasAudio: recording !== null });
                    },
                });
                micRef.current = mic;
                mic.open().catch(() => {
                    if (micRef.current === mic) micRef.current = null;
                    onFailure('denied');
                    dispatch({ type: 'close' });
                });
                break;
            }
            case 'closeMicrophone':
                micRef.current?.close();
                micRef.current = null;
                abortRef.current?.abort();
                abortRef.current = null;
                disarm();
                break;
            case 'stopPlayback':
                speechPlayer.stop();
                break;
            case 'stopTurn':
                disarm();
                stopTurn();
                break;
            case 'startRecording':
                // The recording is already running; the cut is at the utterance's end.
                break;
            case 'sendRecording': {
                const recording = pendingRef.current;
                pendingRef.current = null;
                if (recording) void transcribe(recording);
                else dispatch({ type: 'transcribeFailed' });
                break;
            }
            case 'discardRecording':
                pendingRef.current = null;
                break;
            case 'sendMessage':
                armedRef.current = true;
                busySeenRef.current = false;
                answerStartedRef.current = false;
                sendText(wordsRef.current);
                break;
            case 'startReading':
                break;
        }
    });

    // What the turn did: it began to answer, and it ended. Its answer is
    // read once it is whole.
    const lastIndex = messages.length - 1;
    const last: Message | undefined = messages[lastIndex];
    const streaming = last?.role === 'assistant' && Boolean(last.isStreaming);
    const content = last?.role === 'assistant' ? last.content ?? '' : '';
    const watchTurn = useEventCallback(() => {
        if (!armedRef.current) return;
        const busy = loading || streaming;
        if (busy) {
            busySeenRef.current = true;
            if (!answerStartedRef.current && content.trim()) {
                answerStartedRef.current = true;
                dispatch({ type: 'answerStarted' });
            }
            return;
        }
        if (!busySeenRef.current) return;
        // A turn that ends on the model's question has it read too
        // (chat-ask-user-2026-10-29.md D9).
        const asked = last?.role === 'assistant' ? spokenQuestions(last, t) : '';
        const text = [content.trim(), asked].filter(Boolean).join('\n');
        const owner = last ? chatReadingOwner(last, lastIndex) : null;
        disarm();
        if (text && !answerStartedRef.current) dispatch({ type: 'answerStarted' });
        dispatch({ type: 'answerEnded' });
        if (text && owner && speech.available && voice) {
            void speechPlayer
                .read({ owner, segments: speechSegments(text), voice, speed: 1 })
                .then(() => dispatch({ type: 'speechPlaybackEnded' }));
        } else {
            dispatch({ type: 'speechPlaybackEnded' });
        }
    });
    useEffect(() => watchTurn(), [loading, streaming, content, watchTurn]);

    // The page leaves: the microphone, the request and the reading go with it.
    useEffect(() => () => {
        micRef.current?.close();
        micRef.current = null;
        abortRef.current?.abort();
        if (stateRef.current.phase === 'speaking') speechPlayer.stop();
    }, [speechPlayer]);

    const toggle = useEventCallback(() => {
        dispatch({ type: stateRef.current.phase === 'off' ? 'open' : 'close' });
    });

    return { phase: state.phase, toggle, speechReady: speech.available, voices: speech.voices, voice, selectVoice };
};

export type VoiceConversation = ReturnType<typeof useVoiceConversation>;
