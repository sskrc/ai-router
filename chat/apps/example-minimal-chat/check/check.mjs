// node check/check.mjs [label]
// The example app against a real chat server, in a real browser.
//
// Nothing here is mocked but AI-Router and its model: a throwaway `ai_chat` process runs on a port of its own with a
// data directory of its own (a token made by its own CLI for the app, bound to an AI-Router token); its AI-Router is a
// scripted one (fakeRouter.mjs: its `/v1/capabilities`, and a model that answers `/v1/messages` by a script); the
// example server (src/server.ts) is started on the chat server with the app's token. Headless Chrome opens the page.
// What it holds:
//
//   - the page is the chat from one script and one stylesheet, under a policy that allows no inline script or style,
//     and nothing the browser is given holds a token of the chat server's (the app's, or a user's short one);
//   - "What it can do" is what the chat server says the user's turns can do and the app's tools, in the page's words;
//   - a message goes out and the answer streams in; the model's call of the app's own tool that only reads runs at once;
//   - the tool that changes things stops at a card, shows what it would save, and does nothing until the click:
//     approved, it saves the note once; rejected, it saves nothing;
//   - a reload draws the conversation back, the answered cards answered;
//   - the page gives the chat none of an app's pieces (public/main.js): the notes the tool points at are shown by the
//     app's ids and names, and open nothing, and nothing is offered to be saved into the app;
//   - one user's conversations are not another's;
//   - the short token of a user is narrower than the app's, makes none, and is revoked by the user's name (`+` and
//     all); a chat file an app's route passes on with `proxyFile` stays a download that runs nothing.
//
// Needs Node 22 and google-chrome, and the chat server's binary: AI_CHAT_BIN, else target/release/ai_chat or
// target/debug/ai_chat of the chat's apps/backend-rs (`cargo build -p ai-chat-server`). It runs the e2e harness's
// browser helper (apps/e2e-kit/chrome.mjs of the chat's tree, a copy of AI-Router's: chat-product-split-2026-11-07.md
// P4). Only the processes it started are stopped. Exit 1 on a failure. Output goes to check/out/<label>/ (git ignored).
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, renameSync, rmSync } from 'node:fs';
import { createServer as createHttpServer } from 'node:http';
import { createServer } from 'node:net';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { evaluate, launch, mkdirSync, save, shot, sleep, waitFor, writeFileSync } from '../../e2e-kit/chrome.mjs';
import { resultsOf, startFakeRouter } from './fakeRouter.mjs';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const EXAMPLE = join(HERE, '..');
const SDK = join(EXAMPLE, '..', 'chat-sdk-ts');
const CHAT_UI = join(EXAMPLE, '..', 'chat-ui');
const BACKEND = join(EXAMPLE, '..', 'backend-rs');
const [, , label = 'check'] = process.argv;
const OUT = join(HERE, 'out', label);
rmSync(OUT, { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });

// --- the processes this check starts, and only those ------------------------

const started = [];
const stopAll = () => {
  for (const child of started.splice(0)) {
    try {
      child.kill('SIGTERM');
    } catch {
      // gone already
    }
  }
};
process.on('exit', stopAll);
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => process.exit(130));

const run = (command, args, options = {}) => {
  const result = spawnSync(command, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options });
  if (result.status !== 0) throw new Error(`${command} ${args.join(' ')} failed`);
};
const background = (name, command, args, options = {}) => {
  const log = join(OUT, `${name}.log`);
  writeFileSync(log, '');
  const child = spawn(command, args, { stdio: ['ignore', 'pipe', 'pipe'], ...options });
  const append = (data) => writeFileSync(log, data, { flag: 'a' });
  child.stdout.on('data', append);
  child.stderr.on('data', append);
  started.push(child);
  return child;
};
const freePort = () =>
  new Promise((resolve) => {
    const probe = createServer();
    probe.listen(0, '127.0.0.1', () => {
      const { port } = probe.address();
      probe.close(() => resolve(port));
    });
  });
const until = async (what, probe, timeout = 20000) => {
  const end = Date.now() + timeout;
  for (;;) {
    try {
      const found = await probe();
      if (found) return found;
    } catch {
      // not yet
    }
    if (Date.now() > end) throw new Error(`${what} did not come up in ${timeout} ms`);
    await sleep(100);
  }
};

// --- build what the example is made of ---------------------------------------

