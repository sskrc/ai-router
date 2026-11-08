import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { Capabilities, RowInfo } from '@sskrc/chat-types/capabilities';
import type { HostToolOutcome } from '@sskrc/chat-types/hostTools';

/**
 * The chat server's API, played by a small HTTP server: what the SDK's tests run against. It keeps what the server
 * keeps of a turn (its events with their numbers, the calls waiting for an answer), of a short token (its user, its
 * end, whether it was revoked) and of a file (its holder), and answers the calls the SDK makes the way the server
 * does (`chat/README.md`): the same paths, the same `X-Turn-Id`, the same errors with their codes. What a turn does
 * is the test's: `script` gets the request and a handle on the turn.
 */
type Json = Record<string, unknown>;

export interface FakeTurn {
  readonly id: string;
  /** The body of the request that began it (a turn's, or a decision's). */
  readonly body: Json;
  /** An event of the stream: `type` and its fields; the number is the server's. */
  emit(event: Json): void;
  /** A call of the app's tool, as the server makes it; the outcome is what the app POSTed back. */
  call(call: { call_id: string; name: string; arguments: unknown; phase: 'preview' | 'execute'; operation_ref?: string }): Promise<HostToolOutcome>;
  /** The turn's end (`turn_end`), with what a finished turn holds. */
  end(fields?: Json): void;
  /** Whether the app asked to stop it. */
  readonly stopped: boolean;
  /** Resolves when the app asks to stop it. */
  readonly stopRequested: Promise<void>;
  /** Breaks the connection of every reader, as a network failure does: the turn goes on. */
  breakConnections(): void;
}

export interface RecordedRequest {
  method: string;
  path: string;
  headers: Record<string, string | string[] | undefined>;
  body: Json | undefined;
  rawBody: Buffer;
}

export interface ShortToken {
  token: string;
  id: string;
  /** The app's token that made it. */
  app: string;
  end_user: string;
  narrow?: unknown;
  expires_at: number;
  revoked: boolean;
}

export interface FakeChatServerOptions {
  /** The apps' tokens the server knows (everything else is 401). Short tokens (`aics_…`) are the ones it made. */
  tokens?: string[];
  /** What a turn does. `decision` is true for `POST /v1/turns/{id}/decisions`. */
  script?: (turn: FakeTurn, info: { decision: boolean }) => void | Promise<void>;
  /** The models of `/v1/capabilities`. Default one row, `row-a`, up. */
  rows?: RowInfo[];
  /** The built-in tools a turn is offered (`tools.names`). */
  toolNames?: string[];
  /** Short tokens are made, and every request under one is refused (as after the key was replaced each time). */
  refuseShortTokens?: boolean;
}

interface TurnState {
  turn: FakeTurn;
  events: Json[];
  readers: Set<{ res: ServerResponse; at: number }>;
  waiting: Map<string, (outcome: HostToolOutcome) => void>;
  over: boolean;
  stopped: boolean;
  stopResolve: () => void;
  /** Whose the turn is: the app's token and its end user (a short token's are its user's). */
  holder: string;
}

/** A row of `/v1/capabilities`, as the server says one. */
export const row = (name: string, fields: Partial<RowInfo> = {}): RowInfo => ({ id: `router/${name}`, name, connection: 'router', label: name, kind: 'row', state: 'up', external: false, ...fields });

export class FakeChatServer {
  readonly requests: RecordedRequest[] = [];
  readonly shortTokens: ShortToken[] = [];
  /** The files kept, with the holder (`<app token>/<end user>`) they were kept for. */
  readonly files: Array<{ id: string; filename: string; bytes: number; holder: string }> = [];
  private readonly server: Server;
  private readonly turns = new Map<string, TurnState>();
  private next = 1;
  url = '';

  constructor(private readonly options: FakeChatServerOptions = {}) {
    this.server = createServer((req, res) => void this.handle(req, res));
  }

  async start(): Promise<this> {
    await new Promise<void>((resolve) => this.server.listen(0, '127.0.0.1', resolve));
    this.url = `http://127.0.0.1:${(this.server.address() as AddressInfo).port}`;
    return this;
  }

