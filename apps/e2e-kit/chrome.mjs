// The browser side of the checks of the AI-Router's screen (the admin screen):
// headless Chrome over the DevTools
// protocol (Node 22's own WebSocket, no npm package) and the helpers a check
// uses to act on the page. A copy of the generic half of the web app's
// e2e/lib.mjs (that one adds the mock of the app's API, which these checks do
// not use); a fix to one is made to the other (ai-router-split-2026-11-02.md),
// and the test e2eKitCopy.test.ts of the admin screen holds this half to the
// fingerprint that RAG-System's e2eLibCopy.test.ts holds its half to.
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync, statSync, mkdirSync, rmSync } from 'node:fs';
import { join, basename } from 'node:path';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Start headless Chrome. `dir` is where the profile and screenshots go.
 * mobile: true emulates a 390x844 touch phone.
 */
// --disable-extensions (2026-10-15): an extension deployed into this Chrome cancels every navigation
// that Fetch intercepted (net::ERR_ABORTED); the harness needs none.
// Profiles not yet removed when the process ends (a script that exits right
// after its last close) are removed then.
const profiles = new Set();
const removeProfile = (profile) => {
  // Chrome's helpers may still be writing as they die.
  try { rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }); } catch { /* left for the next run's out/ */ }
  profiles.delete(profile);
};
// The Chromes still running when the script ends. Each is a process group of
// its own (`detached`), so a script stopped from outside (a `timeout`, Ctrl+C)
// used to leave them behind, one swiftshader GPU process at full CPU each, for
// hours (2026-10-18).
const browsers = new Set();
const killBrowsers = () => {
  for (const pid of browsers) { try { process.kill(-pid, 'SIGKILL'); } catch { /* already gone */ } }
  browsers.clear();
};
process.on('exit', () => { killBrowsers(); for (const profile of profiles) removeProfile(profile); });
for (const signal of ['SIGTERM', 'SIGINT', 'SIGHUP']) {
  process.on(signal, () => { killBrowsers(); process.exit(128 + ({ SIGHUP: 1, SIGINT: 2, SIGTERM: 15 })[signal]); });
}

/**
 * One Chrome, in a process group of its own so that closing kills its helpers
 * too. Under load (a build, other Chromes) it can take longer than the wait:
 * that one is killed and another started, rather than ending the whole run.
 */
