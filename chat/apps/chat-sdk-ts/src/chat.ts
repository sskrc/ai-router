import { randomUUID } from 'node:crypto';
import type { ChatAttachmentRow, MessageStatus, SessionDetailResponse, ThinkingLevel } from '@sskrc/chat-types/chatApi';
import type { Narrowing } from '@sskrc/chat-types/sessionTokens';
import type { FileObject, QuestionAnswer, TurnBody, TurnStreamEvent } from '@sskrc/chat-types/turn';
import type { Capabilities } from '@sskrc/chat-types/capabilities';
import type { ChatClient, FileData, TurnStream } from './client.js';
import { Conversations, type CardOutcome } from './conversations.js';
import { isChatServerError, type ChatServerError } from './errors.js';
import { fileResponse } from './files.js';
import { HostTools, type AnyHostTool, type HostToolFiles } from './hostTools.js';
import { LiveTurn, type Execution } from './liveTurn.js';
import type { HostToolOutcome } from '@sskrc/chat-types/hostTools';
import { pendingOperation, ScreenLedger, type CardSeen } from './screen.js';
import { SessionTokens, type SessionTokensOptions } from './sessionTokens.js';
import { defaultModelOf } from './status.js';
import type { ConversationStore, StoredCard, StoredConversation, StoredMessage } from './store.js';

/** A request the app's server refuses before any turn runs: the code is the app's answer to the screen. */
export class ChatError extends Error {
  constructor(
    readonly code: 'turn_in_progress' | 'session_not_found' | 'card_not_found' | 'empty_turn' | 'no_model',
    readonly status: number,
    message: string,
  ) {
    super(message);
    this.name = 'ChatError';
  }
}

/** What the screen sends to run a turn: a message, or the user's answer to a card. */
export interface ScreenTurnRequest {
  /** The conversation (`ChatBackend.conversations.create`). */
  sessionId: string;
  /** What the user wrote: what the conversation shows. */
  text?: string;
  /** What the model reads instead of `text` (the text with an attachment's words in it, say). */
  modelText?: string;
  /** Ids of the user's files the chat keeps (`ChatBackend.uploadFile`): `input.files`. */
  files?: string[];
  /** What the conversation shows of the message's attachments. */
  attachments?: ChatAttachmentRow[];
  /**
   * The user's answer to the card that stopped the last turn. With it, this is the
   * turn's going on, not a new message: its events are added to the answer that asked.
   */
  decision?: {
    operationId: string;
    outcome: 'approved' | 'rejected' | 'answered' | 'skipped' | 'error';
    answers?: Array<{ selected: string[]; text: string; path?: string }>;
  };
  /** A model's `name` (`/v1/capabilities` `rows`). Left out: the conversation's, else the backend's `model`. */
  modelId?: string | null;
  language?: 'ja' | 'en';
  /** The user let tools that change things run without asking (`approval_mode: full`). The chat server refuses it (403 `approval_mode_not_allowed`) unless the token's policy (and a short token's narrowing) has `skip_confirmation`. */
  fullAccess?: boolean;
  /** The approval keys the user answered "always allow" for. Refused, as `fullAccess` is, by a token that may not skip confirmation. */
  alwaysAllow?: string[];
  thinking?: boolean;
  thinkingLevel?: ThinkingLevel;
  /** The message is a follow-up's own: the model reads it, the screen does not draw it. */
  hidden?: boolean;
}

/**
 * What a user's short token keeps of the app's when `ChatBackend` is not told otherwise: the app's
 * connections (the models), none of the chat's own tools or MCP servers, and no skipping of
 * confirmation (the user's "full access" and "always allow" are refused). A chat whose assistant uses
 * the app's own tools (which run here, in the server) and asks before it changes anything needs no more.
 */
export const CHAT_NARROWING: Narrowing = { tools: {}, mcp_servers: [], skip_confirmation: false };

/** What a turn is given beyond the user's message: the app's own say in it. */
export type TurnExtras = Partial<Pick<TurnBody, 'instructions' | 'app_prompt' | 'builtin' | 'priority' | 'tools' | 'thinking' | 'thinking_level' | 'approval_mode'>>;

