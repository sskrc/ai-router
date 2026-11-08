// The short tokens are the chat server's (C5 of chat-product-split-2026-11-07.md); the client's name and where it points are P2's.
import type { SessionTokenRequest, SessionTokenResponse } from '@sskrc/chat-types/sessionTokens';
import type { FileObject, HostResult, HostResultAnswer, StopAnswer, TurnBody, TurnStreamEvent } from '@sskrc/chat-types/turn';
import { AiRouterError, errorFromResponse, unreachable } from './errors.js';
import { readSse } from './sse.js';

/** What a caller gives to reach AI-Router. */
export interface AiRouterClientOptions {
  /** Where the router is (`https://ai.example.com`); a trailing slash is fine. */
  baseUrl: string;
  /**
   * The token (the app's own, or a short one of the chat server's, `aics_…`). It is sent to this URL only.
   * The app's own token stays on the server: the browser is given a short one (`SessionTokens`).
   */
  token: string;
  /** For tests and for a proxy; defaults to the global `fetch`. */
  fetch?: typeof fetch;
  /** How long a call that is not a stream may take. Default 30 seconds. */
  timeoutMs?: number;
}

/** What `GET /v1/capabilities` says of a token, as far as the SDK reads it (the answer has more: services, tools, limits). */
export interface Capabilities {
  router: { version: string; public_url?: string };
  token: { id: string; name: string; default_class: string; max_class: string; files_bytes: number; files_ttl_seconds: number; [field: string]: unknown };
  rows: Array<{ id: string; service: string; kind: string; state: 'unknown' | 'up' | 'down'; label?: string; model?: string; images?: boolean; context_length?: number; [field: string]: unknown }>;
  bundles: Array<{ name: string; label: string; state: string; [field: string]: unknown }>;
  tools: { providers: Record<string, boolean>; off: string[]; names?: string[] };
  mcp_servers: string[];
  [field: string]: unknown;
}

/** The events of a turn, in the order the router made them, as they arrive. */
export interface TurnStream extends AsyncIterable<TurnStreamEvent> {
  /** The turn's id (`X-Turn-Id`): to follow it again, answer its calls and stop it by. */
  readonly turnId: string | undefined;
}

/** A body of bytes, as `uploadFile` takes it. */
export type FileData = Blob | ArrayBuffer | ArrayBufferView;

/**
 * Whose files a call reads and writes: the token's own, or, with `endUser`, the
 * end user's of the app's token (`X-AI-End-User`), whose turns (`end_user`) read
 * them. A short token's files are its user's whatever it says.
 */
export interface FileOwner {
  endUser?: string;
}

/** The header a file's call names its end user by: the name percent-encoded, so a name of any script fits in a header. */
export const END_USER_HEADER = 'x-ai-end-user';

type Json = Record<string, unknown> | unknown[];

/**
 * AI-Router's HTTP API, one method for each call a server makes. It speaks
 * what the router speaks (docs/ai-router.md) and adds nothing: the bodies and the
 * events are the types of `@sskrc/chat-types/turn`, and a mistake is an
 * `AiRouterError` that keeps the router's `code`.
 */
export class AiRouterClient {
  readonly baseUrl: string;
  /** A `#` field, not a TypeScript `private`: the latter is an ordinary property at run time, which `console.log`, `util.inspect`, `JSON.stringify` and an error reporter's serializer would show (ai-router-security-review-2026-11-01.md RS-26). */
  readonly #token: string;
  private readonly fetcher: typeof fetch;
  private readonly timeoutMs: number;

