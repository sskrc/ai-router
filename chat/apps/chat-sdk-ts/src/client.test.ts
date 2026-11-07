import { afterEach, describe, expect, it } from 'vitest';
import { AiRouterClient, AiRouterError, SessionTokens, chatStatus, isAiRouterError, readSse, type Capabilities } from './index.js';
import { FakeRouter } from './testing/fakeRouter.js';

const stream = (...chunks: string[]): ReadableStream<Uint8Array> => {
  const encoder = new TextEncoder();
  return new ReadableStream({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(encoder.encode(chunk));
      controller.close();
    },
  });
};

const collect = async (body: ReadableStream<Uint8Array>) => {
  const found = [];
  for await (const message of readSse(body)) found.push(message);
  return found;
};

describe('readSse', () => {
  it('puts an event together from lines split anywhere in a chunk', async () => {
    const found = await collect(stream('id: 3\nevent: con', 'tent\ndata: {"a"', ':1}\n', '\n', ': keep-alive\n\nid: 4\ndata: x\ndata: y\n\n'));
    expect(found).toEqual([
      { id: 3, event: 'content', data: '{"a":1}' },
      { id: 4, event: undefined, data: 'x\ny' },
    ]);
  });

  it('reads CRLF lines, a last event with no blank line after, and skips an event with no data', async () => {
    const found = await collect(stream('event: a\r\n\r\nid: 1\r\ndata: one\r\n\r\ndata: tail'));
    expect(found).toEqual([
      { id: 1, event: undefined, data: 'one' },
      { id: undefined, event: undefined, data: 'tail' },
    ]);
  });

  it('keeps multi-byte characters whole across chunks', async () => {
    const bytes = new TextEncoder().encode('data: あいう\n\n');
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(bytes.slice(0, 8));
        controller.enqueue(bytes.slice(8));
        controller.close();
      },
    });
    expect((await collect(body))[0]?.data).toBe('あいう');
  });
});

