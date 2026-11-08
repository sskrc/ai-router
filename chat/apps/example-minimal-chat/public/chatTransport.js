// How the chat reaches this app's server: a `ChatTransport` (the chat's own list of what it asks of a server),
// written over the routes of server.ts. The calls this app does not offer (uploads, recordings, reading aloud)
// are left to `unsupportedTransport`, which refuses them: the chat shows a refusal as that action failing.
import { ChatTransportError, unsupportedTransport } from './chat-ui/ai-chat.bundle.js';

/** A failed call, as the chat reads one: the status and the server's code, and its words. */
const failure = async (response) => {
  let error;
  try {
    error = (await response.json()).error;
  } catch {
    // Not the app's own answer (a proxy's page).
  }
  return new ChatTransportError({ message: error?.message ?? `the server answered ${response.status}`, status: response.status, code: error?.code, detail: error?.message });
};

const call = async (path, { method = 'GET', body, signal } = {}) => {
  let response;
  try {
    response = await fetch(path, { method, headers: body === undefined ? {} : { 'content-type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body), signal, credentials: 'same-origin' });
  } catch (error) {
    if (signal?.aborted) throw new ChatTransportError({ message: 'cancelled', canceled: true, cause: error });
    throw new ChatTransportError({ message: 'the server could not be reached', cause: error });
  }
  if (!response.ok) throw await failure(response);
  return response;
};

const json = async (path, options) => (await call(path, options)).json();

/** What the user chose (model, language, "always allow") in the last request: the click on a card has none of its own. */
let lastChoices = {};

export const httpTransport = () =>
  unsupportedTransport({
    listSessions: (limit) => json(`/api/sessions${limit ? `?limit=${limit}` : ''}`),
    createSession: (modelId) => json('/api/sessions', { method: 'POST', body: { model_id: modelId } }),
    fetchSession: (id, before) => json(`/api/sessions/${id}${before ? `?before=${encodeURIComponent(before)}` : ''}`),
    fetchMessageDetails: (sessionId, messageId, part) => json(`/api/sessions/${sessionId}/messages/${messageId}/details?part=${part}`),
    patchSession: (id, patch) => json(`/api/sessions/${id}`, { method: 'PATCH', body: patch }),
    deleteSession: async (id) => void (await call(`/api/sessions/${id}`, { method: 'DELETE' })),
    searchSessions: (q, signal) => json(`/api/search?q=${encodeURIComponent(q)}`, { signal }),
    truncateSession: async (id, fromSeq) => void (await call(`/api/sessions/${id}/truncate`, { method: 'POST', body: { from_seq: fromSeq } })),

    // A turn: the answer is the stream of events the chat draws, ended by `done`.
    startTurn: async (request, signal) => {
      lastChoices = { model_id: request.model_id, language: request.language, auto_approve_kinds: request.auto_approve_kinds };
      return (await call('/api/chat', { method: 'POST', body: request, signal })).body;
    },
    // A turn the conversation is already running (a page that was reloaded meanwhile): none is a 204.
    followTurn: async (sessionId, signal) => {
      const response = await call(`/api/sessions/${sessionId}/stream`, { signal });
      return response.status === 204 ? 'idle' : response.body;
    },
    stopTurn: async (sessionId) => void (await call(`/api/sessions/${sessionId}/stop`, { method: 'POST', body: {} })),
    // The click on a card: the server approves it, the chat server asks it to run the tool, and the answer is what
    // the tool did (or why it failed), so the card says "Executing..." until it is known. The chat's next request, for
    // the same card, is the turn that goes on from there. It is sent with what the chat last sent of the user's choices.
    executeOperation: async (operation) => json(`/api/operations/${encodeURIComponent(operation.operation_id)}/execute`, { method: 'POST', body: lastChoices }),

    getPreferences: () => json('/api/preferences'),
    setCustomInstructions: (text) => json('/api/preferences', { method: 'PUT', body: { custom_instructions: text } }),
    fetchStatus: () => json('/api/status'),
    // What the chat can do ("What it can do"): the chat server's answer for this user, which this server reads under
    // the user's short token and passes on (the page is given no token of the chat server's).
    fetchCapabilities: (options) => json('/api/capabilities', options?.timeoutMs ? { signal: AbortSignal.timeout(options.timeoutMs) } : {}),
  });
