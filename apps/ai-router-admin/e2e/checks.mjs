// The admin screen against a real AI-Router. See README.md.
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { byLabel, byText, click, evaluate, launch, shot, sleep, stepper, text, waitFor } from '../../e2e-kit/chrome.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const dist = resolve(here, '../dist');
const binary = resolve(process.argv[2] ?? '../backend-rs/target/debug/ai_router');
const out = resolve(process.argv[3] ?? join(here, 'out'));
mkdirSync(out, { recursive: true });

const freePort = () => new Promise((done) => { const s = createServer(); s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => done(port)); }); });

// A stand-in Ollama, so one row of the table is up.
const ollama = createServer((request, response) => {
  response.setHeader('content-type', 'application/json');
  response.end(request.url?.startsWith('/api/version') ? '{"version":"0.12.0"}' : request.url?.startsWith('/api/ps') ? '{"models":[]}' : '{}');
});
await new Promise((done) => ollama.listen(0, '127.0.0.1', done));
const ollamaPort = ollama.address().port;

// A stand-in llama-server in router mode, for the screen's "fetch the models" and "unload": OpenAI-compatible, asks
// for a key, lists each model with its state (at /v1/models and, as the router's own commands are, at /models), and lets
// one go on POST /models/unload. What the screen asks of it goes through the real router.
const stubKey = 'test-key';
let stubModels = [{ id: 'qwen3-8b', value: 'loaded' }, { id: 'gemma-4-e4b', value: 'unloaded' }, { id: 'llama-3.2-1b', value: 'unloaded' }];
const stubUnloads = [];
const stubAsked = [];
const strata = createServer((request, response) => {
  let body = '';
  request.on('data', (chunk) => { body += chunk; });
  request.on('end', () => {
    response.setHeader('content-type', 'application/json');
    const path = (request.url ?? '').replace(/^\/v1(?=\/)/, '');
    stubAsked.push(`${request.method} ${path} ${request.headers.authorization ? 'with-key' : 'no-key'}`);
    if (request.headers.authorization !== `Bearer ${stubKey}`) { response.statusCode = 401; response.end('{"error":{"message":"invalid api key"}}'); return; }
    if (request.method === 'GET' && path === '/models') {
      response.end(JSON.stringify({ object: 'list', data: stubModels.map((model) => ({ id: model.id, object: 'model', status: { value: model.value } })) }));
    } else if (request.method === 'POST' && path === '/models/unload') {
      const { model } = JSON.parse(body || '{}');
      stubUnloads.push(model);
      stubModels = stubModels.map((one) => (one.id === model ? { ...one, value: 'unloaded' } : one));
      response.end('{"success":true}');
    } else {
      response.statusCode = 404; response.end('{}');
    }
  });
});
await new Promise((done) => strata.listen(0, '127.0.0.1', done));
const strataPort = strata.address().port;

const root = mkdtempSync(join(tmpdir(), 'aradmin-e2e-'));
const port = await freePort();
const base = `http://127.0.0.1:${port}`;
const config = join(root, 'router.toml');
writeFileSync(config, `listen = "127.0.0.1:${port}"\ndata_dir = "${root}/data"\nadmin_ui_dir = "${dist}"\n`);
const cli = (args, input) => execFileSync(binary, ['--config', config, ...args], { input, encoding: 'utf8', stdio: ['pipe', 'pipe', 'pipe'] });
writeFileSync(join(root, 'table.json'), JSON.stringify([
  { service: 'ollama', url: `http://127.0.0.1:${ollamaPort}`, model: 'gemma4:e4b', id: 'gemma-local', group: 'gpu1', label: 'Gemma 4 (local)' },
  { service: 'openai', url: 'https://api.openai.example.com/v1', model: 'gpt-demo', id: 'openai-demo', group: 'cloud', api_key: 'sk-DEMO-SECRET-KEY-123' },
  { service: 'yomitoku', url: 'http://127.0.0.1:1', id: 'ocr-local', group: 'gpu1' },
]));
cli(['endpoints', 'import', join(root, 'table.json')]);
const adminToken = cli(['token', 'create', '--name', 'admin', '--policy', '-'], '{"admin": true, "models": ["*"], "services": ["llm"]}').trim();
const appToken = cli(['token', 'create', '--name', 'plain-app', '--policy', '-'], '{"models": ["*"], "services": ["llm"]}').trim();