run(join(SDK, 'node_modules', '.bin', 'tsc'), ['-p', 'tsconfig.build.json'], { cwd: SDK });
run(join(CHAT_UI, 'node_modules', '.bin', 'vite'), ['build', '--config', 'vite.bundle.config.ts', '--configLoader', 'runner', '--logLevel', 'error'], { cwd: CHAT_UI });

const chatBinary = [process.env.AI_CHAT_BIN, join(BACKEND, 'target', 'release', 'ai_chat'), join(BACKEND, 'target', 'debug', 'ai_chat')].find((path) => path && existsSync(path));
if (!chatBinary) throw new Error('no ai_chat binary: set AI_CHAT_BIN, or `cargo build -p ai-chat-server` in the chat\'s apps/backend-rs');

// --- AI-Router, scripted, and a chat server of its own on it: its own port, its own data, a token for the app -----

// The AI-Router token the app's chat token is bound to: the scripted AI-Router takes this one and no other.
const BOUND = 'air_example-check';
const router = await startFakeRouter(BOUND);
const chatPort = await freePort();
const chatConfig = join(OUT, 'ai-chat.toml');
writeFileSync(
  chatConfig,
  [
    '[server]',
    `listen = "127.0.0.1:${chatPort}"`,
    `data_dir = "${join(OUT, 'chat-data')}"`,
    '[router]',
    `url = "${router.url}"`,
    'poll_seconds = 5',
    'stale_seconds = 60',
    '[[connections]]',
    'name = "router"',
    'kind = "ai_router"',
    // The operator's choice, for this check's AI-Router on this machine: a read is handed to the model without a click.
    // (By default a read through AI-Router waits for one, since AI-Router may hand the call to a row on another machine:
    // `list_notes` would then stop at a card.)
    'confirm_reads = false',
    '',
  ].join('\n'),
);
// The app's policy: the connection to AI-Router, the chat's agent tools (which a user's token does not keep:
// EXAMPLE_NARROWING), and a room for files.
writeFileSync(join(OUT, 'policy.json'), JSON.stringify({ connections: ['router'], tools: { providers: { 'builtin:agent': true } }, files_bytes: 1048576 }));
writeFileSync(join(OUT, 'router-token.txt'), `${BOUND}\n`, { mode: 0o600 });
const made = spawnSync(chatBinary, ['--config', chatConfig, 'token', 'create', '--name', 'example-minimal-chat', '--policy', join(OUT, 'policy.json'), '--router-token', join(OUT, 'router-token.txt')], { encoding: 'utf8' });
if (made.status !== 0) throw new Error(`token create: ${made.stderr}`);
const CHAT_TOKEN = made.stdout.trim();
if (!CHAT_TOKEN.startsWith('aic_')) throw new Error('the chat server did not print a token');
const chatServer = background('chat', chatBinary, ['--config', chatConfig, 'serve']);
const CHAT = `http://127.0.0.1:${chatPort}`;
await until('the chat server', async () => (await fetch(`${CHAT}/healthz`)).ok);
// The chat server hears AI-Router in a round of its own, woken by the first request that reads the binding.
await until('the scripted model to be up', async () => {
  const capabilities = await (await fetch(`${CHAT}/v1/capabilities`, { headers: { authorization: `Bearer ${CHAT_TOKEN}` } })).json();
  return capabilities.rows?.some((row) => row.name === 'fake' && row.state === 'up');
}, 40000);

// --- the example server, on that chat server ----------------------------------------

const appPort = await freePort();
const dataDir = join(OUT, 'app-data');
const app = background('example', process.execPath, ['--no-warnings', join(EXAMPLE, 'src', 'server.ts')], {
  cwd: EXAMPLE,
  // Saving a note takes a moment, so that the page can be seen waiting for it.
  env: { ...process.env, EXAMPLE_SAVE_DELAY_MS: '1500', CHAT_URL: CHAT, CHAT_TOKEN, CHAT_MODEL: 'fake', PORT: String(appPort), HOST: '127.0.0.1', EXAMPLE_DATA_DIR: dataDir },
});
const ORIGIN = `http://127.0.0.1:${appPort}`;
await until('the example server', async () => (await fetch(`${ORIGIN}/`)).ok);

// --- the checks ---------------------------------------------------------------

