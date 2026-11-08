import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Narrowing } from '@sskrc/chat-types/sessionTokens';
import type { ScreenEvent } from '@sskrc/chat-types/turn';
import { ChatClient, CHAT_NARROWING, ChatBackend, ChatError, SessionTokens, defineHostTool, HostToolFailure, MemoryConversationStore, type ChatBackendOptions, type LiveTurn, type ScreenTurnRequest } from './index.js';
import { FakeChatServer, row, type FakeTurn } from './testing/fakeChatServer.js';

const OWNER = 'alice';
const open: FakeChatServer[] = [];
afterEach(async () => {
  await Promise.all(open.splice(0).map((server) => server.close()));
});

const events = async (live: LiveTurn): Promise<ScreenEvent[]> => {
  const all: ScreenEvent[] = [];
  for await (const event of live.read()) if (event) all.push(event);
  await live.done;
  return all;
};
const kinds = (all: ScreenEvent[]) => all.map((event) => event.type);
const decisionsOf = (server: FakeChatServer) => server.requests.filter((request) => request.method === 'POST' && request.path.endsWith('/decisions'));

/** A note-saving tool that needs a click, and the notes it saved. */
const notesTool = () => {
  const saved: Array<{ title: string; ref: string | undefined }> = [];
  const tool = defineHostTool<{ title: string; body: string }>({
    name: 'save_note',
    description: 'Save a note',
    inputSchema: { type: 'object' },
    approval: 'always',
    preview: (args) => ({ card: { title: 'Save note', summary: `Save "${args.title}"`, preview: { format: 'text', body: args.body } }, operationRef: `pinned:${args.title}` }),
    execute: (args, context) => {
      if (context.operationRef !== `pinned:${args.title}`) throw new HostToolFailure('the card is not the operation');
      saved.push({ title: args.title, ref: context.operationRef });
      return `saved ${args.title}`;
    },
  });
  return { tool, saved };
};

const setup = async (script: (turn: FakeTurn, info: { decision: boolean }) => void | Promise<void>, options: Partial<ChatBackendOptions> = {}, served: ConstructorParameters<typeof FakeChatServer>[0] = {}) => {
  const server = await new FakeChatServer({ script, ...served }).start();
  open.push(server);
  const backend = new ChatBackend({ client: new ChatClient({ baseUrl: server.url, token: 'aic_app' }), store: new MemoryConversationStore(), model: 'row-a', reconnect: { delayMs: 5 }, ...options });
  const session = await backend.conversations.create(OWNER, null);
  const turn = async (request: Partial<ScreenTurnRequest> = {}) => events(await backend.run(OWNER, { sessionId: session.id, ...request }));
  return { server, backend, session, turn };
};

const answerWith = (answer: string, transcript: unknown[] = []) => (turn: FakeTurn) => {
  turn.emit({ type: 'content', content: answer.slice(0, 2), step: 1 });
  turn.emit({ type: 'content', content: answer.slice(2), step: 1 });
  turn.end({ answer, transcript_append: transcript });
};

