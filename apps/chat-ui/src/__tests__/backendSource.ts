import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

/**
 * A Rust source of the backend, for the tests that hold a number or a list of
 * the web app to the one the server has: `path` is under `apps/backend-rs`
 * (`harness/src/mcp.rs`, `src/api/files.rs`). The backend is four crates, and
 * a file moves between them (B5 moved the chat's tools to `harness/`); a test
 * that reads one fails by naming the path, not by finding nothing to compare
 * and passing.
 *
 * Not a test file: the tests that read the backend import it.
 */

const backendDir = fileURLToPath(new URL('../../../backend-rs/', import.meta.url));

export const backendSource = (path: string): string => {
    let text: string;
    try {
        text = readFileSync(`${backendDir}${path}`, 'utf8');
    } catch {
        throw new Error(`apps/backend-rs/${path} is not there: it has moved, and the test that reads it has to follow`);
    }
    if (!text.trim()) throw new Error(`apps/backend-rs/${path} is empty`);
    return text;
};
