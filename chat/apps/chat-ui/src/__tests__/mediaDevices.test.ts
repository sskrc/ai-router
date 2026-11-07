import { describe, expect, it } from 'vitest';
import { mediaBlocker } from '../mediaDevices';

const secure = { isSecureContext: true, hasGetUserMedia: true, hasGetDisplayMedia: true, hasMediaRecorder: true };

describe('mediaBlocker', () => {
    it('is free on a secure page with the APIs', () => {
        expect(mediaBlocker(secure, 'microphone')).toBeNull();
        expect(mediaBlocker(secure, 'camera')).toBeNull();
    });

    it('says insecure first, over plain HTTP', () => {
        const plain = { ...secure, isSecureContext: false, hasGetUserMedia: false };
        expect(mediaBlocker(plain, 'microphone')).toBe('insecure');
        expect(mediaBlocker(plain, 'camera')).toBe('insecure');
    });

    it('asks MediaRecorder of the microphone only', () => {
        const noRecorder = { ...secure, hasMediaRecorder: false };
        expect(mediaBlocker(noRecorder, 'microphone')).toBe('unsupported');
        expect(mediaBlocker(noRecorder, 'camera')).toBeNull();
        expect(mediaBlocker({ ...secure, hasGetUserMedia: false }, 'camera')).toBe('unsupported');
    });

    it('asks the screen of getDisplayMedia only', () => {
        expect(mediaBlocker(secure, 'screen')).toBeNull();
        expect(mediaBlocker({ ...secure, hasGetDisplayMedia: false }, 'screen')).toBe('unsupported');
        expect(mediaBlocker({ ...secure, hasGetUserMedia: false }, 'screen')).toBeNull();
        expect(mediaBlocker({ ...secure, isSecureContext: false }, 'screen')).toBe('insecure');
    });
});
