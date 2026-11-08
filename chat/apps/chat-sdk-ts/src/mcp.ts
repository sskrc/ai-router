import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import type { HostApproval } from '@sskrc/chat-types/hostTools';
import { defineHostTool, HostToolFailure, type AnyHostTool, type HostToolResult } from './hostTools.js';

/**
 * MCP servers on this machine (stdio), relayed to the chat server as the app's own
 * tools. The server is started here, called here, and never reachable from the
 * chat server: the call comes in as `host_tool_call` and the answer goes out as a POST.
 * (An MCP server the chat server should run for every app is the chat server's own,
 * `[harness.mcp_servers]`; this is for the one that belongs to this app or this machine.)
 *
 * This is the client's half of the MCP stdio transport, written out: newline-delimited
 * JSON-RPC 2.0 over the child's stdin and stdout, the `initialize` handshake, `tools/list`
 * and `tools/call`. The official `@modelcontextprotocol/sdk` was weighed and not
 * taken: for a client that makes these four calls it brings its server side along
 * (express, hono, jose, ajv and about ninety packages in all), which is a lot to put in
 * an app's supply chain for them (ai-router-sdk-2026-11-01.md).
 */

/** How to start a server: what an MCP client's `mcpServers` entry says. */
export interface McpStdioServer {
  command: string;
  args?: string[];
  /** Added to the child's environment, which is otherwise only what a program needs to run (PATH, HOME, ...), not this process's secrets. */
  env?: Record<string, string>;
  cwd?: string;
}

export interface McpTool {
  name: string;
  title?: string;
  description?: string;
  inputSchema: Record<string, unknown>;
  annotations?: { readOnlyHint?: boolean; destructiveHint?: boolean; title?: string };
}

/** One piece of what a tool answered. */
export type McpContent =
  | { type: 'text'; text: string }
  | { type: 'image'; data: string; mimeType: string }
  | { type: 'audio'; data: string; mimeType: string }
  | { type: 'resource'; resource: { uri: string; text?: string; blob?: string; mimeType?: string } }
  | { type: 'resource_link'; uri: string; name?: string };

export interface McpCallResult {
  content: McpContent[];
  isError?: boolean;
  structuredContent?: unknown;
}

export interface McpConnectOptions {
  /** How long the handshake and a list may take. Default 30 seconds. */
  timeoutMs?: number;
  clientName?: string;
  clientVersion?: string;
}

/** An MCP server's error answer, or the server going away. */
export class McpError extends Error {
  constructor(
    message: string,
    readonly code?: number,
  ) {
    super(message);
    this.name = 'McpError';
  }
}

/** The protocol revision the client speaks first. A server answers with the one it speaks; the calls used here are the same in all of them. */
const PROTOCOL_VERSION = '2025-06-18';
const BASE_ENV = ['PATH', 'HOME', 'LOGNAME', 'SHELL', 'TERM', 'USER', 'LANG', 'TMPDIR', 'SYSTEMROOT'];

type Waiting = { resolve: (value: unknown) => void; reject: (error: Error) => void; timer: ReturnType<typeof setTimeout> | undefined };

export class McpStdioClient {
  private readonly waiting = new Map<number, Waiting>();
  private next = 1;
  private pending = '';
  private closed: Error | undefined;
  /** The server's own stderr, kept a little for the error that says why it went away. */
  private errors = '';
  /** What the server said of itself when it answered `initialize`. */
  serverInfo: { name?: string; version?: string } = {};