async function startChrome(dir, args) {
  for (let attempt = 1; ; attempt++) {
    const profile = mkdtempSync(join(dir, 'chrome-'));
    profiles.add(profile);
    const chrome = spawn('google-chrome', [`--user-data-dir=${profile}`, ...args], { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
    browsers.add(chrome.pid);
    chrome.once('exit', () => browsers.delete(chrome.pid));
    const wsUrl = await new Promise((resolve) => {
      let buf = ''; chrome.stderr.on('data', (d) => { buf += d; const m = buf.match(/DevTools listening on (ws:\/\/\S+)/); if (m) resolve(m[1]); });
      setTimeout(() => resolve(null), 30000);
    });
    if (wsUrl) return { chrome, profile, wsUrl };
    try { process.kill(-chrome.pid, 'SIGKILL'); } catch { /* already gone */ }
    removeProfile(profile);
    if (attempt === 3) throw new Error('chrome did not start');
  }
}

export async function launch({ dir, width = 1440, height = 1000, mobile = false, extraArgs = [] } = {}) {
  const args = ['--headless=new', '--remote-debugging-port=0',
    '--no-first-run', '--no-default-browser-check', '--disable-extensions', `--window-size=${width},${height}`, '--autoplay-policy=no-user-gesture-required',
    ...(process.env.GPU_ARGS ? process.env.GPU_ARGS.split(' ') : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader']), '--ignore-gpu-blocklist'];
  if (!mobile) args.push('--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2');
  args.push(...extraArgs);
  args.push('about:blank');
  const { chrome, profile, wsUrl } = await startChrome(dir, args);
  const port = new URL(wsUrl).port;
  const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener('open', r));
  let id = 0; const pending = new Map(); const listeners = [];
  ws.addEventListener('message', (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) { const { resolve, reject } = pending.get(msg.id); pending.delete(msg.id); msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result); }
    else if (msg.method) for (const l of listeners) l(msg);
  });
  const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
    const i = ++id; pending.set(i, { resolve, reject }); ws.send(JSON.stringify({ id: i, method, params, ...(sessionId ? { sessionId } : {}) }));
  });
  const on = (fn) => listeners.push(fn);
  const sessions = new Map();
  const attachHooks = [];
  const logs = [];
  const record = (sid, text) => logs.push({ t: Date.now(), where: sid ? `${sessions.get(sid)?.type}:${sessions.get(sid)?.url?.slice(0, 60)}` : 'page', text });
  on(async (m) => {
    if (m.method === 'Target.attachedToTarget') {
      const sid = m.params.sessionId; sessions.set(sid, { type: m.params.targetInfo.type, url: m.params.targetInfo.url });
      for (const [meth, p] of [['Runtime.enable', {}], ['Log.enable', {}], ['Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }]]) await send(meth, p, sid).catch(() => {});
      for (const hook of attachHooks) await hook(sid, m.params.targetInfo).catch(() => {});
      await send('Runtime.runIfWaitingForDebugger', {}, sid).catch(() => {});
    }
    if (m.method === 'Runtime.consoleAPICalled') record(m.sessionId, `[console.${m.params.type}] ` + m.params.args.map((a) => a.value ?? a.description ?? '').join(' '));
    if (m.method === 'Runtime.exceptionThrown') record(m.sessionId, '[exception] ' + (m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text));
    if (m.method === 'Log.entryAdded') record(m.sessionId, `[log.${m.params.entry.level}/${m.params.entry.source}] ${m.params.entry.text} ${m.params.entry.url || ''}`);
  });
  await send('Page.enable'); await send('Runtime.enable'); await send('Log.enable'); await send('Network.enable');
  await send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true });
  if (mobile) {
    await send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  }
  const requests = [];
  on((m) => { if (m.method === 'Network.requestWillBeSent') requests.push({ t: Date.now(), method: m.params.request.method, url: m.params.request.url }); });
  // The profile goes with the browser: one per launch, hundreds per run.
  const close = () => {
    try { ws.close(); } catch { /* */ }
    chrome.once('exit', () => removeProfile(profile));
    try { process.kill(-chrome.pid, 'SIGKILL'); } catch { chrome.kill('SIGKILL'); }
  };
  /** Exceptions / console errors / React errors since index `from` (noise filtered). */
  const errors = (from = 0) => logs.slice(from).filter((l) => /\[exception\]|console\.error|log\.error|Minified React error|Maximum update depth|Too many re-renders/.test(l.text)
    && !/favicon|branding|icon-\d+x\d+|WebSocket connection|net::ERR_FAILED|status of 404|ERR_BLOCKED_BY_CLIENT|Failed to fetch shares: ApiError: not_found/.test(l.text)).map((l) => `${l.where} ${l.text}`.slice(0, 400));
  return { send, on, close, logs, sessions, requests, attachHooks, errors, dir };
}