const cdp = await launch({ dir: OUT, width: 1100, height: 900 });
const results = [];
const check = async (name, fn) => {
  const began = Date.now();
  try {
    await fn();
    results.push({ name, ok: true });
    console.log(`ok   ${name} (${Date.now() - began} ms)`);
  } catch (error) {
    results.push({ name, ok: false, error: String(error?.message ?? error) });
    console.log(`FAIL ${name}: ${error?.message ?? error}`);
  }
};
const assert = (condition, message) => {
  if (!condition) throw new Error(message);
};
/** Waits for the page to be so, and fails the check when it is not in time (`waitFor` only says whether it was). */
const must = async (what, expression, timeout = 20000) => assert(await waitFor(cdp, expression, timeout), `${what} did not happen in ${timeout} ms: ${(await text()).slice(0, 300)}`);
const text = () => evaluate(cdp, `(document.querySelector('ai-chat')?.innerText || '').replace(/\\s+/g, ' ').trim()`);
const type = async (value) => {
  await evaluate(cdp, `document.querySelector('ai-chat textarea').focus()`);
  await cdp.send('Input.insertText', { text: value });
};
const send = async (message) => {
  await type(message);
  await must('the send button to be ready', `!document.querySelector('ai-chat .chat-send-button').disabled`, 5000);
  await evaluate(cdp, `document.querySelector('ai-chat .chat-send-button').click()`);
};
const clickButton = (name) => evaluate(cdp, `[...document.querySelectorAll('ai-chat button')].find((button) => button.textContent.trim() === ${JSON.stringify(name)}).click()`);
const buttons = () => evaluate(cdp, `[...document.querySelectorAll('ai-chat button')].map((button) => button.textContent.trim()).filter(Boolean)`);
const idle = () => must('the turn to end', `document.querySelector('ai-chat .chat-send-button.is-stop') === null`, 15000);
/** The notes the app saved, from the app's own data directory (not through the app: what the tool really did). */
const notesOnDisk = () => {
  const directory = join(dataDir, 'notes');
  if (!existsSync(directory)) return [];
  return readdirSync(directory).filter((name) => name.endsWith('.json')).flatMap((name) => JSON.parse(readFileSync(join(directory, name), 'utf8')));
};

await cdp.send('Page.navigate', { url: `${ORIGIN}/` });

await check('the page is the chat from one script and one stylesheet, with nothing inline', async () => {
  await must('the chat to be drawn', `!!document.querySelector('ai-chat textarea')`);
  assert(await evaluate(cdp, `!!customElements.get('ai-chat')`), 'ai-chat is not registered');
  const inline = await evaluate(cdp, `({ scripts: document.querySelectorAll('script:not([src])').length, styles: document.querySelectorAll('style').length })`);
  assert(inline.scripts === 0 && inline.styles === 0, `inline: ${JSON.stringify(inline)}`);
  const models = await text();
  assert(!models.includes('Something went wrong'), `the page shows a failure: ${models}`);
  await shot(cdp, 'page');
});

await check('"What it can do" is what the chat server says the user\'s turns can do, and the app\'s tools in the page\'s words', async () => {
  const button = `document.querySelector('ai-chat button[aria-label="What it can do"]')`;
  await must('the button of what it can do', `!!${button}`);
  await evaluate(cdp, `${button}.click()`);
  await must('what it can do', `document.querySelector('ai-chat')?.innerText.includes('Saves a note for you, after you approve it.')`, 10000);
  const shown = await text();
  // The model the user's turns may call (the chat server's `rows`), and the app's two tools, by the words the page gave.
  for (const told of ['Models you can use', 'Scripted model', 'Save a note', 'List the notes', 'Lists the titles of the notes you saved.']) {
    assert(shown.includes(told), `"${told}" is not in what it can do: ${shown.slice(-600)}`);
  }
  // Read from the chat server, not the sentence for a server that cannot say; none of the chat's own tools (the user's
  // token keeps none, though the app's has the agent's), and never the one that only loads the others.
  assert(!shown.includes('depends on the app it is connected to'), 'what it can do was not read from the chat server');
  assert(!shown.includes('Update the task list') && !shown.includes('Find tools'), `a tool the user's turns are not given is told of: ${shown.slice(-600)}`);
  const jar = (await cdp.send('Network.getCookies', { urls: [ORIGIN] })).cookies.map((one) => `${one.name}=${one.value}`).join('; ');
  const said = await (await fetch(`${ORIGIN}/api/capabilities`, { headers: { cookie: jar } })).json();
  assert(said.short?.end_user && said.tools.names.length === 0 && said.rows.some((row) => row.name === 'fake'), `the user's capabilities: ${JSON.stringify(said).slice(0, 300)}`);
  await shot(cdp, 'capabilities');
  await evaluate(cdp, `${button}.click()`);
  await must('the panel to close', `!document.querySelector('ai-chat')?.innerText.includes('Saves a note for you, after you approve it.')`, 5000);
});