describe('AiRouterClient', () => {
  let router: FakeRouter | undefined;
  afterEach(async () => {
    await router?.close();
    router = undefined;
  });

  const connect = async (options: ConstructorParameters<typeof FakeRouter>[0] = {}, token = 'air_app') => {
    router = await new FakeRouter(options).start();
    return new AiRouterClient({ baseUrl: `${router.url}/`, token });
  };

  it('sends the token as a bearer, and reads capabilities and models', async () => {
    const client = await connect();
    expect((await client.capabilities()).rows[0]?.id).toBe('row-a');
    expect((await client.models())[0]?.id).toBe('row-a');
    expect(router?.requests[0]?.headers.authorization).toBe('Bearer air_app');
  });

  it('keeps the router\'s code in the error, and says what is worth trying again', async () => {
    const wrong = await connect({}, 'air_nope');
    const error = await wrong.capabilities().catch((reason: unknown) => reason);
    expect(isAiRouterError(error)).toBe(true);
    expect(error).toMatchObject({ status: 401, code: 'invalid_token', invalidToken: true, temporary: false });
    await router?.close();

    const client = await connect();
    const missing = await client.getFile('file_x').catch((reason: unknown) => reason);
    expect(missing).toMatchObject({ status: 404, code: 'not_found', unreachable: false });
  });

  it('knows a busy router (429 with Retry-After) and one that did not answer', async () => {
    const busy = new AiRouterClient({
      baseUrl: 'http://router.test',
      token: 'air_app',
      fetch: async () => new Response(JSON.stringify({ type: 'error', error: { type: 'rate_limit_error', code: 'rows_busy', message: 'rows_busy' } }), { status: 429, headers: { 'retry-after': '7' } }),
    });
    expect(await busy.models().catch((reason: unknown) => reason)).toMatchObject({ status: 429, code: 'rows_busy', retryAfterSeconds: 7, temporary: true });

    const proxy = new AiRouterClient({ baseUrl: 'http://router.test', token: 'air_app', fetch: async () => new Response('<html>bad gateway</html>', { status: 502 }) });
    expect(await proxy.models().catch((reason: unknown) => reason)).toMatchObject({ status: 502, code: 'unreadable', temporary: true });

    const down = new AiRouterClient({ baseUrl: 'http://127.0.0.1:1', token: 'air_app', timeoutMs: 2000 });
    const error = await down.models().catch((reason: unknown) => reason);
    expect(error).toBeInstanceOf(AiRouterError);
    expect(error).toMatchObject({ status: 0, code: 'unreachable', unreachable: true, temporary: true });
  });

  it('does not turn a call the caller cancelled into "unreachable"', async () => {
    const client = await connect();
    const control = new AbortController();
    control.abort();
    const error = await client.capabilities({ signal: control.signal }).catch((reason: unknown) => reason);
    expect(isAiRouterError(error)).toBe(false);
    expect((error as { name?: string }).name).toBe('AbortError');
  });

  it('reads a turn\'s events with their numbers, and follows it from where it was', async () => {
    const client = await connect({
      script: (turn) => {
        turn.emit({ type: 'content', content: 'a', step: 1 });
        turn.emit({ type: 'content', content: 'b', step: 1 });
        turn.end({ answer: 'ab' });
      },
    });
    const first = await client.startTurn({ model: 'row-a' });
    expect(first.turnId).toBe('turn-1');
    const all = [];
    for await (const event of first) all.push(event);
    expect(all.map((event) => [event.seq, event.type])).toEqual([[1, 'turn_started'], [2, 'content'], [3, 'content'], [4, 'turn_end']]);

    const again = [];
    for await (const event of await client.followTurn('turn-1', 2)) again.push(event.seq);
    expect(again).toEqual([3, 4]);
  });

  it('stops reading when the caller stops, and closes the connection', async () => {
    const client = await connect({ script: (turn) => void turn.emit({ type: 'content', content: 'x', step: 1 }) });
    const control = new AbortController();
    const events = await client.startTurn({ model: 'row-a' }, { signal: control.signal });
    const seen: string[] = [];
    const reading = (async () => {
      for await (const event of events) {
        seen.push(event.type);
        if (seen.length === 2) control.abort();
      }
    })();
    await expect(reading).rejects.toMatchObject({ name: 'AbortError' });
    expect(seen).toEqual(['turn_started', 'content']);
  });

  it('answers a call, and a call that is not waiting is the router\'s 404', async () => {
    const client = await connect({
      script: async (turn) => {
        const outcome = await turn.call({ call_id: 'c1', name: 'save', arguments: {}, phase: 'execute' });
        turn.end({ answer: outcome.status });
      },
    });
    const turn = await client.startTurn({ model: 'row-a' });
    const reading = (async () => {
      const kinds: string[] = [];
      for await (const event of turn) {
        kinds.push(event.type);
        if (event.type === 'host_tool_call') {
          await client.answerHostCall(turn.turnId as string, { call_id: 'c1', outcome: { status: 'done', content: 'ok', images: [] } });
        }
      }
      return kinds;
    })();
    expect(await reading).toEqual(['turn_started', 'host_tool_call', 'turn_end']);
    const late = await client.answerHostCall('turn-1', { call_id: 'c1', outcome: { status: 'done', content: 'ok', images: [] } }).catch((reason: unknown) => reason);
    expect(late).toMatchObject({ status: 404, code: 'call_not_waiting' });
  });

  it('uploads a file as multipart and gives back the router\'s record', async () => {
    const client = await connect();
    const file = await client.uploadFile(new TextEncoder().encode('hello'), { filename: 'note.txt', contentType: 'text/plain' });
    expect(file).toMatchObject({ id: 'file_1', object: 'file', filename: 'note.txt' });
    const request = router?.to('POST', '/v1/files')[0];
    expect(String(request?.headers['content-type'])).toMatch(/^multipart\/form-data; boundary=/);
    expect(request?.rawBody.toString()).toContain('hello');
  });

  it('names a file\'s end user in its header, percent-encoded, and passes a range on', async () => {
    const client = await connect();
    const file = await client.uploadFile(new TextEncoder().encode('hers'), { filename: 'a.txt', endUser: 'さくら/team' });
    expect(router?.to('POST', '/v1/files')[0]?.headers['x-ai-end-user']).toBe('%E3%81%95%E3%81%8F%E3%82%89%2Fteam');
    expect(router?.files[0]).toMatchObject({ id: file.id, endUser: 'さくら/team' });
    const content = await client.fileContent(file.id, { endUser: 'さくら/team', range: 'bytes=0-1' });
    expect(await content.text()).toBe('the bytes of a.txt');
    expect(router?.to('GET', `/v1/files/${file.id}/content`)[0]?.headers).toMatchObject({ range: 'bytes=0-1', 'x-ai-end-user': '%E3%81%95%E3%81%8F%E3%82%89%2Fteam' });
    expect(await client.fileContent(file.id).catch((reason: unknown) => reason)).toMatchObject({ status: 404, code: 'file_not_found' });
    expect(await client.listFiles({ endUser: 'さくら/team' })).toMatchObject([{ id: file.id }]);
    expect(await client.listFiles()).toEqual([]);
    const lists = router?.requests.filter((request) => request.method === 'GET' && request.path === '/v1/files') ?? [];
    expect(lists.map((request) => request.headers['x-ai-end-user'])).toEqual(['%E3%81%95%E3%81%8F%E3%82%89%2Fteam', undefined]);
  });
});

