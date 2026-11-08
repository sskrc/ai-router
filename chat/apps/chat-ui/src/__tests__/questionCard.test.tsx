// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it } from 'vitest';
import ToolTraceView from '../ToolTraceView';
import type { ChatHost, ChatPlacePickerProps } from '../chatHost';
import { fakeChatHost } from '../testing/fakeChatHost';
import { WithChatHost } from '../testing/WithChatHost';
import type { Message, PendingOperation, ToolTraceItem } from '../chatTypes';
import type { QuestionAnswer } from '../operationFollowUp';
import { answerLines, answersComplete, answersToSend, choiceAnswersAtOnce, openQuestionId, questionsOf, spokenQuestions, toggleChoice } from '../askUser';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const noop = () => undefined;

const questionCard = (questions: unknown[], extra: Partial<ToolTraceItem> = {}): ToolTraceItem => ({
    type: 'tool_result',
    tool: 'ask_user',
    call_id: 'c1',
    step: 1,
    detail: '形式は？',
    pending_operation: { operation_id: 'q1', kind: 'ask_user', arguments: { questions }, preview: { summary: '形式は？' } },
    ...extra,
});

/** The trace drawn into the page, and the answers its card gave. */
const mount = (trace: ToolTraceItem, chatHost: ChatHost = fakeChatHost()) => {
    const answers: QuestionAnswer[][] = [];
    const host = document.createElement('div');
    const root = createRoot(host);
    act(() => root.render(
        <WithChatHost host={chatHost}>
        <ToolTraceView
            traces={[trace]}
            isMobile={false}
            jobRows={{ rowFor: () => ({ kind: 'unknown' }) }}
            onExecuteOperation={async () => undefined}
            onRejectOperation={noop}
            onAnswerQuestion={(_: PendingOperation, given: QuestionAnswer[]) => { answers.push(given); }}
            onAllowKindAlways={noop}
        />
        </WithChatHost>,
    ));
    const button = (text: string) => [...host.querySelectorAll('button')].find((item) => item.textContent?.includes(text));
    const type = (index: number, value: string) => {
        const box = host.querySelectorAll('textarea')[index];
        const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set;
        act(() => {
            setter?.call(box, value);
            box.dispatchEvent(new Event('input', { bubbles: true }));
        });
    };
    return { host, answers, button, type, unmount: () => act(() => root.unmount()) };
};

describe('the question card', () => {
    it('answers one question of one choice with the click, and offers no approval buttons', () => {
        const card = mount(questionCard([{ question: '形式は？', header: '形式', options: [{ label: 'mp4' }, { label: 'webm', description: '小さい' }] }]));
        expect(card.host.textContent).toContain('chat.question.title');
        expect(card.host.textContent).toContain('小さい');
        expect(card.button('chat.operations.execute')).toBeUndefined();
        expect(card.button('chat.operations.alwaysAllow')).toBeUndefined();
        act(() => card.button('webm')?.click());
        expect(card.answers).toEqual([[{ selected: ['webm'], text: '' }]]);
        card.unmount();
    });

    it('waits for "answer" when there is more to give, and sends the choices and the words', () => {
        const card = mount(questionCard([
            { question: 'どれを含めますか？', options: [{ label: '音声' }, { label: '字幕' }, { label: '章' }], multi_select: true },
            { question: 'ファイル名は？' },
        ]));
        const submit = card.button('chat.question.submit');
        expect(submit?.disabled).toBe(true);
        act(() => card.button('字幕')?.click());
        act(() => card.button('章')?.click());
        act(() => card.button('章')?.click());
        act(() => card.button('音声')?.click());
        expect(card.answers).toEqual([]);
        expect(card.button('字幕')?.getAttribute('aria-pressed')).toBe('true');
        expect(submit?.disabled).toBe(true);
        card.type(1, ' out.mp4 ');
        expect(card.button('chat.question.submit')?.disabled).toBe(false);
        act(() => card.button('chat.question.submit')?.click());
        expect(card.answers).toEqual([[{ selected: ['字幕', '音声'], text: '' }, { selected: [], text: 'out.mp4' }]]);
        card.unmount();
    });

    it('offers the app\'s picker for a question that asks for a place, and sends the place it answers', () => {
        // The app's picker answers at once with a place of its own.
        const Picker = ({ onPick }: ChatPlacePickerProps) => <button type="button" onClick={() => onPick({ place: 'channel:42' })}>pick it</button>;
        const card = mount(questionCard([{ question: '保存先は？', pick: 'folder' }]), fakeChatHost({ PlacePicker: Picker }));
        expect(card.host.querySelectorAll('[aria-pressed]')).toHaveLength(0);
        act(() => card.button('chat.question.pickFolder')?.click());
        act(() => card.button('pick it')?.click());
        expect(card.answers).toEqual([[{ selected: [], text: '', path: 'channel:42' }]]);
        card.unmount();
    });

    it('asks for a place in words in an app that gives no picker', () => {
        const card = mount(questionCard([{ question: '保存先は？', pick: 'file' }]));
        expect(card.button('chat.question.pickFile')).toBeUndefined();
        expect(card.button('chat.question.pickFolder')).toBeUndefined();
        card.type(0, 'the notes of Monday');
        act(() => card.button('chat.question.submit')?.click());
        expect(card.answers).toEqual([[{ selected: [], text: 'the notes of Monday' }]]);
        card.unmount();
    });

    it('shows under the line what was answered, or that a message went past it', () => {
        const answered = mount(questionCard(
            [{ question: '形式は？', header: '形式', options: [{ label: 'mp4' }] }, { question: '名前は？' }],
            { operation_status: 'answered', question_answers: [{ selected: ['mp4'] }, { answered: false }] },
        ));
        expect(answered.host.querySelector('textarea')).toBeNull();
        expect(answered.host.textContent).toContain('形式');
        expect(answered.host.textContent).toContain('mp4');
        expect(answered.host.textContent).toContain('chat.question.noAnswer');
        answered.unmount();
        const skipped = mount(questionCard([{ question: '形式は？' }], { operation_status: 'skipped' }));
        expect(skipped.host.textContent).toContain('chat.question.skipped');
        skipped.unmount();
    });
});

