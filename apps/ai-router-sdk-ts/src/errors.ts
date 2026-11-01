/**
 * What went wrong in a call to AI-Router, with the router's own `code`.
 *
 * The router answers a mistake with a code, not a sentence
 * (`{"type": "error", "error": {"type", "code", "message"}}`, docs/ai-router.md): a caller decides by
 * `code` (`model_not_found`, `rows_busy`, `files_full`, ...) and `status`, and shows its own words.
 */
export class AiRouterError extends Error {
  /** The HTTP status. 0 when the router did not answer (it is down, or the connection broke). */
  readonly status: number;
  /** The router's machine-readable code. `unreachable` when there was no answer, `unreadable` when the answer was not the router's. */
  readonly code: string;
  /** The router's error type (`invalid_request_error`, `rate_limit_error`, ...), when it sent one. */
  readonly type: string | undefined;
  /** The seconds the router asked to wait before the call is made again (`Retry-After`). */
  readonly retryAfterSeconds: number | undefined;
  /** Extra words the router adds to a few codes (the admin API's `detail`). */
  readonly detail: string | undefined;

  constructor(init: { status: number; code: string; message?: string; type?: string; retryAfterSeconds?: number; detail?: string; cause?: unknown }) {
    super(init.message ?? init.code, { cause: init.cause });
    this.name = 'AiRouterError';
    this.status = init.status;
    this.code = init.code;
    this.type = init.type;
    this.retryAfterSeconds = init.retryAfterSeconds;
    this.detail = init.detail;
  }

  /** The router could not be reached at all (no answer, a broken connection). */
  get unreachable(): boolean {
    return this.status === 0;
  }

  /**
   * The call may be made again later: the router is busy (429, 503) or was not reached.
   * A mistake of the request (400, 404) and a refusal of the token (401, 403) are not.
   */
  get temporary(): boolean {
    return this.status === 0 || this.status === 429 || this.status === 502 || this.status === 503;
  }

  /** The token is missing, wrong or revoked. */
  get invalidToken(): boolean {
    return this.status === 401;
  }
}

export const isAiRouterError = (error: unknown): error is AiRouterError => error instanceof AiRouterError;

/** The error of a response that is not a success: the router's own code when its body is the router's. */
export const errorFromResponse = async (response: Response): Promise<AiRouterError> => {
  const retry = Number(response.headers.get('retry-after'));
  const retryAfterSeconds = Number.isFinite(retry) && retry >= 0 && response.headers.has('retry-after') ? retry : undefined;
  let body: unknown;
  try {
    body = await response.json();
  } catch {
    // Not JSON (a proxy's page in front of the router).
  }
  const error = (body as { error?: Record<string, unknown> } | null)?.error;
  const code = typeof error?.code === 'string' ? error.code : undefined;
  if (code) {
    return new AiRouterError({
      status: response.status,
      code,
      message: typeof error?.message === 'string' ? error.message : code,
      type: typeof error?.type === 'string' ? error.type : undefined,
      detail: typeof error?.detail === 'string' ? error.detail : undefined,
      retryAfterSeconds,
    });
  }
  return new AiRouterError({ status: response.status, code: 'unreadable', message: `AI-Router answered ${response.status} with something that is not its error`, retryAfterSeconds });
};

/** A call that never got an answer. A call the caller cancelled is its own abort, not this. */
export const unreachable = (cause: unknown): AiRouterError =>
  new AiRouterError({ status: 0, code: 'unreachable', message: cause instanceof Error ? cause.message : String(cause), cause });
