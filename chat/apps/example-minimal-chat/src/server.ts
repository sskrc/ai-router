import { readFile } from 'node:fs/promises';
import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  ChatBackend,
  ChatClient,
  ChatError,
  JsonFileConversationStore,
  chatStatus,
  isChatServerError,
  type Capabilities,
  type ScreenTurnRequest,
} from '@sskrc/chat-sdk';
import { Notes } from './notes.ts';
import { cookieKey, identityOf, newIdentity, RateLimit } from './identity.ts';
import { EXAMPLE_NARROWING } from './narrowing.ts';
import { createTools } from './tools.ts';

/**
 * A whole app that puts the chat (ai-chat) in its own page, with a tool of its own.
 *
 * The browser's chat (`<ai-chat>`) talks only to this server, under this app's own login (here a cookie with a
 * random id: a real app has its own sessions). This server talks to the chat server with the app's token, which
 * never reaches the browser, and for each user under a short token of the user's own, narrower than the app's
 * (`EXAMPLE_NARROWING`), which never reaches the browser either: what the page asks of the chat server (what the
 * chat can do, `/api/capabilities`) it asks of this server. The app's tool runs here, when the chat server asks for
 * it over the stream this server opened; the conversations are kept here.
 */
export interface ExampleConfig {
  /** Where the chat server is. */
  chatUrl: string;
  /** The app's token (`aic_…`). Stays here. */
  chatToken: string;
  /** Where the conversations and the notes are kept. */
  dataDir: string;
  host: string;
  port: number;
  /** A model's `name` (`/v1/capabilities` `rows`). Left out: the first the user's turns may call that is up. */
  model?: string;
  /** For the check: how long saving a note takes, so that the page can be seen waiting for it. */
  saveDelayMs?: number;
  /** Mark the cookie `Secure`: set it when the page is served over HTTPS. */
  secureCookie?: boolean;
}

const HERE = dirname(fileURLToPath(import.meta.url));
const PUBLIC = join(HERE, '..', 'public');
/** The chat's one-file build, as the package gives it (`pnpm --filter @sskrc/chat-ui build:bundle`). */
const bundle = (name: 'bundle' | 'bundle.css'): string => fileURLToPath(import.meta.resolve(`@sskrc/chat-ui/${name}`));

/** The page's policy: scripts and styles from this server only, none inline. The chat needs nothing more. */
const PAGE_POLICY = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; media-src 'self' blob: data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

const FILES: Record<string, { path: () => string; type: string }> = {
  '/': { path: () => join(PUBLIC, 'index.html'), type: 'text/html; charset=utf-8' },
  '/main.js': { path: () => join(PUBLIC, 'main.js'), type: 'text/javascript; charset=utf-8' },
  '/chatTransport.js': { path: () => join(PUBLIC, 'chatTransport.js'), type: 'text/javascript; charset=utf-8' },
  '/page.css': { path: () => join(PUBLIC, 'page.css'), type: 'text/css; charset=utf-8' },
  '/chat-ui/ai-chat.bundle.js': { path: () => bundle('bundle'), type: 'text/javascript; charset=utf-8' },
  '/chat-ui/ai-chat.bundle.css': { path: () => bundle('bundle.css'), type: 'text/css; charset=utf-8' },
};

class HttpError extends Error {
  readonly status: number;
  readonly code: string;

  // (No parameter properties: Node runs this file by taking its types out, which cannot rewrite them.)
  constructor(status: number, code: string, message = code) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

const send = (res: ServerResponse, status: number, body: unknown, headers: Record<string, string> = {}): void => {
  res.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store', ...headers });
  res.end(JSON.stringify(body));
};

const readJson = async (req: IncomingMessage, limit = 100_000): Promise<Record<string, unknown>> => {
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of req) {
    size += (chunk as Buffer).length;
    if (size > limit) throw new HttpError(413, 'body_too_large');
    chunks.push(chunk as Buffer);
  }
  if (size === 0) return {};
  try {
    const body: unknown = JSON.parse(Buffer.concat(chunks).toString('utf8'));
    if (body === null || typeof body !== 'object' || Array.isArray(body)) throw new Error('not an object');
    return body as Record<string, unknown>;
  } catch {
    throw new HttpError(400, 'invalid_json');
  }
};

