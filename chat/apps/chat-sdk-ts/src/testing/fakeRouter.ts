import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { HostToolOutcome } from '@sskrc/chat-types/hostTools';

/**
 * AI-Router's turn API, played by a small HTTP server: what the SDK's tests
 * run against. It keeps what the router keeps of a turn (its events with their
 * numbers, the calls waiting for an answer) and answers the calls the SDK makes
 * the way the router does (`docs/ai-router.md`): the same paths, the same
 * `X-Turn-Id`, the same errors with their codes. What a turn does is the test's:
 * `script` gets the request and a handle on the turn.
 */
type Json = Record<string, unknown>;

export interface FakeTurn {
  readonly id: string;
  /** The body of the request that began it (a turn's, or a decision's). */
  readonly body: Json;
  /** An event of the stream: `type` and its fields; the number is the router's. */
  emit(event: Json): void;
  /** A call of the app's tool, as the router makes it; the outcome is what the app POSTed back. */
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

export interface FakeRouterOptions {
  /** Tokens the router knows (everything else is 401). `aics_`-prefixed ones are short tokens (the chat server's). */
  tokens?: string[];
  /** What a turn does. `decision` is true for `POST /v1/turns/{id}/decisions`. */
  script?: (turn: FakeTurn, info: { decision: boolean }) => void | Promise<void>;
}

interface TurnState {
  turn: FakeTurn;
  events: Json[];
  readers: Set<{ res: ServerResponse; at: number }>;
  waiting: Map<string, (outcome: HostToolOutcome) => void>;
  over: boolean;
  stopped: boolean;
  stopResolve: () => void;
  token: string;
}

export class FakeRouter {
  readonly requests: RecordedRequest[] = [];
  readonly shortTokens: Array<{ token: string; end_user: string; narrow?: unknown }> = [];
  /** The files kept, with the token and the end user (`X-AI-End-User`, decoded) they were kept under. */
  readonly files: Array<{ id: string; filename: string; bytes: number; token: string; endUser: string | undefined }> = [];
  private readonly server: Server;
  private readonly turns = new Map<string, TurnState>();
  private next = 1;
  url = '';

