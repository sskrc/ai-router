import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

/**
 * A Rust source of the chat (`chat/apps/backend-rs`: the harness, the host
 * contract), for the tests that hold a number or a list of the screen to the
 * one the Rust has: `path` is under that directory (`harness/src/mcp.rs`). The
 * harness moved here from AI-Router's `apps/backend-rs` with C0 of
 * chat-product-split-2026-11-07.md, and so did these tests' reading of it
 * (`routerSource` of the AI types reads AI-Router's own). A file that is not
 * there fails by naming the path, not by finding nothing to compare and passing.
 *
 * Not a test file: the tests import it.
 */

const chatBackend = fileURLToPath(new URL('../../../backend-rs/', import.meta.url));

export const chatSource = (path: string): string => {
    let text: string;
    try {
        text = readFileSync(`${chatBackend}${path}`, 'utf8');
    } catch {
        throw new Error(`${chatBackend}${path} is not there: it has moved, and the test that reads it has to follow`);
    }
    if (!text.trim()) throw new Error(`${chatBackend}${path} is empty`);
    return text;
};