const text = (value: unknown): string | undefined => (typeof value === 'string' ? value : undefined);

/** What the screen sends (`ChatTransport.startTurn`) as what the SDK runs. A text attachment is words the model reads with the message. */
const screenRequest = (body: Record<string, unknown>): ScreenTurnRequest => {
  const sessionId = text(body.session_id);
  if (!sessionId) throw new HttpError(400, 'session_missing');
  const attachments = Array.isArray(body.attachments) ? (body.attachments as Array<Record<string, unknown>>) : [];
  if (attachments.some((attachment) => attachment.kind !== 'text')) throw new HttpError(400, 'unsupported_attachment', 'this app takes text attachments only');
  const words = attachments.map((attachment) => `${text(attachment.name) ?? 'attachment'}:\n${text(attachment.content) ?? ''}`);
  const followup = body.operation_followup as { operation_id?: unknown; outcome?: unknown; answers?: unknown } | null | undefined;
  const message = text(body.text) ?? '';
  return {
    sessionId,
    text: message,
    modelText: [message, ...words].filter(Boolean).join('\n\n'),
    modelId: text(body.model_id) ?? null,
    language: body.language === 'ja' ? 'ja' : 'en',
    // "Always allow" is not taken from the screen: a screen is not trusted to say which cards may run unasked (the chat server refuses it to a token that may not skip confirmation, ai-router-security-review-2026-11-01.md RS-2).
    ...(typeof body.thinking === 'boolean' ? { thinking: body.thinking } : {}),
    hidden: body.hidden_user_message === true,
    ...(followup && typeof followup.operation_id === 'string' && typeof followup.outcome === 'string'
      ? {
          decision: {
            operationId: followup.operation_id,
            outcome: followup.outcome as 'approved',
            ...(Array.isArray(followup.answers) ? { answers: followup.answers as never } : {}),
          },
        }
      : {}),
  };
};

export interface RunningExample {
  readonly url: string;
  readonly server: Server;
  close(): Promise<void>;
}