export interface ChatBackendOptions {
  /** The chat server under the app's own token (`aic_…`), which stays on the app's server. */
  client: ChatClient;
  /** Where the conversations are kept. */
  store: ConversationStore;
  /** The app's own tools. */
  tools?: HostTools | ReadonlyArray<AnyHostTool>;
  /**
   * The users' short tokens: a turn is run under the user's own, so the user's files and
   * cards are the user's. Not given: the narrowest a chat needs (`CHAT_NARROWING`: the
   * app's connections, none of the chat's own tools or MCP servers), so an app that wants its
   * assistant to have more says so (`{ narrow: { … } }`, or `{ narrow: 'inherit' }` for the
   * app's own width). `false` runs every turn under the app's token and names the user in
   * the request (`end_user`, `X-AI-End-User`). With a narrowing, a short token the server will
   * not make (`narrowing_widens`, …) is a failed turn, not a turn under the app's wider token. A
   * short token the server stops taking (401: it ended, was revoked, or the key was replaced) is
   * made anew, once, and the call made again under it.
   */
  sessionTokens?: SessionTokens | SessionTokensOptions | false;
  /** The model a turn asks for when neither the screen nor the conversation names one. Not given: `defaultModelOf` the user's capabilities. */
  model?: string | ((owner: string) => string | Promise<string>);
  /** What is added to each turn's request: the app's instructions, rules, a narrower `builtin`. */
  turn?: (info: { owner: string; request: ScreenTurnRequest; conversation: StoredConversation }) => TurnExtras | Promise<TurnExtras>;
  /** What is said to the screen of a call the chat server refused. Default `describeServerError`. */
  describeError?: (error: ChatServerError) => string;
  /**
   * The files the turn's tools made, which the app may keep (the chat keeps them for the user for a while only),
   * and the names of the ones it did not keep (no room, a write that failed): what the screen was shown of
   * those points at nothing.
   */
  onFiles?: (files: FileObject[], info: { owner: string; sessionId: string; notKept: string[] }) => void | Promise<void>;
  /** Something went wrong that nobody is waiting for (an answer the chat server did not take, a conversation that could not be written). */
  onError?: (error: unknown, what: string) => void;
  /** How the stream is taken up again when the connection to the chat server breaks while a turn runs. */
  reconnect?: { attempts?: number; delayMs?: number };
  /** How long after a stop the chat server is waited for before the turn is given up on here. Default 30 seconds. */
  stopGraceMs?: number;
}

/** The words for a call the chat server refused: its `code`, in English. An app that speaks another language gives `describeError`. */
export const describeServerError = (error: ChatServerError): string => {
  switch (error.code) {
    case 'model_not_found':
      return 'The model is not one this chat may use. Choose another.';
    case 'model_down':
      return 'The model is not available now. Try again in a moment.';
    case 'router_unavailable':
      return 'The models cannot be reached now. Try again in a moment.';
    case 'busy':
    case 'rate_limited':
    case 'too_many_running':
      return 'The chat is busy. Try again in a moment.';
    case 'connection_not_allowed':
    case 'connection_not_configured':
    case 'router_token_missing':
    case 'router_token_refused':
      return `The chat is not set up to reach a model (${error.code}: the operator's settings).`;
    case 'narrowing_widens':
      return "A user's token would be wider than the app's (the app's settings).";
    case 'approval_mode_not_allowed':
      return 'This chat may not run what asks first without a click.';
    case 'unreachable':
      return 'The chat server cannot be reached.';
    default:
      return error.invalidToken ? "The chat server does not accept this app's token." : `The chat server did not start the turn (${error.code}).`;
  }
};

const rowStatus = (status: string, stopped: boolean): MessageStatus => {
  if (status === 'failed') return 'error';
  // The conversation holds the card the user has to answer, and the answer goes on from this row.
  if (status === 'waiting_approval' || status === 'waiting_answer') return 'complete';
  return stopped || status === 'stopped' ? 'stopped' : 'complete';
};

const nowSeconds = (): number => Math.floor(Date.now() / 1000);
const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));
const isAbort = (error: unknown): boolean => (error as { name?: string } | null)?.name === 'AbortError';

type TurnEnd = Extract<TurnStreamEvent, { type: 'turn_end' }>;

/** The user's answer to a card of the conversation, and the card. */
interface Asked {
  card: StoredCard;
  decision: { operationId: string; outcome: CardOutcome; answers?: Array<{ selected: string[]; text: string; path?: string }> };
}

/**
 * Whom a call for a user goes as: the user's short token (`short`, the token itself), or the app's own token with
 * the user named in each request (`endUser`).
 */
interface Line {
  client: ChatClient;
  endUser: string | undefined;
  short: string | undefined;
}

/** A call made for a user, under the user's line (`ChatBackend.onLine`). */
type OnLine = <T>(call: (line: Line) => Promise<T>) => Promise<T>;

