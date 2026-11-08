import type { Capabilities, RowInfo } from '@sskrc/chat-types/capabilities';
import type { AiStatus, ChatModelRow } from '@sskrc/chat-types/chatApi';

/**
 * The models a turn's `model` reaches, in the order of the token's connections: each `name` once, on the first
 * connection that has it (a turn looks for the name in the connections in that order, so a later connection's
 * row of the same name is never the one called), and none found down. A row whose state is not known yet
 * (`unknown`) is called all the same; the server answers for it.
 */
export const callableRows = (capabilities: Capabilities): RowInfo[] => {
  const named = new Set<string>();
  return capabilities.rows.filter((row) => {
    if (named.has(row.name)) return false;
    named.add(row.name);
    return row.state !== 'down';
  });
};

/** The model a turn asks for when nothing names one: the first of `callableRows` that is up. */
export const defaultModelOf = (capabilities: Capabilities): string | undefined => callableRows(capabilities).find((row) => row.state === 'up')?.name;

/**
 * What the chat screen asks of the server first (`ChatTransport.fetchStatus`): which models it may offer, and
 * whether it can hear and speak. Made of what the chat server says a token's turns can do (`GET /v1/capabilities`;
 * a user's, under the user's short token, `ChatBackend.capabilities`): the models are `callableRows`, by the `name`
 * a turn's `model` takes (the row's id, `<connection>/<name>`, is what a card names it by, not a turn); the default
 * is `defaultModelOf`.
 *
 * Voice input and reading aloud are off here, and an app that has them overrides the fields it knows. What the chat
 * can do is the screen's to read from the capabilities themselves (`ChatTransport.fetchCapabilities`); what the
 * answer says of AI-Router and the connections (`router`, `connections`, `services`) and of a short token (`short`)
 * is the app's to read.
 */
export const chatStatus = (capabilities: Capabilities, overrides: Partial<AiStatus> = {}): AiStatus => {
  const rows = callableRows(capabilities);
  const chosen = defaultModelOf(capabilities) ?? rows[0]?.name;
  const available = rows.map(
    (row): ChatModelRow => ({
      id: row.name,
      label: row.label,
      provider: row.connection,
      // The upstream model's name is not said (the server keeps it to itself).
      model: '',
      group: '',
      kind: row.kind,
      members: [],
      chat_default: row.name === chosen,
      reachable: row.state === 'up' ? true : null,
      thinking: row.thinking ?? null,
      thinking_levels: row.thinking_levels ?? [],
      thinking_level: null,
      images: row.images ?? null,
      context_length: row.context_length ?? null,
    }),
  );
  const first = available.find((row) => row.chat_default);
  return {
    status: available.length > 0 ? 'online' : 'offline',
    models: { chat: { provider: first?.provider ?? '', model: '', ...(first ? { id: first.id, label: first.label } : {}), available } },
    voice_input: false,
    speech_output: false,
    ...overrides,
  };
};
