import { afterEach, describe, expect, it, vi } from 'vitest';
import { randomUUID } from '../randomId';

const V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

/**
 * Swap `globalThis.crypto` for the duration of one test. Node exposes the
 * full Web Crypto object; the app is also served over plain HTTP where the
 * browser hides `randomUUID` but keeps `getRandomValues`, and a handful of
 * embedders expose neither.
 */
const withCrypto = (value: unknown) => {
    vi.stubGlobal('crypto', value);
};

afterEach(() => {
    vi.unstubAllGlobals();
});

describe('randomUUID', () => {
    it('does not collide across a large batch on the native path', () => {
        const ids = new Set(Array.from({ length: 5_000 }, () => randomUUID()));
        expect(ids.size).toBe(5_000);
    });

    it('delegates to crypto.randomUUID when the browser exposes it', () => {
        const native = vi.fn(() => '11111111-2222-4333-8444-555555555555');
        withCrypto({ randomUUID: native, getRandomValues: globalThis.crypto.getRandomValues.bind(globalThis.crypto) });
        expect(randomUUID()).toBe('11111111-2222-4333-8444-555555555555');
        expect(native).toHaveBeenCalledTimes(1);
    });

    it('builds a v4 UUID from getRandomValues in an insecure context', () => {
        // This is the shape of `crypto` at http://<lan-ip>/: `randomUUID` is
        // absent, `getRandomValues` is not. The old call sites threw here.
        const getRandomValues = vi.fn((buf: Uint8Array) => {
            for (let i = 0; i < buf.length; i += 1) buf[i] = 0xff;
            return buf;
        });
        withCrypto({ getRandomValues });
        const id = randomUUID();
        expect(getRandomValues).toHaveBeenCalledTimes(1);
        expect(id).toMatch(V4);
        // Version and variant nibbles are stamped even on an all-ones input.
        expect(id).toBe('ffffffff-ffff-4fff-bfff-ffffffffffff');
    });

    it('still produces a well-formed v4 UUID with no Web Crypto at all', () => {
        withCrypto(undefined);
        const seen = new Set<string>();
        for (let i = 0; i < 200; i += 1) {
            const id = randomUUID();
            expect(id).toMatch(V4);
            seen.add(id);
        }
        expect(seen.size).toBe(200);
    });

    it('never touches the input beyond the version and variant bytes', () => {
        const getRandomValues = (buf: Uint8Array) => {
            for (let i = 0; i < buf.length; i += 1) buf[i] = i;
            return buf;
        };
        withCrypto({ getRandomValues });
        // bytes 0..15 = 00 01 02 03 | 04 05 | 06 07 | 08 09 | 0a 0b 0c 0d 0e 0f
        // byte 6 (0x06) -> 0x46, byte 8 (0x08) -> 0x88
        expect(randomUUID()).toBe('00010203-0405-4607-8809-0a0b0c0d0e0f');
    });
});