describe('a turn', () => {
  it('is relayed in the screen\'s events, written into the conversation, and sent back as the next turn\'s messages', async () => {
    let n = 0;
    const { server, backend, session, turn } = await setup((t) => {
      n += 1;
      answerWith(`answer ${n}`, [{ role: 'user', content: `q${n}` }, { role: 'assistant', content: `answer ${n}` }])(t);
    });
    const first = await turn({ text: 'q1' });
    expect(kinds(first)).toEqual(['session', 'draft_token', 'draft_token', 'metadata', 'done']);
    expect(first[0]).toMatchObject({ type: 'session', session_id: session.id, user_seq: 1, assistant_seq: 2, row_id: 'row-a', title: 'q1' });
    expect(first.filter((event) => event.type === 'draft_token').map((event) => (event as { content: string }).content).join('')).toBe('answer 1');

    await turn({ text: 'q2' });
    const bodies = server.to('POST', '/v1/turns').map((request) => request.body);
    expect(bodies[0]).toMatchObject({ model: 'row-a', messages: [], input: { text: 'q1', files: [] }, approval_mode: 'ask', priority: 'interactive' });
    expect(bodies[1]?.messages).toEqual([{ role: 'user', content: 'q1' }, { role: 'assistant', content: 'answer 1' }]);

    const detail = await backend.detail(OWNER, session.id);
    expect(detail?.messages.map((message) => [message.seq, message.role, message.content, message.status])).toEqual([
      [1, 'user', 'q1', 'complete'],
      [2, 'assistant', 'answer 1', 'complete'],
      [3, 'user', 'q2', 'complete'],
      [4, 'assistant', 'answer 2', 'complete'],
    ]);
    expect(detail).toMatchObject({ title: 'q1', message_count: 4, has_more: false });
  });

  it('runs under the user\'s short token, never the app\'s', async () => {
    const { server, turn } = await setup(answerWith('ok'));
    await turn({ text: 'hi' });
    expect(server.shortTokens.map((entry) => entry.end_user)).toEqual([OWNER]);
    expect(server.to('POST', '/v1/turns')[0]?.headers.authorization).toBe(`Bearer ${server.shortTokens[0]?.token}`);
  });

  it('gives the user\'s token the narrowest a chat needs unless told otherwise, and the width it is told', async () => {
    const { server, turn } = await setup(answerWith('ok'));
    await turn({ text: 'hi' });
    expect(server.shortTokens[0]?.narrow).toEqual(CHAT_NARROWING);
    expect(CHAT_NARROWING).toEqual({ tools: {}, mcp_servers: [], skip_confirmation: false });
    const wider = await setup(answerWith('ok'), { sessionTokens: { narrow: { connections: ['router'] } } });
    await wider.turn({ text: 'hi' });
    expect(wider.server.shortTokens[0]?.narrow).toEqual({ connections: ['router'] });
    const inherited = await setup(answerWith('ok'), { sessionTokens: { narrow: 'inherit' } });
    await inherited.turn({ text: 'hi' });
    expect(inherited.server.shortTokens[0]?.narrow).toBeUndefined();
  });

  it('does not run the turn under the app\'s wider token when a narrowed short token cannot be had', async () => {
    // A short token cannot make a short token (the server's 403): the call fails the way a refusal does.
    const refused = (narrow: Narrowing | 'inherit') => async () => {
      const probe = await new FakeChatServer().start();
      open.push(probe);
      return new SessionTokens(new ChatClient({ baseUrl: probe.url, token: 'aics_not_the_apps' }), { narrow });
    };
    const narrowed = await setup(answerWith('ok'), { sessionTokens: await refused({ tools: {} })() });
    const failed = await narrowed.turn({ text: 'hi' });
    expect(JSON.stringify(failed)).toContain('(error:');
    expect(narrowed.server.to('POST', '/v1/turns')).toHaveLength(0);
    // The app's own width was asked for by name: that is the app's own token's.
    const inherited = await setup(answerWith('ok'), { sessionTokens: await refused('inherit')() });
    await inherited.turn({ text: 'hi' });
    expect(inherited.server.to('POST', '/v1/turns')[0]).toMatchObject({ headers: { authorization: 'Bearer aic_app' } });
  });

  it('goes under the app\'s token with the user named when it is told to make no short tokens', async () => {
    const { server, turn } = await setup(answerWith('ok'), { sessionTokens: false });
    await turn({ text: 'hi' });
    expect(server.shortTokens).toEqual([]);
    expect(server.to('POST', '/v1/turns')[0]).toMatchObject({ headers: { authorization: 'Bearer aic_app' }, body: { end_user: OWNER } });
  });

  it('takes the app\'s own say in the request, and the user\'s choices', async () => {
    const { server, turn } = await setup(answerWith('ok'), {
      turn: ({ owner }) => ({ instructions: `Help ${owner}.`, app_prompt: { identity: 'a notes assistant', rules: [], cautions: [], child_rules: [] }, builtin: ['builtin:web'] }),
    });
    await turn({ text: 'hi', modelId: 'row-b', language: 'ja', fullAccess: true, alwaysAllow: ['host:save_note'], thinking: true, thinkingLevel: 'high', files: ['file_1'] });
    expect(server.to('POST', '/v1/turns')[0]?.body).toMatchObject({
      model: 'row-b',
      language: 'ja',
      approval_mode: 'full',
      always_allow: ['host:save_note'],
      thinking: true,
      thinking_level: 'high',
      input: { text: 'hi', files: ['file_1'] },
      instructions: 'Help alice.',
      builtin: ['builtin:web'],
    });
  });

  it('refuses what it can before the chat server: no conversation, a turn already running, nothing to send, a card that is gone', async () => {
    const release: Array<() => void> = [];
    const { backend, session } = await setup(async (t) => {
      await new Promise<void>((resolve) => release.push(resolve));
      t.end();
    });
    await expect(backend.run(OWNER, { sessionId: 'nope', text: 'x' })).rejects.toMatchObject({ code: 'session_not_found', status: 404 });
    await expect(backend.run('mallory', { sessionId: session.id, text: 'x' })).rejects.toMatchObject({ code: 'session_not_found' });
    await expect(backend.run(OWNER, { sessionId: session.id })).rejects.toMatchObject({ code: 'empty_turn', status: 400 });
    await expect(backend.run(OWNER, { sessionId: session.id, decision: { operationId: 'gone', outcome: 'approved' } })).rejects.toMatchObject({ code: 'card_not_found', status: 404 });
    const live = await backend.run(OWNER, { sessionId: session.id, text: 'first' });
    await expect(backend.run(OWNER, { sessionId: session.id, text: 'second' })).rejects.toBeInstanceOf(ChatError);
    await expect(backend.run(OWNER, { sessionId: session.id, text: 'second' })).rejects.toMatchObject({ code: 'turn_in_progress', status: 409 });
    await vi.waitFor(() => expect(release).toHaveLength(1));
    release[0]?.();
    await events(live);
  });

  it('says what the chat server refused as the answer, writes no row, and sends no stop', async () => {
    const server = await new FakeChatServer({ tokens: ['aic_app'] }).start();
    open.push(server);
    const backend = new ChatBackend({
      client: new ChatClient({ baseUrl: server.url, token: 'aic_app', fetch: async (input, init) => (String(input).endsWith('/v1/turns') ? new Response(JSON.stringify({ type: 'error', error: { type: 'invalid_request_error', code: 'model_not_found', message: 'model_not_found' } }), { status: 404 }) : fetch(input, init)) }),
      store: new MemoryConversationStore(),
      model: 'missing',
      sessionTokens: false,
    });
    const { id } = await backend.conversations.create(OWNER, null);
    const shown = await events(await backend.run(OWNER, { sessionId: id, text: 'hi' }));
    expect(shown).toEqual([{ type: 'token', content: '(error: The model is not one this chat may use. Choose another.)' }, { type: 'done' }]);
    expect((await backend.conversations.get(OWNER, id))?.messages).toEqual([]);
  });

  it('asks for the first model the user\'s turns can call and is up, when nothing names one', async () => {
    const rows = [row('gone', { state: 'down' }), row('later', { state: 'unknown' }), row('pair', { kind: 'bundle' }), row('claude', { id: 'cloud/claude', connection: 'cloud' })];
    const { server, backend, session } = await setup(answerWith('ok'), { model: undefined }, { rows });
    await events(await backend.run(OWNER, { sessionId: session.id, text: 'hi' }));
    expect(server.to('POST', '/v1/turns')[0]?.body?.model).toBe('pair');
    // What the user's turns can do is asked under the user's own token.
    const asked = server.to('GET', '/v1/capabilities');
    expect(asked).toHaveLength(1);
    expect(asked[0]?.headers.authorization).toBe(`Bearer ${server.shortTokens[0]?.token}`);
    expect((await backend.capabilities(OWNER)).rows.map((one) => one.name)).toEqual(['gone', 'later', 'pair', 'claude']);
    // None up: nothing is asked of a model.
    const none = await setup(answerWith('ok'), { model: undefined }, { rows: [row('gone', { state: 'down' })] });
    const shown = await events(await none.backend.run(OWNER, { sessionId: none.session.id, text: 'hi' }));
    expect(shown).toEqual([{ type: 'token', content: '(error: there is no model to ask for)' }, { type: 'done' }]);
    expect(none.server.to('POST', '/v1/turns')).toHaveLength(0);
  });

  it('keeps the row that answered: the one known at the start, then the one the end names', async () => {
    const { server, backend, session, turn } = await setup((t) => t.end({ answer: 'ok', row: 'gemma-b' }), { model: 'pair' });
    const shown = await turn({ text: 'hi' });
    // The screen is told the row known as the turn opens (a bundle's name)…
    expect(shown[0]).toMatchObject({ type: 'session', row_id: 'pair' });
    expect(server.to('POST', '/v1/turns')[0]?.body?.model).toBe('pair');
    // … and the conversation keeps the one that answered, which a reload draws.
    expect((await backend.conversations.get(OWNER, session.id))?.messages[1]).toMatchObject({ row_id: 'gemma-b', status: 'complete' });
  });

  it('makes the user\'s short token anew when the server stops taking it, and makes the call again once', async () => {
    const { server, backend, session, turn } = await setup(async (t) => {
      // The short token ends while the turn runs: the stream breaks, and the turn is followed under a new one.
      t.emit({ type: 'content', content: 'one ', step: 1 });
      await new Promise((resolve) => setTimeout(resolve, 20));
      server.expire(server.shortTokens.at(-1)?.token ?? '');
      t.breakConnections();
      await new Promise((resolve) => setTimeout(resolve, 40));
      t.emit({ type: 'content', content: 'two', step: 1 });
      t.end({ answer: 'one two' });
    });
    // The token held from an earlier turn has ended at the server: the start is refused once, then made under a new one.
    await backend.sessionTokens?.get(OWNER);
    server.expire(server.shortTokens[0]?.token ?? '');
    const shown = await turn({ text: 'go' });
    expect(shown.filter((event) => event.type === 'draft_token').map((event) => (event as { content: string }).content)).toEqual(['one ', 'two']);
    const starts = server.to('POST', '/v1/turns');
    expect(starts.map((request) => request.headers.authorization)).toEqual([`Bearer ${server.shortTokens[0]?.token}`, `Bearer ${server.shortTokens[1]?.token}`]);
    const follows = server.to('GET', '/v1/turns/turn-1/stream');
    expect(follows.at(-1)?.headers.authorization).toBe(`Bearer ${server.shortTokens[2]?.token}`);
    expect(server.shortTokens.map((entry) => entry.end_user)).toEqual([OWNER, OWNER, OWNER]);
    expect((await backend.conversations.get(OWNER, session.id))?.messages[1]).toMatchObject({ content: 'one two', status: 'complete' });
    // Under the app's own token a 401 is the app's token, said as it came: nothing is made again.
    const plain = await setup(answerWith('ok'), { sessionTokens: false, client: new ChatClient({ baseUrl: server.url, token: 'aic_wrong' }) });
    const refused = await plain.turn({ text: 'hi' });
    expect(refused[0]).toEqual({ type: 'token', content: "(error: The chat server does not accept this app's token.)" });
  });

  it('says a refusal that comes again under the new short token as it came, and does not make another', async () => {
    const { server, turn } = await setup(answerWith('ok'), { sessionTokens: { narrow: 'inherit' } }, { refuseShortTokens: true });
    const shown = await turn({ text: 'hi' });
    expect(shown[0]).toEqual({ type: 'token', content: "(error: The chat server does not accept this app's token.)" });
    // The one made for the turn, and the one made again after its refusal: no third.
    expect(server.to('POST', '/v1/session-tokens')).toHaveLength(2);
    expect(server.to('POST', '/v1/turns')).toHaveLength(2);
    // The app's own token, refused, is the app's: a turn under it (the short token could not be had) makes none again.
    const wrong = await setup(answerWith('ok'), { sessionTokens: { narrow: 'inherit' } }, { tokens: ['aic_other'] });
    await wrong.turn({ text: 'hi' });
    expect(wrong.server.to('POST', '/v1/session-tokens')).toHaveLength(1);
    expect(wrong.server.to('POST', '/v1/turns')).toHaveLength(1);
  });

  it('makes one new short token for the calls refused under one at once', async () => {
    const { server, backend } = await setup(answerWith('ok'));
    await backend.sessionTokens?.get(OWNER);
    server.expire(server.shortTokens[0]?.token ?? '');
    const kept = await Promise.all(Array.from({ length: 6 }, (_, at) => backend.uploadFile(OWNER, new TextEncoder().encode(`${at}`), { filename: `${at}.txt` })));
    expect(kept).toHaveLength(6);
    expect(server.shortTokens).toHaveLength(2);
    expect(server.to('POST', '/v1/files').filter((request) => request.headers.authorization === `Bearer ${server.shortTokens[1]?.token}`)).toHaveLength(6);
  });
});

