import type { AiStatus, ChatModelRow } from '@sskrc/ai-router-types/aiApi';
import type { Capabilities } from './client.js';

/**
 * What the chat screen asks of the server first (`ChatTransport.fetchStatus`): which models it may offer, and what
 * the AI can do. Made of what AI-Router says the app's token can use (`GET /v1/capabilities`), so a model the token
 * may not name, or one that is found down, is not in the menu.
 *
 * The screen reads more of the status than a plain app has (a photo search, voice input, the built-in tools'
 * sections); they are off here, and an app that has them overrides the fields it knows.
 */
export const chatStatus = (capabilities: Capabilities, overrides: Partial<AiStatus> = {}): AiStatus => {
  const rows = capabilities.rows.filter((row) => row.kind === 'llm' && row.state !== 'down');
  const available: ChatModelRow[] = [
    ...rows.map((row, at): ChatModelRow => ({
      id: row.id,
      label: row.label ?? row.model ?? row.id,
      provider: row.service,
      model: row.model ?? '',
      group: '',
      kind: 'row',
      members: [],
      caption: false,
      chat_default: at === 0,
      reachable: row.state === 'up' ? true : null,
      thinking: null,
      thinking_levels: [],
      thinking_level: null,
      images: typeof row.images === 'boolean' ? row.images : null,
      context_length: typeof row.context_length === 'number' ? row.context_length : null,
    })),
    ...capabilities.bundles
      .filter((bundle) => bundle.state !== 'down' && bundle.state !== 'unavailable')
      .map((bundle): ChatModelRow => ({
        id: bundle.name,
        label: bundle.label,
        provider: 'bundle',
        model: '',
        group: '',
        kind: 'bundle',
        members: [],
        caption: false,
        chat_default: false,
        reachable: bundle.state === 'up' ? true : null,
        thinking: null,
        thinking_levels: [],
        thinking_level: null,
        images: typeof bundle.images === 'boolean' ? bundle.images : null,
        context_length: typeof bundle.context_length === 'number' ? bundle.context_length : null,
      })),
  ];
  const first = available[0];
  return {
    status: available.length > 0 ? 'online' : 'offline',
    models: { chat: { provider: first?.provider ?? '', model: first?.model ?? '', available } },
    photo: { status: 'off' },
    voice_input: false,
    speech_output: false,
    tools: [],
    ...overrides,
  };
};
