import { describe, expect, it } from 'vitest';
import type { TurnStreamEvent } from '@sskrc/chat-types/turn';
import { ScreenLedger } from './index.js';
import { builtinOperation, cardSeen, pendingOperation } from './screen.js';

const event = (fields: Record<string, unknown>) => fields as unknown as TurnStreamEvent;

describe('ScreenLedger', () => {
  it('says the chat server\'s names the screen\'s way: a step\'s text is a draft, an error told as the answer is a token, no number', () => {
    const ledger = new ScreenLedger();
    const card = () => ({});
    expect(ledger.screen(event({ type: 'content', content: 'あ', step: 2, seq: 4 }), card)).toEqual([{ type: 'draft_token', content: 'あ', step: 2 }]);
    expect(ledger.screen(event({ type: 'content', content: '(x)', seq: 5 }), card)).toEqual([{ type: 'token', content: '(x)' }]);
    expect(ledger.screen(event({ type: 'thinking', content: 't', seq: 6 }), card)).toEqual([{ type: 'thinking', content: 't' }]);
    expect(ledger.screen(event({ type: 'turn_started', turn_id: 't', seq: 1 }), card)).toEqual([]);
    expect(ledger.screen(event({ type: 'turn_end', seq: 9 }), card)).toEqual([]);
    expect(ledger.drafted).toBe('あ(x)');
  });

  it('holds a call\'s end for the card that may follow: with a card it rides on the result, without it the result goes alone', () => {
    const ledger = new ScreenLedger();
    const made = (seen: Parameters<typeof builtinOperation>[0]) => builtinOperation(seen);
    expect(ledger.screen(event({ type: 'tool_start', tool: 'save_note', label: 'Save', detail: 'q', call_id: 'c1', step: 1 }), made)).toHaveLength(1);
    expect(ledger.screen(event({ type: 'tool_end', ok: true, tool: 'save_note', call_id: 'c1', step: 1, content: 'wait', seq: 3 }), made)).toEqual([]);
    const withCard = ledger.screen(
      event({ type: 'approval_required', operation_id: 'op1', kind: 'host_tool', approval_key: 'host:save_note', card: { title: 'Save note', summary: 'Milk', preview: { format: 'text', body: 'Milk\n- eggs' } }, seq: 4 }),
      made,
    );
    expect(withCard).toHaveLength(1);
    expect(withCard[0]).toMatchObject({ type: 'tool_result', tool: 'save_note', pending_operation: { operation_id: 'op1', kind: 'host_tool', approval_key: 'host:save_note', preview: { summary: 'Milk', arguments: 'Milk\n- eggs' }, target: { name: 'Save note' } } });
    expect(withCard[0]).not.toHaveProperty('ok');
    expect(withCard[0]).not.toHaveProperty('seq');

    expect(ledger.screen(event({ type: 'tool_end', ok: false, tool: 'x', call_id: 'c2', step: 1, content: 'no', error: 'no' }), made)).toEqual([]);
    const next = ledger.screen(event({ type: 'context', prompt_tokens: 1, completion_tokens: 0, context_length: null }), made);
    expect(next.map((shown) => shown.type)).toEqual(['tool_error', 'context']);
    expect(ledger.trace.map((shown) => shown.type)).toEqual(['tool_start', 'tool_result', 'tool_error']);
  });

  it('draws a diff as a diff, and a question as the operation the loop made of ask_user', () => {
    const diff = cardSeen({ type: 'approval_required', operation_id: 'o', kind: 'host_tool', approval_key: 'k', card: { title: 't', summary: 's', kind: 'note', preview: { format: 'diff', body: '+a' } } }, 'approval_required');
    expect(builtinOperation(diff)).toMatchObject({ kind: 'note', preview: { summary: 's', diff: '+a' } });
    const question = cardSeen({ type: 'ask_user', operation_id: 'q1', questions: [{ question: 'Which?', options: [{ label: 'A' }] }], card: { title: 'Q', summary: 'A question' } }, 'ask_user');
    expect(pendingOperation(question)).toMatchObject({ operation_id: 'q1', kind: 'ask_user', arguments: { questions: [{ question: 'Which?' }] }, preview: { summary: 'A question' } });
  });

  it('shows a card whose call end was not seen as an unnamed result', () => {
    const ledger = new ScreenLedger();
    const shown = ledger.screen(event({ type: 'approval_required', operation_id: 'op9', kind: 'web_search', approval_key: 'k', card: { title: 'Search', summary: 's' } }), (seen) => builtinOperation(seen));
    expect(shown[0]).toMatchObject({ type: 'tool_result', tool: '', call_id: 'op9', pending_operation: { operation_id: 'op9' } });
  });
});
