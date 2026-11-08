import type { ScreenEvent } from '@sskrc/chat-types/turn';

/** How the card the user approved ran, as the app's tool or the chat server said. */
export type Execution =
  | { status: 'executed'; content: string; summary?: string; sources?: unknown[]; data?: unknown }
  | { status: 'failed'; error: string };

/**
 * A turn that is running, as the screen reads it: the screen's events in
 * order, kept until the turn is over, so a reader that comes late (a page that
 * was reloaded while the turn ran) gets them from the start, and a reader that
 * leaves does not stop the turn.
 */
export class LiveTurn {
  private readonly kept: ScreenEvent[] = [];
  private readonly waiting = new Set<() => void>();
  private over = false;

  /** The chat server's id of the turn, once it has said (`X-Turn-Id` of the stream). */
  turnId: string | undefined;
  /** The user asked to stop it. */
  stopRequested = false;
  /** Set when the turn was started by the click on a card (`ChatBackend.execute`): the card it runs. */
  claimedFor: string | undefined;
  /** How the approved card ran: settles once, when the server has said, or when the turn is over without it. */
  readonly execution: Promise<Execution>;
  private settleExecution!: (execution: Execution) => void;
  private stopListeners: Array<() => void> = [];
  /** Settles when the turn has been written into the conversation and its last event sent. */
  readonly done: Promise<void>;
  private finish!: () => void;

  constructor(
    readonly owner: string,
    readonly sessionId: string,
  ) {
    this.done = new Promise((resolve) => {
      this.finish = resolve;
    });
    this.execution = new Promise((resolve) => {
      this.settleExecution = resolve;
    });
  }

  /** Says how the card ran. Only the first says. */
  resolveExecution(execution: Execution): void {
    this.settleExecution(execution);
  }

  /** The user asks to stop it: whoever is reading the server's stream is told, and begins to give up on the server if it does not end the turn. */
  requestStop(): void {
    if (this.stopRequested) return;
    this.stopRequested = true;
    for (const listener of this.stopListeners) listener();
  }

  /** Called when a stop is asked (at once, if it was asked already). */
  onStop(listener: () => void): void {
    this.stopListeners.push(listener);
    if (this.stopRequested) listener();
  }

  get ended(): boolean {
    return this.over;
  }

  push(event: ScreenEvent): void {
    if (this.over) return;
    this.kept.push(event);
    this.wake();
  }

  /** No more events: the readers' streams end after the last one. */
  end(): void {
    if (this.over) return;
    this.over = true;
    this.wake();
    this.finish();
  }

  private wake(): void {
    for (const resume of this.waiting) resume();
    this.waiting.clear();
  }

  /**
   * The events from the `from`th, then those still to come, until the turn
   * ends. With `keepAliveMs`, a `null` is given when that long passes with
   * nothing, so a connection that is only waiting stays open.
   */
  async *read(from = 0, keepAliveMs?: number): AsyncGenerator<ScreenEvent | null> {
    let at = from;
    for (;;) {
      while (at < this.kept.length) yield this.kept[at++] as ScreenEvent;
      if (this.over) return;
      let timer: ReturnType<typeof setTimeout> | undefined;
      const woke = new Promise<'event' | 'quiet'>((resolve) => {
        const resume = () => resolve('event');
        this.waiting.add(resume);
        if (keepAliveMs) {
          timer = setTimeout(() => {
            this.waiting.delete(resume);
            resolve('quiet');
          }, keepAliveMs);
        }
      });
      const reason = await woke;
      if (timer) clearTimeout(timer);
      if (reason === 'quiet') yield null;
    }
  }

  /**
   * The events as a response the screen reads (`text/event-stream`): every event a
   * `data:` line, the last one `done`. The screen going away (the response
   * is cancelled, the connection closes) ends only this reading: the turn runs on.
   */
  response(options: { from?: number; keepAliveMs?: number } = {}): Response {
    const encoder = new TextEncoder();
    const events = this.read(options.from ?? 0, options.keepAliveMs ?? 15_000);
    const body = new ReadableStream<Uint8Array>({
      async pull(controller) {
        const next = await events.next();
        if (next.done) {
          controller.close();
          return;
        }
        controller.enqueue(encoder.encode(next.value === null ? ': keep-alive\n\n' : `data: ${JSON.stringify(next.value)}\n\n`));
      },
      cancel() {
        // A generator that is waiting for the next event ends when it comes (or at the next keep-alive); nothing waits for that here.
        void events.return(undefined);
      },
    });
    return new Response(body, {
      headers: { 'content-type': 'text/event-stream; charset=utf-8', 'cache-control': 'no-store', 'x-accel-buffering': 'no' },
    });
  }
}
