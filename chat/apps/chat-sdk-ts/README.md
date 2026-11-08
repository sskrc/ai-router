# @rag-system/ai-router-sdk

A server's way into AI-Router: run the chat's turns for your users, run **your own tools** when the model
calls them, keep the conversations. TypeScript, Node 18 or later, no dependency but the types of
`@sskrc/chat-types` (the short tokens' too: `@sskrc/chat-types/sessionTokens`, the chat server's since C5).

The short tokens it asks for (`SessionTokens`, the default `CHAT_NARROWING`) are in the chat server's form. The
SDK is pointed at the chat server in P2 of chat-product-split-2026-11-07.md; until then, an app that points it at
AI-Router has a short token made only with `narrow: 'inherit'` (AI-Router refuses the chat's `narrow`, so
`ChatBackend`'s turns, under `CHAT_NARROWING` by default, fail there).

AI-Router runs the harness (the model, the built-in tools, the sub-agents, the cards that ask for a click). Your app
keeps what is yours: the conversations, the tools, its users. The calls go one way only, from your server to
AI-Router, so an app behind a NAT works: the router asks for a tool of yours in the stream your server opened
(`host_tool_call`), and your server answers by a POST.

```
the user's browser            your server (this SDK)                 AI-Router
 <ai-chat> ──────────▶ ChatBackend: conversations, your tools ──────▶ harness, built-in tools
 (chat-ui's one-file  ◀──────── the screen's events (SSE)   ◀──────── host_tool_call, cards, turn_end
  build)                       runs your tool, POSTs the answer ─────▶
```

The whole thing in one place is `apps/example-minimal-chat/`: a Node server, a tool of its own that needs a click,
and the chat in a page with no bundler. `docs/ai-router.md` ("組み込み: ほかのアプリに置く") walks through it.

## Install

The package is part of this repository's pnpm workspace. Its JavaScript is built with `pnpm build` (`dist/`); the
types are read from `src/`.

```json
{ "dependencies": { "@rag-system/ai-router-sdk": "workspace:*" } }
```

## A server in 40 lines

```ts
import { AiRouterClient, ChatBackend, JsonFileConversationStore, chatStatus, defineHostTool } from '@rag-system/ai-router-sdk';

const backend = new ChatBackend({
  // The app's own token (`air_…`) stays on the server.
  client: new AiRouterClient({ baseUrl: process.env.AI_ROUTER_URL!, token: process.env.AI_ROUTER_TOKEN! }),
  store: new JsonFileConversationStore('./data/conversations'),
  tools: [
    defineHostTool({
      name: 'save_note',
      description: 'Save a note for the user',
      inputSchema: { type: 'object', properties: { title: { type: 'string' }, body: { type: 'string' } }, required: ['title', 'body'] },
      approval: 'always', // the user clicks before it runs
      preview: ({ title, body }) => ({ card: { title: 'Save a note', summary: `Save "${title}"`, preview: { format: 'text', body } } }),
      execute: async ({ title, body }, { owner }) => `saved ${title}`, // `owner` is the user the turn is for
    }),
  ],
});

// In your routes (the user is whoever your app has logged in):
const live = await backend.run(user, { sessionId, text });       // starts the turn; throws a ChatError for what it can refuse
return live.response();                                           // the screen's events, as `text/event-stream`
await backend.stop(user, sessionId);                              // the user's stop
backend.follow(user, sessionId);                                  // a page that came back while the turn ran (undefined: none)
await backend.conversations.list(user);                           // the list, a page of messages, rename, edit (truncate), search
chatStatus(await client.capabilities());                          // the models the screen may offer
```

`ChatBackend` does, for each turn:

- starts it under the **user's short token** (`POST /v1/session-tokens`, kept while it has time), so the user's files and
  cards are the user's. The token is as narrow as you say (`sessionTokens: { narrow }`); said nothing, it is `CHAT_NARROWING`:
  the app's connections (the models), none of the chat's own tools or MCP servers, and no skipping of confirmation. `{ narrow: 'inherit' }` is the app's own width. If the
  router will not make a token that narrow, the turn fails: it does not run under the app's token;
- relays the router's events in the shape `<ai-chat>` reads (`ScreenLedger`; the same differences as
  `ai_chat/router_screen.rs` of RAG-System): `content` is `draft_token` or `token`, `tool_end` is `tool_result` or
  `tool_error` with the card riding on it, and `session`, `metadata` and `done` are made here;