describe('the app\'s own tools', () => {
  it('a tool that needs no click runs when the chat server asks, and the server is answered', async () => {
    const run = vi.fn(async () => ({ content: 'it is noon', summary: 'time' }));
    const { server, turn } = await setup(async (t) => {
      t.emit({ type: 'tool_start', tool: 'now', label: 'now', detail: '', call_id: 'c1', step: 1 });
      const outcome = await t.call({ call_id: 'c1', name: 'now', arguments: {}, phase: 'execute' });
      t.emit({ type: 'tool_end', ok: true, tool: 'now', call_id: 'c1', step: 1, content: outcome.status === 'done' ? outcome.content : '' });
      t.end({ answer: 'noon', transcript_append: [{ role: 'tool', tool_call_id: 'c1', content: 'it is noon' }] });
    }, { tools: [defineHostTool({ name: 'now', description: 'time', inputSchema: { type: 'object' }, reads: true, execute: run })] });
    const shown = await turn({ text: 'time?' });
    expect(kinds(shown)).toEqual(['session', 'tool_start', 'tool_result', 'metadata', 'done']);
    expect(shown[2]).toMatchObject({ type: 'tool_result', tool: 'now', content: 'it is noon' });
    expect(run).toHaveBeenCalledTimes(1);
    expect(server.to('POST', '/v1/turns')[0]?.body?.tools).toMatchObject([{ name: 'now', approval: 'none', reads: true, preview: false }]);
    expect(server.to('POST', '/v1/turns/turn-1/host-results')[0]?.body).toEqual({ call_id: 'c1', outcome: { status: 'done', content: 'it is noon', images: [], summary: 'time' } });
  });

  it('a tool keeps a file for the turn\'s user and hands it; what the turn made and did not keep reach the app', async () => {
    const onFiles = vi.fn();
    const made = { id: 'file_made', object: 'file', bytes: 3, created_at: 1, expires_at: 2, filename: 'plot.png', purpose: 'output', mime_type: 'image/png', kind: 'image', sha256: 'x' };
    for (const sessionTokens of [undefined, false] as const) {
      const { server, backend, turn } = await setup(async (t) => {
        const outcome = await t.call({ call_id: 'c1', name: 'export_table', arguments: {}, phase: 'execute' });
        t.emit({ type: 'files', files: [made], not_kept: ['lost.csv'] });
        t.end({ answer: outcome.status === 'done' ? (outcome.files ?? []).join(',') : 'failed' });
      }, {
        onFiles,
        ...(sessionTokens === false ? { sessionTokens } : {}),
        tools: [defineHostTool({ name: 'export_table', description: '', inputSchema: { type: 'object' }, reads: false, execute: async (_args, call) => ({ content: 'kept', files: [await call.files.upload(new TextEncoder().encode('a,b'), { filename: 'table.csv' })] }) })],
      });
      await turn({ text: 'export' });
      const kept = server.files[0];
      // Under the user's short token, or under the app's with the user named: the user's either way.
      const upload = server.to('POST', '/v1/files')[0]?.headers;
      expect([String(upload?.authorization).slice(0, 12), upload?.['x-ai-end-user']]).toEqual(sessionTokens === false ? ['Bearer aic_a', OWNER] : ['Bearer aics_', undefined]);
      expect(kept?.holder).toBe(`aic_app/${OWNER}`);
      expect(server.to('POST', '/v1/turns/turn-1/host-results')[0]?.body).toEqual({ call_id: 'c1', outcome: { status: 'done', content: 'kept', images: [], files: [kept?.id] } });
      expect(onFiles).toHaveBeenLastCalledWith([made], expect.objectContaining({ owner: OWNER, notKept: ['lost.csv'] }));
      const content = await backend.fileContent(OWNER, kept?.id ?? '');
      expect(await content.text()).toBe('<p>the bytes of table.csv</p>');
      expect(await backend.fileContent('mallory', kept?.id ?? '').catch((reason: unknown) => reason)).toMatchObject({ status: 404, code: 'file_not_found' });
      const uploaded = await backend.uploadFile(OWNER, new TextEncoder().encode('x'), { filename: 'b.txt' });
      expect(server.files.find((file) => file.id === uploaded.id)).toMatchObject({ holder: `aic_app/${OWNER}` });
    }
  });

  it('a tool that fails is the model\'s to read, and the turn goes on', async () => {
    const { turn } = await setup(async (t) => {
      const outcome = await t.call({ call_id: 'c1', name: 'boom', arguments: {}, phase: 'execute' });
      t.end({ answer: outcome.status === 'failed' ? outcome.message : 'unexpected' });
    }, { tools: [defineHostTool({ name: 'boom', description: '', inputSchema: {}, execute: () => { throw new HostToolFailure('disk full', { retryable: true }); } })] });
    const shown = await turn({ text: 'go' });
    expect(kinds(shown)).toEqual(['session', 'metadata', 'done']);
  });

  it('a card stops the turn, the click goes on from it, and the tool runs once with what the card pinned', async () => {
    const { tool, saved } = notesTool();
    const turns: string[] = [];
    const { server, backend, session, turn } = await setup(async (t, { decision }) => {
      turns.push(t.id);
      if (!decision) {
        t.emit({ type: 'tool_start', tool: 'save_note', label: 'Save note', detail: '', call_id: 'c1', step: 1 });
        const args = { title: 'Shopping', body: 'milk\neggs' };
        const preview = await t.call({ call_id: 'c1', name: 'save_note', arguments: args, phase: 'preview' });
        expect(preview).toMatchObject({ status: 'preview', operation_ref: 'pinned:Shopping' });
        t.emit({ type: 'tool_end', ok: true, tool: 'save_note', call_id: 'c1', step: 1, content: 'Waiting for approval.' });
        t.emit({ type: 'approval_required', operation_id: 'op-1', kind: 'host_tool', approval_key: 'host:save_note', card: preview.status === 'preview' ? preview.card : {} });
        t.end({ status: 'waiting_approval', operations: ['op-1'], transcript_append: [{ role: 'user', content: 'save it' }] });
        return;
      }
      // The decision: the server asks the app to run the card it kept.
      const outcome = await t.call({ call_id: 'c1', name: 'save_note', arguments: { title: 'Shopping', body: 'milk\neggs' }, phase: 'execute', operation_ref: 'pinned:Shopping' });
      // Asking again for the same call (a stream taken up from an earlier place) does not run it again.
      t.emit({ type: 'tool_end', ok: true, tool: 'save_note', call_id: 'c1', step: 1, content: outcome.status === 'done' ? outcome.content : 'failed' });
      t.end({ answer: 'Saved.', transcript_append: [{ role: 'assistant', content: 'Saved.' }] });
    }, { tools: [tool] });

    const first = await turn({ text: 'save it' });
    expect(kinds(first)).toEqual(['session', 'tool_start', 'tool_result', 'metadata', 'done']);
    const card = (first[2] as unknown as { pending_operation: Record<string, unknown> }).pending_operation;
    expect(card).toMatchObject({ operation_id: 'op-1', kind: 'host_tool', approval_key: 'host:save_note', preview: { summary: 'Save "Shopping"', arguments: 'milk\neggs' }, target: { name: 'Save note' } });
    expect(saved).toEqual([]);
    const stored = await backend.conversations.get(OWNER, session.id);
    expect(stored?.cards).toMatchObject([{ operation_id: 'op-1', turn_id: turns[0], kind: 'host_tool' }]);
    expect(stored?.messages[1]?.status).toBe('complete');

    const second = await turn({ decision: { operationId: 'op-1', outcome: 'approved' } });
    expect(kinds(second)).toEqual(['session', 'tool_result', 'metadata', 'done']);
    // The continuation is the same answer: no new rows, the session event names the one that asked.
    expect(second[0]).toMatchObject({ type: 'session', assistant_seq: 2 });
    expect(second[0]).not.toHaveProperty('user_seq');
    expect(saved).toEqual([{ title: 'Shopping', ref: 'pinned:Shopping' }]);
    expect(server.to('POST', `/v1/turns/${turns[0]}/decisions`)[0]?.body).toMatchObject({
      decision: { operation_id: 'op-1', outcome: 'approved' },
      messages: [{ role: 'user', content: 'save it' }],
    });
    const after = await backend.conversations.get(OWNER, session.id);
    expect(after?.cards).toEqual([]);
    expect(after?.messages).toHaveLength(2);
    expect(after?.messages[1]).toMatchObject({ content: 'Saved.', status: 'complete' });
    // What a reload draws: the card is answered, and the run's result is there.
    const trace = after?.messages[1]?.tool_trace ?? [];
    expect(trace.filter((item) => item.pending_operation)).toEqual([]);
    expect(trace.find((item) => item.operation_status === 'executed')).toBeDefined();
    expect(after?.messages[1]?.transcript).toEqual([{ role: 'user', content: 'save it' }, { role: 'assistant', content: 'Saved.' }]);
    await expect(backend.run(OWNER, { sessionId: session.id, decision: { operationId: 'op-1', outcome: 'approved' } })).rejects.toMatchObject({ code: 'card_not_found' });
  });

  it('a refusal runs nothing and the model is told by the chat server', async () => {
    const { tool, saved } = notesTool();
    const { server, backend, session, turn } = await setup(async (t, { decision }) => {
      if (!decision) {
        const preview = await t.call({ call_id: 'c1', name: 'save_note', arguments: { title: 'x', body: 'y' }, phase: 'preview' });
        t.emit({ type: 'approval_required', operation_id: 'op-2', kind: 'host_tool', approval_key: 'host:save_note', card: preview.status === 'preview' ? preview.card : {} });
        t.end({ status: 'waiting_approval', operations: ['op-2'] });
        return;
      }
      t.end({ answer: 'Understood, not saved.' });
    }, { tools: [tool] });
    await turn({ text: 'save' });
    const second = await turn({ decision: { operationId: 'op-2', outcome: 'rejected' } });
    expect(kinds(second)).toEqual(['session', 'metadata', 'done']);
    expect(saved).toEqual([]);
    expect(decisionsOf(server)[0]?.body).toMatchObject({ decision: { operation_id: 'op-2', outcome: 'rejected' } });
    const stored = await backend.conversations.get(OWNER, session.id);
    expect(stored?.messages[1]?.content).toBe('Understood, not saved.');
    expect(stored?.messages[1]?.tool_trace.every((item) => !item.pending_operation)).toBe(true);
  });

  it('a card the chat server would not take the decision on stays to be answered again', async () => {
    const { tool } = notesTool();
    let refuse = true;
    const server = await new FakeChatServer({
      script: async (t, { decision }) => {
        if (!decision) {
          const preview = await t.call({ call_id: 'c1', name: 'save_note', arguments: { title: 'x', body: 'y' }, phase: 'preview' });
          t.emit({ type: 'approval_required', operation_id: 'op-3', kind: 'host_tool', approval_key: 'k', card: preview.status === 'preview' ? preview.card : {} });
          t.end({ status: 'waiting_approval' });
        } else t.end({ answer: 'fine' });
      },
    }).start();
    open.push(server);
    const backend = new ChatBackend({
      client: new ChatClient({ baseUrl: server.url, token: 'aic_app', fetch: async (input, init) => (refuse && String(input).includes('/decisions') ? new Response(JSON.stringify({ type: 'error', error: { type: 'x', code: 'busy', message: 'busy' } }), { status: 429 }) : fetch(input, init)) }),
      store: new MemoryConversationStore(),
      model: 'row-a',
      tools: [tool],
      sessionTokens: false,
    });
    const { id } = await backend.conversations.create(OWNER, null);
    await events(await backend.run(OWNER, { sessionId: id, text: 'save' }));
    const busy = await events(await backend.run(OWNER, { sessionId: id, decision: { operationId: 'op-3', outcome: 'approved' } }));
    expect(busy[0]).toMatchObject({ type: 'token' });
    expect((await backend.conversations.get(OWNER, id))?.cards).toHaveLength(1);
    refuse = false;
    const again = await events(await backend.run(OWNER, { sessionId: id, decision: { operationId: 'op-3', outcome: 'approved' } }));
    expect(kinds(again)).toContain('metadata');
    expect((await backend.conversations.get(OWNER, id))?.cards).toEqual([]);
  });

  it('a question is answered through the same road', async () => {
    const { server, backend, session, turn } = await setup(async (t, { decision }) => {
      if (!decision) {
        t.emit({ type: 'ask_user', operation_id: 'q-1', questions: [{ question: 'Which folder?', options: [{ label: 'Work' }] }], card: { title: 'Question', summary: 'Which folder?' } });
        t.end({ status: 'waiting_answer', operations: ['q-1'] });
      } else t.end({ answer: 'Using Work.' });
    });
    const first = await turn({ text: 'file it' });
    expect(first.find((event) => event.type === 'tool_result')).toMatchObject({ pending_operation: { kind: 'ask_user', operation_id: 'q-1', arguments: { questions: [{ question: 'Which folder?' }] } } });
    await turn({ decision: { operationId: 'q-1', outcome: 'answered', answers: [{ selected: ['Work'], text: '' }] } });
    expect(decisionsOf(server)[0]?.body).toMatchObject({ decision: { operation_id: 'q-1', outcome: 'answered', answers: [{ selected: ['Work'], text: '', path: '' }] } });
    const trace = (await backend.conversations.get(OWNER, session.id))?.messages[1]?.tool_trace ?? [];
    expect(trace.find((item) => item.operation_status === 'answered')).toMatchObject({ question_answers: [{ selected: ['Work'] }] });
  });
});

