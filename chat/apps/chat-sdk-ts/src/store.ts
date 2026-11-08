import { createHash } from 'node:crypto';
import { mkdir, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import type { ChatAttachmentRow, MessageRole, MessageStatus } from '@sskrc/chat-types/chatApi';

/**
 * What an app keeps of a conversation (the chat server keeps none): the rows the
 * screen draws, and what each turn handed back to be sent again as the next
 * turn's `messages`.
 */
export interface StoredMessage {
  id: string;
  /** Where it sits in the conversation. Editing a message cuts the conversation from here. */
  seq: number;
  role: MessageRole;
  /** A follow-up's own message: the model reads it, the screen does not draw it. */
  hidden: boolean;
  content: string;
  thinking: string;
  status: MessageStatus;
  tool_trace: Array<Record<string, unknown>>;
  sources: Array<Record<string, unknown>>;
  presented_files: Array<Record<string, unknown>>;
  todos: Array<Record<string, unknown>>;
  attachments: ChatAttachmentRow[];
  /** The row that answered (`turn_end.row`: under a bundle, the member that took the last step). */
  row_id?: string;
  created_at: number;
  updated_at: number;
  /**
   * What the turn this message answers added for the model, in order (the
   * server's `transcript_append`, which it reads back as it is: the calls, the
   * results, the thinking's signatures). Only an assistant message has any.
   */
  transcript: unknown[];
}

/** A card the chat server stopped a turn for, kept until the user answers it. */
export interface StoredCard {
  operation_id: string;
  /** The turn that made it: the answer is sent to that turn. */
  turn_id: string;
  /** The server's kind of it (`host_tool`, `web_search`, `ask_user`, ...). */
  kind: string;
  approval_key: string;
  /** The questions of an `ask_user` card. */
  questions?: unknown[];
  created_at: number;
}

export interface StoredConversation {
  id: string;
  /** The app's name for the user it belongs to. A conversation is only ever read for its owner. */
  owner: string;
  title: string;
  title_overridden: boolean;
  model_id: string | null;
  pinned: boolean;
  last_prompt_tokens: number | null;
  last_context_length: number | null;
  created_at: number;
  updated_at: number;
  messages: StoredMessage[];
  cards: StoredCard[];
}

/**
 * Where an app keeps its conversations. The SDK decides nothing about it: a
 * database, a file, a memory. A conversation is read and written whole, and
 * the SDK takes care that two writes to one conversation do not overlap.
 */
export interface ConversationStore {
  /** The owner's conversations, in no particular order. */
  list(owner: string): Promise<StoredConversation[]>;
  load(owner: string, id: string): Promise<StoredConversation | undefined>;
  save(conversation: StoredConversation): Promise<void>;
  remove(owner: string, id: string): Promise<void>;
}

const copy = <T>(value: T): T => structuredClone(value);

/** Conversations in memory, gone with the process: for tests and for trying. */
export class MemoryConversationStore implements ConversationStore {
  private readonly held = new Map<string, StoredConversation>();

  async list(owner: string): Promise<StoredConversation[]> {
    return [...this.held.values()].filter((conversation) => conversation.owner === owner).map(copy);
  }

  async load(owner: string, id: string): Promise<StoredConversation | undefined> {
    const found = this.held.get(`${owner}\n${id}`);
    return found ? copy(found) : undefined;
  }

  async save(conversation: StoredConversation): Promise<void> {
    this.held.set(`${conversation.owner}\n${conversation.id}`, copy(conversation));
  }

  async remove(owner: string, id: string): Promise<void> {
    this.held.delete(`${owner}\n${id}`);
  }
}

const SAFE = /^[A-Za-z0-9_-]{1,128}$/;
const safe = (value: string, what: string): string => {
  if (!SAFE.test(value)) throw new Error(`${what} "${value}" is not a name a file can carry (letters, digits, "_" and "-")`);
  return value;
};

/**
 * Conversations as JSON files in one directory: `<hash of the owner>/<id>.json`, one file
 * for each. A write goes to a temporary file and is renamed over the old one, so
 * a crash leaves the old conversation or the new one, never half of either. The
 * simplest thing that survives a restart; an app with many users or much
 * traffic keeps them in its database (`ConversationStore`).
 */
export class JsonFileConversationStore implements ConversationStore {
  constructor(private readonly directory: string) {}

  private place(owner: string, id?: string): string {
    // The owner is the app's own string (an email, a number, anything): its directory is named by a hash of it, so that two
    // owners never share one (a name made of the owner could be another owner's, and one of any length is a name a file can carry).
    const name = createHash('sha256').update(owner).digest('hex').slice(0, 40);
    return id === undefined ? join(this.directory, name) : join(this.directory, name, `${safe(id, 'conversation id')}.json`);
  }

  async list(owner: string): Promise<StoredConversation[]> {
    let names: string[];
    try {
      names = await readdir(this.place(owner));
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return [];
      throw error;
    }
    const found: StoredConversation[] = [];
    for (const name of names) {
      if (!name.endsWith('.json')) continue;
      const conversation = await this.load(owner, name.slice(0, -'.json'.length));
      if (conversation) found.push(conversation);
    }
    return found;
  }

  async load(owner: string, id: string): Promise<StoredConversation | undefined> {
    // An id that is not a name a file can carry is not one of ours (a screen's request names it): there is no such conversation.
    if (!SAFE.test(id)) return undefined;
    let text: string;
    try {
      text = await readFile(this.place(owner, id), 'utf8');
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return undefined;
      throw error;
    }
    const conversation = JSON.parse(text) as StoredConversation;
    // A file moved from another owner's directory is not this owner's.
    return conversation.owner === owner ? conversation : undefined;
  }

  async save(conversation: StoredConversation): Promise<void> {
    const file = this.place(conversation.owner, conversation.id);
    await mkdir(this.place(conversation.owner), { recursive: true, mode: 0o700 });
    const temporary = `${file}.${process.pid}.tmp`;
    await writeFile(temporary, JSON.stringify(conversation), { mode: 0o600 });
    await rename(temporary, file);
  }

  async remove(owner: string, id: string): Promise<void> {
    if (!SAFE.test(id)) return;
    // The owner's directory is the owner's alone, but a file moved in from another is not removed as theirs: what `load` does not give, `remove` does not take.
    if (!(await this.load(owner, id))) return;
    await rm(this.place(owner, id), { force: true });
  }
}
