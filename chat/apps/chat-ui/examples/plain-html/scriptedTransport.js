// A ChatTransport that answers from a script, so the example needs no server
// and the check (../check.mjs) is the same every time. It is what an app
// writes against its own back end (`ChatTransport`, src/chatTransport.ts): the
// calls it supports, and `unsupportedTransport` refusing the rest.
//
// The script:
//   - a message with "save" in it: the model asks to run the app's own tool,
//     which needs approval (a card, kind `host_tool`);
//   - the approval's follow-up: a closing line;
//   - a message with "files" in it: a call that made a score (a file of the
//     conversation), a job an app's tool started, and files of the app's that
//     the answer points at (by the app's own ids);
//   - any other message: a short answer, a few words at a time.
//
// The files of the conversation are served from the page itself here (`readUrl`
// reads the script's own copy): an app serves them where its server keeps them.
import { unsupportedTransport } from '../../dist/element.js';

const MODEL = 'row-script';
const NOW = 1760320000;

const status = () => ({
  status: 'online',
  mcp: null,
  photo: { status: 'off' },
  voice_input: false,
  speech_output: false,
  tools: [],
  models: {
    chat: {
      provider: 'script',
      model: 'script',
      available: [{
        id: MODEL, label: 'Scripted model', service: 'script', provider: 'script', model: 'script', group: '', kind: 'row', members: [],
        caption: false, chat_default: true, reachable: true, thinking: null, thinking_levels: [], thinking_level: null, images: null, context_length: null,
      }],
    },
  },
});

// What the server offers (`GET /v1/capabilities`, src/chatTransport.ts): the tools of a turn, the models, and the
// services behind them. Whatever is not here is not told of in "What it can do".
const capabilities = () => ({
  server: { name: 'script', version: '0.0.0' },
  token: {
    rate_per_minute: 60, concurrency: 2, concurrency_per_user: 1, files_bytes: 0, files_bytes_per_user: 0, files_ttl_seconds: 3600,
    max_file_bytes: 1048576, skip_confirmation: false,
  },
  router: { state: 'up', checked_at: NOW * 1000 },
  connections: [{ name: 'script', kind: 'ai_router', state: 'up', checked_at: NOW * 1000 }],
  rows: [
    { id: 'script/row-script', name: MODEL, connection: 'script', label: 'Scripted model', kind: 'row', state: 'up', external: false, images: true, tools: true },
    { id: 'script/row-small', name: 'row-small', connection: 'script', label: 'Small model', kind: 'row', state: 'down', external: false, tools: false },
  ],
  services: [{ kind: 'whisper', state: 'up' }, { kind: 'image-gen', state: 'down' }],
  tools: {
    providers: { 'builtin:agent': true, 'builtin:generate': true, 'builtin:media': true, 'builtin:web': true },
    off: [],
    names: ['web_search', 'todo_write', 'ask_user', 'tool_search', 'media_transcript'],
  },
  mcp_servers: [],
});

const sse = (events) => events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join('');

/** `events` as a stream that hands them out one by one, `delay` ms apart. */
const slowStream = (events, delay) => {
  const encoder = new TextEncoder();
  let next = 0;
  return new ReadableStream({
    pull: (controller) => new Promise((resolve) => {
      setTimeout(() => {
        if (next < events.length) controller.enqueue(encoder.encode(sse([events[next++]])));
        else controller.close();
        resolve();
      }, delay);
    }),
  });
};

const words = (text) => text.split(/(?<= )/).map((content) => ({ type: 'token', step: 1, content }));

/** `examples/score.abc` of multimodal-art-projection/YuE (Apache-2.0): a score of YuE2's dialect. */
const SCORE = `X:1
T:
M:4/4
L:1/16
Q:1/4=88
V: Vocal clef=treble name="Vocal Melody" snm="Vocal"
V: Ins clef=treble name="Ins Melody" snm="Inst."
K:C
% verse
V: Vocal
"C"E2G2A2G2E2D2C4|"G"D2E2G2E2D2C2D4|"Am"E2G2A2c2B2A2G4|"F"F2E2D2E2G2E2C4|
V: Ins
Z4|
`;