describe('a turn that goes wrong or is cut short', () => {
  it('is stopped: the chat server is told, what streamed stays and is marked stopped', async () => {
    const { server, backend, session } = await setup(async (t) => {
      t.emit({ type: 'content', content: 'part', step: 1 });
      await t.stopRequested;
      t.end({ status: 'stopped', answer: 'part' });
    });
    const live = await backend.run(OWNER, { sessionId: session.id, text: 'long' });
    await vi.waitFor(() => expect(live.turnId).toBe('turn-1'));
    expect(await backend.stop(OWNER, session.id)).toBe(true);
    const shown = await events(live);
    expect(shown.at(-1)).toEqual({ type: 'done' });
    expect(server.to('POST', '/v1/turns/turn-1/stop')).toHaveLength(1);
    expect((await backend.conversations.get(OWNER, session.id))?.messages[1]).toMatchObject({ status: 'stopped', content: 'part' });
    expect(await backend.stop(OWNER, session.id)).toBe(false);
  });

  it('takes the stream up again from the event after the last one when the connection breaks', async () => {
    const { server, backend, session } = await setup(async (t) => {
      t.emit({ type: 'content', content: 'one ', step: 1 });
      await new Promise((resolve) => setTimeout(resolve, 30));
      t.breakConnections();
      await new Promise((resolve) => setTimeout(resolve, 30));
      t.emit({ type: 'content', content: 'two', step: 1 });
      t.end({ answer: 'one two', transcript_append: [{ role: 'assistant', content: 'one two' }] });
    });
    const shown = await events(await backend.run(OWNER, { sessionId: session.id, text: 'go' }));
    const text = shown.filter((event) => event.type === 'draft_token').map((event) => (event as { content: string }).content);
    expect(text).toEqual(['one ', 'two']);
    expect(server.to('GET', '/v1/turns/turn-1/stream')[0]?.path).toMatch(/after=2$/);
    expect((await backend.conversations.get(OWNER, session.id))?.messages[1]).toMatchObject({ content: 'one two', status: 'complete' });
  });

  it('says it was lost when the chat server does not come back, and marks the row failed', async () => {
    const { backend, session } = await setup(async (t) => {
      t.emit({ type: 'content', content: 'half', step: 1 });
      await new Promise((resolve) => setTimeout(resolve, 30));
      // The connection breaks and the turn never ends.
      t.breakConnections();
    }, { reconnect: { attempts: 0 } });
    const shown = await events(await backend.run(OWNER, { sessionId: session.id, text: 'go' }));
    expect(shown.at(-2)).toEqual({ type: 'token', content: '(error: the connection to the chat server was lost)' });
    expect(shown.at(-1)).toEqual({ type: 'done' });
    expect((await backend.conversations.get(OWNER, session.id))?.messages[1]).toMatchObject({ status: 'error', content: '(error: the connection to the chat server was lost)' });
  });

  it('a late reader gets the events from the start, and the one that leaves does not stop the turn', async () => {
    const release: Array<() => void> = [];
    const { backend, session } = await setup(async (t) => {
      t.emit({ type: 'content', content: 'a', step: 1 });
      await new Promise<void>((resolve) => release.push(resolve));
      t.emit({ type: 'content', content: 'b', step: 1 });
      t.end({ answer: 'ab' });
    });
    const live = await backend.run(OWNER, { sessionId: session.id, text: 'go' });
    // The first reader leaves after the first events.
    const early = live.response();
    const reader = (early.body as ReadableStream<Uint8Array>).getReader();
    await reader.read();
    await reader.cancel();
    await vi.waitFor(() => expect(release).toHaveLength(1));
    const late = backend.follow(OWNER, session.id);
    expect(late).toBeDefined();
    release[0]?.();
    const text = await (late as Response).text();
    const sent = text.split('\n\n').filter((chunk) => chunk.startsWith('data: ')).map((chunk) => JSON.parse(chunk.slice(6)) as ScreenEvent);
    expect(kinds(sent)).toEqual(['session', 'draft_token', 'draft_token', 'metadata', 'done']);
    expect(backend.follow(OWNER, session.id)).toBeUndefined();
    expect((await backend.conversations.get(OWNER, session.id))?.messages[1]).toMatchObject({ content: 'ab', status: 'complete' });
  });

  it('settles a row left streaming by a process that went away, so the screen does not wait for it', async () => {
    const { backend, session } = await setup(answerWith('ok'));
    await backend.conversations.update(OWNER, session.id, (conversation) => {
      conversation.messages.push({ id: 'm1', seq: 1, role: 'assistant', hidden: false, content: '', thinking: '', status: 'streaming', tool_trace: [], sources: [], presented_files: [], todos: [], attachments: [], created_at: 1, updated_at: 1, transcript: [] });
    });
    expect((await backend.detail(OWNER, session.id))?.messages[0]?.status).toBe('stopped');
  });
});