export const startServer = async (config: ExampleConfig): Promise<RunningExample> => {
  const chat = new ChatClient({ baseUrl: config.chatUrl, token: config.chatToken });
  const notes = new Notes(join(config.dataDir, 'notes'));
  const instructions = new Map<string, string>();
  const backend = new ChatBackend({
    client: chat,
    store: new JsonFileConversationStore(join(config.dataDir, 'conversations')),
    tools: createTools(notes, { delayMs: config.saveDelayMs ?? 0 }),
    sessionTokens: { narrow: EXAMPLE_NARROWING },
    ...(config.model ? { model: config.model } : {}),
    turn: ({ owner }) => ({
      // This app's say in the turn: who the assistant is, what it may use, what the user asked of it.
      app_prompt: {
        identity: 'You are the notes assistant of a small example app.',
        rules: ['Keep what the user asks you to keep with save_note: the user confirms it before it is saved.', 'Say plainly what you did.'],
        cautions: [],
        child_rules: [],
      },
      instructions: instructions.get(owner) ?? '',
      // The chat's own tools (web, media, code) are not used here, only the app's: the user's token has none either (`EXAMPLE_NARROWING`).
      builtin: [],
    }),
    onError: (error, what) => console.warn(`chat: ${what}:`, error instanceof Error ? error.message : error),
  });

  /**
   * What the user's turns can do (the chat server's `/v1/capabilities` under the user's short token), read again after
   * a few seconds: the page's status (`chatStatus`: the models, the tools) and its "What it can do" are made of it.
   */
  const capabilities = new Map<string, { at: number; value: Promise<Capabilities> }>();
  const capabilitiesOf = (owner: string): Promise<Capabilities> => {
    const held = capabilities.get(owner);
    if (held && Date.now() - held.at < 5_000) return held.value;
    const value = backend.capabilities(owner);
    capabilities.set(owner, { at: Date.now(), value });
    value.catch(() => capabilities.delete(owner));
    // The users who have gone are not kept for ever.
    if (capabilities.size > 1_000) for (const [user, entry] of capabilities) if (Date.now() - entry.at >= 5_000) capabilities.delete(user);
    return value;
  };

  /**
   * The app's user. A real app has a login; this one gives each browser an id when it first opens the page, signs it
   * (`identity.ts`) and keeps it in a cookie. The page's own requests come with it: one that does not, or whose id this
   * server did not sign, is not anybody's.
   *
   * What it holds against, and what it does not: the id cannot be made up by a page or a person (the signature), the
   * requests and the conversations of one user and the new users of one address are limited, and a message is no
   * larger than the page's own limit. `Lax` (not `Strict`, which a link from another site would not carry, and `GET /`
   * would then make a new user of the reader, cut off from the conversations) is what lets the page be opened from a
   * link. It is not a login: whoever holds the cookie is the user. Put a real login in before the example is opened
   * to anyone but its author (ai-router-security-review-2026-11-01.md RS-25).
   */
  const key = cookieKey(join(config.dataDir, 'cookie.key'), process.env.EXAMPLE_COOKIE_SECRET);
  const cookieValue = (req: IncomingMessage): string | undefined => /(?:^|;\s*)example_user=([A-Za-z0-9._-]{8,200})/.exec(req.headers.cookie ?? '')?.[1];
  const userOf = (req: IncomingMessage): string | undefined => identityOf(key, cookieValue(req));
  const perUser = new RateLimit(240, 60_000);
  const newUsers = new RateLimit(20, 60_000);
  const signIn = (req: IncomingMessage, res: ServerResponse): void => {
    if (userOf(req)) return;
    // A new identity for a request that has none: not more than a few a minute for one address.
    if (!newUsers.allow(req.socket.remoteAddress ?? 'unknown')) throw new HttpError(429, 'rate_limited', 'too many new visitors from this address; try again in a minute');
    res.setHeader('set-cookie', `example_user=${newIdentity(key)}; Path=/; HttpOnly; SameSite=Lax${config.secureCookie ? '; Secure' : ''}`);
  };
  /** The most conversations one user keeps, and the longest message one turn takes. */
  const MAX_CONVERSATIONS = 100;
  const MAX_MESSAGE_CHARS = 20_000;

  const api = async (req: IncomingMessage, res: ServerResponse, url: URL, owner: string): Promise<void> => {
    const method = req.method ?? 'GET';
    const path = url.pathname;
    const conversations = backend.conversations;
    const notFound = () => {
      throw new HttpError(404, 'not_found');
    };

    if (method === 'GET' && path === '/api/status') return send(res, 200, chatStatus(await capabilitiesOf(owner)));
    if (method === 'GET' && path === '/api/capabilities') return send(res, 200, await capabilitiesOf(owner));
    if (method === 'GET' && path === '/api/preferences') return send(res, 200, preferences(instructions.get(owner) ?? ''));
    if (method === 'PUT' && path === '/api/preferences') {
      const value = text((await readJson(req)).custom_instructions) ?? '';
      instructions.set(owner, value.slice(0, 2000));
      return send(res, 200, preferences(instructions.get(owner) ?? ''));
    }
    if (method === 'GET' && path === '/api/search') return send(res, 200, await conversations.search(owner, url.searchParams.get('q') ?? ''));
    // The click on a card: approved, and answered with how the tool ran (its result, or why it failed) as soon as it has.
    // The turn goes on and answers; the page's next request (`/api/chat`, the same card) is that turn.
    const execute = /^\/api\/operations\/([A-Za-z0-9_-]+)\/execute$/.exec(path);
    if (method === 'POST' && execute) {
      const body = await readJson(req);
      const ran = await backend.execute(owner, execute[1] ?? '', {
        modelId: text(body.model_id) ?? null,
        language: body.language === 'ja' ? 'ja' : 'en',
      });
      if (ran.status === 'failed') throw new HttpError(409, 'operation_failed', ran.error);
      return send(res, 200, { operation_result: { status: 'executed', content: ran.content, summary: ran.summary }, context: ran.summary ?? ran.content });
    }
    if (method === 'POST' && path === '/api/chat') {
      const turn = screenRequest(await readJson(req, 200_000));
      if ((turn.text ?? '').length > MAX_MESSAGE_CHARS || (turn.modelText ?? '').length > MAX_MESSAGE_CHARS * 2) throw new HttpError(413, 'message_too_long', `a message is at most ${MAX_MESSAGE_CHARS} characters`);
      const live = await backend.run(owner, turn);
      const response = live.response();
      res.writeHead(response.status, Object.fromEntries(response.headers));
      await pipe(response, res);
      return;
    }

    if (path === '/api/sessions') {
      if (method === 'GET') return send(res, 200, await conversations.list(owner, Number(url.searchParams.get('limit')) || 200));
      if (method === 'POST') {
        if ((await conversations.list(owner, MAX_CONVERSATIONS + 1)).length >= MAX_CONVERSATIONS) throw new HttpError(429, 'too_many_conversations', `at most ${MAX_CONVERSATIONS} conversations: delete one first`);
        return send(res, 201, await conversations.create(owner, text((await readJson(req)).model_id) ?? null));
      }
      return notFound();
    }
    const session = /^\/api\/sessions\/([A-Za-z0-9-]+)(?:\/(stream|stop|truncate|messages\/([A-Za-z0-9-]+)\/details))?$/.exec(path);
    if (!session) return notFound();
    const [, id = '', action, messageId] = session;
    if (!action) {
      if (method === 'GET') {
        const detail = await backend.detail(owner, id, { before: url.searchParams.get('before') ?? undefined });
        return detail ? send(res, 200, detail) : notFound();
      }
      if (method === 'PATCH') {
        const body = await readJson(req);
        const patched = await conversations.patch(owner, id, {
          ...(text(body.title) !== undefined ? { title: text(body.title) } : {}),
          ...(body.model_id === null || text(body.model_id) !== undefined ? { model_id: (body.model_id as string | null) ?? null } : {}),
          ...(typeof body.pinned === 'boolean' ? { pinned: body.pinned } : {}),
        });
        return patched ? send(res, 200, patched) : notFound();
      }
      if (method === 'DELETE') {
        await conversations.remove(owner, id);
        return send(res, 200, { deleted: true });
      }
      return notFound();
    }
    if (action === 'stream' && method === 'GET') {
      const joined = backend.follow(owner, id);
      if (!joined) {
        res.writeHead(204);
        return void res.end();
      }
      res.writeHead(joined.status, Object.fromEntries(joined.headers));
      return pipe(joined, res);
    }
    if (action === 'stop' && method === 'POST') {
      return (await backend.stop(owner, id)) ? send(res, 200, { stopped: true }) : notFound();
    }
    if (action === 'truncate' && method === 'POST') {
      const from = Number((await readJson(req)).from_seq);
      if (!Number.isInteger(from) || from < 1) throw new HttpError(400, 'invalid_from_seq');
      return (await conversations.truncate(owner, id, from)) ? send(res, 200, { truncated: true }) : notFound();
    }
    if (messageId && method === 'GET') {
      const part = url.searchParams.get('part') === 'thinking' ? 'thinking' : 'trace';
      const details = await conversations.messageDetails(owner, id, messageId, part);
      return details ? send(res, 200, details) : notFound();
    }
    return notFound();
  };

  const server = createServer((req, res) => {
    void (async () => {
      try {
        const url = new URL(req.url ?? '/', 'http://localhost');
        const file = FILES[url.pathname];
        if (url.pathname === '/favicon.ico') {
          res.writeHead(204);
          return void res.end();
        }
        if (file && (req.method === 'GET' || req.method === 'HEAD')) {
          if (url.pathname === '/') signIn(req, res);
          res.writeHead(200, { 'content-type': file.type, 'cache-control': 'no-store', 'content-security-policy': PAGE_POLICY, 'x-content-type-options': 'nosniff', 'referrer-policy': 'no-referrer' });
          return void res.end(req.method === 'HEAD' ? undefined : await readFile(file.path()));
        }
        if (!url.pathname.startsWith('/api/')) throw new HttpError(404, 'not_found');
        // A request that changes something comes from this app's own page: a page of another site cannot make the browser send it.
        const origin = req.headers.origin;
        if (req.method !== 'GET' && origin && new URL(origin).host !== req.headers.host) throw new HttpError(403, 'forbidden_origin');
        const owner = userOf(req);
        if (!owner) throw new HttpError(401, 'no_session', 'open the page first');
        if (!perUser.allow(owner)) throw new HttpError(429, 'rate_limited', 'too many requests; wait a moment');
        await api(req, res, url, owner);
      } catch (error) {
        if (res.headersSent) return void res.end();
        const known = error instanceof HttpError ? { status: error.status, code: error.code, message: error.message } : error instanceof ChatError ? { status: error.status, code: error.code, message: error.message } : isChatServerError(error) ? { status: error.invalidToken ? 502 : error.temporary ? 503 : 502, code: error.code, message: error.message } : undefined;
        if (!known) console.error(error);
        send(res, known?.status ?? 500, { error: { code: known?.code ?? 'internal_error', message: known?.message ?? 'something went wrong' } });
      }
    })();
  });
  await new Promise<void>((resolve) => server.listen(config.port, config.host, resolve));
  const address = server.address() as AddressInfo;
  return {
    url: `http://${config.host}:${address.port}`,
    server,
    close: () =>
      new Promise<void>((resolve) => {
        server.closeAllConnections();
        server.close(() => resolve());
      }),
  };
};