await check('a message goes out and the answer streams in', async () => {
  await send('hello');
  const lengths = new Set();
  const until = Date.now() + 15000;
  while (Date.now() < until && !(await text()).includes('a few words at a time.')) {
    lengths.add((await text()).length);
    await sleep(15);
  }
  await must('the answer to arrive', `document.querySelector('ai-chat')?.innerText.includes('You said: hello')`, 15000);
  assert(lengths.size >= 3, `the answer did not stream (${lengths.size} states seen)`);
  await idle();
  await shot(cdp, 'answered');
});

await check('a tool of the app that only reads runs at once, and the model reads its answer', async () => {
  await send('what notes do I have');
  await must('the model to read the tool\'s answer', `document.querySelector('ai-chat')?.innerText.includes('Your notes') || document.querySelector('ai-chat')?.innerText.includes('Done: There are no notes')`, 20000);
  await idle();
  assert(notesOnDisk().length === 0, 'a note exists before any was saved');
});

await check('a tool that changes things stops at a card, and does nothing until the click', async () => {
  await send('please save a note');
  await must('the card', `document.querySelector('ai-chat')?.innerText.includes('Save the note "Shopping" with 3 lines')`);
  const shown = await text();
  assert(shown.includes('milk') && shown.includes('bread'), 'the card does not show what would be saved');
  assert((await buttons()).includes('Execute') && (await buttons()).includes('Reject'), `no buttons on the card: ${await buttons()}`);
  await sleep(500);
  assert(notesOnDisk().length === 0, 'the note was saved before the click');
  await shot(cdp, 'card');
});

await check('the click saves it once, the card says it is running until the tool is done, and the turn goes on from where it stopped', async () => {
  await clickButton('Execute');
  // Not "done" before it is: the tool is still at work (it takes a moment), the card says so, and nothing is saved yet.
  await must('the card to say it is running', `document.querySelector('ai-chat')?.innerText.includes('Executing...')`, 3000);
  assert(!(await buttons()).includes('Execute'), 'the card still offers the click while it runs');
  assert(notesOnDisk().length === 0, 'the note was saved before the tool was done');
  await shot(cdp, 'executing');
  await must('the card to be settled once the tool is done', `!document.querySelector('ai-chat')?.innerText.includes('Executing...')`, 10000);
  await must('the turn to go on after the click', `document.querySelector('ai-chat')?.innerText.includes('Done: Saved the note "Shopping"')`);
  await idle();
  const notes = notesOnDisk();
  assert(notes.length === 1 && notes[0].title === 'Shopping' && notes[0].body === 'milk\neggs\nbread', `the notes on disk: ${JSON.stringify(notes)}`);
  await shot(cdp, 'approved');
});

await check('a refusal saves nothing, and the model is told', async () => {
  const closings = async () => ((await text()).match(/Done: /g) || []).length;
  const before = await closings();
  await send('please save another note');
  await must('the second card', `document.querySelector('ai-chat')?.innerText.includes('Save the note "Reminder" with 1 line')`);
  await clickButton('Reject');
  await must('the turn to go on after the refusal', `(document.querySelector('ai-chat')?.innerText.match(/Done: /g) || []).length > ${before}`);
  await idle();
  await sleep(300);
  assert(notesOnDisk().length === 1, `a refused note was saved: ${JSON.stringify(notesOnDisk())}`);
  // The chat server tells the model the card's answer as a tool's result: the user rejected it, nothing was changed.
  const told = resultsOf(router.requests.at(-1).messages).find((result) => /Reminder/.test(result));
  assert(told && /rejected/.test(told), `the model was not told the refused call was refused: ${told}`);
  await shot(cdp, 'rejected');
});

await check('a tool that fails is said as a failure, not as done', async () => {
  // The notes cannot be written: where they go is a file.
  const notes = join(dataDir, 'notes');
  renameSync(notes, `${notes}.off`);
  writeFileSync(notes, 'in the way');
  try {
    await send('please save a third note');
    await must('the third card', `document.querySelector('ai-chat')?.innerText.includes('Save the note "Third" with 1 line')`);
    await clickButton('Execute');
    await must('the failure to be said', `document.querySelector('ai-chat')?.innerText.includes('The note could not be saved.')`, 20000);
    await idle();
    assert(!(await text()).includes('Executing...'), 'the card is still running');
    await shot(cdp, 'failed');
  } finally {
    rmSync(notes, { force: true });
    renameSync(`${notes}.off`, notes);
  }
  assert(notesOnDisk().length === 1 && notesOnDisk()[0].title === 'Shopping', `a note was saved that should not be: ${JSON.stringify(notesOnDisk())}`);
});

