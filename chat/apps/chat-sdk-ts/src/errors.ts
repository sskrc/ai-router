/**
 * The codes the chat server answers a call with, and the HTTP status each comes with
 * (`chat/README.md` says when each is said). A caller decides by `code` and shows its own words:
 * the server's `message` is the code again, never a sentence.
 *
 * `errors.test.ts` reads the server's sources and holds this table to them, both ways: a code the
 * server says is here with its status, and a code here is one the server says.
 */
export const CHAT_ERROR_STATUS = {
  // The token layer.
  invalid_token: 401,
  auth_throttled: 429,
  origin_not_allowed: 403,
  // A turn's request (`POST /v1/turns`, `…/decisions`).
  invalid_turn: 400,
  model_missing: 400,
  invalid_message: 400,
  too_many_messages: 400,
  too_many_files: 400,
  too_many_tools: 400,
  input_too_long: 400,
  invalid_app_prompt: 400,
  invalid_approval_mode: 400,
  invalid_priority: 400,
  invalid_builtin: 400,
  batch_not_supported: 400,
  host_tool_invalid_name: 400,
  host_tool_name_taken: 400,
  host_tool_duplicate: 400,
  host_tool_invalid_schema: 400,
  host_duplicate: 400,
  decision_missing: 400,
  invalid_decision: 400,
  approval_mode_not_allowed: 403,
  // Whom a request is for: the end user it names (a header, a body, a query), and a short token's own.
  invalid_end_user: 400,
  end_user_mismatch: 403,
  // Where a turn's model is called: the token's connections, AI-Router's binding.
  connection_not_allowed: 403,
  connection_not_configured: 500,
  router_token_missing: 403,
  router_token_refused: 424,
  router_unavailable: 503,
  model_not_found: 404,
  model_down: 503,
  // How many at once, and in a minute.
  too_many_running: 429,
  busy: 429,
  rate_limited: 429,
  // A turn that runs, or ran.
  turn_not_found: 404,
  call_not_waiting: 404,
  operation_not_found: 404,
  // Short tokens (`/v1/session-tokens`).
  invalid_session_token_request: 400,
  invalid_ttl: 400,
  narrowing_widens: 400,
  session_token_not_allowed: 403,
  session_token_not_found: 404,
  too_many_session_tokens: 429,
  // The chat's files (`/v1/files`).
  file_not_found: 404,
  files_not_allowed: 403,
  files_full: 507,
  file_too_large: 413,
  file_id_taken: 409,
  uploads_busy: 429,
  upload_idle: 408,
  invalid_multipart: 400,
  file_twice: 400,
  file_missing: 400,
  too_many_parts: 400,
  range_not_satisfiable: 416,
  // The server.
  not_found: 404,
  internal: 500,
} as const;

/** A code of the chat server's, or the SDK's own two: `unreachable` (no answer) and `unreadable` (an answer that is not the server's). */
export type ChatErrorCode = keyof typeof CHAT_ERROR_STATUS | 'unreachable' | 'unreadable';

/**
 * The statuses a call may be made again after (`temporary`), and why:
 *
 * - 0: the server did not answer (down, or the connection broke);
 * - 408 (`upload_idle`): an upload sent nothing for a while and was ended, its place and room given back;
 *   the same upload, sent again, is a new one;
 * - 429 (`too_many_running`, `busy`, `rate_limited`, `uploads_busy`, `too_many_session_tokens`,
 *   `auth_throttled`): too many at once or in a minute; `Retry-After` says when;
 * - 502, 504: a proxy in front of the server did not reach it;
 * - 503 (`router_unavailable`, `model_down`): AI-Router or the model does not answer now. `router_unavailable`
 *   with `Retry-After: 1` is a binding the server has just asked AI-Router about for the first time; with
 *   `5`, one that has not answered for a while. A turn refused so is not counted in the token's minute.
 *
 * None of the others is: a mistake of the request (400, 404, 409, 413, 416), a refusal of the token or of
 * what it may do (401, 403), a want of room that lasts (507 `files_full`), and the operator's settings
 * (424 `router_token_refused`, 500 `connection_not_configured`) last until somebody mends them.
 */
