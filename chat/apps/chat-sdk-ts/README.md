# @sskrc/chat-sdk

A server's way into the chat server (ai-chat): run the chat's turns for your users, run **your own tools** when the
model calls them, keep the conversations. TypeScript, Node 18 or later, no dependency but the chat's types
(`@sskrc/chat-types`).

The chat server runs the harness (the model, through AI-Router or an external API; the built-in tools; the sub-agents;
the cards that ask for a click). Your app keeps what is yours: the conversations, the tools, its users. The calls go one
way only, from your server to the chat server, so an app behind a NAT works: the chat server asks for a tool of yours in
the stream your server opened (`host_tool_call`), and your server answers by a POST. What the chat server speaks (the
URLs, the tokens, the codes) is in `chat/README.md`.

```
the user's browser            your server (this SDK)                 the chat server
 <ai-chat> ──────────▶ ChatBackend: conversations, your tools ──────▶ harness, built-in tools ──▶ AI-Router
 (chat-ui's one-file  ◀──────── the screen's events (SSE)   ◀──────── host_tool_call, cards, turn_end
  build)                       runs your tool, POSTs the answer ─────▶
```

The whole thing in one place is `apps/example-minimal-chat/`: a Node server, a tool of its own that needs a click,
and the chat in a page with no bundler (it takes text attachments only, and serves no chat files to its page).

## Install