describe('the conversation store a screen asks of', () => {
  it('lists, renames, pins, pages, searches, cuts and deletes, for its owner only', async () => {
    const { backend, session, turn } = await setup((t) => answerWith('about milk')(t));
    await turn({ text: 'what about milk' });
    const second = await backend.conversations.create(OWNER, 'row-a');
    await backend.conversations.patch(OWNER, second.id, { title: 'Pinned one', pinned: true });
    expect((await backend.conversations.list(OWNER)).map((item) => [item.title, item.pinned])).toEqual([['Pinned one', true], ['what about milk', false]]);
    expect(await backend.conversations.list('mallory')).toEqual([]);
    expect(await backend.conversations.patch('mallory', session.id, { title: 'mine now' })).toBeUndefined();

    expect((await backend.conversations.search(OWNER, 'MILK'))[0]).toMatchObject({ session_id: session.id, role: 'assistant', snippet: expect.stringContaining('milk') });

    for (let n = 0; n < 30; n += 1) await turn({ text: `q${n}` });
    const newest = await backend.conversations.detail(OWNER, session.id, { limit: 10 });
    expect(newest?.messages).toHaveLength(10);
    expect(newest?.has_more).toBe(true);
    const older = await backend.conversations.detail(OWNER, session.id, { limit: 10, before: newest?.messages[0]?.id });
    expect(older?.messages.at(-1)?.seq).toBe((newest?.messages[0]?.seq ?? 0) - 1);

    expect(await backend.conversations.truncate(OWNER, session.id, 3)).toBe(true);
    expect((await backend.conversations.detail(OWNER, session.id))?.messages.map((message) => message.seq)).toEqual([1, 2]);
    await backend.conversations.remove(OWNER, second.id);
    expect(await backend.conversations.get(OWNER, second.id)).toBeUndefined();
  });

  it('a screen that renames the conversation while the turn writes loses neither change', async () => {
    const release: Array<() => void> = [];
    const { backend, session } = await setup(async (t) => {
      await new Promise<void>((resolve) => release.push(resolve));
      t.end({ answer: 'done' });
    });
    const live = await backend.run(OWNER, { sessionId: session.id, text: 'first words' });
    await vi.waitFor(() => expect(release).toHaveLength(1));
    await vi.waitFor(async () => expect((await backend.conversations.get(OWNER, session.id))?.messages).toHaveLength(2));
    await backend.conversations.patch(OWNER, session.id, { title: 'My name' });
    release[0]?.();
    await events(live);
    const stored = await backend.conversations.get(OWNER, session.id);
    expect(stored).toMatchObject({ title: 'My name', title_overridden: true });
    expect(stored?.messages[1]).toMatchObject({ content: 'done', status: 'complete' });
  });
});

