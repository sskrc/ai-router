// node examples/check.mjs [label]
// The embedding example (plain-html/) run in a real browser: the package is
// built, the example is built on it with a bundler's smallest configuration,
// and headless Chrome opens the page. What it holds:
//
//   - `<ai-chat>` registers from one import and one tag, and draws the chat;
//   - a message is sent, the answer streams in (it grows before it is whole),
//     and an approval card for the app's own tool appears, is approved, and
//     the follow-up answer arrives;
//   - the page gives the chat none of the app's pieces (chatHost.ts): the
//     files of the app's an answer points at are names, with nothing to click,
//     nothing is offered to be saved into the app, no job is drawn, and a
//     score a call made opens in the chat's own viewer, which draws it under
//     the page's policy;
//   - "What it can do" is made of what the transport says the server offers and
//     the page's own tool, tells what is down, and uses no other app's words;
//   - the page sets no inline script or style, and the chat makes no request
//     the page's own policy (`style-src 'self'`) refuses, and none off the page;
//   - the attributes (`locale`, `theme`) and properties (`colors`, `host`,
//     `transport`) take effect, two elements are independent, and an element
//     that leaves the page takes its chat, its dialogs and its keyboard
//     listeners with it (counted by the browser, not by the element).
//
// Needs Node 22 and google-chrome. It runs the browser helper of the checks
// (apps/e2e-kit/chrome.mjs of the chat's tree, a copy of AI-Router's:
// chat-product-split-2026-11-07.md P4). Exit 1 on a
// failure. Output goes to examples/out/<label>/ (git ignored).
import { spawnSync } from 'node:child_process';
import { createServer } from 'node:http';
import { readFileSync, rmSync, statSync } from 'node:fs';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';
import { evaluate, launch, mkdirSync, save, shot, sleep, waitFor, writeFileSync } from '../../e2e-kit/chrome.mjs';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const PACKAGE = join(HERE, '..');
const [, , label = 'example'] = process.argv;
const OUT = join(HERE, 'out', label);
rmSync(OUT, { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });
const SITE = join(OUT, 'site');

// --- build: the package, then the example on it ----------------------------

const vite = join(PACKAGE, 'node_modules', '.bin', 'vite');
const build = (args, cwd) => {
  const run = spawnSync(vite, ['build', '--configLoader', 'runner', '--logLevel', 'error', ...args], { cwd, stdio: 'inherit' });
  if (run.status !== 0) throw new Error(`vite build ${args.join(' ')} failed`);
};
build([], PACKAGE);
build(['--config', join(HERE, 'plain-html', 'vite.config.js'), '--outDir', SITE], PACKAGE);

// --- serve the built example ----------------------------------------------

const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.json': 'application/json' };
const server = createServer((req, res) => {
  const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)).replace(/^(\.\.[/\\])+/, '');
  const file = join(SITE, path.endsWith('/') ? `${path}index.html` : path);
  try {
    if (!statSync(file).isFile()) throw new Error('not a file');
    res.writeHead(200, { 'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream', 'Cache-Control': 'no-store' });
    res.end(readFileSync(file));
  } catch {
    res.writeHead(404);
    res.end();
  }
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const ORIGIN = `http://127.0.0.1:${server.address().port}`;

// --- the checks -----------------------------------------------------------

const cdp = await launch({ dir: OUT, width: 1100, height: 900 });
const results = [];
const check = async (name, fn) => {
  const started = Date.now();
  try {
    await fn();
    results.push({ name, ok: true });
    console.log(`ok   ${name} (${Date.now() - started} ms)`);
  } catch (error) {
    results.push({ name, ok: false, error: String(error?.message ?? error) });
    console.log(`FAIL ${name}: ${error?.message ?? error}`);
  }
};
const assert = (condition, message) => {
  if (!condition) throw new Error(message);
};
const text = (selector = 'ai-chat') => evaluate(cdp, `(document.querySelector(${JSON.stringify(selector)})?.innerText || '').replace(/\\s+/g, ' ').trim()`);
const type = async (selector, value) => {
  await evaluate(cdp, `document.querySelector(${JSON.stringify(selector)}).focus()`);
  await cdp.send('Input.insertText', { text: value });
};
const send = async (message) => {
  await type('ai-chat textarea', message);
  await waitFor(cdp, `!document.querySelector('ai-chat .chat-send-button').disabled`, 5000);
  await evaluate(cdp, `document.querySelector('ai-chat .chat-send-button').click()`);
};
const buttonByText = (value) => `[...document.querySelectorAll('ai-chat button')].find((b) => b.textContent.trim() === ${JSON.stringify(value)})`;
/** The number of listeners of `type` on the window, as the browser holds them. */
const listenersOnWindow = async (type) => {
  const { result } = await cdp.send('Runtime.evaluate', { expression: 'window' });
  const { listeners } = await cdp.send('DOMDebugger.getEventListeners', { objectId: result.objectId });
  return listeners.filter((listener) => listener.type === type).length;
};

