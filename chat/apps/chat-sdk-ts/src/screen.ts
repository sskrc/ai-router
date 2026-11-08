import type { ScreenEvent, TurnStreamEvent } from '@sskrc/chat-types/turn';

/**
 * What the chat screen (`<ai-chat>`, `@sskrc/chat-ui`) is sent of what
 * the chat server streams of a turn.
 *
 * The screen reads the events the harness's loop makes (`ScreenEvent`);
 * The chat server says the same events with three differences
 * (`@sskrc/chat-types/turn`), taken up here and nowhere else:
 *
 * - `content` is `draft_token` (a step's text, which `step` says) or `token`
 *   (an error told as the answer, a limit reached);
 * - `tool_end` is `tool_result` or `tool_error` (`ok` says which), and the card of
 *   a call comes as an event of its own after it (`approval_required`, `ask_user`)
 *   where the screen has it on the result (`pending_operation`);
 * - `session`, `metadata` and `done` are not the server's: the turn's driver makes them.
 *
 * Plain JSON in, plain JSON out: the ledger holds what a conversation's row keeps of
 * the turn (the trace of the calls, drawn again by a reload).
 */
type Json = Record<string, unknown>;

/** A card the chat server stopped the turn for, as the screen reads it of the server's event. */
export interface CardSeen {
  operationId: string;
  /** The server's kind of the card: `host_tool` for a tool of the app's, else the harness's own (`web_search`, `mcp_call`, ...). */
  kind: string;
  approvalKey: string;
  card: Json;
  /** The questions of an `ask_user` card. */
  questions: unknown[] | undefined;
}

const asJson = (value: unknown): Json => (value !== null && typeof value === 'object' && !Array.isArray(value) ? (value as Json) : {});
const text = (value: unknown): string => (typeof value === 'string' ? value : '');

const withoutSeq = (event: Json): Json => {
  const { seq: _seq, ...rest } = event;
  void _seq;
  return rest;
};

/** The screen's operation for a card of the harness's own or of an app's tool: the fields it reads, made of the generic card the server sends. */
export const builtinOperation = (seen: CardSeen): Json => {
  const card = seen.card;
  const preview = asJson(card.preview);
  const shown: Json = { summary: text(card.summary) };
  if (typeof preview.body === 'string' && typeof preview.format === 'string') {
    if (preview.format === 'diff') shown.diff = preview.body;
    else shown.arguments = preview.body;
  }
  return {
    operation_id: seen.operationId,
    kind: text(card.kind) || seen.kind,
    approval_key: seen.approvalKey,
    preview: shown,
    target: { path: '', name: text(card.title) },
    card,
  };
};

/** The screen's operation for a question: what `ask_user` made when the loop ran in the screen's own server. */
export const questionOperation = (seen: CardSeen): Json => ({
  operation_id: seen.operationId,
  kind: 'ask_user',
  arguments: { questions: seen.questions ?? [] },
  preview: { summary: text(seen.card.summary) },
  target: { path: '', name: 'ask_user' },
  approval_key: seen.approvalKey,
});

export const cardSeen = (event: Json, kind: 'approval_required' | 'ask_user'): CardSeen => ({
  operationId: text(event.operation_id),
  kind: kind === 'ask_user' ? 'ask_user' : text(event.kind),
  approvalKey: text(event.approval_key),
  card: asJson(event.card),
  questions: kind === 'ask_user' ? (Array.isArray(event.questions) ? event.questions : []) : undefined,
});

/** The screen's `pending_operation` for a card. */
export const pendingOperation = (seen: CardSeen): Json => (seen.kind === 'ask_user' ? questionOperation(seen) : builtinOperation(seen));

/** A server's `tool_end` as the loop's result event: `ok` is which of the two the loop made, and the card, if there is one, rides on it. */
const toolResultOf = (end: Json, pending: Json | undefined): ScreenEvent => {
  const result = withoutSeq(end);
  const ok = typeof result.ok === 'boolean' ? result.ok : result.error === undefined || result.error === null;
  delete result.ok;
  if (pending) result.pending_operation = pending;
  result.type = ok ? 'tool_result' : 'tool_error';
  return result as unknown as ScreenEvent;
};

/** The end of the call a card came with when its `tool_end` was not seen: the card alone, as an unnamed tool's result. */
const loneEnd = (card: Json): Json => ({ type: 'tool_end', ok: true, tool: '', call_id: card.operation_id ?? null, step: 0, content: '' });

/**
 * One turn's events as the screen has them, one server event at a time.
 *
 * A call's end waits for the next event: with a card after it, the card rides
 * on the result; without, the result goes alone. The trace keeps what the
 * screen was sent, for the conversation's row.
 */
export class ScreenLedger {
  /** The calls of the turn as the screen has them (`tool_start`, the result, the text of a step that was not the answer). */
  readonly trace: Json[];
  /** What streamed of the answer: what the row keeps when the turn's end never comes. */
  drafted = '';
  private held: Json | undefined;

  /** `trace` starts with what the row already holds, when the turn goes on from a card. */
  constructor(trace: Json[] = []) {
    this.trace = trace;
  }

  /**
   * The screen's events for one event of the server, in order. `card` makes the
   * pending operation the screen is shown of a card (and keeps the card for
   * the click, so it is the driver's).
   */
  screen(event: TurnStreamEvent, card: (seen: CardSeen) => Json): ScreenEvent[] {
    const json = event as unknown as Json;
    const out: ScreenEvent[] = [];
    switch (event.type) {
      case 'approval_required':
      case 'ask_user': {
        const pending = card(cardSeen(json, event.type));
        // A card is the end of the call it came after.
        out.push(this.finished(this.held ?? loneEnd(json), pending));
        this.held = undefined;
        break;
      }
      case 'tool_end':
        out.push(...this.flush());
        this.held = json;
        break;
      default: {
        out.push(...this.flush());
        const mapped = this.plain(json, event.type);
        if (mapped) out.push(mapped);
      }
    }
    return out;
  }

  /** The held end, when no card followed it. */
  flush(): ScreenEvent[] {
    if (!this.held) return [];
    const end = this.held;
    this.held = undefined;
    return [this.finished(end, undefined)];
  }

  private finished(end: Json, pending: Json | undefined): ScreenEvent {
    const result = toolResultOf(end, pending);
    this.trace.push(result as unknown as Json);
    return result;
  }

  private plain(event: Json, kind: string): ScreenEvent | undefined {
    switch (kind) {
      case 'content': {
        const mapped = { ...withoutSeq(event) };
        this.drafted += text(mapped.content);
        mapped.type = mapped.step !== undefined && mapped.step !== null ? 'draft_token' : 'token';
        return mapped as unknown as ScreenEvent;
      }
      case 'tool_start': {
        const mapped = withoutSeq(event);
        this.trace.push(mapped);
        return mapped as unknown as ScreenEvent;
      }
      case 'assistant_text': {
        const mapped = withoutSeq(event);
        if (text(mapped.content).trim() !== '') this.trace.push(mapped);
        return mapped as unknown as ScreenEvent;
      }
      case 'thinking':
      case 'tool_draft':
      case 'context':
      case 'todo':
      case 'status':
      case 'subagent_start':
      case 'subagent_done':
        return withoutSeq(event) as unknown as ScreenEvent;
      // What the server says of the turn itself is the driver's.
      default:
        return undefined;
    }
  }
}