const server = spawn(binary, ['--config', config, 'serve'], { stdio: ['ignore', 'ignore', 'pipe'] });
let serverLog = '';
server.stderr.on('data', (chunk) => { serverLog += chunk; });
const stop = () => { server.kill('SIGTERM'); ollama.close(); strata.close(); rmSync(root, { recursive: true, force: true }); };
process.on('exit', () => { server.kill('SIGKILL'); rmSync(root, { recursive: true, force: true }); });
for (let tries = 0; tries < 100; tries++) { try { if ((await fetch(`${base}/healthz`)).ok) break; } catch { /* not up yet */ } await sleep(100); }
await sleep(1500); // the first liveness round

const api = async (method, path, token, body) => {
  const response = await fetch(base + path, { method, headers: { authorization: `Bearer ${token}`, ...(body ? { 'content-type': 'application/json' } : {}) }, body: body ? JSON.stringify(body) : undefined });
  return { status: response.status, body: await response.json().catch(() => null) };
};
const storedKey = (id) => execFileSync('python3', ['-I', '-c', `import sqlite3,json,sys; r=sqlite3.connect(sys.argv[1]).execute("select body from endpoints where id=?",(sys.argv[2],)).fetchone(); print(json.loads(r[0]).get("api_key",""))`, join(root, 'data/router.db'), id], { encoding: 'utf8' }).trim();

