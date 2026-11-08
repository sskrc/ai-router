// AI-Router, for the check: what the chat server asks of it, and nothing more. `GET /v1/capabilities` says what the
// bound AI-Router token may use (one language model's row, `fake`), and `POST /v1/messages` (Anthropic's form, as the
// chat server calls it: a stream with `X-AI-Row`) answers by a script, so the check is the same every time and needs
// no GPU:
//
//   - a message that asks to save a note: the model calls the app's `save_note`;
//   - a message that asks what notes there are: it calls `list_notes`;
//   - after a tool's result: a closing line that quotes the result;
//   - a message that asks for a picture: a reply with a picture of this page's own origin, which the app does not serve;
//   - any other message: "You said: <message>", a few words at a time.
import { createServer } from 'node:http';

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** A message's blocks: Anthropic's form, where a plain string is one text block. */
const blocksOf = (message) => (typeof message?.content === 'string' ? [{ type: 'text', text: message.content }] : Array.isArray(message?.content) ? message.content : []);
const wordsOf = (message) => blocksOf(message).filter((block) => block.type === 'text').map((block) => block.text ?? '').join('');
const resultOf = (block) => (typeof block.content === 'string' ? block.content : Array.isArray(block.content) ? block.content.map((part) => part.text ?? '').join('') : '');

/** The chat server gives the model a tool's result in an envelope (`{"tool_result": {"content", "status", "tool"}}`): the words are inside. */
const unwrap = (raw) => {
  try {
    return JSON.parse(raw).tool_result?.content ?? raw;
  } catch {
    return raw;
  }
};

/** The chat server puts the user's words under its own label. */
const unlabel = (words) => words.replace(/^ユーザー依頼:\n/, '').trim();

/** The tool results of a conversation, oldest first, as text. */
export const resultsOf = (messages) => messages.flatMap((message) => blocksOf(message).filter((block) => block.type === 'tool_result').map((block) => unwrap(resultOf(block))));

/** What the model does for this conversation. */
export const reply = (messages) => {
  const last = messages.at(-1);
  const asked = [...messages].reverse().find((message) => message.role === 'user' && unlabel(wordsOf(message)) !== '');
  const said = unlabel(wordsOf(asked));
  const results = resultsOf(messages);
  const closing = (result) => ({ kind: 'text', text: /^\d+\. /.test(result) ? `Your notes: ${result.replace(/\n/g, '; ')}` : `Done: ${result.slice(0, 120)}` });
  // A tool's result, straight after the call.
  if (last?.role === 'user' && blocksOf(last).some((block) => block.type === 'tool_result') && unlabel(wordsOf(last)) === '') return closing(results.at(-1) ?? '');
  // The turn that goes on from a card the user answered: the chat server tells the model the card's result as a tool's,
  // then asks it to continue.
  if (said === 'Please continue.' && results.length > 0) {
    const result = results.at(-1) ?? '';
    return closing(result.includes('Result: ') ? result.split('Result: ').pop() : result.split('\n').pop());
  }
  if (/save (a third|another|a) note/i.test(said)) {
    const note = /another/i.test(said) ? { title: 'Reminder', body: 'call mom' } : /third/i.test(said) ? { title: 'Third', body: 'one line' } : { title: 'Shopping', body: 'milk\neggs\nbread' };
    return { kind: 'call', name: 'save_note', input: note };
  }
  if (/what notes/i.test(said)) return { kind: 'call', name: 'list_notes', input: {} };
  if (/show a picture/i.test(said)) return { kind: 'text', text: 'Here it is: ![a picture](/x.png) and the words after the picture.' };
  return { kind: 'text', text: `You said: ${said.split('\n').at(-1)}. This answer comes a few words at a time.` };
};