/**
 * The chat of an app on the chat server: the server side of `<ai-chat>`.
 *
 * `run` starts a turn for a user and gives the screen's events (`LiveTurn.response()` is
 * what the app's route returns): the chat server's stream is read, relayed in the events
 * the screen reads, and written into the conversation. The app's own tools are run
 * when the server asks (`host_tool_call`) and their answers go back by POST, so only
 * the app calls the server, never the other way (NAT is no obstacle). A card that
 * needs the user's click stops the turn; `run` with the user's `decision` goes on.
 * The chat server keeps no conversation: what each turn hands back (`transcript_append`)
 * is kept here and sent again as the next turn's `messages`.
 */
export class ChatBackend {
  readonly conversations: Conversations;
  readonly tools: HostTools;
  readonly sessionTokens: SessionTokens | undefined;
  private readonly live = new Map<string, LiveTurn>();
  /** Turns started by the click on a card, until the screen's own request for the same card takes them up. */
  private readonly claimed = new Map<string, LiveTurn>();

  constructor(private readonly options: ChatBackendOptions) {
    this.conversations = new Conversations(options.store);
    this.tools = options.tools instanceof HostTools ? options.tools : new HostTools(options.tools ?? []);
    this.sessionTokens = options.sessionTokens === false ? undefined : options.sessionTokens instanceof SessionTokens ? options.sessionTokens : new SessionTokens(options.client, options.sessionTokens ?? { narrow: CHAT_NARROWING });
  }

  private key(owner: string, sessionId: string): string {
    return `${owner}\n${sessionId}`;
  }

  /** The turn the conversation is running, if it is running one. */
  running(owner: string, sessionId: string): LiveTurn | undefined {
    return this.live.get(this.key(owner, sessionId));
  }

  /**
   * Start a turn. The checks that do not need the chat server happen here and refuse with a
   * `ChatError`: the conversation exists, it is not running a turn, the card is there. The
   * rest happens in the turn, which tells the screen in its own events (a failure is
   * an answer, as the screen reads it).
   */
  async run(owner: string, request: ScreenTurnRequest, options: { claim?: boolean } = {}): Promise<LiveTurn> {
    // The screen asks for the card it already had run (`execute`): it is the turn that is running, or ran, for it.
    if (request.decision) {
      const taken = this.claimed.get(this.key(owner, request.decision.operationId));
      if (taken && taken.sessionId === request.sessionId) {
        this.claimed.delete(this.key(owner, request.decision.operationId));
        return taken;
      }
    }
    const conversation = await this.conversations.get(owner, request.sessionId);
    if (!conversation) throw new ChatError('session_not_found', 404, 'There is no such conversation.');
    if (this.running(owner, request.sessionId)) throw new ChatError('turn_in_progress', 409, 'The conversation is still answering the last message.');
    const decision: Asked['decision'] | undefined = request.decision && request.decision.outcome !== 'error' ? { ...request.decision, outcome: request.decision.outcome as CardOutcome } : undefined;
    const card = decision ? Conversations.findCard(conversation, decision.operationId) : undefined;
    if (decision && !card && decision.outcome !== 'skipped') {
      throw new ChatError('card_not_found', 404, 'That card is gone: it was answered, or it ran out of time.');
    }
    const asked: Asked | undefined = card && decision ? { card, decision } : undefined;
    const note = request.decision?.outcome === 'error' ? 'The operation that was waiting for approval could not be run. Find the cause and, if it helps, carry on another way.' : undefined;
    const text = [note, request.text].filter(Boolean).join('\n\n');
    const modelText = [note, request.modelText ?? request.text].filter(Boolean).join('\n\n');
    if (!asked && !text && !(request.files?.length)) throw new ChatError('empty_turn', 400, 'There is nothing to send.');
    const live = new LiveTurn(owner, request.sessionId);
    this.live.set(this.key(owner, request.sessionId), live);
    const claimKey = options.claim && asked ? this.key(owner, asked.decision.operationId) : undefined;
    if (claimKey && asked) {
      live.claimedFor = asked.decision.operationId;
      this.claimed.set(claimKey, live);
    }
    void this.drive(live, { ...request, text, modelText }, conversation, asked)
      .catch((error: unknown) => {
        // Nothing a turn does may take the process down: what went wrong is the answer, as for any failure.
        this.options.onError?.(error, 'the turn failed');
        live.push({ type: 'token', content: `(error: ${error instanceof Error ? error.message : String(error)})` });
        live.push({ type: 'done' });
      })
      .finally(() => {
        this.tools.forget(live.turnId ?? '');
        this.live.delete(this.key(owner, request.sessionId));
        live.resolveExecution({ status: 'failed', error: 'the turn ended before the card was run' });
        live.end();
        // The screen's own request for the card follows the click at once; a screen that never sends it does not keep the turn for ever.
        if (claimKey) {
          setTimeout(() => {
            if (this.claimed.get(claimKey) === live) this.claimed.delete(claimKey);
          }, 60_000).unref();
        }
      });
    return live;
  }

