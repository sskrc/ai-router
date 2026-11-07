import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { HostTools } from './index.js';
import { McpError, McpStdioClient, mcpHostTools } from './mcp.js';

// An MCP server over stdio, as a few lines of Python: the handshake, two pages of tools, a text tool, a tool
// that fails, a tool that answers a picture, and a tool that sleeps. It also asks its client for the roots and
// logs on stdout (a server that does so must not confuse the client).
const SERVER = String.raw`
import json, sys, time, os
def send(m): sys.stdout.write(json.dumps(m) + "\n"); sys.stdout.flush()
TOOLS = [
  {"name": "echo", "description": "Echo the text back", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}, "annotations": {"readOnlyHint": True}},
  {"name": "write.file", "description": "Write a file", "inputSchema": {"type": "object"}},
  {"name": "fail", "inputSchema": {"type": "object"}},
  {"name": "picture", "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": True}},
  {"name": "slow", "inputSchema": {"type": "object"}},
  {"name": "env", "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": True}},
]
for line in sys.stdin:
  if not line.strip(): continue
  m = json.loads(line)
  mid, method, p = m.get("id"), m.get("method"), m.get("params") or {}
  if method == "initialize":
    print("starting up (a log line on stdout)"); sys.stdout.flush()
    send({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": p["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "probe", "version": "9"}}})
    send({"jsonrpc": "2.0", "id": "srv-1", "method": "roots/list"})
  elif method == "tools/list":
    if p.get("cursor") == "page2": send({"jsonrpc": "2.0", "id": mid, "result": {"tools": TOOLS[3:]}})
    else: send({"jsonrpc": "2.0", "id": mid, "result": {"tools": TOOLS[:3], "nextCursor": "page2"}})
  elif method == "tools/call":
    name, a = p["name"], p.get("arguments") or {}
    if name == "echo": send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": "echo: " + a.get("text", "")}]}})
    elif name == "fail": send({"jsonrpc": "2.0", "id": mid, "result": {"isError": True, "content": [{"type": "text", "text": "it broke"}]}})
    elif name == "picture": send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": "a picture"}, {"type": "image", "data": "QUJD", "mimeType": "image/png"}], "structuredContent": {"w": 1}}})
    elif name == "slow": time.sleep(3); send({"jsonrpc": "2.0", "id": mid, "result": {"content": []}})
    elif name == "env": send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": "secret=" + os.environ.get("AI_ROUTER_SDK_SECRET", "") + " extra=" + os.environ.get("EXTRA", "")}]}})
    else: send({"jsonrpc": "2.0", "id": mid, "error": {"code": -32602, "message": "unknown tool " + name}})
  elif method == "ping": send({"jsonrpc": "2.0", "id": mid, "result": {}})
`;

let directory: string;
let script: string;
beforeAll(async () => {
  directory = await mkdtemp(join(tmpdir(), 'sdk-mcp-'));
  script = join(directory, 'server.py');
  await writeFile(script, SERVER);
});
afterAll(async () => {
  await rm(directory, { recursive: true, force: true });
});

const context = { owner: 'alice', turnId: 't', signal: new AbortController().signal, files: { upload: async () => Promise.reject(new Error('no files in this test')) } };

describe('McpStdioClient', () => {
  it('shakes hands, reads every page of tools, and calls them; the server\'s log lines and own requests are no trouble', async () => {
    const client = await McpStdioClient.connect({ command: 'python3', args: [script] });
    try {
      expect(client.serverInfo).toEqual({ name: 'probe', version: '9' });
      expect((await client.tools()).map((tool) => tool.name)).toEqual(['echo', 'write.file', 'fail', 'picture', 'slow', 'env']);
      expect(await client.callTool('echo', { text: 'hi' })).toEqual({ content: [{ type: 'text', text: 'echo: hi' }] });
      await expect(client.callTool('nope', {})).rejects.toMatchObject({ name: 'McpError', code: -32602, message: 'unknown tool nope' });
    } finally {
      await client.close();
    }
  });

  it('gives the server only what a program needs of this process\'s environment, and what the app adds', async () => {
    process.env.AI_ROUTER_SDK_SECRET = 'hunter2';
    const client = await McpStdioClient.connect({ command: 'python3', args: [script], env: { EXTRA: 'yes' } });
    try {
      const result = await client.callTool('env', {});
      expect(result.content[0]).toEqual({ type: 'text', text: 'secret= extra=yes' });
    } finally {
      delete process.env.AI_ROUTER_SDK_SECRET;
      await client.close();
    }
  });

  it('times out a call and says so; a server that goes away fails the calls waiting and the later ones', async () => {
    const client = await McpStdioClient.connect({ command: 'python3', args: [script] });
    await expect(client.callTool('slow', {}, { timeoutMs: 100 })).rejects.toThrow(/did not answer tools\/call/);
    await client.close();
    await expect(client.callTool('echo', {})).rejects.toBeInstanceOf(McpError);
  });

  it('says why a server that could not start, or exited, is gone', async () => {
    await expect(McpStdioClient.connect({ command: '/nonexistent/mcp-server' })).rejects.toThrow(/could not be started/);
    await expect(McpStdioClient.connect({ command: 'python3', args: ['-c', 'import sys; sys.stderr.write("bad flag"); sys.exit(3)'] })).rejects.toThrow(/exited \(3\): bad flag/);
  });
});

