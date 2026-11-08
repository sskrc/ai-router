import type { ApprovalCard, HostApproval, HostToolCall, HostToolOutcome, HostToolSpec } from '@sskrc/chat-types/hostTools';
import type { FileObject } from '@sskrc/chat-types/turn';
import type { ChatClient, FileData } from './client.js';

/**
 * The chat's files of the turn's user, as a tool hands one to the conversation: what it keeps here is the
 * user's (under the turn's token and end user), and its id goes in the result's `files`. Which of the app's
 * files the user may have is the tool's to check before it keeps one; the chat checks only that a file it is
 * handed is the turn's user's.
 */
export interface HostToolFiles {
  /** Keep `data` as a file of the turn's user; its `id` is what the result's `files` names. */
  upload(data: FileData, options: { filename: string; contentType?: string; signal?: AbortSignal }): Promise<FileObject>;
}

/** The chat's files of `endUser` of `client`'s token (none: the token's own, or a short token's user), as a tool keeps them. */
export const filesOf = (client: ChatClient, endUser?: string): HostToolFiles => ({
  upload: (data, options) => client.uploadFile(data, { ...options, ...(endUser !== undefined ? { endUser } : {}) }),
});

/** What a tool knows of the call it answers. */
export interface HostToolContext {
  /** The app's own name for the user the turn is for (the `owner` the turn was run for). */
  readonly owner: string;
  readonly turnId: string;
  /** The model's call: a `preview` and the `execute` of the same card carry the same one. */
  readonly callId: string;
  /** Ends when the turn is stopped or the chat server stops waiting for the answer. */
  readonly signal: AbortSignal;
  /** What `preview` answered with, given back to the `execute` of the card that was approved. */
  readonly operationRef: string | undefined;
  /** The chat's files of the turn's user: a tool keeps a file here to hand it to the conversation (the result's `files`). */
  readonly files: HostToolFiles;
}

/** What `preview` says of what a call would do: the card the user answers, and a mark that pins the operation. */
export interface HostPreview {
  card: ApprovalCard;
  /**
   * Pins what the user is shown to what `execute` then does: `execute` gets it back
   * as `context.operationRef`, and refuses (throws) when what it finds no longer
   * matches (the file changed since the card was drawn). Left out, there is none.
   */
  operationRef?: string;
}

/** What `execute` says it did: the result the model reads. A plain string is `{ content }`. */
export type HostToolResult =
  | string
  | {
      /** What the model reads. */
      content: string;
      /** A line for the screen's trace. */
      summary?: string;
      /** What the answer rests on, as the screen lists them. */
      sources?: unknown[];
      /** Pictures the model is shown with the result (base64). */
      images?: string[];
      /** The result's other fields: they go to the screen's event as they are. */
      data?: unknown;
      /**
       * Files handed to the conversation: the chat's files of the turn's user (`context.files.upload`, or their
       * ids). The model is told them as `chat:<id>` and can give them to its tools; the screen shows them.
       */
      files?: ReadonlyArray<string | Pick<FileObject, 'id'>>;
    };

/** A tool failed in a way the model should read, not a mistake of the app. */
export class HostToolFailure extends Error {
  readonly retryable: boolean;
  /** `message` without what it quotes of the user's data, for a turn whose reads wait for a click. */
  readonly messageWithoutContent: string | undefined;

  constructor(message: string, options?: { retryable?: boolean; messageWithoutContent?: string }) {
    super(message);
    this.name = 'HostToolFailure';
    this.retryable = options?.retryable ?? false;
    this.messageWithoutContent = options?.messageWithoutContent;
  }
}

/**
 * One tool of the app: what the model is told of it (`name`, `description`,
 * `inputSchema`), how it is approved, and the two things it does: `preview`
 * says what a call would do (the card), `execute` does it.
 */
export interface HostToolDefinition<Args = Record<string, unknown>> {
  /** What the model calls it: letters, digits, `_` and `-`, at most 64, and not a built-in tool's. */
  name: string;
  description: string;
  /** JSON Schema of the arguments (an object). */
  inputSchema: Record<string, unknown>;
  /**
   * `none` (default): the call runs. `always`: it waits for the user's click.
   * `after_read`: it waits only once something was read in the turn.
   */
  approval?: HostApproval;
  /**
   * A call brings in what the user can see (or what the outside sent): the turn counts it as a read, and
   * after one the chat server asks before it sends anything out (a web search, a request, yt-dlp), because what
   * was read may be in what is sent. **Not said, it is `true`**: the server is told a tool reads unless the
   * app says it does not. Say `false` only for a tool that brings nothing into the chat (one that only
   * writes, or answers with what the model gave it)
   * (ai-router-security-review-2026-11-01.md RS-23).
   */
  reads?: boolean;
  /** Named in one line, its definition loaded when the model asks (`tool_search`). */
  defer?: boolean;
  /** The name the screen shows for a call. */
  display?: string;
  /** The arguments that name what a call changes: a failed call is work left undone until the same is done on the same place. */
  targetArgs?: string[];
  /** Tools of one family stand for each other when a failed call is settled. */
  family?: string;
  /**
   * The model writes a file's text into a call's arguments: the screen is shown the call as it is written (the
   * file, as the argument `target`, `path` or `file` names it, and how many lines so far; never the text), and the
   * model's API is asked to stream the arguments. The chat drafts no tool you do not name this way.
   */
  drafts?: boolean;
  /**
   * Reads the model's arguments as `Args`. Throw to refuse them: the model is told, and the
   * tool does not run. Left out, the arguments only have to be an object.
   */
  validate?(input: unknown): Args;
  /**
   * What the call would do, as a card. Asked for when the tool needs approval
   * (`approval` is not `none`); a tool with no `preview` gets a card of its arguments from the chat server.
   */
  preview?(args: Args, context: HostToolContext): HostPreview | Promise<HostPreview>;
  /** Does it. Throw a `HostToolFailure` for a failure the model should read; any other throw is a failure too. */
  execute(args: Args, context: HostToolContext): HostToolResult | Promise<HostToolResult>;
}

