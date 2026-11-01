// A ChatTransport that answers from a script, so the example needs no server
// and the check (../check.mjs) is the same every time. It is what an app
// writes against its own back end (`ChatTransport`, src/chatTransport.ts): the
// calls it supports, and `unsupportedTransport` refusing the rest.
//
// The script:
//   - a message with "save" in it: the model asks to run the app's own tool,
//     which needs approval (a card, kind `host_tool`);
//   - the approval's follow-up: a closing line;
//   - any other message: a short answer, a few words at a time.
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
    reportActivity: async () => undefined,
    // The approval ran the app's tool; what the card shows of it is the answer's `context`.
    executeOperation: async () => ({ context: 'Saved.' }),
    getPreferences: async () => ({ custom_instructions: '', enabled: true, max_chars: 2000, prompt_section: '' }),
    fetchStatus: async () => status(),
  });
};