await check('what the model was shown of the app\'s tools is what the app defined, and the chat\'s own tools were not offered', async () => {
  const offered = router.requests[0].tools?.map((tool) => tool.name).sort();
  assert(JSON.stringify(offered) === JSON.stringify(['list_notes', 'save_note']), `the model was offered ${JSON.stringify(offered)}`);
});

await check('a reload draws the conversation back, and the answered cards are answered', async () => {
  // Every conversation so far has messages, so the page opens on a new one of its own: it asks the server for it
  // once it has the list, and the list then has one row more.
  const rows = `document.querySelectorAll('ai-chat [class*="rowTitle"]').length`;
  const before = await evaluate(cdp, rows);
  await cdp.send('Page.reload');
  await must('the chat to be drawn again', `!!document.querySelector('ai-chat textarea')`);
  // The conversation list opens on the last conversation, or is chosen from the list.
  await must('the conversation list', `document.querySelector('ai-chat')?.innerText.includes('You said: hello') || !!document.querySelector('ai-chat button')`);
  if (!(await text()).includes('You said: hello')) {
    // Chosen once the page's own new conversation is in the list. (Chosen earlier, it stays chosen all the same:
    // the new one does not take its place, useChatSessions.test.tsx.)
    const entry = `[...document.querySelectorAll('ai-chat *')].find((element) => element.children.length === 0 && /hello/.test(element.textContent))`;
    await must('the page\'s new conversation in the list, with the earlier one', `${rows} > ${before} && !!${entry}`, 10000);
    await evaluate(cdp, `${entry}.click()`);
    await must('the conversation to open', `document.querySelector('ai-chat')?.innerText.includes('You said: hello')`, 10000);
  }
  const shown = await text();
  assert(shown.includes('Saved the note') || shown.includes('Shopping'), `the saved note's card is gone: ${shown}`);
  // The two cards that were answered are not waiting. The one whose tool failed is: the chat server puts a card that did not run back, to be answered again.
  const waiting = (await buttons()).filter((name) => name === 'Execute');
  assert(waiting.length === 1, `${waiting.length} cards wait (one, the one that failed, should)`);
  assert((await text()).includes('Save the note "Third"'), 'the waiting card is not the one that failed');
  await shot(cdp, 'reloaded');
});

await check('the card that failed can be answered again, and runs this time', async () => {
  await clickButton('Execute');
  await must('the card to say it is running', `document.querySelector('ai-chat')?.innerText.includes('Executing...')`, 5000);
  await must('the card to be settled', `!document.querySelector('ai-chat')?.innerText.includes('Executing...') && !document.querySelector('ai-chat')?.innerText.includes('Confirmation required')`, 15000);
  await idle();
  const notes = notesOnDisk();
  assert(notes.length === 2 && notes[1].title === 'Third', `the notes on disk: ${JSON.stringify(notes)}`);
});

await check('the notes a tool points at are files of the app\'s: their names, and nothing that needs a piece the page did not give', async () => {
  const saved = notesOnDisk();
  assert(saved.length > 0, 'no note was saved before');
  await send('what notes do I have now');
  await must('the notes the tool points at', `document.querySelector('ai-chat')?.innerText.includes('Presented files (${saved.length})')`, 20000);
  await idle();
  const shown = await text();
  for (const note of saved) {
    const facts = `${note.title} Text · ${Buffer.byteLength(note.body)} B`;
    assert(shown.includes(facts), `the note "${note.title}" is not shown by its name, kind and size: ${shown.slice(-300)}`);
  }
  const offered = await evaluate(cdp, `[...document.querySelectorAll('ai-chat button')].map((button) => [button.textContent.trim(), button.getAttribute('aria-label') || ''])`);
  const named = (pattern) => offered.filter(([words, label]) => pattern.test(words) || pattern.test(label));
  // A card that opened the note would be a button holding its kind and size.
  assert(named(/Text · \d/).length === 0, `a note opens something: ${JSON.stringify(named(/Text · /))}`);
  assert(named(/^Open in Explorer$|^Save ".*" to a folder$/).length === 0, 'the chat offers what needs a piece the page did not give');
  await shot(cdp, 'presented');
});

