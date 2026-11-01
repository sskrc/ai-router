/**
 * What a speech engine says of itself: the contract of a `SpeechSource`, which
 * the kit states and a server's answer has to fit. RAG-System's wire type
 * (`SpeechEngine` in the web app's generated `api.generated.ts`) has the same shape;
 * `ragSpeech.ts` hands one where the other is expected, so the compiler keeps
 * the two in step.
 */

/** A source line a screen must show for the engine (a training set's attribution). */
export interface Credit {
    text: string;
    /** Only an `http(s)://` link is kept. */
    url: string | null;
}

export interface EngineAbout {
    engine: string;
    version: string | null;
    model: string | null;
    license: string | null;
    /** What the screens must show for it. */
    credits: Credit[];
}

export interface Voice {
    id: string;
    name: string;
    /** The language's primary tag (`ja`, `en`). */
    lang: string;
}

export interface SpeechEngine {
    available: boolean;
    about: EngineAbout | null;
    voices: Voice[];
}