  async close(): Promise<void> {
    for (const state of this.turns.values()) for (const reader of state.readers) reader.res.destroy();
    this.server.closeAllConnections();
    await new Promise<void>((resolve) => this.server.close(() => resolve()));
  }

  /** The requests that were made to `path` (a prefix), oldest first. */
  to(method: string, path: string): RecordedRequest[] {
    return this.requests.filter((request) => request.method === method && request.path.startsWith(path));
  }

  /** The short token is past its end from now on (as the clock would make it): the server refuses it, as every refused token, with 401. */
  expire(token: string): void {
    const short = this.shortTokens.find((entry) => entry.token === token);
    if (short) short.expires_at = 0;
  }

  private static error(res: ServerResponse, status: number, code: string, extra: Record<string, string> = {}): void {
    res.writeHead(status, { 'content-type': 'application/json', ...extra });
    res.end(JSON.stringify({ type: 'error', error: { type: status === 429 ? 'rate_limit_error' : 'invalid_request_error', code, message: code } }));
  }

  private capabilities(app: string, short: ShortToken | undefined): Capabilities {
    return {
      server: { name: 'ai-chat', version: 'fake' },
      token: { ...(short ? {} : { id: 't', name: app }), rate_per_minute: 600, concurrency: 4, concurrency_per_user: 2, files_bytes: 1000, files_bytes_per_user: 1000, files_ttl_seconds: 60, max_file_bytes: 1000, skip_confirmation: false },
      ...(short ? { short: { end_user: short.end_user, expires_at: short.expires_at } } : {}),
      router: { state: 'up', checked_at: 1 },
      connections: [{ name: 'router', kind: 'ai_router', state: 'up', checked_at: 1 }],
      rows: this.options.rows ?? [row('row-a')],
      services: [],
      tools: { providers: {}, off: [], names: this.options.toolNames ?? [] },
      mcp_servers: [],
    };
  }