/** Where a file of the conversation is served (a path of this page: it is never fetched, `readUrl` answers for it). */
const attachmentUrl = (id) => `./conversation-files/${encodeURIComponent(id)}`;
const FILES = { [attachmentUrl('file-song')]: SCORE };

const madeFiles = [
  // A music generation: the score it made, kept in the conversation.
  {
    type: 'tool_result',
    tool: 'generate_music',
    call_id: 'call-2',
    step: 1,
    summary: 'Made a song',
    content: 'Made a song.',
    generated: [{ id: 'file-song', name: 'song.abc', mime: 'text/vnd.abc', size: SCORE.length, kind: 'text' }],
  },
  // A tool of the app's that started a job: an app that follows no jobs is shown none.
  { type: 'tool_result', tool: 'notes_convert', call_id: 'call-3', step: 1, summary: 'Started', content: 'Started.', jobs: [{ job_id: 'job-1', kind: 'conversion', output_name: 'clip.mp4' }] },
  ...words('Here is the song, and the notes it is about. '),
  // The files of the app's the answer points at, by the app's ids.
  {
    type: 'metadata',
    phase: 'final',
    sources: [],
    presented_files: [
      { id: 'note-17', name: 'Shopping.txt', kind: 'text', size: 42, place: 'Notes' },
      { id: 'photo-3', name: 'beach.jpg', kind: 'image', size: 123456, place: 'Notes' },
    ],
    context_usage: null,
  },
];

const approvalCard = {
  type: 'tool_result',
  tool: 'notes_save',
  call_id: 'call-1',
  step: 1,
  label: 'Save the note',
  content: 'Waiting for approval.',
  pending_operation: {
    operation_id: 'op-1',
    kind: 'host_tool',
    approval_key: 'host:notes:save',
    target: { path: '', name: 'Save the note' },
    preview: { summary: 'Save the note "Shopping" with 3 lines', warning: '' },
    card: {
      title: 'Save the note',
      summary: 'Save the note "Shopping" with 3 lines',
      approval_key: 'host:notes:save',
      preview: { format: 'text', body: 'Shopping\n- milk\n- eggs\n- bread' },
    },
  },
  operation_status: 'pending',
};

export const scriptedTransport = () => {
  const sessions = [];
  const created = (modelId) => {
    const id = `session-${sessions.length + 1}`;
    const summary = {
      id, title: '', title_overridden: false, model_id: modelId, pinned: false, last_prompt_tokens: null, last_context_length: null,
      created_at: NOW, updated_at: NOW, message_count: 0, preview: null,
    };
    sessions.push(summary);
    return summary;
  };
  const answerTo = (request) => {
    if (request.operation_followup) return [...words('Done: the note is saved. '), { type: 'done' }];
    if (/save/i.test(request.text)) return [...words('I would like to save that note. '), approvalCard, { type: 'done' }];
    if (/files/i.test(request.text)) return [...madeFiles, { type: 'done' }];
    return [...words(`You said: ${request.text}. This answer comes from a script, a few words at a time. `), { type: 'done' }];
  };
  return unsupportedTransport({
    listSessions: async () => sessions.map((session) => ({ ...session })),
    createSession: async (modelId) => ({ ...created(modelId) }),
    fetchSession: async (id) => ({ ...sessions.find((session) => session.id === id), messages: [], has_more: false }),
    patchSession: async (id) => ({ ...sessions.find((session) => session.id === id) }),
    startTurn: async (request) => slowStream(answerTo(request), 40),
    followTurn: async () => 'idle',
    stopTurn: async () => undefined,
    // The approval ran the app's tool; what the card shows of it is the answer's `context`.
    executeOperation: async () => ({ context: 'Saved.' }),
    attachmentUrl,
    readUrl: async (url) => {
      if (!(url in FILES)) throw new Error(`nothing at ${url}`);
      return new TextEncoder().encode(FILES[url]).buffer;
    },
    getPreferences: async () => ({ custom_instructions: '', enabled: true, max_chars: 2000, prompt_section: '' }),
    fetchStatus: async () => status(),
    fetchCapabilities: async () => capabilities(),
  });
};