  constructor(options: AiRouterClientOptions) {
    this.baseUrl = options.baseUrl.replace(/\/+$/, '');
    this.#token = options.token;
    this.fetcher = options.fetch ?? ((input, init) => fetch(input, init));
    this.timeoutMs = options.timeoutMs ?? 30_000;
    if (!this.baseUrl) throw new Error('AiRouterClient needs the router\'s baseUrl');
    if (!this.#token) throw new Error('AiRouterClient needs a token');
  }

  /** What a serializer or `console.log` shows of the client: where it is, never the token. */
  toJSON(): { baseUrl: string } {
    return { baseUrl: this.baseUrl };
  }

  [Symbol.for('nodejs.util.inspect.custom')](): string {
    return `AiRouterClient { baseUrl: '${this.baseUrl}' }`;
  }

  /** The same router under another token (a short one made for a user). */
  withToken(token: string): AiRouterClient {
    return new AiRouterClient({ baseUrl: this.baseUrl, token, fetch: this.fetcher, timeoutMs: this.timeoutMs });
  }

  // ---- What the token can use.

  capabilities(options?: { signal?: AbortSignal }): Promise<Capabilities> {
    return this.json('GET', '/v1/capabilities', undefined, options?.signal);
  }

  /** The rows and bundles the token may name as a turn's `model`. */
  async models(options?: { signal?: AbortSignal }): Promise<Array<{ id: string; [field: string]: unknown }>> {
    const answer = await this.json<{ data: Array<{ id: string }> }>('GET', '/v1/models', undefined, options?.signal);
    return answer.data;
  }

  // ---- Turns (docs/ai-router.md, "ターン API").

  /**
   * Start a turn and read its events. Dropping the stream does not stop the
   * turn: it runs to its end and can be followed again (`followTurn`);
   * `stopTurn` stops it.
   */
  async startTurn(body: TurnBody, options?: { signal?: AbortSignal }): Promise<TurnStream> {
    return this.stream('POST', '/v1/turns', body, options?.signal);
  }

  /** The events of the turn after the number `after` (none: from the first), and those still to come. */
  async followTurn(turnId: string, after?: number, options?: { signal?: AbortSignal }): Promise<TurnStream> {
    const query = after === undefined ? '' : `?after=${encodeURIComponent(String(after))}`;
    return this.stream('GET', `/v1/turns/${encodeURIComponent(turnId)}/stream${query}`, undefined, options?.signal);
  }

  /**
   * The user's decision on the card that stopped the turn `turnId`: the next
   * turn's body (`messages` up to where it stopped) with `decision`, and the
   * events of the turn that goes on from it.
   */
  async decide(turnId: string, body: TurnBody & Required<Pick<TurnBody, 'decision'>>, options?: { signal?: AbortSignal }): Promise<TurnStream> {
    return this.stream('POST', `/v1/turns/${encodeURIComponent(turnId)}/decisions`, body, options?.signal);
  }

  /** The app's answer to a call of its tool. `call_not_waiting` (404) is the router having stopped waiting, or been answered already. */
  answerHostCall(turnId: string, result: HostResult, options?: { signal?: AbortSignal }): Promise<HostResultAnswer> {
    return this.json('POST', `/v1/turns/${encodeURIComponent(turnId)}/host-results`, result, options?.signal);
  }

  stopTurn(turnId: string, options?: { signal?: AbortSignal }): Promise<StopAnswer> {
    return this.json('POST', `/v1/turns/${encodeURIComponent(turnId)}/stop`, {}, options?.signal);
  }

  // ---- Short tokens.

  /**
   * A token for one user's screen: made for `end_user`, with an end, and with a
   * policy cut down from this token's (`narrow`). Only an app's own token can
   * make one (a short token cannot: 403 `session_token_not_allowed`).
   */
  createSessionToken(request: SessionTokenRequest, options?: { signal?: AbortSignal }): Promise<SessionTokenResponse> {
    return this.json('POST', '/v1/session-tokens', request, options?.signal);
  }

  // ---- The chat's files (`/v1/files`): kept for a while for the token or its end user, named `chat:<id>`.

  /**
   * Keep a file for the token, or for `endUser` of it; the answer's `id` is what a
   * turn's `input.files` and a tool's result's `files` name. What it is, is read off
   * its bytes (the `contentType` is the part's, not believed).
   */
  async uploadFile(file: FileData, options: { filename: string; contentType?: string; signal?: AbortSignal } & FileOwner): Promise<FileObject> {
    const part = file instanceof Blob || file instanceof ArrayBuffer ? file : new Uint8Array(file.buffer as ArrayBuffer, file.byteOffset, file.byteLength);
    const blob = file instanceof Blob ? file : new Blob([part], options.contentType ? { type: options.contentType } : {});
    const form = new FormData();
    form.append('file', blob, options.filename);
    return this.json('POST', '/v1/files', form, options.signal, ownerHeaders(options));
  }

  getFile(id: string, options?: { signal?: AbortSignal } & FileOwner): Promise<FileObject> {
    return this.json('GET', `/v1/files/${encodeURIComponent(id)}`, undefined, options?.signal, ownerHeaders(options));
  }

  async listFiles(options?: { signal?: AbortSignal } & FileOwner): Promise<FileObject[]> {
    return (await this.json<{ data: FileObject[] }>('GET', '/v1/files', undefined, options?.signal, ownerHeaders(options))).data;
  }

  deleteFile(id: string, options?: { signal?: AbortSignal } & FileOwner): Promise<{ id: string; object: 'file'; deleted: boolean }> {
    return this.json('DELETE', `/v1/files/${encodeURIComponent(id)}`, undefined, options?.signal, ownerHeaders(options));
  }

  /**
   * A file's bytes, as the server's response (a stream; the caller reads it or passes it on): a download of
   * the type found in it, which runs nothing (`nosniff`, a sandbox). `range` is the screen's `Range`, passed on.
   */
  async fileContent(id: string, options?: { signal?: AbortSignal; range?: string } & FileOwner): Promise<Response> {
    const headers = ownerHeaders(options);
    if (options?.range) headers.range = options.range;
    return this.send('GET', `/v1/files/${encodeURIComponent(id)}/content`, undefined, options?.signal, this.timeoutMs, headers);
  }

  // ---- The wire.

  private headers(body: unknown, extra: Record<string, string>): Record<string, string> {
    const headers: Record<string, string> = { ...extra, authorization: `Bearer ${this.#token}`, accept: 'application/json' };
    if (body !== undefined && !(body instanceof FormData)) headers['content-type'] = 'application/json';
    return headers;
  }

  /** One request. A response that is not a success is an `AiRouterError`; no answer at all is `unreachable`. */
  private async send(method: string, path: string, body: Json | FormData | undefined, signal: AbortSignal | undefined, timeoutMs: number | null, extra: Record<string, string> = {}): Promise<Response> {
    // A stream has no deadline: the caller's signal goes straight to `fetch` and
    // keeps ending the reading after the headers came. A call with a deadline
    // gets a signal of its own that the caller's signal and the timer both end.
    const control = timeoutMs === null ? undefined : new AbortController();
    const abort = () => control?.abort(signal?.reason);
    if (control) {
      if (signal?.aborted) abort();
      else signal?.addEventListener('abort', abort, { once: true });
    }
    const timer = control ? setTimeout(() => control.abort(new Error('timeout')), timeoutMs ?? undefined) : undefined;
    let response: Response;
    try {
      response = await this.fetcher(`${this.baseUrl}${path}`, {
        method,
        headers: this.headers(body, extra),
        body: body === undefined ? undefined : body instanceof FormData ? body : JSON.stringify(body),
        signal: control?.signal ?? signal,
      });
    } catch (error) {
      // The caller's own cancel stays an abort, as `fetch` raises it.
      if (signal?.aborted) throw error;
      throw unreachable(error);
    } finally {
      if (timer) clearTimeout(timer);
      if (control) signal?.removeEventListener('abort', abort);
    }
    if (!response.ok) throw await errorFromResponse(response);
    return response;
  }

  private async json<T>(method: string, path: string, body: Json | FormData | undefined, signal: AbortSignal | undefined, extra: Record<string, string> = {}): Promise<T> {
    const response = await this.send(method, path, body, signal, this.timeoutMs, extra);
    try {
      return (await response.json()) as T;
    } catch (error) {
      throw new AiRouterError({ status: response.status, code: 'unreadable', message: 'AI-Router\'s answer is not JSON', cause: error });
    }
  }

  private async stream(method: string, path: string, body: Json | undefined, signal: AbortSignal | undefined): Promise<TurnStream> {
    // A stream has no deadline of its own: the turn ends when it ends. The
    // caller's signal still ends the reading.
    const response = await this.send(method, path, body, signal, null);
    if (!response.body) throw new AiRouterError({ status: response.status, code: 'unreadable', message: 'AI-Router sent no stream' });
    return new RouterTurnStream(response.headers.get('x-turn-id') ?? undefined, response.body);
  }
}

/** The header that names whose files a call is of, when it names an end user. */
const ownerHeaders = (owner: FileOwner | undefined): Record<string, string> => (owner?.endUser ? { [END_USER_HEADER]: encodeURIComponent(owner.endUser) } : {});

class RouterTurnStream implements TurnStream {
  constructor(
    readonly turnId: string | undefined,
    private readonly body: ReadableStream<Uint8Array>,
  ) {}

  async *[Symbol.asyncIterator](): AsyncGenerator<TurnStreamEvent> {
    try {
      for await (const message of readSse(this.body)) {
        let event: TurnStreamEvent;
        try {
          event = JSON.parse(message.data) as TurnStreamEvent;
        } catch {
          // Not an event of the router's.
          continue;
        }
        if (typeof event?.type !== 'string') continue;
        if (typeof event.seq !== 'number') event.seq = message.id ?? 0;
        yield event;
      }
    } catch (error) {
      // A connection that breaks mid-stream is the router not being reached; the caller follows the turn again.
      if (error instanceof AiRouterError) throw error;
      if ((error as { name?: string })?.name === 'AbortError') throw error;
      throw unreachable(error);
    }
  }
}