const cdp = await launch({ dir: out, width: 1280, height: 900 });
const results = {};
const stepped = stepper(cdp, results);
// What a step answers is held to what it should: `want` is the expected value of each field it returns.
const step = (name, want, fn) => stepped(name, async () => {
  const got = await fn();
  const wrong = Object.entries(want).filter(([field, value]) => JSON.stringify(got[field]) !== JSON.stringify(value));
  if (wrong.length) throw new Error(wrong.map(([field, value]) => `${field}: wanted ${JSON.stringify(value)}, got ${JSON.stringify(got[field])}`).join('; '));
  return got;
});
// A refusal the steps ask for is a failed request the browser logs; it is not a fault of the page.
const refusals = /status of (400|401|403|409|502) \(/;
const go = (hash) => evaluate(cdp, `location.hash = ${JSON.stringify(hash)}`);
const type = async (selector, value) => {
  await evaluate(cdp, `(() => { const el = document.querySelector(${JSON.stringify(selector)}); el.focus(); const set = Object.getOwnPropertyDescriptor(el.constructor.prototype, 'value').set; set.call(el, ${JSON.stringify(value)}); el.dispatchEvent(new Event('input', { bubbles: true })); })()`);
};
const clickText = (label, selector = 'button') => click(cdp, byText(label, selector));
const here_ = (needle) => waitFor(cdp, `document.body.innerText.includes(${JSON.stringify(needle)})`, 8000);
// The servers of the backends screen are cards named `ai-server-N-name` (their models are `ai-server-N-mM-name`).
const serverCards = `[...document.querySelectorAll('section[aria-labelledby]')].filter((x) => /^ai-server-\\d+-name$/.test(x.getAttribute('aria-labelledby')))`;
const serverCount = () => evaluate(cdp, `${serverCards}.length`);
// Opens the card of the server at `host` (if it is closed) and answers its number N, for the `#ai-server-N-...` fields.
const openServer = (host) => evaluate(cdp, `(() => { const card = ${serverCards}.find((x) => document.getElementById(x.getAttribute('aria-labelledby')).textContent === ${JSON.stringify(host)}); if (!card) throw new Error('no server card for ' + ${JSON.stringify(host)} + ' among ' + ${serverCards}.map((x) => document.getElementById(x.getAttribute('aria-labelledby')).textContent).join(' | ')); const button = card.querySelector('button[aria-controls]'); if (button.getAttribute('aria-expanded') !== 'true') button.click(); return Number(/\\d+/.exec(card.getAttribute('aria-labelledby'))[0]); })()`);
// Several server cards stay open at once: what is pressed or checked is looked for inside the one card (`at`), or in a dialog (no `at`).
const inCard = (at) => (at === undefined ? 'document' : `document.querySelector('#ai-server-${at}-body')`);
const pressIn = (at, label) => click(cdp, `[...${inCard(at)}.querySelectorAll('button')].find((b) => b.textContent.trim() === ${JSON.stringify(label)} && b.offsetParent !== null)`);
const checkModel = (name, on, at) => evaluate(cdp, `(() => { const label = [...${inCard(at)}.querySelectorAll('ul[aria-label] label')].find((l) => l.innerText.trim() === ${JSON.stringify(name)}); const box = label.querySelector('input'); if (box.checked !== ${on}) box.click(); return box.checked; })()`);
const saveEnabled = () => waitFor(cdp, `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === '保存する' && b.offsetParent !== null && !b.disabled)`, 8000);
// The theme the page paints now; the button flips it, as a person would.
const theme = async (name) => {
  if ((await evaluate(cdp, `document.documentElement.dataset.theme`)) !== name) await click(cdp, byLabel(name === 'dark' ? '暗い表示にする' : '明るい表示にする'));
  await sleep(150);
};

try {
  await cdp.send('Page.navigate', { url: `${base}/ui/` });

  await step('sign in refuses a wrong token and a token without admin rights', { wrong: true, plain: true, stillSignedOut: true }, async () => {
    await waitFor(cdp, `!!document.querySelector('#admin-token')`);
    await shot(cdp, 'signin-light');
    await type('#admin-token', 'air_wrong');
    await clickText('サインイン');
    const wrong = await here_('トークンが違うか');
    await type('#admin-token', appToken);
    await clickText('サインイン');
    const plain = await here_('管理の権限がありません');
    return { wrong, plain, stillSignedOut: await evaluate(cdp, `!!document.querySelector('#admin-token') && sessionStorage.getItem('ai-router-admin-token') === null`) };
  });

  await step('the admin token signs in, the dashboard opens first, and the tokens screen lists the tokens', { opensOnDashboard: true, listed: true, kept: true, notInLocalStorage: true }, async () => {
    await type('#admin-token', adminToken);
    await clickText('サインイン');
    const opensOnDashboard = await waitFor(cdp, `!!document.querySelector('#dashboard-title')`, 8000);
    await go('#/tokens');
    const listed = await here_('plain-app');
    await shot(cdp, 'tokens-light');
    return { opensOnDashboard, listed, kept: await evaluate(cdp, `sessionStorage.getItem('ai-router-admin-token') === ${JSON.stringify(adminToken)}`), notInLocalStorage: await evaluate(cdp, `!JSON.stringify(localStorage).includes('air_')`) };
  });

  let secret = '';
  await step('a token is made with a policy and its secret is shown once', { shown: true, prefix: 'air_', works: 200, listed: true, secretLeftOnPage: false }, async () => {
    await clickText('トークンを作る');
    await waitFor(cdp, `!!document.querySelector('#token-name')`);
    await type('#token-name', 'rag-system');
    await evaluate(cdp, `[...document.querySelectorAll('label')].find((l) => l.textContent.trim() === 'チャット (LLM)').querySelector('input').click()`);
    await type('textarea[id$="-models"]', '*');
    await shot(cdp, 'token-new-dialog-light');
    await clickText('作る');
    const shown = await waitFor(cdp, `!!document.querySelector('input[aria-label="新しいトークン"]')`);
    secret = await evaluate(cdp, `document.querySelector('input[aria-label="新しいトークン"]').value`);
    await shot(cdp, 'token-secret-light');
    const works = (await api('GET', '/v1/capabilities', secret)).status;
    await clickText('控えました');
    const listed = await here_('rag-system');
    const secretLeftOnPage = await evaluate(cdp, `document.documentElement.outerHTML.includes(${JSON.stringify(secret)}) || JSON.stringify([sessionStorage, localStorage]).includes(${JSON.stringify(secret)})`);
    return { shown, prefix: secret.slice(0, 4), works, listed, secretLeftOnPage };
  });

  await step('a policy that cannot be used says why, a field that is not a number is marked, and nothing is made', { reasons: true, marked: true, dialogClosed: true, made: false }, async () => {
    await clickText('トークンを作る');
    await waitFor(cdp, `!!document.querySelector('#token-name')`);
    await type('#token-name', 'broken');
    await type('input[id$="-ratePerMinute"]', '0');
    await clickText('作る');
    const reasons = await here_('rate_per_minute');
    await shot(cdp, 'token-error-light');
    await type('input[id$="-ratePerMinute"]', 'abc');
    await clickText('作る');
    const marked = await here_('0 以上の整数');
    await clickText('キャンセル');
    const made = (await api('GET', '/admin/tokens', adminToken)).body.tokens.some((token) => token.name === 'broken');
    return { reasons, marked, dialogClosed: await waitFor(cdp, `!document.querySelector('[role=dialog]')`), made };
  });

  await step('a live token has its policy changed, and its next request sees it', { externalNow: true, chip: true }, async () => {
    await click(cdp, byLabel('rag-system の利用ルールを編集する'));
    await waitFor(cdp, `!!document.querySelector('[role=dialog]')`);
    await evaluate(cdp, `[...document.querySelectorAll('label')].find((l) => l.textContent.includes('OpenAI・Anthropic')).querySelector('input').click()`);
    await clickText('利用ルールを保存する');
    await waitFor(cdp, `!document.querySelector('[role=dialog]')`);
    const chip = await here_('外部サービスも使える');
    const caps = (await api('GET', '/v1/capabilities', secret)).body;
    return { externalNow: caps.token.external_providers, chip };
  });

  await step('a token is revoked after asking, and stops working', { marked: true, status: 401 }, async () => {
    await click(cdp, byLabel('rag-system を取り消す'));
    await waitFor(cdp, `!!document.querySelector('[role=alertdialog]')`);
    await shot(cdp, 'token-revoke-light');
    await clickText('取り消す');
    const marked = await here_('に取り消し');
    return { marked, status: (await api('GET', '/v1/capabilities', secret)).status };
  });

  await step('the admin cannot revoke the token it is using', { said: true, stillIn: true }, async () => {
    await click(cdp, byLabel('admin を取り消す'));
    await waitFor(cdp, `!!document.querySelector('[role=alertdialog]')`);
    await clickText('取り消す');
    const said = await here_('いま使っているトークンは');
    await clickText('キャンセル');
    return { said, stillIn: (await api('GET', '/admin/tokens', adminToken)).status === 200 };
  });

  await step('the backends are servers: each card has its state and place, a chat server says how many models it has, and no key is shown', { rows: true, online: true, offline: true, count: true, place: true, keyOnPage: false, keyInResponses: false }, async () => {
    await go('#/endpoints');
    const rows = await here_(`127.0.0.1:${ollamaPort}`);
    await waitFor(cdp, `document.body.innerText.includes('稼働中')`, 5000);
    await shot(cdp, 'endpoints-light');
    const body = await text(cdp);
    const html = await evaluate(cdp, `document.documentElement.outerHTML`);
    return { rows, online: body.includes('稼働中'), offline: body.includes('応答なし'), count: body.includes('1 モデル'), place: body.includes('外部サービス') && body.includes('この機械'), keyOnPage: html.includes('sk-DEMO'), keyInResponses: JSON.stringify((await api('GET', '/admin/endpoints', adminToken)).body).includes('sk-DEMO') };
  });

  await step('a server saved as shown keeps its key; a key typed over replaces it; a key emptied removes it; a model of the server is edited on its own row', { placeholder: '設定済み (空欄のままなら変更しない)', dirty: true, saved: true, keptKey: 'sk-DEMO-SECRET-KEY-123', labelNow: 'Gemma 4 (edited)', replacedKey: 'sk-NEW-KEY-456', removedKey: '' }, async () => {
    const cloud = await openServer('api.openai.example.com');
    await waitFor(cdp, `!!document.querySelector('#ai-server-${cloud}-key')`);
    await shot(cdp, 'endpoints-server-open-light');
    const placeholder = await evaluate(cdp, `document.querySelector('#ai-server-${cloud}-key').placeholder`);
    // The label of the first server's model changes; the second goes back as it was shown.
    const local = await openServer(`127.0.0.1:${ollamaPort}`);
    await waitFor(cdp, `!!document.querySelector('#ai-server-${local}-key')`);
    await evaluate(cdp, `document.querySelector('#ai-server-${local}-m0-name').closest('section').querySelector('button[aria-controls]').click()`);
    await waitFor(cdp, `!!document.querySelector('#ai-server-${local}-m0-label')`);
    await type(`#ai-server-${local}-m0-label`, 'Gemma 4 (edited)');
    const dirty = await here_('保存していない変更があります');
    await clickText('保存する');
    const saved = await here_('保存しました');
    const keptKey = storedKey('openai-demo');
    const labelNow = (await api('GET', '/admin/endpoints', adminToken)).body.rows[0].label;
    await type(`#ai-server-${cloud}-key`, 'sk-NEW-KEY-456');
    await clickText('保存する');
    await waitFor(cdp, `document.querySelector('#ai-server-${cloud}-key')?.placeholder.startsWith('設定済み')`);
    const replacedKey = storedKey('openai-demo');
    // Typed and emptied again: the field is left out of the row, which removes the key.
    await type(`#ai-server-${cloud}-key`, 'x');
    await type(`#ai-server-${cloud}-key`, '');
    await clickText('保存する');
    await waitFor(cdp, `!document.querySelector('#ai-server-${cloud}-key')?.placeholder.startsWith('設定済み')`);
    return { placeholder, dirty, saved, keptKey, labelNow, replacedKey, removedKey: storedKey('openai-demo') };
  });

  await step('a server is added from the kinds filed by purpose and saved; a list the router refuses is said and kept as typed', { purposes: 7, cards: 16, added: 4, refused: true, kept: true }, async () => {
    // The save the step before ended with may still be out: the button is disabled until it answers.
    await waitFor(cdp, `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'サーバーを追加' && !b.disabled)`);
    await clickText('サーバーを追加');
    await waitFor(cdp, `!!document.querySelector('[role=dialog] button[aria-pressed]')`);
    await shot(cdp, 'kind-picker-light');
    const purposes = await evaluate(cdp, `document.querySelectorAll('[role=dialog] h3').length`);
    const cards = await evaluate(cdp, `document.querySelectorAll('[role=dialog] button[aria-pressed]').length`);
    await click(cdp, `[...document.querySelectorAll('[role=dialog] button[aria-pressed]')].find((o) => o.innerText.includes('Whisper'))`);
    await waitFor(cdp, `${serverCards}.length === 4`);
    await clickText('保存する');
    await here_('保存しました (サーバー 4 台');
    const added = (await api('GET', '/admin/endpoints', adminToken)).body.rows.length;
    // The URL of the first server is emptied: the router will not take the table.
    await type('#ai-server-0-url', '');
    await clickText('保存する');
    const refused = await here_('このバックエンドの一覧は保存できません');
    await shot(cdp, 'endpoints-refused-light');
    const kept = await evaluate(cdp, `document.querySelector('#ai-server-0-url').value === ''`);
    await clickText('元に戻す');
    return { purposes, cards, added, refused, kept };
  });

  await step('edits not saved are kept when the page moves to another screen, and the menu marks them', { kept: 5, marked: true, markedAway: true, reverted: 4 }, async () => {
    await clickText('サーバーを追加');
    await waitFor(cdp, `!!document.querySelector('[role=dialog] button[aria-pressed]')`);
    await click(cdp, `[...document.querySelectorAll('[role=dialog] button[aria-pressed]')].find((o) => o.innerText.includes('Kokoro'))`);
    await waitFor(cdp, `${serverCards}.length === 5`);
    await sleep(300);
    const marked = await evaluate(cdp, `!!document.querySelector('nav [aria-label="保存していない変更があります"]')`);
    await go('#/tokens');
    await sleep(300);
    const markedAway = await evaluate(cdp, `!!document.querySelector('nav [aria-label="保存していない変更があります"]')`);
    await go('#/endpoints');
    await sleep(300);
    const kept = await serverCount();
    await clickText('元に戻す');
    return { kept, marked, markedAway, reverted: await serverCount() };
  });

  await step('bundles: one is made from LLM rows and saved, and a name that is a row is marked', { marked: true, saved: true, stored: [{ id: 'gemma', label: 'Gemma', members: ['gemma-local'] }] }, async () => {
    await go('#/bundles');
    await waitFor(cdp, `document.body.innerText.includes('モデルのまとめを足す')`);
    await clickText('モデルのまとめを足す');
    await type('#bundle-0-id', 'gemma-local');
    const marked = await here_('バックエンドの id と同じ名前です');
    await type('#bundle-0-id', 'gemma');
    await type('#bundle-0-label', 'Gemma');
    await click(cdp, `document.querySelector('#bundle-0-members')`);
    await waitFor(cdp, `!!document.querySelector('[role=option]')`);
    await click(cdp, `[...document.querySelectorAll('[role=option]')].find((o) => o.innerText.includes('Gemma 4'))`);
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await shot(cdp, 'bundles-light');
    await clickText('保存する');
    const saved = await here_('モデルのまとめを保存しました');
    return { marked, saved, stored: (await api('GET', '/admin/bundles', adminToken)).body.bundles };
  });

  const strataUrl = `http://127.0.0.1:${strataPort}/v1`;
  const strataRows = async () => (await api('GET', '/admin/endpoints', adminToken)).body.rows.filter((row) => row.url === strataUrl);
  const strataHost = `127.0.0.1:${strataPort}`;

  await step('a chat server is added by fetching its models: a refused key is explained, the list is checked, and one row per model is made with the common fields', { refused: true, refusedNext: true, count: true, loadedBadge: true, routerNotice: true, routerOn: true, added: true, models: ['gemma-4-e4b', 'qwen3-8b'], routerModes: [true, true], sameGroup: true, keyStored: [stubKey, stubKey], keyShown: false }, async () => {
    await go('#/endpoints');
    await waitFor(cdp, `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'サーバーを追加' && !b.disabled)`);
    await clickText('サーバーを追加');
    await waitFor(cdp, `!!document.querySelector('[role=dialog] button[aria-pressed]')`);
    await click(cdp, `[...document.querySelectorAll('[role=dialog] button[aria-pressed]')].find((o) => o.innerText.includes('OpenAI 互換 API'))`);
    await waitFor(cdp, `!!document.querySelector('#add-server-url')`);
    await type('#add-server-url', strataUrl);
    await clickText('モデルを取得');
    const refused = await here_('サーバーに断られました');
    await shot(cdp, 'add-server-refused-light');
    await type('#add-server-key', stubKey);
    await clickText('モデルを取得');
    await waitFor(cdp, `document.body.innerText.includes('0 件を選択中 (全 3 件)')`, 8000);
    await shot(cdp, 'add-server-list-light');
    const body = await text(cdp, '[role=dialog]');
    const routerOn = await evaluate(cdp, `document.querySelector('#add-server-router-mode').innerText.includes('はい')`);
    await checkModel('qwen3-8b', true);
    await checkModel('gemma-4-e4b', true);
    await waitFor(cdp, `document.body.innerText.includes('2 件を選択中 (全 3 件)')`);
    await clickText('2 件のモデルを追加');
    await waitFor(cdp, `!document.querySelector('[role=dialog]')`);
    const added = await here_('2 モデル');
    await shot(cdp, 'endpoints-added-server-light');
    await saveEnabled();
    await clickText('保存する');
    await waitFor(cdp, `document.body.innerText.includes('保存しました (サーバー')`);
    const rows = await strataRows();
    return {
      refused, refusedNext: stubAsked.some((line) => line === 'GET /models no-key') && stubAsked.some((line) => line === 'GET /models with-key'),
      count: body.includes('0 件を選択中 (全 3 件)'), loadedBadge: body.includes('GPU に載っている'), routerNotice: body.includes('モデル切り替えモードです。アンロードを使えます'), routerOn, added,
      models: rows.map((row) => row.model).sort(), routerModes: rows.map((row) => row.router_mode), sameGroup: new Set(rows.map((row) => row.group)).size === 1,
      keyStored: rows.map((row) => storedKey(row.id)), keyShown: JSON.stringify(rows).includes(stubKey) || (await evaluate(cdp, `document.documentElement.outerHTML.includes(${JSON.stringify(stubKey)})`)),
    };
  });

  await step('an existing server\'s models are fetched again: the one the server no longer lists is marked, a new one is checked in, one is cleared; a key saved does not follow the new row, and a model set that names the cleared one is shown before saving', { marked: true, diff: true, warned: true, saveBlocked: true, savedUnlocked: true, review: true, models: ['phi-4', 'qwen3-8b'], keys: [stubKey, stubKey], bundleLeft: true }, async () => {
    const before = await strataRows();
    const gemmaId = before.find((row) => row.model === 'gemma-4-e4b').id;
    const bundles = (await api('GET', '/admin/bundles', adminToken)).body.bundles;
    const keepBundles = bundles.map((bundle) => ({ id: bundle.id, ...(bundle.label ? { label: bundle.label } : {}), members: bundle.members }));
    await api('PUT', '/admin/bundles', adminToken, { bundles: [...keepBundles, { id: 'gemma-set', members: [gemmaId] }] });
    // The server stops listing gemma and lists a new model that is in memory.
    stubModels = [{ id: 'qwen3-8b', value: 'loaded' }, { id: 'llama-3.2-1b', value: 'unloaded' }, { id: 'phi-4', value: 'loaded' }];
    const at = await openServer(strataHost);
    await pressIn(at, 'モデルを取得し直す');
    await waitFor(cdp, `document.body.innerText.includes('サーバーに見当たりません')`, 8000);
    await shot(cdp, 'server-models-panel-light');
    const marked = (await text(cdp)).includes('サーバーに見当たりません');
    await checkModel('phi-4', true, at);
    await checkModel('gemma-4-e4b', false, at);
    const diff = await here_('追加 1 件・削除 1 件');
    const warned = await here_('チェックを外した 1 件は、反映して保存すると削除されます');
    await pressIn(at, '選んだ内容を反映する');
    await waitFor(cdp, `document.body.innerText.includes('2 モデル') && !document.body.innerText.includes('追加 1 件・削除 1 件')`);
    // The key the router holds is not carried to the row that is new: the form asks for it again before it saves.
    const saveBlocked = await waitFor(cdp, `[...document.querySelectorAll('button')].some((b) => b.textContent.trim() === '保存する' && b.offsetParent !== null && b.disabled) && document.body.innerText.includes('キーを入れ直してください')`, 8000);
    await shot(cdp, 'server-key-needed-light');
    await type(`#ai-server-${at}-key`, stubKey);
    const savedUnlocked = await saveEnabled();
    await clickText('保存する');
    await waitFor(cdp, `!!document.querySelector('[role=alertdialog]')`);
    await shot(cdp, 'removal-review-light');
    const review = (await text(cdp, '[role=alertdialog]')).includes('モデルのまとめ「gemma-set」の振り分け先');
    await clickText('それでも保存する');
    await waitFor(cdp, `document.body.innerText.includes('保存しました (サーバー')`, 8000);
    const rows = await strataRows();
    const bundleLeft = (await text(cdp)).includes('gemma-set');
    await api('PUT', '/admin/bundles', adminToken, { bundles: keepBundles });
    return { marked, diff, warned, saveBlocked, savedUnlocked, review, models: rows.map((row) => row.model).sort(), keys: rows.map((row) => storedKey(row.id)), bundleLeft };
  });

  await step('a model of a router-mode server is unloaded after asking, and the answer is shown as it came', { asked: true, released: true, sent: ['qwen3-8b'], closed: true }, async () => {
    const at = await openServer(strataHost);
    const label = await evaluate(cdp, `document.querySelector('#ai-server-${at}-body').innerText.includes('qwen3-8b')`);
    if (!label) throw new Error('the model row is not shown');
    await click(cdp, byLabel('qwen3-8b をアンロード'));
    await waitFor(cdp, `!!document.querySelector('[role=alertdialog]')`);
    await shot(cdp, 'unload-confirm-light');
    const asked = (await text(cdp, '[role=alertdialog]')).includes('qwen3-8b をアンロードしますか');
    await clickText('アンロードする');
    const released = await here_('下ろしました。');
    await shot(cdp, 'unload-done-light');
    await clickText('閉じる');
    return { asked, released, sent: stubUnloads, closed: await waitFor(cdp, `!document.querySelector('[role=alertdialog]')`) };
  });

  await step('the dashboard says how the whole stands: the backends by purpose with the ones down first, the GPUs, the tokens', { opened: true, health: true, firstHasDown: true, gemma: true, kinds: true, gpu: true, memory: true, tokens: true, updated: true, unknownAddress: true }, async () => {
    await go('#/dashboard');
    const opened = await waitFor(cdp, `!!document.querySelector('#dashboard-title')`, 8000);
    await waitFor(cdp, `document.body.innerText.includes('Gemma 4')`, 8000);
    await sleep(300);
    await shot(cdp, 'dashboard-light');
    const body = await text(cdp);
    const firstHasDown = await evaluate(cdp, `document.querySelector('[id^=dashboard-cat-]').closest('article').innerText.includes('応答なし')`);
    await go('#/arbiter');
    await sleep(200);
    return { opened, health: body.includes('応答していません'), firstHasDown, gemma: body.includes('Gemma 4'), kinds: body.includes('文章・チャット (LLM)') && body.includes('画像を読み取る'), gpu: body.includes('gpu1'), memory: body.includes('モデルが使用中のメモリ'), tokens: body.includes('アクセストークン') && body.includes('有効'), updated: body.includes('最終更新'), unknownAddress: await evaluate(cdp, `!!document.querySelector('#dashboard-title')`) };
  });

  await step('the docs screen holds the table of words and the benchmark screen lists the backends as not measured', { docs: true, api: true, benchmark: true, listed: true }, async () => {
    await go('#/docs/screen-words');
    const docs = await here_('画面の言葉と API の名前');
    const api = await here_('/v1/windows');
    await shot(cdp, 'docs-light');
    await go('#/benchmark');
    const benchmark = await here_('結果');
    return { docs, api, benchmark, listed: await here_('Gemma 4') };
  });

  await step('the screen speaks English on request', { english: true, tokens: true, lang: 'en' }, async () => {
    await go('#/dashboard');
    await click(cdp, `[...document.querySelectorAll('button[aria-pressed]')].find((b) => b.textContent.trim() === 'English')`);
    const english = await here_('How the backends and GPUs connected to AI-Router are doing now');
    await go('#/tokens');
    const tokens = await here_('Make one for each app or script');
    await shot(cdp, 'tokens-en-light');
    const lang = await evaluate(cdp, `document.documentElement.lang`);
    await click(cdp, `[...document.querySelectorAll('button[aria-pressed]')].find((b) => b.textContent.trim() === '日本語')`);
    return { english, tokens, lang };
  });

  await step('the dark theme', { dark: 'dark' }, async () => {
    await theme('dark');
    await shot(cdp, 'tokens-dark');
    await go('#/dashboard');
    await sleep(400);
    await shot(cdp, 'dashboard-dark');
    await go('#/endpoints');
    await sleep(400);
    await shot(cdp, 'endpoints-dark');
    await click(cdp, `[...document.querySelectorAll('section button[aria-controls]')][0]`);
    await sleep(200);
    await shot(cdp, 'endpoints-row-open-dark');
    return { dark: await evaluate(cdp, `document.documentElement.dataset.theme`) };
  });

  await step('a phone width does not scroll sideways', { dashboard: false, endpoints: false, bundles: false, tokens: false, docs: false, benchmark: false }, async () => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    const sideways = () => evaluate(cdp, `document.documentElement.scrollWidth > window.innerWidth + 1 || document.body.scrollWidth > window.innerWidth + 1`);
    const found = {};
    for (const tab of ['dashboard', 'endpoints', 'bundles', 'tokens', 'docs', 'benchmark']) {
      await go(`#/${tab}`);
      await sleep(500);
      await shot(cdp, `${tab}-phone-dark`);
      found[tab] = await sideways();
    }
    await cdp.send('Emulation.clearDeviceMetricsOverride');
    return found;
  });

  await step('signing out forgets the token', { signedOut: true, cleared: true }, async () => {
    await click(cdp, byLabel('サインアウト'));
    return { signedOut: await waitFor(cdp, `!!document.querySelector('#admin-token')`), cleared: await evaluate(cdp, `sessionStorage.getItem('ai-router-admin-token') === null`) };
  });
} finally {
  cdp.close();
  stop();
}

const bad = Object.entries(results).filter(([, r]) => r.error || r.errors?.filter((line) => !refusals.test(line)).length);
console.log(bad.length ? `FAILED: ${bad.map(([name]) => name).join(', ')}` : 'all steps ran');
if (/panicked|ERROR/.test(serverLog)) console.log('router log:\n' + serverLog.slice(-800));
process.exit(bad.length ? 1 : 0);