- answers `host_tool_call` with your tools (`preview`, then `execute` after the click) on tasks of their own, and POSTs the
  answers; a call delivered twice runs once;
- writes the turn into the conversation, and keeps `transcript_append`, which it sends back as the next turn's `messages`;
- takes the stream up again from the event after the last one (`GET …/stream?after=`) when the connection breaks;
- keeps running when the screen goes away: the events are kept until the turn is over, and a reader that comes late gets
  them from the start (`follow`).

A card that needs a click ends the turn (`waiting_approval`). The user's answer comes back in two steps:

1. **`backend.execute(user, operationId)`** is the click on "run". It approves the card; AI-Router asks your server to
   `execute` the tool in the turn that starts, with the `operationRef` your `preview` returned (check it in `execute`, see
   below). It answers with how the tool ran as soon as the router says the card ran: `{ status: 'executed', content, summary }`
   or `{ status: 'failed', error }`. The turn goes on and answers meanwhile. A screen that shows "Executing..." until this
   answers never says "done" before it is. A card that failed stays, and can be answered again.
2. **`backend.run(user, { sessionId, decision: { operationId, outcome } })`** is the screen's own request for the same
   card (a refusal, an answer to a question, or, after `execute`, the follow-up the chat sends): for a card `execute`
   started, it is that turn, with its events from the start; for the others it starts the turn that goes on.

## The pieces

| | |
| --- | --- |
| `AiRouterClient` | One method for each call: `capabilities`, `models`, `startTurn`, `followTurn`, `decide`, `answerHostCall`, `stopTurn`, `createSessionToken`, `uploadFile`/`getFile`/`deleteFile`/`fileContent`. A turn is an async iterable of `TurnStreamEvent`. `withToken(token)` is the same router under another token. |
| `AiRouterError` | The router's `code` (`model_not_found`, `rows_busy`, `files_full`, ...) and `status`; `unreachable` (no answer), `temporary` (worth trying again), `retryAfterSeconds`, `invalidToken`. |
| `SessionTokens` | A short token for each user, kept while it has time, made again before it ends. **`narrow` is required**: how much less than the app's token a user's has (`'inherit'` for the same width; nothing narrows by itself). A browser may be given one, never the app's own token, but a short token is only as safe as the width you gave it. `clientFor(user)` is the router under the user's token. |
| `defineHostTool`, `HostTools` | Your tools, by name. `preview` makes the card, `execute` does the work, `validate` reads the model's arguments. `HostToolFailure` is a failure the model reads (`retryable`). A call that is delivered twice runs once. |
| `ChatBackend`, `LiveTurn` | The turn, as above (`run`, `execute`, `follow`, `stop`, `detail`). `LiveTurn.response()` is a `Response` of server-sent events; `read()` is the same as an async iterable. |
| `Conversations`, `ConversationStore` | What a chat screen asks of the conversation store (list, a page, rename, pin, edit, search, details of a message). The store is yours: `MemoryConversationStore`, `JsonFileConversationStore` (one JSON file for each conversation, renamed into place), or your database. Every change goes through one lock for the conversation, so a turn writing and a rename do not lose each other. |
| `chatStatus` | The screen's first question (which models, what the AI can do), made of `capabilities`. |
| `./mcp` | `McpStdioClient` and `mcpHostTools`: MCP servers on this machine as your own tools (below). |

### Your tools

```ts
defineHostTool<{ path: string }>({
  name: 'write_file',
  description: '…',
  inputSchema: { … },
  approval: 'always',                       // 'none' (default) | 'always' | 'after_read'
  validate: (input) => parse(input),        // throw a HostToolFailure to refuse the arguments
  preview: (args) => ({
    card: { title: 'Write a file', summary: args.path, preview: { format: 'diff', body: diff } },
    operationRef: hashOf(currentContent),   // pins what the user was shown …
  }),
  execute: async (args, context) => {       // … and `execute` refuses when the world no longer matches
    if (context.operationRef !== hashOf(await read(args.path))) throw new HostToolFailure('the file changed; ask again');
    …
  },
});
```