  private async handle(req: IncomingMessage, res: ServerResponse): Promise<void> {
    const chunks: Buffer[] = [];
    for await (const chunk of req) chunks.push(chunk as Buffer);
    const rawBody = Buffer.concat(chunks);
    const url = new URL(req.url ?? '/', 'http://x');
    const isJson = String(req.headers['content-type'] ?? '').startsWith('application/json');
    const body = isJson && rawBody.length > 0 ? (JSON.parse(rawBody.toString()) as Json) : undefined;
    this.requests.push({ method: req.method ?? '', path: url.pathname + url.search, headers: req.headers, body, rawBody });

    // The token layer: an app's token, or a short token that is live (made here, not revoked, not past its end).
    const bearer = /^Bearer (.+)$/.exec(String(req.headers.authorization ?? ''))?.[1] ?? '';
    const known = this.options.tokens ?? ['aic_app'];
    const short = this.options.refuseShortTokens ? undefined : this.shortTokens.find((entry) => entry.token === bearer && !entry.revoked && entry.expires_at > Math.floor(Date.now() / 1000));
    if (!known.includes(bearer) && !short) return FakeChatServer.error(res, 401, 'invalid_token', { 'www-authenticate': 'Bearer' });
    const app = short ? short.app : bearer;
    const path = url.pathname;
    const method = req.method ?? '';

    // Whom a call is for: the end user named (percent-encoded, `+` is `+`), and a short token's own.
    const header = req.headers['x-ai-end-user'];
    let named: string | undefined;
    try {
      named = typeof header === 'string' ? decodeURIComponent(header) : undefined;
    } catch {
      return FakeChatServer.error(res, 400, 'invalid_end_user');
    }
    // A name is 1 to 256 characters, past the spaces around it.
    if (named !== undefined && named.trim() === '') return FakeChatServer.error(res, 400, 'invalid_end_user');
    if (short && named !== undefined && named !== short.end_user) return FakeChatServer.error(res, 403, 'end_user_mismatch');
    const holder = `${app}/${short?.end_user ?? named ?? ''}`;

    if (method === 'GET' && path === '/v1/capabilities') return json(res, this.capabilities(app, short));
    if (path === '/v1/session-tokens' || path.startsWith('/v1/session-tokens/')) return this.sessionTokens(method, path, url, body, app, short, res);
    if (method === 'POST' && path === '/v1/files') {
      const text = rawBody.toString('latin1');
      const filename = /filename="([^"]*)"/.exec(text)?.[1];
      if (!filename) return FakeChatServer.error(res, 400, 'file_missing');
      const id = `file_${this.files.length + 1}`;
      this.files.push({ id, filename, bytes: rawBody.length, holder });
      return json(res, { id, object: 'file', bytes: rawBody.length, created_at: 1, expires_at: 2, filename, purpose: 'input', mime_type: 'text/plain', kind: 'text', sha256: 'x' });
    }
    if (method === 'GET' && path === '/v1/files') {
      const data = this.files.filter((kept) => kept.holder === holder).map((kept) => ({ id: kept.id, object: 'file', filename: kept.filename, bytes: kept.bytes }));
      return json(res, { object: 'list', data, has_more: false });
    }
    const content = /^\/v1\/files\/([^/]+)\/content$/.exec(path);
    if (method === 'GET' && content) {
      // A file is its holder's: the token and the end user it was kept for.
      const file = this.files.find((kept) => kept.id === decodeURIComponent(content[1] ?? '') && kept.holder === holder);
      if (!file) return FakeChatServer.error(res, 404, 'file_not_found');
      const bytes = Buffer.from(`<p>the bytes of ${file.filename}</p>`);
      const safe = { 'content-type': 'text/html', 'accept-ranges': 'bytes', 'x-content-type-options': 'nosniff', 'content-security-policy': 'sandbox', 'content-disposition': `attachment; filename="${file.filename}"` };
      const range = /^bytes=(\d+)-(\d+)$/.exec(String(req.headers.range ?? ''));
      if (range) {
        const [first, last] = [Number(range[1]), Math.min(Number(range[2]), bytes.length - 1)];
        res.writeHead(206, { ...safe, 'content-length': String(last - first + 1), 'content-range': `bytes ${first}-${last}/${bytes.length}` });
        return void res.end(bytes.subarray(first, last + 1));
      }
      res.writeHead(200, { ...safe, 'content-length': String(bytes.length) });
      return void res.end(bytes);
    }
    const turnPath = /^\/v1\/turns(?:\/([^/]+)(?:\/(stream|stop|host-results|decisions))?)?$/.exec(path);
    if (turnPath) return this.turnRoute(method, turnPath[1], turnPath[2], url, body, holder, res);
    return FakeChatServer.error(res, 404, 'not_found');
  }

  private sessionTokens(method: string, path: string, url: URL, body: Json | undefined, app: string, short: ShortToken | undefined, res: ServerResponse): void {
    // A short token makes and revokes none.
    if (short) return FakeChatServer.error(res, 403, 'session_token_not_allowed');
    if (method === 'POST' && path === '/v1/session-tokens') {
      const request = body as { end_user?: string; narrow?: unknown; ttl_seconds?: number } | undefined;
      if (!request?.end_user) return FakeChatServer.error(res, 400, 'invalid_session_token_request');
      const id = `short${this.shortTokens.length + 1}`;
      const ttl = request.ttl_seconds ?? 3600;
      const made: ShortToken = { token: `aics_1.${id}.signed`, id, app, end_user: request.end_user, ...(request.narrow !== undefined ? { narrow: request.narrow } : {}), expires_at: Math.floor(Date.now() / 1000) + ttl, revoked: false };
      this.shortTokens.push(made);
      return json(res, { token: made.token, id, end_user: made.end_user, expires_at: made.expires_at, ttl_seconds: ttl });
    }
    if (method === 'DELETE') {
      const mine = this.shortTokens.filter((entry) => entry.app === app && !entry.revoked);
      const one = /^\/v1\/session-tokens\/([^/]+)$/.exec(path);
      if (one) {
        const found = mine.find((entry) => entry.id === decodeURIComponent(one[1] ?? ''));
        if (!found) return FakeChatServer.error(res, 404, 'session_token_not_found');
        found.revoked = true;
        return json(res, { revoked: 1 });
      }
      // The name in the query is read as the header's is: percent-encoding undone, `+` kept as `+` (a form's way would make it a space).
      const raw = /^end_user=([^&]*)$/.exec(url.search.slice(1))?.[1];
      if (raw === undefined) return FakeChatServer.error(res, 400, 'invalid_session_token_request');
      const user = decodeURIComponent(raw);
      const revoked = mine.filter((entry) => entry.end_user === user);
      for (const entry of revoked) entry.revoked = true;
      return json(res, { revoked: revoked.length });
    }
    return FakeChatServer.error(res, 404, 'not_found');
  }

  private async turnRoute(method: string, id: string | undefined, action: string | undefined, url: URL, body: Json | undefined, holder: string, res: ServerResponse): Promise<void> {
    if (method === 'POST' && id === undefined) return this.begin(body ?? {}, holder, res, false);
    const state = id ? this.turns.get(id) : undefined;
    if (method === 'POST' && action === 'decisions') {
      return this.begin(body ?? {}, holder, res, true);
    }
    if (!state || state.holder !== holder) return FakeChatServer.error(res, 404, 'turn_not_found');
    if (method === 'GET' && action === 'stream') {
      const after = Number(url.searchParams.get('after') ?? 0);
      return this.read(state, res, after);
    }
    if (method === 'POST' && action === 'stop') {
      const was = !state.over;
      state.stopped = true;
      state.stopResolve();
      return json(res, { turn_id: state.turn.id, stopped: was });
    }
    if (method === 'POST' && action === 'host-results') {
      const result = body as { call_id: string; outcome: HostToolOutcome };
      const waiting = state.waiting.get(result.call_id);
      if (!waiting) return FakeChatServer.error(res, 404, 'call_not_waiting');
      state.waiting.delete(result.call_id);
      waiting(result.outcome);
      return json(res, { turn_id: state.turn.id, call_id: result.call_id, accepted: true });
    }
    return FakeChatServer.error(res, 404, 'not_found');
  }

  private begin(body: Json, holder: string, res: ServerResponse, decision: boolean): void {
    const id = `turn-${this.next++}`;
    let stopResolve = () => {};
    const stopRequested = new Promise<void>((resolve) => {
      stopResolve = resolve;
    });
    const state: TurnState = { turn: undefined as unknown as FakeTurn, events: [], readers: new Set(), waiting: new Map(), over: false, stopped: false, stopResolve, holder };
    const emit = (event: Json) => {
      const numbered = { ...event, seq: state.events.length + 1 };
      state.events.push(numbered);
      for (const reader of state.readers) this.write(reader, numbered);
    };
    const model = String(body.model ?? '');
    state.turn = {
      id,
      body,
      emit,
      call: (call) =>
        new Promise((resolve) => {
          state.waiting.set(call.call_id, resolve);
          emit({ type: 'host_tool_call', ...call });
        }),
      end: (fields = {}) => {
        emit({ type: 'turn_end', status: 'done', answer: '', thinking: '', transcript_append: [], operations: [], sources: [], presented_files: [], todos: [], context_usage: null, row: model, ...fields });
        state.over = true;
        for (const reader of state.readers) reader.res.end();
        state.readers.clear();
      },
      get stopped() {
        return state.stopped;
      },
      stopRequested,
      breakConnections: () => {
        for (const reader of state.readers) reader.res.destroy();
        state.readers.clear();
      },
    };
    this.turns.set(id, state);
    this.read(state, res, 0);
    emit({ type: 'turn_started', turn_id: id, model, row: model, class: 'interactive' });
    void Promise.resolve(this.options.script?.(state.turn, { decision })).catch((error) => {
      state.turn.emit({ type: 'error', code: 'script', message: String(error) });
      state.turn.end({ status: 'failed' });
    });
  }

  private read(state: TurnState, res: ServerResponse, after: number): void {
    res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-store', 'x-turn-id': state.turn.id });
    const reader = { res, at: after };
    for (const event of state.events) if ((event.seq as number) > after) this.write(reader, event);
    if (state.over) return void res.end();
    state.readers.add(reader);
    res.on('close', () => state.readers.delete(reader));
  }

  private write(reader: { res: ServerResponse; at: number }, event: Json): void {
    reader.res.write(`id: ${event.seq}\nevent: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
  }
}

const json = (res: ServerResponse, value: unknown): void => {
  res.writeHead(200, { 'content-type': 'application/json' });
  res.end(JSON.stringify(value));
};
