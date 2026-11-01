import { useCallback, useEffect, useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import type { PlayerState } from './audioPlayer';
import type { SpeechSource } from './speechSource';
import { speechSegments } from './speechText';
import type { SpeechEngine, Voice } from './speechEngine';

/** How long what the engine said of itself is trusted before it is asked again. */
const ENGINE_TTL_MS = 60_000;

const enginesAsked = new WeakMap<SpeechSource, { at: number; answer: Promise<SpeechEngine | null> }>();

/** The engine's answer, asked once for every reader of it in a minute; null when it cannot be asked. */
const askEngine = (source: SpeechSource): Promise<SpeechEngine | null> => {
    const asked = enginesAsked.get(source);
    if (asked && Date.now() - asked.at <= ENGINE_TTL_MS) return asked.answer;
    const answer = source.fetchEngine().catch(() => null);
    enginesAsked.set(source, { at: Date.now(), answer });
    return answer;
};

/** The voice to read with: the one chosen if the engine has it, else the first of the language's, else the first. */
export const pickVoice = (voices: readonly Voice[], language: string, chosen: string | null = null): string | null => {
    if (chosen && voices.some((voice) => voice.id === chosen)) return chosen;
    const primary = language.toLowerCase().split('-')[0];
    return (voices.find((voice) => voice.lang === primary) ?? voices[0])?.id ?? null;
};

/**
 * Reading aloud, for the screens that offer it: whether there is an engine,
 * its voices, the voice of the page's language, the one player's state and
 * what starts and stops a reading. `speak` takes Markdown or plain text: what
 * is not spoken (code, addresses, the marks Markdown draws with) is left out,
 * and the rest is read piece by piece.
 */
export const useSpeech = (source: SpeechSource) => {
    const { i18n } = useTranslation();
    const [engine, setEngine] = useState<SpeechEngine | null>(null);
    const { player } = source;
    const state: PlayerState = useSyncExternalStore(player.subscribe, player.getState);

    useEffect(() => {
        let mounted = true;
        void askEngine(source).then((answer) => {
            if (mounted) setEngine(answer);
        });
        return () => {
            mounted = false;
        };
    }, [source]);

    const voices = engine?.voices ?? [];
    const voice = pickVoice(voices, i18n.language);
    const available = Boolean(engine?.available && voice);

    const speak = useCallback((owner: string, text: string) => {
        if (!voice) return;
        void player.read({ owner, segments: speechSegments(text), voice, speed: 1 });
    }, [voice, player]);

    return {
        engine,
        available,
        voices,
        voice,
        state,
        speak,
        stop: () => player.stop(),
    };
};

export type Speech = ReturnType<typeof useSpeech>;
