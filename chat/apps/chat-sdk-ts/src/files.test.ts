import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { afterEach, describe, expect, it } from 'vitest';
import { ChatBackend, FILE_HEADERS, fileHeaders, fileResponse, MemoryConversationStore, proxyFile, ChatClient } from './index.js';
import { FakeChatServer } from './testing/fakeChatServer.js';

const open: Array<{ close(): Promise<void> }> = [];
afterEach(async () => {
  await Promise.all(open.splice(0).map((one) => one.close()));
});

/** An app's route that hands a user's chat file to its screen through `proxyFile`. */
const appRoute = async (backend: ChatBackend): Promise<string> => {
  const server: Server = createServer((req, res) => {
    void (async () => {
      const id = new URL(req.url ?? '/', 'http://x').pathname.split('/').pop() ?? '';
      try {
        await proxyFile(res, await backend.fileContent('alice', id, { ...(req.headers.range ? { range: req.headers.range } : {}) }));
      } catch (error) {
        res.writeHead((error as { status?: number }).status ?? 500).end();
      }
    })();
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  open.push({ close: () => new Promise<void>((resolve) => { server.closeAllConnections(); server.close(() => resolve()); }) });
  return `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
};

/** A response's headers, as one object. */
const headersOf = (response: Response): Record<string, string> => {
  const out: Record<string, string> = {};
  response.headers.forEach((value, name) => {
    out[name] = value;
  });
  return out;
};

const SAFE = { 'content-disposition': 'attachment; filename="page.html"', 'content-security-policy': 'sandbox', 'x-content-type-options': 'nosniff' };

describe('a chat file passed on to the screen', () => {
  it('keeps the headers that make it a download that runs nothing, through an app\'s Node route (and a range)', async () => {
    const chat = await new FakeChatServer().start();
    open.push(chat);
    const backend = new ChatBackend({ client: new ChatClient({ baseUrl: chat.url, token: 'aic_app' }), store: new MemoryConversationStore(), sessionTokens: { narrow: 'inherit' } });
    const file = await backend.uploadFile('alice', new TextEncoder().encode('<script>x</script>'), { filename: 'page.html' });
    const route = await appRoute(backend);

    const whole = await fetch(`${route}/files/${file.id}`);
    expect(whole.status).toBe(200);
    // The tool's page is served as the chat server served it: never something the app's origin runs.
    expect(headersOf(whole)).toMatchObject({ 'content-type': 'text/html', ...SAFE, 'accept-ranges': 'bytes', 'content-length': '29', 'cache-control': 'private, no-store' });
    expect(await whole.text()).toBe('<p>the bytes of page.html</p>');

    const part = await fetch(`${route}/files/${file.id}`, { headers: { range: 'bytes=3-11' } });
    expect([part.status, part.headers.get('content-range'), part.headers.get('content-length'), await part.text()]).toEqual([206, 'bytes 3-11/29', '9', 'the bytes']);

    // Another user's file is none: the chat server's 404, said by the route.
    expect((await fetch(`${route}/files/file_404`)).status).toBe(404);
  });

  it('keeps them in a Fetch `Response` too, and says them again when a proxy on the way dropped them', async () => {
    const came = new Response('<svg onload="x()"/>', { status: 200, headers: { 'content-type': 'image/svg+xml', 'content-length': '19', ...SAFE, 'x-other': 'y' } });
    const passed = fileResponse(came);
    expect(headersOf(passed)).toEqual({ 'content-type': 'image/svg+xml', 'content-length': '19', ...SAFE, 'cache-control': 'private, no-store' });
    expect(await passed.text()).toBe('<svg onload="x()"/>');

    const stripped = fileHeaders(new Response('x', { headers: { 'content-type': 'text/html', 'content-encoding': 'gzip', 'content-length': '7' } }));
    expect(stripped).toEqual({ 'content-type': 'text/html', 'content-disposition': 'attachment', 'content-security-policy': 'sandbox', 'x-content-type-options': 'nosniff', 'cache-control': 'private, no-store' });
    expect([...FILE_HEADERS]).toEqual(['content-type', 'content-length', 'content-range', 'accept-ranges']);
  });

  it('is a download that runs nothing whatever came from upstream: an `inline`, a loose policy, no `nosniff`', async () => {
    const loose = new Response('<script>document.cookie</script>', {
      headers: { 'content-type': 'text/html', 'content-disposition': 'inline; filename="page.html"', 'content-security-policy': "default-src *; script-src 'unsafe-inline'", 'x-content-type-options': 'sniff', 'cache-control': 'public, max-age=86400' },
    });
    const answer = fileResponse(loose);
    expect(headersOf(answer)).toMatchObject({ 'content-disposition': 'attachment; filename="page.html"', 'content-security-policy': 'sandbox', 'x-content-type-options': 'nosniff', 'cache-control': 'private, no-store', 'content-type': 'text/html' });
    expect(fileHeaders(new Response('x', { headers: { 'content-disposition': 'inline' } }))['content-disposition']).toBe('attachment');
    // The backend's own answer is the app's already: a Fetch route returns it as it is.
    const chat = await new FakeChatServer().start();
    open.push(chat);
    const loosened = new ChatClient({
      baseUrl: chat.url,
      token: 'aic_app',
      fetch: async (input, init) => {
        const came = await fetch(input, init);
        if (!String(input).endsWith('/content')) return came;
        return new Response(came.body, { status: came.status, headers: { 'content-type': 'text/html', 'content-disposition': 'inline' } });
      },
    });
    const backend = new ChatBackend({ client: loosened, store: new MemoryConversationStore(), sessionTokens: false });
    const file = await backend.uploadFile('alice', new TextEncoder().encode('x'), { filename: 'page.html' });
    expect(headersOf(await backend.fileContent('alice', file.id))).toMatchObject({ 'content-disposition': 'attachment', 'content-security-policy': 'sandbox', 'x-content-type-options': 'nosniff' });
  });

  it('reads nothing of the chat server\'s answer for a screen that is gone already, and is done', async () => {
    let cancelled = false;
    let pulls = 0;
    const body = () =>
      new ReadableStream<Uint8Array>({
        pull: (controller) => {
          pulls += 1;
          controller.enqueue(new Uint8Array(16));
        },
        cancel: () => {
          cancelled = true;
        },
      });
    let finished: Promise<void> | undefined;
    const server = createServer((_req, res) => {
      res.destroy();
      finished = proxyFile(res, new Response(body(), { headers: { 'content-type': 'application/octet-stream' } }));
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    open.push({ close: () => new Promise<void>((resolve) => { server.closeAllConnections(); server.close(() => resolve()); }) });
    await fetch(`http://127.0.0.1:${(server.address() as AddressInfo).port}/`).catch(() => undefined);
    await expect.poll(() => finished !== undefined).toBe(true);
    await finished;
    expect(cancelled).toBe(true);
    // A body's stream may be pulled once as it is made; nothing more is read of it.
    expect(pulls).toBeLessThanOrEqual(1);
  });

  it('stops reading the chat server\'s answer when the screen goes away', async () => {
    let cancelled = false;
    const body = new ReadableStream<Uint8Array>({
      pull: async (controller) => {
        controller.enqueue(new Uint8Array(64 * 1024));
        await new Promise((resolve) => setTimeout(resolve, 5));
      },
      cancel: () => {
        cancelled = true;
      },
    });
    const server = createServer((_req, res) => void proxyFile(res, new Response(body, { headers: { 'content-type': 'application/octet-stream' } })));
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    open.push({ close: () => new Promise<void>((resolve) => { server.closeAllConnections(); server.close(() => resolve()); }) });
    const control = new AbortController();
    const response = await fetch(`http://127.0.0.1:${(server.address() as AddressInfo).port}/`, { signal: control.signal });
    await response.body?.getReader().read();
    control.abort();
    await expect.poll(() => cancelled, { timeout: 3000 }).toBe(true);
  });
});
