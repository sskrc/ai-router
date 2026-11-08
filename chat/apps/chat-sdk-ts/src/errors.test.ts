import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { CHAT_ERROR_STATUS, ChatServerError } from './index.js';

/** The chat server's crate, next to this package in `chat/apps`. */
const SERVER = fileURLToPath(new URL('../../backend-rs/server/src', import.meta.url));
const HOST_TOOLS = fileURLToPath(new URL('../../backend-rs/harness/src/host_tools.rs', import.meta.url));

const STATUS: Record<string, number> = {
  BAD_REQUEST: 400,
  UNAUTHORIZED: 401,
  FORBIDDEN: 403,
  NOT_FOUND: 404,
  REQUEST_TIMEOUT: 408,
  CONFLICT: 409,
  PAYLOAD_TOO_LARGE: 413,
  RANGE_NOT_SATISFIABLE: 416,
  FAILED_DEPENDENCY: 424,
  TOO_MANY_REQUESTS: 429,
  INTERNAL_SERVER_ERROR: 500,
  SERVICE_UNAVAILABLE: 503,
  INSUFFICIENT_STORAGE: 507,
};

const rustFiles = (dir: string): string[] =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return name === 'tests' ? [] : rustFiles(path);
    return name.endsWith('.rs') && name !== 'tests.rs' && !name.endsWith('_tests.rs') ? [path] : [];
  });

/** A file's own code, without its test module (`#[cfg(test)] mod …` at its end). */
const ownCode = (path: string): string => {
  const text = readFileSync(path, 'utf8');
  const tests = text.search(/#\[cfg\(test\)\]\s*mod\s/);
  return tests < 0 ? text : text.slice(0, tests);
};

/** Every code the chat server answers a request with, and its status, as its sources say them. */
const serverCodes = (): Map<string, Set<number>> => {
  const found = new Map<string, Set<number>>();
  const add = (code: string, status: number) => found.set(code, new Set([...(found.get(code) ?? []), status]));
  for (const path of rustFiles(SERVER)) {
    const code = ownCode(path);
    // `ApiError::new(StatusCode::X, "code")` and the helpers that take a status and a code.
    for (const match of code.matchAll(/StatusCode::([A-Z_]+),\s*"([a-z_]+)"/g)) add(match[2] ?? '', STATUS[match[1] ?? ''] ?? -1);
    // `invalid("code")`: the 400 of a request's form (turns, files).
    for (const match of code.matchAll(/\binvalid\("([a-z_]+)"\)/g)) add(match[1] ?? '', 400);
    // The minute's refusals (`limits.rs`), answered with 429.
    if (path.endsWith('limits.rs')) for (const match of code.matchAll(/code: "([a-z_]+)"/g)) add(match[1] ?? '', 429);
  }
  // The app's tools a turn is given that the harness refuses (`HostToolError::code`, answered as `invalid(…)`: 400).
  for (const match of ownCode(HOST_TOOLS).matchAll(/=> "(host_[a-z_]+)"/g)) add(match[1] ?? '', 400);
  return found;
};

describe('the chat server\'s codes', () => {
  it('are the ones the server says, with the status it says them with, and no other', () => {
    const said = serverCodes();
    expect(said.size).toBeGreaterThan(50);
    const table = CHAT_ERROR_STATUS as Record<string, number>;
    for (const [code, statuses] of said) {
      expect([code, [...statuses]]).toEqual([code, [table[code]]]);
    }
    // A code the server no longer says is not kept here (`router_not_configured`, gone since C2a; `not_yet`, since C6).
    expect(Object.keys(table).filter((code) => !said.has(code))).toEqual([]);
    expect(table).not.toHaveProperty('router_not_configured');
    expect(table).not.toHaveProperty('not_yet');
  });

  it('are worth trying again when the server is busy or a dependency does not answer, and not when somebody has to mend something', () => {
    // Written out, not computed: a change of `temporary` has to be a change of this list.
    const again = ['auth_throttled', 'too_many_running', 'busy', 'rate_limited', 'too_many_session_tokens', 'uploads_busy', 'upload_idle', 'router_unavailable', 'model_down'];
    const temporary = Object.entries(CHAT_ERROR_STATUS)
      .filter(([code, status]) => new ChatServerError({ status, code }).temporary)
      .map(([code]) => code);
    expect(temporary.sort()).toEqual([...again].sort());
    for (const lasting of ['router_token_refused', 'router_token_missing', 'connection_not_allowed', 'connection_not_configured', 'narrowing_widens', 'end_user_mismatch', 'files_full', 'invalid_token', 'session_token_not_found', 'invalid_ttl']) {
      expect([lasting, new ChatServerError({ status: CHAT_ERROR_STATUS[lasting as keyof typeof CHAT_ERROR_STATUS], code: lasting }).temporary]).toEqual([lasting, false]);
    }
    // No answer at all, and a proxy that did not reach the server.
    expect([0, 502, 504].map((status) => new ChatServerError({ status, code: 'unreadable' }).temporary)).toEqual([true, true, true]);
  });
});
