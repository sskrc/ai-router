// @vitest-environment jsdom
import { act, type ComponentProps } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import ToolTraceView from '../ToolTraceView';
import { WithChatHost } from '../testing/WithChatHost';
import { fakeChatHost } from '../testing/fakeChatHost';
import type { ChatCardBodyProps, ChatCardKinds } from '../chatHost';
import type { ToolTraceItem } from '../chatTypes';
import type { ApprovalCard } from '@sskrc/chat-types/hostTools';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const noop = () => undefined;

/** An app's card as the server registers it: kind `host_tool`, the card under `card`. */
const hostCard = (card: ApprovalCard): ToolTraceItem => ({
    type: 'tool_result',
    tool: 'save_note',
    call_id: 'c1',
    step: 1,
    content: '確認待ちです。',
    operation_status: 'pending',
    pending_operation: {
        operation_id: 'op1',
        kind: 'host_tool',
        approval_key: `host:notes:${card.approval_key ?? 'save_note'}`,
        target: { path: '', name: 'メモを保存' },
        preview: { summary: card.summary, warning: '' },
        card: { ...card, approval_key: `host:notes:${card.approval_key ?? 'save_note'}` },
    },
});

const mount = (trace: ToolTraceItem, cardKinds: ChatCardKinds = {}, props: Partial<ComponentProps<typeof ToolTraceView>> = {}) => {
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => root.render(
        <WithChatHost host={fakeChatHost({ cardKinds })}>
            <ToolTraceView
                traces={[trace]}
                isMobile={false}
                jobRows={{ rowFor: () => ({ kind: 'unknown' }) }}
                onExecuteOperation={async () => undefined}
                onRejectOperation={noop}
                onAnswerQuestion={noop}
                onAllowKindAlways={noop}
                onOpenVideoAt={noop}
                {...props}
            />
        </WithChatHost>,
    ));
    return { host, unmount: () => act(() => root.unmount()) };
};

const longLines = (count: number, prefix = 'line') => Array.from({ length: count }, (_, index) => `${prefix}${index}`).join('\n');

describe('a generic approval card', () => {
    it('says what the app calls the operation and what it will do', () => {
        const { host, unmount } = mount(hostCard({ title: 'メモを保存', summary: '買い物メモを保存します' }));
        expect(host.textContent).toContain('chat.operations.pending');
        expect(host.textContent).toContain('メモを保存');
        expect(host.textContent).toContain('買い物メモを保存します');
        unmount();
    });

    it('draws a diff preview as a diff, with its line counts', () => {
        const { host, unmount } = mount(hostCard({ title: 't', summary: 's', preview: { format: 'diff', body: '--- a\n+++ b\n@@\n-牛乳\n+豆乳\n+卵' } }));
        expect(host.textContent).toContain('chat.operations.diff');
        expect(host.querySelector('[class*=codeDiff]')?.textContent).toContain('+豆乳');
        expect(host.textContent).toContain('chat.operations.lineCounts');
        unmount();
    });

    it('draws a markdown preview as markdown', () => {
        const { host, unmount } = mount(hostCard({ title: 't', summary: 's', preview: { format: 'markdown', body: '# 買い物\n\n- **牛乳**' } }));
        expect(host.querySelector('h1')?.textContent).toBe('買い物');
        expect(host.querySelector('strong')?.textContent).toBe('牛乳');
        expect(host.textContent).toContain('chat.operations.content');
        unmount();
    });

    it('draws a text preview as it is written', () => {
        const { host, unmount } = mount(hostCard({ title: 't', summary: 's', preview: { format: 'text', body: '# not a heading\n  indented' } }));
        const block = host.querySelector('pre');
        expect(block?.textContent).toBe('# not a heading\n  indented');
        expect(host.querySelector('h1')).toBeNull();
        unmount();
    });

    it('draws a JSON preview as the arguments, hiding the values of secret-looking keys', () => {
        const { host, unmount } = mount(hostCard({ title: 't', summary: 's', preview: { format: 'json', body: '{"to": "a@b.c", "api_key": "sk-live-123"}' } }));
        expect(host.textContent).toContain('chat.operations.arguments');
        expect(host.textContent).toContain('a@b.c');
        expect(host.textContent).not.toContain('sk-live-123');
        expect(host.textContent).toContain('chat.operations.hiddenValue');
        unmount();
    });

    it('folds a long preview and shows it whole when opened', () => {
        const { host, unmount } = mount(hostCard({ title: 't', summary: 's', preview: { format: 'text', body: longLines(30) } }));
        expect(host.textContent).toContain('line5');
        expect(host.textContent).not.toContain('line20');
        const toggle = [...host.querySelectorAll('button')].find((button) => button.textContent === 'chat.operations.showArguments');
        act(() => toggle?.click());
        expect(host.textContent).toContain('line20');
        expect(host.textContent).toContain('chat.operations.hideContent');
        unmount();
    });

    it('folds a long diff the way the server\'s own cards fold one', () => {
        const { host, unmount } = mount(hostCard({ title: 't', summary: 's', preview: { format: 'diff', body: `@@\n${longLines(20, '+row')}` } }));
        expect(host.textContent).toContain('chat.operations.showDiff');
        expect(host.textContent).not.toContain('+row15');
        act(() => [...host.querySelectorAll('button')].find((button) => button.textContent === 'chat.operations.showDiff')?.click());
        expect(host.textContent).toContain('+row15');
        unmount();
    });

    it('answers with the chat\'s own buttons, remembering the app\'s key', () => {
        const allowed: string[] = [];
        const executed: string[] = [];
        const rejected: string[] = [];
        const { host, unmount } = mount(hostCard({ title: 't', summary: 's' }), {}, {
            onAllowKindAlways: (key) => allowed.push(key),
            onExecuteOperation: async (operation) => { executed.push(String(operation.operation_id)); },
            onRejectOperation: (operation) => rejected.push(String(operation.operation_id)),
        });
        const press = (label: string) => act(() => [...host.querySelectorAll('button')].find((button) => button.textContent === label)?.click());
        press('chat.operations.alwaysAllow');
        expect(allowed).toEqual(['host:notes:save_note']);
        expect(executed).toEqual(['op1']);
        press('chat.operations.reject');
        expect(rejected).toEqual(['op1']);
        unmount();
    });
});

