import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

/**
 * A Rust source of the AI-Router, for the tests that hold a number or a list
 * of a screen to the one the router has: `path` is under `apps/backend-rs`
 * (`router/src/policy.rs`, `contract/src/ai_services.rs`). The chat's own Rust (the
 * harness) is in the repository `sskrc/ai-chat`, which reads it by its own `chatSource`.
 * The router is several crates, and a file moves between them (the answers'
 * types moved from `core/` to `contract/`); a test that reads one fails by
 * naming the path, not by finding nothing to compare and passing.
 *
 * It is the AI types' because it is the other half of what they are: the
 * types are what the router's Rust writes for the screens, and this is where a
 * screen's test reads what the Rust does not write (a limit, a list). The
 * screens of this repository (the admin screen) import it. It was
 * the kit's until the kit became a repository of its own, which knows no app
 * (ai-router-rag-remnants-rn9-2026-11-07.md).
 *
 * Where the sources are is decided here and nowhere else: `apps/backend-rs`
 * beside this package; `AI_ROUTER_SOURCE_DIR` names another directory (a copy
 * of the package installed from a Release's tarball has no router beside it).
 *
 * Not a test file, and not part of what an app ships (it reads the disk): the
 * tests import it through the `./testing/routerSource` row.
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
