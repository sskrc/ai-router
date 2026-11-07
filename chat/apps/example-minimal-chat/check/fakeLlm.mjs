// A model, for the check: an OpenAI-compatible server (`/v1/chat/completions` as a stream, `/v1/models`) whose
// answers follow a script, so the check is the same every time and needs no GPU.
//
//   - a message that asks to save a note: the model calls the app's `save_note`;
//   - a message that asks what notes there are: it calls `list_notes`;
//   - after a tool's result: a closing line that quotes the result;
//   - a message that asks for a picture: a reply with a picture of this page's own origin, which the app does not serve;
//   - any other message: "You said: <message>", a few words at a time.
import { createServer } from 'node:http';

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const textOf = (content) => (typeof content === 'string' ? content : Array.isArray(content) ? content.map((part) => part.text ?? '').join('') : '');

/** The router gives the model a tool's result in an envelope (`{"tool_result": {"content", "status", "tool"}}`): the words are inside. */
const unwrap = (raw) => {
  try {
    return JSON.parse(raw).tool_result?.content ?? raw;
  } catch {
    return raw;
  }
};

/** The router puts the user's words under its own label. */
const unlabel = (words) => words.replace(/^ユーザー依頼:\n/, '');

/** What the model does for this conversation. */
export const reply = (messages) => {
  const last = messages.at(-1);
  const asked = [...messages].reverse().find((message) => message.role === 'user');
  const said = unlabel(textOf(asked?.content));
  const lastTool = [...messages].reverse().find((message) => message.role === 'tool');
  const closing = (result) => ({ kind: 'text', text: /^\d+\. /.test(result) ? `Your notes: ${result.replace(/\n/g, '; ')}` : `Done: ${result.slice(0, 120)}` });
  // A tool's result, straight after the call.
  if (last?.role === 'tool') return closing(unwrap(textOf(last.content)));
  // The turn that goes on from a card the user answered: the router tells the model the card's result as a tool's,
  // then asks it to continue.
  if (said === 'Please continue.' && lastTool) {
    const result = unwrap(textOf(lastTool.content));
    return closing(result.includes('Result: ') ? result.split('Result: ').pop() : result.split('\n').pop());
  }
  if (/save (a third|another|a) note/i.test(said)) {
    const title = /another/i.test(said) ? { title: 'Reminder', body: 'call mom' } : /third/i.test(said) ? { title: 'Third', body: 'one line' } : { title: 'Shopping', body: 'milk\neggs\nbread' };
    return { kind: 'call', name: 'save_note', arguments: JSON.stringify(title) };
  }
  if (/what notes/i.test(said)) return { kind: 'call', name: 'list_notes', arguments: '{}' };
  if (/show a picture/i.test(said)) return { kind: 'text', text: 'Here it is: ![a picture](/x.png) and the words after the picture.' };
  return { kind: 'text', text: `You said: ${said.split('\n').at(-1)}. This answer comes a few words at a time.` };
};

export const startFakeLlm = async () => {
  const requests = [];
  const server = createServer((req, res) => {
    void (async () => {
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const body = chunks.length ? JSON.parse(Buffer.concat(chunks).toString()) : undefined;
      const path = new URL(req.url ?? '/', 'http://x').pathname;
      if (req.method === 'GET' && (path === '/v1/models' || path === '/models')) {
        res.writeHead(200, { 'content-type': 'application/json' });
        return void res.end(JSON.stringify({ object: 'list', data: [{ id: 'fake-notes', object: 'model' }] }));
      }
      if (req.method === 'POST' && path === '/v1/chat/completions') {
        requests.push(body);
        const answer = reply(body.messages);
        const chunk = (delta, finish = null) => `data: ${JSON.stringify({ id: 'chatcmpl-fake', object: 'chat.completion.chunk', model: 'fake-notes', choices: [{ index: 0, delta, finish_reason: finish }] })}\n\n`;
        if (body.stream === false) {
          res.writeHead(200, { 'content-type': 'application/json' });
          const message = answer.kind === 'text' ? { role: 'assistant', content: answer.text } : { role: 'assistant', content: null, tool_calls: [{ id: 'call_1', type: 'function', function: { name: answer.name, arguments: answer.arguments } }] };
          return void res.end(JSON.stringify({ id: 'chatcmpl-fake', object: 'chat.completion', model: 'fake-notes', choices: [{ index: 0, message, finish_reason: answer.kind === 'text' ? 'stop' : 'tool_calls' }], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } }));
        }
        res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
        res.write(chunk({ role: 'assistant', content: '' }));
        if (answer.kind === 'text') {
          for (const word of answer.text.split(/(?<= )/)) {
            res.write(chunk({ content: word }));
            await sleep(40);
          }
          res.write(chunk({}, 'stop'));
        } else {
          res.write(chunk({ tool_calls: [{ index: 0, id: 'call_1', type: 'function', function: { name: answer.name, arguments: answer.arguments } }] }));
          res.write(chunk({}, 'tool_calls'));
        }
        res.write(`data: ${JSON.stringify({ id: 'chatcmpl-fake', object: 'chat.completion.chunk', model: 'fake-notes', choices: [], usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 } })}\n\n`);
        res.write('data: [DONE]\n\n');
        return void res.end();
      }
      res.writeHead(404);
      res.end();
    })();
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  return {
    url: `http://127.0.0.1:${server.address().port}/v1`,
    requests,
    close: () => new Promise((resolve) => { server.closeAllConnections(); server.close(resolve); }),
  };
};