await check('nothing the browser is given holds a token of the chat server\'s, and the short token the turns run under is narrower than the app\'s', async () => {
  for (const path of ['/', '/main.js', '/chatTransport.js', '/page.css', '/chat-ui/ai-chat.bundle.js', '/chat-ui/ai-chat.bundle.css']) {
    const body = await (await fetch(`${ORIGIN}${path}`)).text();
    assert(!body.includes(CHAT_TOKEN) && !body.includes('aics_'), `${path} holds a token`);
  }
  const jar = (await fetch(`${ORIGIN}/`)).headers.getSetCookie().map((cookie) => cookie.split(';')[0]).join('; ');
  for (const path of ['/api/status', '/api/capabilities', '/api/sessions', '/api/preferences']) {
    const body = await (await fetch(`${ORIGIN}${path}`, { headers: { cookie: jar } })).text();
    assert(!body.includes(CHAT_TOKEN) && !body.includes('aics_'), `${path} holds a token`);
  }
  // The short token the example's turns run under (`EXAMPLE_NARROWING`): it works at the chat server as a user's, is
  // narrower than the app's own token, and cannot make another. (The page is never given it: there is no route that hands it out.)
  const { ChatClient, SessionTokens } = await import('@sskrc/chat-sdk');
  const { EXAMPLE_NARROWING } = await import('../src/narrowing.ts');
  const asApp = new ChatClient({ baseUrl: CHAT, token: CHAT_TOKEN });
  const tokens = new SessionTokens(asApp, { narrow: EXAMPLE_NARROWING });
  const short = await tokens.get('check-user');
  assert(/^aics_1\./.test(short.token) && short.id && short.end_user === 'check-user', `the short token is ${short.token?.slice(0, 8)}`);
  const capsOf = async (token) => (await fetch(`${CHAT}/v1/capabilities`, { headers: { authorization: `Bearer ${token}` } })).json();
  const [appCaps, shortCaps] = [await capsOf(CHAT_TOKEN), await capsOf(short.token)];
  assert(shortCaps.short?.end_user === 'check-user' && !('id' in shortCaps.token) && !('short' in appCaps), `what a short token is told of itself: ${JSON.stringify(shortCaps.short)}`);
  assert(shortCaps.token.files_bytes_per_user === EXAMPLE_NARROWING.files_bytes && shortCaps.token.files_bytes_per_user < appCaps.token.files_bytes_per_user, `the short token's room for files is ${shortCaps.token?.files_bytes_per_user}, the app's ${appCaps.token?.files_bytes_per_user}`);
  assert(appCaps.tools.names.includes('todo_write') && shortCaps.tools.names.length === 0, `the chat's own tools: the app's ${appCaps.tools.names}, the user's ${shortCaps.tools.names}`);
  assert(shortCaps.rows.some((row) => row.name === 'fake' && row.state === 'up'), 'the short token is given no model');
  const second = await fetch(`${CHAT}/v1/session-tokens`, { method: 'POST', headers: { authorization: `Bearer ${short.token}`, 'content-type': 'application/json' }, body: JSON.stringify({ end_user: 'x' }) });
  assert(second.status === 403, `a short token made a token (${second.status})`);
  const revokes = await fetch(`${CHAT}/v1/session-tokens?end_user=x`, { method: 'DELETE', headers: { authorization: `Bearer ${short.token}` } });
  assert(revokes.status === 403, `a short token revoked tokens (${revokes.status})`);
  // It does not skip confirmation, whatever the app's token may do.
  const full = await fetch(`${CHAT}/v1/turns`, { method: 'POST', headers: { authorization: `Bearer ${short.token}`, 'content-type': 'application/json' }, body: JSON.stringify({ model: 'fake', approval_mode: 'full', input: { text: 'x' } }) });
  const refusal = await full.json().catch(() => ({}));
  assert(full.status === 403 && refusal.error?.code === 'approval_mode_not_allowed', `a short token was let skip confirmation (${full.status} ${refusal.error?.code})`);
  // Revoked by the user's name, `+` and all (percent-encoded, never a form's way): refused from the next request, and made anew here.
  for (const user of ['check-user', 'a+b@example.com']) {
    const held = await tokens.get(user);
    assert((await tokens.revoke(user)) >= 1, `nothing of ${user} was revoked`);
    assert((await fetch(`${CHAT}/v1/capabilities`, { headers: { authorization: `Bearer ${held.token}` } })).status === 401, `${user}'s revoked token is still taken`);
    assert((await tokens.get(user)).token !== held.token, `${user}'s revoked token is still held`);
  }
  const one = await tokens.get('check-user');
  assert((await tokens.revokeOne(one.id)) && !(await tokens.revokeOne(one.id)), 'one token is not revoked by its id once');
  // A page of another site cannot make the browser change anything here.
  const forged = await fetch(`${ORIGIN}/api/sessions`, { method: 'POST', headers: { cookie: jar, origin: 'https://evil.example', 'content-type': 'application/json' }, body: '{}' });
  assert(forged.status === 403, `a request from another origin was taken (${forged.status})`);
});

