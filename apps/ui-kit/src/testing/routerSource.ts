import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

/**
 * A Rust source of the AI-Router, for the tests that hold a number or a list
 * of a screen to the one the router has: `path` is under `apps/backend-rs` of
 * the AI-Router's repository (`router/src/policy.rs`, `harness/src/mcp.rs`,
 * `contract/src/ai_services.rs`). The router is several crates, and a file
 * moves between them (the answers' types moved from `core/` to `contract/`); a
 * test that reads one fails by naming the path, not by finding nothing to
 * compare and passing.
 *
 * Only the AI-Router's Rust is read here. The packages of this kit, the chat
 * and the router's admin screen belong to the AI-Router's repository, so their
 * tests may read that repository's Rust and no other: a test of RAG-System's
 * web app that holds a number to RAG-System's backend reads it through the
 * web app's own `backendSource` (apps/frontend-web/src/__tests__).
 *
 * Where the sources are is decided here and nowhere else: `apps/backend-rs`
 * beside the kit, which is the AI-Router's workspace in both layouts (the one
 * tree before the repository was split, and the AI-Router's repository after
 * it, which keeps the paths); `AI_ROUTER_SOURCE_DIR` names another directory.
 *
 * Not a test file, and not part of what the kit ships (it reads the disk): the
 * tests of the packages import it through the `./testing/routerSource` row.
 */

const routerDir = (process.env.AI_ROUTER_SOURCE_DIR ?? fileURLToPath(new URL('../../../backend-rs/', import.meta.url))).replace(/\/?$/, '/');

export const routerSource = (path: string): string => {
    let text: string;
    try {
        text = readFileSync(`${routerDir}${path}`, 'utf8');
    } catch {
        throw new Error(`${routerDir}${path} is not there: it has moved, and the test that reads it has to follow`);
    }
    if (!text.trim()) throw new Error(`${routerDir}${path} is empty`);
    return text;
};
