// `crypto.randomUUID()` exists only in a secure context (HTTPS, `localhost`,
// `127.0.0.1`, `file:`). Over plain HTTP on a LAN address, which is how a page
// is often reached, the property is simply absent and calling it throws
// `crypto.randomUUID is not a function`. This helper is the single place that
// decides how the screen mints an identifier, so a call site never touches
// `crypto` directly.

const HEX = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));

/** Lays 16 bytes out as a lowercase RFC 4122 string, stamping version 4 and variant 10. */
const formatV4 = (bytes: Uint8Array): string => {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let out = '';
    for (let i = 0; i < 16; i += 1) {
        if (i === 4 || i === 6 || i === 8 || i === 10) out += '-';
        out += HEX[bytes[i]];
    }
    return out;
};

/**
 * A random v4 identifier that works in every context the page can be served from.
 *
 * 1. `crypto.randomUUID()` when the browser exposes it (secure context).
 * 2. `crypto.getRandomValues()`, which is available in insecure contexts too,
 *    laid out as a v4 identifier by hand.
 * 3. `Math.random()` as the last resort for exotic embedders with no Web
 *    Crypto at all. These ids only need to be unique within one page session
 *    (a bundle draft's key), never secret.
 */
export const randomUUID = (): string => {
    const cryptoApi = globalThis.crypto;
    if (typeof cryptoApi?.randomUUID === 'function') {
        return cryptoApi.randomUUID();
    }
    const bytes = new Uint8Array(16);
    if (typeof cryptoApi?.getRandomValues === 'function') {
        cryptoApi.getRandomValues(bytes);
    } else {
        for (let i = 0; i < 16; i += 1) bytes[i] = Math.floor(Math.random() * 256);
    }
    return formatV4(bytes);
};