const preferences = (custom: string) => ({ custom_instructions: custom, enabled: true, max_chars: 2000, prompt_section: custom });

/** A response's body to the client, until it ends or the client goes away. */
const pipe = async (response: Response, res: ServerResponse): Promise<void> => {
  const reader = (response.body as ReadableStream<Uint8Array>).getReader();
  res.on('close', () => void reader.cancel().catch(() => undefined));
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!res.write(value)) await new Promise((resolve) => res.once('drain', resolve));
    }
  } catch {
    // The client went away: the turn runs on.
  }
  res.end();
};

const env = (name: string, fallback?: string): string => {
  const value = process.env[name] ?? fallback;
  if (value === undefined || value === '') throw new Error(`${name} is not set`);
  return value;
};

// `node src/server.ts`: CHAT_URL and CHAT_TOKEN say where the chat server is and who the app is.
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const started = await startServer({
    chatUrl: env('CHAT_URL'),
    chatToken: env('CHAT_TOKEN'),
    dataDir: env('EXAMPLE_DATA_DIR', join(HERE, '..', 'data')),
    host: env('HOST', '127.0.0.1'),
    port: Number(env('PORT', '3000')),
    ...(process.env.CHAT_MODEL ? { model: process.env.CHAT_MODEL } : {}),
    secureCookie: process.env.SECURE_COOKIE === '1',
    ...(process.env.EXAMPLE_SAVE_DELAY_MS ? { saveDelayMs: Number(process.env.EXAMPLE_SAVE_DELAY_MS) } : {}),
  });
  console.log(`example-minimal-chat: ${started.url}`);
  const stop = () => void started.close().then(() => process.exit(0));
  process.on('SIGINT', stop);
  process.on('SIGTERM', stop);
}
