/**
 * The user's own instructions to the AI chat (`GET`/`PUT ai/chat/preferences`,
 * chat-features-2026-10-22.md D), opened from the foot of the conversation list.
 *
 * Kept on the server so they follow the user to every device. The model gets
 * them below its rules; the dialog shows that text as the server builds it.
 */

import React, { useEffect, useId, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { X } from 'lucide-react';
import { chatErrorStatus, useChatTransport } from './chatTransport';
import { useModalLayer } from '@rag-system/ui-kit/hooks/useModalLayer';
import type { ChatPreferences } from '@rag-system/ai-types/aiApi';
import styles from './ChatInstructionsDialog.module.css';

type Status = { kind: 'idle' } | { kind: 'saving' } | { kind: 'saved' } | { kind: 'error'; message: string };

const ChatInstructionsDialog: React.FC<{ onClose: () => void }> = ({ onClose }) => {
    const { t } = useTranslation();
    const titleId = useId();
    const layerRef = useModalLayer('all', { onEscape: onClose });
    const transport = useChatTransport();
    const [saved, setSaved] = useState<ChatPreferences | null>(null);
    const [loadFailed, setLoadFailed] = useState(false);
    const [draft, setDraft] = useState('');
    const [status, setStatus] = useState<Status>({ kind: 'idle' });

    useEffect(() => {
        let cancelled = false;
        transport.getPreferences()
            .then((data) => {
                if (cancelled) return;
                setSaved(data);
                setDraft(data.custom_instructions);
            })
            .catch(() => {
                if (!cancelled) setLoadFailed(true);
            });
        return () => {
            cancelled = true;
        };
    }, [transport]);

    const length = [...draft.trim()].length;
    const tooLong = saved !== null && length > saved.max_chars;
    const unchanged = saved !== null && draft.trim() === saved.custom_instructions;

    const save = async (text: string) => {
        setStatus({ kind: 'saving' });
        try {
            const data = await transport.setCustomInstructions(text);
            setSaved(data);
            setDraft(data.custom_instructions);
            setStatus({ kind: 'saved' });
        } catch (err) {
            setStatus({
                kind: 'error',
                message: chatErrorStatus(err) === 413
                    ? t('chat.instructions.tooLong', { max: saved?.max_chars ?? 0 })
                    : t('chat.instructions.saveFailed'),
            });
        }
    };

    return createPortal(
        <div className={`modal-backdrop modal-backdrop--center ${styles.overlay}`} onClick={onClose}>
            <div
                ref={layerRef}
                role="dialog"
                aria-modal="true"
                aria-labelledby={titleId}
                className={`modal-sheet ${styles.dialog}`}
                onClick={(event) => event.stopPropagation()}
            >
                <div className={styles.header}>
                    <h3 id={titleId} className={styles.title}>{t('chat.instructions.title')}</h3>
                    <button type="button" className="ui-icon-button" onClick={onClose} aria-label={t('common.close')} title={t('common.close')}>
                        <X size={20} />
                    </button>
                </div>
                <div className={styles.body}>
                    <p className={styles.description}>{t('chat.instructions.description')}</p>
                    {loadFailed && <p className={styles.problem} role="alert">{t('chat.instructions.loadFailed')}</p>}
                    {saved && !saved.enabled && <p className={styles.problem} role="note">{t('chat.instructions.off')}</p>}
                    {saved && (
                        <>
                            <label className="ui-field-label" htmlFor={`${titleId}-text`}>
                                {t('chat.instructions.label')}
                            </label>
                            <textarea
                                id={`${titleId}-text`}
                                className={`glass-input ${styles.textarea}`}
                                value={draft}
                                rows={8}
                                placeholder={t('chat.instructions.placeholder')}
                                onChange={(event) => {
                                    setDraft(event.target.value);
                                    setStatus({ kind: 'idle' });
                                }}
                            />
                            <div className={styles.footer}>
                                <span className={tooLong ? `${styles.count} ${styles.over}` : styles.count}>
                                    {t('chat.instructions.count', { count: length, max: saved.max_chars })}
                                </span>
                                <span className={styles.actions}>
                                    <button
                                        type="button"
                                        className="ui-secondary-action"
                                        disabled={status.kind === 'saving' || (!draft && !saved.custom_instructions)}
                                        onClick={() => void save('')}
                                    >
                                        {t('chat.instructions.clear')}
                                    </button>
                                    <button
                                        type="button"
                                        className="ui-primary-action"
                                        disabled={status.kind === 'saving' || tooLong || unchanged}
                                        onClick={() => void save(draft)}
                                    >
                                        {t('common.save')}
                                    </button>
                                </span>
                            </div>
                            <p className={status.kind === 'saved' ? `ui-field-hint ${styles.saved}` : 'ui-field-hint'} role="status">
                                {status.kind === 'saved' && t('chat.instructions.saved')}
                                {status.kind === 'error' && status.message}
                                {status.kind !== 'saved' && status.kind !== 'error' && t('chat.instructions.hint')}
                            </p>
                            {saved.prompt_section && (
                                <details className={styles.preview}>
                                    <summary className={styles.previewSummary}>{t('chat.instructions.preview')}</summary>
                                    <pre className={styles.previewText}>{saved.prompt_section}</pre>
                                </details>
                            )}
                        </>
                    )}
                </div>
            </div>
        </div>,
        document.body,
    );
};

export default ChatInstructionsDialog;
