/**
 * The model's questions (`ask_user`, chat-ask-user-2026-10-29.md).
 *
 * A question is a card of its own kind: it stops the turn like an approval
 * card, and its answer goes back on the follow-up turn (`answered`), checked
 * by the server against the question it kept. A message sent from the
 * composer while a question is open goes past it (`skipped`): the model reads
 * the message instead.
 */

import type { Message, PendingOperation, QuestionAnswerRecord } from './chatTypes';
import type { QuestionAnswer } from './operationFollowUp';
import { operationStatus } from './traceTimeline';

const ASK_USER_TOOL = 'ask_user';

export interface QuestionOption {
    label: string;
    description?: string;
}

/** One question of a card, as the server kept it. */
export interface Question {
    question: string;
    header?: string;
    options: QuestionOption[];
    multi_select: boolean;
    /** The answer is a place in the app, chosen in its picker (`ChatHost.PlacePicker`): a place to put something in, or a file. */
    pick?: 'folder' | 'file';
}

const str = (value: unknown) => (typeof value === 'string' ? value : '');
const record = (value: unknown): Record<string, unknown> => (
    value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}
);

/** Whether a card is a question. */
export const isQuestionCard = (operation: PendingOperation | undefined): boolean => operation?.kind === ASK_USER_TOOL;

/** The questions a card holds; a question without words is left out. */
export const questionsOf = (operation: PendingOperation | undefined): Question[] => {
    const list: unknown = record(operation?.arguments).questions;
    if (!Array.isArray(list)) return [];
    return list.flatMap((item): Question[] => {
        const fields = record(item);
        const question = str(fields.question).trim();
        if (!question) return [];
        const options = (Array.isArray(fields.options) ? fields.options : [])
            .map((option) => ({ label: str(record(option).label), description: str(record(option).description) || undefined }))
            .filter((option) => option.label);
        const pick = fields.pick === 'folder' || fields.pick === 'file' ? fields.pick : undefined;
        return [{ question, header: str(fields.header) || undefined, options, multi_select: fields.multi_select === true, ...(pick ? { pick } : {}) }];
    });
};

/**
 * The question still waiting in the last answer of the thread: the one a
 * message sent from the composer goes past. Only the last answer can hold
 * one, since a question ends its turn.
 */
export const openQuestionId = (messages: readonly Message[]): string | null => {
    const last = [...messages].reverse().find((message) => message.role === 'assistant');
    const card = (last?.toolTrace || []).find((trace) => isQuestionCard(trace.pending_operation) && operationStatus(trace) === 'pending');
    const id = card?.pending_operation?.operation_id;
    return typeof id === 'string' && id ? id : null;
};

/** One question's answer as it is being given: the choices, the words, and a place chosen from the tree. */
export type AnswerDraft = { selected: string[]; text: string; path: string };

export const emptyDraft = (): AnswerDraft => ({ selected: [], text: '', path: '' });

/** A choice clicked: added or taken back for several; the one answer for a single choice (clicked again, none). */
export const toggleChoice = (draft: AnswerDraft, label: string, multiSelect: boolean): AnswerDraft => {
    const chosen = draft.selected.includes(label);
    if (multiSelect) {
        return { ...draft, selected: chosen ? draft.selected.filter((item) => item !== label) : [...draft.selected, label] };
    }
    return { ...draft, selected: chosen ? [] : [label] };
};

const answered = (draft: AnswerDraft | undefined) => Boolean(draft && (draft.selected.length > 0 || draft.text.trim() || draft.path));

/** Whether every question has a choice, words or a place. */
export const answersComplete = (questions: readonly Question[], drafts: readonly AnswerDraft[]): boolean => (
    questions.length > 0 && questions.every((_, index) => answered(drafts[index]))
);

/** The drafts as the follow-up sends them, one for each question. */
export const answersToSend = (questions: readonly Question[], drafts: readonly AnswerDraft[]): QuestionAnswer[] => (
    questions.map((_, index) => {
        const path = drafts[index]?.path ?? '';
        return { selected: drafts[index]?.selected ?? [], text: (drafts[index]?.text ?? '').trim(), ...(path ? { path } : {}) };
    })
);

/**
 * Whether clicking a choice (or choosing a place) answers the card at once:
 * one question, one choice, nothing typed. Anything more waits for "answer".
 */
export const choiceAnswersAtOnce = (questions: readonly Question[], drafts: readonly AnswerDraft[]): boolean => (
    questions.length === 1 && !questions[0].multi_select && !(drafts[0]?.text ?? '').trim()
);

/**
 * What a settled question's line says under it: each question with what was
 * chosen and typed, or nothing for one left blank.
 */
export const answerLines = (questions: readonly Question[], answers: readonly QuestionAnswerRecord[]): Array<{ question: string; answer: string | null }> => (
    questions.map((question, index) => {
        const answer = answers[index];
        const parts = [
            ...(answer?.path ? [answer.path_error ? `${answer.path} (${answer.path_error})` : answer.path] : []),
            ...(answer?.selected ?? []),
            ...(answer?.text?.trim() ? [answer.text.trim()] : []),
        ];
        return { question: question.header || question.question, answer: parts.length > 0 ? parts.join(' / ') : null };
    })
);

/**
 * What the spoken conversation reads of a question still open in `message`
 * after its answer: each question, and its choices. The next utterance goes
 * past the card like any message from the composer, and the model reads it.
 * '' when nothing is open.
 */
export const spokenQuestions = (message: Message | undefined, t: (key: string, options?: Record<string, unknown>) => string): string => {
    const card = (message?.toolTrace || []).find((trace) => isQuestionCard(trace.pending_operation) && operationStatus(trace) === 'pending');
    if (!card) return '';
    return questionsOf(card.pending_operation).map((question) => (
        question.options.length > 0
            ? `${question.question}\n${t('chat.question.spokenChoices', { choices: question.options.map((option) => option.label).join(t('chat.toolTrace.listSeparator')) })}`
            : question.question
    )).join('\n');
};