describe('a card an app registered a way to draw', () => {
    const Memo = ({ operation, card, panelKey }: ChatCardBodyProps) => (
        <div data-testid="memo" data-panel={panelKey}>{`memo:${String((card.fields as { id?: number } | undefined)?.id)}:${String(operation.kind)}`}</div>
    );

    it('is drawn by the app\'s kind instead of the generic one, with its fields', () => {
        const trace = hostCard({ title: 'メモを保存', summary: '買い物メモを保存します', kind: 'note_save', fields: { id: 7 } });
        const { host, unmount } = mount(trace, { note_save: Memo });
        expect(host.querySelector('[data-testid=memo]')?.textContent).toBe('memo:7:host_tool');
        expect(host.textContent).not.toContain('買い物メモを保存します');
        // The header and the buttons are still the chat's.
        expect(host.textContent).toContain('chat.operations.pending');
        expect(host.textContent).toContain('chat.operations.execute');
        unmount();
    });

    it('is drawn generically when the app\'s kind was not registered', () => {
        const trace = hostCard({ title: 'メモを保存', summary: '買い物メモを保存します', kind: 'other_kind', fields: { id: 7 } });
        const { host, unmount } = mount(trace, { note_save: Memo });
        expect(host.querySelector('[data-testid=memo]')).toBeNull();
        expect(host.textContent).toContain('買い物メモを保存します');
        unmount();
    });

    it('is drawn generically when the card has no kind, whatever is registered for host_tool', () => {
        const trace = hostCard({ title: 'メモを保存', summary: '買い物メモを保存します' });
        const { host, unmount } = mount(trace, { host_tool: Memo });
        expect(host.querySelector('[data-testid=memo]')).toBeNull();
        expect(host.textContent).toContain('買い物メモを保存します');
        unmount();
    });

    it('does not take a name from the object\'s own prototype for a kind', () => {
        const trace = hostCard({ title: 't', summary: '概要', kind: 'constructor' });
        const { host, unmount } = mount(trace, {});
        expect(host.textContent).toContain('概要');
        unmount();
    });

    it('draws the server\'s own kind by the operation\'s kind', () => {
        const trace: ToolTraceItem = {
            type: 'tool_result', tool: 'write_file', call_id: 'c2', step: 1, operation_status: 'pending',
            pending_operation: { operation_id: 'op2', kind: 'write_file', target: { path: '/a.md' }, preview: { summary: '書きます' } },
        };
        const { host, unmount } = mount(trace, { write_file: Memo });
        expect(host.querySelector('[data-testid=memo]')?.textContent).toBe('memo:undefined:write_file');
        unmount();
    });

    it('keeps the card\'s folds where the settled line finds them', () => {
        const trace = hostCard({ title: 't', summary: 's', kind: 'note_save' });
        const { host, unmount } = mount(trace, { note_save: Memo });
        expect(host.querySelector('[data-testid=memo]')?.getAttribute('data-panel')).toBe('0:main');
        unmount();
    });
});

describe('an operation the server made, with no way to draw its kind registered', () => {
    it('is still drawn: its summary and its diff', () => {
        const trace: ToolTraceItem = {
            type: 'tool_result', tool: 'edit_file_replace', call_id: 'c3', step: 1, operation_status: 'pending',
            pending_operation: { operation_id: 'op3', kind: 'edit_file_replace', target: { path: '/a.md' }, preview: { summary: '直します', diff: '@@\n-a\n+b' } },
        };
        const { host, unmount } = mount(trace);
        expect(host.textContent).toContain('直します');
        expect(host.querySelector('[class*=codeDiff]')?.textContent).toContain('+b');
        unmount();
    });
});

describe('the files an app\'s tool handed the conversation', () => {
    // G11: the result's `generated`, as the chat server gives the files a tool handed; the app serves their bytes.
    it('are drawn as the files a tool filed in the conversation, from the app\'s own address', () => {
        const trace: ToolTraceItem = {
            type: 'tool_result',
            tool: 'export_table',
            call_id: 'c2',
            step: 1,
            content: '表を渡しました',
            generated: [
                { id: 'file_table', name: 'table.csv', mime: 'text/csv', size: 12, kind: 'document' },
                { id: 'file_plot', name: 'plot.png', mime: 'image/png', size: 3, kind: 'image' },
            ],
        };
        const { host, unmount } = mount(trace);
        expect(host.textContent).toContain('table.csv');
        const addresses = [...host.querySelectorAll('img, a')].map((element) => element.getAttribute('src') ?? element.getAttribute('href'));
        expect(addresses).toContain('/api/app/chat/attachments/file_plot');
        unmount();
    });
});
