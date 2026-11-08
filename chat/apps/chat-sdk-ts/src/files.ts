import type { ServerResponse } from 'node:http';

/**
 * Passing a chat file on to the app's screen (`ChatBackend.fileContent`, `ChatClient.fileContent`).
 *
 * The chat server answers a file's bytes as a download that runs nothing: `Content-Disposition: attachment`,
 * `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox`, with the type it found in the
 * bytes, or the one the tool that made it gave. A tool may make a page (`create_simulation` writes HTML, `run_code`
 * an SVG): an app that copies only the body and the type serves that page from its own origin, where its
 * scripts run with the app's cookies. So the app's route answers with `fileHeaders`, through `proxyFile` (Node's
 * `http`) or `fileResponse` (a Fetch `Response`): what the bytes are is passed on, and what keeps them from
 * running is the app's own, whatever came from upstream (a proxy on the way may drop a header or loosen one).
 */

/** The headers of a file's answer that are passed on as they came: what the bytes are, and which of them. */
export const FILE_HEADERS = ['content-type', 'content-length', 'content-range', 'accept-ranges'] as const;

/**
 * What every file's answer carries, whatever came: a download (`attachment`, with the name it came with), of
 * the type said (`nosniff`), that runs nothing and reaches nothing when it is opened all the same (`sandbox`),
 * and that no shared cache keeps (it is one user's).
 */
const ALWAYS: Readonly<Record<string, string>> = {
  'x-content-type-options': 'nosniff',
  'content-security-policy': 'sandbox',
  'cache-control': 'private, no-store',
};

/** `attachment`, with the parameters (the file's name) of what came: an `inline` or no disposition is a download all the same. */
const attachment = (came: string | null): string => {
  if (came === null) return 'attachment';
  // The disposition's type is what comes before the first `;`; the rest are its parameters.
  const parameters = came.indexOf(';');
  return parameters < 0 ? 'attachment' : `attachment${came.slice(parameters)}`;
};

/** The headers the app's answer to its screen carries: `FILE_HEADERS` as the chat server sent them, and the ones that keep the file from running, always. */
export const fileHeaders = (file: Response): Record<string, string> => {
  const headers: Record<string, string> = {};
  for (const name of FILE_HEADERS) {
    const value = file.headers.get(name);
    if (value === null) continue;
    // A length is of the bytes as they were sent: when a proxy encoded them, `fetch` hands them on decoded.
    if (name === 'content-length' && file.headers.has('content-encoding')) continue;
    headers[name] = value;
  }
  headers['content-type'] ??= 'application/octet-stream';
  headers['content-disposition'] = attachment(file.headers.get('content-disposition'));
  return { ...headers, ...ALWAYS };
};

/** A file's answer as a Fetch `Response` of the app's (a route of Hono, Next.js, Deno, Bun …): the status, the bytes and `fileHeaders`. */
export const fileResponse = (file: Response): Response => new Response(file.body, { status: file.status, headers: fileHeaders(file) });

/**
 * A file's answer written to a Node `http` response: the status and `fileHeaders`, then the bytes as they come.
 * When the screen goes away (before or while the bytes go), the reading of the chat server's answer stops, and
 * so does this.
 */
export const proxyFile = async (res: ServerResponse, file: Response): Promise<void> => {
  // The screen is gone already: nothing is written, and the chat server's answer is not read.
  if (res.destroyed || res.writableEnded) {
    await file.body?.cancel().catch(() => undefined);
    return;
  }
  res.writeHead(file.status, fileHeaders(file));
  if (!file.body) return void res.end();
  const reader = file.body.getReader();
  const gone = () => void reader.cancel().catch(() => undefined);
  res.once('close', gone);
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done || res.destroyed) break;
      if (!res.write(value)) {
        // `close` has come already when the response is destroyed: it is not waited for.
        if (res.destroyed) break;
        await new Promise<void>((resolve) => {
          const go = () => {
            res.off('drain', go);
            res.off('close', go);
            resolve();
          };
          res.once('drain', go);
          res.once('close', go);
        });
        if (res.destroyed) break;
      }
    }
    if (res.destroyed) gone();
    else res.end();
  } catch {
    // The screen went away, or the chat server's answer broke off: what was sent is all there is.
    gone();
    res.destroy();
  } finally {
    res.off('close', gone);
  }
};
