import { createHash } from 'node:crypto';
import { defineHostTool, HostToolFailure } from '@rag-system/ai-router-sdk';
import type { Notes } from './notes.ts';

/** What `preview` showed, as a mark: `execute` does only this. */
const pinned = (note: { title: string; body: string }): string => createHash('sha256').update(JSON.stringify([note.title, note.body])).digest('hex');

const readNote = (input: unknown): { title: string; body: string } => {
  const { title, body } = (input ?? {}) as { title?: unknown; body?: unknown };
  if (typeof title !== 'string' || title.trim() === '' || title.length > 80) throw new HostToolFailure('`title` must be a text of 1 to 80 characters');
  if (typeof body !== 'string' || body.length > 5000) throw new HostToolFailure('`body` must be a text of at most 5000 characters');
  return { title: title.trim(), body };
};

/**
 * The app's own tools: what the model can do in this app and nowhere else.
 *
 * `save_note` changes something, so it waits for the user's click: `preview` makes the card the user is shown, and
 * `execute` runs only after the click, and only for what the card showed (`operationRef`).
 * `list_notes` only reads, so it runs at once.
 */
export const createTools = (notes: Notes, options: { delayMs?: number } = {}) => [
  defineHostTool<{ title: string; body: string }>({
    name: 'save_note',
    description: 'Save a note for the user. Use it when the user asks to keep, remember or write down something. The user confirms before it is saved.',
    inputSchema: {
      type: 'object',
      properties: {
        title: { type: 'string', description: 'A short title (at most 80 characters)' },
        body: { type: 'string', description: 'The note\'s text' },
      },
      required: ['title', 'body'],
      additionalProperties: false,
    },
    // It brings nothing into the chat (it only writes what the user was shown): the one tool here that says `reads: false`.
    reads: false,
    approval: 'always',
    display: 'Save a note',
    targetArgs: ['title'],
    validate: readNote,
    preview: (note) => {
      const lines = note.body.split('\n').length;
      return {
        card: {
          title: 'Save a note',
          summary: `Save the note "${note.title}" with ${lines} line${lines === 1 ? '' : 's'}`,
          preview: { format: 'text', body: note.body },
        },
        operationRef: pinned(note),
      };
    },
    execute: async (note, context) => {
      if (context.operationRef !== pinned(note)) throw new HostToolFailure('The note is not the one on the card. Ask again.');
      if (options.delayMs) await new Promise((resolve) => setTimeout(resolve, options.delayMs));
      try {
        const saved = await notes.save(context.owner, note);
        return { content: `Saved the note "${saved.title}".`, summary: saved.title };
      } catch (error) {
        // What the model and the user are told is not the server's paths: the cause is in this server's log.
        console.error('save_note:', error);
        throw new HostToolFailure('The note could not be saved.', { retryable: true });
      }
    },
  }),
  defineHostTool<Record<string, never>>({
    name: 'list_notes',
    description: 'List the titles of the user\'s saved notes.',
    inputSchema: { type: 'object', properties: {}, additionalProperties: false },
    reads: true,
    display: 'List the notes',
    execute: async (_args, context) => {
      const all = await notes.list(context.owner);
      if (all.length === 0) return 'There are no notes.';
      return {
        content: all.map((note, at) => `${at + 1}. ${note.title}`).join('\n'),
        // The screen shows the notes as files of this app's: by this app's own ids, with a name, a kind and a
        // size. The page gives the chat no viewer of them (public/main.js), so they are shown and open nothing.
        data: { presented_files: all.map((note) => ({ id: note.id, name: note.title, kind: 'text', size: Buffer.byteLength(note.body), place: 'Notes' })) },
      };
    },
  }),
];
