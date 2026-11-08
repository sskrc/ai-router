import { afterEach, describe, expect, it } from 'vitest';
import type { Capabilities } from '@sskrc/chat-types/capabilities';
import { callableRows, ChatClient, ChatServerError, chatStatus, defaultModelOf, isChatServerError, readSse, SessionTokens } from './index.js';
import { FakeChatServer, row } from './testing/fakeChatServer.js';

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

describe('ChatClient', () => {
  let server: FakeChatServer | undefined;
  afterEach(async () => {
    await server?.close();
    server = undefined;
  });

  const connect = async (options: ConstructorParameters<typeof FakeChatServer>[0] = {}, token = 'aic_app') => {
    server = await new FakeChatServer(options).start();
    return new ChatClient({ baseUrl: `${server.url}/`, token });
  };

  it('sends the token as a bearer, and reads what the token\'s turns can do (the models are its rows: there is no /v1/models)', async () => {
    const client = await connect();
    const capabilities = await client.capabilities();
    expect(capabilities).toMatchObject({ server: { name: 'ai-chat' }, rows: [{ id: 'router/row-a', name: 'row-a', kind: 'row', state: 'up' }], tools: { names: [] } });
    expect(server?.requests[0]?.headers.authorization).toBe('Bearer aic_app');
    expect('models' in client).toBe(false);
    await client.capabilities({ endUser: 'さくら' });
    expect(server?.requests[1]?.headers['x-ai-end-user']).toBe('%E3%81%95%E3%81%8F%E3%82%89');
  });

  it('keeps the server\'s code in the error, and says what is worth trying again', async () => {
    const wrong = await connect({}, 'aic_nope');
    const error = await wrong.capabilities().catch((reason: unknown) => reason);
    expect(isChatServerError(error)).toBe(true);
    expect(error).toMatchObject({ status: 401, code: 'invalid_token', invalidToken: true, temporary: false });
    await server?.close();

    const client = await connect();
    const missing = await client.getFile('file_x').catch((reason: unknown) => reason);
    expect(missing).toMatchObject({ status: 404, code: 'not_found', unreachable: false, temporary: false });
  });

  it('reads Retry-After, and knows a server that did not answer and a proxy that said so', async () => {
    const said = (status: number, code: string, retry?: string) =>
      new ChatClient({
        baseUrl: 'http://chat.test',
        token: 'aic_app',
        fetch: async () => new Response(JSON.stringify({ type: 'error', error: { type: 'x', code, message: code } }), { status, headers: retry ? { 'retry-after': retry } : {} }),
      });
    expect(await said(503, 'router_unavailable', '1').capabilities().catch((reason: unknown) => reason)).toMatchObject({ status: 503, code: 'router_unavailable', retryAfterSeconds: 1, temporary: true });
    expect(await said(503, 'router_unavailable', '5').capabilities().catch((reason: unknown) => reason)).toMatchObject({ retryAfterSeconds: 5, temporary: true });
    expect(await said(429, 'too_many_running', '1').capabilities().catch((reason: unknown) => reason)).toMatchObject({ code: 'too_many_running', retryAfterSeconds: 1, temporary: true });
    expect(await said(424, 'router_token_refused').capabilities().catch((reason: unknown) => reason)).toMatchObject({ code: 'router_token_refused', retryAfterSeconds: undefined, temporary: false });
    // Whole seconds and nothing else: an empty header, hex, an exponent, a fraction, a sign, a date or more than a day is not a wait.
    for (const odd of ['', ' ', '0x10', '1e3', '1.5', '-1', '+5', 'Fri, 07 Nov 2026 10:00:00 GMT', '86401', '9999999']) {
      expect([odd, (await said(503, 'router_unavailable', odd).capabilities().catch((reason: unknown) => reason) as { retryAfterSeconds?: number }).retryAfterSeconds]).toEqual([odd, undefined]);
    }
    expect((await said(429, 'busy', '0').capabilities().catch((reason: unknown) => reason) as { retryAfterSeconds?: number }).retryAfterSeconds).toBe(0);
    expect((await said(429, 'busy', '86400').capabilities().catch((reason: unknown) => reason) as { retryAfterSeconds?: number }).retryAfterSeconds).toBe(86400);

    const proxy = new ChatClient({ baseUrl: 'http://chat.test', token: 'aic_app', fetch: async () => new Response('<html>bad gateway</html>', { status: 502 }) });
    expect(await proxy.capabilities().catch((reason: unknown) => reason)).toMatchObject({ status: 502, code: 'unreadable', temporary: true });

    const down = new ChatClient({ baseUrl: 'http://127.0.0.1:1', token: 'aic_app', timeoutMs: 2000 });
    const error = await down.capabilities().catch((reason: unknown) => reason);
    expect(error).toBeInstanceOf(ChatServerError);
    expect(error).toMatchObject({ status: 0, code: 'unreachable', unreachable: true, temporary: true });
  });

  it('does not turn a call the caller cancelled into "unreachable"', async () => {
    const client = await connect();
    const control = new AbortController();
    control.abort();
    const error = await client.capabilities({ signal: control.signal }).catch((reason: unknown) => reason);
    expect(isChatServerError(error)).toBe(false);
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

  it('answers a call, and a call that is not waiting is the server\'s 404', async () => {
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

  it('uploads a file as multipart and gives back the server\'s record', async () => {
    const client = await connect();
    const file = await client.uploadFile(new TextEncoder().encode('hello'), { filename: 'note.txt', contentType: 'text/plain' });
    expect(file).toMatchObject({ id: 'file_1', object: 'file', filename: 'note.txt' });
    const request = server?.to('POST', '/v1/files')[0];
    expect(String(request?.headers['content-type'])).toMatch(/^multipart\/form-data; boundary=/);
    expect(request?.rawBody.toString()).toContain('hello');
  });

  it('names a file\'s end user in its header, percent-encoded (the chat server\'s spelling), and passes a range on', async () => {
    const client = await connect();
    const file = await client.uploadFile(new TextEncoder().encode('hers'), { filename: 'a.txt', endUser: 'さくら/team' });
    expect(server?.to('POST', '/v1/files')[0]?.headers['x-ai-end-user']).toBe('%E3%81%95%E3%81%8F%E3%82%89%2Fteam');
    expect(server?.files[0]).toMatchObject({ id: file.id, holder: 'aic_app/さくら/team' });
    const content = await client.fileContent(file.id, { endUser: 'さくら/team', range: 'bytes=0-2' });
    expect([content.status, await content.text(), content.headers.get('content-range')]).toEqual([206, '<p>', 'bytes 0-2/25']);
    expect(server?.to('GET', `/v1/files/${file.id}/content`)[0]?.headers).toMatchObject({ range: 'bytes=0-2', 'x-ai-end-user': '%E3%81%95%E3%81%8F%E3%82%89%2Fteam' });
    expect(await client.fileContent(file.id).catch((reason: unknown) => reason)).toMatchObject({ status: 404, code: 'file_not_found' });
    expect(await client.listFiles({ endUser: 'さくら/team' })).toMatchObject([{ id: file.id }]);
    expect(await client.listFiles()).toEqual([]);
    const lists = server?.requests.filter((request) => request.method === 'GET' && request.path === '/v1/files') ?? [];
    expect(lists.map((request) => request.headers['x-ai-end-user'])).toEqual(['%E3%81%95%E3%81%8F%E3%82%89%2Fteam', undefined]);
    // An ASCII name that looks encoded is encoded again: `a%41` is a name of its own, not `aA`.
    await client.listFiles({ endUser: 'a%41' });
    expect(server?.requests.at(-1)?.headers['x-ai-end-user']).toBe('a%2541');
    // An empty name is sent, and refused: it is not taken for the app itself.
    expect(await client.uploadFile(new TextEncoder().encode('x'), { filename: 'x.txt', endUser: '' }).catch((reason: unknown) => reason)).toMatchObject({ status: 400, code: 'invalid_end_user' });
    expect(server?.requests.at(-1)?.headers['x-ai-end-user']).toBe('');
    expect(server?.files.map((kept) => kept.holder)).toEqual(['aic_app/さくら/team']);
  });
});

describe('the tokens the SDK holds', () => {
  // RS-26: a TypeScript `private` is an ordinary property at run time; `console.log`, `util.inspect` and `JSON.stringify` (an error reporter's) must not show a token.
  it('are in no property a serializer or an inspector reads', async () => {
    const { inspect } = await import('node:util');
    const server = await new FakeChatServer({ tokens: ['aic_secret_app_token'] }).start();
    try {
      const client = new ChatClient({ baseUrl: server.url, token: 'aic_secret_app_token' });
      const tokens = new SessionTokens(client, { narrow: 'inherit' });
      const short = await tokens.get('alice');
      for (const thing of [client, tokens]) {
        for (const shown of [JSON.stringify(thing), inspect(thing, { depth: 6, showHidden: true }), String(Object.getOwnPropertyNames(thing)), JSON.stringify(Object.entries(thing))]) {
          expect(shown).not.toContain('aic_secret_app_token');
          expect(shown).not.toContain(short.token);
        }
      }
      // They still work.
      expect((await tokens.clientFor('alice')) instanceof ChatClient).toBe(true);
      expect(await client.capabilities()).toBeDefined();
    } finally {
      await server.close();
    }
  });
});

describe('SessionTokens', () => {
  let server: FakeChatServer | undefined;
  afterEach(async () => {
    await server?.close();
    server = undefined;
  });
  const app = async () => {
    server = await new FakeChatServer().start();
    return new ChatClient({ baseUrl: server.url, token: 'aic_app' });
  };

  it('makes one token for a user, keeps it while it has time, and makes a new one when it is nearly out', async () => {
    let now = Math.floor(Date.now() / 1000);
    const client = await app();
    const tokens = new SessionTokens(client, { ttlSeconds: 600, renewBeforeSeconds: 100, narrow: { connections: ['router'] }, now: () => now });
    const [a, b] = await Promise.all([tokens.get('alice'), tokens.get('alice')]);
    expect(a.token).toBe(b.token);
    expect(a).toMatchObject({ token: expect.stringMatching(/^aics_/), id: 'short1', end_user: 'alice' });
    expect(server?.shortTokens).toHaveLength(1);
    expect(server?.shortTokens[0]).toMatchObject({ end_user: 'alice', narrow: { connections: ['router'] } });
    expect(server?.to('POST', '/v1/session-tokens')[0]?.body).toMatchObject({ end_user: 'alice', ttl_seconds: 600 });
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
    expect(server?.requests.at(-1)?.headers.authorization).toBe(`Bearer ${renewed.token}`);
  });

  it('is told how wide a user\'s token is: it is not left to the server\'s plain default', async () => {
    const client = await app();
    // @ts-expect-error `narrow` is required
    expect(() => new SessionTokens(client, {})).toThrow(/narrow/);
    expect(() => new SessionTokens(client, { narrow: undefined as never })).toThrow(/narrow/);
    // The app's own width is asked for by name, and sends nothing to narrow by.
    await new SessionTokens(client, { narrow: 'inherit' }).get('alice');
    expect(server?.shortTokens[0]?.narrow).toBeUndefined();
    await new SessionTokens(client, { narrow: { tools: {} } }).get('bob');
    expect(server?.shortTokens[1]).toMatchObject({ narrow: { tools: {} } });
  });

  it('does not keep a failed call, and a short token cannot make one', async () => {
    const client = await app();
    const tokens = new SessionTokens(client, { narrow: 'inherit' });
    const short = await tokens.get('carol');
    const second = new SessionTokens(client.withToken(short.token), { narrow: 'inherit' });
    expect(await second.get('carol').catch((reason: unknown) => reason)).toMatchObject({ status: 403, code: 'session_token_not_allowed' });
    expect(await second.get('carol').catch((reason: unknown) => reason)).toMatchObject({ status: 403 });
    expect(server?.to('POST', '/v1/session-tokens')).toHaveLength(3);
  });

  it('says a narrowing wider than the app\'s token as the server\'s refusal, and keeps nothing of it', async () => {
    const widens = new ChatClient({
      baseUrl: 'http://chat.test',
      token: 'aic_app',
      fetch: async () => new Response(JSON.stringify({ type: 'error', error: { type: 'invalid_request_error', code: 'narrowing_widens', message: 'narrowing_widens' } }), { status: 400 }),
    });
    const tokens = new SessionTokens(widens, { narrow: { skip_confirmation: true } });
    expect(await tokens.get('dave').catch((reason: unknown) => reason)).toMatchObject({ status: 400, code: 'narrowing_widens', temporary: false });
    expect(tokens.toJSON()).toEqual({ users: 0 });
  });

  it('revokes a user\'s tokens by the name as the server reads it: `+` is `+`, a space is `%20`', async () => {
    const client = await app();
    const tokens = new SessionTokens(client, { narrow: 'inherit' });
    for (const user of ['a+b@example.com', 'a b@example.com']) {
      const held = await tokens.get(user);
      const before = server?.to('DELETE', '/v1/session-tokens').length ?? 0;
      expect(await tokens.revoke(user)).toBe(1);
      expect(server?.to('DELETE', '/v1/session-tokens')[before]?.path).toBe(`/v1/session-tokens?end_user=${encodeURIComponent(user)}`);
      // Refused at the server, and not kept here: the next `get` makes a new one.
      expect(await client.withToken(held.token).capabilities().catch((reason: unknown) => reason)).toMatchObject({ status: 401 });
      expect((await tokens.get(user)).token).not.toBe(held.token);
    }
    // Each name revoked its own user's, never the other's.
    expect(server?.shortTokens.map((entry) => [entry.end_user, entry.revoked])).toEqual([
      ['a+b@example.com', true],
      ['a+b@example.com', false],
      ['a b@example.com', true],
      ['a b@example.com', false],
    ]);
  });

  it('revokes one token by its id, forgets it if it is the one kept, and says when there was none', async () => {
    const client = await app();
    const tokens = new SessionTokens(client, { narrow: 'inherit' });
    const alice = await tokens.get('alice');
    const bob = await tokens.get('bob');
    expect(await tokens.revokeOne(alice.id)).toBe(true);
    expect(server?.to('DELETE', `/v1/session-tokens/${alice.id}`)).toHaveLength(1);
    expect((await tokens.get('alice')).token).not.toBe(alice.token);
    expect((await tokens.get('bob')).token).toBe(bob.token);
    expect(await tokens.revokeOne(alice.id)).toBe(false);
  });

  it('makes a refused token anew once for the calls refused under it at once, and keeps a newer one', async () => {
    const client = await app();
    const tokens = new SessionTokens(client, { narrow: 'inherit' });
    const first = await tokens.get('alice');
    const renewed = await Promise.all(Array.from({ length: 10 }, () => tokens.renew('alice', first.token)));
    expect(new Set(renewed.map((one) => one.token)).size).toBe(1);
    expect(renewed[0]?.token).not.toBe(first.token);
    expect(server?.shortTokens).toHaveLength(2);
    // A call refused under the first token, late: the newer one stays, and none is made.
    expect((await tokens.renew('alice', first.token)).token).toBe(renewed[0]?.token);
    expect(server?.shortTokens).toHaveLength(2);
  });

  it('makes one new token for the calls that find the kept one nearly out at once', async () => {
    let now = Math.floor(Date.now() / 1000);
    const client = await app();
    const tokens = new SessionTokens(client, { ttlSeconds: 600, renewBeforeSeconds: 100, narrow: 'inherit', now: () => now });
    const first = await tokens.get('alice');
    now += 550; // 50 seconds left: less than `renewBeforeSeconds`
    const got = await Promise.all(Array.from({ length: 10 }, () => tokens.get('alice')));
    expect(new Set(got.map((one) => one.token)).size).toBe(1);
    expect(got[0]?.token).not.toBe(first.token);
    expect(server?.to('POST', '/v1/session-tokens')).toHaveLength(2);
  });

  it('forgets one user\'s token and keeps the others\'', async () => {
    const client = await app();
    const tokens = new SessionTokens(client, { narrow: 'inherit' });
    const [alice, bob] = [await tokens.get('alice'), await tokens.get('bob')];
    tokens.forget('alice');
    expect((await tokens.get('alice')).token).not.toBe(alice.token);
    expect((await tokens.get('bob')).token).toBe(bob.token);
    expect(server?.shortTokens).toHaveLength(3);
  });
});

describe('chatStatus', () => {
  const capabilities = (rows: Capabilities['rows'], names: string[] = []): Capabilities => ({
    server: { name: 'ai-chat', version: '1' },
    token: { rate_per_minute: 600, concurrency: 4, concurrency_per_user: 2, files_bytes: 0, files_bytes_per_user: 0, files_ttl_seconds: 0, max_file_bytes: 0, skip_confirmation: false },
    router: { state: 'up' },
    connections: [{ name: 'router', kind: 'ai_router', state: 'up' }, { name: 'cloud', kind: 'anthropic', state: 'up' }],
    rows,
    services: [],
    tools: { providers: {}, off: [], names },
    mcp_servers: [],
  });

  it('offers each name once, on the first connection that has it, and not the ones found down; the default is the first that is up', () => {
    const rows = [
      row('gone', { state: 'down' }),
      row('gemma', { label: 'Gemma', images: true, context_length: 8192, thinking: 'toggle', thinking_levels: ['low', 'high'], state: 'unknown' }),
      row('pair', { kind: 'bundle', label: 'Pair' }),
      // A later connection's row of a name a turn finds first elsewhere: a turn's `model` never calls it.
      row('gemma', { id: 'cloud/gemma', connection: 'cloud', label: 'Gemma (cloud)', external: true }),
      row('claude', { id: 'cloud/claude', connection: 'cloud', external: true }),
    ];
    const caps = capabilities(rows, ['web_search', 'tool_search', 'todo_write']);
    expect(callableRows(caps).map((one) => one.id)).toEqual(['router/gemma', 'router/pair', 'cloud/claude']);
    expect(defaultModelOf(caps)).toBe('pair');
    const status = chatStatus(caps);
    expect(status.status).toBe('online');
    expect(status.models.chat.available.map((one) => [one.id, one.label, one.provider, one.kind, one.chat_default, one.reachable, one.images, one.context_length, one.thinking, one.thinking_levels])).toEqual([
      ['gemma', 'Gemma', 'router', 'row', false, null, true, 8192, 'toggle', ['low', 'high']],
      ['pair', 'Pair', 'router', 'bundle', true, true, null, null, null, []],
      ['claude', 'claude', 'cloud', 'row', false, true, null, null, null, []],
    ]);
    expect(status.models.chat).toMatchObject({ provider: 'router', model: '', id: 'pair', label: 'Pair' });
    // The tools are the capabilities' to say (`fetchCapabilities`), not the status's; nor are the app's words.
    expect(Object.keys(status).sort()).toEqual(['models', 'speech_output', 'status', 'voice_input']);
    expect(Object.keys(status.models)).toEqual(['chat']);
  });

  it('says offline when there is no model to call, and an app overrides what it knows', () => {
    expect(chatStatus(capabilities([])).status).toBe('offline');
    expect(chatStatus(capabilities([row('gone', { state: 'down' })])).status).toBe('offline');
    expect(defaultModelOf(capabilities([row('later', { state: 'unknown' })]))).toBeUndefined();
    expect(chatStatus(capabilities([row('later', { state: 'unknown' })])).models.chat.available[0]).toMatchObject({ id: 'later', chat_default: true, reachable: null });
    expect(chatStatus(capabilities([row('a')], ['web_search']), { voice_input: true, speech_output: true })).toMatchObject({ voice_input: true, speech_output: true });
  });
});