await check('a chat file an app\'s route passes on keeps the headers that make it a download that runs nothing', async () => {
  const { ChatClient, proxyFile } = await import('@sskrc/chat-sdk');
  const asApp = new ChatClient({ baseUrl: CHAT, token: CHAT_TOKEN });
  // What a tool may make: a page with a script. Kept for a user, as a tool's file is.
  const page = new TextEncoder().encode('<!doctype html><script>parent.stolen = document.cookie</script>');
  const file = await asApp.uploadFile(page, { filename: 'page.html', contentType: 'text/html', endUser: 'check-user' });
  const route = createHttpServer((req, res) => {
    void (async () => {
      try {
        await proxyFile(res, await asApp.fileContent(file.id, { endUser: 'check-user', ...(req.headers.range ? { range: req.headers.range } : {}) }));
      } catch (error) {
        res.writeHead(error?.status ?? 500).end();
      }
    })();
  });
  await new Promise((resolve) => route.listen(0, '127.0.0.1', resolve));
  try {
    const at = `http://127.0.0.1:${route.address().port}/`;
    const whole = await fetch(at);
    const headers = Object.fromEntries(whole.headers);
    assert(whole.status === 200 && (await whole.text()).length === page.length, `the file did not come whole (${whole.status})`);
    assert(/^attachment/.test(headers['content-disposition'] ?? '') && headers['content-security-policy'] === 'sandbox' && headers['x-content-type-options'] === 'nosniff' && !/html/.test(headers['content-type'] ?? ''), `the headers: ${JSON.stringify(headers)}`);
    const part = await fetch(at, { headers: { range: 'bytes=0-8' } });
    assert(part.status === 206 && part.headers.get('content-range') === `bytes 0-8/${page.length}` && (await part.text()) === '<!doctype', `a range: ${part.status} ${part.headers.get('content-range')}`);
    // Another user's name finds nothing of it.
    const other = await asApp.fileContent(file.id, { endUser: 'someone-else' }).catch((error) => error);
    assert(other?.code === 'file_not_found', `another user read the file (${other?.code ?? other?.status})`);
  } finally {
    route.closeAllConnections();
    route.close();
  }
});

await check('a reply with a picture of this origin does not take the chat down (RS-24)', async () => {
  // The app serves no pictures of the chat's own (its transport has no `attachmentUrl`): the picture is not drawn, the words are.
  await send('show a picture please');
  await must('the answer to arrive', `document.querySelector('ai-chat')?.innerText.includes('and the words after the picture')`, 15000);
  await idle();
  const state = await evaluate(cdp, `({ chat: !!document.querySelector('ai-chat textarea'), failed: document.querySelector('ai-chat')?.innerText.includes('Something went wrong') ?? false, pictures: [...document.querySelectorAll('ai-chat img')].map((img) => img.getAttribute('src')) })`);
  assert(state.chat && !state.failed, `the chat is gone or failed: ${JSON.stringify(state)}`);
  assert(!state.pictures.some((src) => src === '/x.png'), `a picture of this origin that is not the chat's own was drawn: ${JSON.stringify(state)}`);
});