- A tool that only reads: `approval: 'none'` (`reads` is `true` unless you say `false`: a tool is taken for one that brings content into the chat, and after one the router asks before a web search or an outgoing request). `reads: false` is for a tool that brings nothing in (one that only writes).
- A name is letters, digits, `_` and `-`, at most 64, and not a built-in tool's (the router refuses the turn with
  `host_tool_name_taken`).
- `operationRef` is left out of the JSON when you return none.

### Local MCP servers as your tools

```ts
import { McpStdioClient, mcpHostTools } from '@rag-system/ai-router-sdk/mcp';

const docs = await McpStdioClient.connect({ command: 'docs-mcp', args: ['--stdio'] });
const tools = await mcpHostTools(docs, { prefix: 'docs' });  // `docs_<tool>`; a tool that says `readOnlyHint` runs, any other asks
new ChatBackend({ …, tools: [...myTools, ...tools] });
```

The server is started and called here and is never reachable from the router. The child gets a small environment (`PATH`,
`HOME`, ... and what you add in `env`), not this process's secrets.

The client is the stdio half of MCP, written out in `src/mcp.ts` (newline-delimited JSON-RPC: `initialize`,
`tools/list`, `tools/call`). The official `@modelcontextprotocol/sdk` was weighed and not taken: for these four calls it
brings its server side along, about ninety packages (express, hono, jose, ajv, ...) into your supply chain
(`docs/AI/prs/ai-router-sdk-2026-11-01.md`). A server the router should run for every app is the router's own
(`[harness.mcp_servers]`).

## What goes where

- **The app's token (`air_…`) never reaches the browser.** The browser talks to your server; your server talks to the router.
  A page that talks to the router itself is given `SessionTokens.get(user)`: short, for one user, as narrow as the `narrow` you wrote
  (it is the app's width only with `'inherit'`). Hand it out only to a user your server has signed in: the holder can call the
  router with it, outside your server, for as long as it lives.
- **Skipping confirmation** (`fullAccess`, `alwaysAllow`) is refused by the router (403 `approval_mode_not_allowed`) unless the
  app's token has `skip_confirmation` in its policy, and a short token of the chat server's skips none unless you write
  `skip_confirmation: true` in `narrow` (on a token that may). A screen that may skip confirmation is a screen that can run
  what a card asks about with no click: do not write `true` for a token you give a screen.
- **The router needs to be told what a tool reads.** A tool that brings what the user can see into the chat must say
  `reads: true` (the default; say `false` only for one that brings nothing in), and the `tool` messages of a turn must be sent back with the next one as they came (`transcript_append`):
  the router makes a web search or an outgoing request a card once the conversation has read something, and it knows that from
  these two.
- **Every conversation has an owner**, the string you pass as `owner`/`user`. A store call for the wrong owner finds nothing.
- **Use HTTPS** between the browser and your server (and mark the session cookie `Secure`), and between your server and
  the router unless they are on one machine. The router's own listener is plain HTTP; put a proxy in front.
- **CORS**: the screen calls your server on its own origin, so there is none to set. A page on another origin that calls
  the router directly with a short token needs the origin in the token's `cors_origins`.
- Your routes check who the user is, and that a request that changes something comes from your own page.

## Tests

`pnpm test` runs against a fake AI-Router (`src/testing/fakeRouter.ts`, a small HTTP server that speaks the router's turn
API with its codes): the turn and its events, the tools' round trip, the card (approved: runs once with what the card
pinned; refused: runs nothing), `transcript_append` sent back, stop, taking the stream up again, a late reader, short tokens,
uploads, the stores, and a stdio MCP server. `apps/example-minimal-chat` runs the whole thing against a real
`ai_router` in a real browser (`pnpm check:example`).
