// The admin screens against a stand-in for the router's admin API: nothing overflows sideways at a phone's width, every
// screen opens without an error, and the pictures of each (1440, 960 and 390 px wide) are written to `outDir`.
// 960 px is the narrow band just above the shell's 900 px breakpoint: the side menu is still there, so the screens get
// less room than at 900 px (admin-layout-container-width-2026-11-30.md). There a squeezed column need not overflow, so
// the pane's title and the log's model column are measured too.
// A stand-in, not a router: it answers the calls the screens make with fixed rows (a model that is loaded, one that is
// down with a reason, a GPU the router has no call for, a GPU it has), so the layout is looked at with what the screens
// show most. See README.md.
//
//   cd apps/ai-router-admin && pnpm build
//   node e2e/layout.mjs [outDir] [--gpus]
import { createServer } from 'node:http';
import { mkdirSync, readFileSync, existsSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { byText, click, evaluate, launch, shot, sleep, waitFor } from '../../e2e-kit/chrome.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const dist = resolve(here, '../dist');
const args = process.argv.slice(2);
const withGpus = args.includes('--gpus');
const out = resolve(args.find((one) => !one.startsWith('--')) ?? join(here, 'out'));
mkdirSync(out, { recursive: true });

const now = Date.now();
const policy = (patch = {}) => ({ models: ['*'], services: ['llm'], external_providers: false, default_class: 'interactive', max_class: 'interactive', concurrency: { interactive: 4, user_job: 2, batch: 2 }, rate_per_minute: 600, jobs: true, memo: true, admin: false, ...patch });
const rows = [
  { service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', id: 'gemma', model: 'gemma4:e4b', label: 'Gemma 4' },
  { service: 'ollama', url: 'http://127.0.0.1:11434', group: 'gpu1', id: 'qwen', model: 'qwen3:8b', context_length: 8192 },
  { service: 'whisper', url: 'http://127.0.0.1:8604', group: 'gpu2', id: 'whisper' },
  { service: 'embedding', url: 'http://192.168.5.4:6900', group: 'gpu2', id: 'embed' },
  { service: 'anthropic', url: 'https://api.anthropic.com', group: 'cloud', id: 'claude', model: 'claude-sonnet-5', api_key: '' },
];
const status = [
  // What each LLM row's server said in the last round (model-facts-from-backend-2026-11-22.md).
  // Gemma was tried (model-checks-2026-11-25.md): its thinking, and its window once loaded.
  { id: 'gemma', service: 'ollama', reach: 'this_machine', liveness: 'up', latency_ms: 4, error: null, busy: false, loaded: true, server: { context_length: 32768, images: true, thinking: 'toggle', tools: true },
    checked: { thinking: { support: 'toggle', wire: null, in_content: true, checked_at: now - 3600e3, tries: [{ wire: null, on: 'thought', off: 'plain' }] }, images: null, context: { tokens: 32768, checked_at: now - 3600e3 } } },
  { id: 'qwen', service: 'ollama', reach: 'this_machine', liveness: 'up', latency_ms: 4, error: null, busy: false, loaded: false, server: { context_length: 32768, images: false, thinking: 'toggle', tools: true } },
  { id: 'whisper', service: 'whisper', reach: 'this_machine', liveness: 'down', latency_ms: null, error: 'error sending request for url (http://127.0.0.1:8604/health)', busy: null, loaded: null, problem: { code: 'refused', detail: 'error sending request for url (http://127.0.0.1:8604/health): connection refused' } },
  { id: 'embed', service: 'embedding', reach: 'other_node', liveness: 'up', latency_ms: 12, error: null, busy: false, loaded: true },
  { id: 'claude', service: 'anthropic', reach: 'hosted_api', liveness: 'up', latency_ms: 210, error: null, busy: null, loaded: null,
    checked: { thinking: { support: 'toggle', wire: 'disabled', in_content: false, checked_at: now - 60e3, tries: [{ wire: 'disabled', on: 'thought', off: 'plain' }, { wire: 'between_tools', on: 'thought', off: 'plain' }, { wire: 'budget_tokens', on: 'refused', off: 'refused', detail: 'HTTP 400 Bad Request' }] }, images: { supported: true, answer: 'Red / Blue', checked_at: now - 60e3 }, context: null } },
];
const answers = {
  '/admin/endpoints': { rows, status, checked_at: now },
  '/admin/bundles': { bundles: [{ id: 'gemma-any', label: 'Gemma (どれでも)', members: ['gemma', 'qwen'] }] },
  '/admin/tokens': { tokens: [
    { id: 'tok1', name: 'rag-system-index', created_at: now - 86400e3 * 3, revoked_at: null, last_used_at: now - 60e3, policy: policy({ services: ['embedding', 'ocr'], max_class: 'batch', default_class: 'batch', jobs: false, memo: false }) },
    { id: 'tok2', name: 'chat-app', created_at: now - 86400e3, revoked_at: null, last_used_at: null, policy: policy({ external_providers: true }) },
    { id: 'tok3', name: 'admin', created_at: now - 86400e3 * 9, revoked_at: null, policy: policy({ admin: true }) },
  ] },
  '/admin/arbiter': { gpu: [
    { group: 'gpu1', models: [{ service: 'ollama', model: 'gemma4:e4b', users: 1, size: 9e9, idle_seconds: null, yield_requested: false }], model_waiting: 1, budget: 24e9 },
    { group: 'gpu2', models: [{ service: 'embedding', model: '', users: 0, size: null, idle_seconds: 30, yield_requested: false }], model_waiting: 0, budget: null },
  ], windows: [], demands: [] },
  '/admin/benchmarks': { running: false, results: [] },
  '/admin/docs': { pages: [] },
  '/admin/activity': { entries: [
    { at: now - 5e3, token_name: 'chat-app', route: '/v1/chat/completions', row_id: 'gemma', model: 'gemma', status: 200, took_ms: 1830, waited_ms: 120, error: null },
    { at: now - 40e3, token_name: 'rag-system-index', route: '/v1/audio/transcriptions', row_id: 'whisper', model: 'whisper', status: 502, took_ms: 31, waited_ms: null, error: { code: 'upstream_error', message: 'error sending request for url (http://127.0.0.1:8604/)' } },
    { at: now - 90e3, token_name: 'rag-system-index', route: '/v1/embeddings', row_id: 'embed', model: 'embed', status: 200, took_ms: 44, waited_ms: 0, error: null },
  ] },
};
if (withGpus) answers['/admin/gpus'] = { gpus: [
  { id: 'gpu1', name: 'riichi-desktop · RTX 3090', vram_total: 24e9, vram_used: 14e9, loaded: [{ row_id: 'gemma', model: 'gemma4:e4b', since: now - 600e3, in_use: true, vram: 9e9 }, { row_id: 'qwen', model: 'qwen3:8b', since: now - 3600e3, in_use: false, vram: null }] },
  { id: 'gpu2', name: '192.168.5.4 · Tesla P40', vram_total: null, vram_used: null, loaded: [{ row_id: 'embed', model: '', since: null, in_use: false, vram: null }] },
] };

const types = { '.js': 'text/javascript', '.css': 'text/css', '.html': 'text/html', '.svg': 'image/svg+xml', '.png': 'image/png' };
const server = createServer((request, response) => {
  const path = (request.url ?? '').split('?')[0];
  if (path.startsWith('/admin/')) {
    response.setHeader('content-type', 'application/json');
    if (request.method === 'GET' && answers[path]) { response.end(JSON.stringify(answers[path])); return; }
    if (request.method === 'POST' && path === '/admin/models/discover') { response.end(JSON.stringify({ service: 'openai', models: [{ id: 'gemma4-12b', loaded: false, context_length: 32768, images: true }, { id: 'bonsai-2-27b', loaded: true, context_length: 65536, images: true }, { id: 'jevk5-4b', loaded: false, context_length: 262144, images: false }], router_mode: true })); return; }
    if (request.method === 'PUT' && path === '/admin/endpoints') {
      let body = ''; request.on('data', (chunk) => { body += chunk; });
      request.on('end', () => { const next = JSON.parse(body).rows; answers['/admin/endpoints'] = { rows: next, status, checked_at: now }; response.end(JSON.stringify({ rows: next, status, imported: { rows: next.length, per_service: {} }, bundles_losing_rows: [] })); });
      return;
    }
    response.statusCode = 404; response.end('{"error":{"code":"not_found"}}'); return;
  }
  const file = path === '/ui/' || path === '/ui' ? join(dist, 'index.html') : join(dist, path.replace(/^\/ui\//, ''));
  if (file.startsWith(dist) && existsSync(file)) { response.setHeader('content-type', types[extname(file)] ?? 'application/octet-stream'); response.end(readFileSync(file)); return; }
  response.statusCode = 404; response.end('');
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));
const base = `http://127.0.0.1:${server.address().port}`;

const results = [];
const failures = [];
for (const [name, width, mobile] of [['desktop', 1440, false], ['mid', 960, false], ['mobile', 390, true]]) {
  const cdp = await launch({ dir: out, width: mobile ? 390 : width, height: mobile ? 844 : 1000, mobile });
  try {
    await cdp.send('Page.navigate', { url: `${base}/ui/` });
    await sleep(500);
    await evaluate(cdp, `sessionStorage.setItem('ai-router-admin-token', 'air_stub')`);
    await cdp.send('Page.reload');
    // `titleLines`: how many lines the pane's title takes (a squeezed pane breaks a short name into one letter a line).
    // `modelColumn`: the narrowest model cell of the log (a squeezed grid gives that column no width at all).
    const sideways = () => evaluate(cdp, `(() => { const over = (el) => el.scrollWidth - el.clientWidth; const wide = [...document.querySelectorAll('main *, .modal-sheet *')].filter((el) => el.getBoundingClientRect().right > innerWidth + 1 && el.offsetParent !== null).slice(0, 3).map((el) => el.tagName + '.' + String(el.className).slice(0, 40)); const title = document.querySelector('main #pane-title'); const titleLines = title ? Math.round(title.getBoundingClientRect().height / (parseFloat(getComputedStyle(title).fontSize) * 1.5)) : 0; const cells = [...document.querySelectorAll('main ul > li:not([aria-hidden]) > span:nth-child(3)')].map((el) => el.getBoundingClientRect().width); const modelColumn = location.hash === '#/activity' && cells.length ? Math.round(Math.min(...cells)) : null; return { page: over(document.documentElement), main: over(document.querySelector('main')), sheet: document.querySelector('.modal-sheet') ? over(document.querySelector('.modal-sheet')) : 0, wide, titleLines, modelColumn } })()`);
    const go = (tab) => evaluate(cdp, `location.hash = '#/${tab}'`);
    const look = async (label) => {
      await sleep(400);
      const found = await sideways();
      const bad = found.page > 1 || found.main > 1 || found.sheet > 1 || found.titleLines > 3 || (found.modelColumn !== null && found.modelColumn < 60);
      results.push(`${name} ${label}: ${JSON.stringify(found)}${bad ? ' OVERFLOW' : ''}`);
      if (bad) failures.push(`${name} ${label}`);
      await shot(cdp, `new-${name}-${label}`);
    };
    for (const tab of ['status', 'models', 'tokens', 'activity', 'benchmark', 'docs']) {
      await go(tab);
      await waitFor(cdp, `document.querySelector('main h2')`, 8000);
      await look(tab);
    }
    // The dialogs the screens open: add a model (step 1), a new token; and the models tree's panes.
    await go('models');
    await waitFor(cdp, `document.querySelector('main h2')`, 8000);
    await click(cdp, byText('モデルを追加', 'button'));
    await waitFor(cdp, `document.querySelector('.modal-sheet')`, 5000);
    await look('models-add');
    // Step 2: the models the server lists, with the window and images its list says.
    await evaluate(cdp, `(() => { const input = document.querySelector('.modal-sheet input[type="url"], .modal-sheet input[id$="url"]'); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(input, 'http://192.168.5.4:8080'); input.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await click(cdp, byText('次へ', 'button'));
    await waitFor(cdp, `document.body.innerText.includes('コンテキスト 32,768')`, 5000);
    await look('models-add-list');
    await evaluate(cdp, `document.querySelector('.modal-sheet [aria-label="閉じる"]').click()`);
    await sleep(300);
    // The tree (admin-tree-2026-11-22.md): a server, one of its models, a leaf server with a problem, the bundles.
    const pick = (text) => evaluate(cdp, `[...document.querySelectorAll('main nav button')].find((b) => b.textContent.includes(${JSON.stringify(text)})).click()`);
    for (const [text, label] of [['127.0.0.1:11434', 'models-server'], ['Gemma 4', 'models-model'], ['qwen3:8b', 'models-model-written'], ['claude-sonnet-5', 'models-model-tried'], ['127.0.0.1:8604', 'models-leaf'], ['バンドル', 'models-bundles'], ['Gemma (どれでも)', 'models-bundle']]) {
      await pick(text);
      await waitFor(cdp, `document.querySelector('main #pane-title') || document.querySelector('main h3')`, 5000);
      await look(label);
    }
    // The window field (model-facts-from-backend-2026-11-22.md): it shows the server's 32768; emptied while it has
    // focus it stays empty to type in, and what is typed is the row's, marked as typed by hand.
    await pick('Gemma 4');
    await sleep(200);
    const windowField = await evaluate(cdp, `(async () => {
      const input = document.querySelector('main input[id$="-ctx"]');
      const set = (value) => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, value); input.dispatchEvent(new Event('input', { bubbles: true })); };
      const tick = () => new Promise((done) => setTimeout(done, 50));
      const shown = input.value;
      input.focus(); input.dispatchEvent(new FocusEvent('focusin', { bubbles: true })); await tick();
      set(''); await tick();
      const emptied = document.querySelector('main input[id$="-ctx"]').value;
      set('8192'); await tick();
      input.blur(); input.dispatchEvent(new FocusEvent('focusout', { bubbles: true })); await tick();
      const typed = document.querySelector('main input[id$="-ctx"]').value;
      return JSON.stringify({ shown, emptied, typed, byHand: document.querySelector('main').innerText.includes('手入力') });
    })()`);
    if (windowField !== JSON.stringify({ shown: '32768', emptied: '', typed: '8192', byHand: true })) failures.push(`window field: ${windowField}`);
    console.log(`window field: ${windowField}`);
    await look('models-model-typed');
    // An edit shows the save bar.
    await pick('Gemma 4');
    await sleep(200);
    await evaluate(cdp, `(() => { const input = document.querySelector('main input[id$="-label"]'); const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(input, 'Gemma 4 (edited)'); input.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await waitFor(cdp, `document.body.innerText.includes('未保存の変更があります')`, 5000);
    await look('models-dirty');
    await go('tokens');
    await waitFor(cdp, `document.querySelector('main h2')`, 8000);
    await click(cdp, byText('トークンを作成', 'button'));
    await waitFor(cdp, `document.querySelector('.modal-sheet')`, 5000);
    await look('tokens-new');
    const errors = cdp.errors();
    if (errors.length) { results.push(`${name} errors: ${errors.join(' | ')}`); failures.push(`${name} errors`); }
  } finally {
    cdp.close();
  }
}
server.close();
console.log(results.join('\n'));
if (failures.length) { console.log(`FAILED: ${failures.join(', ')}`); process.exit(1); }
console.log('ok: no screen overflows sideways or squeezes a column, no error in the page');
process.exit(0);
