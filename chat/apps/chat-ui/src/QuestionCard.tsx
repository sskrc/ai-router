/**
 * The model's question (`ask_user`) in the trace: the card that waits for
 * the answer, and once answered, what was answered under the call's line
 * (chat-ask-user-2026-10-29.md).
 */

import React, { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Circle, CircleDot, FolderOpen, MessageCircleQuestion, Send, Square, SquareCheck } from 'lucide-react';
import { isImeComposing } from '@sskrc/ui-kit/utils/ime';
import { useChatHost } from './chatHost';
import type { PendingOperation, QuestionAnswerRecord } from './chatTypes';
import type { QuestionAnswer } from './operationFollowUp';
import {
    answerLines,
    answersComplete,
    answersToSend,
    choiceAnswersAtOnce,
    emptyDraft,
    questionsOf,
    toggleChoice,
    type AnswerDraft,
} from './askUser';
import styles from './QuestionCard.module.css';

interface QuestionCardProps {
    operation: PendingOperation;
    onAnswer: (operation: PendingOperation, answers: QuestionAnswer[]) => void;
}

/**
 * The questions with their choices (or the app's picker, for a question that
 * asks for a place, `ChatHost.PlacePicker`) and a box to write in. One
 * question with one choice to make is answered by the click; anything more by
 * "answer" (or Enter in a box). The composer answers too: a message sent from
 * it goes past the card. In an app that gives no picker, a place is answered
 * in words, in the box.
 */
export const QuestionCard: React.FC<QuestionCardProps> = ({ operation, onAnswer }) => {
    const { t } = useTranslation();
    const { PlacePicker } = useChatHost();
    const titleId = useId();
    const questions = questionsOf(operation);
    const [drafts, setDrafts] = useState<AnswerDraft[]>(() => questions.map(emptyDraft));
    // The question whose place is being chosen in the app's picker.
    const [picking, setPicking] = useState<number | null>(null);
    if (questions.length === 0) return null;

    const complete = answersComplete(questions, drafts);
    const send = (next: AnswerDraft[]) => onAnswer(operation, answersToSend(questions, next));
    const update = (index: number, draft: AnswerDraft) => {
        const next = questions.map((_, at) => (at === index ? draft : drafts[at] ?? emptyDraft()));
        setDrafts(next);
        return next;
    };
    const choose = (index: number, label: string) => {
        const next = update(index, toggleChoice(drafts[index] ?? emptyDraft(), label, questions[index].multi_select));
        if (choiceAnswersAtOnce(questions, next) && next[index].selected.length > 0) send(next);
    };
    const place = (index: number, path: string) => {
        setPicking(null);
        const next = update(index, { ...(drafts[index] ?? emptyDraft()), path });
        if (choiceAnswersAtOnce(questions, next)) send(next);
    };
    const pickedQuestion = picking === null ? undefined : questions[picking];

    return (
        <div className={styles.card} role="group" aria-labelledby={titleId}>
            <div className={styles.header} id={titleId}>
                <MessageCircleQuestion size={13} />
                <span>{t('chat.question.title')}</span>
            </div>
            {questions.map((question, index) => {
                const draft = drafts[index] ?? emptyDraft();
                const Mark = question.multi_select ? Square : Circle;
                const Chosen = question.multi_select ? SquareCheck : CircleDot;
                return (
                    <fieldset key={index} className={styles.question}>
                        <legend className={styles.prompt}>
                            {question.header && <span className={styles.chip}>{question.header}</span>}
                            {question.question}
                        </legend>
                        {question.options.length > 0 && (
                            <div className={styles.options}>
                                {question.options.map((option) => {
                                    const chosen = draft.selected.includes(option.label);
                                    return (
                                        <button
                                            key={option.label}
                                            type="button"
                                            className={`${styles.option} ${chosen ? styles.optionChosen : ''}`}
                                            aria-pressed={chosen}
                                            onClick={() => choose(index, option.label)}
                                        >
                                            {chosen ? <Chosen size={14} className={styles.optionMark} /> : <Mark size={14} className={styles.optionMark} />}
                                            <span className={styles.optionText}>
                                                <span className={styles.optionLabel}>{option.label}</span>
                                                {option.description && <span className={styles.optionDescription}>{option.description}</span>}
                                            </span>
                                        </button>
                                    );
                                })}
                            </div>
                        )}
                        {question.pick && PlacePicker && (
                            <div className={styles.pick}>
                                <button type="button" className={styles.pickButton} onClick={() => setPicking(index)}>
                                    <FolderOpen size={14} />
                                    {question.pick === 'folder' ? t('chat.question.pickFolder') : t('chat.question.pickFile')}
                                </button>
                                {draft.path && <span className={styles.pickedPath}>{draft.path}</span>}
                            </div>
                        )}
                        <textarea
                            className={styles.answerBox}
                            rows={question.options.length > 0 ? 1 : 2}
                            value={draft.text}
                            placeholder={t(question.options.length > 0 ? 'chat.question.otherPlaceholder' : 'chat.question.textPlaceholder')}
                            aria-label={t(question.options.length > 0 ? 'chat.question.otherLabel' : 'chat.question.textLabel')}
                            onChange={(event) => update(index, { ...draft, text: event.target.value })}
                            onKeyDown={(event) => {
                                if (event.key === 'Enter' && !event.shiftKey && !isImeComposing(event)) {
                                    event.preventDefault();
                                    if (complete) send(drafts);
                                }
                            }}
                        />
                    </fieldset>
                );
            })}
            <div className={styles.actions}>
                <button type="button" className={styles.submit} disabled={!complete} onClick={() => send(drafts)}>
                    <Send size={13} />
                    {t('chat.question.submit')}
                </button>
                <span className={styles.hint}>{t('chat.question.composerHint')}</span>
            </div>
            {picking !== null && pickedQuestion?.pick && PlacePicker && (
                <PlacePicker
                    isOpen
                    onClose={() => setPicking(null)}
                    pick={pickedQuestion.pick}
                    icon={<FolderOpen size={20} />}
                    title={pickedQuestion.question}
                    submitLabel={t('chat.question.pickSubmit')}
                    onPick={(picked) => place(picking, picked.place)}
                />
            )}
        </div>
    );
};

/** Under a settled question's line: what was answered, or that a message went past it. */
export const QuestionOutcome: React.FC<{ operation: PendingOperation | undefined; status: 'answered' | 'skipped'; answers?: QuestionAnswerRecord[] }> = ({
    operation,
    status,
    answers,
}) => {
    const { t } = useTranslation();
    if (status === 'skipped') return <div className={styles.outcome}>{t('chat.question.skipped')}</div>;
    const lines = answerLines(questionsOf(operation), answers ?? []);
    return (
        <div className={styles.outcome}>
            {lines.map((line, index) => (
                <div key={index} className={styles.outcomeRow}>
                    <span className={styles.outcomeQuestion}>{line.question}</span>
                    <span className={styles.outcomeAnswer}>{line.answer ?? t('chat.question.noAnswer')}</span>
                </div>
            ))}
        </div>
    );
};