  private constructor(private readonly child: ChildProcessWithoutNullStreams) {
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (chunk: string) => this.receive(chunk));
    child.stderr.setEncoding('utf8');
    child.stderr.on('data', (chunk: string) => {
      this.errors = (this.errors + chunk).slice(-2_000);
    });
    child.stdin.on('error', () => undefined);
    child.on('error', (error) => this.fail(new McpError(`the MCP server could not be started: ${error.message}`)));
    child.on('exit', (code, signal) => this.fail(new McpError(`the MCP server exited (${signal ?? code})${this.errors ? `: ${this.errors.trim()}` : ''}`)));
  }

  /** Starts the server and shakes hands with it. */
  static async connect(server: McpStdioServer, options: McpConnectOptions = {}): Promise<McpStdioClient> {
    const env: Record<string, string> = {};
    for (const name of BASE_ENV) if (process.env[name] !== undefined) env[name] = process.env[name] as string;
    const child = spawn(server.command, server.args ?? [], { env: { ...env, ...server.env }, cwd: server.cwd, stdio: ['pipe', 'pipe', 'pipe'], shell: false });
    const client = new McpStdioClient(child);
    try {
      const answer = (await client.request(
        'initialize',
        { protocolVersion: PROTOCOL_VERSION, capabilities: {}, clientInfo: { name: options.clientName ?? 'chat-sdk', version: options.clientVersion ?? '0.0.0' } },
        options.timeoutMs ?? 30_000,
      )) as { serverInfo?: { name?: string; version?: string } };
      client.serverInfo = answer.serverInfo ?? {};
      client.notify('notifications/initialized');
    } catch (error) {
      await client.close();
      throw error;
    }
    return client;
  }

  /** All the server's tools (every page of the list). */
  async tools(options: { timeoutMs?: number } = {}): Promise<McpTool[]> {
    const tools: McpTool[] = [];
    let cursor: string | undefined;
    do {
      const page = (await this.request('tools/list', cursor ? { cursor } : {}, options.timeoutMs ?? 30_000)) as { tools?: McpTool[]; nextCursor?: string };
      tools.push(...(page.tools ?? []));
      cursor = page.nextCursor;
    } while (cursor);
    return tools;
  }

  /** Calls a tool. A tool that failed answers `isError`; a failure of the protocol or of the server is a `McpError`. */
  async callTool(name: string, args: Record<string, unknown>, options: { signal?: AbortSignal; timeoutMs?: number } = {}): Promise<McpCallResult> {
    const id = this.next;
    const call = this.request('tools/call', { name, arguments: args }, options.timeoutMs ?? 120_000) as Promise<McpCallResult>;
    const cancel = () => this.notify('notifications/cancelled', { requestId: id, reason: 'the turn was stopped' });
    options.signal?.addEventListener('abort', cancel, { once: true });
    try {
      return await call;
    } finally {
      options.signal?.removeEventListener('abort', cancel);
    }
  }

  /** Ends the server: its stdin is closed, and it is killed if it does not go by itself. */
  async close(): Promise<void> {
    this.fail(new McpError('the MCP connection is closed'));
    if (this.child.exitCode !== null || this.child.signalCode !== null) return;
    this.child.stdin.end();
    await new Promise<void>((resolve) => {
      const timer = setTimeout(() => {
        this.child.kill('SIGKILL');
        resolve();
      }, 2_000);
      this.child.once('exit', () => {
        clearTimeout(timer);
        resolve();
      });
      this.child.kill('SIGTERM');
    });
  }

  private request(method: string, params: unknown, timeoutMs: number): Promise<unknown> {
    if (this.closed) return Promise.reject(this.closed);
    const id = this.next++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.waiting.delete(id);
        reject(new McpError(`the MCP server did not answer ${method} in ${Math.round(timeoutMs / 1000)} seconds`));
      }, timeoutMs);
      this.waiting.set(id, { resolve, reject, timer });
      this.send({ jsonrpc: '2.0', id, method, params });
    });
  }

  private notify(method: string, params?: unknown): void {
    if (!this.closed) this.send({ jsonrpc: '2.0', method, ...(params !== undefined ? { params } : {}) });
  }

  private send(message: unknown): void {
    this.child.stdin.write(`${JSON.stringify(message)}\n`);
  }

  private receive(chunk: string): void {
    this.pending += chunk;
    for (let end = this.pending.indexOf('\n'); end >= 0; end = this.pending.indexOf('\n')) {
      const line = this.pending.slice(0, end).trim();
      this.pending = this.pending.slice(end + 1);
      if (!line) continue;
      let message: { id?: number | string; method?: string; result?: unknown; error?: { code?: number; message?: string } };
      try {
        message = JSON.parse(line);
      } catch {
        // Not JSON: a server that logs on stdout. It is not a message.
        continue;
      }
      if (message.method !== undefined) this.serverCall(message.id, message.method);
      else if (typeof message.id === 'number') this.answer(message.id, message);
    }
  }

  private answer(id: number, message: { result?: unknown; error?: { code?: number; message?: string } }): void {
    const waiting = this.waiting.get(id);
    if (!waiting) return;
    this.waiting.delete(id);
    if (waiting.timer) clearTimeout(waiting.timer);
    if (message.error) waiting.reject(new McpError(message.error.message ?? 'the MCP server answered with an error', message.error.code));
    else waiting.resolve(message.result);
  }

  /** What a server asks of its client: it is answered with nothing to give, so it does not wait. A notification (no id) needs no answer. */
  private serverCall(id: number | string | undefined, method: string): void {
    if (id === undefined) return;
    if (method === 'ping') this.send({ jsonrpc: '2.0', id, result: {} });
    else if (method === 'roots/list') this.send({ jsonrpc: '2.0', id, result: { roots: [] } });
    else this.send({ jsonrpc: '2.0', id, error: { code: -32601, message: `this client does not offer ${method}` } });
  }

  private fail(error: Error): void {
    this.closed ??= error;
    for (const [id, waiting] of this.waiting) {
      if (waiting.timer) clearTimeout(waiting.timer);
      waiting.reject(error);
      this.waiting.delete(id);
    }
  }
}