describe('mcpHostTools', () => {
  it('offers the server\'s tools as the app\'s own, with names the router accepts and approval by what the server says', async () => {
    const client = await McpStdioClient.connect({ command: 'python3', args: [script] });
    try {
      const tools = await mcpHostTools(client, { prefix: 'docs' });
      const registry = new HostTools(tools);
      const byName = Object.fromEntries(registry.specs().map((spec) => [spec.name, spec]));
      expect(Object.keys(byName)).toEqual(['docs_echo', 'docs_write_file', 'docs_fail', 'docs_picture', 'docs_slow', 'docs_env']);
      expect(byName.docs_echo).toMatchObject({ approval: 'none', reads: true, display: 'echo' });
      expect(byName.docs_write_file).toMatchObject({ approval: 'always', reads: false, preview: false });
      expect(Object.values(byName).every((spec) => /^[A-Za-z0-9_-]{1,64}$/.test(spec.name))).toBe(true);
      expect(registry.specs().find((spec) => spec.name === 'docs_echo')?.description).toBe('Echo the text back');

      expect(await registry.answer({ call_id: 'c1', name: 'docs_echo', arguments: { text: 'yo' }, phase: 'execute' }, context)).toEqual({ status: 'done', content: 'echo: yo', images: [] });
      expect(await registry.answer({ call_id: 'c2', name: 'docs_fail', arguments: {}, phase: 'execute' }, context)).toMatchObject({ status: 'failed', message: 'it broke', retryable: false });
      expect(await registry.answer({ call_id: 'c3', name: 'docs_picture', arguments: {}, phase: 'execute' }, context)).toEqual({
        status: 'done',
        content: 'a picture\n[image image/png]',
        images: ['QUJD'],
        data: { structured: { w: 1 } },
      });
    } finally {
      await client.close();
    }
  });

  it('takes the approval and the choice of tools from the app, and keeps two names apart', async () => {
    const client = await McpStdioClient.connect({ command: 'python3', args: [script] });
    try {
      const tools = await mcpHostTools(client, { prefix: 'x', approval: 'after_read', include: (tool) => tool.name.startsWith('e') });
      expect(new HostTools(tools).specs().map((spec) => [spec.name, spec.approval])).toEqual([['x_echo', 'after_read'], ['x_env', 'after_read']]);
      const same = await mcpHostTools(client, { approval: (tool) => (tool.name === 'slow' ? 'always' : 'none'), include: (tool) => ['write.file', 'write_file'].includes(tool.name) });
      expect(same.map((tool) => tool.name)).toEqual(['mcp_write_file']);
    } finally {
      await client.close();
    }
  });

  it('a server that does not answer in time is a failure the model reads, and one worth trying again', async () => {
    const client = await McpStdioClient.connect({ command: 'python3', args: [script] });
    try {
      const tools = new HostTools(await mcpHostTools(client, { callTimeoutMs: 150 }));
      const outcome = await tools.answer({ call_id: 's', name: 'mcp_slow', arguments: {}, phase: 'execute' }, context);
      expect(outcome).toMatchObject({ status: 'failed', retryable: true });
      expect((outcome as { message: string }).message).toMatch(/did not answer/);
    } finally {
      await client.close();
    }
  });
});