describe('the tokens the SDK holds', () => {
  // RS-26: a TypeScript `private` is an ordinary property at run time; `console.log`, `util.inspect` and `JSON.stringify` (an error reporter's) must not show a token.
  it('are in no property a serializer or an inspector reads', async () => {
    const { inspect } = await import('node:util');
    const router = await new FakeRouter({ tokens: ['air_secret_app_token'] }).start();
    try {
      const client = new AiRouterClient({ baseUrl: router.url, token: 'air_secret_app_token' });
      const tokens = new SessionTokens(client, { narrow: 'inherit' });
      const short = await tokens.get('alice');
      for (const thing of [client, tokens]) {
        for (const shown of [JSON.stringify(thing), inspect(thing, { depth: 6, showHidden: true }), String(Object.getOwnPropertyNames(thing)), JSON.stringify(Object.entries(thing))]) {
          expect(shown).not.toContain('air_secret_app_token');
          expect(shown).not.toContain(short.token);
        }
      }
      // They still work.
      expect((await tokens.clientFor('alice')) instanceof AiRouterClient).toBe(true);
      expect(await client.capabilities()).toBeDefined();
    } finally {
      await router.close();
    }
  });
});

describe('SessionTokens', () => {
  it('makes one token for a user, keeps it while it has time, and makes a new one when it is nearly out', async () => {
    const router = await new FakeRouter().start();
    try {
      let now = Math.floor(Date.now() / 1000);
      const client = new AiRouterClient({ baseUrl: router.url, token: 'air_app' });
      const tokens = new SessionTokens(client, { ttlSeconds: 600, renewBeforeSeconds: 100, narrow: { models: ['row-a'] }, now: () => now });
      const [a, b] = await Promise.all([tokens.get('alice'), tokens.get('alice')]);
      expect(a.token).toBe(b.token);
      expect(router.shortTokens).toHaveLength(1);
      expect(router.shortTokens[0]).toMatchObject({ end_user: 'alice', narrow: { models: ['row-a'] } });
      const other = await tokens.get('bob');
      expect(other.token).not.toBe(a.token);

      expect((await tokens.get('alice')).token).toBe(a.token);
      now += 700; // past the token's end (600 seconds)
      const renewed = await tokens.get('alice');
      expect(renewed.token).not.toBe(a.token);

      // The user's client carries the user's token, never the app's.
      now -= 700;
      const user = await tokens.clientFor('alice');
      await user.capabilities();
      expect(router.requests.at(-1)?.headers.authorization).toBe(`Bearer ${renewed.token}`);
    } finally {
      await router.close();
    }
  });

  it('is told how wide a user\'s token is: it is not left to the router\'s plain default', async () => {
    const router = await new FakeRouter().start();
    try {
      const client = new AiRouterClient({ baseUrl: router.url, token: 'air_app' });
      // @ts-expect-error `narrow` is required
      expect(() => new SessionTokens(client, {})).toThrow(/narrow/);
      expect(() => new SessionTokens(client, { narrow: undefined as never })).toThrow(/narrow/);
      // The app's own width is asked for by name, and sends nothing to narrow by.
      await new SessionTokens(client, { narrow: 'inherit' }).get('alice');
      expect(router.shortTokens[0]?.narrow).toBeUndefined();
      await new SessionTokens(client, { narrow: { services: ['llm'] } }).get('bob');
      expect(router.shortTokens[1]).toMatchObject({ narrow: { services: ['llm'] } });
    } finally {
      await router.close();
    }
  });

  it('does not keep a failed call, and a short token cannot make one', async () => {
    const router = await new FakeRouter({ tokens: ['air_app'] }).start();
    try {
      const client = new AiRouterClient({ baseUrl: router.url, token: 'air_app' });
      const tokens = new SessionTokens(client, { narrow: 'inherit' });
      const short = await tokens.get('carol');
      const second = new SessionTokens(client.withToken(short.token), { narrow: 'inherit' });
      expect(await second.get('carol').catch((reason: unknown) => reason)).toMatchObject({ status: 403, code: 'session_token_not_allowed' });
      expect(await second.get('carol').catch((reason: unknown) => reason)).toMatchObject({ status: 403 });
      expect(router.to('POST', '/v1/session-tokens')).toHaveLength(3);
    } finally {
      await router.close();
    }
  });
});

