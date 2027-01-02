// The copy buttons over plain http under a name that is not localhost: no secure context, so `navigator.clipboard` is
// missing, as when the admin screen is opened from another machine. Makes a token, presses the dialog's copy button with
// a real click and pastes: what comes out has to be the token. The same for a button of the API pages. A stand-in
// answers the admin API. See README.md.
//
//   cd apps/ai-router-admin && pnpm build
//   node e2e/copy.mjs [distDir]
import { createServer } from 'node:http';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { byText, click, evaluate, launch, waitFor } from '../../e2e-kit/chrome.mjs';

const dist = resolve(process.argv[2] ?? fileURLToPath(new URL('../dist', import.meta.url)));
const SECRET = 'air_example_not_a_real_token';
const answers = {
  'GET /admin/tokens': { tokens: [] },
  'GET /admin/endpoints': { rows: [], status: [], checked_at: 0 },
  'GET /admin/bundles': { bundles: [] },
  'GET /admin/docs': { pages: [] },
  'POST /admin/tokens': { secret: SECRET, token: { id: 'tok1', name: 'copy-test', created_at: 0, revoked_at: null, last_used_at: null, policy: { models: ['*'], services: ['llm'], external_providers: false, default_class: 'interactive', max_class: 'interactive', concurrency: { interactive: 4, user_job: 2, batch: 2 }, rate_per_minute: 600, jobs: true, memo: true, admin: false } } },
};
const types = { '.js': 'text/javascript', '.css': 'text/css', '.html': 'text/html' };
const server = createServer((request, response) => {
  const path = (request.url ?? '').split('?')[0];
  if (path.startsWith('/admin/')) {
    const answer = answers[`${request.method} ${path}`];
    response.writeHead(answer ? 200 : 404, { 'content-type': 'application/json' });
    response.end(JSON.stringify(answer ?? { error: { code: 'not_found' } }));
    return;
  }
  const file = path === '/ui/' ? join(dist, 'index.html') : join(dist, path.replace(/^\/ui\//, ''));
  if (file.startsWith(dist) && existsSync(file)) { response.setHeader('content-type', types[extname(file)] ?? 'application/octet-stream'); response.end(readFileSync(file)); return; }
  response.statusCode = 404; response.end('');
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));

const dir = mkdtempSync(join(tmpdir(), 'air-copy-'));
const failures = [];
const check = (name, ok, detail) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok ? '' : `: ${detail}`}`); if (!ok) failures.push(name); };
const cdp = await launch({ dir, extraArgs: ['--host-resolver-rules=MAP admin.test 127.0.0.1'] });
/** What a real paste puts into a field of its own. */
const pasted = async () => {
  await evaluate(cdp, `(() => { const area = document.createElement('textarea'); area.id = 'paste-here'; document.body.append(area); area.focus(); })()`);
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'v', code: 'KeyV', windowsVirtualKeyCode: 86, modifiers: 2, commands: ['paste'] });
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'v', code: 'KeyV', windowsVirtualKeyCode: 86, modifiers: 2 });
  return evaluate(cdp, `(() => { const area = document.querySelector('#paste-here'); const text = area.value; area.remove(); return text; })()`);
};
const must = async (expression, what) => { if (!await waitFor(cdp, `!!(${expression})`, 8000)) throw new Error(`did not appear: ${what}`); };
try {
  await cdp.send('Page.navigate', { url: `http://admin.test:${server.address().port}/ui/` });
  await must(`document.readyState === 'complete' && location.hostname === 'admin.test'`, 'the page');
  await evaluate(cdp, `sessionStorage.setItem('ai-router-admin-token', 'air_stub'); localStorage.setItem('ai-router-admin-language', 'ja'); location.hash = '#/tokens'`);
  await cdp.send('Page.reload');
  check('no clipboard API here', await evaluate(cdp, `!isSecureContext && navigator.clipboard === undefined`), 'the page is a secure context, so this run shows nothing');

  await must(byText('トークンを作成', 'button'), 'the tokens screen');
  await click(cdp, byText('トークンを作成', 'button'));
  await must(`document.querySelector('.modal-sheet input')`, 'the new token dialog');
  await evaluate(cdp, `(() => { const input = document.querySelector('.modal-sheet input:not([type="radio"]):not([type="checkbox"])'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, 'copy-test'); input.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  await must(`(${byText('作成', '.modal-sheet button')})?.disabled === false`, 'the create button');
  await click(cdp, byText('作成', '.modal-sheet button'));
  await must(byText('コピー', '.modal-sheet button'), 'the token');
  await click(cdp, byText('コピー', '.modal-sheet button'));
  check('the token dialog says it copied', await waitFor(cdp, `!!(${byText('コピーしました', '.modal-sheet button')})`, 2000), 'no "copied"');
  check('focus is still in the dialog', await evaluate(cdp, `document.querySelector('.modal-sheet').contains(document.activeElement)`), 'focus left it');
  const token = await pasted();
  check('the token is what is pasted', token === SECRET, JSON.stringify(token));

  // Neither way works: the button says so, and the token is left selected with focus, so Ctrl+C takes it.
  await must(byText('コピー', '.modal-sheet button'), 'the button at rest again');
  await evaluate(cdp, `document.execCommand = () => false`);
  await click(cdp, byText('コピー', '.modal-sheet button'));
  check('a failed copy is said', await waitFor(cdp, `!!(${byText('コピーに失敗しました', '.modal-sheet button')})`, 2000), 'no "failed"');
  check('a failed copy leaves the token selected', await evaluate(cdp, `(() => { const field = document.activeElement; return field.tagName === 'INPUT' && field.value.slice(field.selectionStart, field.selectionEnd) })()`) === SECRET, 'not selected');
  await evaluate(cdp, `delete document.execCommand`);

  await evaluate(cdp, `document.querySelector('.modal-sheet [aria-label="閉じる"]').click(); location.hash = '#/docs'`);
  await must(byText('URL をコピー', 'button'), 'an API page');
  await click(cdp, byText('URL をコピー', 'button'));
  await must(byText('コピーしました', 'button'), '"copied" on the API page');
  const page = await pasted();
  check('the API page\'s URL is what is pasted', page.startsWith('http://admin.test:'), JSON.stringify(page));
} catch (error) {
  check('the run', false, `${error.message}\n${await evaluate(cdp, 'document.body.innerText').catch(() => '')}`);
} finally {
  cdp.close();
  server.close();
}
await new Promise((done) => setTimeout(done, 300));
rmSync(dir, { recursive: true, force: true });
process.exit(failures.length ? 1 : 0);
