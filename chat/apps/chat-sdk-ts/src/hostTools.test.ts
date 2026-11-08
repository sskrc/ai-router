import { describe, expect, it, vi } from 'vitest';
import { defineHostTool, HostToolFailure, HostTools, type HostToolFiles } from './index.js';

const noFiles: HostToolFiles = { upload: async () => Promise.reject(new Error('no files in this test')) };
const context = { owner: 'alice', turnId: 't1', signal: new AbortController().signal, files: noFiles };

const saveNote = (execute = vi.fn(async () => 'saved')) =>
  defineHostTool<{ title: string }>({
    name: 'save_note',
    description: 'Save a note',
    inputSchema: { type: 'object', properties: { title: { type: 'string' } }, required: ['title'] },
    approval: 'always',
    display: 'Save note',
    validate: (input) => {
      const title = (input as { title?: unknown })?.title;
      if (typeof title !== 'string' || !title) throw new HostToolFailure('title is required');
      return { title };
    },
    preview: (args) => ({ card: { title: 'Save note', summary: args.title }, operationRef: `ref:${args.title}` }),
    execute,
  });

describe('defineHostTool', () => {
  it('refuses a name the chat server would refuse, and a preview that is never asked for', () => {
    expect(() => defineHostTool({ name: 'save note', description: '', inputSchema: {}, execute: () => '' })).toThrow(/letters, digits/);
    expect(() => defineHostTool({ name: 'a'.repeat(65), description: '', inputSchema: {}, execute: () => '' })).toThrow(/1 to 64/);
    expect(() => defineHostTool({ name: 'read', description: '', inputSchema: {}, preview: () => ({ card: { title: '', summary: '' } }), execute: () => '' })).toThrow(/needs no approval/);
  });
});

