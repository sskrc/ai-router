import { mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { Conversations, JsonFileConversationStore, MemoryConversationStore, type ConversationStore, type StoredConversation } from './index.js';

const conversation = (owner: string, id: string, extra: Partial<StoredConversation> = {}): StoredConversation => ({
  id,
  owner,
  title: 'T',
  title_overridden: false,
  model_id: null,
  pinned: false,
  last_prompt_tokens: null,
  last_context_length: null,
  created_at: 1,
  updated_at: 1,
  messages: [],
  cards: [],
  ...extra,
});

const directories: string[] = [];
afterEach(async () => {
  await Promise.all(directories.splice(0).map((directory) => rm(directory, { recursive: true, force: true })));
});

const stores: Array<[string, () => Promise<ConversationStore>]> = [
  ['MemoryConversationStore', async () => new MemoryConversationStore()],
  [
    'JsonFileConversationStore',
    async () => {
      const directory = await mkdtemp(join(tmpdir(), 'sdk-store-'));
      directories.push(directory);
      return new JsonFileConversationStore(directory);
    },
  ],
];

describe.each(stores)('%s', (_name, make) => {
  it('keeps a conversation for its owner, as a copy', async () => {
    const store = await make();
    const mine = conversation('alice', 'c1', { messages: [{ id: 'm', seq: 1, role: 'user', hidden: false, content: 'hi', thinking: '', status: 'complete', tool_trace: [], sources: [], presented_files: [], todos: [], attachments: [], created_at: 1, updated_at: 1, transcript: [{ role: 'user', content: 'hi' }] }] });
    await store.save(mine);
    mine.title = 'changed after saving';
    expect((await store.load('alice', 'c1'))?.title).toBe('T');
    expect((await store.load('alice', 'c1'))?.messages[0]?.transcript).toEqual([{ role: 'user', content: 'hi' }]);
    expect(await store.load('bob', 'c1')).toBeUndefined();
    expect((await store.list('alice')).map((item) => item.id)).toEqual(['c1']);
    expect(await store.list('bob')).toEqual([]);
    await store.remove('alice', 'c1');
    expect(await store.load('alice', 'c1')).toBeUndefined();
    await store.remove('alice', 'c1');
  });

  it('is what Conversations writes to, change after change', async () => {
    const store = await make();
    const conversations = new Conversations(store);
    const { id } = await conversations.create('alice', 'row-a');
    await Promise.all(Array.from({ length: 20 }, (_, n) => conversations.update('alice', id, (stored) => void stored.cards.push({ operation_id: `o${n}`, turn_id: 't', kind: 'k', approval_key: 'a', created_at: n }))));
    expect((await store.load('alice', id))?.cards).toHaveLength(20);
  });
});

describe('JsonFileConversationStore', () => {
  it('finds nothing at a name that could leave its directory, writes none, and takes an owner that is not a file name as it is', async () => {
    const directory = await mkdtemp(join(tmpdir(), 'sdk-store-'));
    directories.push(directory);
    const store = new JsonFileConversationStore(directory);
    expect(await store.load('alice', '../../etc/passwd')).toBeUndefined();
    await expect(store.remove('alice', '../../etc/passwd')).resolves.toBeUndefined();
    await expect(store.save(conversation('alice', 'a/b'))).rejects.toThrow(/not a name/);
    await store.save(conversation('alice@example.com', 'c1'));
    expect((await store.load('alice@example.com', 'c1'))?.owner).toBe('alice@example.com');
    expect((await readdir(directory))[0]).toMatch(/^[0-9a-f]{40}$/);
  });

  it('keeps two owners apart whatever their strings, and takes an owner of any length (RS-26)', async () => {
    const directory = await mkdtemp(join(tmpdir(), 'sdk-store-'));
    directories.push(directory);
    const store = new JsonFileConversationStore(directory);
    // The name `u-<hex of alice>` was made of 'alice' as well, and a plain owner of that name shared the directory.
    const plain = 'u-616c696365';
    await store.save(conversation('alice', 'c1'));
    await store.save(conversation(plain, 'c1', { title: 'the other one' }));
    expect((await readdir(directory)).length).toBe(2);
    expect((await store.load('alice', 'c1'))?.title).toBe('T');
    expect((await store.load(plain, 'c1'))?.title).toBe('the other one');
    await store.remove(plain, 'c1');
    expect(await store.load(plain, 'c1')).toBeUndefined();
    expect((await store.load('alice', 'c1'))?.title).toBe('T');
    // An owner of any length and any characters is a name too (a long one made the old name too long for a file).
    const long = 'user-' + 'é'.repeat(300);
    await store.save(conversation(long, 'c1'));
    expect((await store.load(long, 'c1'))?.owner).toBe(long);
  });

  it('leaves no half-written file behind, and does not give a file moved from another owner', async () => {
    const directory = await mkdtemp(join(tmpdir(), 'sdk-store-'));
    directories.push(directory);
    const store = new JsonFileConversationStore(directory);
    await store.save(conversation('alice', 'c1'));
    const own = (await readdir(directory))[0] as string;
    expect(await readdir(join(directory, own))).toEqual(['c1.json']);
    await store.save(conversation('bob', 'c2'));
    await writeFile(join(directory, own, 'c2.json'), JSON.stringify(conversation('bob', 'c2')));
    // What `load` does not give, `remove` does not take either.
    await store.remove('alice', 'c2');
    expect(await readdir(join(directory, own))).toContain('c2.json');
    expect(await store.load('alice', 'c2')).toBeUndefined();
    expect((await store.list('alice')).map((item) => item.id)).toEqual(['c1']);
  });

  it('survives a restart: a new store over the same directory has the conversation', async () => {
    const directory = await mkdtemp(join(tmpdir(), 'sdk-store-'));
    directories.push(directory);
    const created = await new Conversations(new JsonFileConversationStore(directory)).create('alice', null);
    expect((await new Conversations(new JsonFileConversationStore(directory)).list('alice'))[0]?.id).toBe(created.id);
  });
});
