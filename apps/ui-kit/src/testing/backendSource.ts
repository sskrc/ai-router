import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

/**
 * A Rust source of the backend, for the tests that hold a number or a list of
 * a screen to the one the server has: `path` is under `apps/backend-rs`
 * (`harness/src/mcp.rs`, `src/api/files.rs`). The backend is several crates,
 * and a file moves between them (B5 moved the chat's tools to `harness/`); a
 * test that reads one fails by naming the path, not by finding nothing to
 * compare and passing.
 *
 * The three screens that read the backend (the web app, the chat, the router's
 * admin screen) read it through this one. Where the backend's sources are is
 * decided here and nowhere else: `RAG_BACKEND_SOURCE_DIR` names the directory
 * when it is not `apps/backend-rs` beside the kit (the repository is split in
 * D2, and then each side sets this once).
 *
 * Not a test file, and not part of what the kit ships (it reads the disk): the
 * tests of the apps import it through the `./testing/backendSource` row.
 */

const backendDir = (process.env.RAG_BACKEND_SOURCE_DIR ?? fileURLToPath(new URL('../../../backend-rs/', import.meta.url))).replace(/\/?$/, '/');

export const backendSource = (path: string): string => {
    let text: string;
    try {
        text = readFileSync(`${backendDir}${path}`, 'utf8');
    } catch {
        throw new Error(`${backendDir}${path} is not there: it has moved, and the test that reads it has to follow`);
    }
    if (!text.trim()) throw new Error(`${backendDir}${path} is empty`);
    return text;
};