export async function evaluate(cdp, expression, sessionId) {
  const r = await cdp.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId);
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
  return r.result.value;
}
export async function waitFor(cdp, expression, timeout = 20000, sessionId) {
  const start = Date.now();
  while (Date.now() - start < timeout) { try { if (await evaluate(cdp, expression, sessionId)) return true; } catch { /* */ } await sleep(150); }
  return false;
}
export async function frames(cdp) {
  const out = [];
  for (const [sid, s] of cdp.sessions) if (s.type === 'iframe') { try { out.push({ sid, url: await evaluate(cdp, 'location.href', sid) }); } catch { /* */ } }
  return out;
}
/** Center of the first element matching a JS expression returning an Element (or null). */
export async function boxOf(cdp, elExpr) {
  return evaluate(cdp, `(() => { const el = (${elExpr}); if (!el) return null; el.scrollIntoView({ block: 'center', inline: 'center' }); const r = el.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, w: r.width, h: r.height }; })()`);
}
export const byText = (text, sel = '*') => `[...document.querySelectorAll(${JSON.stringify(sel)})].filter((e) => e.offsetParent !== null || e.getClientRects().length).find((e) => e.textContent.trim() === ${JSON.stringify(text)} && (${JSON.stringify(sel)} !== '*' || e.children.length === 0))`;
export const byLabel = (label) => `[...document.querySelectorAll('[aria-label],[title]')].find((e) => (e.getAttribute('aria-label') || e.getAttribute('title') || '') === ${JSON.stringify(label)})`;
export async function clickAt(cdp, x, y, { clickCount = 1, button = 'left', modifiers = 0 } = {}) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, modifiers });
  await cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button, clickCount, modifiers });
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button, clickCount, modifiers });
}
export async function click(cdp, elExpr, opts) {
  const b = await boxOf(cdp, elExpr); if (!b) throw new Error('no element: ' + elExpr.slice(0, 120));
  await clickAt(cdp, b.x, b.y, opts); return b;
}
export async function dblclick(cdp, elExpr) {
  const b = await boxOf(cdp, elExpr); if (!b) throw new Error('no element: ' + elExpr.slice(0, 120));
  // All six events are sent before any answer is waited for: the app takes two clicks within 300 ms of the browser's own time stamps as a
  // double click, and a renderer that is busy for a moment between two awaited round trips (after a preview closes) made the gap longer (M2).
  const mouse = (type, clickCount) => cdp.send('Input.dispatchMouseEvent', { type, x: b.x, y: b.y, button: 'left', clickCount, modifiers: 0 });
  await Promise.all([mouse('mouseMoved', 0), mouse('mousePressed', 1), mouse('mouseReleased', 1), mouse('mousePressed', 2), mouse('mouseReleased', 2)]);
  return b;
}
/** Single-click a file row by its visible name (select). */
export const selectRow = (cdp, name, opts) => click(cdp, byText(name), opts);
/** Double-click a file row by its visible name (open preview). */
export const openRow = (cdp, name) => dblclick(cdp, byText(name));
export async function key(cdp, keyName, { code, keyCode, modifiers = 0, text } = {}) {
  const codes = { Escape: 27, ArrowLeft: 37, ArrowRight: 39, ArrowUp: 38, ArrowDown: 40, Enter: 13, Tab: 9, ' ': 32 };
  const vk = keyCode ?? codes[keyName] ?? keyName.toUpperCase().charCodeAt(0);
  const c = code ?? (keyName.length === 1 ? `Key${keyName.toUpperCase()}` : keyName);
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: keyName, code: c, windowsVirtualKeyCode: vk, modifiers, ...(text ? { text } : {}) });
  await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: keyName, code: c, windowsVirtualKeyCode: vk, modifiers });
}
export async function wheel(cdp, x, y, deltaY, modifiers = 0) {
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY, modifiers });
}
export async function shot(cdp, name) {
  const s = await cdp.send('Page.captureScreenshot', { format: 'png' });
  const f = join(cdp.dir, `${name}.png`); writeFileSync(f, Buffer.from(s.data, 'base64')); return f;
}
export const text = (cdp, sel = 'body') => evaluate(cdp, `(document.querySelector(${JSON.stringify(sel)})?.innerText || '').replace(/\\s+/g, ' ').trim()`);
/** Run fn as a named step; collect errors raised during it. */
export function stepper(cdp, results) {
  return async (name, fn) => {
    const from = cdp.logs.length; const out = {};
    try { Object.assign(out, await fn()); } catch (e) { out.error = String(e).slice(0, 400); }
    out.errors = cdp.errors(from);
    results[name] = out;
    console.log(`## ${name}`, JSON.stringify(out).slice(0, 2500));
    return out;
  };
}
export const save = (dir, name, data) => writeFileSync(join(dir, name), typeof data === 'string' ? data : JSON.stringify(data, null, 1));
export { join, basename, readFileSync, writeFileSync, mkdirSync, statSync };

/** A real touch tap (touchStart/End) at the element's center. */
export async function tap(cdp, elExpr) {
  const b = await boxOf(cdp, elExpr); if (!b) throw new Error('no element: ' + elExpr.slice(0, 120));
  await tapAt(cdp, b.x, b.y); return b;
}
export async function tapAt(cdp, x, y) {
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y, id: 1 }] });
  await sleep(60);
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}
/** One-finger drag from (x0,y0) to (x1,y1). */
export async function touchDrag(cdp, x0, y0, x1, y1, steps = 8) {
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: x0, y: y0, id: 1 }] });
  for (let i = 1; i <= steps; i++) { await sleep(16); await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: x0 + (x1 - x0) * i / steps, y: y0 + (y1 - y0) * i / steps, id: 1 }] }); }
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}
/** Two-finger pinch around (cx,cy): finger distance d0 -> d1. */
export async function pinch(cdp, cx, cy, d0, d1, steps = 8) {
  const pts = (d) => [{ x: cx - d / 2, y: cy, id: 1 }, { x: cx + d / 2, y: cy, id: 2 }];
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: pts(d0) });
  for (let i = 1; i <= steps; i++) { await sleep(16); await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: pts(d0 + (d1 - d0) * i / steps) }); }
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
}
export async function doubleTap(cdp, elExpr) {
  const b = await boxOf(cdp, elExpr); if (!b) throw new Error('no element: ' + elExpr.slice(0, 120));
  await tapAt(cdp, b.x, b.y); await sleep(90); await tapAt(cdp, b.x, b.y); return b;
}
/** Open a file row's full preview on a touch screen (double tap, retried). */
export async function openTouch(cdp, name, tries = 4) {
  for (let i = 0; i < tries; i++) {
    await doubleTap(cdp, byText(name));
    if (await waitFor(cdp, `!!document.querySelector('.full-preview-card')`, 5000)) return true;
    await sleep(600);
  }
  return false;
}