/**
 * A tool of any argument type, as the registry holds it: what `defineHostTool` makes, with the type of its
 * arguments forgotten (it is only ever called with what its own `validate` read).
 */
export type AnyHostTool = Omit<HostToolDefinition<never>, 'validate'> & { validate?(input: unknown): unknown };

/** The definition, checked and typed: an app writes its tools through this. */
export const defineHostTool = <Args = Record<string, unknown>>(definition: HostToolDefinition<Args>): HostToolDefinition<Args> => {
  if (!HOST_TOOL_NAME.test(definition.name)) {
    throw new Error(`host tool name "${definition.name}": letters, digits, "_" and "-", 1 to 64`);
  }
  if (definition.preview && (definition.approval ?? 'none') === 'none') {
    throw new Error(`host tool "${definition.name}" has a preview but needs no approval: its card would never be asked for`);
  }
  return definition;
};

const HOST_TOOL_NAME = /^[A-Za-z0-9_-]{1,64}$/;

/** A tool's definition as the turn's `tools` carries it. */
export const specOf = (tool: AnyHostTool): HostToolSpec => ({
  name: tool.name,
  description: tool.description,
  input_schema: tool.inputSchema,
  approval: tool.approval ?? 'none',
  reads: tool.reads ?? true,
  preview: tool.preview !== undefined,
  defer: tool.defer ?? false,
  ...(tool.display !== undefined ? { display: tool.display } : {}),
  ...(tool.targetArgs !== undefined ? { target_args: tool.targetArgs } : {}),
  ...(tool.family !== undefined ? { family: tool.family } : {}),
  ...(tool.drafts ? { drafts: true } : {}),
});

/**
 * The tools of an app, by name: what a turn offers the model (`specs`), and
 * the answer to a call the chat server makes of one (`answer`).
 *
 * A call that is delivered twice (the stream was taken up again from an
 * earlier place) runs once: the second delivery gets the first one's answer.
 */
export class HostTools {
  private readonly tools = new Map<string, AnyHostTool>();
  private readonly answers = new Map<string, Promise<HostToolOutcome>>();

  constructor(tools: ReadonlyArray<AnyHostTool> = []) {
    for (const tool of tools) this.add(tool);
  }

  /** Adds a tool. Two with one name are a mistake of the app, and it is found here, not in a turn. */
  add(tool: AnyHostTool): this {
    if (this.tools.has(tool.name)) throw new Error(`host tool "${tool.name}" is registered twice`);
    this.tools.set(tool.name, tool);
    return this;
  }

  has(name: string): boolean {
    return this.tools.has(name);
  }

  names(): string[] {
    return [...this.tools.keys()];
  }

  /** The `tools` of a turn's body. */
  specs(): HostToolSpec[] {
    return [...this.tools.values()].map(specOf);
  }

  /** The answer to the chat server's `host_tool_call`: the preview card, the result, or the failure. */
  answer(call: HostToolCall, context: Omit<HostToolContext, 'callId' | 'operationRef'>): Promise<HostToolOutcome> {
    const key = `${context.turnId}\n${call.call_id}\n${call.phase}`;
    const held = this.answers.get(key);
    if (held) return held;
    const outcome = this.run(call, { ...context, callId: call.call_id, operationRef: call.operation_ref });
    this.answers.set(key, outcome);
    return outcome;
  }

  /** The turn is over: what is kept of its calls goes. */
  forget(turnId: string): void {
    const prefix = `${turnId}\n`;
    for (const key of this.answers.keys()) if (key.startsWith(prefix)) this.answers.delete(key);
  }

  private async run(call: HostToolCall, context: HostToolContext): Promise<HostToolOutcome> {
    const tool = this.tools.get(call.name) as HostToolDefinition<unknown> | undefined;
    if (!tool) return failed(`there is no tool "${call.name}"`);
    try {
      const args = tool.validate ? tool.validate(call.arguments) : objectArguments(call.arguments);
      if (call.phase === 'preview') {
        if (!tool.preview) return failed(`the tool "${call.name}" makes no preview`);
        const preview = await tool.preview(args, context);
        return { status: 'preview', card: preview.card, ...(preview.operationRef !== undefined ? { operation_ref: preview.operationRef } : {}) };
      }
      const result = await tool.execute(args, context);
      const done = typeof result === 'string' ? { content: result } : result;
      return {
        status: 'done',
        content: done.content,
        images: done.images ?? [],
        ...(done.summary !== undefined ? { summary: done.summary } : {}),
        ...(done.sources !== undefined ? { sources: done.sources } : {}),
        ...(done.data !== undefined ? { data: done.data } : {}),
        ...(done.files && done.files.length > 0 ? { files: done.files.map((file) => (typeof file === 'string' ? file : file.id)) } : {}),
      };
    } catch (error) {
      if (error instanceof HostToolFailure) {
        return failed(error.message, error.retryable, error.messageWithoutContent);
      }
      return failed(error instanceof Error ? error.message : String(error));
    }
  }
}

const objectArguments = (input: unknown): Record<string, unknown> => {
  if (input === null || typeof input !== 'object' || Array.isArray(input)) throw new HostToolFailure('the arguments are not an object');
  return input as Record<string, unknown>;
};

const failed = (message: string, retryable = false, messageWithoutContent?: string): HostToolOutcome => ({
  status: 'failed',
  message,
  retryable,
  ...(messageWithoutContent !== undefined ? { message_without_content: messageWithoutContent } : {}),
});