describe('chatStatus', () => {
  it('offers the rows and bundles the token may use, not the ones found down, and says offline when there is none', async () => {
    const capabilities: Capabilities = {
      router: { version: '1' },
      token: { id: 't', name: 'n', default_class: 'interactive', max_class: 'interactive', files_bytes: 0, files_ttl_seconds: 0 },
      rows: [
        { id: 'a', service: 'ollama', kind: 'llm', state: 'up', model: 'gemma4:e4b', label: 'Gemma', images: true, context_length: 8192 },
        { id: 'b', service: 'openai', kind: 'llm', state: 'down' },
        { id: 'c', service: 'whisper', kind: 'whisper', state: 'up' },
        { id: 'd', service: 'ollama', kind: 'llm', state: 'unknown', model: 'qwen' },
      ],
      bundles: [{ name: 'pair', label: 'Pair', state: 'up' }, { name: 'dead', label: 'Dead', state: 'down' }],
      tools: { providers: {}, off: [] },
      mcp_servers: [],
    };
    const status = chatStatus(capabilities);
    expect(status.status).toBe('online');
    expect(status.models.chat.available.map((row) => [row.id, row.kind, row.chat_default, row.reachable, row.images, row.context_length])).toEqual([
      ['a', 'row', true, true, true, 8192],
      ['d', 'row', false, null, null, null],
      ['pair', 'bundle', false, true, null, null],
    ]);
    expect(status.models.chat).toMatchObject({ provider: 'ollama', model: 'gemma4:e4b' });
    expect(chatStatus({ ...capabilities, rows: [], bundles: [] }).status).toBe('offline');
    expect(chatStatus(capabilities, { voice_input: true }).voice_input).toBe(true);
  });
});