  constructor(private readonly options: FakeRouterOptions = {}) {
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

  private static error(res: ServerResponse, status: number, code: string, extra: Record<string, string> = {}): void {
    res.writeHead(status, { 'content-type': 'application/json', ...extra });
    res.end(JSON.stringify({ type: 'error', error: { type: status === 429 ? 'rate_limit_error' : 'invalid_request_error', code, message: code } }));
  }

  private async handle(req: IncomingMessage, res: ServerResponse): Promise<void> {
    const chunks: Buffer[] = [];
    for await (const chunk of req) chunks.push(chunk as Buffer);
    const rawBody = Buffer.concat(chunks);
    const url = new URL(req.url ?? '/', 'http://x');
    const isJson = String(req.headers['content-type'] ?? '').startsWith('application/json');
    const body = isJson && rawBody.length > 0 ? (JSON.parse(rawBody.toString()) as Json) : undefined;
    this.requests.push({ method: req.method ?? '', path: url.pathname + url.search, headers: req.headers, body, rawBody });

    const bearer = /^Bearer (.+)$/.exec(String(req.headers.authorization ?? ''))?.[1];
    const known = this.options.tokens ?? ['air_app'];
    if (!bearer || !(known.includes(bearer) || this.shortTokens.some((entry) => entry.token === bearer))) {
      return FakeRouter.error(res, 401, 'invalid_token', { 'www-authenticate': 'Bearer' });
    }
    const path = url.pathname;
    const method = req.method ?? '';

    if (method === 'GET' && path === '/v1/capabilities') {
      return json(res, { router: { version: 'fake' }, token: { id: 't', name: 'app', default_class: 'interactive', max_class: 'user_job', files_bytes: 1000, files_ttl_seconds: 60 }, rows: [{ id: 'row-a', service: 'ollama', kind: 'llm', state: 'up' }], bundles: [], tools: { providers: {}, off: [] }, mcp_servers: [] });
    }
    if (method === 'GET' && path === '/v1/models') return json(res, { object: 'list', data: [{ id: 'row-a', object: 'model' }] });
    if (method === 'POST' && path === '/v1/session-tokens') {
      if (bearer.startsWith('aics_')) return FakeRouter.error(res, 403, 'session_token_not_allowed');
      const request = body as { end_user: string; narrow?: unknown; ttl_seconds?: number };
      if (!request?.end_user) return FakeRouter.error(res, 400, 'invalid_session_token_request');
      const token = `aics_${this.shortTokens.length + 1}_${request.end_user}`;
      this.shortTokens.push({ token, end_user: request.end_user, narrow: request.narrow });
      return json(res, { token, id: `short${this.shortTokens.length}`, end_user: request.end_user, expires_at: Math.floor(Date.now() / 1000) + (request.ttl_seconds ?? 3600), ttl_seconds: request.ttl_seconds ?? 3600 });
    }
    const named = req.headers['x-ai-end-user'];
    const endUser = typeof named === 'string' ? decodeURIComponent(named) : undefined;
    if (method === 'POST' && path === '/v1/files') {
      const text = rawBody.toString('latin1');
      const filename = /filename="([^"]*)"/.exec(text)?.[1];
      if (!filename) return FakeRouter.error(res, 400, 'file_missing');
      const id = `file_${this.files.length + 1}`;
      this.files.push({ id, filename, bytes: rawBody.length, token: bearer, endUser });
      return json(res, { id, object: 'file', bytes: rawBody.length, created_at: 1, expires_at: 2, filename, purpose: 'input', mime_type: 'text/plain', kind: 'text', sha256: 'x' });
    }
    if (method === 'GET' && path === '/v1/files') {
      const data = this.files.filter((kept) => kept.token === bearer && kept.endUser === endUser).map((kept) => ({ id: kept.id, object: 'file', filename: kept.filename, bytes: kept.bytes }));
      return json(res, { object: 'list', data, has_more: false });
    }
    const content = /^\/v1\/files\/([^/]+)\/content$/.exec(path);
    if (method === 'GET' && content) {
      // A file is its holder's: the token and the end user it was kept under.
      const file = this.files.find((kept) => kept.id === decodeURIComponent(content[1] ?? '') && kept.token === bearer && kept.endUser === endUser);
      if (!file) return FakeRouter.error(res, 404, 'file_not_found');
      res.writeHead(200, { 'content-type': 'text/plain', 'content-security-policy': 'sandbox', 'x-content-type-options': 'nosniff' });
      return void res.end(`the bytes of ${file.filename}`);
    }
    const turnPath = /^\/v1\/turns(?:\/([^/]+)(?:\/(stream|stop|host-results|decisions))?)?$/.exec(path);
    if (turnPath) return this.turnRoute(method, turnPath[1], turnPath[2], url, body, bearer, res);
    return FakeRouter.error(res, 404, 'not_found');
  }

  private async turnRoute(method: string, id: string | undefined, action: string | undefined, url: URL, body: Json | undefined, bearer: string, res: ServerResponse): Promise<void> {
    if (method === 'POST' && id === undefined) return this.begin(body ?? {}, bearer, res, false);
    const state = id ? this.turns.get(id) : undefined;
    if (method === 'POST' && action === 'decisions') {
      return this.begin(body ?? {}, bearer, res, true);
    }
    if (!state || state.token !== bearer) return FakeRouter.error(res, 404, 'turn_not_found');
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
      if (!waiting) return FakeRouter.error(res, 404, 'call_not_waiting');
      state.waiting.delete(result.call_id);
      waiting(result.outcome);
      return json(res, { turn_id: state.turn.id, call_id: result.call_id, accepted: true });
    }
    return FakeRouter.error(res, 404, 'not_found');
  }

  private begin(body: Json, bearer: string, res: ServerResponse, decision: boolean): void {
    const id = `turn-${this.next++}`;
    let stopResolve = () => {};
    const stopRequested = new Promise<void>((resolve) => {
      stopResolve = resolve;
    });
    const state: TurnState = { turn: undefined as unknown as FakeTurn, events: [], readers: new Set(), waiting: new Map(), over: false, stopped: false, stopResolve, token: bearer };
    const emit = (event: Json) => {
      const numbered = { ...event, seq: state.events.length + 1 };
      state.events.push(numbered);
      for (const reader of state.readers) this.write(reader, numbered);
    };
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
        emit({ type: 'turn_end', status: 'done', answer: '', thinking: '', transcript_append: [], operations: [], sources: [], presented_files: [], todos: [], context_usage: null, row: 'row-a', ...fields });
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
    emit({ type: 'turn_started', turn_id: id, model: String(body.model ?? ''), row: 'row-a', class: 'interactive' });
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