describe('askUser', () => {
    const answer = (trace: ToolTraceItem): Message => ({ role: 'assistant', content: '', toolTrace: [trace] });

    it('finds the question still open in the last answer only', () => {
        const open = questionCard([{ question: '形式は？' }]);
        expect(openQuestionId([answer(open)])).toBe('q1');
        expect(openQuestionId([answer(open), { role: 'user', content: 'mp4' }])).toBe('q1');
        expect(openQuestionId([answer(open), answer({ type: 'tool_result', tool: 'read_file' })])).toBeNull();
        expect(openQuestionId([answer({ ...open, operation_status: 'answered' })])).toBeNull();
        const card = { ...open, pending_operation: { ...open.pending_operation, kind: 'write_file' } };
        expect(openQuestionId([answer(card)])).toBeNull();
    });

    it('reads an open question and its choices aloud, and nothing once it is answered', () => {
        const t = (key: string, options?: Record<string, unknown>) => (key === 'chat.toolTrace.listSeparator' ? ', ' : `${key}:${String(options?.choices)}`);
        const open = questionCard([{ question: '形式は？', options: [{ label: 'mp4' }, { label: 'webm' }] }, { question: '名前は？' }]);
        expect(spokenQuestions(answer(open), t)).toBe('形式は？\nchat.question.spokenChoices:mp4, webm\n名前は？');
        expect(spokenQuestions(answer({ ...open, operation_status: 'answered' }), t)).toBe('');
        expect(spokenQuestions(undefined, t)).toBe('');
    });

    it('reads only questions with words, and their choices with labels', () => {
        const questions = questionsOf({ kind: 'ask_user', arguments: { questions: [{ question: ' ' }, { question: 'A?', options: [{ label: '' }, { label: 'x' }, 'y'] }, 3] } });
        expect(questions).toEqual([{ question: 'A?', header: undefined, options: [{ label: 'x', description: undefined }], multi_select: false }]);
        expect(questionsOf(undefined)).toEqual([]);
    });

    it('sends a chosen place, and shows it with why the server did not take it', () => {
        const questions = questionsOf({ kind: 'ask_user', arguments: { questions: [{ question: '保存先は？', header: '保存先', pick: 'folder' }, { question: 'どれ？', pick: 'nope' }] } });
        expect(questions.map((question) => question.pick)).toEqual(['folder', undefined]);
        const drafts = [{ selected: [], text: '', path: '/videos' }, { selected: [], text: 'a', path: '' }];
        expect(answersComplete(questions, drafts)).toBe(true);
        expect(answersToSend(questions, drafts)).toEqual([{ selected: [], text: '', path: '/videos' }, { selected: [], text: 'a' }]);
        expect(answerLines(questions, [{ path: '/x', path_error: '見つかりません' }, { text: 'a' }])).toEqual([
            { question: '保存先', answer: '/x (見つかりません)' },
            { question: 'どれ？', answer: 'a' },
        ]);
    });

    it('toggles a single choice as one answer and several as a set', () => {
        const draft = { selected: [], text: '', path: '' };
        expect(toggleChoice(toggleChoice(draft, 'a', false), 'b', false).selected).toEqual(['b']);
        expect(toggleChoice(toggleChoice(draft, 'a', false), 'a', false).selected).toEqual([]);
        expect(toggleChoice(toggleChoice(draft, 'a', true), 'b', true).selected).toEqual(['a', 'b']);
        const one = questionsOf({ kind: 'ask_user', arguments: { questions: [{ question: 'A?', options: [{ label: 'x' }] }] } });
        expect(choiceAnswersAtOnce(one, [{ selected: ['x'], text: '', path: '' }])).toBe(true);
        expect(choiceAnswersAtOnce(one, [{ selected: ['x'], text: 'and', path: '' }])).toBe(false);
        expect(answersComplete(one, [{ selected: [], text: '  ', path: '' }])).toBe(false);
    });
});
