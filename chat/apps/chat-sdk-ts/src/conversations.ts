import { randomUUID } from 'node:crypto';
import type { ChatSession, MessageDetails, MessageView, SessionDetailResponse } from '@sskrc/ai-router-types/aiApi';
import type { ConversationStore, StoredCard, StoredConversation, StoredMessage } from './store.js';

/** A search hit: the conversation, and the message that matched. */
export interface ConversationHit {
  session_id: string;
  title: string;
  updated_at: number;
  message_id: string;
  seq: number;
  role: StoredMessage['role'];
  snippet: string;
}

/** How a user answered a card, as the stored trace records it. */
export type CardOutcome = 'approved' | 'rejected' | 'answered' | 'skipped';

const PAGE = 50;
const nowSeconds = (): number => Math.floor(Date.now() / 1000);

/** The conversation's name until the user picks one: the first line of the first message. */
export const autoTitle = (text: string): string => {
  const line = text.trim().split('\n', 1)[0]?.trim() ?? '';
  return line.length > 40 ? `${line.slice(0, 40)}…` : line;
};

const visible = (message: StoredMessage): boolean => !message.hidden && message.role !== 'system';

/**
 * The conversations of an app, over its store: what a chat screen asks of the
 * conversation store (the list, a page of messages, a rename, an edit that
 * cuts it) in the shapes `@sskrc/ai-router-types/aiApi` gives them, and what a
 * turn writes (`update`).
 *
 * Every change goes through `update`, which holds one conversation at a time:
 * the turn that is writing its answer and the screen that renames the
 * conversation do not lose each other's change.
 */
export class Conversations {
  private readonly locks = new Map<string, Promise<unknown>>();

  constructor(readonly store: ConversationStore) {}

  /** Run `change` on the conversation with nothing else changing it; the result is saved. `undefined` (nothing to save) when there is no such conversation. */
  async update<T>(owner: string, id: string, change: (conversation: StoredConversation) => T): Promise<T | undefined> {
    const key = `${owner}\n${id}`;
    const before = this.locks.get(key) ?? Promise.resolve();
    const run = before.then(async () => {
      const conversation = await this.store.load(owner, id);
      if (!conversation) return undefined;
      const result = change(conversation);
      await this.store.save(conversation);
      return result;
    });
    const tail = run.catch(() => undefined);
    this.locks.set(key, tail);
    void tail.then(() => {
      if (this.locks.get(key) === tail) this.locks.delete(key);
    });
    return run;
  }

  async get(owner: string, id: string): Promise<StoredConversation | undefined> {
    // After the change in flight, so what a caller reads is what was written before it asked.
    await (this.locks.get(`${owner}\n${id}`) ?? Promise.resolve());
    return this.store.load(owner, id);
  }

  // ---- What the screen asks of the store.

