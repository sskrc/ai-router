import { describe, expect, it } from 'vitest';
import { AudioPlayer, type PlayerDeps, type Playback } from '../audioPlayer';
import { SpeechError } from '../speechError';
import { MAX_READING_CHARS, MAX_SEGMENT_CHARS, speakable, speechSegments } from '../speechText';

describe('what is read of a message', () => {
    it('leaves code, addresses and the marks Markdown draws with', () => {
        const markdown = [
            '# 見出し',
            '',
            'これは **大事な** 文です。詳しくは [こちら](https://example.com/a) と https://example.org を見てください。',
            '',
            '```python',
            'print("not read")',
            '```',
            '',
            '- 一つ目 `code` です',
            '- 二つ目',
            '| a | b |',
            '|---|---|',
        ].join('\n');
        const text = speakable(markdown);
        for (const gone of ['print', 'example.com', 'example.org', '```', '**', '`code`', '---', '#']) {
            expect(text).not.toContain(gone);
        }
        for (const kept of ['見出し', '大事な', 'こちら', '一つ目', '二つ目']) expect(text).toContain(kept);
    });

    it('takes an unclosed fence to the end', () => {
        expect(speakable('前の文。\n```\nコード\nまだコード')).not.toContain('コード');
        expect(speakable('前の文。\n```\nコード')).toContain('前の文');
    });

    it('cuts at sentence ends, joining short ones and cutting long ones at a comma', () => {
        expect(speechSegments('はい。')).toEqual(['はい。']);
        expect(speechSegments('はい。いいえ。そうです。')).toEqual(['はい。 いいえ。 そうです。']);
        const sentences = speechSegments('あ'.repeat(30) + '。' + 'い'.repeat(30) + '。');
        expect(sentences).toEqual(['あ'.repeat(30) + '。', 'い'.repeat(30) + '。']);
        const long = speechSegments(('あいうえお、'.repeat(60)));
        expect(long.length).toBeGreaterThan(1);
        expect(long.every((piece) => piece.length <= MAX_SEGMENT_CHARS)).toBe(true);
        expect(long.join('')).toBe('あいうえお、'.repeat(60).trim());
    });

    it('has nothing to read of a message of marks and code only', () => {
        expect(speechSegments('```\nonly code\n```')).toEqual([]);
        expect(speechSegments('---\n***')).toEqual([]);
        expect(speechSegments('')).toEqual([]);
    });

    it('stops at the ceiling of a reading', () => {
        const total = speechSegments('あ'.repeat(MAX_READING_CHARS * 2)).join('').length;
        expect(total).toBeLessThanOrEqual(MAX_READING_CHARS);
    });
});

/** A sound that ends when the test says. */
class FakePlayback implements Playback {
    onended: (() => void) | null = null;
    onerror: (() => void) | null = null;
    paused = false;
    constructor(readonly text: string) {}
    play = () => Promise.resolve();
    pause = () => {
        this.paused = true;
    };
    end = () => this.onended?.();
}

const makePlayer = () => {
    const log: string[] = [];
    const sounds: FakePlayback[] = [];
    let inFlight = 0;
    let mostInFlight = 0;
    let failOn: string | null = null;
    const deps: PlayerDeps = {
        synthesize: async (text, voice, speed, signal) => {
            inFlight += 1;
            mostInFlight = Math.max(mostInFlight, inFlight);
            log.push(`make ${text} ${voice} ${speed}`);
            await Promise.resolve();
            inFlight -= 1;
            if (signal.aborted) throw new DOMException('aborted', 'AbortError');
            if (text === failOn) throw new SpeechError('busy');
            return new Blob([text]);
        },
        open: (blob) => {
            const playback = new FakePlayback(String(blob.size));
            sounds.push(playback);
            return { playback, release: () => log.push('release') };
        },
    };
    return { player: new AudioPlayer(deps), log, sounds, mostInFlight: () => mostInFlight, failOn: (text: string) => { failOn = text; } };
};

const settle = async () => {
    for (let i = 0; i < 20; i++) await Promise.resolve();
};

describe('the player', () => {
    it('makes the next piece while one plays, one at a time, and ends idle', async () => {
        const { player, log, sounds, mostInFlight } = makePlayer();
        const done = player.read({ owner: 'm1', segments: ['a', 'bb', 'ccc'], voice: 'v', speed: 1 });
        await settle();
        expect(player.getState()).toMatchObject({ status: 'playing', owner: 'm1' });
        // The second is made while the first sounds; the third waits for the second.
        expect(log.filter((line) => line.startsWith('make'))).toEqual(['make a v 1', 'make bb v 1']);
        sounds[0].end();
        await settle();
        expect(log.filter((line) => line.startsWith('make'))).toHaveLength(3);
        sounds[1].end();
        await settle();
        sounds[2].end();
        await done;
        expect(player.getState()).toEqual({ status: 'idle', owner: null, failure: null, failedOwner: null });
        expect(mostInFlight()).toBe(1);
        expect(log.filter((line) => line === 'release')).toHaveLength(3);
    });

    it('stops the one going when another is asked for, so two never sound together', async () => {
        const { player, sounds } = makePlayer();
        const first = player.read({ owner: 'm1', segments: ['a', 'b'], voice: 'v', speed: 1 });
        await settle();
        const second = player.read({ owner: 'm2', segments: ['c'], voice: 'v', speed: 1 });
        await settle();
        await first;
        expect(sounds[0].paused).toBe(true);
        expect(player.getState()).toMatchObject({ status: 'playing', owner: 'm2' });
        sounds[1].end();
        await second;
        expect(sounds).toHaveLength(2);
        expect(player.getState().status).toBe('idle');
    });

    it('stops on request and says nothing of it', async () => {
        const { player, sounds } = makePlayer();
        const done = player.read({ owner: 'm1', segments: ['a', 'b'], voice: 'v', speed: 1 });
        await settle();
        player.stop();
        await done;
        expect(sounds[0].paused).toBe(true);
        expect(sounds).toHaveLength(1);
        expect(player.getState()).toEqual({ status: 'idle', owner: null, failure: null, failedOwner: null });
    });

    it('says why a piece was not made, and ends idle', async () => {
        const { player, failOn } = makePlayer();
        failOn('a');
        await player.read({ owner: 'm1', segments: ['a'], voice: 'v', speed: 1 });
        expect(player.getState()).toEqual({ status: 'idle', owner: null, failure: 'busy', failedOwner: 'm1' });
        // The next reading starts clean.
        failOn('never');
        const next = player.read({ owner: 'm2', segments: ['b'], voice: 'v', speed: 1 });
        expect(player.getState().failure).toBeNull();
        await settle();
        player.stop();
        await next;
    });

    it('has nothing to do for no pieces', async () => {
        const { player } = makePlayer();
        await player.read({ owner: 'm1', segments: [], voice: 'v', speed: 1 });
        expect(player.getState().status).toBe('idle');
    });
});