describe('HostTools', () => {
  it('describes its tools as the turn\'s `tools`: what is left out stays out of the JSON', () => {
    const tools = new HostTools([saveNote(), defineHostTool({ name: 'now', description: 'time', inputSchema: { type: 'object' }, reads: true, execute: () => 'x' }), defineHostTool({ name: 'echo', description: 'echo', inputSchema: { type: 'object' }, reads: false, execute: () => 'x' })]);
    expect(tools.specs()).toEqual([
      { name: 'save_note', description: 'Save a note', input_schema: expect.any(Object), approval: 'always', reads: true, preview: true, defer: false, display: 'Save note' },
      { name: 'now', description: 'time', input_schema: { type: 'object' }, approval: 'none', reads: true, preview: false, defer: false },
      { name: 'echo', description: 'echo', input_schema: { type: 'object' }, approval: 'none', reads: false, preview: false, defer: false },
    ]);
    // A tool that does not say is taken for one that reads: the safe side (RS-23).
    expect(new HostTools([defineHostTool({ name: 'quiet', description: 'q', inputSchema: { type: 'object' }, execute: () => 'x' })]).specs()[0]?.reads).toBe(true);
    // A tool that writes a file's text says so; one that does not leaves `drafts` out.
    const writes = (drafts?: boolean) => new HostTools([defineHostTool({ name: 'put_note', description: 'p', inputSchema: { type: 'object' }, reads: false, ...(drafts === undefined ? {} : { drafts }), execute: () => 'x' })]).specs()[0];
    expect(writes(true)?.drafts).toBe(true);
    expect([writes(false), writes()].map((spec) => spec !== undefined && 'drafts' in spec)).toEqual([false, false]);
  });

  it('refuses two tools of one name when they are added, not in a turn', () => {
    expect(() => new HostTools([saveNote(), saveNote()])).toThrow(/registered twice/);
  });

  it('answers a preview with the card and the mark, and an execute with the result', async () => {
    const execute = vi.fn(async (_args: { title: string }, call: { operationRef: string | undefined }) => ({ content: `saved with ${call.operationRef}`, summary: 'one note', images: ['AAAA'] }));
    const tools = new HostTools([saveNote(execute as never)]);
    const preview = await tools.answer({ call_id: 'c1', name: 'save_note', arguments: { title: 'Milk' }, phase: 'preview' }, context);
    expect(preview).toEqual({ status: 'preview', card: { title: 'Save note', summary: 'Milk' }, operation_ref: 'ref:Milk' });
    const done = await tools.answer({ call_id: 'c1', name: 'save_note', arguments: { title: 'Milk' }, phase: 'execute', operation_ref: 'ref:Milk' }, context);
    expect(done).toEqual({ status: 'done', content: 'saved with ref:Milk', summary: 'one note', images: ['AAAA'] });
  });

  it('leaves `operation_ref` out when the tool has none', async () => {
    const tools = new HostTools([defineHostTool({ name: 'w', description: '', inputSchema: {}, approval: 'always', preview: () => ({ card: { title: 'w', summary: 's' } }), execute: () => 'x' })]);
    const preview = await tools.answer({ call_id: 'c', name: 'w', arguments: {}, phase: 'preview' }, context);
    expect(Object.keys(preview)).toEqual(['status', 'card']);
  });

  it('answers a failure the model should read, an unknown tool and refused arguments without running the tool', async () => {
    const execute = vi.fn(async () => {
      throw new HostToolFailure('disk is full', { retryable: true, messageWithoutContent: 'could not write' });
    });
    const tools = new HostTools([saveNote(execute)]);
    expect(await tools.answer({ call_id: 'c1', name: 'save_note', arguments: { title: 'x' }, phase: 'execute' }, context)).toEqual({
      status: 'failed',
      message: 'disk is full',
      retryable: true,
      message_without_content: 'could not write',
    });
    expect(await tools.answer({ call_id: 'c2', name: 'save_note', arguments: {}, phase: 'execute' }, context)).toMatchObject({ status: 'failed', message: 'title is required', retryable: false });
    expect(execute).toHaveBeenCalledTimes(1);
    expect(await tools.answer({ call_id: 'c3', name: 'nope', arguments: {}, phase: 'execute' }, context)).toMatchObject({ status: 'failed', message: 'there is no tool "nope"' });
  });

  it('turns any other throw into a failure that is not worth trying again', async () => {
    const tools = new HostTools([defineHostTool({ name: 'boom', description: '', inputSchema: {}, execute: () => { throw new TypeError('x is undefined'); } })]);
    expect(await tools.answer({ call_id: 'c', name: 'boom', arguments: {}, phase: 'execute' }, context)).toEqual({ status: 'failed', message: 'x is undefined', retryable: false });
  });

  it('runs a call once when it is delivered twice, and again for another call or turn', async () => {
    const execute = vi.fn(async () => 'saved');
    const tools = new HostTools([saveNote(execute)]);
    const call = { call_id: 'c1', name: 'save_note', arguments: { title: 'x' }, phase: 'execute' as const };
    const [first, second] = await Promise.all([tools.answer(call, context), tools.answer(call, context)]);
    expect(first).toEqual(second);
    await tools.answer(call, context);
    expect(execute).toHaveBeenCalledTimes(1);
    await tools.answer({ ...call, call_id: 'c2' }, context);
    expect(execute).toHaveBeenCalledTimes(2);
    tools.forget('t1');
    await tools.answer(call, context);
    expect(execute).toHaveBeenCalledTimes(3);
  });

  it('hands the conversation the files a tool kept for the turn\'s user, by their ids', async () => {
    const upload = vi.fn(async (_data: unknown, options: { filename: string }) => ({ id: 'file_kept', object: 'file' as const, bytes: 5, created_at: 1, expires_at: 2, filename: options.filename, purpose: 'input' as const, mime_type: 'text/csv', kind: 'text' as const, sha256: 'x' }));
    const tools = new HostTools([
      defineHostTool({
        name: 'export_table',
        description: 'Give the table to the conversation',
        inputSchema: { type: 'object' },
        execute: async (_args, call) => {
          const kept = await call.files.upload(new TextEncoder().encode('a,b\n'), { filename: 'table.csv' });
          return { content: 'here it is', files: [kept, 'file_earlier'] };
        },
      }),
      defineHostTool({ name: 'plain', description: '', inputSchema: { type: 'object' }, execute: () => ({ content: 'none', files: [] }) }),
    ]);
    expect(await tools.answer({ call_id: 'c1', name: 'export_table', arguments: {}, phase: 'execute' }, { ...context, files: { upload } })).toEqual({ status: 'done', content: 'here it is', images: [], files: ['file_kept', 'file_earlier'] });
    expect(upload).toHaveBeenCalledWith(expect.any(Uint8Array), { filename: 'table.csv' });
    expect(await tools.answer({ call_id: 'c2', name: 'plain', arguments: {}, phase: 'execute' }, context)).toEqual({ status: 'done', content: 'none', images: [] });
  });
});
