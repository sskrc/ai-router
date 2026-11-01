/** Why a text was not read, in the words the screens translate. */
export type SpeechFailure = 'unavailable' | 'busy' | 'voice' | 'failed';

export class SpeechError extends Error {
    constructor(readonly failure: SpeechFailure) {
        super(failure);
        this.name = 'SpeechError';
    }
}