  /**
   * The user clicked "run" on a card: approve it, and say how it ran.
   *
   * The chat server asks the app to run the tool in the turn the decision starts, so that is what this starts; the
   * answer is the tool's own result (or its failure), known as soon as the server has it, while the turn goes on and
   * answers. The screen's own request for the same card (its follow-up, `run` with the same `decision`) is that turn:
   * it is given its events from the start. A card that failed to run stays, and can be answered again.
   * `settings` are what the screen would have sent with the follow-up (the model, the language, "always allow").
   */
  async execute(owner: string, operationId: string, settings: Omit<ScreenTurnRequest, 'sessionId' | 'decision' | 'text' | 'modelText' | 'files'> = {}): Promise<Execution> {
    for (const conversation of await this.options.store.list(owner)) {
      if (!Conversations.findCard(conversation, operationId)) continue;
      const live = await this.run(owner, { ...settings, sessionId: conversation.id, decision: { operationId, outcome: 'approved' } }, { claim: true });
      return live.execution;
    }
    throw new ChatError('card_not_found', 404, 'That card is gone: it was answered, or it ran out of time.');
  }

  /**
   * What the user's turns can do now (`GET /v1/capabilities`, under the user's short token, or the app's with the
   * user named): the models (`rows`), the built-in tools, the limits. `chatStatus` makes the screen's status of it.
   */
  capabilities(owner: string, options?: { signal?: AbortSignal }): Promise<Capabilities> {
    return this.onLine(owner, (line) => line.client.capabilities({ ...options, ...(line.endUser !== undefined ? { endUser: line.endUser } : {}) }));
  }

  /**
   * Keep `data` as a file of the user's (under the user's short token, or the app's with the user named):
   * its id is what a turn's `files` (`ScreenTurnRequest.files`) and a tool's result's `files` name.
   */
  uploadFile(owner: string, data: FileData, options: { filename: string; contentType?: string; signal?: AbortSignal }): Promise<FileObject> {
    return this.onLine(owner, (line) => line.client.uploadFile(data, { ...options, ...(line.endUser !== undefined ? { endUser: line.endUser } : {}) }));
  }

  /**
   * A file of the user's (`chat:<id>`: an upload, a tool's file, one a tool handed), for the app's own route the
   * screen fetches it from (`transport.attachmentUrl`): the server's response made the app's answer already
   * (`fileResponse`: a download that runs nothing, whatever came). A Fetch route returns it as it is; a Node route
   * writes it with `proxyFile`. Never its body and type alone: a tool's page would run at the app's origin.
   * `range` is the screen's `Range`. Another user's file is `file_not_found`.
   */
  async fileContent(owner: string, id: string, options?: { range?: string; signal?: AbortSignal }): Promise<Response> {
    return fileResponse(await this.onLine(owner, (line) => line.client.fileContent(id, { ...options, ...(line.endUser !== undefined ? { endUser: line.endUser } : {}) })));
  }

  /** The screen joins the turn the conversation is running: its events from the start. A response, or `undefined` when none is running. */
  follow(owner: string, sessionId: string): Response | undefined {
    return this.running(owner, sessionId)?.response();
  }

  /**
   * Stop the user's running turn. Whether there was one. What had streamed stays, marked stopped.
   * The stop is sent to the chat server at once, or as soon as the server has named the turn.
   */
  async stop(owner: string, sessionId: string): Promise<boolean> {
    const live = this.running(owner, sessionId);
    if (!live) return false;
    live.requestStop();
    await this.sendStop(live);
    return true;
  }

  /**
   * A page of a conversation. A row still marked as streaming that no turn here is
   * writing (the process was restarted) is settled as stopped, so the screen does not wait for it.
   */
  async detail(owner: string, sessionId: string, options?: { before?: string; limit?: number }): Promise<SessionDetailResponse | undefined> {
    if (!this.running(owner, sessionId)) {
      await this.conversations.update(owner, sessionId, (conversation) => {
        for (const message of conversation.messages) if (message.status === 'streaming') message.status = 'stopped';
      });
    }
    return this.conversations.detail(owner, sessionId, options);
  }

  // ---- The turn.

  private sentStops = new WeakSet<LiveTurn>();

