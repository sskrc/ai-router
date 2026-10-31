// The admin screen against a real AI-Router. See README.md.
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { byLabel, byText, click, evaluate, launch, shot, sleep, stepper, text, waitFor } from '../../frontend-web/e2e/lib.mjs';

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
const stop = () => { server.kill('SIGTERM'); ollama.close(); rmSync(root, { recursive: true, force: true }); };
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
const refusals = /status of (400|401|403|409) \(/;
const go = (hash) => evaluate(cdp, `location.hash = ${JSON.stringify(hash)}`);
const type = async (selector, value) => {
  await evaluate(cdp, `(() => { const el = document.querySelector(${JSON.stringify(selector)}); el.focus(); const set = Object.getOwnPropertyDescriptor(el.constructor.prototype, 'value').set; set.call(el, ${JSON.stringify(value)}); el.dispatchEvent(new Event('input', { bubbles: true })); })()`);
};
const clickText = (label, selector = 'button') => click(cdp, byText(label, selector));
const here_ = (needle) => waitFor(cdp, `document.body.innerText.includes(${JSON.stringify(needle)})`, 8000);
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

  await step('the admin token signs in and the list shows the tokens', { listed: true, kept: true, notInLocalStorage: true }, async () => {
    await type('#admin-token', adminToken);
    await clickText('サインイン');
    const listed = await here_('plain-app');
    await shot(cdp, 'tokens-light');
    return { listed, kept: await evaluate(cdp, `sessionStorage.getItem('ai-router-admin-token') === ${JSON.stringify(adminToken)}`), notInLocalStorage: await evaluate(cdp, `!JSON.stringify(localStorage).includes('air_')`) };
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
    await click(cdp, byLabel('rag-system の方針を編集する'));
    await waitFor(cdp, `!!document.querySelector('[role=dialog]')`);
    await evaluate(cdp, `[...document.querySelectorAll('label')].find((l) => l.textContent.includes('OpenAI・Anthropic')).querySelector('input').click()`);
    await clickText('方針を保存する');
    await waitFor(cdp, `!document.querySelector('[role=dialog]')`);
    const chip = await here_('外部の API も使える');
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

  await step('the endpoint table shows each row with its state and no key', { rows: true, online: true, offline: true, keyOnPage: false, keyInResponses: false }, async () => {
    await go('#/endpoints');
    const rows = await here_('Gemma 4 (local)');
    await waitFor(cdp, `document.body.innerText.includes('オンライン')`, 5000);
    await shot(cdp, 'endpoints-light');
    const body = await text(cdp);
    const html = await evaluate(cdp, `document.documentElement.outerHTML`);
    return { rows, online: body.includes('オンライン'), offline: body.includes('オフライン'), keyOnPage: html.includes('sk-DEMO'), keyInResponses: JSON.stringify((await api('GET', '/admin/endpoints', adminToken)).body).includes('sk-DEMO') };
  });

  await step('a row saved as shown keeps its key; a key typed over replaces it; a key emptied removes it', { placeholder: '設定済み (空欄のままなら変更しない)', dirty: true, saved: true, keptKey: 'sk-DEMO-SECRET-KEY-123', labelNow: 'Gemma 4 (edited)', replacedKey: 'sk-NEW-KEY-456', removedKey: '' }, async () => {
    const open = (name) => evaluate(cdp, `[...document.querySelectorAll('section button[aria-controls]')].find((b) => b.closest('section').innerText.includes(${JSON.stringify(name)})).click()`);
    await open('gpt-demo');
    await waitFor(cdp, `!!document.querySelector('#ai-row-1-key')`);
    await shot(cdp, 'endpoints-row-open-light');
    const placeholder = await evaluate(cdp, `document.querySelector('#ai-row-1-key').placeholder`);
    // The label of the first row changes; the second goes back as it was shown.
    await open('Gemma 4');
    await waitFor(cdp, `!!document.querySelector('#ai-row-0-key')`);
    await evaluate(cdp, `(() => { const el = [...document.querySelectorAll('input')].find((i) => i.value === 'Gemma 4 (local)'); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(el, 'Gemma 4 (edited)'); el.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    const dirty = await here_('保存していない変更があります');
    await clickText('保存する');
    const saved = await here_('行の表を保存しました');
    const keptKey = storedKey('openai-demo');
    const labelNow = (await api('GET', '/admin/endpoints', adminToken)).body.rows[0].label;
    await type('#ai-row-1-key', 'sk-NEW-KEY-456');
    await clickText('保存する');
    await waitFor(cdp, `document.querySelector('#ai-row-1-key')?.placeholder.startsWith('設定済み')`);
    const replacedKey = storedKey('openai-demo');
    // Typed and emptied again: the field is left out of the row, which removes the key.
    await type('#ai-row-1-key', 'x');
    await type('#ai-row-1-key', '');
    await clickText('保存する');
    await waitFor(cdp, `!document.querySelector('#ai-row-1-key')?.placeholder.startsWith('設定済み')`);
    return { placeholder, dirty, saved, keptKey, labelNow, replacedKey, removedKey: storedKey('openai-demo') };
  });

  await step('a row is added and saved; a table the router refuses is said and kept as typed', { added: 4, refused: true, kept: true }, async () => {
    await click(cdp, byLabel('サービスを追加'));
    await waitFor(cdp, `!!document.querySelector('[role=option]')`);
    await click(cdp, `[...document.querySelectorAll('[role=option]')].find((o) => o.innerText.includes('Whisper'))`);
    await waitFor(cdp, `document.querySelectorAll('section[aria-labelledby^="ai-row-"]').length === 4`);
    await clickText('保存する');
    await here_('4 行の表を保存しました');
    const added = (await api('GET', '/admin/endpoints', adminToken)).body.rows.length;
    // The URL of the first row is emptied: the router will not take the table.
    await type('#ai-row-0-url', '');
    await clickText('保存する');
    const refused = await here_('このエンドポイントの表は使えません');
    await shot(cdp, 'endpoints-refused-light');
    const kept = await evaluate(cdp, `document.querySelector('#ai-row-0-url').value === ''`);
    await clickText('元に戻す');
    return { added, refused, kept };
  });

  await step('bundles: one is made from LLM rows and saved, and a name that is a row is marked', { marked: true, saved: true, stored: [{ id: 'gemma', label: 'Gemma', members: ['gemma-local'] }] }, async () => {
    await go('#/bundles');
    await waitFor(cdp, `document.body.innerText.includes('束を足す')`);
    await clickText('束を足す');
    await type('input[id$="-id"]', 'gemma-local');
    const marked = await here_('行の id と同じ名前です');
    await type('input[id$="-id"]', 'gemma');
    await type('input[id$="-label"]', 'Gemma');
    await click(cdp, `document.querySelector('button[id$="-members"]')`);
    await waitFor(cdp, `!!document.querySelector('[role=option]')`);
    await click(cdp, `[...document.querySelectorAll('[role=option]')].find((o) => o.innerText.includes('Gemma 4'))`);
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await shot(cdp, 'bundles-light');
    await clickText('保存する');
    const saved = await here_('束を保存しました');
    return { marked, saved, stored: (await api('GET', '/admin/bundles', adminToken)).body.bundles };
  });

  await step('the arbiter shows the groups and the budget', { shown: true, budget: true }, async () => {
    await go('#/arbiter');
    const shown = await here_('gpu1');
    await shot(cdp, 'arbiter-light');
    return { shown, budget: (await text(cdp)).includes('モデルに使える量') };
  });

  await step('the screen speaks English on request', { english: true, tokens: true, lang: 'en' }, async () => {
    await click(cdp, `[...document.querySelectorAll('button[aria-pressed]')].find((b) => b.textContent.trim() === 'English')`);
    const english = await here_('What the GPU arbiter holds');
    await go('#/tokens');
    const tokens = await here_('Make one for each caller');
    await shot(cdp, 'tokens-en-light');
    const lang = await evaluate(cdp, `document.documentElement.lang`);
    await click(cdp, `[...document.querySelectorAll('button[aria-pressed]')].find((b) => b.textContent.trim() === '日本語')`);
    return { english, tokens, lang };
  });

  await step('the dark theme', { dark: 'dark' }, async () => {
    await theme('dark');
    await shot(cdp, 'tokens-dark');
    await go('#/endpoints');
    await sleep(400);
    await shot(cdp, 'endpoints-dark');
    await click(cdp, `[...document.querySelectorAll('section button[aria-controls]')][0]`);
    await sleep(200);
    await shot(cdp, 'endpoints-row-open-dark');
    await go('#/arbiter');
    await sleep(300);
    await shot(cdp, 'arbiter-dark');
    return { dark: await evaluate(cdp, `document.documentElement.dataset.theme`) };
  });

  await step('a phone width does not scroll sideways', { tokens: false, endpoints: false, bundles: false, arbiter: false }, async () => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    const sideways = () => evaluate(cdp, `document.documentElement.scrollWidth > window.innerWidth + 1 || document.body.scrollWidth > window.innerWidth + 1`);
    const found = {};
    for (const tab of ['tokens', 'endpoints', 'bundles', 'arbiter']) {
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