describe('a turn that goes wrong in the app\'s own part', () => {
  it('is an answer, not a crash: a store that cannot write ends the turn with the reason', async () => {
    const store = new MemoryConversationStore();
    const failing: typeof store.save = async (conversation) => {
      if (conversation.messages.length > 0) throw new Error('disk is full');
      await MemoryConversationStore.prototype.save.call(store, conversation);
    };
    store.save = failing;
    const errors: string[] = [];
    const { backend, session } = await setup(answerWith('ok'), { store, onError: (_error, what) => void errors.push(what) });
    const shown = await events(await backend.run(OWNER, { sessionId: session.id, text: 'hi' }));
    expect(shown.at(-1)).toEqual({ type: 'done' });
    expect(shown.some((event) => event.type === 'token' && String((event as { content: string }).content).includes('disk is full'))).toBe(true);
    expect(errors).toContain('the turn failed');
    // The conversation is free again.
    expect(backend.running(OWNER, session.id)).toBeUndefined();
  });

  it('gives up on a chat server that does not end a stopped turn, and the row is stopped with what streamed', async () => {
    const { backend, session } = await setup((t) => void t.emit({ type: 'content', content: 'partial', step: 1 }), { stopGraceMs: 80 });
    const live = await backend.run(OWNER, { sessionId: session.id, text: 'long' });
    await vi.waitFor(() => expect(live.turnId).toBe('turn-1'));
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(await backend.stop(OWNER, session.id)).toBe(true);
    const shown = await events(live);
    expect(shown.at(-1)).toEqual({ type: 'done' });
    expect((await backend.conversations.get(OWNER, session.id))?.messages[1]).toMatchObject({ status: 'stopped', content: 'partial' });
  });
});