  private async sendStop(live: LiveTurn): Promise<void> {
    const turnId = live.turnId;
    if (!turnId || this.sentStops.has(live)) return;
    this.sentStops.add(live);
    try {
      await this.onLine(live.owner, (line) => line.client.stopTurn(turnId));
    } catch (error) {
      this.options.onError?.(error, 'the chat server was not told to stop');
    }
  }

  /** The chat server for a user: under the user's short token, or the app's own with the user named in each request. */
  private async lineFor(owner: string): Promise<Line> {
    if (!this.sessionTokens) return { client: this.options.client, endUser: owner, short: undefined };
    try {
      const token = (await this.sessionTokens.get(owner)).token;
      return { client: this.options.client.withToken(token), endUser: undefined, short: token };
    } catch (error) {
      if (isChatServerError(error) && error.temporary) throw error;
      // A narrowing is a limit: a turn does not go on under the app's wider token because it could not be had.
      if (this.sessionTokens.narrows) throw error;
      this.options.onError?.(error, "the chat server would not make a short token: the turn goes under the app's token");
      return { client: this.options.client, endUser: owner, short: undefined };
    }
  }

  /**
   * A call for the user, under the user's line. A short token the server no longer takes (401: it ended, was
   * revoked, or the key was replaced; a turn that runs past its token's end is followed and answered all the
   * same) is made anew (`SessionTokens.renew`: calls refused at once make one between them), and the call is made
   * once more under it; refused again, it is said as it came. A 401 under the app's own token is the app's
   * token, and is said as it came.
   */
  private async onLine<T>(owner: string, call: (line: Line) => Promise<T>): Promise<T> {
    const line = await this.lineFor(owner);
    try {
      return await call(line);
    } catch (error) {
      if (!this.sessionTokens || line.short === undefined || !isChatServerError(error) || !error.invalidToken) throw error;
      const token = (await this.sessionTokens.renew(owner, line.short)).token;
      return call({ client: this.options.client.withToken(token), endUser: undefined, short: token });
    }
  }

  private async drive(live: LiveTurn, request: ScreenTurnRequest, conversation: StoredConversation, asked: Asked | undefined): Promise<void> {
    const { owner, sessionId } = live;
    const fail = (words: string) => {
      live.resolveExecution({ status: 'failed', error: words });
      live.push({ type: 'token', content: `(error: ${words})` });
      live.push({ type: 'done' });
    };
    let stream: TurnStream;
    const abort = new AbortController();
    try {
      const model = request.modelId || conversation.model_id || (await this.defaultModel(owner));
      if (!model) return fail('there is no model to ask for');
      const extras = (await this.options.turn?.({ owner, request, conversation })) ?? {};
      const files = request.files ?? [];
      // The turn that goes on from a card is asked to go on: the server reads its input as the user's words, and none is an empty message.
      const userWords = request.modelText || request.text || (asked ? (request.language === 'ja' ? '続けてください。' : 'Please continue.') : '');
      stream = await this.onLine(owner, async (line) => {
        const body: TurnBody = {
          model,
          messages: Conversations.transcriptOf(conversation),
          tools: this.tools.specs(),
          approval_mode: request.fullAccess ? 'full' : 'ask',
          always_allow: request.alwaysAllow ?? [],
          priority: 'interactive',
          ...(request.language ? { language: request.language } : {}),
          ...(request.thinking !== undefined ? { thinking: request.thinking } : {}),
          ...(request.thinkingLevel ? { thinking_level: request.thinkingLevel } : {}),
          ...(userWords || files.length > 0 ? { input: { text: userWords, files } } : {}),
          ...(line.endUser !== undefined ? { end_user: line.endUser } : {}),
          ...extras,
        };
        if (!asked) return line.client.startTurn(body, { signal: abort.signal });
        const answers: QuestionAnswer[] | undefined = asked.decision.answers?.map((answer) => ({ selected: answer.selected, text: answer.text, path: answer.path ?? '' }));
        return line.client.decide(asked.card.turn_id, { ...body, decision: { operation_id: asked.decision.operationId, outcome: asked.decision.outcome, ...(answers ? { answers } : {}) } }, { signal: abort.signal });
      });
    } catch (error) {
      // The chat server did not take the turn: it is an answer, and no row is written. A card that was answered waits to be answered again.
      return fail(isChatServerError(error) ? (this.options.describeError ?? describeServerError)(error) : error instanceof Error ? error.message : String(error));
    }

    if (asked && !live.claimedFor) await this.conversations.update(owner, sessionId, (stored) => Conversations.settleCard(stored, asked.decision.operationId, asked.decision.outcome, asked.decision.answers));

    const files: HostToolFiles = { upload: (data, options) => this.uploadFile(owner, data, options) };
    const reading = new Reading({ options: this.options, tools: this.tools, conversations: this.conversations }, live, request, asked !== undefined, (call) => this.onLine(owner, call), files, abort);
    live.turnId = stream.turnId;
    if (live.stopRequested) await this.sendStop(live);
    await reading.read(stream);
    await reading.finish();
  }