await check('the identity is signed, and a stranger cannot make conversations or messages without end (RS-25)', async () => {
  const cookieOf = async () => (await fetch(`${ORIGIN}/`)).headers.getSetCookie().map((cookie) => cookie.split(';')[0]).join('; ');
  const mine = await cookieOf();
  const value = mine.split('=')[1];
  const [id, signature] = value.split('.');
  assert(id && signature, `the cookie is not <id>.<signature>: ${mine}`);
  const status = async (cookie, path = '/api/sessions') => (await fetch(`${ORIGIN}${path}`, { headers: { cookie } })).status;
  assert((await status(mine)) === 200, 'the signed cookie is not taken');
  // An id nobody signed, an id with another's signature, a changed signature: nobody.
  const stranger = (await cookieOf()).split('=')[1];
  for (const forged of [`example_user=${id}`, `example_user=${id}.${stranger.split('.')[1]}`, `example_user=${id}.${signature.slice(0, -2)}AA`, `example_user=${crypto.randomUUID()}.${signature}`]) {
    assert((await status(forged)) === 401, `a forged cookie was taken: ${forged}`);
  }
  // A message is not longer than the page's limit, and a user keeps a number of conversations, not as many as the disk takes.
  const post = (cookie, path, body) => fetch(`${ORIGIN}${path}`, { method: 'POST', headers: { cookie, 'content-type': 'application/json' }, body: JSON.stringify(body) });
  const made = await (await post(mine, '/api/sessions', {})).json();
  const long = await post(mine, '/api/chat', { session_id: made.id, text: 'x'.repeat(20_001), attachments: [] });
  assert(long.status === 413, `a message of 20,001 characters was taken (${long.status})`);
  let refused = 0;
  const heavy = await cookieOf();
  for (let at = 0; at < 102; at += 1) if ((await post(heavy, '/api/sessions', {})).status === 429) refused += 1;
  assert(refused >= 1, `conversations without limit (${refused} refused of 102)`);
});

await check('one user\'s conversations are not another\'s', async () => {
  const browser = (await fetch(`${ORIGIN}/`)).headers.getSetCookie().map((cookie) => cookie.split(';')[0]).join('; ');
  const mine = await cdp.send('Network.getCookies', { urls: [ORIGIN] });
  const cookie = mine.cookies.map((one) => `${one.name}=${one.value}`).join('; ');
  const list = await (await fetch(`${ORIGIN}/api/sessions`, { headers: { cookie } })).json();
  assert(list.length >= 1, 'the browser\'s user has no conversation');
  const stranger = await (await fetch(`${ORIGIN}/api/sessions`, { headers: { cookie: browser } })).json();
  assert(stranger.length === 0, 'a new user sees conversations');
  const read = await fetch(`${ORIGIN}/api/sessions/${list[0].id}`, { headers: { cookie: browser } });
  assert(read.status === 404, `a stranger read a conversation (${read.status})`);
  const turn = await fetch(`${ORIGIN}/api/chat`, { method: 'POST', headers: { cookie: browser, 'content-type': 'application/json' }, body: JSON.stringify({ session_id: list[0].id, text: 'hi', attachments: [] }) });
  assert(turn.status === 404, `a stranger ran a turn in a conversation (${turn.status})`);
});

await check('the browser saw no error, made no request off the page, and its policy is in force', async () => {
  // (The failed click is a 409 of the app's own, which the browser logs as a failed load: it is what that check made happen.)
  const errors = cdp.errors().filter((error) => !/409 \(Conflict\).*\/api\/operations\/[^/]+\/execute/.test(error));
  assert(errors.length === 0, `errors in the console: ${errors.join(' / ')}`);
  const off = cdp.requests.map((request) => request.url).filter((url) => !url.startsWith(ORIGIN) && !url.startsWith('data:') && !url.startsWith('blob:'));
  assert(off.length === 0, `requests off the page: ${off.join(', ')}`);
  // The policy is in force (else the checks above say nothing): an inline style attribute is refused. (The browser
  // logs the refusal, so this comes after the look at the console.)
  const refused = await evaluate(cdp, `(() => {
    const probe = document.createElement('div');
    document.body.append(probe);
    probe.innerHTML = '<i style="color: rgb(255, 0, 0)">x</i>';
    const color = getComputedStyle(probe.firstChild).color;
    probe.remove();
    return color !== 'rgb(255, 0, 0)';
  })()`);
  assert(refused, 'the page\'s policy does not refuse an inline style: the check proves nothing');
});

writeFileSync(join(OUT, 'results.json'), JSON.stringify(results, null, 1));
writeFileSync(join(OUT, 'model-requests.json'), JSON.stringify(router.requests.map((request) => request.messages), null, 1));
save(OUT, 'console.json', cdp.logs);
cdp.close();
app.kill('SIGTERM');
chatServer.kill('SIGTERM');
await router.close();
stopAll();
const failed = results.filter((result) => !result.ok);
console.log(failed.length ? `FAILED ${failed.length} of ${results.length}` : `all ${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