export interface McpHostToolsOptions {
  /** Put before each tool's name so two servers' tools do not meet, and the model sees where one is from. Default `mcp`. */
  prefix?: string;
  /**
   * How a tool is approved. Default: a tool that says it only reads (`readOnlyHint`) runs, and any
   * other waits for the user's click. A server the app trusts all of can say `'none'`.
   */
  approval?: HostApproval | ((tool: McpTool) => HostApproval);
  /** Which of the server's tools to offer. Default all. */
  include?: (tool: McpTool) => boolean;
  /** How long a call may take. Default 2 minutes. */
  callTimeoutMs?: number;
}

const callable = (name: string): string => name.replace(/[^A-Za-z0-9_-]/g, '_');

const textOf = (result: McpCallResult): string =>
  result.content
    .map((part) => {
      switch (part.type) {
        case 'text':
          return part.text;
        case 'resource':
          return part.resource.text ?? `[resource ${part.resource.uri}]`;
        case 'resource_link':
          return `[link ${part.uri}]`;
        case 'image':
        case 'audio':
          return `[${part.type} ${part.mimeType}]`;
        default:
          return '';
      }
    })
    .filter(Boolean)
    .join('\n');

/**
 * The server's tools as the app's own (`ChatBackend`'s `tools`): each is a tool
 * of the turn that calls the server when the model calls it, and answers what
 * the server answered (text, and pictures the model is shown).
 */
export async function mcpHostTools(client: McpStdioClient, options: McpHostToolsOptions = {}): Promise<Array<AnyHostTool>> {
  const prefix = options.prefix ?? 'mcp';
  const taken = new Set<string>();
  const defined: Array<AnyHostTool> = [];
  for (const tool of await client.tools()) {
    if (options.include && !options.include(tool)) continue;
    let name = `${prefix}_${callable(tool.name)}`.slice(0, 64);
    for (let n = 2; taken.has(name); n += 1) name = `${name.slice(0, 60)}_${n}`;
    taken.add(name);
    const readOnly = tool.annotations?.readOnlyHint === true;
    const approval = typeof options.approval === 'function' ? options.approval(tool) : (options.approval ?? (readOnly ? 'none' : 'always'));
    defined.push(
      defineHostTool<Record<string, unknown>>({
        name,
        description: tool.description ?? tool.title ?? tool.name,
        inputSchema: tool.inputSchema,
        approval,
        reads: readOnly,
        display: tool.title ?? tool.annotations?.title ?? tool.name,
        async execute(args, context) {
          let result: McpCallResult;
          try {
            result = await client.callTool(tool.name, args, { signal: context.signal, timeoutMs: options.callTimeoutMs });
          } catch (error) {
            throw new HostToolFailure(error instanceof Error ? error.message : String(error), { retryable: !(error instanceof McpError && error.code !== undefined) });
          }
          const text = textOf(result);
          if (result.isError) throw new HostToolFailure(text || 'the tool failed');
          const done: Exclude<HostToolResult, string> = {
            content: text || '(no output)',
            images: result.content.filter((part): part is Extract<McpContent, { type: 'image' }> => part.type === 'image').map((part) => part.data),
            ...(result.structuredContent !== undefined ? { data: { structured: result.structuredContent } } : {}),
          };
          return done;
        },
      }) as AnyHostTool,
    );
  }
  return defined;
}