/** What the bound AI-Router token may use, in AI-Router's form (its `/v1/capabilities`). */
const capabilities = () => ({
  router: { version: 'check' },
  token: { id: 'r1', name: 'chat', default_class: 'interactive', max_class: 'interactive', classes: ['interactive', 'user_job', 'batch'], concurrency: { interactive: 8, user_job: 8, batch: 8 }, rate_per_minute: 100000, external_providers: false, files_bytes: 0, files_ttl_seconds: 3600 },
  services: [{ kind: 'llm', state: 'up', rows: 1, up: 1 }],
  rows: [{ id: 'fake', service: 'openai', kind: 'llm', state: 'up', external: false, model: 'fake-notes', label: 'Scripted model', context_length: 8192, images: false, tools: true }],
  bundles: [],
  tools: { providers: {} },
});

/** Starts it. `key` is the AI-Router token the chat server is bound to: any other is refused, as AI-Router does. */
export const startFakeRouter = async (key) => {
  const requests = [];
  const asked = [];
  let calls = 0;
  const server = createServer((req, res) => {
    void (async () => {
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const path = new URL(req.url ?? '/', 'http://x').pathname;
      asked.push(path);
      const presented = req.headers['x-api-key'] ?? /^Bearer (.+)$/.exec(String(req.headers.authorization ?? ''))?.[1];
      const error = (status, code) => {
        res.writeHead(status, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ type: 'error', error: { type: 'invalid_request_error', code, message: code } }));
      };
      if (presented !== key) return error(401, 'invalid_token');
      if (req.method === 'GET' && path === '/v1/capabilities') {
        res.writeHead(200, { 'content-type': 'application/json' });
        return void res.end(JSON.stringify(capabilities()));
      }
      if (req.method !== 'POST' || path !== '/v1/messages') return error(404, 'not_found');
      const body = JSON.parse(Buffer.concat(chunks).toString());
      requests.push(body);
      if (body.model !== 'fake') return error(404, 'model_not_found');
      const answer = reply(body.messages ?? []);
      calls += 1;
      const call = answer.kind === 'call' ? { type: 'tool_use', id: `toolu_${calls}`, name: answer.name, input: answer.input } : undefined;
      const usage = { input_tokens: 10, output_tokens: 5 };
      if (body.stream === false) {
        res.writeHead(200, { 'content-type': 'application/json', 'x-ai-row': 'fake' });
        const content = call ? [call] : [{ type: 'text', text: answer.text }];
        return void res.end(JSON.stringify({ id: `msg_${calls}`, type: 'message', role: 'assistant', model: 'fake', content, stop_reason: call ? 'tool_use' : 'end_turn', usage }));
      }
      res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache', 'x-ai-row': 'fake' });
      const event = (name, data) => res.write(`event: ${name}\ndata: ${JSON.stringify({ type: name, ...data })}\n\n`);
      // AI-Router's form: `message_start` says 0 read (the row has not said yet), `message_delta` what the step read.
      event('message_start', { message: { id: `msg_${calls}`, type: 'message', role: 'assistant', model: 'fake', content: [], usage: { input_tokens: 0, output_tokens: 0 } } });
      if (call) {
        event('content_block_start', { index: 0, content_block: { type: 'tool_use', id: call.id, name: call.name, input: {} } });
        event('content_block_delta', { index: 0, delta: { type: 'input_json_delta', partial_json: JSON.stringify(call.input) } });
        event('content_block_stop', { index: 0 });
      } else {
        event('content_block_start', { index: 0, content_block: { type: 'text', text: '' } });
        for (const word of answer.text.split(/(?<= )/)) {
          event('content_block_delta', { index: 0, delta: { type: 'text_delta', text: word } });
          await sleep(40);
        }
        event('content_block_stop', { index: 0 });
      }
      event('message_delta', { delta: { stop_reason: call ? 'tool_use' : 'end_turn' }, usage });
      event('message_stop', {});
      res.end();
    })();
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  return {
    url: `http://127.0.0.1:${server.address().port}`,
    /** The bodies of `POST /v1/messages`, oldest first. */
    requests,
    /** The paths the chat server asked for. */
    asked,
    close: () => new Promise((resolve) => { server.closeAllConnections(); server.close(resolve); }),
  };
};