The package is part of the chat's pnpm workspace. Its JavaScript is built with `pnpm build` (`dist/`); the types are
read from `src/`. Another app takes the tarball `scripts/pack-packages.sh` makes (`sskrc-chat-sdk-<version>.tgz`: `src/`
without the tests, and `dist/`, which `prepack` builds as it is packed; the chat's Release carries it from D1 on),
with `sskrc-chat-types-<version>.tgz` mapped to `@sskrc/chat-types` by `pnpm.overrides`.

```json
{ "dependencies": { "@sskrc/chat-sdk": "workspace:*" } }
```

## A server in 40 lines

```ts
import { ChatBackend, ChatClient, JsonFileConversationStore, chatStatus, defineHostTool, proxyFile } from '@sskrc/chat-sdk';

const backend = new ChatBackend({
  // The app's own token (`aic_…`) stays on the server.
  client: new ChatClient({ baseUrl: process.env.CHAT_URL!, token: process.env.CHAT_TOKEN! }),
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
chatStatus(await backend.capabilities(user));                     // the screen's status: the models and the tools the user's turns have
await backend.capabilities(user);                                 // the screen's "What it can do" (`ChatTransport.fetchCapabilities`)
await proxyFile(res, await backend.fileContent(user, id));        // a chat file for the screen (`attachmentUrl`): a download that runs nothing
                                                                  // (a Fetch route returns `backend.fileContent(user, id)` as it is)
```

`ChatBackend` does, for each turn:

- starts it under the **user's short token** (`POST /v1/session-tokens`, kept while it has time), so the user's turns, cards
  and files are the user's. The token is as narrow as you say (`sessionTokens: { narrow }`); said nothing, it is
  `CHAT_NARROWING`: the app's connections (the models), none of the chat's own tools or MCP servers, and no skipping of
  confirmation. `{ narrow: 'inherit' }` is the app's own width. If the chat server will not make a token that narrow (a
  narrowing wider than the app's token is `narrowing_widens`), the turn fails: it does not run under the app's token. A
  short token the server stops taking (401: it ended while a long turn ran, it was revoked, the key was replaced) is made
  anew, once (calls refused under it at once make one new token between them), and the call made again; refused again, the
  call fails as it came;
- names the model the screen chose, else the conversation's, else the backend's `model`, else the first model the user's
  turns can call and is up (`defaultModelOf`: by `name`, the first connection that has a name being the one called);
- relays the chat server's events in the shape `<ai-chat>` reads (`ScreenLedger`): `content` is `draft_token` or `token`,
  `tool_end` is `tool_result` or `tool_error` with the card riding on it, and `session`, `metadata` and `done` are made here;
- answers `host_tool_call` with your tools (`preview`, then `execute` after the click) on tasks of their own, and POSTs the
  answers; a call delivered twice runs once;
- writes the turn into the conversation, and keeps `transcript_append`, which it sends back as the next turn's `messages`.
  The row is the one `turn_started.row` names as the turn opens (a bundle's name), then the one that answered
  (`turn_end.row`);
- tells you of the files the turn's tools made, and of the ones they could not keep (`onFiles(files, { notKept })`);
- takes the stream up again from the event after the last one (`GET …/stream?after=`) when the connection breaks;
- keeps running when the screen goes away: the events are kept until the turn is over, and a reader that comes late gets
  them from the start (`follow`).

A card that needs a click ends the turn (`waiting_approval`). The user's answer comes back in two steps:

1. **`backend.execute(user, operationId)`** is the click on "run". It approves the card; the chat server asks your server to
   `execute` the tool in the turn that starts, with the `operationRef` your `preview` returned (check it in `execute`, see
   below). It answers with how the tool ran as soon as the chat server says the card ran: `{ status: 'executed', content,
   summary }` or `{ status: 'failed', error }`. The turn goes on and answers meanwhile. A screen that shows "Executing..."
   until this answers never says "done" before it is. A card that failed stays, and can be answered again.
2. **`backend.run(user, { sessionId, decision: { operationId, outcome } })`** is the screen's own request for the same
   card (a refusal, an answer to a question, or, after `execute`, the follow-up the chat sends): for a card `execute`
   started, it is that turn, with its events from the start; for the others it starts the turn that goes on.

## The pieces

| | |
| --- | --- |
| `ChatClient` | One method for each call: `capabilities`, `startTurn`, `followTurn`, `decide`, `answerHostCall`, `stopTurn`, `createSessionToken`, `revokeSessionToken`, `revokeSessionTokens`, `uploadFile`/`getFile`/`listFiles`/`deleteFile`/`fileContent`. A turn is an async iterable of `TurnStreamEvent`. `withToken(token)` is the same server under another token. There is no `models`: the models are `capabilities().rows`. |
| `ChatServerError` | The server's `code` (`CHAT_ERROR_STATUS` lists them with their status) and `status`; `unreachable` (no answer), `temporary` (worth trying again, below), `retryAfterSeconds` (`Retry-After`), `invalidToken`. |
| `SessionTokens` | A short token for each user, kept while it has time, made again before it ends. **`narrow` is required**: how much less than the app's token a user's has (`'inherit'` for the same width; nothing narrows by itself). `clientFor(user)` is the chat server under the user's token. Calls that find a token nearly out at once make one new one between them. `revoke(user)` revokes every token of the user (a sign-out), `revokeOne(id)` one, `forget(user)` drops the one held here, `renew(user, refused)` makes one in place of a refused one. Revoking does not keep the user out: the next `get` makes a new token; stop asking for the user first. |
| `defineHostTool`, `HostTools` | Your tools, by name. `preview` makes the card, `execute` does the work, `validate` reads the model's arguments. `HostToolFailure` is a failure the model reads (`retryable`). A call that is delivered twice runs once. `context.files.upload` keeps a file for the turn's user; the result's `files` hands it to the conversation. |
| `ChatBackend`, `LiveTurn` | The turn, as above (`run`, `execute`, `follow`, `stop`, `detail`), and for the user: `capabilities`, `uploadFile`, `fileContent`. `LiveTurn.response()` is a `Response` of server-sent events; `read()` is the same as an async iterable. |
| `proxyFile`, `fileResponse`, `fileHeaders` | A chat file passed on to the screen as a download that runs nothing (below). `ChatBackend.fileContent` answers with `fileResponse` already. |
| `Conversations`, `ConversationStore` | What a chat screen asks of the conversation store (list, a page, rename, pin, edit, search, details of a message). The store is yours: `MemoryConversationStore`, `JsonFileConversationStore` (one JSON file for each conversation, renamed into place), or your database. Every change goes through one lock for the conversation, so a turn writing and a rename do not lose each other. |
| `chatStatus`, `callableRows`, `defaultModelOf` | The screen's first question (which models, which tools), made of `capabilities`: the models by the `name` a turn's `model` takes, each name once (a later connection's row of the same name is never the one called), none found down; the built-in tools a turn is offered (`tools.names`), but `tool_search`. |
| `./mcp` | `McpStdioClient` and `mcpHostTools`: MCP servers on this machine as your own tools (below). |

### What is worth trying again (`temporary`)

| Status | Codes | `temporary` |
| --- | --- | --- |
| 0 | `unreachable` (no answer) | yes |
| 408 | `upload_idle` (an upload sent nothing for a while; its place and room were given back) | yes |
| 429 | `too_many_running`, `busy`, `rate_limited`, `uploads_busy`, `too_many_session_tokens`, `auth_throttled` | yes, after `Retry-After` |
| 502, 504 | a proxy in front of the server did not reach it | yes |
| 503 | `router_unavailable` (`Retry-After: 1`: the server has just asked AI-Router of the binding for the first time; `5`: AI-Router has not answered for a while), `model_down` | yes, after `Retry-After`. A turn refused so is not counted in the token's minute |
| 400, 404, 409, 413, 416 | the request's form, a name that is not there (`model_not_found`, `file_not_found`, `session_token_not_found`), `narrowing_widens`, `invalid_ttl`, … | no |
| 401, 403 | `invalid_token`; what the token may not do (`connection_not_allowed`, `router_token_missing`, `approval_mode_not_allowed`, `end_user_mismatch`, `session_token_not_allowed`, …) | no |
| 424, 500, 507 | `router_token_refused` (AI-Router refused the bound token), `connection_not_configured`, `files_full` | no: somebody has to mend it |

### Your tools

```ts
defineHostTool<{ path: string }>({
  name: 'write_file',
  description: '…',
  inputSchema: { … },
  approval: 'always',                       // 'none' (default) | 'always' | 'after_read'
  drafts: true,                             // the model writes the file's text into the arguments: show it as it is written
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

- A tool that only reads: `approval: 'none'` (`reads` is `true` unless you say `false`: a tool is taken for one that brings content into the chat, and after one the chat server asks before a web search or an outgoing request). `reads: false` is for a tool that brings nothing in (one that only writes).
- A tool whose arguments carry a file's text says `drafts: true`: while the model writes them, the screen gets
  `tool_draft` events (the file, as the argument `target`, `path` or `file` names it, and how many lines so far; never
  the text), and the model's API is asked to stream them. The chat knows none of your tools' names, so a tool that
  does not say is not drafted.
- A tool that reads asks for a click all the same where the connection of the turn's model confirms reads
  (`confirm_reads`; the chat server's `needs_card`): a connection to AI-Router does by default, since AI-Router may hand
  the call to a row on another machine, so `approval: 'none'` with `reads: true` is a card there. The operator turns it off
  per connection (`[[connections]] confirm_reads = false`); the example's check does, for its AI-Router on the machine.
- A name is letters, digits, `_` and `-`, at most 64, and not a built-in tool's (the chat server refuses the turn with
  `host_tool_name_taken`).
- `operationRef` is left out of the JSON when you return none.

### Local MCP servers as your tools

```ts
import { McpStdioClient, mcpHostTools } from '@sskrc/chat-sdk/mcp';

const docs = await McpStdioClient.connect({ command: 'docs-mcp', args: ['--stdio'] });
const tools = await mcpHostTools(docs, { prefix: 'docs' });  // `docs_<tool>`; a tool that says `readOnlyHint` runs, any other asks
new ChatBackend({ …, tools: [...myTools, ...tools] });
```

The server is started and called here and is never reachable from the chat server. The child gets a small environment
(`PATH`, `HOME`, ... and what you add in `env`), not this process's secrets.

The client is the stdio half of MCP, written out in `src/mcp.ts` (newline-delimited JSON-RPC: `initialize`,
`tools/list`, `tools/call`). The official `@modelcontextprotocol/sdk` was weighed and not taken: for these four calls it
brings its server side along, about ninety packages (express, hono, jose, ajv, ...) into your supply chain
(`docs/AI/prs/ai-router-sdk-2026-11-01.md`, the record of this SDK's first form). A server the chat server should run for
every app is the chat server's own (`[harness.mcp_servers]`).

## What goes where

- **The app's token (`aic_…`) never reaches the browser.** The browser talks to your server; your server talks to the chat
  server. A page that talks to the chat server itself is given `SessionTokens.get(user)`: short, for one user, as narrow as
  the `narrow` you wrote (it is the app's width only with `'inherit'`). What it is, your server decides before any is made:
  the user's name, how long it lives (`ttlSeconds`, 30 minutes by default) and how narrow it is. Hand it out only to a user
  your server has signed in: the holder can call the chat server with it, outside your server, until it ends or you
  revoke it (`revoke(user)`, `revokeOne(id)`). Revoking does not stop the SDK from making the user a new token (the next
  `get`, or a call refused under the revoked one): an app that shuts a user out stops serving the user first. A token the
  server finished making after the revocation (a call that was making one meanwhile) is not revoked.
- **A chat file goes to the screen as a download that runs nothing.** The chat server answers a file's bytes with
  `Content-Disposition: attachment`, `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox`, the type
  found in the bytes, and `Content-Range` for a range. A tool may make a page (`create_simulation` writes HTML, `run_code`
  an SVG): **do not copy only the body and the `Content-Type`** into your own response, or that page runs at your app's
  origin, with your cookies. `ChatBackend.fileContent` answers with the app's response already (`fileResponse`): a Fetch
  route returns it as it is, a Node route writes it with `proxyFile(res, file)`. Both pass on what the bytes are
  (`FILE_HEADERS`: the type, the length, the range) and always say `attachment` (with the name that came), `nosniff`,
  `sandbox` and `Cache-Control: private, no-store` (it is one user's), whatever came: a proxy on the way that drops or
  loosens a header (`inline`, a policy without `sandbox`) changes nothing of it. `ChatClient.fileContent` is the wire, as it came.
- **`X-AI-End-User` is spelled two ways.** The chat server reads the name percent-encoded (UTF-8, `encodeURIComponent`: a
  name of any script fits in a header), and the SDK always sends it so. AI-Router's header of the same name takes plain
  ASCII as it is. So `a%41` is the user `aA` at the chat server and the user `a%41` at AI-Router (the chat server does not
  send the header there; it names the user in the body). The query of `revokeSessionTokens` is read the same way: `+` is
  `+`, never a space.
- **Skipping confirmation** (`fullAccess`, `alwaysAllow`) is refused by the chat server (403 `approval_mode_not_allowed`)
  unless the app's token has `skip_confirmation` in its policy, and a short token skips none unless you write
  `skip_confirmation: true` in `narrow` (on a token that may). A screen that may skip confirmation is a screen that can run
  what a card asks about with no click: do not write `true` for a token you give a screen.
- **The chat server needs to be told what a tool reads.** A tool that brings what the user can see into the chat must say
  `reads: true` (the default; say `false` only for one that brings nothing in), and the `tool` messages of a turn must be
  sent back with the next one as they came (`transcript_append`): the chat server makes a web search or an outgoing
  request a card once the conversation has read something, and it knows that from these two.
- **Every conversation has an owner**, the string you pass as `owner`/`user`. A store call for the wrong owner finds nothing.
- **Use HTTPS** between the browser and your server (and mark the session cookie `Secure`), and between your server and
  the chat server unless they are on one machine. The chat server's own listener is plain HTTP; put a proxy in front.
- **CORS**: the screen calls your server on its own origin, so there is none to set. A page on another origin that calls
  the chat server directly with a short token needs the origin in the token's `cors_origins`.
- Your routes check who the user is, and that a request that changes something comes from your own page.

## Tests

`pnpm test` runs against a fake chat server (`src/testing/fakeChatServer.ts`, a small HTTP server that speaks the chat
server's API with its codes): the turn and its events, the tools' round trip, the card (approved: runs once with what the
card pinned; refused: runs nothing), `transcript_append` sent back, the answering row, stop, taking the stream up again, a
late reader, short tokens (made, kept, made again after a 401, revoked by name and by id), the model of a turn that names
none, `chatStatus`, a file passed on with its headers, the stores, and a stdio MCP server. `errors.test.ts` holds
`CHAT_ERROR_STATUS` to the codes the chat server's sources say. `apps/example-minimal-chat` runs the whole thing against a
real `ai_chat` (on a scripted AI-Router) in a real browser (`pnpm check:example`).