const TEMPORARY = new Set([0, 408, 429, 502, 503, 504]);

/**
 * What went wrong in a call to the chat server, with the server's own `code`.
 *
 * The server answers a mistake with a code, not a sentence
 * (`{"type": "error", "error": {"type", "code", "message"}}`): a caller decides by `code`
 * (`CHAT_ERROR_STATUS`) and `status`, and shows its own words.
 */
export class ChatServerError extends Error {
  /** The HTTP status. 0 when the server did not answer (it is down, or the connection broke). */
  readonly status: number;
  /** The server's machine-readable code. `unreachable` when there was no answer, `unreadable` when the answer was not the server's. */
  readonly code: ChatErrorCode | (string & {});
  /** The server's error type (`invalid_request_error`, `rate_limit_error`, ...), when it sent one. */
  readonly type: string | undefined;
  /** The seconds the server asked to wait before the call is made again (`Retry-After`). */
  readonly retryAfterSeconds: number | undefined;

  constructor(init: { status: number; code: string; message?: string; type?: string; retryAfterSeconds?: number; cause?: unknown }) {
    super(init.message ?? init.code, { cause: init.cause });
    this.name = 'ChatServerError';
    this.status = init.status;
    this.code = init.code;
    this.type = init.type;
    this.retryAfterSeconds = init.retryAfterSeconds;
  }

  /** The server could not be reached at all (no answer, a broken connection). */
  get unreachable(): boolean {
    return this.status === 0;
  }

  /** The call may be made again later, after `retryAfterSeconds` when the server said (the statuses and why: `TEMPORARY`). */
  get temporary(): boolean {
    return TEMPORARY.has(this.status);
  }

  /** The token is missing, wrong, revoked, or (a short token) past its end or made under a key since replaced. */
  get invalidToken(): boolean {
    return this.status === 401;
  }
}

export const isChatServerError = (error: unknown): error is ChatServerError => error instanceof ChatServerError;

/** The longest wait a `Retry-After` is believed for (a day). */
const LONGEST_WAIT = 86_400;

/**
 * `Retry-After` in whole seconds, as the chat server says it (`1`, `5`, `30`). Anything else (empty, a date,
 * `0x10`, `1e3`, a fraction, a sign, more than a day) is not taken for a number of seconds.
 */
const secondsOf = (value: string | null): number | undefined => {
  if (value === null || !/^\d{1,6}$/.test(value.trim())) return undefined;
  const seconds = Number(value.trim());
  return seconds <= LONGEST_WAIT ? seconds : undefined;
};

/** The error of a response that is not a success: the server's own code when its body is the server's. */
export const errorFromResponse = async (response: Response): Promise<ChatServerError> => {
  const retryAfterSeconds = secondsOf(response.headers.get('retry-after'));
  let body: unknown;
  try {
    body = await response.json();
  } catch {
    // Not JSON (a proxy's page in front of the server).
  }
  const error = (body as { error?: Record<string, unknown> } | null)?.error;
  const code = typeof error?.code === 'string' ? error.code : undefined;
  if (code) {
    return new ChatServerError({
      status: response.status,
      code,
      message: typeof error?.message === 'string' ? error.message : code,
      type: typeof error?.type === 'string' ? error.type : undefined,
      retryAfterSeconds,
    });
  }
  return new ChatServerError({ status: response.status, code: 'unreadable', message: `the chat server answered ${response.status} with something that is not its error`, retryAfterSeconds });
};

/** A call that never got an answer. A call the caller cancelled is its own abort, not this. */
export const unreachable = (cause: unknown): ChatServerError =>
  new ChatServerError({ status: 0, code: 'unreachable', message: cause instanceof Error ? cause.message : String(cause), cause });