  async list(owner: string, limit = 200): Promise<ChatSession[]> {
    const all = await this.store.list(owner);
    return all
      .sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at - a.updated_at)
      .slice(0, limit)
      .map(summary);
  }

  async create(owner: string, modelId: string | null): Promise<ChatSession> {
    const now = nowSeconds();
    const conversation: StoredConversation = {
      id: randomUUID(),
      owner,
      title: '',
      title_overridden: false,
      model_id: modelId,
      pinned: false,
      last_prompt_tokens: null,
      last_context_length: null,
      created_at: now,
      updated_at: now,
      messages: [],
      cards: [],
    };
    await this.store.save(conversation);
    return summary(conversation);
  }

  /** The newest page of messages, or the page before the message `before`. Undefined: no such conversation. */
  async detail(owner: string, id: string, options: { before?: string; limit?: number } = {}): Promise<SessionDetailResponse | undefined> {
    const conversation = await this.get(owner, id);
    if (!conversation) return undefined;
    const shown = conversation.messages.filter(visible);
    const end = options.before === undefined ? shown.length : Math.max(0, shown.findIndex((message) => message.id === options.before));
    const start = Math.max(0, end - (options.limit ?? PAGE));
    return { ...summary(conversation), messages: shown.slice(start, end).map(view), has_more: start > 0 };
  }

  async patch(owner: string, id: string, patch: { title?: string; model_id?: string | null; pinned?: boolean }): Promise<ChatSession | undefined> {
    return this.update(owner, id, (conversation) => {
      if (patch.title !== undefined) {
        conversation.title = patch.title.trim().slice(0, 200);
        conversation.title_overridden = conversation.title !== '';
      }
      if (patch.model_id !== undefined) conversation.model_id = patch.model_id;
      if (patch.pinned !== undefined) conversation.pinned = patch.pinned;
      return summary(conversation);
    });
  }

  async remove(owner: string, id: string): Promise<void> {
    // After the change in flight, which would otherwise write the conversation back.
    await (this.locks.get(`${owner}\n${id}`) ?? Promise.resolve());
    await this.store.remove(owner, id);
  }

  /** Drop the message numbered `fromSeq` and everything after it (editing or retrying a message). */
  async truncate(owner: string, id: string, fromSeq: number): Promise<boolean> {
    const done = await this.update(owner, id, (conversation) => {
      const removed = conversation.messages.filter((message) => message.seq >= fromSeq);
      conversation.messages = conversation.messages.filter((message) => message.seq < fromSeq);
      // The cards of the turns that were cut go with them.
      const cut = new Set(removed.flatMap((message) => message.tool_trace.map(pendingId)));
      conversation.cards = conversation.cards.filter((card) => !cut.has(card.operation_id));
      conversation.updated_at = nowSeconds();
      return true;
    });
    return done ?? false;
  }

  async search(owner: string, query: string, limit = 20): Promise<ConversationHit[]> {
    const needle = query.trim().toLowerCase();
    if (!needle) return [];
    const hits: ConversationHit[] = [];
    for (const conversation of await this.store.list(owner)) {
      const found = [...conversation.messages].reverse().find((message) => visible(message) && message.content.toLowerCase().includes(needle));
      if (!found) continue;
      const at = found.content.toLowerCase().indexOf(needle);
      const from = Math.max(0, at - 30);
      hits.push({
        session_id: conversation.id,
        title: conversation.title,
        updated_at: conversation.updated_at,
        message_id: found.id,
        seq: found.seq,
        role: found.role,
        snippet: found.content.slice(from, at + needle.length + 60).replace(/\s+/g, ' ').trim(),
      });
    }
    return hits.sort((a, b) => b.updated_at - a.updated_at).slice(0, limit);
  }

  /** What a message's folded parts hold: the kept thinking, or the trace whole. */
  async messageDetails(owner: string, id: string, messageId: string, part: 'thinking' | 'trace'): Promise<MessageDetails | undefined> {
    const message = (await this.get(owner, id))?.messages.find((candidate) => candidate.id === messageId);
    if (!message) return undefined;
    return part === 'thinking'
      ? { thinking: message.thinking, thinking_chars: message.thinking.length, tool_trace: [] }
      : { tool_trace: message.tool_trace };
  }

  // ---- What the model reads, and the cards.

  /**
   * The `messages` of a turn: what each turn before added for the model, in
   * order (the router's `transcript_append`, kept as it came).
   */
  static transcriptOf(conversation: StoredConversation): unknown[] {
    return conversation.messages.flatMap((message) => message.transcript);
  }

  /**
   * The user answered the card: the stored trace shows it answered (a reload
   * must not draw it waiting again), and the card is no longer waiting.
   */
  static settleCard(conversation: StoredConversation, operationId: string, outcome: CardOutcome, answers?: unknown): void {
    conversation.cards = conversation.cards.filter((card) => card.operation_id !== operationId);
    for (const message of conversation.messages) Conversations.settleTrace(message.tool_trace, operationId, outcome, answers);
  }

  /** The same for a trace that is not (yet) in a conversation: the turn that is going on from the card holds a copy of its row's trace. */
  static settleTrace(trace: Array<Record<string, unknown>>, operationId: string, outcome: CardOutcome, answers?: unknown): void {
    for (const item of trace) {
      if (pendingId(item) !== operationId) continue;
      delete item.pending_operation;
      delete item.operation_error;
      if (outcome === 'approved') {
        item.operation_result = {};
        item.operation_status = 'executed';
      } else {
        item.operation_status = outcome;
        if (outcome === 'answered') item.question_answers = answers;
      }
    }
  }

  static findCard(conversation: StoredConversation, operationId: string): StoredCard | undefined {
    return conversation.cards.find((card) => card.operation_id === operationId);
  }
}

const summary = (conversation: StoredConversation): ChatSession => {
  const shown = conversation.messages.filter(visible);
  const last = shown[shown.length - 1];
  return {
    id: conversation.id,
    title: conversation.title,
    title_overridden: conversation.title_overridden,
    model_id: conversation.model_id,
    pinned: conversation.pinned,
    last_prompt_tokens: conversation.last_prompt_tokens,
    last_context_length: conversation.last_context_length,
    created_at: conversation.created_at,
    updated_at: conversation.updated_at,
    message_count: shown.length,
    preview: last ? (last.content.trim().split('\n', 1)[0] ?? '').slice(0, 120) || null : null,
  };
};

/** A message as a conversation opens: the thinking as its length and last line (its text is `messageDetails`). */
const view = (message: StoredMessage): MessageView => ({
  id: message.id,
  seq: message.seq,
  role: message.role,
  content: message.content,
  thinking_chars: message.thinking.length,
  thinking_tail: message.thinking ? (message.thinking.trim().split('\n').pop() ?? null) : null,
  tool_trace: message.tool_trace.length > 0 ? message.tool_trace : null,
  sources: message.sources.length > 0 ? message.sources : null,
  presented_files: message.presented_files.length > 0 ? message.presented_files : null,
  todos: message.todos.length > 0 ? message.todos : null,
  status: message.status,
  created_at: message.created_at,
  updated_at: message.updated_at,
  ...(message.row_id !== undefined ? { row_id: message.row_id } : {}),
  attachments: message.attachments,
});

/** The id of the card a trace item is waiting on, if it is. */
const pendingId = (item: Record<string, unknown>): string | undefined => {
  const id = (item.pending_operation as { operation_id?: unknown } | undefined)?.operation_id;
  return typeof id === 'string' ? id : undefined;
};