await cdp.send('Page.navigate', { url: `${ORIGIN}/index.html` });

await check('one import and one tag: the element is registered and draws the chat', async () => {
  await waitFor(cdp, `!!document.querySelector('ai-chat textarea')`, 15000);
  assert(await evaluate(cdp, `!!customElements.get('ai-chat')`), 'ai-chat is not registered');
  assert(await evaluate(cdp, `document.querySelector('ai-chat').shadowRoot === null`), 'the chat is in a shadow root');
  assert((await evaluate(cdp, `document.querySelector('ai-chat textarea').placeholder`)) === 'Ask anything', 'the composer is not in English');
  // The element fills the box the page gave it.
  const box = await evaluate(cdp, `(() => { const r = document.querySelector('ai-chat').getBoundingClientRect(); return { w: r.width, h: r.height }; })()`);
  assert(box.w > 600 && box.h > 400, `the element is ${box.w} x ${box.h}`);
  await shot(cdp, 'drawn');
});

await check('a message goes out and the answer streams in', async () => {
  await send('hello');
  await waitFor(cdp, `document.querySelector('ai-chat .chat-send-button.is-stop') !== null`, 5000);
  // The answer is read while it comes: it must grow, not appear whole.
  const lengths = new Set();
  const until = Date.now() + 8000;
  while (Date.now() < until && !(await text()).includes('a few words at a time.')) {
    lengths.add((await text()).length);
    await sleep(15);
  }
  await waitFor(cdp, `document.querySelector('ai-chat')?.innerText.includes('You said: hello')`, 8000);
  assert(lengths.size >= 3, `the answer did not stream (${lengths.size} states seen)`);
  await waitFor(cdp, `document.querySelector('ai-chat .chat-send-button.is-stop') === null`, 8000);
  await shot(cdp, 'answered');
});

await check('a card for the app\'s own tool appears, is approved, and the turn goes on', async () => {
  await send('please save the note');
  await waitFor(cdp, `document.querySelector('ai-chat')?.innerText.includes('Save the note "Shopping" with 3 lines')`, 8000);
  assert((await text()).includes('milk'), 'the card does not show the preview body');
  await shot(cdp, 'card');
  const approve = await evaluate(cdp, `[...document.querySelectorAll('ai-chat button')].map((b) => b.textContent.trim()).filter(Boolean).join(' | ')`);
  const name = ['Run', 'Approve', 'Allow', 'Execute'].find((label) => approve.split(' | ').includes(label));
  assert(name, `no button to approve the card among: ${approve}`);
  await evaluate(cdp, `${buttonByText(name)}.click()`);
  await waitFor(cdp, `document.querySelector('ai-chat')?.innerText.includes('Done: the note is saved.')`, 8000);
  await shot(cdp, 'approved');
});