  /** The model of a turn that names none: the backend's `model`, else `defaultModelOf` what the user's turns can do. */
  private async defaultModel(owner: string): Promise<string | undefined> {
    const { model } = this.options;
    if (typeof model === 'function') return model(owner);
    if (model) return model;
    return defaultModelOf(await this.capabilities(owner));
  }
}

/** What a reading uses of the backend. */
interface Kit {
  options: ChatBackendOptions;
  tools: HostTools;
  conversations: Conversations;
}

/** One turn's stream, read to its end: the screen's events, the app's tools answering, what is written at the end. */
class Reading {
  private readonly ledger: ScreenLedger;
  private end: TurnEnd | undefined;
  private lastSeq = 0;
  private opened: { userSeq?: number; assistantSeq: number; messageId: string } | undefined;
  private readonly cards: StoredCard[] = [];
  private readonly files: FileObject[] = [];
  private readonly notKept: string[] = [];
  private readonly calls = new Set<Promise<void>>();
  private readonly toolAbort = new AbortController();
  private errorText = '';
  private stopGraceTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private readonly kit: Kit,
    private readonly live: LiveTurn,
    private readonly request: ScreenTurnRequest,
    private readonly continuing: boolean,
    /** The chat server, as the turn's user (a call refused for a short token that ended is made again under a new one). */
    private readonly onLine: OnLine,
    /** Where a tool keeps the files it hands the conversation: the turn's user's. */
    private readonly userFiles: HostToolFiles,
    private readonly abort: AbortController,
  ) {
    this.ledger = new ScreenLedger();
    // After a stop the server is given a while to end the turn itself; then the reading is given up.
    live.onStop(() => this.armStopGrace());
  }

  /** Reads `first`; when the connection breaks or the server closes it with the turn not over, takes it up again from the event after the last one read. */
  async read(first: TurnStream): Promise<void> {
    const attempts = this.kit.options.reconnect?.attempts ?? 5;
    const delay = this.kit.options.reconnect?.delayMs ?? 500;
    let stream: TurnStream | undefined = first;
    let tried = 0;
    const turnId = first.turnId;
    for (;;) {
      if (stream) {
        // Only what the stream does is a break to take up again; a failure of this side (the conversation could not be written) is the turn's.
        const events = stream[Symbol.asyncIterator]();
        try {
          for (;;) {
            let next: IteratorResult<TurnStreamEvent>;
            try {
              next = await events.next();
            } catch (error) {
              if (isAbort(error)) return;
              break;
            }
            if (next.done) break;
            tried = 0;
            this.lastSeq = Math.max(this.lastSeq, next.value.seq);
            if (await this.take(next.value)) return;
          }
        } finally {
          await events.return?.(undefined);
        }
      }
      stream = undefined;
      if (this.end || !turnId || tried >= attempts || this.abort.signal.aborted) return;
      tried += 1;
      await sleep(delay * tried);
      try {
        stream = await this.onLine((line) => line.client.followTurn(turnId, this.lastSeq, { signal: this.abort.signal }));
      } catch (error) {
        if (isAbort(error) || (isChatServerError(error) && !error.temporary)) return;
      }
    }
  }

  private armStopGrace(): void {
    if (this.stopGraceTimer) return;
    this.stopGraceTimer = setTimeout(() => this.abort.abort(), this.kit.options.stopGraceMs ?? 30_000);
  }

  /** One event of the chat server. Whether it was the turn's end. */
  private async take(event: TurnStreamEvent): Promise<boolean> {
    switch (event.type) {
      case 'turn_started':
        this.live.turnId ??= event.turn_id;
        await this.open(event.row);
        return false;
      case 'host_tool_call':
        this.answerCall(event);
        return false;
      case 'files':
        this.files.push(...event.files);
        this.notKept.push(...event.not_kept);
        return false;
      case 'operation_done':
        if (this.live.claimedFor === event.operation_id) await this.cardRan(event.status === 'executed', event.error);
        else if (event.status === 'failed') this.kit.options.onError?.(new Error(event.error ?? 'failed'), 'a card the chat server ran failed');
        return false;
      case 'error': {
        this.errorText = event.message;
        for (const shown of this.ledger.flush()) this.live.push(shown);
        this.live.push({ type: 'token', content: `(error: ${event.message})` });
        return false;
      }
      case 'turn_end':
        for (const shown of this.ledger.flush()) this.live.push(shown);
        this.end = event;
        return true;
      default:
        for (const shown of this.ledger.screen(event, (seen) => this.card(seen))) this.live.push(shown);
        return false;
    }
  }

  /** The card the chat server stopped the turn for: kept for the click, and as the screen is shown it. */
  private card(seen: CardSeen): Record<string, unknown> {
    this.cards.push({
      operation_id: seen.operationId,
      turn_id: this.live.turnId ?? '',
      kind: seen.kind,
      approval_key: seen.approvalKey,
      ...(seen.questions ? { questions: seen.questions } : {}),
      created_at: nowSeconds(),
    });
    return pendingOperation(seen);
  }

  /** Answers a call of one of the app's tools on a task of its own: the server may ask for several at once, and the stream goes on being read. */
  private answerCall(call: Parameters<HostTools['answer']>[0]): void {
    const turnId = this.live.turnId ?? '';
    const task = (async () => {
      // What a tool keeps to hand the conversation is the turn's user's, as the turn is.
      const outcome = await this.kit.tools.answer(call, { owner: this.live.owner, turnId, signal: this.toolAbort.signal, files: this.userFiles });
      // What the tool said of the card the user approved (`ChatBackend.execute` gives it back as soon as the server says the card ran).
      if (call.phase === 'execute') this.executed = outcome;
      try {
        await this.onLine((line) => line.client.answerHostCall(turnId, { call_id: call.call_id, outcome }));
      } catch (error) {
        // A turn that is over, or that stopped waiting, does not need it.
        this.kit.options.onError?.(error, `the chat server did not take the answer to the call ${call.call_id}`);
      }
    })().finally(() => this.calls.delete(task));
    this.calls.add(task);
  }

  private executed: HostToolOutcome | undefined;
  private cardSettled = false;

  /**
   * The card the user approved (`ChatBackend.execute`) ran, or did not. A card that ran is answered from now on (the
   * stored trace, and the copy this turn writes back, say so); one that did not stays to be answered again.
   */
  private async cardRan(ran: boolean, error?: string): Promise<void> {
    const operationId = this.live.claimedFor;
    if (!operationId || this.cardSettled) return;
    this.cardSettled = true;
    const said = this.executed;
    if (!ran) {
      this.live.resolveExecution({ status: 'failed', error: error ?? (said?.status === 'failed' ? said.message : 'the card did not run') });
      return;
    }
    Conversations.settleTrace(this.ledger.trace, operationId, 'approved');
    await this.kit.conversations.update(this.live.owner, this.live.sessionId, (stored) => Conversations.settleCard(stored, operationId, 'approved'));
    this.live.resolveExecution(
      said?.status === 'done'
        ? { status: 'executed', content: said.content, ...(said.summary !== undefined ? { summary: said.summary } : {}), ...(said.sources !== undefined ? { sources: said.sources } : {}), ...(said.data !== undefined ? { data: said.data } : {}) }
        : { status: 'executed', content: '' },
    );
  }

  /**
   * The turn opens in the conversation: the user's message and the empty answer, written before the first word.
   * `row` is the row known as the turn starts (`turn_started.row`: the one named, a bundle's name, or a card's
   * row); the one that answered is written at the end (`turn_end.row`).
   */
  private async open(row: string): Promise<void> {
    const { owner, sessionId } = this.live;
    const request = this.request;
    const opened = await this.kit.conversations.update(owner, sessionId, (conversation) => {
      const now = nowSeconds();
      if (this.continuing) {
        const answer = [...conversation.messages].reverse().find((message) => message.role === 'assistant' && !message.hidden);
        if (!answer) return undefined;
        answer.status = 'streaming';
        answer.row_id = row;
        answer.updated_at = now;
        this.ledger.trace.push(...structuredClone(answer.tool_trace));
        return { assistantSeq: answer.seq, messageId: answer.id } as const;
      }
      const seq = conversation.messages.reduce((top, message) => Math.max(top, message.seq), 0) + 1;
      const user = newMessage(seq, 'user', request.text ?? '', 'complete', now);
      user.hidden = request.hidden ?? false;
      user.attachments = request.attachments ?? [];
      const answer = newMessage(seq + 1, 'assistant', '', 'streaming', now);
      answer.row_id = row;
      conversation.messages.push(user, answer);
      conversation.updated_at = now;
      if (!conversation.title_overridden && conversation.title === '' && !user.hidden) conversation.title = (request.text ?? '').trim().split('\n', 1)[0]?.trim().slice(0, 40) ?? '';
      if (request.modelId && conversation.model_id === null) conversation.model_id = request.modelId;
      return { userSeq: user.seq, assistantSeq: answer.seq, messageId: answer.id, title: conversation.title } as const;
    });
    if (!opened) return;
    this.opened = opened;
    this.live.push({
      type: 'session',
      session_id: sessionId,
      ...('userSeq' in opened && opened.userSeq !== undefined ? { user_seq: opened.userSeq } : {}),
      assistant_seq: opened.assistantSeq,
      row_id: row,
      ...('title' in opened && opened.title ? { title: opened.title } : {}),
    });
  }

  /** The turn is over: what the chat server said at its end is written into the conversation, and the screen is told it is closed. */
  async finish(): Promise<void> {
    if (this.stopGraceTimer) clearTimeout(this.stopGraceTimer);
    this.toolAbort.abort();
    for (const shown of this.ledger.flush()) this.live.push(shown);
    const { owner, sessionId } = this.live;
    const stopped = this.live.stopRequested;
    const end = this.end;
    // The server did not say the card ran: the tool's own answer, if there was one, does.
    await this.cardRan(this.executed?.status === 'done');
    if (end?.status !== 'failed' && end) {
      this.live.push({ type: 'metadata', phase: 'final', sources: end.sources, presented_files: end.presented_files, context_usage: end.context_usage });
    } else if (!end && !stopped) {
      // The stream ended and the server has nothing more to say of it: a turn that was not stopped has failed, and says so.
      this.live.push({ type: 'token', content: `(error: ${LOST})` });
    }
    if (this.files.length > 0 || this.notKept.length > 0) {
      try {
        await this.kit.options.onFiles?.(this.files, { owner, sessionId, notKept: this.notKept });
      } catch (error) {
        this.kit.options.onError?.(error, 'keeping the files the chat server made failed');
      }
    }
    await this.write(end, stopped);
    // The screen's last event goes after the conversation is written: a screen that reads it may fetch the conversation at once.
    this.live.push({ type: 'done' });
  }

  private async write(end: TurnEnd | undefined, stopped: boolean): Promise<void> {
    const opened = this.opened;
    if (!opened) return;
    const { owner, sessionId } = this.live;
    try {
      await this.kit.conversations.update(owner, sessionId, (conversation) => {
        const answer = conversation.messages.find((message) => message.id === opened.messageId);
        if (!answer) return;
        const now = nowSeconds();
        const text = end ? (end.answer || this.errorText) : stopped ? this.ledger.drafted : (this.errorText || `(error: ${LOST})`);
        answer.content = [answer.content, text].filter(Boolean).join('\n\n');
        answer.status = end ? rowStatus(end.status, stopped) : stopped ? 'stopped' : 'error';
        answer.tool_trace = this.ledger.trace as StoredMessage['tool_trace'];
        answer.updated_at = now;
        conversation.updated_at = now;
        if (end) {
          // The row that answered: under a bundle, the member that took the last step (the start knew only the bundle).
          if (end.row) answer.row_id = end.row;
          answer.thinking += end.thinking;
          if (end.sources.length > 0) answer.sources = end.sources as StoredMessage['sources'];
          if (end.presented_files.length > 0) answer.presented_files = end.presented_files as StoredMessage['presented_files'];
          if (end.todos.length > 0) answer.todos = end.todos as StoredMessage['todos'];
          // Kept as it came, and sent again next time.
          answer.transcript.push(...end.transcript_append);
          if (end.context_usage) {
            conversation.last_prompt_tokens = end.context_usage.prompt_tokens;
            conversation.last_context_length = end.context_usage.context_length;
          }
        }
        conversation.cards.push(...this.cards);
      });
    } catch (error) {
      this.kit.options.onError?.(error, 'writing the turn into the conversation failed');
    }
  }
}

/** What a turn that lost its stream says, on the screen and in its row. */
const LOST = 'the connection to the chat server was lost';

const newMessage = (seq: number, role: StoredMessage['role'], content: string, status: MessageStatus, now: number): StoredMessage => ({
  id: randomUUID(),
  seq,
  role,
  hidden: false,
  content,
  thinking: '',
  status,
  tool_trace: [],
  sources: [],
  presented_files: [],
  todos: [],
  attachments: [],
  created_at: now,
  updated_at: now,
  transcript: [],
});
