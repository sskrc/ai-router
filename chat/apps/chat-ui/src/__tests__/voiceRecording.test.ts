import { describe, expect, it } from 'vitest';
import { appendDictation, formatClock, pickRecordingType, recordingFileName } from '../voiceRecording';

describe('voice recording', () => {
    it('picks the first type the browser supports, or none', () => {
        expect(pickRecordingType((type) => type === 'audio/mp4')).toBe('audio/mp4');
        expect(pickRecordingType(() => true)).toBe('audio/webm;codecs=opus');
        expect(pickRecordingType(() => false)).toBeUndefined();
    });

    it('writes the clock', () => {
        expect(formatClock(0)).toBe('0:00');
        expect(formatClock(9.9)).toBe('0:09');
        expect(formatClock(61)).toBe('1:01');
        expect(formatClock(-3)).toBe('0:00');
    });

    it('adds the words after what is typed, with one space', () => {
        expect(appendDictation('', ' hello ')).toBe('hello');
        expect(appendDictation('so', 'hello')).toBe('so hello');
        expect(appendDictation('so ', 'hello')).toBe('so hello');
        expect(appendDictation('line\n', 'hello')).toBe('line\nhello');
        expect(appendDictation('keep', '   ')).toBe('keep');
    });

    it('names the file by its container', () => {
        expect(recordingFileName('audio/webm;codecs=opus')).toBe('voice.webm');
        expect(recordingFileName('audio/ogg;codecs=opus')).toBe('voice.ogg');
        expect(recordingFileName('audio/mp4')).toBe('voice.m4a');
    });
});
