/** One event of a server-sent stream, as its lines said it. */
export interface SseMessage {
  /** `id:`, when it was a number. */
  id: number | undefined;
  /** `event:`. */
  event: string | undefined;
  /** The `data:` lines, joined with a newline. */
  data: string;
}

/**
 * The events of a server-sent stream (`text/event-stream`), as they arrive.
 *
 * Comments (`:` lines, a keep-alive) are for the connection and are skipped;
 * an event with no `data:` is skipped; a last event the stream ends without a
 * blank line after is still given. The stream is read to its end, or until the
 * caller stops reading (the connection is closed then).
 */
export async function* readSse(body: ReadableStream<Uint8Array>): AsyncGenerator<SseMessage> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let pending = '';
  let block: { id?: number; event?: string; data: string[] } = { data: [] };
  const finish = (): SseMessage | undefined => {
    const done = block;
    block = { data: [] };
    return done.data.length > 0 ? { id: done.id, event: done.event, data: done.data.join('\n') } : undefined;
  };
  const line = (text: string): SseMessage | undefined => {
    if (text === '') return finish();
    if (text.startsWith(':')) return undefined;
    const colon = text.indexOf(':');
    const field = colon < 0 ? text : text.slice(0, colon);
    let value = colon < 0 ? '' : text.slice(colon + 1);
    if (value.startsWith(' ')) value = value.slice(1);
    if (field === 'id') {
      const id = Number(value.trim());
      block.id = Number.isInteger(id) && id >= 0 ? id : undefined;
    } else if (field === 'event') block.event = value.trim();
    else if (field === 'data') block.data.push(value);
    return undefined;
  };
  let ended = false;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (value) pending += decoder.decode(value, { stream: true });
      if (done) pending += decoder.decode();
      let end = pending.search(/\r\n|\n|\r/);
      // A lone "\r" at the very end may be the first half of "\r\n".
      while (end >= 0 && !(pending[end] === '\r' && end === pending.length - 1 && !done)) {
        const message = line(pending.slice(0, end));
        pending = pending.slice(pending[end] === '\r' && pending[end + 1] === '\n' ? end + 2 : end + 1);
        if (message) yield message;
        end = pending.search(/\r\n|\n|\r/);
      }
      if (done) break;
    }
    if (pending) {
      const message = line(pending);
      if (message) yield message;
    }
    const last = finish();
    if (last) yield last;
    ended = true;
  } finally {
    // The caller stopped reading before the end: the connection is let go.
    if (!ended) await reader.cancel().catch(() => undefined);
    reader.releaseLock();
  }
}