describe('the click on a card (`execute`)', () => {
  /** A turn that stops at a card, and a decision that runs it and then keeps the turn open until `release`. */
  const cardScript = (gate: { release: () => void; waiting: Promise<void> }, count: { runs: number }) => async (t: FakeTurn, { decision }: { decision: boolean }) => {
    if (!decision) {
      const preview = await t.call({ call_id: 'c1', name: 'save_note', arguments: { title: 'Shopping', body: 'milk' }, phase: 'preview' });
      t.emit({ type: 'approval_required', operation_id: 'op-1', kind: 'host_tool', approval_key: 'host:save_note', card: preview.status === 'preview' ? preview.card : {} });
      t.end({ status: 'waiting_approval', operations: ['op-1'], transcript_append: [{ role: 'user', content: 'save it' }] });
      return;
    }
    count.runs += 1;
    const outcome = await t.call({ call_id: 'c1', name: 'save_note', arguments: { title: 'Shopping', body: 'milk' }, phase: 'execute', operation_ref: 'pinned:Shopping' });
    t.emit({ type: 'operation_done', operation_id: 'op-1', status: outcome.status === 'done' ? 'executed' : 'failed', ...(outcome.status === 'failed' ? { error: outcome.message } : {}) });
    await gate.waiting;
    t.emit({ type: 'content', content: 'Then I answered.', step: 1 });
    t.end({ answer: 'Then I answered.', transcript_append: [{ role: 'assistant', content: 'Then I answered.' }] });
  };
  const gate = () => {
    let release = () => {};
    const waiting = new Promise<void>((resolve) => {
      release = resolve;
    });
    return { release, waiting };
  };

  it('says how the tool ran as soon as the chat server has it, while the turn goes on; the screen\'s own request is that turn', async () => {
    const { tool, saved } = notesTool();
    const held = gate();
    const count = { runs: 0 };
    const { server, backend, session, turn } = await setup(cardScript(held, count), { tools: [tool] });
    await turn({ text: 'save it' });

    // The click: the answer is the tool's own, and the turn has not answered yet.
    const ran = await backend.execute(OWNER, 'op-1', { language: 'en' });
    expect(ran).toEqual({ status: 'executed', content: 'saved Shopping' });
    expect(saved).toEqual([{ title: 'Shopping', ref: 'pinned:Shopping' }]);
    expect(backend.running(OWNER, session.id)).toBeDefined();
    expect((await backend.conversations.get(OWNER, session.id))?.cards).toEqual([]);
    const trace = (await backend.conversations.get(OWNER, session.id))?.messages[1]?.tool_trace ?? [];
    expect(trace.some((item) => item.pending_operation)).toBe(false);

    // The screen's request for the same card takes up that turn: no second decision, no second run.
    const joined = await backend.run(OWNER, { sessionId: session.id, decision: { operationId: 'op-1', outcome: 'approved' } });
    expect(joined.sessionId).toBe(session.id);
    held.release();
    const shown = await events(joined);
    expect(kinds(shown)).toEqual(['session', 'draft_token', 'metadata', 'done']);
    expect(count.runs).toBe(1);
    expect(saved).toHaveLength(1);
    expect(decisionsOf(server)).toHaveLength(1);
    // The turn is asked to go on (the server reads `input` as the user's words; none would be an empty message).
    expect(decisionsOf(server)[0]?.body).toMatchObject({ input: { text: 'Please continue.' } });
    expect((await backend.conversations.get(OWNER, session.id))?.messages[1]).toMatchObject({ content: 'Then I answered.', status: 'complete' });
    // It is taken once.
    await expect(backend.run(OWNER, { sessionId: session.id, decision: { operationId: 'op-1', outcome: 'approved' } })).rejects.toMatchObject({ code: 'card_not_found' });
  });

  it('is still there for the screen\'s request when the turn is over before it comes', async () => {
    const { tool } = notesTool();
    const held = gate();
    held.release();
    const { backend, session, turn } = await setup(cardScript(held, { runs: 0 }), { tools: [tool] });
    await turn({ text: 'save it' });
    await backend.execute(OWNER, 'op-1');
    await vi.waitFor(() => expect(backend.running(OWNER, session.id)).toBeUndefined());
    const shown = await events(await backend.run(OWNER, { sessionId: session.id, decision: { operationId: 'op-1', outcome: 'approved' } }));
    expect(kinds(shown)).toEqual(['session', 'draft_token', 'metadata', 'done']);
  });

  it('says a failure as a failure, and the card stays to be answered again; the model\'s turn goes on from the server\'s word', async () => {
    const failing = defineHostTool<{ title: string; body: string }>({
      name: 'save_note',
      description: '',
      inputSchema: {},
      approval: 'always',
      preview: (args) => ({ card: { title: 'Save', summary: args.title }, operationRef: 'r' }),
      execute: () => {
        throw new HostToolFailure('The note could not be saved.', { retryable: true });
      },
    });
    const held = gate();
    held.release();
    const { backend, session, turn } = await setup(cardScript(held, { runs: 0 }), { tools: [failing] });
    await turn({ text: 'save it' });
    const ran = await backend.execute(OWNER, 'op-1');
    expect(ran).toEqual({ status: 'failed', error: 'The note could not be saved.' });
    // The screen then says the click failed: that is the same turn, not another.
    const shown = await events(await backend.run(OWNER, { sessionId: session.id, decision: { operationId: 'op-1', outcome: 'error' } }));
    expect(shown.at(-1)).toEqual({ type: 'done' });
    const stored = await backend.conversations.get(OWNER, session.id);
    expect(stored?.cards.map((card) => card.operation_id)).toEqual(['op-1']);
    expect(stored?.messages[1]?.tool_trace.some((item) => (item.pending_operation as { operation_id?: string } | undefined)?.operation_id === 'op-1')).toBe(true);
    // It can be answered again.
    expect(await backend.execute(OWNER, 'op-1')).toMatchObject({ status: 'failed' });
  });

  it('refuses a card that is not the user\'s or is not there, and says it when the chat server would not take the decision', async () => {
    const { tool } = notesTool();
    const held = gate();
    held.release();
    const { backend, turn } = await setup(cardScript(held, { runs: 0 }), { tools: [tool] });
    await turn({ text: 'save it' });
    await expect(backend.execute(OWNER, 'nope')).rejects.toMatchObject({ code: 'card_not_found', status: 404 });
    await expect(backend.execute('mallory', 'op-1')).rejects.toMatchObject({ code: 'card_not_found' });

    const server = await new FakeChatServer({ tokens: ['aic_other'] }).start();
    open.push(server);
    const refused = new ChatBackend({ client: new ChatClient({ baseUrl: server.url, token: 'aic_app' }), store: backend.conversations.store, model: 'row-a', sessionTokens: false, tools: [tool] });
    expect(await refused.execute(OWNER, 'op-1')).toMatchObject({ status: 'failed', error: expect.stringContaining('chat server') });
  });
});