await check('a page that gives none of the app\'s pieces: its files are names, nothing needs a piece, and a score is drawn by the chat', async () => {
  await send('show me the files');
  await waitFor(cdp, `document.querySelector('ai-chat')?.innerText.includes('beach.jpg')`, 8000);
  await waitFor(cdp, `document.querySelector('ai-chat .chat-send-button.is-stop') === null`, 8000);
  const shown = await text();
  assert(shown.includes('Shopping.txt') && shown.includes('Notes'), `the app's files are not named with their place: ${shown.slice(-300)}`);
  const offered = await evaluate(cdp, `[...document.querySelectorAll('ai-chat button')].map((b) => [b.textContent.trim(), b.getAttribute('aria-label') || ''])`);
  const named = (pattern) => offered.filter(([words, label]) => pattern.test(words) || pattern.test(label));
  assert(named(/Shopping\.txt|beach\.jpg/).length === 0, `a file of the app's opens something: ${JSON.stringify(named(/Shopping|beach/))}`);
  assert(named(/^Save "/).length === 0, `saving into the app is offered: ${JSON.stringify(named(/^Save /))}`);
  assert(named(/^Open in the app$/).length === 0, 'a button shows a file in the app');
  assert(!shown.includes('clip.mp4'), 'a job is drawn in a page that follows none');
  await shot(cdp, 'files');
  const score = named(/^Score$/);
  assert(score.length === 1, `no button opens the score: ${JSON.stringify(offered)}`);
  await evaluate(cdp, `[...document.querySelectorAll('ai-chat button')].find((b) => b.textContent.trim() === 'Score').click()`);
  assert(await waitFor(cdp, `document.querySelectorAll('[role="dialog"] svg .abcjs-note').length > 20`, 10000), 'the score was not drawn');
  // Nothing the drawing measured with stays on the page.
  assert((await evaluate(cdp, `[...document.body.children].filter((child) => child.localName === 'svg').length`)) === 0, 'an svg was left on <body>');
  await shot(cdp, 'score');
  await evaluate(cdp, `document.querySelector('[role="dialog"] button[aria-label="Close"]').click()`);
  assert(await waitFor(cdp, `document.querySelector('[role="dialog"]') === null`, 5000), 'the score did not close');
});

await check('"What it can do" is what the server says and the app\'s tools, and says nothing of another app', async () => {
  const button = `document.querySelector('ai-chat button[aria-label="What it can do"]')`;
  await evaluate(cdp, `${button}.click()`);
  await waitFor(cdp, `document.querySelector('ai-chat')?.innerText.includes('Web search')`, 5000);
  const shown = await text();
  // The tools the server named, by the chat's own words; the app's tool by the app's.
  for (const told of ['Web search', 'Transcribe', 'Update the task list', 'Save a note', 'Saves a note in the notes app', 'Scripted model (reads images)']) {
    assert(shown.includes(told), `"${told}" is not in what it can do: ${shown.slice(-600)}`);
  }
  // What is down is said so, and a tool the server did not name is not told of.
  assert(shown.includes('Small model (cannot use tools): not answering') && shown.includes('Image generation: not answering'), `what is down is not said: ${shown.slice(-600)}`);
  assert(!shown.includes('Find tools'), 'tool_search is told of');
  assert(!/RAG|folder|storage|Explorer|photo/i.test(shown), `words of another app: ${shown.slice(-600)}`);
  await shot(cdp, 'capabilities');
  // The same panel in Japanese: the chat's sentences, the page's tool in the words it gave for that language.
  await evaluate(cdp, `document.querySelector('ai-chat').setAttribute('locale', 'ja')`);
  await waitFor(cdp, `document.querySelector('ai-chat')?.innerText.includes('メモを保存')`, 5000);
  const japanese = await text();
  for (const told of ['ウェブ検索', '文字起こし', 'あなたが承認したあと、メモのアプリにメモを保存します。', '画像生成: 応答がありません', 'Scripted model (画像を読める)']) {
    assert(japanese.includes(told), `"${told}" is not in what it can do in Japanese: ${japanese.slice(-600)}`);
  }
  assert(!/RAG|フォルダ|ストレージ|エクスプローラ|写真/.test(japanese), `words of another app: ${japanese.slice(-600)}`);
  await shot(cdp, 'capabilities-ja');
  await evaluate(cdp, `document.querySelector('ai-chat').setAttribute('locale', 'en')`);
  await waitFor(cdp, `document.querySelector('ai-chat textarea').placeholder === 'Ask anything'`, 5000);
  await evaluate(cdp, `${button}.click()`);
  assert(await waitFor(cdp, `!document.querySelector('ai-chat')?.innerText.includes('Scripted model (reads images)')`, 5000), 'the panel did not close');
});

await check('the page set no inline script or style, and nothing was refused or went off the page', async () => {
  const inline = await evaluate(cdp, `({ scripts: document.querySelectorAll('script:not([src])').length, styles: document.querySelectorAll('style').length, styleAttributes: document.querySelectorAll('[style]').length })`);
  assert(inline.scripts === 0, `${inline.scripts} inline scripts`);
  assert(inline.styles === 0, `${inline.styles} <style> elements`);
  const errors = cdp.errors();
  assert(errors.length === 0, `errors in the console: ${errors.join(' / ')}`);
  const off = cdp.requests.map((request) => request.url).filter((url) => !url.startsWith(ORIGIN) && !url.startsWith('data:') && !url.startsWith('blob:'));
  assert(off.length === 0, `requests off the page: ${off.join(', ')}`);
  // The policy is in force (else the checks above say nothing): an inline style attribute is refused.
  const refused = await evaluate(cdp, `(() => {
    const probe = document.createElement('div');
    document.body.append(probe);
    probe.innerHTML = '<i id="probe" style="color: rgb(255, 0, 0)">x</i>';
    const color = getComputedStyle(probe.firstChild).color;
    probe.remove();
    return color !== 'rgb(255, 0, 0)';
  })()`);
  assert(refused, 'the page\'s policy does not refuse an inline style: the check proves nothing');
});

await check('locale and theme are attributes, and the words are the element\'s own', async () => {
  await evaluate(cdp, `document.querySelector('ai-chat').setAttribute('locale', 'ja')`);
  await waitFor(cdp, `document.querySelector('ai-chat textarea').placeholder !== 'Ask anything'`, 5000);
  assert(!(await evaluate(cdp, `document.querySelector('ai-chat textarea').placeholder`)).match(/[A-Za-z]{4}/), 'the composer is not in Japanese');
  await evaluate(cdp, `document.querySelector('ai-chat').setAttribute('theme', 'light')`);
  const light = await evaluate(cdp, `getComputedStyle(document.querySelector('ai-chat')).getPropertyValue('--bg-color').trim()`);
  assert(light === '#eef1f7', `--bg-color is ${light} in the light theme`);
  await shot(cdp, 'ja-light');
  await evaluate(cdp, `document.querySelector('ai-chat').setAttribute('locale', 'en'); document.querySelector('ai-chat').setAttribute('theme', 'dark')`);
  await waitFor(cdp, `document.querySelector('ai-chat textarea').placeholder === 'Ask anything'`, 5000);
});

await check('colors is a property, and a name that is not --chat-* is refused', async () => {
  await evaluate(cdp, `document.querySelector('ai-chat').colors = { '--chat-border-color': 'rgb(255, 0, 0)', '--page-color': 'rgb(0, 255, 0)' }`);
  const seen = await evaluate(cdp, `(() => { const s = getComputedStyle(document.querySelector('ai-chat')); return [s.getPropertyValue('--chat-border-color').trim(), s.getPropertyValue('--page-color').trim()]; })()`);
  assert(seen[0] === 'rgb(255, 0, 0)' && seen[1] === '', `colors came out as ${JSON.stringify(seen)}`);
  await evaluate(cdp, `document.querySelector('ai-chat').colors = undefined`);
});

await check('two elements are independent, and one leaving takes only its own', async () => {
  const keydown = await listenersOnWindow('keydown');
  await evaluate(cdp, `(() => {
    const second = document.createElement('ai-chat');
    second.id = 'second';
    second.setAttribute('locale', 'ja');
    second.transport = window.scriptedTransport();
    document.body.append(second);
  })()`);
  await waitFor(cdp, `!!document.querySelector('#second textarea')`, 10000);
  assert((await evaluate(cdp, `document.querySelector('#second textarea').placeholder`)) !== 'Ask anything', 'the second element is not in Japanese');
  assert((await evaluate(cdp, `document.querySelector('#chat textarea').placeholder`)) === 'Ask anything', 'the first element changed');
  assert((await listenersOnWindow('keydown')) > keydown, 'the second element added no keyboard listener');
  await evaluate(cdp, `document.querySelector('#second').remove()`);
  await sleep(200);
  assert((await listenersOnWindow('keydown')) === keydown, 'the keyboard listeners of the removed element are still on the window');
  assert(await evaluate(cdp, `!!document.querySelector('#chat textarea')`), 'the first element lost its chat');
});

await check('an element that leaves the page leaves nothing, and put back it draws again', async () => {
  const before = await evaluate(cdp, `document.body.children.length`);
  const keydown = await listenersOnWindow('keydown');
  await evaluate(cdp, `window.__chat = document.querySelector('#chat'); window.__chat.remove()`);
  await sleep(200);
  assert((await listenersOnWindow('keydown')) < keydown, 'the keyboard listeners stayed');
  assert((await evaluate(cdp, `window.__chat.childElementCount`)) === 0, 'the chat stayed in the element');
  assert((await evaluate(cdp, `document.body.children.length`)) <= before - 1, 'something it put on <body> stayed');
  await evaluate(cdp, `document.body.append(window.__chat)`);
  await waitFor(cdp, `!!document.querySelector('#chat textarea')`, 10000);
});

writeFileSync(join(OUT, 'results.json'), JSON.stringify(results, null, 1));
save(OUT, 'console.json', cdp.logs);
cdp.close();
server.close();
const failed = results.filter((result) => !result.ok);
console.log(failed.length ? `FAILED ${failed.length} of ${results.length}` : `all ${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
